// The controller's UI. It renders state and calls commands; it holds no session state of its own,
// because the session lives in Rust and a second copy here would be a copy that can disagree.
//
// `app.js` rather than a framework, and deliberately: the surface is a device list, a session
// panel and a status line. A bundler and a component framework for that would be more build
// machinery than the UI it builds, and the CSP gets weaker as the toolchain gets larger.
//
// Everything goes through `window.__TAURI__.core.invoke`. There is no `fetch`, no dynamic script
// loading and no `innerHTML` of anything that came from a device.

/// `@type {typeof window.__TAURI__.core.invoke}` -- the task list's only bridge to Rust.
const invoke = window.__TAURI__.core.invoke;

/// Renders an error into a status line without ever putting device text into the DOM as markup.
///
/// `textContent`, never `innerHTML`. Every string this file displays can originate from a device
/// on the network, and a device is an untrusted input.
function setStatus(node, text, kind) {
  node.textContent = text;
  node.className = `status ${kind ?? ""}`.trim();
}

/// Loads the controller's identity and shows it.
async function loadIdentity() {
  const node = document.getElementById("identity");
  const status = document.getElementById("status");

  try {
    const info = await invoke("controller_info");
    const versions = info.supported_versions.join(", ");
    node.textContent =
      `controller ${info.controller_version} · DLWP/${info.protocol_version} ` +
      `(accepts ${versions})`;
    setStatus(status, "ready", "ok");
  } catch (error) {
    // A failure here means the IPC bridge itself is broken, which is the one thing the UI cannot
    // work around. Reported rather than swallowed.
    node.textContent = "could not read controller identity";
    setStatus(status, `IPC failure: ${String(error)}`, "bad");
  }
}

// ---- Phone (cable-free ADB) -------------------------------------------------------------------

const $ = (id) => document.getElementById(id);

/// Draws a QR matrix with a 4-module quiet zone. Canvas pixels only; nothing from the matrix is
/// ever interpreted as markup.
function drawQr(view) {
  const scale = 6;
  const quiet = 4;
  const side = (view.size + quiet * 2) * scale;
  const canvas = $("qr");
  canvas.width = side;
  canvas.height = side;
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, side, side);
  ctx.fillStyle = "#000000";
  view.modules.forEach((dark, i) => {
    if (dark) {
      const x = (i % view.size + quiet) * scale;
      const y = (Math.floor(i / view.size) + quiet) * scale;
      ctx.fillRect(x, y, scale, scale);
    }
  });
  canvas.hidden = false;
}

function hideQr() {
  $("qr").hidden = true;
  $("qr-cancel").hidden = true;
  $("qr-start").disabled = false;
}

function phoneMsg(text, kind) {
  setStatus($("phone-msg"), text, kind);
}

async function refreshPhone() {
  const state = $("phone-state");
  const list = $("phone-devices");
  const s = await invoke("adb_status");
  list.replaceChildren();
  if (!s.adb_found) {
    state.textContent = `adb not found: ${s.error ?? ""}`;
    return;
  }
  state.textContent = s.error
    ? `adb problem: ${s.error}`
    : `${s.devices.length} device(s), ${s.services.length} phone service(s) on the network`;
  for (const d of s.devices) {
    const li = document.createElement("li");
    li.textContent = `${d.serial} — ${d.state}${d.wireless ? " (wireless)" : ""} ${d.details}`.trim();
    list.appendChild(li);
  }
  for (const v of s.services) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = `${v.kind}: ${v.name} @ ${v.endpoint}`;
    list.appendChild(li);
  }
}

/// Runs one phone action, reporting its outcome and refreshing the list afterwards.
async function phoneAction(label, call) {
  phoneMsg(`${label}…`);
  try {
    const out = await call();
    phoneMsg(typeof out === "string" && out ? out : `${label}: done`, "ok");
  } catch (error) {
    phoneMsg(String(error), "bad");
  }
  await refreshPhone();
}

function wirePhone() {
  $("phone-refresh").addEventListener("click", () => refreshPhone());

  $("qr-start").addEventListener("click", async () => {
    $("qr-start").disabled = true;
    try {
      drawQr(await invoke("adb_pair_qr_start"));
      $("qr-cancel").hidden = false;
    } catch (error) {
      phoneMsg(String(error), "bad");
      hideQr();
      return;
    }
    await phoneAction("Waiting for the phone to scan", () => invoke("adb_pair_qr_wait", {}));
    hideQr();
  });

  $("qr-cancel").addEventListener("click", () => invoke("adb_pair_qr_cancel"));

  $("pair-go").addEventListener("click", () =>
    phoneAction("Pairing", () =>
      invoke("adb_pair_code", {
        endpoint: $("pair-endpoint").value.trim(),
        code: $("pair-code").value.trim(),
      }),
    ),
  );

  $("connect-go").addEventListener("click", () =>
    phoneAction("Connecting", () =>
      invoke("adb_connect", { endpoint: $("connect-endpoint").value.trim() || null }),
    ),
  );

  $("disconnect-go").addEventListener("click", () =>
    phoneAction("Disconnecting", () =>
      invoke("adb_disconnect", { endpoint: $("connect-endpoint").value.trim() || null }),
    ),
  );

  refreshPhone().catch((error) => phoneMsg(String(error), "bad"));
}

document.addEventListener("DOMContentLoaded", () => {
  loadIdentity();
  wirePhone();
});
