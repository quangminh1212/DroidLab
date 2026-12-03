# DroidLab relay (Cloudflare Worker)

Lets the computer and the phone use adb when they are **not on the same Wi-Fi**. Both dial out to
this Worker; it pairs them in a Durable Object room and copies bytes between them. It never sees
plaintext: adb's own TLS runs end to end through it.

## Deploy (once, with your own Cloudflare account)

```bash
cd cloudflare/relay
npm install
npx wrangler login
npx wrangler deploy      # prints https://droidlab-relay.<you>.workers.dev
```

Optional: attach a custom domain on your zone in the Cloudflare dashboard (Workers > droidlab-relay
> Settings > Domains). Use the `wss://` form of whichever URL you pick.

## Use

1. In the controller, open **Remote**, paste `wss://<your-worker-host>` and press **Start**. A QR appears.
2. In the phone app, press **Scan invite QR** (or copy the link and use **Paste invite link**).
3. Pair once (Wireless debugging pairing code), press **Connect**. adb is now on `127.0.0.1:<port>`.

## Problem reports (from the phone app)

The app sends crashes, remote-access errors and the **Report a problem** button to
`POST /v1/report` (JSON, at most 200 KB, 6 per minute per client). The invite secret and room id are
removed on the phone first. Reports live in the `Reports` Durable Object (300 newest, 30 days).
The client IP is used only for the rate limit and is not stored.

Reading needs a Worker secret:

```bash
npx wrangler secret put ADMIN_TOKEN     # 16+ random characters
curl -H "authorization: Bearer $ADMIN_TOKEN" https://<host>/v1/reports        # list
curl -H "authorization: Bearer $ADMIN_TOKEN" https://<host>/v1/reports/<id>   # full report + log
```

With no `ADMIN_TOKEN` set, reading is disabled. For `npm test`, start the dev server with
`npx wrangler dev --port 8787 --var ADMIN_TOKEN:test-admin-token-0123456789`.

## Protocol (DLRELAY/1)

- `GET /v1/room/<room>/<controller|agent>` upgraded to WebSocket. Room: `[A-Za-z0-9_-]{16,64}`.
- First frame must be text `{"t":"hello","secret":"..."}`. The first side stores SHA-256(secret);
  later hellos are compared in constant time. Close codes: 4000 replaced, 4001 expected hello,
  4002 hello timeout, 4003 bad secret.
- Relay replies `{"t":"ready","peer":bool}` and `{"t":"peer","up":bool}` on peer join/leave.
- The agent sends `{"t":"services","services":[{"name","kind","port"}]}`; it is cached for a late
  controller. The agent only opens ports it discovered itself over mDNS.
- Binary frames are `[type u8][stream u32 BE][payload]`: 1 OPEN(u16 port), 2 OPEN_OK,
  3 OPEN_FAIL(utf8), 4 DATA (<=16 KiB), 5 CLOSE, 6 WINDOW(u32 credit). Initial window 256 KiB.
- An abandoned room is wiped 10 minutes after the last socket leaves.

## Test

```bash
npm test     # needs `npx wrangler dev --port 8787` running
```

The relay secret travels in the invite QR: treat the QR like a password and stop the session when done.
