//! The pairing and connection flows, written against `AdbRunner` so they run without a phone.

use crate::adb::{Adb, AdbError, AdbRunner};
use crate::mdns::{MdnsService, ServiceKind};
use crate::qr::QrPairing;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Timing {
    pub total: Duration,
    pub interval: Duration,
    /// Set from another thread to abort a wait.
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Timing {
    fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Relaxed))
    }

    pub fn secs(total: u64) -> Self {
        Self {
            total: Duration::from_secs(total),
            interval: Duration::from_millis(1000),
            cancel: None,
        }
    }
}

/// Poll mDNS until `pick` returns a service or time runs out.
pub fn wait_for<R: AdbRunner>(
    adb: &Adb<R>,
    timing: &Timing,
    mut pick: impl FnMut(&[MdnsService]) -> Option<MdnsService>,
) -> Result<Option<MdnsService>, AdbError> {
    let start = Instant::now();
    loop {
        if timing.cancelled() {
            return Err(AdbError::Cancelled);
        }
        if let Some(s) = pick(&adb.mdns_services()?) {
            return Ok(Some(s));
        }
        if start.elapsed() >= timing.total {
            return Ok(None);
        }
        std::thread::sleep(timing.interval);
    }
}

/// QR flow: wait for the phone to advertise our pairing name, pair, then connect.
/// Returns the endpoint that is now an ADB target.
pub fn pair_with_qr<R: AdbRunner>(
    adb: &Adb<R>,
    qr: &QrPairing,
    timing: &Timing,
) -> Result<String, AdbError> {
    let svc = wait_for(adb, timing, |all| {
        all.iter()
            .find(|s| s.kind == ServiceKind::Pairing && s.name == qr.name)
            .cloned()
    })?
    .ok_or_else(|| AdbError::Timeout("the phone never scanned the QR code".into()))?;
    adb.pair(&svc.endpoint, &qr.password)?;
    connect_any(adb, timing)
}

/// Connect to whatever paired phone is advertising `_adb-tls-connect`. Tries each in turn.
pub fn connect_any<R: AdbRunner>(adb: &Adb<R>, timing: &Timing) -> Result<String, AdbError> {
    let mut tried: Vec<String> = Vec::new();
    let start = Instant::now();
    loop {
        if timing.cancelled() {
            return Err(AdbError::Cancelled);
        }
        for s in adb
            .mdns_services()?
            .into_iter()
            .filter(|s| s.kind == ServiceKind::Connect)
        {
            match adb.connect(&s.endpoint) {
                Ok(_) => return Ok(s.endpoint),
                Err(e) => tried.push(format!("{}: {e}", s.endpoint)),
            }
        }
        if start.elapsed() >= timing.total {
            let detail = if tried.is_empty() {
                "no phone is advertising wireless debugging; is it enabled and on this network?"
                    .into()
            } else {
                tried.join("; ")
            };
            return Err(AdbError::Timeout(detail));
        }
        std::thread::sleep(timing.interval);
    }
}
