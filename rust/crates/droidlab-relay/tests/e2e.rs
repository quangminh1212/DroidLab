//! Controller <-> in-process relay <-> fake phone agent <-> echo server, all on loopback.
//!
//! The relay here mimics the Worker's contract (hello, ready, verbatim forwarding); the Worker
//! itself is covered by `cloudflare/relay/test`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use droidlab_relay::{pump, Frame, Inbound, Invite, Remote};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

type Tx = mpsc::UnboundedSender<Message>;

#[derive(Default)]
struct RelayState {
    controller: Option<Tx>,
    agent: Option<Tx>,
    services: Option<String>,
}

#[allow(clippy::result_large_err)]
async fn start_relay(secret: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(RelayState::default()));
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let state = Arc::clone(&state);
            tokio::spawn(async move {
                let mut role = String::new();
                let ws = tokio_tungstenite::accept_hdr_async(
                    tcp,
                    |req: &tokio_tungstenite::tungstenite::handshake::server::Request, resp| {
                        role = req.uri().path().rsplit('/').next().unwrap_or("").to_owned();
                        Ok(resp)
                    },
                )
                .await
                .unwrap();
                let (mut sink, mut source) = ws.split();
                let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
                tokio::spawn(async move {
                    while let Some(m) = rx.recv().await {
                        if sink.send(m).await.is_err() {
                            break;
                        }
                    }
                });
                // hello
                let Some(Ok(Message::Text(hello))) = source.next().await else {
                    return;
                };
                let v: serde_json::Value = serde_json::from_str(hello.as_str()).unwrap();
                if v["secret"] != secret {
                    let _ = tx.send(Message::Close(None));
                    return;
                }
                let peer_tx = {
                    let mut st = state.lock().unwrap();
                    let peer = if role == "controller" {
                        st.agent.clone()
                    } else {
                        st.controller.clone()
                    };
                    if role == "controller" {
                        st.controller = Some(tx.clone());
                    } else {
                        st.agent = Some(tx.clone());
                    }
                    peer
                };
                let _ = tx.send(Message::text(format!(
                    r#"{{"t":"ready","peer":{}}}"#,
                    peer_tx.is_some()
                )));
                if let Some(p) = &peer_tx {
                    let _ = p.send(Message::text(r#"{"t":"peer","up":true}"#));
                    if role == "controller" {
                        if let Some(s) = state.lock().unwrap().services.clone() {
                            let _ = tx.send(Message::text(s));
                        }
                    }
                }
                while let Some(Ok(m)) = source.next().await {
                    if role == "agent" {
                        if let Message::Text(t) = &m {
                            state.lock().unwrap().services = Some(t.to_string());
                        }
                    }
                    let to = {
                        let st = state.lock().unwrap();
                        if role == "controller" {
                            st.agent.clone()
                        } else {
                            st.controller.clone()
                        }
                    };
                    if let Some(to) = to {
                        let _ = to.send(m);
                    }
                }
            });
        }
    });
    format!("ws://{addr}")
}

/// The phone side: opens streams to loopback ports it is told are allowed.
async fn start_agent(url: &str, invite: &Invite, allowed: Vec<u16>) {
    let (ws, _) = tokio_tungstenite::connect_async(format!("{url}/v1/room/{}/agent", invite.room))
        .await
        .unwrap();
    let (mut sink, mut source) = ws.split();
    sink.send(Message::text(format!(
        r#"{{"t":"hello","secret":"{}"}}"#,
        invite.secret
    )))
    .await
    .unwrap();
    let _ready = source.next().await;
    let services: Vec<_> = allowed
        .iter()
        .map(|p| serde_json::json!({"name": "fake", "kind": "connect", "port": p}))
        .collect();
    sink.send(Message::text(
        serde_json::json!({"t": "services", "services": services}).to_string(),
    ))
    .await
    .unwrap();

    let (out, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
    tokio::spawn(async move {
        while let Some(b) = out_rx.recv().await {
            if sink.send(Message::binary(b)).await.is_err() {
                break;
            }
        }
    });
    let router: Arc<Mutex<HashMap<u32, mpsc::UnboundedSender<Inbound>>>> = Arc::default();
    tokio::spawn(async move {
        while let Some(Ok(m)) = source.next().await {
            let Message::Binary(b) = m else { continue };
            let Ok(frame) = Frame::decode(&b) else {
                continue;
            };
            match frame {
                Frame::Open { stream, port } => {
                    let out = out.clone();
                    let router = Arc::clone(&router);
                    let ok = allowed.contains(&port);
                    tokio::spawn(async move {
                        let conn = if ok {
                            TcpStream::connect(("127.0.0.1", port)).await.ok()
                        } else {
                            None
                        };
                        match conn {
                            Some(tcp) => {
                                let (tx, rx) = mpsc::unbounded_channel();
                                router.lock().unwrap().insert(stream, tx);
                                let _ = out.send(Frame::OpenOk { stream }.encode()).await;
                                pump(stream, tcp, rx, out).await;
                            }
                            None => {
                                let f = Frame::OpenFail {
                                    stream,
                                    reason: "refused".into(),
                                };
                                let _ = out.send(f.encode()).await;
                            }
                        }
                    });
                }
                other => {
                    let stream = other.stream();
                    let ev = match other {
                        Frame::Data { data, .. } => Inbound::Data(data),
                        Frame::Window { credit, .. } => Inbound::Window(credit),
                        Frame::Close { .. } => Inbound::Close,
                        _ => continue,
                    };
                    let closing = matches!(ev, Inbound::Close);
                    let mut map = router.lock().unwrap();
                    if let Some(tx) = map.get(&stream) {
                        let _ = tx.send(ev);
                    }
                    if closing {
                        map.remove(&stream);
                    }
                }
            }
        }
    });
}

async fn echo_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                loop {
                    match s.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if s.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
    });
    port
}

