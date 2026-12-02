//! A controller session: one WebSocket to the relay, reconnected on loss, plus the loopback
//! listeners that stand in for ports on the phone.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::mux::Frame;
use crate::pump::{pump, Inbound};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// What a phone shares with the QR code: where the relay is, which room, and the room secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    /// Relay base URL, `wss://relay.example.com` (or `ws://` for local tests).
    pub url: String,
    /// Public room id.
    pub room: String,
    /// Room secret. Anyone holding it can use the room, so it only ever travels in the QR code.
    pub secret: String,
}

fn random_token(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::getrandom(&mut buf).map_err(|e| format!("no OS randomness: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Invite {
    /// A fresh room and secret on `url`.
    ///
    /// # Errors
    ///
    /// If the OS cannot supply randomness.
    pub fn generate(url: &str) -> Result<Self, String> {
        Ok(Self {
            url: url.trim_end_matches('/').to_owned(),
            room: random_token(16)?,
            secret: random_token(24)?,
        })
    }

    /// The text the QR code carries, which the phone app parses.
    #[must_use]
    pub fn payload(&self) -> String {
        format!(
            "droidlab://relay?u={}&r={}&k={}",
            percent_encode(&self.url),
            percent_encode(&self.room),
            percent_encode(&self.secret)
        )
    }

    fn endpoint(&self) -> String {
        format!("{}/v1/room/{}/controller", self.url, self.room)
    }
}

/// One ADB port the phone is advertising.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    /// mDNS instance name.
    pub name: String,
    /// `connect` or `pairing`.
    pub kind: String,
    /// Port on the phone.
    pub port: u16,
}

/// What the UI shows about the relay link.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct RemoteState {
    /// The WebSocket to the relay is up and authenticated.
    pub relay_up: bool,
    /// The phone is on the other end.
    pub phone_up: bool,
    /// Ports the phone is advertising, as of its last report.
    pub services: Vec<Service>,
    /// The most recent reason the link is not up.
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct Control {
    t: String,
    #[serde(default)]
    peer: bool,
    #[serde(default)]
    up: bool,
    #[serde(default)]
    services: Vec<Service>,
}

type Router = Arc<Mutex<HashMap<u32, mpsc::UnboundedSender<Inbound>>>>;

/// The live connection, replaced on every reconnect.
struct Conn {
    out: mpsc::Sender<Vec<u8>>,
    router: Router,
}

struct Shared {
    state: watch::Sender<RemoteState>,
    conn: Mutex<Option<Arc<Conn>>>,
    next_stream: AtomicU32,
    stopped: AtomicBool,
    forwards: Mutex<HashMap<u16, u16>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

/// A running controller session. Dropping it stops everything.
pub struct Remote {
    shared: Arc<Shared>,
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Remote {
    /// Starts connecting to the relay in the background. Returns immediately; watch
    /// [`Remote::state`] for progress.
    #[must_use]
    pub fn start(invite: &Invite) -> Self {
        let (state, _) = watch::channel(RemoteState::default());
        let shared = Arc::new(Shared {
            state,
            conn: Mutex::new(None),
            next_stream: AtomicU32::new(1),
            stopped: AtomicBool::new(false),
            forwards: Mutex::new(HashMap::new()),
            tasks: Mutex::new(Vec::new()),
        });
        let task = tokio::spawn(supervise(Arc::clone(&shared), invite.clone()));
        if let Ok(mut tasks) = shared.tasks.lock() {
            tasks.push(task);
        }
        Self { shared }
    }

    /// A snapshot of the link state.
    #[must_use]
    pub fn state(&self) -> RemoteState {
        self.shared.state.borrow().clone()
    }

    /// A receiver that wakes on every state change.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<RemoteState> {
        self.shared.state.subscribe()
    }

    /// Stops the session and closes every forwarded port.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
        if let Ok(mut tasks) = self.shared.tasks.lock() {
            for t in tasks.drain(..) {
                t.abort();
            }
        }
        if let Ok(mut conn) = self.shared.conn.lock() {
            conn.take();
        }
    }

    /// Makes `127.0.0.1:<returned port>` reach `port` on the phone. Asking again for the same
    /// phone port returns the same local port.
    ///
    /// # Errors
    ///
    /// If a loopback socket cannot be bound.
    pub async fn forward(&self, port: u16) -> Result<u16, String> {
        self.forward_handle(port).await
    }

    /// Like [`Remote::forward`] but the future owns what it needs, so a caller can drop a lock on
    /// the `Remote` before awaiting.
    pub fn forward_handle(
        &self,
        port: u16,
    ) -> impl std::future::Future<Output = Result<u16, String>> + Send + 'static {
        forward_on(Arc::clone(&self.shared), port)
    }
}

async fn forward_on(shared: Arc<Shared>, port: u16) -> Result<u16, String> {
    if let Some(local) = shared.forwards.lock().map_err(|_| "poisoned")?.get(&port) {
        return Ok(*local);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| e.to_string())?;
    let local = listener.local_addr().map_err(|e| e.to_string())?.port();
    shared
        .forwards
        .lock()
        .map_err(|_| "poisoned")?
        .insert(port, local);
    let task = tokio::spawn(accept_loop(Arc::clone(&shared), listener, port));
    shared.tasks.lock().map_err(|_| "poisoned")?.push(task);
    Ok(local)
}

fn set_state(shared: &Shared, f: impl FnOnce(&mut RemoteState)) {
    shared.state.send_modify(f);
}

