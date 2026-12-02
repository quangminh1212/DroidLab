//! The ADB view models and the pairing state, against a scripted fake `adb`.

use droidlab_adb::qr::QrPairing;
use droidlab_adb::{Adb, AdbError, AdbRunner};
use droidlab_controller::adb_bridge::{qr_view, status, AdbState};
use std::sync::atomic::Ordering;

struct Fake;
impl AdbRunner for Fake {
    fn run(&self, args: &[&str]) -> Result<String, AdbError> {
        Ok(match args {
            ["devices", "-l"] => {
                "List of devices attached\n10.0.0.7:38000\tdevice model:Pixel\nR58\tunauthorized\n"
                    .into()
            }
            ["mdns", "services"] => "p1	_adb-tls-pairing._tcp	10.0.0.7:4000
"
            .into(),
            _ => String::new(),
        })
    }
}

struct Broken;
impl AdbRunner for Broken {
    fn run(&self, _: &[&str]) -> Result<String, AdbError> {
        Err(AdbError::Failed("boom".into()))
    }
}

#[test]
fn status_maps_devices_and_services() {
    let s = status(&Adb::new(Fake));
    assert!(s.adb_found && s.error.is_none());
    assert_eq!(s.devices.len(), 2);
    assert!(s.devices[0].wireless && !s.devices[1].wireless);
    assert_eq!(s.services.len(), 1);
    assert_eq!(s.services[0].kind, "pairing");
}

#[test]
fn status_reports_errors_instead_of_failing() {
    let s = status(&Adb::new(Broken));
    assert!(s.error.is_some_and(|e| e.contains("boom")));
}

#[test]
fn qr_view_is_square_and_hides_the_password() {
    let qr = QrPairing::generate();
    let v = qr_view(&qr);
    assert_eq!(v.modules.len(), v.size * v.size);
    let json = serde_json::to_string(&v).unwrap();
    assert!(!json.contains(&qr.password));
}

#[test]
fn new_pairing_cancels_the_old_one_and_cancel_survives_take() {
    let st = AdbState::default();
    st.begin(QrPairing::generate()).unwrap();
    let (_, first) = st.take().unwrap();
    st.begin(QrPairing::generate()).unwrap();
    assert!(first.load(Ordering::Relaxed), "old wait must be cancelled");
    let (_, second) = st.take().unwrap();
    assert!(!second.load(Ordering::Relaxed));
    st.cancel();
    assert!(
        second.load(Ordering::Relaxed),
        "cancel must reach a wait already running"
    );
    assert!(st.take().is_err());
}
