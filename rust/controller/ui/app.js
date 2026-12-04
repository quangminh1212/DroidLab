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
function drawQr(view, canvasId = "qr") {
  const scale = 6;
  const quiet = 4;
  const side = (view.size + quiet * 2) * scale;
  const canvas = $(canvasId);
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


// ---- Remote (relay) ---------------------------------------------------------------------------

let remotePoll = null;

function remoteMsg(text, kind) {
  setStatus($("remote-msg"), text, kind);
}

function describeRemote(s) {
  if (!s) return "Not started.";
  if (!s.relay_up) return `Connecting to the relay… ${s.error ?? ""}`.trim();
  if (!s.phone_up) return "Relay reachable. Waiting for the phone to scan the QR code.";
  const kinds = s.services.map((v) => v.kind);
  if (kinds.includes("connect")) return "Phone online, wireless debugging is on. Ready to connect.";
  if (kinds.includes("pairing")) return "Phone online and showing the pairing dialog. Enter its code.";
  return "Phone online, but wireless debugging is off or the phone is not on Wi-Fi.";
}

async function refreshRemote() {
  const s = await invoke("remote_state");
  $("remote-state").textContent = describeRemote(s);
  const hasConnect = Boolean(s?.services.some((v) => v.kind === "connect"));
  const hasPairing = Boolean(s?.services.some((v) => v.kind === "pairing"));
  $("remote-connect").disabled = !hasConnect;
  $("remote-pair").disabled = !hasPairing;
  return s;
}

function stopRemoteUi() {
  clearInterval(remotePoll);
  remotePoll = null;
  $("remote-qr").hidden = true;
  $("remote-stop").hidden = true;
  $("remote-start").hidden = false;
  $("remote-connect").disabled = true;
  $("remote-pair").disabled = true;
  $("remote-state").textContent = "Not started.";
}

const DEFAULT_RELAY_URL = "wss://adb.xlabrnd.com";

function wireRemote() {
  try {
    $("relay-url").value = localStorage.getItem("droidlab.relayUrl") || DEFAULT_RELAY_URL;
  } catch {
    $("relay-url").value = DEFAULT_RELAY_URL; // storage unavailable: fall back to the default
  }

  $("remote-start").addEventListener("click", async () => {
    const url = $("relay-url").value.trim();
    try {
      localStorage.setItem("droidlab.relayUrl", url);
    } catch {
      // not fatal
    }
    try {
      drawQr(await invoke("remote_start", { relayUrl: url }), "remote-qr");
      $("remote-stop").hidden = false;
      $("remote-start").hidden = true;
      remoteMsg("");
      $("remote-stop").hidden = true; // auto-run: keep the controls out of the way
      $("remote-start").hidden = false;
      clearInterval(remotePoll);
      remotePoll = setInterval(() => refreshRemote().catch(() => {}), 2000);
      await refreshRemote();
    } catch (error) {
      remoteMsg(String(error), "bad");
    }
  });

  $("remote-stop").addEventListener("click", async () => {
    await invoke("remote_stop");
    stopRemoteUi();
  });

  const run = async (label, call) => {
    remoteMsg(`${label}…`);
    try {
      const out = await call();
      remoteMsg(out || `${label}: done`, "ok");
    } catch (error) {
      remoteMsg(String(error), "bad");
    }
    await refreshPhone();
  };

  $("remote-connect").addEventListener("click", () =>
    run("Connecting through the relay", () => invoke("remote_connect")),
  );
  const pairNow = () =>
    run("Pairing through the relay", () =>
      invoke("remote_pair", { code: $("remote-code").value.trim() }),
    );
  $("remote-pair").addEventListener("click", pairNow);
  // Typing the sixth digit pairs straight away, so the whole flow is: scan, type the code.
  $("remote-code").addEventListener("input", () => {
    const digits = $("remote-code").value.replace(/\D/g, "").slice(0, 6);
    $("remote-code").value = digits;
    if (digits.length === 6 && !$("remote-pair").disabled) pairNow();
  });
  $("remote-code").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !$("remote-pair").disabled) pairNow();
  });

  // Show the QR as soon as the app opens: nothing to fill in first.
  $("remote-start").click();
}