async fn supervise(shared: Arc<Shared>, invite: Invite) {
    let mut backoff = Duration::from_secs(1);
    while !shared.stopped.load(Ordering::Relaxed) {
        let started = tokio::time::Instant::now();
        let result = run_connection(&shared, &invite).await;
        if let Ok(mut conn) = shared.conn.lock() {
            conn.take();
        }
        set_state(&shared, |s| {
            s.relay_up = false;
            s.phone_up = false;
            s.services.clear();
            if let Err(e) = &result {
                s.error = Some(e.clone());
            }
        });
        // A link that lasted a while was healthy: start the backoff over.
        if started.elapsed() > Duration::from_secs(30) {
            backoff = Duration::from_secs(1);
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(15));
    }
}

async fn run_connection(shared: &Arc<Shared>, invite: &Invite) -> Result<(), String> {
    let (ws, _) = tokio_tungstenite::connect_async(invite.endpoint())
        .await
        .map_err(|e| format!("cannot reach the relay: {e}"))?;
    let (mut sink, mut source) = ws.split();

    let hello = serde_json::json!({ "t": "hello", "secret": invite.secret }).to_string();
    sink.send(Message::text(hello))
        .await
        .map_err(|e| e.to_string())?;

    // Wait for `ready` (or a refusal) before treating the link as up.
    let first = tokio::time::timeout(HELLO_TIMEOUT, source.next())
        .await
        .map_err(|_| "the relay did not answer".to_owned())?;
    match first {
        Some(Ok(Message::Text(t))) => {
            let c: Control = serde_json::from_str(t.as_str()).map_err(|e| e.to_string())?;
            if c.t != "ready" {
                return Err("unexpected relay reply".into());
            }
            set_state(shared, |s| {
                s.relay_up = true;
                s.phone_up = c.peer;
                s.error = None;
            });
        }
        Some(Ok(Message::Close(frame))) => {
            let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
            return Err(format!("the relay refused the connection: {reason}"));
        }
        _ => return Err("the relay closed the connection".into()),
    }

    let (out, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
    let router: Router = Arc::new(Mutex::new(HashMap::new()));
    if let Ok(mut conn) = shared.conn.lock() {
        *conn = Some(Arc::new(Conn {
            out: out.clone(),
            router: Arc::clone(&router),
        }));
    }

    let writer = tokio::spawn(async move {
        while let Some(bytes) = out_rx.recv().await {
            if sink.send(Message::binary(bytes)).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let outcome = loop {
        match source.next().await {
            Some(Ok(Message::Binary(bytes))) => {
                if let Ok(frame) = Frame::decode(&bytes) {
                    route(&router, frame);
                }
            }
            Some(Ok(Message::Text(t))) => {
                if let Ok(c) = serde_json::from_str::<Control>(t.as_str()) {
                    match c.t.as_str() {
                        "peer" => set_state(shared, |s| {
                            s.phone_up = c.up;
                            if !c.up {
                                s.services.clear();
                            }
                        }),
                        "services" => set_state(shared, |s| s.services = c.services),
                        _ => {}
                    }
                }
            }
            Some(Ok(Message::Close(frame))) => {
                let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                break Err(format!("the relay closed the connection: {reason}"));
            }
            Some(Ok(_)) => {}
            Some(Err(e)) => break Err(e.to_string()),
            None => break Err("the relay closed the connection".into()),
        }
    };
    writer.abort();
    // Dropping the router's senders ends every pump on this connection.
    if let Ok(mut r) = router.lock() {
        r.clear();
    }
    outcome
}

fn route(router: &Router, frame: Frame) {
    let stream = frame.stream();
    let event = match frame {
        Frame::OpenOk { .. } => Inbound::OpenOk,
        Frame::OpenFail { reason, .. } => Inbound::OpenFail(reason),
        Frame::Data { data, .. } => Inbound::Data(data),
        Frame::Window { credit, .. } => Inbound::Window(credit),
        Frame::Close { .. } => Inbound::Close,
        Frame::Open { .. } => return, // the agent never opens streams toward the controller
    };
    let Ok(mut map) = router.lock() else { return };
    let closing = matches!(event, Inbound::Close | Inbound::OpenFail(_));
    if let Some(tx) = map.get(&stream) {
        let _ = tx.send(event);
    }
    if closing {
        map.remove(&stream);
    }
}

async fn accept_loop(shared: Arc<Shared>, listener: TcpListener, remote_port: u16) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            return;
        };
        let conn = shared.conn.lock().ok().and_then(|c| c.clone());
        let Some(conn) = conn else { continue }; // not connected: refuse by dropping the socket
        let stream = shared.next_stream.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::unbounded_channel();
        if let Ok(mut map) = conn.router.lock() {
            map.insert(stream, tx);
        }
        tokio::spawn(async move {
            let open = Frame::Open {
                stream,
                port: remote_port,
            }
            .encode();
            if conn.out.send(open).await.is_err() {
                return;
            }
            match tokio::time::timeout(OPEN_TIMEOUT, rx.recv()).await {
                Ok(Some(Inbound::OpenOk)) => pump(stream, tcp, rx, conn.out.clone()).await,
                _ => {
                    let _ = conn.out.send(Frame::Close { stream }.encode()).await;
                    if let Ok(mut map) = conn.router.lock() {
                        map.remove(&stream);
                    }
                }
            }
        });
    }
}
