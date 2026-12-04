//! Sending posting material (images, videos, a caption) to phones over ADB.
//!
//! The phone owner publishes from the device; this only puts the files where the Gallery shows
//! them. Everything is generic over [`AdbRunner`] so the tests need no phone.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use droidlab_adb::{Adb, AdbRunner};
use serde::{Deserialize, Serialize};

/// Where batches land on the phone. `Pictures` is indexed by the Gallery on every Android 11+ build.
pub const REMOTE_ROOT: &str = "/sdcard/Pictures/DroidLab";
/// Upper bound on files in one batch, so a mistaken drop of a whole drive cannot run for hours.
pub const MAX_FILES: usize = 500;

/// What the UI asks for.
#[derive(Debug, Clone, Deserialize)]
pub struct SendRequest {
    /// Files and folders on this computer.
    pub paths: Vec<String>,
    /// Text to leave next to the files as `caption.txt`. Blank means none.
    pub caption: String,
    /// Folder name on the phone, under [`REMOTE_ROOT`].
    pub folder: String,
    /// Device serials to send to.
    pub serials: Vec<String>,
}

/// One device's outcome.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeviceResult {
    /// The serial.
    pub serial: String,
    /// Files pushed.
    pub ok: usize,
    /// Files that failed.
    pub failed: usize,
    /// First failure, if any.
    pub error: Option<String>,
}

/// What the UI polls.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct ProgressView {
    /// A send is in progress.
    pub running: bool,
    /// Files pushed so far, summed over devices.
    pub done: usize,
    /// Files to push in total, summed over devices.
    pub total: usize,
    /// Final results, once finished.
    pub results: Option<Vec<DeviceResult>>,
}

/// Shared between the sender thread and the polling command.
#[derive(Default, Clone)]
pub struct SendSlot(pub Arc<Mutex<ProgressView>>);

/// A file to push: where it is, and its path below the batch folder on the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Local file.
    pub local: PathBuf,
    /// Relative remote path, `/`-separated, already sanitised.
    pub remote: String,
}

/// Keeps letters (any script), digits and `. _ -`; everything else becomes `_`. The result is safe
/// inside single quotes in a device shell and cannot be read as a flag or a path traversal.
#[must_use]
pub fn sanitize(part: &str) -> String {
    let cleaned: String = part
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim_matches('.').to_string();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        format!("f{trimmed}")
    } else {
        trimmed
    }
}

/// Expands files and folders into the flat list to push.
///
/// # Errors
///
/// If a path is relative or missing, or the batch is empty or larger than [`MAX_FILES`].
pub fn plan(paths: &[String]) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    for raw in paths {
        let path = PathBuf::from(raw.trim());
        if !path.is_absolute() {
            return Err(format!("not an absolute path: {raw}"));
        }
        let meta = fs::metadata(&path).map_err(|e| format!("{raw}: {e}"))?;
        if meta.is_file() {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            items.push(Item { local: path, remote: sanitize(&name) });
        } else if meta.is_dir() {
            let top = path
                .file_name()
                .map_or_else(|| "folder".to_owned(), |n| sanitize(&n.to_string_lossy()));
            walk(&path, &top, &mut items)?;
        }
        if items.len() > MAX_FILES {
            return Err(format!("more than {MAX_FILES} files; send fewer at a time"));
        }
    }
    if items.is_empty() {
        return Err("no files to send".to_owned());
    }
    Ok(items)
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<Item>) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let remote = format!("{prefix}/{}", sanitize(&name));
        if kind.is_file() {
            out.push(Item { local: entry.path(), remote });
        } else if kind.is_dir() {
            walk(&entry.path(), &remote, out)?;
        }
        if out.len() > MAX_FILES {
            return Err(format!("more than {MAX_FILES} files; send fewer at a time"));
        }
    }
    Ok(())
}

fn push_to<R: AdbRunner>(
    adb: &Adb<R>,
    serial: &str,
    base: &str,
    items: &[Item],
    caption: Option<&Path>,
    done: &AtomicUsize,
) -> DeviceResult {
    let count = items.len() + usize::from(caption.is_some());
    let mut result = DeviceResult { serial: serial.to_owned(), ok: 0, failed: 0, error: None };
    if let Err(e) = adb.shell(serial, &format!("mkdir -p '{base}'")) {
        done.fetch_add(count, Ordering::Relaxed);
        result.failed = count;
        result.error = Some(e.to_string());
        return result;
    }
    let all = items
        .iter()
        .map(|i| (i.local.to_string_lossy().into_owned(), i.remote.clone()))
        .chain(caption.map(|c| (c.to_string_lossy().into_owned(), "caption.txt".to_owned())));
    for (local, remote) in all {
        let target = format!("{base}/{remote}");
        if let Some((dir, _)) = target.rsplit_once('/') {
            let _ = adb.shell(serial, &format!("mkdir -p '{dir}'"));
        }
        match adb.push(serial, &local, &target) {
            Ok(()) => result.ok += 1,
            Err(e) => {
                result.failed += 1;
                result.error.get_or_insert(e.to_string());
            }
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    // Make the Gallery notice the new files (Android 10+). A failure here is not a failed send.
    let _ = adb.shell(
        serial,
        "content call --uri content://media/ --method scan_volume --arg external_primary",
    );
    result
}

/// Pushes the planned items to every serial, one thread per phone, and keeps `slot` up to date.
pub fn send<R: AdbRunner + Sync>(adb: &Adb<R>, req: &SendRequest, items: &[Item], slot: &SendSlot) {
    let folder = sanitize(&req.folder);
    let base = format!("{REMOTE_ROOT}/{folder}");
    let caption_file = if req.caption.trim().is_empty() {
        None
    } else {
        let p = std::env::temp_dir().join(format!("droidlab-caption-{}.txt", std::process::id()));
        fs::write(&p, req.caption.as_bytes()).ok().map(|()| p)
    };
    let per = items.len() + usize::from(caption_file.is_some());
    let done = AtomicUsize::new(0);
    if let Ok(mut g) = slot.0.lock() {
        *g = ProgressView { running: true, total: per * req.serials.len(), ..ProgressView::default() };
    }
    let results: Vec<DeviceResult> = std::thread::scope(|scope| {
        let handles: Vec<_> = req
            .serials
            .iter()
            .map(|serial| {
                let (base, done, caption) = (&base, &done, caption_file.as_deref());
                scope.spawn(move || push_to(adb, serial, base, items, caption, done))
            })
            .collect();
        loop {
            if let Ok(mut g) = slot.0.lock() {
                g.done = done.load(Ordering::Relaxed);
            }
            if handles.iter().all(std::thread::ScopedJoinHandle::is_finished) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        handles
            .into_iter()
            .zip(&req.serials)
            .map(|(h, s)| {
                h.join().unwrap_or_else(|_| DeviceResult {
                    serial: s.clone(),
                    ok: 0,
                    failed: per,
                    error: Some("sender thread panicked".into()),
                })
            })
            .collect()
    });
    if let Some(p) = caption_file {
        let _ = fs::remove_file(p);
    }
    if let Ok(mut g) = slot.0.lock() {
        g.done = g.total;
        g.running = false;
        g.results = Some(results);
    }
}
