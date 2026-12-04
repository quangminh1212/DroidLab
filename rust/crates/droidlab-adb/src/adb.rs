//! Locating and running `adb`.

use std::fmt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug)]
pub enum AdbError {
    NotFound,
    Spawn(std::io::Error),
    /// `adb` ran but reported failure. Carries the combined output.
    Failed(String),
    Timeout(String),
    /// The caller asked the operation to stop.
    Cancelled,
    /// An argument was rejected before `adb` was run.
    Invalid(String),
}

impl fmt::Display for AdbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(
                f,
                "adb was not found (set ADB, ANDROID_HOME, or add platform-tools to PATH)"
            ),
            Self::Spawn(e) => write!(f, "could not run adb: {e}"),
            Self::Failed(m) => write!(f, "adb failed: {m}"),
            Self::Timeout(c) => write!(f, "timed out: {c}"),
            Self::Cancelled => write!(f, "cancelled"),
            Self::Invalid(m) => write!(f, "invalid argument: {m}"),
        }
    }
}
impl std::error::Error for AdbError {}

/// Seam for tests: anything that can run `adb <args>` and return its combined stdout+stderr.
pub trait AdbRunner {
    fn run(&self, args: &[&str]) -> Result<String, AdbError>;
}

/// Runs the real binary, headless on Windows (no console window).
pub struct ProcessRunner {
    pub path: PathBuf,
}

impl ProcessRunner {
    pub fn locate() -> Result<Self, AdbError> {
        locate_adb()
            .map(|path| Self { path })
            .ok_or(AdbError::NotFound)
    }
}

pub fn locate_adb() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(p) = std::env::var_os("ADB").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(root) = std::env::var_os(var) {
            let p = PathBuf::from(root).join("platform-tools").join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local)
            .join("Android")
            .join("Sdk")
            .join("platform-tools")
            .join(exe);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

impl AdbRunner for ProcessRunner {
    fn run(&self, args: &[&str]) -> Result<String, AdbError> {
        let mut cmd = Command::new(&self.path);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = cmd.output().map_err(AdbError::Spawn)?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        Ok(text)
    }
}

/// High level operations over any runner.
pub struct Adb<R: AdbRunner> {
    pub runner: R,
}

impl<R: AdbRunner> Adb<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }

    pub fn start_server(&self) -> Result<(), AdbError> {
        self.runner.run(&["start-server"]).map(|_| ())
    }

    /// `adb pair <host:port> <code>`.
    pub fn pair(&self, endpoint: &str, code: &str) -> Result<String, AdbError> {
        validate_endpoint(endpoint)?;
        validate_secret(code)?;
        let out = self.runner.run(&["pair", endpoint, code])?;
        if out.contains("Successfully paired") {
            Ok(out.trim().to_string())
        } else {
            Err(AdbError::Failed(out.trim().to_string()))
        }
    }

    /// `adb connect <host:port>`.
    pub fn connect(&self, endpoint: &str) -> Result<String, AdbError> {
        validate_endpoint(endpoint)?;
        let out = self.runner.run(&["connect", endpoint])?;
        let lower = out.to_ascii_lowercase();
        if lower.contains("connected to") || lower.contains("already connected") {
            Ok(out.trim().to_string())
        } else {
            Err(AdbError::Failed(out.trim().to_string()))
        }
    }

    pub fn disconnect(&self, endpoint: Option<&str>) -> Result<String, AdbError> {
        if let Some(e) = endpoint {
            validate_endpoint(e)?;
        }
        let out = match endpoint {
            Some(e) => self.runner.run(&["disconnect", e])?,
            None => self.runner.run(&["disconnect"])?,
        };
        Ok(out.trim().to_string())
    }

    pub fn mdns_services(&self) -> Result<Vec<crate::mdns::MdnsService>, AdbError> {
        let out = self.runner.run(&["mdns", "services"])?;
        Ok(crate::mdns::parse_services(&out))
    }

    /// `adb -s <serial> push <local> <remote>`.
    pub fn push(&self, serial: &str, local: &str, remote: &str) -> Result<(), AdbError> {
        validate_serial(serial)?;
        if local.is_empty() || local.starts_with('-') || remote.starts_with('-') {
            return Err(AdbError::Invalid(format!("bad push path: {local:?} -> {remote:?}")));
        }
        let out = self.runner.run(&["-s", serial, "push", local, remote])?;
        if out.contains("pushed") {
            Ok(())
        } else {
            Err(AdbError::Failed(out.trim().to_string()))
        }
    }

    /// `adb -s <serial> shell <command>`. The caller must quote anything it interpolates.
    pub fn shell(&self, serial: &str, command: &str) -> Result<String, AdbError> {
        validate_serial(serial)?;
        self.runner.run(&["-s", serial, "shell", command])
    }

    pub fn devices(&self) -> Result<Vec<Device>, AdbError> {
        let out = self.runner.run(&["devices", "-l"])?;
        Ok(parse_devices(&out))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub details: String,
}

impl Device {
    pub fn is_wireless(&self) -> bool {
        self.serial.contains(':') || self.serial.contains("_adb-tls-connect")
    }
}

pub fn parse_devices(out: &str) -> Vec<Device> {
    out.lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let serial = it.next()?.to_string();
            let state = it.next()?.to_string();
            if serial.starts_with('*') {
                return None; // "* daemon started successfully"
            }
            Some(Device {
                serial,
                state,
                details: it.collect::<Vec<_>>().join(" "),
            })
        })
        .collect()
}

/// `host:port` with a numeric port. Rejects anything that could be read as an `adb` flag
/// (a leading `-`) or smuggle extra arguments, because the value reaches a process argument list.
pub fn validate_endpoint(endpoint: &str) -> Result<(), AdbError> {
    let bad = || AdbError::Invalid(format!("not a host:port endpoint: {endpoint:?}"));
    let (host, port) = endpoint.rsplit_once(':').ok_or_else(bad)?;
    let host_ok = !host.is_empty()
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']' | '_'));
    let port_ok = !port.is_empty() && port.len() <= 5 && port.chars().all(|c| c.is_ascii_digit());
    if host_ok && port_ok {
        Ok(())
    } else {
        Err(bad())
    }
}

/// A pairing code or password: non-empty, no whitespace, not a flag.
pub fn validate_secret(code: &str) -> Result<(), AdbError> {
    if code.is_empty()
        || code.starts_with('-')
        || code.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(AdbError::Invalid(
            "pairing code must be non-empty text without spaces".into(),
        ));
    }
    Ok(())
}

/// A device serial as `adb devices` prints it: no flags, no whitespace.
pub fn validate_serial(serial: &str) -> Result<(), AdbError> {
    let ok = !serial.is_empty()
        && !serial.starts_with('-')
        && serial
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']' | '_'));
    if ok {
        Ok(())
    } else {
        Err(AdbError::Invalid(format!("not a device serial: {serial:?}")))
    }
}
