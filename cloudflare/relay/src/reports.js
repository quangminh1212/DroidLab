// Problem reports from the phone app.
//
//   POST /v1/report          the app sends one JSON report (crash, relay error, or the user's button)
//   GET  /v1/reports         list, newest first          (Authorization: Bearer <ADMIN_TOKEN>)
//   GET  /v1/reports/<id>    one full report             (Authorization: Bearer <ADMIN_TOKEN>)
//
// Reports are stored in one Durable Object. Writing is open (the app has no account), so it is
// bounded: a body-size cap, a per-client rate limit, a count cap and a retention period. The client
// IP is used only for the rate limit, in memory, and is never stored. Reading needs ADMIN_TOKEN,
// a Worker secret; with no secret set, reading is disabled rather than open.

export const MAX_REPORT_BYTES = 200_000;
const MAX_STORED = 300;
const RETENTION_MS = 30 * 24 * 3600_000;
const RATE_WINDOW_MS = 60_000;
const RATE_MAX = 6;
const ID = /^[0-9]{13}-[0-9a-f]{8}$/;
const KINDS = new Set(["crash", "error", "manual"]);

const JSON_HEADERS = {
  "content-type": "application/json; charset=utf-8",
  "cache-control": "no-store",
  "x-content-type-options": "nosniff",
};
const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: JSON_HEADERS });

async function sha256(text) {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)));
}

async function tokenOk(request, env) {
  const want = env.ADMIN_TOKEN;
  if (typeof want !== "string" || want.length < 16) return null; // reading disabled
  const given = /^Bearer (.+)$/.exec(request.headers.get("authorization") ?? "")?.[1] ?? "";
  const [a, b] = await Promise.all([sha256(given), sha256(want)]);
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

/** Keeps only the fields we know, as bounded strings, so a hostile client cannot store junk. */
export function sanitize(input) {
  if (!input || typeof input !== "object" || Array.isArray(input)) return null;
  const s = (v, max) => (typeof v === "string" ? v.slice(0, max) : "");
  const kind = KINDS.has(input.kind) ? input.kind : "manual";
  return {
    kind,
    app: s(input.app, 80),
    version: s(input.version, 40),
    device: s(input.device, 200),
    android: s(input.android, 40),
    message: s(input.message, 2_000),
    status: s(input.status, 4_000),
    log: s(input.log, 150_000),
  };
}

export async function routeReport(request, env) {
  const url = new URL(request.url);
  const stub = env.REPORTS.get(env.REPORTS.idFromName("inbox"));

  if (url.pathname === "/v1/report") {
    if (request.method !== "POST") return json({ error: "POST only" }, 405);
    const declared = Number(request.headers.get("content-length") ?? "0");
    if (declared > MAX_REPORT_BYTES) return json({ error: "too large" }, 413);
    const text = await request.text();
    if (text.length > MAX_REPORT_BYTES) return json({ error: "too large" }, 413);
    let parsed;
    try { parsed = JSON.parse(text); } catch { return json({ error: "invalid json" }, 400); }
    const report = sanitize(parsed);
    if (!report) return json({ error: "invalid report" }, 400);
    const client = request.headers.get("cf-connecting-ip") ?? "unknown";
    return stub.fetch("https://reports/put", {
      method: "POST",
      headers: { "x-client": client, "x-country": request.cf?.country ?? "" },
      body: JSON.stringify(report),
    });
  }

  // Reads.
  const ok = await tokenOk(request, env);
  if (ok === null) return json({ error: "reading reports is disabled (no ADMIN_TOKEN set)" }, 503);
  if (!ok) return json({ error: "unauthorized" }, 401);
  if (request.method !== "GET") return json({ error: "GET only" }, 405);
  const m = /^\/v1\/reports\/([^/]+)$/.exec(url.pathname);
  if (m) {
    if (!ID.test(m[1])) return json({ error: "not found" }, 404);
    return stub.fetch(`https://reports/get/${m[1]}`);
  }
  if (url.pathname === "/v1/reports") return stub.fetch("https://reports/list");
  return json({ error: "not found" }, 404);
}

export class Reports {
  constructor(state) {
    this.state = state;
    this.recent = new Map(); // client -> timestamps, in memory only
  }

  limited(client) {
    const now = Date.now();
    const hits = (this.recent.get(client) ?? []).filter((t) => now - t < RATE_WINDOW_MS);
    if (hits.length >= RATE_MAX) {
      this.recent.set(client, hits);
      return true;
    }
    hits.push(now);
    this.recent.set(client, hits);
    if (this.recent.size > 500) this.recent.clear();
    return false;
  }

  async fetch(request) {
    const url = new URL(request.url);
    const st = this.state.storage;

    if (url.pathname === "/put") {
      if (this.limited(request.headers.get("x-client") ?? "unknown")) {
        return json({ error: "rate limited, try again in a minute" }, 429);
      }
      const report = JSON.parse(await request.text());
      const at = Date.now();
      const id = `${String(at).padStart(13, "0")}-${Array.from(crypto.getRandomValues(new Uint8Array(4)), (b) => b.toString(16).padStart(2, "0")).join("")}`;
      await st.put(`r:${id}`, { id, at, country: request.headers.get("x-country") ?? "", ...report });
      await this.prune(at);
      return json({ ok: true, id });
    }

    if (url.pathname === "/list") {
      const rows = await st.list({ prefix: "r:", reverse: true, limit: MAX_STORED });
      const out = [...rows.values()].map((r) => ({
        id: r.id, at: r.at, kind: r.kind, version: r.version, device: r.device,
        android: r.android, message: r.message.slice(0, 160), log_bytes: r.log.length,
      }));
      return json({ count: out.length, reports: out });
    }

    const m = /^\/get\/(.+)$/.exec(url.pathname);
    if (m) {
      const r = await st.get(`r:${m[1]}`);
      return r ? json(r) : json({ error: "not found" }, 404);
    }
    return json({ error: "not found" }, 404);
  }

  async prune(now) {
    const st = this.state.storage;
    const keys = [...(await st.list({ prefix: "r:" })).keys()]; // oldest first
    const stale = keys.filter((k) => now - Number(k.slice(2, 15)) > RETENTION_MS);
    const over = keys.length - stale.length > MAX_STORED ? keys.slice(stale.length, keys.length - MAX_STORED) : [];
    const drop = [...stale, ...over];
    for (let i = 0; i < drop.length; i += 100) await st.delete(drop.slice(i, i + 100));
  }
}
