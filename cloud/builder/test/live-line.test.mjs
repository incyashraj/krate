/* The line a running build shows keeps out what the failed tail keeps out
 * (K-1535).
 *
 * The tab appends job.line to its build log as it polls. job.line took any
 * lower-case engine line under 90 characters, so a dev builder polled live
 * showed `krate-spend: {"usd": 0.4231, ...}` and then "could not reach the
 * AI: connection reset" -- the spend and the vendor trouble the failed
 * build's tail leaves out. Drives the real server in dev mode (no hub, a
 * fake engine) whose engine prints one line, then waits for the test to
 * say go: after each of our lines the build still shows the last readable
 * one, and a readable line in colour shows without its colour codes.
 *
 *   node cloud/builder/test/live-line.test.mjs
 */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { chmod, mkdtemp, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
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

// What the engine prints, in order: [line, what the build should show after it].
const GOOD = "writing the first screen";
const STEPS = [
  [GOOD, GOOD],
  ['krate-spend: {"usd": 0.4231, "model": "claude-opus-5", "rounds": 2}', GOOD],
  ["could not reach the AI: connection reset", GOOD],
  ["anthropic returned 529 overloaded", GOOD],
  ["the rate limit was hit, waiting", GOOD],
  ["reading /work/b1/src/lib.rs", GOOD],
  ["using sk-ant-abcdefghijklmnop for this run", GOOD],
  ["sandbox uid 10001 is ready", GOOD],
  ["\u001b[32mchecking it builds\u001b[0m", "checking it builds"],
];

const dir = await mkdtemp(join(tmpdir(), "krate-liveline-"));
const bin = join(dir, "krate");
const esc = (s) => s.replaceAll("'", "'\\''");
await writeFile(bin, `#!/bin/sh
if [ "$1" = "create" ]; then
${STEPS.map(([line], i) => `  printf '%s\\n' '${esc(line)}'
  touch "${dir}/printed.${i}"
  while [ ! -f "${dir}/go.${i}" ]; do sleep 0.05; done`).join("\n")}
  echo "the engine fell over" >&2
  exit 1
fi
exit 1
`);
await chmod(bin, 0o755);

const env = { ...process.env, PORT: String(PORT), KRATE_BIN: bin, KRATE_STATE_DIR: join(dir, "state"),
  KRATE_AGENT: "claude", KRATE_BUILDER_DEV: "1" };
delete env.KRATE_HUB;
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
    await sleep(50);
  }
  throw new Error(`timed out; builder said:\n${out}`);
}

await until(async () => (await fetch(`${BASE}/health`)).ok);
const res = await fetch(`${BASE}/build`, {
  method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ request: "a tip splitter" }),
});
assert.equal(res.status, 200, await res.clone().text());
const { id } = await res.json();
const status = async () => (await fetch(`${BASE}/build/${id}`)).json();

for (const [i, [line, want]] of STEPS.entries()) {
  await until(() => existsSync(join(dir, `printed.${i}`)));
  // The builder reads the line as it comes; give it time to have read it.
  await sleep(300);
  const s = await status();
  assert.equal(s.state, "working");
  assert.equal(s.line, want, `after the engine printed ${JSON.stringify(line)} the build shows ${JSON.stringify(s.line)}`);
  await writeFile(join(dir, `go.${i}`), "");
}
const ended = await until(async () => { const s = await status(); return s.state === "failed" && s; });
for (const t of ended.tail || []) {
  assert.ok(!STEPS.slice(1, -1).some(([bad]) => t === bad), `the tail keeps out ${t}`);
}
proc.kill("SIGKILL");
console.log(`OK -- a running build's line never showed any of ${STEPS.length - 2} lines of ours, and showed a coloured line clean`);
