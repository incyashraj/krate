/* Store pictures for an app published before there were any (IC-1015).
 *
 * The hub's desk backfill asks the builder `POST /shots {hash}`. The builder
 * fetches the app's bytes from the hub, holds them to the hash, runs
 * `krate shots <file> --out <dir> --json` and answers the PNGs as base64.
 * Drives the REAL server with a fake hub and a fake `krate`, like
 * port.test.mjs. Pinned here:
 *   - only the hub (its builder secret) may ask;
 *   - bytes that are not the app asked for never reach the engine;
 *   - the engine's pictures come back with their kind and size.
 *
 *   node --test cloud/builder/test/store-shots.test.mjs
 */
import assert from "node:assert";
import test from "node:test";
import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { chmod, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer as probeServer } from "node:net";

const freePort = () => new Promise((resolve, reject) => {
  const probe = probeServer();
  probe.once("error", reject);
  probe.listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const BUILDER_PORT = await freePort();
const BUILDER = `http://127.0.0.1:${BUILDER_PORT}`;
const SECRET = "builder-secret-for-tests";

const APP = Buffer.from("pretend this is a .krate");
const HASH = createHash("sha256").update(APP).digest("hex");
const WRONG = "0".repeat(64);
const hub = createServer((req, res) => {
  if (req.url === `/a/${HASH}?dl=1`) return res.end(APP);
  if (req.url === `/a/${WRONG}?dl=1`) return res.end(Buffer.from("someone else's bytes"));
  res.statusCode = 404; res.end("");
});
await new Promise((r) => hub.listen(0, "127.0.0.1", r));

// The fake engine: `shots <file> --out <dir> --json` writes two PNG-ish
// files and prints the JSON line the real one prints, and records the
// bytes it was handed.
const fakeDir = await mkdtemp(join(tmpdir(), "krate-fake-"));
const seen = join(fakeDir, "seen.txt");
const krateBin = join(fakeDir, "krate");
await writeFile(krateBin, `#!/bin/sh
if [ "$1" = "shots" ]; then
  cat "$2" > "${seen}"
  mkdir -p "$4"
  printf 'phone-png' > "$4/phone-1.png"
  printf 'desktop-png' > "$4/desktop-1.png"
  echo "Taking the store pictures ..." 1>&2
  echo "{\\"shots\\":[{\\"path\\":\\"$4/phone-1.png\\",\\"kind\\":\\"phone\\",\\"w\\":804,\\"h\\":1748,\\"moment\\":\\"after 0.5 s\\"},{\\"path\\":\\"$4/desktop-1.png\\",\\"kind\\":\\"desktop\\",\\"w\\":1706,\\"h\\":1066,\\"moment\\":\\"after 0.8 s\\"}]}"
  exit 0
fi
exit 1
`.replaceAll("${seen}", seen));
await chmod(krateBin, 0o755);

const stateDir = await mkdtemp(join(tmpdir(), "krate-builder-"));
const server = spawn("node", ["cloud/builder/src/server.js"], {
  env: {
    ...process.env,
    PORT: String(BUILDER_PORT),
    KRATE_HUB: `http://127.0.0.1:${hub.address().port}`,
    KRATE_BUILDER_SECRET: SECRET,
    KRATE_BIN: krateBin,
    KRATE_STATE_DIR: stateDir,
    KRATE_AGENT: "claude",
  },
  stdio: ["ignore", "pipe", "pipe"],
});
let serverLog = "";
server.stdout.on("data", (b) => { serverLog += b; });
server.stderr.on("data", (b) => { serverLog += b; });
for (let i = 0; i < 100; i += 1) {
  try { if ((await fetch(`${BUILDER}/health`)).ok) break; } catch (e) {}
  await new Promise((r) => setTimeout(r, 100));
}
test.after(() => { server.kill(); hub.close(); });

const ask = (hash, secret = SECRET) => fetch(`${BUILDER}/shots`, {
  method: "POST",
  headers: { "content-type": "application/json", ...(secret ? { "x-krate-builder": secret } : {}) },
  body: JSON.stringify({ hash }),
});

test("only the hub may ask for store pictures", async () => {
  assert.equal((await ask(HASH, null)).status, 404);
  assert.equal((await ask(HASH, "a guess")).status, 404);
  assert.equal((await ask("not-a-hash")).status, 400);
});

test("bytes that are not the app asked for never reach the engine", async () => {
  const res = await ask(WRONG);
  const body = await res.json();
  assert.equal(res.status, 502, serverLog);
  assert.match(body.error, /not the app asked for/);
  assert.ok(!existsSync(seen), "the engine ran on the wrong bytes");
});

test("the engine's pictures come back as base64 with their kind and size", async () => {
  const res = await ask(HASH);
  const text = await res.text();
  assert.equal(res.status, 200, text + serverLog);
  const { shots } = JSON.parse(text);
  assert.deepEqual(shots.map((s) => [s.kind, s.w, s.h, Buffer.from(s.png, "base64").toString()]), [
    ["phone", 804, 1748, "phone-png"],
    ["desktop", 1706, 1066, "desktop-png"],
  ]);
  assert.equal(await readFile(seen, "utf8"), APP.toString(), "the engine got the app's own bytes");
});