async fn wait_phone(remote: &Remote) {
    let mut rx = remote.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let s = rx.borrow().clone();
            if s.phone_up && !s.services.is_empty() {
                return;
            }
            rx.changed().await.unwrap();
        }
    })
    .await
    .expect("phone never came up");
}

#[tokio::test]
async fn bytes_survive_the_round_trip_beyond_the_flow_control_window() {
    let relay = start_relay("s3cret").await;
    let mut invite = Invite::generate(&relay).unwrap();
    invite.secret = "s3cret".into();
    let echo = echo_server().await;
    let remote = Remote::start(&invite);
    start_agent(&relay, &invite, vec![echo]).await;
    wait_phone(&remote).await;

    assert_eq!(remote.state().services[0].port, echo);
    let local = remote.forward(echo).await.unwrap();
    assert_eq!(
        remote.forward(echo).await.unwrap(),
        local,
        "same port, same listener"
    );

    let mut sock = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    // 2 MiB: eight times the 256 KiB window, so it only passes if credit is granted back.
    let data: Vec<u8> = (0..2 * 1024 * 1024u32)
        .map(|i| (i.wrapping_mul(31) >> 3) as u8)
        .collect();
    let (mut r, mut w) = sock.split();
    let send = async {
        w.write_all(&data).await.unwrap();
        w.flush().await.unwrap();
    };
    let recv = async {
        let mut got = vec![0u8; data.len()];
        r.read_exact(&mut got).await.unwrap();
        got
    };
    let (_, got) =
        tokio::time::timeout(Duration::from_secs(30), async { tokio::join!(send, recv) })
            .await
            .expect("transfer stalled");
    assert!(got == data, "echoed bytes differ");
}

#[tokio::test]
async fn a_port_the_agent_did_not_allow_is_refused() {
    let relay = start_relay("k").await;
    let mut invite = Invite::generate(&relay).unwrap();
    invite.secret = "k".into();
    let echo = echo_server().await;
    let remote = Remote::start(&invite);
    start_agent(&relay, &invite, vec![echo]).await;
    wait_phone(&remote).await;

    let local = remote.forward(echo.wrapping_add(1)).await.unwrap();
    let mut sock = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    let mut buf = [0u8; 1];
    let n = tokio::time::timeout(Duration::from_secs(10), sock.read(&mut buf))
        .await
        .unwrap();
    assert!(
        matches!(n, Ok(0) | Err(_)),
        "socket must be closed, not left hanging"
    );
}

#[tokio::test]
async fn a_wrong_secret_is_reported() {
    let relay = start_relay("right").await;
    let mut invite = Invite::generate(&relay).unwrap();
    invite.secret = "wrong".into();
    let remote = Remote::start(&invite);
    let mut rx = remote.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if rx.borrow().error.is_some() {
                return;
            }
            rx.changed().await.unwrap();
        }
    })
    .await
    .expect("no error surfaced");
    assert!(!remote.state().relay_up);
}

#[test]
fn invite_payload_is_url_safe_and_unique() {
    let a = Invite::generate("wss://relay.example.com/").unwrap();
    let b = Invite::generate("wss://relay.example.com").unwrap();
    assert_ne!(a.secret, b.secret);
    assert_eq!(a.url, "wss://relay.example.com");
    let p = a.payload();
    assert!(p.starts_with("droidlab://relay?u=wss%3A%2F%2Frelay.example.com&r="));
    assert!(p.contains(&format!("&k={}", a.secret)));
}
