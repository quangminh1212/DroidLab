//! The flows against a scripted fake `adb`, so no phone is needed.

use droidlab_adb::adb::{parse_devices, Adb, AdbError, AdbRunner};
use droidlab_adb::flow::{connect_any, pair_with_qr, Timing};
use droidlab_adb::mdns::{parse_services, ServiceKind};
use droidlab_adb::qr::QrPairing;
use std::cell::RefCell;
use std::time::Duration;

struct Fake {
    calls: RefCell<Vec<String>>,
    mdns: RefCell<Vec<String>>, // successive `mdns services` outputs; last one repeats
    pair_reply: String,
    connect_reply: String,
}

impl AdbRunner for Fake {
    fn run(&self, args: &[&str]) -> Result<String, AdbError> {
        self.calls.borrow_mut().push(args.join(" "));
        Ok(match args {
            ["mdns", "services"] => {
                let mut q = self.mdns.borrow_mut();
                if q.len() > 1 {
                    q.remove(0)
                } else {
                    q[0].clone()
                }
            }
            ["pair", ..] => self.pair_reply.clone(),
            ["connect", ..] => self.connect_reply.clone(),
            _ => String::new(),
        })
    }
}

fn fast() -> Timing {
    Timing {
        total: Duration::from_millis(50),
        interval: Duration::from_millis(1),
        cancel: None,
    }
}

fn fake(mdns: Vec<String>, pair: &str, connect: &str) -> Adb<Fake> {
    Adb::new(Fake {
        calls: RefCell::new(vec![]),
        mdns: RefCell::new(mdns),
        pair_reply: pair.into(),
        connect_reply: connect.into(),
    })
}

#[test]
fn parses_mdns_output() {
    let out = "List of discovered mdns services\n\
               adb-ABC-xyz\t_adb-tls-connect._tcp\t192.168.1.5:37123\n\
               studio-q\t_adb-tls-pairing._tcp\t192.168.1.5:41111\n\
               printer\t_ipp._tcp\t192.168.1.9:631\n";
    let s = parse_services(out);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].kind, ServiceKind::Connect);
    assert_eq!(s[1].kind, ServiceKind::Pairing);
    assert_eq!(s[1].endpoint, "192.168.1.5:41111");
}

#[test]
fn parses_devices_and_flags_wireless() {
    let out = "* daemon started successfully\nList of devices attached\n\
               192.168.1.5:37123\tdevice product:x model:Note_8\nR58M\tunauthorized\n";
    let d = parse_devices(out);
    assert_eq!(d.len(), 2);
    assert!(d[0].is_wireless() && !d[1].is_wireless());
    assert_eq!(d[1].state, "unauthorized");
}

#[test]
fn qr_payload_matches_android_format_and_is_fresh() {
    let a = QrPairing::generate();
    let b = QrPairing::generate();
    assert_ne!(a.password, b.password);
    assert_eq!(
        a.payload(),
        format!("WIFI:T:ADB;S:{};P:{};;", a.name, a.password)
    );
    assert_eq!(a.password.len(), 12);
    assert!(!a.render().is_empty());
}

#[test]
fn qr_flow_waits_for_our_name_pairs_then_connects() {
    let qr = QrPairing::generate();
    let ours = format!("{}\t_adb-tls-pairing._tcp\t10.0.0.7:40001\n", qr.name);
    let other = "someone-else\t_adb-tls-pairing._tcp\t10.0.0.8:40002\n".to_string();
    let connect = "adb-1\t_adb-tls-connect._tcp\t10.0.0.7:38000\n".to_string();
    let adb = fake(
        vec![
            other.clone(),
            format!("{other}{ours}"),
            format!("{ours}{connect}"),
        ],
        "Successfully paired to 10.0.0.7:40001 [guid=adb-1]",
        "connected to 10.0.0.7:38000",
    );
    let ep = pair_with_qr(&adb, &qr, &fast()).unwrap();
    assert_eq!(ep, "10.0.0.7:38000");
    let calls = adb.runner.calls.borrow().join("|");
    assert!(calls.contains(&format!("pair 10.0.0.7:40001 {}", qr.password)));
    assert!(
        !calls.contains("10.0.0.8"),
        "must not pair with someone else's phone"
    );
}

#[test]
fn qr_flow_times_out_when_never_scanned() {
    let qr = QrPairing::generate();
    let adb = fake(vec!["".into()], "", "");
    let err = pair_with_qr(&adb, &qr, &fast()).unwrap_err();
    assert!(err.to_string().contains("never scanned"));
}

#[test]
fn wrong_password_is_reported_not_swallowed() {
    let qr = QrPairing::generate();
    let ours = format!("{}\t_adb-tls-pairing._tcp\t10.0.0.7:40001\n", qr.name);
    let adb = fake(
        vec![ours],
        "Failed: Wrong password or connection was dropped.",
        "",
    );
    assert!(pair_with_qr(&adb, &qr, &fast())
        .unwrap_err()
        .to_string()
        .contains("Wrong password"));
}

#[test]
fn connect_any_explains_when_nothing_is_advertising() {
    let adb = fake(vec!["".into()], "", "");
    let err = connect_any(&adb, &fast()).unwrap_err().to_string();
    assert!(err.contains("advertising wireless debugging"));
}

#[test]
fn connect_any_skips_a_failing_endpoint() {
    let mdns =
        "a\t_adb-tls-connect._tcp\t10.0.0.1:1\nb\t_adb-tls-connect._tcp\t10.0.0.2:2\n".to_string();
    struct Sel(Fake);
    impl AdbRunner for Sel {
        fn run(&self, args: &[&str]) -> Result<String, AdbError> {
            if args == ["connect", "10.0.0.1:1"] {
                return Ok("failed to connect to 10.0.0.1:1".into());
            }
            self.0.run(args)
        }
    }
    let inner = Fake {
        calls: RefCell::new(vec![]),
        mdns: RefCell::new(vec![mdns]),
        pair_reply: "".into(),
        connect_reply: "connected to 10.0.0.2:2".into(),
    };
    let adb = Adb::new(Sel(inner));
    assert_eq!(connect_any(&adb, &fast()).unwrap(), "10.0.0.2:2");
}

#[test]
fn rejects_endpoints_that_could_be_adb_flags() {
    let adb = fake(vec!["".into()], "", "");
    for bad in [
        "-a:1",
        "--help:5555",
        "host",
        "host:",
        "host:abc",
        "a b:1",
        "x:123456",
    ] {
        assert!(
            matches!(adb.connect(bad), Err(AdbError::Invalid(_))),
            "{bad}"
        );
    }
    assert!(matches!(
        adb.pair("10.0.0.1:1", "-x"),
        Err(AdbError::Invalid(_))
    ));
    assert!(matches!(
        adb.pair("10.0.0.1:1", "12 34"),
        Err(AdbError::Invalid(_))
    ));
    assert!(
        adb.runner.calls.borrow().is_empty(),
        "nothing may reach adb"
    );
}

#[test]
fn cancel_stops_a_qr_wait() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    let qr = QrPairing::generate();
    let adb = fake(vec!["".into()], "", "");
    let flag = Arc::new(AtomicBool::new(true));
    let t = Timing {
        total: Duration::from_secs(30),
        interval: Duration::from_millis(1),
        cancel: Some(flag),
    };
    assert!(matches!(
        pair_with_qr(&adb, &qr, &t),
        Err(AdbError::Cancelled)
    ));
}

#[test]
fn matrix_is_square() {
    let (w, m) = QrPairing::generate().matrix();
    assert_eq!(m.len(), w * w);
    assert!(m.iter().any(|&d| d));
}
