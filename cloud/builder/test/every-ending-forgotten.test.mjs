/* Every job forgets what the person asked for after 30 days, however it
 * ended (K-1538).
 *
 * The privacy page says a request stays on the builder 30 days. The cleanup
 * that keeps that true read `finished`, and a stopped build, a build cut off
 * by a restart and a stopped compile never set it: their requests stayed on
 * the volume for good. Drives the real server in dev mode (no hub, a fake
 * engine), twice:
 *
 *   1. booted on a state folder that already holds what an older builder
 *      left -- a build cut off by a restart 40 days ago, a stopped build and
 *      a stopped compile from 40 days ago with no end time, and a build cut
 *      off a minute ago. The old ones are forgotten; the new one is marked
 *      ended now and keeps its request for its 30 days.
 *   2. a live build stopped by its maker: the record says when it ended, and
 *      once the time to keep it passes the request is gone.
 *
 *   node cloud/builder/test/every-ending-forgotten.test.mjs
 */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { chmod, mkdir, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer as probeServer } from "node:net";

const freePort = () => new Promise((resolve, reject) => {
  const probe = probeServer();
  probe.once("error", reject);
  probe.listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});

const dir = await mkdtemp(join(tmpdir(), "krate-forget-"));
const bin = join(dir, "krate");
// A build that takes long enough to be stopped.
await writeFile(bin, `#!/bin/sh
if [ "$1" = "create" ]; then
  echo "reading what krate can do"
  sleep 30
  exit 0
fi
exit 1
`);
await chmod(bin, 0o755);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
process.on("exit", () => { for (const p of procs) { try { p.kill("SIGKILL"); } catch (e) {} } });

async function boot(state, extra = {}) {
  const port = await freePort();
  const env = { ...process.env, PORT: String(port), KRATE_BIN: bin, KRATE_STATE_DIR: state,
    KRATE_AGENT: "claude", KRATE_BUILDER_DEV: "1", ...extra };
  delete env.KRATE_HUB;
  const proc = spawn("node", ["cloud/builder/src/server.js"], { env, stdio: ["ignore", "pipe", "pipe"] });
  procs.push(proc);
  let out = "";
  proc.stdout.on("data", (b) => { out += b; });
  proc.stderr.on("data", (b) => { out += b; });
  const base = `http://127.0.0.1:${port}`;
  const until = async (check, ms = 20000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      try { const v = await check(); if (v) return v; } catch (e) { /* not yet */ }
      await sleep(100);
    }
    throw new Error(`timed out; builder said:\n${out}`);
  };
  await until(async () => (await fetch(`${base}/health`)).ok);
  return { proc, base, until, stop: () => new Promise((r) => { proc.once("exit", r); proc.kill("SIGKILL"); }) };
}

const record = async (state, id) => JSON.parse(await readFile(join(state, "jobs", `${id}.json`), "utf8"));
const DAY = 24 * 60 * 60 * 1000;

/* ---- 1. what an older builder left on the volume ------------------------- */
{
  const state = join(dir, "state-old");
  await mkdir(join(state, "jobs"), { recursive: true });
  const now = Date.now();
  const seed = async (id, fields) => {
    await writeFile(join(state, "jobs", `${id}.json`), JSON.stringify({
      id, kind: "build", account: "dev", device: "", request: `a private request ${id}`,
      parent: null, stage: "write", line: "writing", shot: null, result: null, error: null,
      started: now - 40 * DAY, finished: null, ...fields,
    }));
  };
  const cutOffLongAgo = "a".repeat(32);
  const stoppedBuild = "b".repeat(32);
  const stoppedCompile = "c".repeat(32);
  const cutOffJustNow = "d".repeat(32);
  await seed(cutOffLongAgo, { state: "working" });
  await seed(stoppedBuild, { state: "stopped" });
  await seed(stoppedCompile, { state: "stopped", kind: "compile" });
  await seed(cutOffJustNow, { state: "working", started: now - 60 * 1000 });

  const b = await boot(state);
  // The cleanup runs on a status read.
  const status = await fetch(`${b.base}/build/${cutOffJustNow}`);
  assert.equal(status.status, 200, await status.clone().text());

  for (const [id, what] of [[cutOffLongAgo, "a build cut off by a restart"], [stoppedBuild, "a stopped build"], [stoppedCompile, "a stopped compile"]]) {
    const r = await record(state, id);
    assert.equal(r.request, null, `${what} from 40 days ago forgets the request: ${JSON.stringify(r)}`);
    assert.equal(r.forgotten, true, what);
    assert.equal(typeof r.finished, "number", `${what} says when it ended`);
  }
  const fresh = await record(state, cutOffJustNow);
  assert.equal(fresh.state, "failed", "a build cut off by the restart reads as failed");
  assert.equal(typeof fresh.finished, "number", "and is marked ended at startup");
  assert.ok(fresh.finished <= Date.now() && fresh.finished >= now - 60 * 1000, `ended between its start and now: ${fresh.finished}`);
  assert.equal(fresh.request, `a private request ${cutOffJustNow}`, "a minute-old request keeps its 30 days");
  assert.notEqual(fresh.forgotten, true);
  await b.stop();
  console.log("ok  stopped builds, stopped compiles and builds cut off by a restart are forgotten after 30 days");
}

/* ---- 2. a build its maker stops ------------------------------------------ */
{
  const state = join(dir, "state-live");
  const KEEP_MS = 1500;
  const b = await boot(state, { KRATE_RESULT_TTL_MS: String(KEEP_MS) });
  const started = await fetch(`${b.base}/build`, {
    method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ request: "a diary only I should read" }),
  });
  assert.equal(started.status, 200, await started.clone().text());
  const { id } = await started.json();
  await b.until(async () => (await (await fetch(`${b.base}/build/${id}`)).json()).state === "working");
  const stop = await fetch(`${b.base}/build/${id}/stop`, { method: "POST" });
  assert.equal(stop.status, 200);
  assert.equal((await stop.json()).state, "stopped");

  const stopped = await b.until(async () => {
    const r = await record(state, id);
    return r.state === "stopped" && r;
  });
  assert.equal(typeof stopped.finished, "number", `a stopped build says when it ended: ${JSON.stringify(stopped)}`);
  assert.equal(stopped.request, "a diary only I should read");

  await sleep(KEEP_MS + 300);
  await fetch(`${b.base}/build/${id}`);
  const gone = await record(state, id);
  assert.equal(gone.request, null, `a stopped build forgets the request once its time is up: ${JSON.stringify(gone)}`);
  assert.equal(gone.forgotten, true);
  await b.stop();
  console.log("ok  a build its maker stopped is forgotten on the same rule");
}

console.log("OK -- every job, however it ended, forgets what was asked after the time the privacy page states");
