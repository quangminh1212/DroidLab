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
use droidlab_relay::{Invite, Remote, RemoteState};
use crate::transfer::{self, ProgressView, SendRequest, SendSlot};
use std::sync::Mutex;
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
    with_adb(
        move |adb| match endpoint.as_deref().filter(|e| !e.is_empty()) {
            Some(e) => adb.connect(e).map_err(|err| err.to_string()),
            None => connect_any(&adb, &Timing::secs(10)).map_err(|e| e.to_string()),
        },
    )
    .await
}

/// Disconnects `endpoint`, or every wireless device.
#[tauri::command]
pub async fn adb_disconnect(endpoint: Option<String>) -> Result<String, String> {
    with_adb(move |adb| {
        adb.disconnect(endpoint.as_deref().filter(|e| !e.is_empty()))
            .map_err(|e| e.to_string())
    })
    .await
}

/// The active relay session, if any. One at a time: a second `remote_start` replaces the first.
#[derive(Default)]
pub struct RemoteSlot(Mutex<Option<Remote>>);

/// What `remote_start` returns: the QR for the phone to scan.
#[derive(Debug, Serialize)]
pub struct RemoteInvite {
    /// Modules per side.
    pub size: usize,
    /// Row-major dark modules.
    pub modules: Vec<bool>,
}

fn with_remote<T>(
    slot: &RemoteSlot,
    f: impl FnOnce(&Remote) -> Result<T, String>,
) -> Result<T, String> {
    let guard = slot
        .0
        .lock()
        .map_err(|_| "remote state is poisoned".to_owned())?;
    f(guard
        .as_ref()
        .ok_or_else(|| "remote access is not started".to_owned())?)
}

/// Opens a relay room on `relay_url` and returns the QR the phone app scans.
#[tauri::command]
pub async fn remote_start(
    slot: State<'_, RemoteSlot>,
    relay_url: String,
) -> Result<RemoteInvite, String> {
    let url = relay_url.trim();
    if !(url.starts_with("wss://")
        || url.starts_with("ws://127.0.0.1")
        || url.starts_with("ws://localhost"))
    {
        return Err("the relay URL must start with wss://".to_owned());
    }
    let invite = Invite::generate(url)?;
    let (size, modules) = adb_bridge::qr_matrix(&invite.payload())?;
    let remote = Remote::start(&invite);
    let mut guard = slot
        .0
        .lock()
        .map_err(|_| "remote state is poisoned".to_owned())?;
    *guard = Some(remote); // dropping the previous session stops it
    Ok(RemoteInvite { size, modules })
}

/// The relay link state: is the relay up, is the phone there, which ports it advertises.
#[tauri::command]
pub fn remote_state(slot: State<'_, RemoteSlot>) -> Option<RemoteState> {
    slot.0
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(Remote::state))
}

/// Pairs with the code on the phone through the relay, then connects.
#[tauri::command]
pub async fn remote_pair(slot: State<'_, RemoteSlot>, code: String) -> Result<String, String> {
    let (pair_port, connect_port) = with_remote(&slot, |r| {
        let s = r.state();
        let find = |kind: &str| s.services.iter().find(|x| x.kind == kind).map(|x| x.port);
        Ok((find("pairing"), find("connect")))
    })?;
    let pair_port = pair_port.ok_or("the phone is not showing a pairing dialog (Wireless debugging → Pair device with pairing code)")?;
    let local_pair = remote_forward(&slot, pair_port).await?;
    let pair_endpoint = format!("127.0.0.1:{local_pair}");
    with_adb(move |adb| {
        adb.pair(&pair_endpoint, &code)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await?;
    // The connect port only exists once wireless debugging is on; fall back to waiting for it.
    let _ = connect_port;
    remote_connect(slot).await
}

async fn remote_forward(slot: &RemoteSlot, port: u16) -> Result<u16, String> {
    let fut = {
        let guard = slot
            .0
            .lock()
            .map_err(|_| "remote state is poisoned".to_owned())?;
        let remote = guard
            .as_ref()
            .ok_or_else(|| "remote access is not started".to_owned())?;
        remote.forward_handle(port)
    };
    fut.await
}

/// Connects the workstation's `adb` to the phone through the relay.
#[tauri::command]
pub async fn remote_connect(slot: State<'_, RemoteSlot>) -> Result<String, String> {
    let port = with_remote(&slot, |r| {
        r.state()
            .services
            .iter()
            .find(|x| x.kind == "connect")
            .map(|x| x.port)
            .ok_or_else(|| "the phone is not advertising wireless debugging yet".to_owned())
    })?;
    let local = remote_forward(&slot, port).await?;
    let endpoint = format!("127.0.0.1:{local}");
    with_adb(move |adb| adb.connect(&endpoint).map_err(|e| e.to_string())).await
}

/// Ends the relay session and closes the forwarded ports.
#[tauri::command]
pub fn remote_stop(slot: State<'_, RemoteSlot>) {
    if let Ok(mut g) = slot.0.lock() {
        g.take();
    }
}

/// Starts sending files to phones; returns at once, progress comes from [`send_progress`].
///
/// # Errors
///
/// If no phone is picked, a serial is malformed, a send is running, or the files cannot be planned.
#[tauri::command]
pub fn send_start(slot: State<'_, SendSlot>, request: SendRequest) -> Result<(), String> {
    if request.serials.is_empty() {
        return Err("pick at least one phone".to_owned());
    }
    for s in &request.serials {
        droidlab_adb::adb::validate_serial(s).map_err(|e| e.to_string())?;
    }
    if slot.0.lock().map_err(|e| e.to_string())?.running {
        return Err("a send is already running".to_owned());
    }
    let items = transfer::plan(&request.paths)?;
    let runner = ProcessRunner::locate().map_err(|e| e.to_string())?;
    let slot = slot.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        transfer::send(&Adb::new(runner), &request, &items, &slot);
    });
    Ok(())
}

/// The state of the current or last send.
#[tauri::command]
pub fn send_progress(slot: State<'_, SendSlot>) -> ProgressView {
    slot.0.lock().map(|g| g.clone()).unwrap_or_default()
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
        .manage(RemoteSlot::default())
        .manage(SendSlot::default())
        .invoke_handler(tauri::generate_handler![
            controller_info,
            adb_status,
            adb_pair_qr_start,
            adb_pair_qr_wait,
            adb_pair_qr_cancel,
            adb_pair_code,
            adb_connect,
            adb_disconnect,
            remote_start,
            remote_state,
            remote_pair,
            remote_connect,
            remote_stop,
            send_start,
            send_progress
        ])
        .run(tauri::generate_context!())
}
