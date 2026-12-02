use droidlab_adb::adb::{Adb, ProcessRunner};
use droidlab_adb::flow::{self, Timing};
use droidlab_adb::qr::QrPairing;
use std::process::ExitCode;

const HELP: &str = "droidlab-adb: use adb with an Android phone, no cable

USAGE:
  droidlab-adb pair-qr [--timeout SECS]   show a QR code; scan it on the phone
  droidlab-adb pair <ip:port> <code>      pair with the 6-digit code from the phone
  droidlab-adb connect [<ip:port>]        connect to a paired phone (auto-discovers if omitted)
  droidlab-adb status                     wireless devices and discovered phones
  droidlab-adb disconnect [<ip:port>]

On the phone: Settings > Developer options > Wireless debugging (Android 11+).
For pair-qr choose 'Pair device with QR code'.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let adb = Adb::new(ProcessRunner::locate()?);
    adb.start_server()?;
    let timeout = args
        .iter()
        .position(|a| a == "--timeout")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(120);
    match args.first().map(String::as_str) {
        Some("pair-qr") => {
            let qr = QrPairing::generate();
            println!("{}", qr.render());
            println!(
                "On the phone: Developer options > Wireless debugging > Pair device with QR code."
            );
            let ep = flow::pair_with_qr(&adb, &qr, &Timing::secs(timeout))?;
            println!("Connected: {ep}");
        }
        Some("pair") => {
            let (Some(ep), Some(code)) = (args.get(1), args.get(2)) else {
                return Err("usage: pair <ip:port> <code>".into());
            };
            println!("{}", adb.pair(ep, code)?);
            println!("Connected: {}", flow::connect_any(&adb, &Timing::secs(30))?);
        }
        Some("connect") => match args.get(1).filter(|a| !a.starts_with("--")) {
            Some(ep) => println!("{}", adb.connect(ep)?),
            None => println!("Connected: {}", flow::connect_any(&adb, &Timing::secs(30))?),
        },
        Some("status") => {
            for d in adb.devices()? {
                let w = if d.is_wireless() { "  [wireless]" } else { "" };
                println!("{:<32} {:<12} {}{}", d.serial, d.state, d.details, w);
            }
            for s in adb.mdns_services()? {
                println!("mdns {:?} {} {}", s.kind, s.name, s.endpoint);
            }
        }
        Some("disconnect") => println!("{}", adb.disconnect(args.get(1).map(String::as_str))?),
        _ => println!("{HELP}"),
    }
    Ok(())
}
