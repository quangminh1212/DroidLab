//! The cable-free ADB surface the UI sees.
//!
//! Everything that runs `adb` lives in the `droidlab-adb` crate (ADR-0006); this module only turns
//! its results into view models and owns the one piece of state the UI needs between calls: the
//! QR pairing that is currently waiting for a phone to scan it.
//!
//! The functions here are generic over [`AdbRunner`], so the tests drive them with a scripted fake
//! and no phone, and the Tauri commands in [`crate::commands`] are thin wrappers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use droidlab_adb::mdns::ServiceKind;
use droidlab_adb::qr::QrPairing;
use droidlab_adb::{Adb, AdbRunner};
use serde::Serialize;

/// One `adb devices -l` row.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeviceRow {
    /// The serial, which for a wireless device is its `ip:port`.
    pub serial: String,
    /// `device`, `offline`, `unauthorized`, ...
    pub state: String,
    /// The trailing `product:... model:...` text.
    pub details: String,
    /// Whether the serial looks like a network endpoint rather than a USB serial.
    pub wireless: bool,
}

/// One phone seen on the network by `adb mdns services`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ServiceRow {
    /// The mDNS instance name.
    pub name: String,
    /// `pairing`, `connect` or `legacy`.
    pub kind: &'static str,
    /// `host:port`.
    pub endpoint: String,
}

/// Everything the "Phone" panel renders.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct AdbStatus {
    /// Whether an `adb` binary was found at all.
    pub adb_found: bool,
    /// Devices the ADB server currently knows.
    pub devices: Vec<DeviceRow>,
    /// Phones advertising wireless debugging or a pairing dialog.
    pub services: Vec<ServiceRow>,
    /// Why the status is incomplete, when it is.
    pub error: Option<String>,
}

/// A QR code for the UI to draw. It deliberately carries the matrix and the public name but not
/// the password: the password is already inside the matrix, and the UI has no use for it as text.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct QrView {
    /// Modules per side, without a quiet zone.
    pub size: usize,
    /// Row-major, `true` for a dark module. `size * size` entries.
    pub modules: Vec<bool>,
    /// The mDNS name the phone will advertise once it has scanned the code.
    pub name: String,
}

/// Reads the ADB server's view of the world. Never fails: a problem becomes `error`, because the
/// panel should still render and say what is wrong.
pub fn status<R: AdbRunner>(adb: &Adb<R>) -> AdbStatus {
    let mut out = AdbStatus {
        adb_found: true,
        ..AdbStatus::default()
    };
    match adb.devices() {
        Ok(devices) => {
            out.devices = devices
                .into_iter()
                .map(|d| {
                    let wireless = d.is_wireless();
                    DeviceRow {
                        serial: d.serial,
                        state: d.state,
                        details: d.details,
                        wireless,
                    }
                })
                .collect();
        }
        Err(error) => out.error = Some(error.to_string()),
    }
    match adb.mdns_services() {
        Ok(services) => {
            out.services = services
                .into_iter()
                .map(|s| ServiceRow {
                    name: s.name,
                    kind: match s.kind {
                        ServiceKind::Pairing => "pairing",
                        ServiceKind::Connect => "connect",
                        ServiceKind::Legacy => "legacy",
                    },
                    endpoint: s.endpoint,
                })
                .collect();
        }
        Err(error) => {
            if out.error.is_none() {
                out.error = Some(error.to_string());
            }
        }
    }
    out
}

/// The status to show when no `adb` binary exists.
#[must_use]
pub fn status_without_adb(reason: &str) -> AdbStatus {
    AdbStatus {
        adb_found: false,
        error: Some(reason.to_owned()),
        ..AdbStatus::default()
    }
}

/// Converts a pairing into what the UI draws.
#[must_use]
pub fn qr_view(qr: &QrPairing) -> QrView {
    let (size, modules) = qr.matrix();
    QrView {
        size,
        modules,
        name: qr.name.clone(),
    }
}

/// A QR matrix for arbitrary text, for the relay invite.
///
/// # Errors
///
/// If the text does not fit a QR code.
pub fn qr_matrix(text: &str) -> Result<(usize, Vec<bool>), String> {
    droidlab_adb::qr::matrix_of(text)
}

/// The QR pairing that is waiting for a scan, and the flag that stops that wait.
///
/// One pairing at a time: starting a second one cancels the first, because two live QR codes would
/// leave the user guessing which one the phone scanned. The flag outlives [`AdbState::take`] so a
/// wait that has already started can still be cancelled.
#[derive(Default)]
pub struct AdbState {
    pairing: Mutex<Option<QrPairing>>,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
}

const POISONED: &str = "pairing state is poisoned";

impl AdbState {
    /// Installs a fresh pairing and cancels any earlier one.
    ///
    /// # Errors
    ///
    /// Returns a message if a state lock is poisoned.
    pub fn begin(&self, qr: QrPairing) -> Result<(), String> {
        let mut flag = self.cancel.lock().map_err(|_| POISONED.to_owned())?;
        if let Some(old) = flag.take() {
            old.store(true, Ordering::Relaxed);
        }
        *flag = Some(Arc::new(AtomicBool::new(false)));
        *self.pairing.lock().map_err(|_| POISONED.to_owned())? = Some(qr);
        Ok(())
    }

    /// Takes the pending pairing for waiting on, with the flag that cancels the wait.
    ///
    /// # Errors
    ///
    /// Returns a message if there is none, or a lock is poisoned.
    pub fn take(&self) -> Result<(QrPairing, Arc<AtomicBool>), String> {
        let qr = self
            .pairing
            .lock()
            .map_err(|_| POISONED.to_owned())?
            .take()
            .ok_or_else(|| "no QR pairing is in progress".to_owned())?;
        let flag = self
            .cancel
            .lock()
            .map_err(|_| POISONED.to_owned())?
            .clone()
            .ok_or_else(|| "no QR pairing is in progress".to_owned())?;
        Ok((qr, flag))
    }

    /// Stops the pending or running wait, if any.
    pub fn cancel(&self) {
        if let Ok(mut flag) = self.cancel.lock() {
            if let Some(f) = flag.take() {
                f.store(true, Ordering::Relaxed);
            }
        }
        if let Ok(mut qr) = self.pairing.lock() {
            qr.take();
        }
    }
}
