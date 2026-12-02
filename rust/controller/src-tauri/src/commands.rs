//! The Tauri command surface, and the logging the binary installs.
//!
//! # Why commands are a module and not `main.rs`
//!
//! Every command here is a plain function with a `Result` return type, and the Tauri attribute is
//! the only thing that makes it a command. Keeping them in the library means the tests can call
//! them directly: the *logic* of a command is testable without a window, and only the IPC plumbing
//! needs the runtime.
//!
//! # What a command may and may not do
//!
//! Commands translate between the UI's JSON and the controller's Rust types. They may not contain
//! protocol arithmetic — that is in `droidlab_protocol` — and they may not own a socket directly;
//! they go through [`crate::session`] and [`crate::transport`]. The exception is the handful that
//! are genuinely about the process rather than about a device, such as the version query below.

use serde::Serialize;
use tracing_subscriber::EnvFilter;

use crate::adb_bridge::{self, AdbState, AdbStatus, QrView};
use crate::{PROTOCOL_VERSION, SUPPORTED_VERSIONS};
use droidlab_adb::flow::{connect_any, pair_with_qr, Timing};
use droidlab_adb::qr::QrPairing;
use droidlab_adb::{Adb, ProcessRunner};
use tauri::State;

/// One entry in the device list, as the UI sees it.
///
/// A view model rather than a protocol type. The discovery layer produces a
/// `droidlab_protocol::discovery::TxtFields`; this is what the UI is allowed to know, which is
/// deliberately less — an advertisement's raw TXT map is not something a view should render
/// directly, and keeping the two apart means a change to the advertisement cannot change what the
/// UI receives without someone deciding to change it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeviceView {
    /// The device's display name, from the advertisement.
    pub name: String,
    /// The host the agent was seen at.
    pub host: String,
    /// The port the agent's listener is on.
    pub port: u16,
    /// The protocol version the advertisement claims.
    pub version: u16,
    /// Whether this controller has a stored pairing for the device.
    pub paired: bool,
}

/// What the UI shows as the controller's own identity and capabilities.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ControllerInfo {
    /// The protocol version this build speaks.
    pub protocol_version: u16,
    /// Every protocol version this build accepts.
    pub supported_versions: Vec<u16>,
    /// The controller's version, from the package manifest.
    pub controller_version: String,
}

/// Installs the tracing subscriber the whole process logs through.
///
/// Idempotent-safe by using `try_init`, which returns an error rather than panicking if a
/// subscriber is already installed. That matters because tests install one too, and a second call
/// panicking would make the first test to run poison every later one.
///
/// The default level is `info`, and `RUST_LOG` overrides it. The default is not `debug` because a
/// mirror session logs a frame per input event, and a default that floods the console is a default
/// users turn off entirely — which then hides the `warn` lines that matter.
pub fn install_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _already_installed = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// Returns the controller's identity and the protocol versions it speaks.
///
/// The first command the UI calls, and the one that lets the window say what it is before any
/// device is involved. It exists in M2 mainly to prove the IPC bridge works end to end with real
/// data rather than a spike's placeholder.
#[tauri::command]
#[must_use]
pub fn controller_info() -> ControllerInfo {
    ControllerInfo {
        protocol_version: PROTOCOL_VERSION,
        supported_versions: SUPPORTED_VERSIONS.to_vec(),
        controller_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Runs `work` on a blocking thread with a located `adb`. `adb` calls block for seconds, so they
/// must not run on the async runtime that serves the UI.
async fn with_adb<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(Adb<ProcessRunner>) -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let runner = ProcessRunner::locate().map_err(|e| e.to_string())?;
        work(Adb::new(runner))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What the phone panel shows: devices known to ADB and phones visible on the network.
#[tauri::command]
pub async fn adb_status() -> AdbStatus {
    let located = tauri::async_runtime::spawn_blocking(|| match ProcessRunner::locate() {
        Ok(runner) => adb_bridge::status(&Adb::new(runner)),
        Err(e) => adb_bridge::status_without_adb(&e.to_string()),
    })
    .await;
    located.unwrap_or_else(|e| adb_bridge::status_without_adb(&e.to_string()))
}

/// Creates a QR pairing, remembers it, and returns the matrix to draw.
#[tauri::command]
pub fn adb_pair_qr_start(state: State<'_, AdbState>) -> Result<QrView, String> {
    let qr = QrPairing::generate();
    let view = adb_bridge::qr_view(&qr);
    state.begin(qr)?;
    Ok(view)
}

/// Waits (up to `timeout_secs`, default 120) for the phone to scan, then pairs and connects.
/// Returns the connected `host:port`.
#[tauri::command]
pub async fn adb_pair_qr_wait(
    state: State<'_, AdbState>,
    timeout_secs: Option<u64>,
) -> Result<String, String> {
    let (qr, cancel) = state.take()?;
    let secs = timeout_secs.unwrap_or(120).clamp(5, 600);
    with_adb(move |adb| {
        let mut timing = Timing::secs(secs);
        timing.cancel = Some(cancel);
        pair_with_qr(&adb, &qr, &timing).map_err(|e| e.to_string())
    })
    .await
}

/// Stops a QR wait that is in progress.
#[tauri::command]
pub fn adb_pair_qr_cancel(state: State<'_, AdbState>) {
    state.cancel();
}

/// Pairs with the six-digit code shown on the phone, then connects.
#[tauri::command]
pub async fn adb_pair_code(endpoint: String, code: String) -> Result<String, String> {
    with_adb(move |adb| {
        adb.pair(&endpoint, &code).map_err(|e| e.to_string())?;
        connect_any(&adb, &Timing::secs(15)).map_err(|e| e.to_string())
    })
    .await
}

/// Connects to `endpoint`, or to any paired phone advertising wireless debugging.
#[tauri::command]
pub async fn adb_connect(endpoint: Option<String>) -> Result<String, String> {
    with_adb(move |adb| match endpoint.as_deref().filter(|e| !e.is_empty()) {
        Some(e) => adb.connect(e).map_err(|err| err.to_string()),
        None => connect_any(&adb, &Timing::secs(10)).map_err(|e| e.to_string()),
    })
    .await
}

/// Disconnects `endpoint`, or every wireless device.
#[tauri::command]
pub async fn adb_disconnect(endpoint: Option<String>) -> Result<String, String> {
    with_adb(move |adb| {
        adb.disconnect(endpoint.as_deref().filter(|e| !e.is_empty())).map_err(|e| e.to_string())
    })
    .await
}

/// Starts the controller window.
///
/// # Errors
///
/// Returns Tauri's error if the window cannot be created. In practice this means the WebView2
/// runtime is missing, which is the one deployment prerequisite this application has.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(AdbState::default())
        .invoke_handler(tauri::generate_handler![
            controller_info,
            adb_status,
            adb_pair_qr_start,
            adb_pair_qr_wait,
            adb_pair_qr_cancel,
            adb_pair_code,
            adb_connect,
            adb_disconnect
        ])
        .run(tauri::generate_context!())
}
