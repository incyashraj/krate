/* "Get Krate" from an app open in a tab (IC-1016): /get/<app>/<system>
 * hands out the release's own Player with the app in the same download.
 *
 * What must be true: the Mac download is the release's Player zip with
 * every one of its entries unchanged (the seal inside Krate Player.app is
 * files, so a changed byte is a broken signature) and the app and a
 * read-me beside it; the Windows download holds the installer as released,
 * the app and the steps; the Linux download, run, installs the player in
 * the home folder, keeps the app in ~/Krate Apps and opens it; a release
 * file that does not match its SHA256SUMS is never handed out; phones go
 * to the store when the switch is set and to an honest page before; a
 * team's app and an app without a release fall back to the receive page.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/get-krate.test.mjs
 */
import { test, beforeEach, afterEach } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, readFileSync, mkdirSync, chmodSync, existsSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHash } from "node:crypto";
import { orgEnv, call } from "./org-tools.mjs";
import { crc32 } from "../src/get-krate.js";

const HASH = "c".repeat(64);
const LINE = "v0123456789a";
const APP = new Uint8Array(Array.from({ length: 5000 }, (_, i) => (i * 7 + 3) & 255));
const V = "0.6.2";
const DL = (name) => `https://github.com/incyashraj/krate/releases/download/v${V}/${name}`;

/* A zip written by hand, entry by entry, the way `zip -qry` writes the
 * release's: a folder, a program (mode 755), a file. */
function handZip(files) {
  const locals = [];
  const centrals = [];
  let at = 0;
  for (const f of files) {
    const name = Buffer.from(f.name);
    const data = Buffer.from(f.data || "");
    const crc = crc32(new Uint8Array(data));
    const l = Buffer.alloc(30);
    l.writeUInt32LE(0x04034b50, 0); l.writeUInt16LE(10, 4); l.writeUInt16LE(0, 6); l.writeUInt16LE(0, 8);
    l.writeUInt32LE(crc, 14); l.writeUInt32LE(data.length, 18); l.writeUInt32LE(data.length, 22); l.writeUInt16LE(name.length, 26);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE((3 << 8) | 30, 4); c.writeUInt16LE(10, 6);
    c.writeUInt32LE(crc, 16); c.writeUInt32LE(data.length, 20); c.writeUInt32LE(data.length, 24); c.writeUInt16LE(name.length, 28);
    c.writeUInt32LE(((f.dir ? 0o40755 : f.mode || 0o100644) << 16) >>> 0, 38); c.writeUInt32LE(at, 42);
    locals.push(l, name, data);
    centrals.push(c, name);
    at += 30 + name.length + data.length;
  }
  const cd = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(files.length, 8); end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(at, 16);
  return new Uint8Array(Buffer.concat([...locals, cd, end]));
}

const PLAYER_EXE = "#!/bin/sh\nexec true\n";
const MAC_ZIP = handZip([
  { name: "Krate Player.app/", dir: true },
  { name: "Krate Player.app/Contents/", dir: true },
  { name: "Krate Player.app/Contents/MacOS/", dir: true },
  { name: "Krate Player.app/Contents/MacOS/Krate", data: PLAYER_EXE, mode: 0o100755 },
  { name: "Krate Player.app/Contents/_CodeSignature/CodeResources", data: "<plist>sealed</plist>\n" },
]);
const WIN_EXE = new Uint8Array(Array.from({ length: 70000 }, (_, i) => (i * 13 + 1) & 255));

/* A Linux release archive holding a stand-in `krate`: it says its
 * version, installs itself under the home folder as player-install does,
 * and "runs" an app by saying which file and its digest. */
