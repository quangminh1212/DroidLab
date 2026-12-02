//! Moves bytes between one local TCP socket and one multiplexed stream, with flow control.
//!
//! The same code serves both ends: the controller pumps an accepted loopback socket, and the Rust
//! test agent pumps the socket it opened toward a fake adbd.

use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Semaphore};

use crate::mux::{Frame, INITIAL_WINDOW, MAX_PAYLOAD};

/// What the connection's router delivers to a stream's pump.
#[derive(Debug)]
pub enum Inbound {
    /// The agent accepted `OPEN`.
    OpenOk,
    /// The agent refused `OPEN`.
    OpenFail(String),
    /// Bytes from the peer.
    Data(Vec<u8>),
    /// The peer granted more send credit.
    Window(u32),
    /// The peer closed the stream.
    Close,
}

/// Pumps until either side closes. `out` carries encoded binary frames to the WebSocket writer.
pub async fn pump(
    stream: u32,
    tcp: TcpStream,
    mut inbound: mpsc::UnboundedReceiver<Inbound>,
    out: mpsc::Sender<Vec<u8>>,
) {
    let (mut read, mut write) = tcp.into_split();
    let credit = Arc::new(Semaphore::new(INITIAL_WINDOW as usize));

    let mut reader = {
        let credit = Arc::clone(&credit);
        let out = out.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; MAX_PAYLOAD];
            loop {
                let n = match read.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                // Wait until the receiver has room, so a slow peer slows the socket instead of
                // growing a queue.
                let Ok(permit) = credit.acquire_many(n as u32).await else {
                    break;
                };
                permit.forget();
                let data = buf.get(..n).map(<[u8]>::to_vec).unwrap_or_default();
                if out
                    .send(Frame::Data { stream, data }.encode())
                    .await
                    .is_err()
                {
                    break;
                }
            }
        })
    };

    loop {
        tokio::select! {
            // The local socket hit EOF or an error.
            _ = &mut reader => break,
            event = inbound.recv() => match event {
                Some(Inbound::Data(data)) => {
                    let n = data.len() as u32;
                    if write.write_all(&data).await.is_err() {
                        break;
                    }
                    if out.send(Frame::Window { stream, credit: n }.encode()).await.is_err() {
                        break;
                    }
                }
                Some(Inbound::Window(n)) => credit.add_permits(n as usize),
                Some(Inbound::Close) | None => break,
                Some(Inbound::OpenOk | Inbound::OpenFail(_)) => {}
            },
        }
    }
    reader.abort();
    let _ = write.shutdown().await;
    let _ = out.send(Frame::Close { stream }.encode()).await;
}
