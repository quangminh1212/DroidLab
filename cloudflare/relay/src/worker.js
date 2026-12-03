// DroidLab relay (DLRELAY/1).
//
// A controller (the PC) and an agent (the phone app) both dial OUT to this Worker, so neither needs
// an inbound port or to share a network. The Room Durable Object pairs one of each and copies
// frames between them verbatim. It never parses stream payloads: ADB's own TLS runs end to end
// through it, so the relay can neither read nor alter an ADB session.
//
// Endpoint:  GET /v1/room/<roomId>/<controller|agent>   (WebSocket upgrade)
//
// The first frame from each side must be text JSON  {"t":"hello","secret":"<base64url>"}.
// The room id and secret are random 128-bit+ values minted by the controller and handed to the
// phone in a QR code. The first side to say hello claims the room by storing SHA-256(secret).

import { routeReport } from "./reports.js";
import { LANDING, PAGE_HEADERS, RELEASES_URL, apkResponse } from "./site.js";

const ROOM_ID = /^[A-Za-z0-9_-]{16,64}$/;
const MAX_MESSAGE = 70_000; // 64 KiB frame payload + header, with slack
const HELLO_TIMEOUT_MS = 10_000;
const IDLE_WIPE_MS = 10 * 60_000;

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/health") {
      return new Response("droidlab-relay ok\n", { headers: { "content-type": "text/plain" } });
    }
    if (url.pathname === "/") {
      return new Response(LANDING, { headers: PAGE_HEADERS });
    }
    if (url.pathname === "/download") {
      const apk = await apkResponse().catch(() => null);
      return apk ?? Response.redirect(RELEASES_URL, 302);
    }
    if (url.pathname === "/v1/report" || url.pathname.startsWith("/v1/reports")) {
      return routeReport(request, env);
    }
    const m = /^\/v1\/room\/([^/]+)\/(controller|agent)$/.exec(url.pathname);
    if (!m || !ROOM_ID.test(m[1])) return new Response("not found", { status: 404 });
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response("expected a WebSocket upgrade", { status: 426 });
    }
    const stub = env.ROOM.get(env.ROOM.idFromName(m[1]));
    return stub.fetch(new Request(`https://room/${m[2]}`, request));
  },
};

async function sha256(text) {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return new Uint8Array(d);
}

function equalBytes(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

export class Room {
  constructor(state) {
    this.state = state;
  }

  roleOf(ws) {
    return this.state.getTags(ws).find((t) => t === "controller" || t === "agent");
  }

  // Tags are fixed when a socket is accepted, so "has said hello" lives in the attachment.
  authed(ws) {
    return ws.deserializeAttachment()?.authed === true;
  }

  peerOf(ws) {
    const want = this.roleOf(ws) === "controller" ? "agent" : "controller";
    return this.state.getWebSockets(want).find((s) => s !== ws && this.authed(s));
  }

  async fetch(request) {
    const role = new URL(request.url).pathname.slice(1);
    // One socket per role: a reconnect replaces the stale one.
    for (const old of this.state.getWebSockets(role)) {
      try { old.close(4000, "replaced by a newer connection"); } catch {}
    }
    const pair = new WebSocketPair();
    this.state.acceptWebSocket(pair[1], [role]);
    // A socket that never says hello is dropped by the alarm.
    await this.state.storage.setAlarm(Date.now() + HELLO_TIMEOUT_MS);
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  async webSocketMessage(ws, message) {
    const size = typeof message === "string" ? message.length : message.byteLength;
    if (size > MAX_MESSAGE) return ws.close(1009, "message too large");
    if (!this.authed(ws)) return this.hello(ws, message);

    if (typeof message === "string" && this.roleOf(ws) === "agent") {
      // Cache the agent's service list so a controller that joins later still gets it.
      try {
        if (JSON.parse(message).t === "services") await this.state.storage.put("services", message);
      } catch {}
    }
    this.peerOf(ws)?.send(message);
  }

  async hello(ws, message) {
    let msg = null;
    try { if (typeof message === "string") msg = JSON.parse(message); } catch {}
    if (!msg || msg.t !== "hello" || typeof msg.secret !== "string" || msg.secret.length > 256) {
      return ws.close(4001, "expected hello");
    }
    const given = await sha256(msg.secret);
    const stored = await this.state.storage.get("secretHash");
    if (!stored) {
      await this.state.storage.put("secretHash", Array.from(given)); // first side claims the room
    } else if (!equalBytes(new Uint8Array(stored), given)) {
      return ws.close(4003, "bad secret");
    }
    ws.serializeAttachment({ authed: true });

    const peer = this.peerOf(ws);
    ws.send(JSON.stringify({ t: "ready", peer: Boolean(peer) }));
    if (!peer) return;
    peer.send(JSON.stringify({ t: "peer", up: true }));
    if (this.roleOf(ws) === "controller") {
      const services = await this.state.storage.get("services");
      if (services) ws.send(services);
    }
  }

  async webSocketClose(ws) {
    this.gone(ws);
  }

  async webSocketError(ws) {
    this.gone(ws);
  }

  gone(ws) {
    const peer = this.peerOf(ws);
    if (peer) {
      try { peer.send(JSON.stringify({ t: "peer", up: false })); } catch {}
    }
    // Wipe an abandoned room (and its claimed secret) after a quiet period.
    this.state.storage.setAlarm(Date.now() + IDLE_WIPE_MS);
  }

  async alarm() {
    let live = 0;
    for (const ws of this.state.getWebSockets()) {
      if (this.authed(ws)) live++;
      else { try { ws.close(4002, "hello timeout"); } catch {} }
    }
    if (live === 0) await this.state.storage.deleteAll();
  }
}

export { Reports } from "./reports.js";
