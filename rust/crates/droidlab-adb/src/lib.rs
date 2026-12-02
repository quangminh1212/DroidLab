//! Cable-free ADB for a workstation (ADR-0006).
//!
//! This crate is the only place that spawns `adb`. It never reimplements the ADB wire protocol:
//! it drives the workstation's own ADB server through `adb pair`, `adb connect` and
//! `adb mdns services`, so that every other tool on the machine sees the phone as a normal
//! device afterwards.
//!
//! Two cable-free ways to pair, both relying on Android 11+ *Wireless debugging*:
//!
//! * **QR**: the workstation shows a QR code (`WIFI:T:ADB;S:<name>;P:<password>;;`). The user
//!   taps *Developer options -> Wireless debugging -> Pair device with QR code* on the phone and
//!   scans it. The phone then advertises a pairing service named `<name>` over mDNS and the
//!   workstation pairs with it using `<password>`. No typing.
//! * **Code**: the user reads the six digit code and `ip:port` from the phone's pairing dialog.

pub mod adb;
pub mod flow;
pub mod mdns;
pub mod qr;

pub use adb::{Adb, AdbError, AdbRunner, ProcessRunner};
pub use mdns::{MdnsService, ServiceKind};
