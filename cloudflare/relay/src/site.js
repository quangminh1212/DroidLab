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
:root{color-scheme:light dark;--fg:#1d1d1f;--mute:#5f6368;--glass:rgba(255,255,255,.58);--glass-hi:rgba(255,255,255,.82);--edge:rgba(255,255,255,.7);--edge-lo:rgba(0,0,0,.07);--accent:#0a64f0;--accent-fg:#fff;--code:rgba(0,0,0,.06);--shadow:0 1px 0 rgba(255,255,255,.8) inset,0 10px 30px rgba(30,40,80,.12)}
@media (prefers-color-scheme:dark){:root{--fg:#f5f5f7;--mute:#a1a1aa;--glass:rgba(40,44,56,.5);--glass-hi:rgba(60,66,82,.6);--edge:rgba(255,255,255,.14);--edge-lo:rgba(0,0,0,.4);--accent:#4c8dff;--accent-fg:#06101f;--code:rgba(255,255,255,.1);--shadow:0 1px 0 rgba(255,255,255,.08) inset,0 12px 36px rgba(0,0,0,.45)}}
*{box-sizing:border-box}
html{min-height:100%}
body{margin:0;min-height:100vh;color:var(--fg);font:16px/1.55 -apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI Variable","Segoe UI",system-ui,Roboto,sans-serif;-webkit-font-smoothing:antialiased;background:#e9edf6;background-image:radial-gradient(60vw 50vh at 12% 8%,#b9d4ff 0,transparent 70%),radial-gradient(55vw 55vh at 92% 12%,#e6c9ff 0,transparent 70%),radial-gradient(60vw 60vh at 60% 100%,#bff0e0 0,transparent 70%);background-attachment:fixed}
@media (prefers-color-scheme:dark){body{background:#0b0d14;background-image:radial-gradient(60vw 50vh at 12% 8%,#1c3a78 0,transparent 70%),radial-gradient(55vw 55vh at 92% 12%,#4a2a78 0,transparent 70%),radial-gradient(60vw 60vh at 60% 100%,#0f4a45 0,transparent 70%);background-attachment:fixed}}
.glass{background:var(--glass);border:1px solid var(--edge);box-shadow:var(--shadow);-webkit-backdrop-filter:blur(28px) saturate(180%);backdrop-filter:blur(28px) saturate(180%)}
@supports not ((backdrop-filter:blur(1px)) or (-webkit-backdrop-filter:blur(1px))){.glass{background:var(--glass-hi)}}
nav{position:sticky;top:12px;z-index:5;max-width:1080px;margin:12px auto 0;padding:10px 18px;border-radius:999px;display:flex;align-items:center;justify-content:space-between;width:calc(100% - 32px)}
nav b{font-weight:650;letter-spacing:-.01em}
nav a{color:var(--mute);text-decoration:none;font-size:.92rem;margin-left:18px}
nav a:hover{color:var(--fg)}
main{max-width:1080px;margin:0 auto;padding:72px 16px 32px}
.hero{max-width:720px}
h1{font-size:clamp(2.4rem,5.2vw,4rem);line-height:1.05;margin:0 0 16px;letter-spacing:-.035em;font-weight:700}
.lead{font-size:clamp(1.05rem,1.6vw,1.3rem);color:var(--mute);margin:0 0 30px;max-width:34em}
.btn{display:inline-block;background:var(--accent);color:var(--accent-fg);font-weight:600;text-decoration:none;padding:14px 26px;border-radius:999px;box-shadow:0 1px 0 rgba(255,255,255,.35) inset,0 8px 20px rgba(10,100,240,.35);transition:transform .15s ease,filter .15s ease}
.btn:hover{transform:translateY(-1px);filter:brightness(1.06)}
.btn:focus-visible,a:focus-visible{outline:3px solid var(--accent);outline-offset:3px;border-radius:8px}
.sub{color:var(--mute);font-size:.88rem;margin:14px 0 0;max-width:42em}
h2{font-size:1.2rem;margin:0 0 14px;letter-spacing:-.01em}
.grid{display:grid;grid-template-columns:repeat(4,1fr);gap:16px;margin-top:56px;padding:0;list-style:none;counter-reset:s}
.grid li{border-radius:22px;padding:20px 20px 22px;counter-increment:s}
.grid li::before{content:counter(s);display:grid;place-items:center;width:30px;height:30px;border-radius:50%;background:var(--accent);color:var(--accent-fg);font-weight:650;font-size:.9rem;margin-bottom:14px}
.grid p{margin:0;font-size:.95rem}
.card{border-radius:26px;padding:26px 28px;margin-top:16px;max-width:760px}
.card p{margin:0;color:var(--mute)}
code{background:var(--code);padding:2px 7px;border-radius:7px;font-size:.88em;font-family:ui-monospace,"SF Mono",Consolas,monospace;white-space:nowrap}
a{color:var(--accent)}
footer{max-width:1080px;margin:24px auto 0;padding:24px 16px 40px;color:var(--mute);font-size:.9rem}
@media (max-width:900px){.grid{grid-template-columns:repeat(2,1fr)}}
@media (max-width:560px){.grid{grid-template-columns:1fr}main{padding-top:48px}nav a:not(:last-child){display:none}}
@media (prefers-reduced-motion:reduce){*{transition:none!important}}
</style>
</head>
<body>
<nav class="glass" aria-label="Main">
  <b>DroidLab</b>
  <span><a href="#how">How it works</a><a href="#privacy">Privacy</a><a href="https://github.com/${REPO}">GitHub</a></span>
</nav>
<main>
  <div class="hero">
    <h1>adb on your phone, no cable.</h1>
    <p class="lead">Connect your computer to an Android phone over Wi-Fi, even when they are on different networks.</p>
    <a class="btn" href="/download">Download for Android</a>
    <p class="sub">APK, Android 8 or newer. Alpha build, signed with a debug key. Allow installs from your browser when asked.</p>
  </div>

  <ol class="grid" id="how" aria-label="How it works">
    <li class="glass"><h2>Install</h2><p>Put the app on the phone and turn on <b>Developer options &rarr; Wireless debugging</b>.</p></li>
    <li class="glass"><h2>Start</h2><p>On the computer open DroidLab &rarr; <b>Remote</b>, enter <code>wss://adb.xlabrnd.com</code>, press Start. A QR appears.</p></li>
    <li class="glass"><h2>Pair</h2><p>In the phone app press <b>Scan invite QR</b>. Pair once with the code, then press Connect.</p></li>
    <li class="glass"><h2>Use</h2><p>Run <code>adb devices</code> on the computer. The phone is there.</p></li>
  </ol>

  <section class="card glass" id="privacy">
    <h2>Private by design</h2>
    <p>This server only passes bytes between your two devices. The adb session is encrypted end to end, so it cannot read or change anything. The phone only opens the ports it announced itself, and the QR carries a one-time secret: treat it like a password.</p>
  </section>
</main>
<footer>
  <a href="https://github.com/${REPO}">Source on GitHub</a> &middot;
  <a href="https://github.com/${REPO}/releases">All releases</a> &middot;
  <a href="/health">Status</a>
</footer>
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
