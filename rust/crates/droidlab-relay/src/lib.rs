//! The controller half of DLRELAY/1.
//!
//! The phone app and this crate both dial out to a Cloudflare Worker (`cloudflare/relay`), which
//! pairs them and copies frames between the two sockets. Over that link we multiplex TCP streams:
//! a local listener on `127.0.0.1` stands in for a port on the phone, so the workstation's own
//! `adb` can `pair` and `connect` to `127.0.0.1:<port>` exactly as if the phone were on the LAN.
//! ADB's TLS runs end to end through the relay, which can neither read nor alter it.

#![forbid(unsafe_code)]

pub mod mux;
mod pump;
pub mod session;

pub use mux::{Frame, FrameError, INITIAL_WINDOW, MAX_PAYLOAD};
pub use pump::{pump, Inbound};
pub use session::{Invite, Remote, RemoteState, Service};
