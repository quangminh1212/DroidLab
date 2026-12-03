// Runs against `wrangler dev` (port from RELAY_URL, default http://127.0.0.1:8787).
// Start it first:  npx wrangler dev --port 8787
import test from "node:test";
import assert from "node:assert/strict";
import WebSocket from "ws";

const BASE = (process.env.RELAY_URL ?? "http://127.0.0.1:8787").replace(/^http/, "ws");
const rnd = () => Buffer.from(crypto.getRandomValues(new Uint8Array(16))).toString("base64url");

function dial(room, role) {
  const ws = new WebSocket(`${BASE}/v1/room/${room}/${role}`);
  const inbox = [];
  const waiters = [];
  ws.on("message", (data, isBinary) => {
    const item = isBinary ? data : data.toString();
    const w = waiters.shift();
    if (w) w(item); else inbox.push(item);
  });
  ws.next = () => new Promise((res, rej) => {
    if (inbox.length) return res(inbox.shift());
    const t = setTimeout(() => rej(new Error("timeout")), 5000);
    waiters.push((v) => { clearTimeout(t); res(v); });
  });
  ws.closed = new Promise((res) => ws.on("close", (code) => res(code)));
  ws.opened = new Promise((res, rej) => { ws.on("open", res); ws.on("error", rej); });
  return ws;
}

async function pair(room, secret) {
  const c = dial(room, "controller");
  await c.opened;
  c.send(JSON.stringify({ t: "hello", secret }));
  assert.deepEqual(JSON.parse(await c.next()), { t: "ready", peer: false });
  const a = dial(room, "agent");
  await a.opened;
  a.send(JSON.stringify({ t: "hello", secret }));
  assert.deepEqual(JSON.parse(await a.next()), { t: "ready", peer: true });
  assert.deepEqual(JSON.parse(await c.next()), { t: "peer", up: true });
  return { c, a };
}

test("binary frames are copied verbatim in both directions", async () => {
  const { c, a } = await pair(rnd(), rnd());
  const frame = Buffer.from([4, 0, 0, 0, 7, 1, 2, 3]);
  c.send(frame);
  assert.deepEqual(await a.next(), frame);
  a.send(frame);
  assert.deepEqual(await c.next(), frame);
  c.close(); a.close();
});

test("a wrong secret is refused", async () => {
  const room = rnd();
  const { c, a } = await pair(room, "right-secret");
  const evil = dial(room, "agent");
  await evil.opened;
  evil.send(JSON.stringify({ t: "hello", secret: "wrong" }));
  assert.equal(await evil.closed, 4003);
  c.close(); a.close();
});

test("a missing hello is refused and data before hello goes nowhere", async () => {
  const room = rnd();
  const c = dial(room, "controller");
  await c.opened;
  c.send(Buffer.from([4, 0, 0, 0, 1]));
  assert.equal(await c.closed, 4001);
});

test("a controller that joins late receives the cached service list", async () => {
  const room = rnd(), secret = rnd();
  const a = dial(room, "agent");
  await a.opened;
  a.send(JSON.stringify({ t: "hello", secret }));
  await a.next();
  const services = JSON.stringify({ t: "services", services: [{ name: "x", kind: "connect", port: 37000 }] });
  a.send(services);
  await new Promise((r) => setTimeout(r, 200));
  const c = dial(room, "controller");
  await c.opened;
  c.send(JSON.stringify({ t: "hello", secret }));
  assert.equal(JSON.parse(await c.next()).t, "ready");
  assert.equal(await c.next(), services);
  c.close(); a.close();
});

test("peer departure is announced", async () => {
  const { c, a } = await pair(rnd(), rnd());
  a.close();
  assert.deepEqual(JSON.parse(await c.next()), { t: "peer", up: false });
  c.close();
});

test("bad room ids and plain HTTP are rejected", async () => {
  const http = BASE.replace(/^ws/, "http");
  assert.equal((await fetch(`${http}/v1/room/short/agent`)).status, 404);
  assert.equal((await fetch(`${http}/v1/room/${rnd()}/agent`)).status, 426);
  assert.equal((await fetch(`${http}/health`)).status, 200);
});