// ---- Send files to phones ----------------------------------------------------------------

let sendPaths = [];
let sendPoll = null;

function sendFolderDefault() {
  const d = new Date();
  const p = (n) => String(n).padStart(2, "0");
  return `post-${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`;
}

function renderSendFiles() {
  const list = $("send-files");
  list.replaceChildren();
  for (const p of sendPaths) {
    const li = document.createElement("li");
    li.textContent = p;
    list.appendChild(li);
  }
}

function addSendPaths(paths) {
  for (const p of paths) if (p && !sendPaths.includes(p)) sendPaths.push(p);
  renderSendFiles();
}

async function refreshTargets() {
  const box = $("send-targets");
  const s = await invoke("adb_status");
  const checked = new Set([...box.querySelectorAll("input:checked")].map((i) => i.value));
  const first = box.children.length === 0;
  box.replaceChildren();
  const ready = s.devices.filter((d) => d.state === "device");
  if (ready.length === 0) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = "No phone connected yet. Connect one first.";
    box.appendChild(li);
    return;
  }
  for (const d of ready) {
    const li = document.createElement("li");
    const label = document.createElement("label");
    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.value = d.serial;
    cb.checked = first || checked.has(d.serial);
    label.append(cb, ` ${d.serial} ${d.details}`.trimEnd());
    li.appendChild(label);
    box.appendChild(li);
  }
}

function describeSend(p) {
  if (p.running) return `Sending… ${p.done}/${p.total} files`;
  if (!p.results) return "";
  const bad = p.results.filter((r) => r.failed > 0);
  const ok = p.results.reduce((n, r) => n + r.ok, 0);
  return bad.length === 0
    ? `Done: ${ok} files sent to ${p.results.length} phone(s).`
    : `${ok} sent, problems on ${bad.map((r) => r.serial).join(", ")}: ${bad[0].error ?? "failed"}`;
}

async function pollSend() {
  const p = await invoke("send_progress");
  const bad = p.results?.some((r) => r.failed > 0);
  setStatus($("send-msg"), describeSend(p), p.running ? "" : bad ? "bad" : "ok");
  $("send-go").disabled = p.running;
  if (!p.running && sendPoll) {
    clearInterval(sendPoll);
    sendPoll = null;
  }
}

function wireSend() {
  $("send-folder").value = sendFolderDefault();
  refreshTargets();
  $("phone-refresh").addEventListener("click", () => setTimeout(refreshTargets, 800));

  // Tauri hands over real file paths on drop; a plain web page could not.
  const ev = window.__TAURI__.event;
  if (ev) {
    ev.listen("tauri://drag-enter", () => $("drop").classList.add("over"));
    ev.listen("tauri://drag-leave", () => $("drop").classList.remove("over"));
    ev.listen("tauri://drag-drop", (e) => {
      $("drop").classList.remove("over");
      addSendPaths(e.payload?.paths ?? []);
    });
  }

  $("send-clear").addEventListener("click", () => {
    sendPaths = [];
    $("send-paths").value = "";
    $("send-caption").value = "";
    $("send-folder").value = sendFolderDefault();
    renderSendFiles();
    setStatus($("send-msg"), "");
  });

  $("send-go").addEventListener("click", async () => {
    const typed = $("send-paths").value.split(/\r?\n/).map((x) => x.trim()).filter(Boolean);
    const serials = [...$("send-targets").querySelectorAll("input:checked")].map((i) => i.value);
    try {
      await invoke("send_start", {
        request: {
          paths: [...sendPaths, ...typed],
          caption: $("send-caption").value,
          folder: $("send-folder").value || sendFolderDefault(),
          serials,
        },
      });
      $("send-go").disabled = true;
      setStatus($("send-msg"), "Sending…");
      if (!sendPoll) sendPoll = setInterval(pollSend, 600);
    } catch (error) {
      setStatus($("send-msg"), String(error), "bad");
    }
  });
}

document.addEventListener("DOMContentLoaded", () => {
  loadIdentity();
  wirePhone();
  wireRemote();
  wireSend();
  setInterval(refreshTargets, 8000);
});