const FAKE_KRATE = `#!/bin/sh
case "$1" in
  --version) echo "krate v${V}" ;;
  player-install)
    d="$HOME/.local/share/krate/bin"; mkdir -p "$d"; cp "$0" "$d/krate"; chmod 755 "$d/krate"; echo "Player: $d/krate" ;;
  run) if command -v sha256sum >/dev/null 2>&1; then s=$(sha256sum "$2" | cut -d' ' -f1); else s=$(shasum -a 256 "$2" | cut -d' ' -f1); fi
       echo "RAN $2 $s $3" ;;
esac
`;
function linuxTarball(arch) {
  const dir = mkdtempSync(join(tmpdir(), "krate-tar-"));
  const top = `krate-${V}-${arch}-unknown-linux-gnu`;
  mkdirSync(join(dir, top));
  writeFileSync(join(dir, top, "krate"), FAKE_KRATE);
  chmodSync(join(dir, top, "krate"), 0o755);
  writeFileSync(join(dir, top, "README.md"), "hello\n");
  execFileSync("tar", ["-czf", join(dir, "k.tgz"), "-C", dir, top]);
  const bytes = new Uint8Array(readFileSync(join(dir, "k.tgz")));
  rmSync(dir, { recursive: true, force: true });
  return bytes;
}
const LINUX_ARM = linuxTarball("aarch64");
const LINUX_X64 = linuxTarball("x86_64");

const FILES = {
  [`krate-app-${V}-aarch64-apple-darwin.zip`]: MAC_ZIP,
  [`krate-player-${V}-x86_64-pc-windows-msvc-setup.exe`]: WIN_EXE,
  [`krate-${V}-aarch64-unknown-linux-gnu.tar.gz`]: LINUX_ARM,
  [`krate-${V}-x86_64-unknown-linux-gnu.tar.gz`]: LINUX_X64,
};
const sha = (b) => createHash("sha256").update(b).digest("hex");
let sums = () => Object.entries(FILES).map(([n, b]) => `${sha(b)}  ${n}`).join("\n") + "\n";
const RELEASE = () => ({
  tag_name: `v${V}`,
  assets: [...Object.keys(FILES), "SHA256SUMS"].map((name) => ({ name, browser_download_url: DL(name), size: 1 })),
});

const realFetch = globalThis.fetch;
let downloads = [];
beforeEach(() => {
  downloads = [];
  globalThis.caches = { default: { match: async () => undefined, put: async () => {} } };
  globalThis.fetch = async (input, init) => {
    const url = String((input && input.url) || input);
    if (url === "https://api.github.com/repos/incyashraj/krate/releases/latest") {
      return new Response(JSON.stringify(RELEASE()), { headers: { "content-type": "application/json" } });
    }
    if (url.startsWith(DL(""))) {
      const name = url.slice(DL("").length);
      downloads.push(name);
      if (name === "SHA256SUMS") return new Response(sums());
      if (FILES[name]) return new Response(FILES[name]);
      return new Response("no", { status: 404 });
    }
    return realFetch(input, init);
  };
});
afterEach(() => {
  delete globalThis.caches;
  globalThis.fetch = realFetch;
  sums = () => Object.entries(FILES).map(([n, b]) => `${sha(b)}  ${n}`).join("\n") + "\n";
});

function hub(extra = {}) {
  const env = orgEnv(extra);
  env.BUNDLES._blobs.set(HASH, APP);
  env._kv.set(`app:${HASH}`, JSON.stringify({ name: "Tide Log: harbour/times", size: APP.length }));
  return env;
}

/* Every entry of a zip, read by Python's own zipfile (a reader that is
 * not this code), with its bytes and Unix mode. */
function readZip(bytes) {
  const dir = mkdtempSync(join(tmpdir(), "krate-zip-"));
  const file = join(dir, "z.zip");
  writeFileSync(file, bytes);
  const out = execFileSync("python3", ["-I", "-c", `
import json, sys, zipfile, base64
z = zipfile.ZipFile(sys.argv[1])
bad = z.testzip()
print(json.dumps({"bad": bad, "entries": [{"name": i.filename, "mode": i.external_attr >> 16, "data": base64.b64encode(z.read(i)).decode()} for i in z.infolist()]}))
`, file]).toString();
  rmSync(dir, { recursive: true, force: true });
  return JSON.parse(out);
}
const b64 = (b) => Buffer.from(b).toString("base64");

