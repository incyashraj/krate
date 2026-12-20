// "Get Krate" on an app opened from a link (IC-1016): one download for
// this device that brings the Krate Player AND the app the person was
// using, so the first thing Krate opens is that app, not Studio.
//
//   GET /get/options            which store links are live (the page asks)
//   GET /get/<app>/<system>     the download, made for that app
//
// <app> is the app's content address (64 hex) or its own link (v + 11 hex).
// <system> is mac, mac-intel, windows, windows-arm, linux, linux-arm,
// android or ios.
//
// How the download is made. The big part of every desktop download is the
// same for everyone: the release's own signed Player, as GitHub has it.
// The hub keeps one copy of each per release in R2 (fetched once, checked
// against the release's SHA256SUMS) and stitches the app onto it as the
// bytes go out, so nobody waits for anything to be built:
//
//   - Mac: the release's notarized "Krate Player.app" zip, with the app's
//     .krate and a read-me added beside it. The release zip's own entries
//     go out byte for byte (the seal and Apple's stapled ticket are files
//     inside the bundle, untouched); only the zip's directory is rewritten
//     to list the two new files. Opening the download gives one folder;
//     double-clicking the app opens it in the Player beside it. That works
//     with the Player already released: macOS hands a double-clicked
//     document to the app that owns its type, wherever the app was run from.
//     The gift opener's "find the file next to me" does not, on a stranger's
//     Mac: Gatekeeper runs a downloaded app from a hidden copy of itself
//     (App Translocation) that has nothing next to it (K-1452).
//   - Windows: one zip holding the release's Player installer and the app.
//     Unsigned until there is a certificate (K-212), so SmartScreen shows
//     its blue screen once, for the installer.
//   - Linux: one shell file, the same shape `krate wrap --for linux` makes:
//     a short script, then the release's own Linux archive, then the app.
//     Run once, it installs the Player in the home folder (no root), keeps
//     the app in ~/Krate Apps and opens it.
//   - Android: the Player's APK until it is on Play, then its Play page
//     (PLAY_STORE_URL is the one switch). The same link opens in the app.
//   - iPhone: the App Store page once listed (APP_STORE_URL). Until then
//     the page keeps the app in the tab and offers the Home Screen.

export const GET_PATH = /^\/get\/(?:([0-9a-f]{64})|(v[0-9a-f]{11}))\/(mac|mac-intel|windows|windows-arm|linux|linux-arm|android|ios)\/?$/;

/// The release asset each desktop download is built on.
export const PLAYER_ASSETS = {
  mac: (v) => `krate-app-${v}-aarch64-apple-darwin.zip`,
  "mac-intel": (v) => `krate-app-${v}-x86_64-apple-darwin.zip`,
  windows: (v) => `krate-player-${v}-x86_64-pc-windows-msvc-setup.exe`,
  "windows-arm": (v) => `krate-player-${v}-aarch64-pc-windows-msvc-setup.exe`,
  linux: (v) => `krate-${v}-x86_64-unknown-linux-gnu.tar.gz`,
  "linux-arm": (v) => `krate-${v}-aarch64-unknown-linux-gnu.tar.gz`,
};

/// The receive page, which works for every app and every device: where a
/// download that cannot be made sends the person instead of a dead end.
export const OPEN_PAGE = "https://krate.tech/open/";

const enc = new TextEncoder();

