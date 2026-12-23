/* The engine a hosted build runs is never counted as a person's install
 * (K-1540, the builder's half).
 *
 * `krate` counts usage unless KRATE_NO_USAGE is set, and the Fly builder
 * never set it: every hosted build read as a fresh install on a new machine,
 * tagged cloud, inflating installs. Drives the real server in dev mode with
 * KRATE_NO_USAGE taken out of its own environment and a fake engine that
 * writes down what it was given.
 *
 *   node cloud/builder/test/engine-not-counted.test.mjs
 */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { chmod, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer as probeServer } from "node:net";

const freePort = () => new Promise((resolve, reject) => {
  const probe = probeServer();
  probe.once("error", reject);
  probe.listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const PORT = await freePort();
const BASE = `http://127.0.0.1:${PORT}`;

const dir = await mkdtemp(join(tmpdir(), "krate-nousage-"));
const seen = join(dir, "seen.log");
const bin = join(dir, "krate");
await writeFile(bin, `#!/bin/sh
echo "$1 KRATE_NO_USAGE=\${KRATE_NO_USAGE:-unset}" >> "${seen}"
if [ "$1" = "create" ]; then
  out=""; prev=""
  for a in "$@"; do if [ "$prev" = "--output" ]; then out="$a"; fi; prev="$a"; done
  echo "==> packing"
  printf 'not-a-real-bundle' > "$out"
  exit 0
fi
exit 1
`);
await chmod(bin, 0o755);

const env = { ...process.env, PORT: String(PORT), KRATE_BIN: bin, KRATE_STATE_DIR: join(dir, "state"),
  KRATE_AGENT: "claude", KRATE_BUILDER_DEV: "1" };
delete env.KRATE_HUB;
// Whatever the machine running this test says, the builder is not told.
delete env.KRATE_NO_USAGE;
delete env.DO_NOT_TRACK;
const proc = spawn("node", ["cloud/builder/src/server.js"], { env, stdio: ["ignore", "pipe", "pipe"] });
let out = "";
proc.stdout.on("data", (b) => { out += b; });
proc.stderr.on("data", (b) => { out += b; });
process.on("exit", () => { try { proc.kill("SIGKILL"); } catch (e) {} });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(check, ms = 20000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try { const v = await check(); if (v) return v; } catch (e) { /* not yet */ }
    await sleep(100);
  }
  throw new Error(`timed out; builder said:\n${out}`);
}

await until(async () => (await fetch(`${BASE}/health`)).ok);
const res = await fetch(`${BASE}/build`, {
  method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ request: "a tide clock" }),
});
assert.equal(res.status, 200, await res.clone().text());
const { id } = await res.json();
await until(async () => {
  const s = await (await fetch(`${BASE}/build/${id}`)).json();
  return s.state === "done" || s.state === "failed";
});

const lines = (await readFile(seen, "utf8")).trim().split("\n");
const create = lines.find((l) => l.startsWith("create "));
assert.ok(create, `the engine was asked to build: ${lines.join(" | ")}`);
for (const line of lines) assert.match(line, /KRATE_NO_USAGE=1$/, `every engine run is told not to count: ${line}`);
proc.kill("SIGKILL");
console.log(`OK -- every engine the builder ran (${lines.length}: ${lines.map((l) => l.split(" ")[0]).join(", ")}) had KRATE_NO_USAGE=1`);
