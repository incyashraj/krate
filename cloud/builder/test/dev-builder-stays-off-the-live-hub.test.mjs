/* A builder started for a test never talks to the live hub (K-1501).
 *
 * gift, idle-exit and the other tests start the builder in dev mode without
 * naming a hub, and it fell back to hub.krate.tech: every build opened a case
 * there with no sign-in. The hub counted 1,330 "Sign in first" refusals in
 * 90 days, three every night from CI and dozens on a day of local test runs,
 * and they read as people failing to start a build.
 *
 * Drives the real server in dev mode with KRATE_HUB unset and a fake engine:
 * it must say the hub it uses is not the live one, and a build must still
 * finish with that hub away.
 *
 *   node cloud/builder/test/dev-builder-stays-off-the-live-hub.test.mjs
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

const dir = await mkdtemp(join(tmpdir(), "krate-devhub-"));
const bin = join(dir, "krate");
await writeFile(bin, `#!/bin/sh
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
const proc = spawn("node", ["cloud/builder/src/server.js"], { env, stdio: ["ignore", "pipe", "pipe"] });
let out = "";
proc.stdout.on("data", (b) => { out += b; });
proc.stderr.on("data", (b) => { out += b; });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(check, ms = 20000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try { const v = await check(); if (v) return v; } catch {}
    await sleep(100);
  }
  throw new Error(`timed out; builder said:\n${out}`);
}

try {
  await until(() => /krate builder on :/.test(out));
  const hub = (out.match(/hub: (\S+?)\)/) || [])[1];
  assert.ok(hub, `the builder names its hub at start:\n${out}`);
  assert.ok(!/krate\.tech/.test(hub), `a dev builder with no hub named uses ${hub}, the live hub`);

  const started = await (await fetch(`${BASE}/build`, {
    method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ request: "a packing list for my trips" }),
  })).json();
  assert.ok(started.id, `the build starts: ${JSON.stringify(started)}`);
  const done = await until(async () => {
    const j = await (await fetch(`${BASE}/build/${started.id}`)).json();
    return j.state !== "working" && j;
  });
  assert.strictEqual(done.state, "done", `the build finishes with the hub away: ${JSON.stringify(done)}`);
  console.log(`ok   a dev builder uses ${hub}, and a build still finishes`);
} finally {
  proc.kill();
}
