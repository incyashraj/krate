/* A failed build tells the tab its last readable lines (K-1535).
 *
 * The web Studio's Details had only the lines its tab happened to hear: the
 * tab polls every 1.5 s and the builder says one job.line at a time, so most
 * of a failed run never reached the page, and job.error is one sentence. A
 * failed job now carries `tail`, its last lines that pass the job.line rule,
 * with nothing of ours in it: no key or vendor trouble (plainFailure's to
 * say), no spend line, no path on the build machine, nothing shaped like a
 * key.
 *
 * Drives the real server in dev mode (KRATE_BUILDER_DEV=1, no hub named, so
 * it never reaches hub.krate.tech) with a fake engine that prints a failing
 * run and exits 1. No AI is called.
 *
 *   node cloud/builder/test/failed-tail.test.mjs
 */
import assert from "node:assert";
import { spawn } from "node:child_process";
import { chmod, mkdtemp, writeFile } from "node:fs/promises";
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

// What a person should see, in order, and what must never reach a page.
const READABLE = [
  "reading what krate can do",
  "writing src/main.rs",
  "checking it builds",
  "error[E0308]: mismatched types",
  "fixing the type of total",
  "the app did not pass check-app within 3 rounds",
];
const OURS = [
  "krate-spend: {\"usd\": 0.4231, \"model\": \"claude-opus-5\", \"rounds\": 5}",
  "error: Anthropic returned 529: overloaded",
  "could not reach the AI: connection reset",
  "writing /data/jobs/4f1c/src/main.rs",
  "using key sk-ant-api03-abcdefghijklmnop",
  "session token aGVsbG8gdGhpcyBpcyBhIHZlcnkgbG9uZyBzZWNyZXQ",
  "cwd ~/krate-builds/4f1c",
  "build user uid 2031 in the sandbox",
];

const dir = await mkdtemp(join(tmpdir(), "krate-failtail-"));
const bin = join(dir, "krate");
// Readable lines and ours interleaved, as a real run mixes them, with the
// noise a terminal adds (the readable ones all on stderr, so their order is
// the order they were written; two pipes do not keep order between them): colour, a progress bar redrawn with \r, cargo's
// capitalised progress, a stage marker, and a line too long to be a sentence.
const script = [
  `echo "${READABLE[0]}" >&2`,
  `echo '${OURS[0]}' >&2`,
  `echo "==> writing"`,
  `printf '\\033[32m${READABLE[1]}\\033[0m\\n' >&2`,
  `echo "${OURS[3]}"`,
  `printf 'round 1 of 3\\r${READABLE[2]}\\n' >&2`,
  `echo "   Compiling app v0.1.0" >&2`,
  `echo "${READABLE[3]}" >&2`,
  `echo "${OURS[4]}" >&2`,
  `echo "${OURS[5]}" >&2`,
  `echo "${OURS[6]}"`,
  `echo "${READABLE[4]}" >&2`,
  `echo "${OURS[7]}" >&2`,
  `echo "${"a line of the engine's that runs on long past what a sentence on a page should be, so it stays in the log".slice(0, 120)}"`,
  `echo "${OURS[1]}" >&2`,
  `echo "${OURS[2]}" >&2`,
  `echo "${READABLE[5]}" >&2`,
  `exit 1`,
].join("\n");
await writeFile(bin, `#!/bin/sh
if [ "$1" = "create" ]; then
  case "$*" in *WORKS*)
    out=""; prev=""
    for a in "$@"; do if [ "$prev" = "--output" ]; then out="$a"; fi; prev="$a"; done
    echo "==> packing"; printf 'not-a-real-bundle' > "$out"; exit 0;;
  esac
${script}
fi
exit 1
`);
await chmod(bin, 0o755);

const stateDir = join(dir, "state");
const env = { ...process.env, PORT: String(PORT), KRATE_BIN: bin, KRATE_STATE_DIR: stateDir,
  KRATE_AGENT: "claude", KRATE_BUILDER_DEV: "1" };
delete env.KRATE_HUB;
let out = "";
let proc;
function start() {
  out = "";
  proc = spawn("node", ["cloud/builder/src/server.js"], { env, stdio: ["ignore", "pipe", "pipe"] });
  proc.stdout.on("data", (b) => { out += b; });
  proc.stderr.on("data", (b) => { out += b; });
}
process.on("exit", () => { try { proc && proc.kill("SIGKILL"); } catch (e) {} });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(check, ms = 20000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try { const v = await check(); if (v) return v; } catch {}
    await sleep(100);
  }
  throw new Error(`timed out; builder said:\n${out}`);
}
const job = async (id) => (await fetch(`${BASE}/build/${id}`)).json();
async function build(request) {
  const started = await (await fetch(`${BASE}/build`, {
    method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ request }),
  })).json();
  assert.ok(started.id, `the build starts: ${JSON.stringify(started)}`);
  return until(async () => { const j = await job(started.id); return j.state !== "working" && { id: started.id, ...j }; });
}

try {
  start();
  await until(() => /krate builder on :/.test(out));
  const hub = (out.match(/hub: (\S+?)\)/) || [])[1];
  assert.ok(hub && !/krate\.tech/.test(hub), `a dev builder stays off the live hub, it uses ${hub}`);

  const failed = await build("a tip splitter for dinners with friends");
  assert.strictEqual(failed.state, "failed", JSON.stringify(failed));
  assert.ok(typeof failed.error === "string" && failed.error.length > 0, "the failure still has its sentence");
  assert.deepStrictEqual(failed.tail, READABLE, `the failed job's tail is the readable lines, in order:\n${JSON.stringify(failed.tail, null, 1)}`);
  const said = JSON.stringify(failed.tail);
  for (const bad of [/krate-spend/, /anthropic/i, /could not reach/, /\/data\//, /sk-ant/, /aGVsbG8/, /~\//, /uid \d/, /Compiling/, /==>/, /\\u001b/, /round 1 of 3/]) {
    assert.ok(!bad.test(said), `nothing of ours in the tail (${bad}): ${said}`);
  }
  console.log(`ok   a failed build gives the tab its last ${failed.tail.length} readable lines and none of ours`);

  const done = await build("WORKS a packing list for trips");
  assert.strictEqual(done.state, "done", JSON.stringify(done));
  assert.strictEqual(done.tail, null, "a build that worked has no failure tail");
  console.log("ok   a build that worked carries no tail");

  // The record is what a reopened tab reads, after the builder restarts too.
  proc.kill();
  await until(() => proc.exitCode !== null || proc.signalCode !== null);
  start();
  await until(() => /krate builder on :/.test(out));
  const again = await job(failed.id);
  assert.deepStrictEqual(again.tail, READABLE, `the tail survives a restart: ${JSON.stringify(again)}`);
  console.log("ok   the tail survives the builder restarting");
} finally {
  proc && proc.kill();
}