/// What the page needs to label its button on a phone: whether the stores
/// carry the Player yet, and whether an Android APK is there before Play.
export function getOptions(env, release) {
  const play = storeUrl(env.PLAY_STORE_URL, /^https:\/\/play\.google\.com\//);
  const appStore = storeUrl(env.APP_STORE_URL, /^https:\/\/apps\.apple\.com\//);
  const apk = apkUrl(env, release);
  return {
    android: play ? "play" : apk ? "apk" : null,
    ios: appStore ? "app-store" : null,
  };
}

function storeUrl(value, shape) {
  const v = String(value || "").trim();
  return shape.test(v) ? v : null;
}

/// The Player's APK: the address the founder set, else a release asset
/// named krate-player-<version>.apk, else none.
function apkUrl(env, release) {
  const set = String(env.ANDROID_PLAYER_APK_URL || "").trim();
  if (/^https:\/\//.test(set)) return set;
  const hit = release && Array.isArray(release.assets)
    ? release.assets.find((a) => /^krate-player-[\w.-]*\.apk$/.test(String(a && a.name)))
    : null;
  return hit && /^https:\/\/github\.com\//.test(String(hit.browser_download_url || "")) ? hit.browser_download_url : null;
}

/**
 * GET /get/<app>/<system>. `deps`:
 *   release()         the /release/latest answer, or null
 *   currentHash(line) the hash an app's own link is on now, or null
 *   page(title, html, status) the hub's page shell
 *   fetch             for the release's files on GitHub
 */
export async function getKrateRoute(request, env, deps) {
  const m = GET_PATH.exec(new URL(request.url).pathname);
  if (!m) return null;
  const system = m[3];
  let hash = m[1] || null;
  if (!hash) hash = await deps.currentHash(m[2]);
  const fallback = (why) => redirect(`${OPEN_PAGE}?a=${hash || ""}`, why);
  if (!hash) return deps.page("Krate", "<h1>This app is not on Krate</h1><p>The link may be mistyped, or the app was removed.</p>", 404);

  const release = await deps.release().catch(() => null);
  count(env, system, hash);
  if (system === "android") {
    const play = storeUrl(env.PLAY_STORE_URL, /^https:\/\/play\.google\.com\//);
    if (play) return redirect(play, "play");
    const apk = apkUrl(env, release);
    if (apk) return redirect(apk, "apk");
    return deps.page("Krate for Android",
      `<h1>Krate for Android is on its way</h1><p>This app keeps working in your browser tab in the meantime, with nothing to install.</p><p><a href="/run/${hash}">Back to the app</a></p>`, 200);
  }
  if (system === "ios") {
    const store = storeUrl(env.APP_STORE_URL, /^https:\/\/apps\.apple\.com\//);
    if (store) return redirect(store, "app-store");
    return deps.page("Krate for iPhone",
      `<h1>Krate for iPhone is on its way</h1><p>This app keeps working in Safari in the meantime. To keep it, tap Share, then Add to Home Screen: it opens full screen and keeps its data.</p><p><a href="/run/${hash}">Back to the app</a></p>`, 200);
  }

  const app = await publicApp(env, hash);
  if (app.refuse) return app.refuse(deps.page);
  // A team's own app is not handed out in a download anyone could forward;
  // the receive page signs them in instead.
  if (app.private) return redirect(`${OPEN_PAGE}?a=${hash}&private=1`, "private");

  const version = release && /^v(\d[\w.-]*)$/.exec(String(release.tag_name || ""));
  if (!version) return fallback("no-release");
  const assetName = PLAYER_ASSETS[system](version[1]);
  let kit;
  try {
    kit = await playerKit(env, release, assetName, deps.fetch || fetch);
  } catch (e) {
    console.error("get-krate kit", assetName, e && e.message);
    return fallback("no-kit");
  }
  if (!kit) return fallback("no-asset");

  const name = fileName(app.name);
  const bytes = app.bytes;
  if (system === "mac" || system === "mac-intel") {
    return download(await macZip(env, kit, name, bytes), `${name} - Krate.zip`, "application/zip");
  }
  if (system === "windows" || system === "windows-arm") {
    return download(windowsZip(env, kit, name, bytes), `${name} - Krate.zip`, "application/zip");
  }
  return download(linuxScript(env, kit, name, bytes, version[1], system === "linux-arm" ? "aarch64" : "x86_64"),
    `${name.replace(/\s+/g, "-")}-Krate.sh`, "application/x-sh");
}

function redirect(location, why) {
  return new Response(null, { status: 302, headers: { location, "cache-control": "no-store", "x-krate-get": why } });
}

/// One point per press, beside the opens (K-1132): which system asked.
function count(env, system, hash) {
  try {
    if (env.USAGE) env.USAGE.writeDataPoint({ blobs: ["get-krate", system, hash, new Date().toISOString().slice(0, 10)], doubles: [1] });
  } catch (_) { /* counting never stops a download */ }
}

/// The app, as the link names it: its bytes and name, or why not.
async function publicApp(env, hash) {
  const takedown = await env.APPS.get(`takedown:${hash}`);
  if (takedown) return { refuse: (page) => page("Krate", "<h1>This app was taken down</h1><p>Krate took it down, and it does not open.</p>", 451) };
  let object = await env.BUNDLES.get(hash);
  if (!object) {
    const blob = await env.APPS.get(`bigkey:${hash}`);
    if (blob) object = await env.BUNDLES.get(blob);
  }
  if (!object) return { refuse: (page) => page("Krate", "<h1>This app is not on Krate</h1><p>The link may be mistyped, or the app was removed.</p>", 404) };
  if (object.customMetadata && object.customMetadata.org) {
    if (object.body && object.body.cancel) await object.body.cancel().catch(() => {});
    return { private: true };
  }
  const bytes = new Uint8Array(await object.arrayBuffer());
  let name = "";
  try { name = JSON.parse((await env.APPS.get(`app:${hash}`)) || "{}").name || ""; } catch (_) { /* named by default */ }
  return { bytes, name };
}

/// A name for files: the app's own words, without anything a file system
/// or a shell would read as something else.
export function fileName(name) {
  const clean = String(name || "").normalize("NFKC").replace(/[^\p{L}\p{N} ._()-]+/gu, " ").replace(/\s+/g, " ").replace(/^[\s.]+|[\s.]+$/g, "").slice(0, 48).trim();
  return clean || "App";
}

// ------------------------------------------------------------ the kit

/// The release file `name`, kept in R2 under player-kit/<tag>/: fetched
/// from GitHub once, checked against the release's SHA256SUMS, with what
/// stitching needs worked out once (its CRC-32, and for a zip where its
/// directory starts). Returns { key, size, crc32, cd } or null when the
/// release has no such file.
export async function playerKit(env, release, name, fetchImpl = fetch) {
  const key = `player-kit/${release.tag_name}/${name}`;
  const kept = await env.BUNDLES.head(key);
  if (kept && kept.customMetadata && kept.customMetadata.crc32) return kitOf(key, kept);
  const asset = (release.assets || []).find((a) => a && a.name === name);
  const sums = (release.assets || []).find((a) => a && a.name === "SHA256SUMS");
  if (!asset || !sums) return null;
  const sumsText = await (await fetchOk(fetchImpl, sums.browser_download_url)).text();
  const line = sumsText.split("\n").find((l) => l.trim().split(/\s+/).pop().replace(/^\*/, "") === name);
  if (!line) throw new Error(`${name} is not in the release's SHA256SUMS`);
  const want = line.trim().split(/\s+/)[0].toLowerCase();
  const bytes = new Uint8Array(await (await fetchOk(fetchImpl, asset.browser_download_url)).arrayBuffer());
  const got = hex(await crypto.subtle.digest("SHA-256", bytes));
  if (got !== want) throw new Error(`${name} does not match the release's checksum`);
  const meta = { sha256: got, crc32: String(crc32(bytes)) };
  if (name.endsWith(".zip")) Object.assign(meta, zipDirectory(bytes));
  const put = await env.BUNDLES.put(key, bytes, { customMetadata: meta });
  return kitOf(key, put || { size: bytes.byteLength, customMetadata: meta });
}

function kitOf(key, object) {
  const m = object.customMetadata || {};
  return {
    key,
    size: object.size,
    sha256: m.sha256,
    crc32: Number(m.crc32),
    cd: m.cdOffset ? { offset: Number(m.cdOffset), size: Number(m.cdSize), entries: Number(m.entries) } : null,
  };
}

async function fetchOk(fetchImpl, url) {
  const r = await fetchImpl(url, { redirect: "follow", headers: { "user-agent": "krate-hub" } });
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r;
}

const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");

/// Where a zip's central directory is, from its end record. Zip64 and a
/// multi-disk zip are refused: no release file is either.
export function zipDirectory(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  for (let i = bytes.length - 22; i >= Math.max(0, bytes.length - 22 - 65535); i--) {
    if (view.getUint32(i, true) !== 0x06054b50) continue;
    const entries = view.getUint16(i + 10, true);
    const cdSize = view.getUint32(i + 12, true);
    const cdOffset = view.getUint32(i + 16, true);
    if (view.getUint16(i + 4, true) !== 0 || entries === 0xffff || cdOffset === 0xffffffff) throw new Error("not a plain zip");
    if (cdOffset + cdSize !== i) throw new Error("the zip's directory is not where its end says");
    return { cdOffset: String(cdOffset), cdSize: String(cdSize), entries: String(entries) };
  }
  throw new Error("not a zip");
}

// ------------------------------------------------------------ zips

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

export function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/// The DOS date and time a zip entry carries, for now.
function dosTime(now = new Date()) {
  const time = (now.getUTCHours() << 11) | (now.getUTCMinutes() << 5) | Math.floor(now.getUTCSeconds() / 2);
  const date = ((now.getUTCFullYear() - 1980) << 9) | ((now.getUTCMonth() + 1) << 5) | now.getUTCDate();
  return { time, date };
}

/// A stored (uncompressed) entry: its local header, and its directory
/// record at `offset`. A .krate is already compressed, and a read-me is
/// small. `unix` marks it as made on Unix, so the mode below is kept.
export function storedEntry(name, size, crc, offset, { mode = 0o644, unix = true } = {}) {
  const nameBytes = enc.encode(name);
  const { time, date } = dosTime();
  const local = new Uint8Array(30 + nameBytes.length);
  const l = new DataView(local.buffer);
  l.setUint32(0, 0x04034b50, true);
  l.setUint16(4, 20, true);
  l.setUint16(6, 0x0800, true); // the name is UTF-8
  l.setUint16(8, 0, true); // stored
  l.setUint16(10, time, true);
  l.setUint16(12, date, true);
  l.setUint32(14, crc, true);
  l.setUint32(18, size, true);
  l.setUint32(22, size, true);
  l.setUint16(26, nameBytes.length, true);
  l.setUint16(28, 0, true);
  local.set(nameBytes, 30);
  const central = new Uint8Array(46 + nameBytes.length);
  const c = new DataView(central.buffer);
  c.setUint32(0, 0x02014b50, true);
  c.setUint16(4, unix ? (3 << 8) | 20 : 20, true);
  c.setUint16(6, 20, true);
  c.setUint16(8, 0x0800, true);
  c.setUint16(10, 0, true);
  c.setUint16(12, time, true);
  c.setUint16(14, date, true);
  c.setUint32(16, crc, true);
  c.setUint32(20, size, true);
  c.setUint32(24, size, true);
  c.setUint16(28, nameBytes.length, true);
  c.setUint32(38, unix ? ((0o100000 | mode) << 16) >>> 0 : 0, true);
  c.setUint32(42, offset, true);
  central.set(nameBytes, 46);
  return { local, central };
}

export function endRecord(entries, cdSize, cdOffset) {
  const e = new Uint8Array(22);
  const v = new DataView(e.buffer);
  v.setUint32(0, 0x06054b50, true);
  v.setUint16(8, entries, true);
  v.setUint16(10, entries, true);
  v.setUint32(12, cdSize, true);
  v.setUint32(16, cdOffset, true);
  return e;
}

/// Parts become one body: each is bytes, or a function returning a
/// ReadableStream (an R2 read), read in turn as the download goes out.
function body(parts) {
  const total = parts.reduce((n, p) => n + p.size, 0);
  let i = 0;
  let reader = null;
  const stream = new ReadableStream({
    async pull(ctl) {
      for (;;) {
        if (reader) {
          const { done, value } = await reader.read();
          if (!done) { ctl.enqueue(value); return; }
          reader = null;
          i++;
          continue;
        }
        if (i >= parts.length) { ctl.close(); return; }
        const p = parts[i];
        if (p.bytes) { i++; if (p.bytes.length) { ctl.enqueue(p.bytes); return; } continue; }
        reader = (await p.stream()).getReader();
      }
    },
    cancel() { if (reader) reader.cancel().catch(() => {}); },
  });
  return { stream, total };
}

const bytesPart = (b) => ({ bytes: b, size: b.length });

/// A part of a kit file, read from R2 when the download reaches it.
function kitPart(env, key, offset, length) {
  return {
    size: length,
    stream: async () => {
      const o = await env.BUNDLES.get(key, { range: { offset, length } });
      if (!o) throw new Error(`${key} is gone`);
      return o.body instanceof ReadableStream ? o.body : new Response(o.body).body;
    },
  };
}

function download({ stream, total }, filename, type) {
  let out = stream;
  const headers = {
    "content-type": type,
    "content-disposition": `attachment; filename="${filename.replace(/["\\]/g, "")}"; filename*=UTF-8''${encodeURIComponent(filename)}`,
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
  };
  // A length the browser can show progress against: Workers send it only
  // for a stream whose length is fixed up front.
  if (typeof FixedLengthStream === "function") {
    const fixed = new FixedLengthStream(total);
    stream.pipeTo(fixed.writable).catch(() => {});
    out = fixed.readable;
  } else {
    headers["content-length"] = String(total);
  }
  return new Response(out, { status: 200, headers });
}

const MAC_READ_ME = (name) => `${name}\n\n` +
  `Double-click ${name} to open it.\n\n` +
  "The first time, your Mac asks if you are sure, because it came from the internet.\n" +
  "Click Open. Krate is signed and notarized by Apple.\n\n" +
  "If your Mac asks which app should open it, choose Krate Player in this folder.\n\n" +
  `Krate Player, in this folder, is the free player that runs ${name}. Move both to\n` +
  "Applications or anywhere you like: every Krate app anyone sends you then opens\n" +
  "with a double-click.\n\n" +
  "More at krate.tech/open\n";

const WINDOWS_READ_ME = (name) => `${name}\r\n\r\n` +
  "1. Double-click Krate Setup. It installs the free Krate Player for you only,\r\n" +
  "   with no administrator password.\r\n" +
  "   Windows may show a blue \"Windows protected your PC\" screen first:\r\n" +
  "   click More info, then Run anyway.\r\n" +
  `2. Double-click ${name}. It opens.\r\n\r\n` +
  "After that, every Krate app anyone sends you opens with a double-click.\r\n" +
  "More at krate.tech/open\r\n";

/// The Mac download: the release's Player zip, then the app and a read-me.
export async function macZip(env, kit, name, app) {
  if (!kit.cd) throw new Error("the Player zip has no directory on record");
  const readme = enc.encode(MAC_READ_ME(name));
  const appEntry = storedEntry(`${name}.krate`, app.length, crc32(app), kit.cd.offset);
  const readOffset = kit.cd.offset + appEntry.local.length + app.length;
  const readEntry = storedEntry("Read me first.txt", readme.length, crc32(readme), readOffset);
  const cdOffset = readOffset + readEntry.local.length + readme.length;
  const cdSize = kit.cd.size + appEntry.central.length + readEntry.central.length;
  return body([
    kitPart(env, kit.key, 0, kit.cd.offset),
    bytesPart(appEntry.local), bytesPart(app),
    bytesPart(readEntry.local), bytesPart(readme),
    kitPart(env, kit.key, kit.cd.offset, kit.cd.size),
    bytesPart(appEntry.central), bytesPart(readEntry.central),
    bytesPart(endRecord(kit.cd.entries + 2, cdSize, cdOffset)),
  ]);
}

/// The Windows download: the Player's installer, the app, and the steps.
export function windowsZip(env, kit, name, app) {
  const readme = enc.encode(WINDOWS_READ_ME(name));
  const setup = storedEntry("Krate Setup.exe", kit.size, kit.crc32, 0, { unix: false });
  const appAt = setup.local.length + kit.size;
  const appEntry = storedEntry(`${name}.krate`, app.length, crc32(app), appAt, { unix: false });
  const readAt = appAt + appEntry.local.length + app.length;
  const readEntry = storedEntry("Read me first.txt", readme.length, crc32(readme), readAt, { unix: false });
  const cdOffset = readAt + readEntry.local.length + readme.length;
  const cd = [setup.central, appEntry.central, readEntry.central];
  return body([
    bytesPart(setup.local), kitPart(env, kit.key, 0, kit.size),
    bytesPart(appEntry.local), bytesPart(app),
    bytesPart(readEntry.local), bytesPart(readme),
    ...cd.map(bytesPart),
    bytesPart(endRecord(3, cd.reduce((n, b) => n + b.length, 0), cdOffset)),
  ]);
}

/// The Linux download: a script, the release's archive, the app.
export function linuxScript(env, kit, name, app, version, arch) {
  const stem = name.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^-+|-+$/g, "") || "App";
  let header = "";
  let len = 0;
  for (let i = 0; i < 6; i++) {
    header = linuxHeader({ name, stem, playerStart: len, playerSize: kit.size, digest: kit.sha256, arch, version, appStart: len + kit.size });
    const n = enc.encode(header).length;
    if (n === len) break;
    len = n;
  }
  const head = enc.encode(header);
  if (head.length !== len) throw new Error("could not settle the script's header");
  return body([bytesPart(head), kitPart(env, kit.key, 0, kit.size), bytesPart(app)]);
}

/// The script at the top of the Linux download. The same steps as the
/// gift `krate wrap --for linux` writes (crates/cli/src/main.rs
/// linux_player_header), with the release's archive in place of a gzip of
/// one engine, and the app kept in ~/Krate Apps rather than a temporary
/// folder, so it is still there tomorrow.
export function linuxHeader({ name, stem, playerStart, playerSize, digest, arch, version, appStart }) {
  const said = name.replace(/[^\p{L}\p{N} ._()-]+/gu, " ");
  return `#!/bin/sh
# ${said} -- a Krate app, with the free Krate player inside.
#
# Run me: sh this-file. If this computer has no Krate, I install the player
# for you first (into your home folder, no root, nothing more downloaded),
# then ${said} opens. It stays in ~/Krate Apps, and every .krate file anyone
# sends you opens with a double-click.
set -u
player_start=${playerStart}
player_size=${playerSize}
player_sha256=${digest}
player_arch=${arch}
player_version=${version}
app_start=${appStart}
self="$0"
ask() {
  if [ -t 0 ]; then
    printf '%s [Y/n] ' "$1"
    read -r answer || answer=n
    case "$answer" in n*|N*) return 1 ;; esac
    return 0
  fi
  if command -v zenity >/dev/null 2>&1; then zenity --question --title=Krate --text="$1"; return; fi
  if command -v kdialog >/dev/null 2>&1; then kdialog --title Krate --yesno "$1"; return; fi
  return 0
}
digest() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  else shasum -a 256 "$1" | cut -d' ' -f1; fi
}
version_of() {
  "$1" --version 2>/dev/null | head -n 1 | sed -E 's/^[^0-9]*([0-9]+(\\.[0-9]+)*).*$/\\1/'
}
newer() {
  awk -v a="$1" -v b="$2" 'BEGIN { n = split(a, x, "."); m = split(b, y, ".");
    k = n > m ? n : m; for (i = 1; i <= k; i++) { p = x[i] + 0; q = y[i] + 0;
    if (p > q) exit 0; if (p < q) exit 1 } exit 1 }'
}
best=""
best_version=""
for c in "$(command -v krate 2>/dev/null)" "$HOME/.local/bin/krate" "\${XDG_DATA_HOME:-$HOME/.local/share}/krate/bin/krate"; do
  [ -n "$c" ] && [ -x "$c" ] || continue
  v="$(version_of "$c")"
  [ -n "$v" ] || continue
  if [ -z "$best" ] || newer "$v" "$best_version"; then best="$c"; best_version="$v"; fi
done
machine="$(uname -m)"
fits=1
if [ "$machine" != "$player_arch" ] && ! { [ "$machine" = arm64 ] && [ "$player_arch" = aarch64 ]; }; then fits=0; fi
if [ -z "$best" ] && [ "$fits" = 0 ]; then
  echo "${said} runs on Krate. The player inside this file is for $player_arch computers, and this one is $machine."
  echo "Get Krate once from https://krate.tech/open, then run this file again."
  exit 1
fi
if [ "$fits" = 1 ] && { [ -z "$best" ] || newer "$player_version" "$best_version"; }; then
  if [ -z "$best" ]; then
    question="${said} runs on Krate, a free player that comes with it. Install it now? (your home folder, no password)"
  else
    question="${said} needs a newer Krate than the one here ($best_version). The newer one ($player_version) comes with it. Update now? (no password)"
  fi
  if ask "$question"; then
    work="$(mktemp -d "\${TMPDIR:-/tmp}/krate-get.XXXXXX")" || exit 1
    tail -c +$((player_start + 1)) "$self" | head -c "$player_size" > "$work/krate.tar.gz"
    if [ "$(digest "$work/krate.tar.gz")" != "$player_sha256" ]; then
      rm -rf "$work"
      echo "This file is damaged: the player inside it does not match. Download it again."
      exit 1
    fi
    tar -xzf "$work/krate.tar.gz" -C "$work" --strip-components=1 "krate-$player_version-$player_arch-unknown-linux-gnu/krate"
    chmod 755 "$work/krate"
    installed="$("$work/krate" player-install | sed -n 's/^Player: //p' | tail -n 1)"
    rm -rf "$work"
    if [ -n "$installed" ] && [ -x "$installed" ]; then
      best="$installed"; best_version="$player_version"
    elif [ -z "$best" ]; then
      echo "Krate could not be installed from this file. Get it from https://krate.tech/open"
      exit 1
    fi
  elif [ -z "$best" ]; then
    exit 0
  fi
fi
apps="$HOME/Krate Apps"
mkdir -p "$apps" || exit 1
app="$apps/${stem}.krate"
tail -c +$((app_start + 1)) "$self" > "$app.part" && mv -f "$app.part" "$app"
exec "$best" run "$app" --consent
# ---- the player and the app follow; nothing below this line is a script ----
`;
}