test("the Mac download is the release's Player zip, untouched, with the app and a read-me beside it", async () => {
  const env = hub();
  const res = await call(env, null, "GET", `/get/${HASH}/mac`);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "application/zip");
  assert.match(res.headers.get("content-disposition"), /filename="Tide Log harbour times - Krate\.zip"/);
  // The release's own bytes come first, every one of them.
  const cdOffset = new DataView(MAC_ZIP.buffer).getUint32(MAC_ZIP.length - 6, true);
  assert.deepEqual(res.bytes.subarray(0, cdOffset), MAC_ZIP.subarray(0, cdOffset));
  const z = readZip(res.bytes);
  assert.equal(z.bad, null, "every entry's CRC checks");
  const byName = Object.fromEntries(z.entries.map((e) => [e.name, e]));
  assert.deepEqual(Object.keys(byName), [
    "Krate Player.app/", "Krate Player.app/Contents/", "Krate Player.app/Contents/MacOS/",
    "Krate Player.app/Contents/MacOS/Krate", "Krate Player.app/Contents/_CodeSignature/CodeResources",
    "Tide Log harbour times.krate", "Read me first.txt",
  ]);
  assert.equal(byName["Krate Player.app/Contents/MacOS/Krate"].data, b64(PLAYER_EXE));
  assert.equal(byName["Krate Player.app/Contents/MacOS/Krate"].mode, 0o100755, "the player stays runnable");
  assert.equal(byName["Tide Log harbour times.krate"].data, b64(APP));
  assert.match(Buffer.from(byName["Read me first.txt"].data, "base64").toString(), /Double-click Tide Log harbour times to open it/);
});

test("the release file is fetched once and checked; a file that does not match its checksum is never handed out", async () => {
  const env = hub();
  assert.equal((await call(env, null, "GET", `/get/${HASH}/mac`)).status, 200);
  assert.equal((await call(env, null, "GET", `/get/${LINE.replace("v", "v")}/mac`)).status, 404, "a line nobody published is not on Krate");
  assert.equal((await call(env, null, "GET", `/get/${HASH}/mac`)).status, 200);
  assert.equal(downloads.filter((n) => n.endsWith(".zip")).length, 1, "kept after the first");

  const tampered = hub();
  sums = () => `${"0".repeat(64)}  krate-app-${V}-aarch64-apple-darwin.zip\n`;
  const res = await call(tampered, null, "GET", `/get/${HASH}/mac`);
  assert.equal(res.status, 302);
  assert.equal(res.headers.get("location"), `https://krate.tech/open/?a=${HASH}`);
  assert.equal(await tampered.BUNDLES.head(`player-kit/v${V}/krate-app-${V}-aarch64-apple-darwin.zip`), null, "nothing kept");
});

test("an Intel Mac whose release file is missing goes to the receive page, not a broken download", async () => {
  const res = await call(hub(), null, "GET", `/get/${HASH}/mac-intel`);
  assert.equal(res.status, 302);
  assert.equal(res.headers.get("location"), `https://krate.tech/open/?a=${HASH}`);
});

test("the Windows download holds the installer as released, the app and the steps", async () => {
  const res = await call(hub(), null, "GET", `/get/${HASH}/windows`);
  assert.equal(res.status, 200);
  const z = readZip(res.bytes);
  assert.equal(z.bad, null);
  assert.deepEqual(z.entries.map((e) => e.name), ["Krate Setup.exe", "Tide Log harbour times.krate", "Read me first.txt"]);
  assert.equal(z.entries[0].data, b64(WIN_EXE));
  assert.equal(z.entries[1].data, b64(APP));
  const steps = Buffer.from(z.entries[2].data, "base64").toString();
  assert.match(steps, /Double-click Krate Setup/);
  assert.match(steps, /More info, then Run anyway/);
  assert.match(steps, /2\. Double-click Tide Log harbour times\. It opens\./);
});

