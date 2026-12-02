//! Binary stream frames: `[type: u8][stream: u32 BE][payload]`.

use std::fmt;

/// Largest DATA payload. Small enough that one stream cannot starve the others.
pub const MAX_PAYLOAD: usize = 16 * 1024;
/// Bytes a sender may have in flight on a stream before the receiver grants more.
pub const INITIAL_WINDOW: u32 = 256 * 1024;

const OPEN: u8 = 1;
const OPEN_OK: u8 = 2;
const OPEN_FAIL: u8 = 3;
const DATA: u8 = 4;
const CLOSE: u8 = 5;
const WINDOW: u8 = 6;

/// One multiplexer frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// Controller asks the agent to open a TCP connection to `port` on the phone.
    Open {
        /// Stream id, chosen by the controller.
        stream: u32,
        /// Port on the phone.
        port: u16,
    },
    /// The agent connected.
    OpenOk {
        /// Stream id.
        stream: u32,
    },
    /// The agent could not connect, or refused the port.
    OpenFail {
        /// Stream id.
        stream: u32,
        /// Human-readable reason.
        reason: String,
    },
    /// Stream bytes, at most [`MAX_PAYLOAD`].
    Data {
        /// Stream id.
        stream: u32,
        /// The bytes.
        data: Vec<u8>,
    },
    /// Either side is done with the stream. Closing is total, not half-close.
    Close {
        /// Stream id.
        stream: u32,
    },
    /// The receiver has written `credit` more bytes; the sender may send that many more.
    Window {
        /// Stream id.
        stream: u32,
        /// Additional bytes the sender may send.
        credit: u32,
    },
}

/// Why bytes are not a frame.
#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Shorter than the 5-byte header, or a fixed-size payload is the wrong length.
    Truncated,
    /// Unknown frame type.
    UnknownType(u8),
    /// DATA payload over [`MAX_PAYLOAD`].
    TooLarge,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated frame"),
            Self::UnknownType(t) => write!(f, "unknown frame type {t}"),
            Self::TooLarge => write!(f, "DATA payload too large"),
        }
    }
}
impl std::error::Error for FrameError {}

impl Frame {
    /// The stream this frame belongs to.
    #[must_use]
    pub fn stream(&self) -> u32 {
        match self {
            Self::Open { stream, .. }
            | Self::OpenOk { stream }
            | Self::OpenFail { stream, .. }
            | Self::Data { stream, .. }
            | Self::Close { stream }
            | Self::Window { stream, .. } => *stream,
        }
    }

    /// Serialises the frame.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let (kind, payload): (u8, Vec<u8>) = match self {
            Self::Open { port, .. } => (OPEN, port.to_be_bytes().to_vec()),
            Self::OpenOk { .. } => (OPEN_OK, Vec::new()),
            Self::OpenFail { reason, .. } => (OPEN_FAIL, reason.as_bytes().to_vec()),
            Self::Data { data, .. } => (DATA, data.clone()),
            Self::Close { .. } => (CLOSE, Vec::new()),
            Self::Window { credit, .. } => (WINDOW, credit.to_be_bytes().to_vec()),
        };
        let mut out = Vec::with_capacity(5 + payload.len());
        out.push(kind);
        out.extend_from_slice(&self.stream().to_be_bytes());
        out.extend_from_slice(&payload);
        out
    }

    /// Parses one frame.
    ///
    /// # Errors
    ///
    /// [`FrameError`] if the bytes are not a well-formed frame.
    pub fn decode(bytes: &[u8]) -> Result<Self, FrameError> {
        let head = bytes.get(..5).ok_or(FrameError::Truncated)?;
        let payload = bytes.get(5..).ok_or(FrameError::Truncated)?;
        let kind = *head.first().ok_or(FrameError::Truncated)?;
        let stream = u32::from_be_bytes(
            head.get(1..5)
                .and_then(|b| b.try_into().ok())
                .ok_or(FrameError::Truncated)?,
        );
        Ok(match kind {
            OPEN => Self::Open {
                stream,
                port: u16::from_be_bytes(payload.try_into().map_err(|_| FrameError::Truncated)?),
            },
            OPEN_OK => Self::OpenOk { stream },
            OPEN_FAIL => Self::OpenFail {
                stream,
                reason: String::from_utf8_lossy(payload).into_owned(),
            },
            DATA => {
                if payload.len() > MAX_PAYLOAD {
                    return Err(FrameError::TooLarge);
                }
                Self::Data {
                    stream,
                    data: payload.to_vec(),
                }
            }
            CLOSE => Self::Close { stream },
            WINDOW => Self::Window {
                stream,
                credit: u32::from_be_bytes(payload.try_into().map_err(|_| FrameError::Truncated)?),
            },
            other => return Err(FrameError::UnknownType(other)),
        })
    }
}