test("landing page and APK download redirect", async () => {
  const http = BASE.replace(/^ws/, "http");
  const page = await fetch(`${http}/`);
  assert.equal(page.status, 200);
  assert.match(page.headers.get("content-type"), /text\/html/);
  assert.match(page.headers.get("content-security-policy"), /default-src 'none'/);
  const html = await page.text();
  assert.match(html, /href="\/download"/);
  assert.match(html, /wss:\/\/adb\.xlabrnd\.com/);

  const dl = await fetch(`${http}/download`, { redirect: "manual" });
  // Served as a same-origin attachment; falls back to the releases page if GitHub is unreachable.
  if (dl.status === 200) {
    assert.match(dl.headers.get("content-disposition"), /attachment/);
    await dl.body.cancel();
  } else {
    assert.equal(dl.status, 302);
    assert.match(dl.headers.get("location"), /^https:\/\/github\.com\/quangminh1212\/DroidLab\//);
  }
});

// ---- problem reports ------------------------------------------------------------------------
// Needs the dev server started with:  --var ADMIN_TOKEN:test-admin-token-0123456789
const HTTP = (process.env.RELAY_URL ?? "http://127.0.0.1:8787");
const ADMIN = { authorization: "Bearer test-admin-token-0123456789" };
const sample = (over = {}) => ({
  kind: "error", app: "dev.droidlab.agent", version: "0.1.3", device: "samsung SM-N950F",
  android: "9 (28)", message: "relay failed", status: "Not connected", log: "line1\nline2", ...over,
});
const post = (body, headers = {}) =>
  fetch(`${HTTP}/v1/report`, { method: "POST", headers: { "content-type": "application/json", ...headers }, body: JSON.stringify(body) });

test("a report can be posted and read back with the admin token", async () => {
  const marker = `m-${rnd()}`;
  const res = await post(sample({ message: marker }), { "cf-connecting-ip": `10.1.${Math.floor(Math.random() * 250)}.1` });
  assert.equal(res.status, 200);
  const { id } = await res.json();
  assert.match(id, /^\d{13}-[0-9a-f]{8}$/);
  const full = await (await fetch(`${HTTP}/v1/reports/${id}`, { headers: ADMIN })).json();
  assert.equal(full.message, marker);
  assert.equal(full.log, "line1\nline2");
  assert.equal(full.ip, undefined); // the client address is never stored
  const list = await (await fetch(`${HTTP}/v1/reports`, { headers: ADMIN })).json();
  assert.ok(list.reports.some((r) => r.id === id));
});

test("reading reports needs the admin token", async () => {
  assert.equal((await fetch(`${HTTP}/v1/reports`)).status, 401);
  assert.equal((await fetch(`${HTTP}/v1/reports`, { headers: { authorization: "Bearer wrong-token-wrong-token" } })).status, 401);
});

test("bad and oversized reports are refused", async () => {
  const ip = { "cf-connecting-ip": "10.9.9.9" };
  assert.equal((await fetch(`${HTTP}/v1/report`, { method: "POST", headers: ip, body: "not json" })).status, 400);
  assert.equal((await fetch(`${HTTP}/v1/report`, { method: "POST", headers: ip, body: "[1,2]" })).status, 400);
  assert.equal((await fetch(`${HTTP}/v1/report`, { method: "POST", headers: ip, body: JSON.stringify({ log: "x".repeat(250_000) }) })).status, 413);
  assert.equal((await fetch(`${HTTP}/v1/report`)).status, 405);
});

test("unknown fields are dropped and one client is rate limited", async () => {
  const ip = { "cf-connecting-ip": `10.2.${Math.floor(Math.random() * 250)}.7` };
  const first = await post({ ...sample(), evil: "<script>", kind: "bogus" }, ip);
  const { id } = await first.json();
  const full = await (await fetch(`${HTTP}/v1/reports/${id}`, { headers: ADMIN })).json();
  assert.equal(full.evil, undefined);
  assert.equal(full.kind, "manual");
  let limited = 0;
  for (let i = 0; i < 8; i++) if ((await post(sample(), ip)).status === 429) limited++;
  assert.ok(limited >= 1, "expected a 429 after the burst");
});
