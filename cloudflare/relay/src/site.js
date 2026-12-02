// Landing page and APK download redirect for the relay's public hostname.

const REPO = "quangminh1212/DroidLab";

export const LANDING = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>DroidLab: adb without a cable</title>
<meta name="description" content="Use adb from your computer on an Android phone, with no cable and not even the same Wi-Fi.">
<style>
:root{--bg:#f7f8fa;--fg:#14171c;--mute:#5a6472;--card:#fff;--line:#e2e6ec;--accent:#0b6bff;--accent-fg:#fff;--code:#eef1f5}
@media (prefers-color-scheme:dark){:root{--bg:#0e1116;--fg:#e8ebf0;--mute:#9aa4b2;--card:#161b22;--line:#262d37;--accent:#4c8dff;--accent-fg:#06101f;--code:#1d242d}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.55 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}
main{max-width:720px;margin:0 auto;padding:56px 16px 40px}
h1{font-size:2.2rem;line-height:1.15;margin:0 0 12px;letter-spacing:-.02em}
.lead{font-size:1.15rem;color:var(--mute);margin:0 0 28px}
.btn{display:inline-block;background:var(--accent);color:var(--accent-fg);font-weight:600;text-decoration:none;padding:14px 22px;border-radius:10px}
.btn:focus-visible,a:focus-visible{outline:3px solid var(--accent);outline-offset:3px}
.sub{color:var(--mute);font-size:.9rem;margin:10px 0 0}
section{margin-top:40px}
h2{font-size:1.15rem;margin:0 0 12px}
ol{padding-left:1.2rem;margin:0}
li{margin:0 0 10px}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:16px 18px}
code{background:var(--code);padding:2px 6px;border-radius:5px;font-size:.92em}
a{color:var(--accent)}
footer{margin-top:48px;color:var(--mute);font-size:.9rem}
</style>
</head>
<body>
<main>
  <h1>adb on your phone, no cable.</h1>
  <p class="lead">Connect your computer to an Android phone over Wi-Fi, even when they are on different networks.</p>
  <a class="btn" href="/download">Download for Android</a>
  <p class="sub">APK, Android 11 or newer. Alpha build, signed with a debug key. Allow installs from your browser when asked.</p>

  <section>
    <h2>How it works</h2>
    <ol>
      <li>Install the app on the phone and turn on <b>Developer options &rarr; Wireless debugging</b>.</li>
      <li>On the computer, open DroidLab &rarr; <b>Remote</b>, enter <code>wss://adb.xlabrnd.com</code> and press Start. A QR code appears.</li>
      <li>In the phone app press <b>Scan invite QR</b>. Pair once with the pairing code, then press Connect.</li>
      <li>Run <code>adb devices</code> on the computer. The phone is there.</li>
    </ol>
  </section>

  <section class="card">
    <h2>Private by design</h2>
    <p style="margin:0">This server only passes bytes between your two devices. The adb session is encrypted end to end, so it cannot read or change anything. The phone only opens the ports it announced itself, and the QR carries a one-time secret: treat it like a password.</p>
  </section>

  <footer>
    <a href="https://github.com/${REPO}">Source on GitHub</a> &middot;
    <a href="https://github.com/${REPO}/releases">All releases</a> &middot;
    <a href="/health">Status</a>
  </footer>
</main>
</body>
</html>
`;

export const PAGE_HEADERS = {
  "content-type": "text/html; charset=utf-8",
  "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "cache-control": "public, max-age=300",
};

/** Newest non-draft release (prereleases included) that carries an .apk, or null. */
export async function latestApkUrl(fetchImpl = fetch) {
  const res = await fetchImpl(`https://api.github.com/repos/${REPO}/releases?per_page=10`, {
    headers: { accept: "application/vnd.github+json", "user-agent": "droidlab-relay" },
    cf: { cacheTtl: 300, cacheEverything: true },
  });
  if (!res.ok) return null;
  const releases = await res.json();
  for (const r of releases) {
    if (r.draft) continue;
    const apk = (r.assets ?? []).find((a) => a.name?.endsWith(".apk"));
    const url = apk?.browser_download_url;
    if (typeof url === "string" && url.startsWith(`https://github.com/${REPO}/`)) return url;
  }
  return null;
}

export const RELEASES_URL = `https://github.com/${REPO}/releases`;

/**
 * Streams the newest APK from GitHub through this hostname, so the browser downloads from one
 * origin (no cross-site redirect, and no direct dependency on githubusercontent.com being
 * reachable from the visitor's network). Returns null when no APK can be found.
 */
export async function apkResponse(fetchImpl = fetch) {
  const url = await latestApkUrl(fetchImpl);
  if (!url) return null;
  const upstream = await fetchImpl(url, {
    headers: { "user-agent": "droidlab-relay" },
    cf: { cacheTtl: 300, cacheEverything: true },
  });
  if (!upstream.ok || !upstream.body) return null;
  const headers = new Headers({
    "content-type": "application/vnd.android.package-archive",
    "content-disposition": 'attachment; filename="DroidLab-agent.apk"',
    "cache-control": "public, max-age=300",
    "x-content-type-options": "nosniff",
  });
  const length = upstream.headers.get("content-length");
  if (length) headers.set("content-length", length);
  return new Response(upstream.body, { headers });
}