test("the Linux download, run, installs the player at home, keeps the app in ~/Krate Apps and opens it", async () => {
  // This machine's own kind of computer, so the script's fit check passes.
  const arm = /arm64|aarch64/.test(execFileSync("uname", ["-m"]).toString());
  const res = await call(hub(), null, "GET", `/get/${HASH}/${arm ? "linux-arm" : "linux"}`);
  assert.equal(res.status, 200);
  assert.match(res.headers.get("content-disposition"), /filename="Tide-Log-harbour-times-Krate\.sh"/);
  const dir = mkdtempSync(join(tmpdir(), "krate-home-"));
  const file = join(dir, "get.sh");
  writeFileSync(file, res.bytes);
  const env = { PATH: "/usr/bin:/bin:/usr/sbin:/sbin", HOME: dir, TMPDIR: dir };
  const out = execFileSync("sh", [file], { env, input: "" }).toString();
  const kept = join(dir, "Krate Apps", "Tide-Log-harbour-times.krate");
  assert.ok(existsSync(kept), out);
  assert.deepEqual(new Uint8Array(readFileSync(kept)), APP);
  assert.ok(existsSync(join(dir, ".local/share/krate/bin/krate")), "the player is installed under the home folder");
  assert.ok(statSync(join(dir, ".local/share/krate/bin/krate")).mode & 0o100);
  assert.equal(out.trim(), `RAN ${kept} ${sha(APP)} --consent`);
  // A second run finds the installed player and opens the app again.
  const again = execFileSync("sh", [file], { env, input: "" }).toString();
  assert.equal(again.trim(), `RAN ${kept} ${sha(APP)} --consent`);

  // One flipped byte in the player inside: it says the file is damaged
  // and installs nothing.
  const fresh = mkdtempSync(join(tmpdir(), "krate-home-"));
  const flipped = new Uint8Array(res.bytes);
  const start = Number(/player_start=(\d+)/.exec(Buffer.from(flipped.subarray(0, 2000)).toString())[1]);
  flipped[start + 100] ^= 0xff;
  writeFileSync(join(fresh, "get.sh"), flipped);
  let said = "";
  try { execFileSync("sh", [join(fresh, "get.sh")], { env: { ...env, HOME: fresh, TMPDIR: fresh }, input: "" }); } catch (e) { said = e.stdout.toString(); }
  assert.match(said, /This file is damaged/);
  assert.ok(!existsSync(join(fresh, ".local/share/krate/bin/krate")));
  rmSync(dir, { recursive: true, force: true });
  rmSync(fresh, { recursive: true, force: true });
});

test("phones: the store when the switch is set, the APK before Play, an honest page before either", async () => {
  const before = await call(hub(), null, "GET", `/get/${HASH}/ios`);
  assert.equal(before.status, 200);
  assert.match(before.body, /Krate for iPhone is on its way/);
  assert.match(before.body, /Add to Home Screen/);
  const android = await call(hub(), null, "GET", `/get/${HASH}/android`);
  assert.equal(android.status, 200);
  assert.match(android.body, /keeps working in your browser tab/);
  assert.deepEqual((await call(hub(), null, "GET", "/get/options")).body, { android: null, ios: null });

  const apk = "https://downloads.krate.tech/krate-player.apk";
  const withApk = hub({ ANDROID_PLAYER_APK_URL: apk });
  assert.equal((await call(withApk, null, "GET", `/get/${HASH}/android`)).headers.get("location"), apk);
  assert.deepEqual((await call(withApk, null, "GET", "/get/options")).body, { android: "apk", ios: null });

  const play = "https://play.google.com/store/apps/details?id=tech.krate.player";
  const store = "https://apps.apple.com/app/krate/id123";
  const listed = hub({ ANDROID_PLAYER_APK_URL: apk, PLAY_STORE_URL: play, APP_STORE_URL: store });
  assert.equal((await call(listed, null, "GET", `/get/${HASH}/android`)).headers.get("location"), play);
  assert.equal((await call(listed, null, "GET", `/get/${HASH}/ios`)).headers.get("location"), store);
  assert.deepEqual((await call(listed, null, "GET", "/get/options")).body, { android: "play", ios: "app-store" });
  // A store address that is not the store is not followed.
  const odd = hub({ PLAY_STORE_URL: "https://evil.example/krate.apk" });
  assert.equal((await call(odd, null, "GET", `/get/${HASH}/android`)).status, 200);
});

test("a team's app, a taken-down app and a missing one are never put in a download", async () => {
  const env = hub();
  env.BUNDLES._blobs.set(`${HASH}\u0000meta`, { customMetadata: { org: "acme" } });
  const team = await call(env, null, "GET", `/get/${HASH}/mac`);
  assert.equal(team.status, 302);
  assert.equal(team.headers.get("location"), `https://krate.tech/open/?a=${HASH}&private=1`);

  const down = hub();
  down._kv.set(`takedown:${HASH}`, JSON.stringify({ reason: "scam" }));
  assert.equal((await call(down, null, "GET", `/get/${HASH}/windows`)).status, 451);
  assert.equal((await call(hub(), null, "GET", `/get/${"d".repeat(64)}/linux`)).status, 404);
  assert.equal((await call(hub(), null, "GET", `/get/${HASH}/beos`)).status, 404);
});
