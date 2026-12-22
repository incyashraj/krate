/* Builder jobs are owned, opaque, durable and honest (IC-416).
 *
 * This drives the REAL server -- spawned as a process, with a stub hub and a
 * fake `krate` binary -- not a mirror of its logic. The routes it guards
 * used to take no token at all: a truncated UUID was the only thing between
 * anyone on the internet and another person's app file, their build's
 * status, and a working stop button for it.
 *
 *   node cloud/builder/test/jobs.test.mjs
 */
import assert from "node:assert";
import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { chmod, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer as probeServer } from "node:net";

// An OS-chosen free port for a child process to listen on.
const freePort = () => new Promise((resolve, reject) => {
  const probe = probeServer();
  probe.once("error", reject);
  probe.listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const BUILDER_SECRET = "builder-secret-for-tests";
const BUILDER_PORT = await freePort();
const BUILDER = `http://127.0.0.1:${BUILDER_PORT}`;

/* ---- a hub that knows two people ---------------------------------------- */
const TOKENS = {
  "alice-token": "alice",
  "alice-token-2": "alice", // the same person after a sign-in refresh
  "bob-token": "bob",
};

const hub = createServer((req, res) => {
  const token = (req.headers.authorization || "").replace(/^Bearer\s+/i, "");
  const who = TOKENS[token];
  if (req.url === "/me") {
    if (!who) { res.statusCode = 401; return res.end("no"); }
    res.setHeader("content-type", "application/json");
    return res.end(JSON.stringify({ user: { login: who }, plan: { active: true } }));
  }
  if (req.url === "/plan/count") { res.statusCode = 200; return res.end("{}"); }
  // Whose key is on file, and what the builds cost. `heldKeys` is set per
  // case below so one account can bring a key and another cannot.
  if (req.url === "/keys/use") {
    let raw = "";
    req.on("data", (c) => { raw += c; });
    req.on("end", () => {
      // Like the real hub (K-861): the person's session alone opens
      // nothing; the build service proves itself with its own secret.
      if (req.headers["x-krate-builder"] !== BUILDER_SECRET) {
        res.statusCode = 403;
        return res.end("Only the build service may ask for this.");
      }
      const held = who ? heldKeys[who] : null;
      if (!held) { res.statusCode = 404; return res.end("no key set"); }
      keyCalls.push({ who });
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({ vendor: "anthropic", key: held }));
    });
    return;
  }
  if (req.url === "/spend") {
    let raw = "";
    req.on("data", (c) => { raw += c; });
    req.on("end", () => {
      spendCalls.push({ who, body: JSON.parse(raw || "{}") });
      res.setHeader("content-type", "application/json");
      res.end("{}");
    });
    return;
  }
  if (req.url === "/case/open" || req.url === "/case/attempt") {
    let raw = "";
    req.on("data", (c) => { raw += c; });
    req.on("end", () => {
      const body = JSON.parse(raw || "{}");
      caseCalls.push({ path: req.url, who, body });
      // The hub's edit wall, switched on by the test when it wants to walk
      // it. The real hub answers 402 here when the free change is used;
      // the builder must stop rather than build anyway.
      if (req.url === "/case/open" && body.edit && wallEdits) {
        res.statusCode = 402;
        res.setHeader("content-type", "application/json");
        return res.end(JSON.stringify({
          wall: true, n: 1, limit: 1, edit: true,
          message: "The free change is used.",
        }));
      }
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify(req.url === "/case/open"
        ? { id: "case-" + caseCalls.length, n: 0 }
        : { id: body.id, made: body.outcome === "made" }));
    });
    return;
  }
  res.statusCode = 404;
  res.end("no");
});

// Every ledger call the builder makes, in order, for the assertions below.
const caseCalls = [];
// When true the fake hub refuses an edit case with 402, as the real hub
// does once the one free change is used.
let wallEdits = false;
// What each account has stored, and every spend the builder reported.
const heldKeys = {};
const keyCalls = [];
const spendCalls = [];

/* ---- a krate that "builds" in half a second ------------------------------ */
async function fakeKrate(dir) {
  const bin = join(dir, "krate");
  await writeFile(
    bin,
    `#!/bin/sh
# create [options] -- <request> | run <bundle> --shoot ...
# plan [options] -- <request> | revise [options] -- <bundle> <change>
# Like the real engine (clap), an argument that starts with "-" before "--"
# and is not a known option is refused -- which is what a request starting
# with "-" used to be (K-889).
seen_dd=""
for a in "$@"; do
  if [ -n "$seen_dd" ]; then continue; fi
  case "$a" in
    --) seen_dd=1;;
    --output|--agent|--transcript|--attach|--shoot|--auto-grant|--yes|--use|--remake|--clear) ;;
    -*) echo "error: unexpected argument '$a' found" >&2; exit 2;;
  esac
done
if [ "$1" = "plan" ]; then
  case "$*" in *FAIL*) echo "no plan today" >&2; exit 1;; esac
  echo '{"plan":"a small notes app that saves locally","needs":["store.kv"]}'
  exit 0
fi
if [ "$1" = "revise" ]; then
  src=""
  out=""
  prev=""
  after=""
  for a in "$@"; do
    if [ "$prev" = "--output" ]; then out="$a"; fi
    if [ "$after" = "1" ] && [ -z "$src" ]; then src="$a"; fi
    if [ "$a" = "--" ]; then after=1; fi
    prev="$a"
  done
  echo "reading the app"
  sleep 0.3
  echo "==> packing"
  printf '%s-revised' "$(cat "$src")" > "$out"
  exit 0
fi
if [ "$1" = "create" ]; then
  case "$*" in *FAIL*) echo "the engine fell over" >&2; exit 1;; esac
  # Record every --attach the service passed, and what was in the file, so
  # a test can prove the bytes a browser sent reached the engine.
  if [ -n "$KRATE_ATTACH_LOG" ]; then
    prev=""
    for a in "$@"; do
      if [ "$prev" = "--attach" ]; then
        echo "$(basename "$a")|$(cat "$a" 2>/dev/null)" >> "$KRATE_ATTACH_LOG"
      fi
      prev="$a"
    done
  fi
  # And the request itself, the argument after "--", for the spreadsheet
  # test: what the AI is asked is that text, never the attached sheet.
  if [ -n "$KRATE_REQUEST_LOG" ]; then
    for a in "$@"; do last="$a"; done
    printf '%s\n<<end>>\n' "$last" >> "$KRATE_REQUEST_LOG"
  fi
  out=""
  transcript=""
  prev=""
  for a in "$@"; do
    if [ "$prev" = "--output" ]; then out="$a"; fi
    if [ "$prev" = "--transcript" ]; then transcript="$a"; fi
    prev="$a"
  done
  echo "reading what krate can do"
  sleep 0.4
  echo "==> packing"
  printf 'not-a-real-bundle' > "$out"
  # The engine prices every run from the API's own token counts and says so.
  # KEYECHO proves WHICH key the build ran on, which no other output can.
  echo 'krate-spend: {"usd": 0.4231, "model": "claude-opus-5", "rounds": 5}' >&2
  case "$*" in *KEYECHO*) echo "ran-with-key:\${ANTHROPIC_API_KEY:-none}" >&2;; esac
  [ -n "$transcript" ] && printf '{"ok":true,"requested_permissions":["ui.window:create","store.kv"],"verdict":"authored a working, permission-gated .krate that serves the request"}' > "$transcript"
  # OFFREQ: the app builds and runs, and the engine's request verdict says
  # it is not what was asked -- exit 6, the file kept, the verdict written.
  case "$*" in *OFFREQ*)
    [ -n "$transcript" ] && printf '{"ok":false,"verdict":"built a working, permission-gated .krate, but it does not serve the request: asked for a timer, built the starter"}' > "$transcript"
    exit 6;;
  esac
  exit 0
fi
# icon <file> [--use <png> | --remake --agent <a> | --clear] (IC-1017):
# the file changes in place and the answer names the icon it wears now.
if [ "$1" = "icon" ]; then
  file="$2"
  case "$3" in
    --use) printf -- '-own' >> "$file"; echo '{"icon":"data:image/png;base64,T1dO","own":true}';;
    --remake) printf -- '-drawn' >> "$file"; echo 'krate-spend: {"usd": 0.0123, "model": "claude-opus-5", "rounds": 1}' >&2; echo '{"icon":"data:image/png;base64,TkVX","own":true}';;
    --clear) echo '{"icon":"data:image/png;base64,RE9D","own":false}';;
    *) echo '{"icon":"data:image/png;base64,RE9D","own":false}';;
  esac
  exit 0
fi
# the screenshot run: fail quietly, a build with no picture is still a build
exit 1
`,
  );
  await chmod(bin, 0o755);
  return bin;
}

/* ---- driving the server -------------------------------------------------- */
function startBuilder(stateDir, krateBin, extraEnv = {}) {
  const proc = spawn("node", ["cloud/builder/src/server.js"], {
    env: {
      ...process.env,
      PORT: String(BUILDER_PORT),
      KRATE_BIN: krateBin,
      KRATE_HUB: `http://127.0.0.1:${HUB_PORT}`,
      KRATE_STATE_DIR: stateDir,
      KRATE_AGENT: "claude", // a CLI provider: no API key needed to switch on
      KRATE_BUILDER_SECRET: BUILDER_SECRET,
      // The fake engine's own logs: a child sees only what is allow-listed
      // (sandbox.js), and these are test hooks, named here on purpose.
      KRATE_BUILD_ENV_PASS: "KRATE_ATTACH_LOG,KRATE_REQUEST_LOG",
      ...extraEnv,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  proc.stderr.on("data", (b) => process.stderr.write(`[builder] ${b}`));
  return proc;
}

async function until(what, tries = 50) {
  for (let i = 0; i < tries; i++) {
    try {
      const out = await what();
      if (out !== undefined && out !== false) return out;
    } catch (e) { /* not yet */ }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error("timed out waiting");
}

// Wait for a build to finish AND for its accounting to land (K-386).
//
// `state === "done"` and the POSTs to /case/attempt and /spend are different
// events: the builder reports the state from its own store, and tells the
// hub separately. Nothing orders the two. So a test that waits on the state
// and then reads caseCalls or spendCalls is reading a list the previous
// build may still be writing to -- which is exactly how this file went red
// on CI and stayed green on a fast laptop, twice, at two different
// assertions:
//
//   jobs.test.mjs:392  TypeError: Cannot read properties of undefined
//                      (the spend call had not arrived)
//   jobs.test.mjs:304  actual [ 'made' ] / expected [ 'off-request' ]
//                      (the PREVIOUS build's attempt landed inside the slice)
//
// Waiting for the attempt count to rise is what makes a later slice mean
// what it says. Every build that opens a funded case records exactly one
// attempt, so the count is the signal; a build that records none (a plan)
// must not use this.
async function settled(id, who, attemptsBefore) {
  await until(async () => {
    const s = JSON.parse((await get(`/build/${id}`, who)).body);
    return s.state === "done" || s.state === "failed";
  });
  await until(
    async () =>
      caseCalls.filter((c) => c.path === "/case/attempt").length > attemptsBefore,
  );
  return JSON.parse((await get(`/build/${id}`, who)).body);
}

// How many attempts have been recorded so far. Taken before starting a
// build, and handed to `settled` after it, so the two cannot drift apart.
function attemptCount() {
  return caseCalls.filter((c) => c.path === "/case/attempt").length;
}

const asAlice = { authorization: "Bearer alice-token" };
const asAliceRefreshed = { authorization: "Bearer alice-token-2" };
const asBob = { authorization: "Bearer bob-token" };

async function get(path, headers = {}) {
  const res = await fetch(`${BUILDER}${path}`, { headers });
  return { status: res.status, body: await res.text(), res };
}
async function post(path, body, headers = {}) {
  const res = await fetch(`${BUILDER}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
  return { status: res.status, body: await res.text() };
}

/* ---- the cases ----------------------------------------------------------- */
const stateDir = await mkdtemp(join(tmpdir(), "krate-builder-state-"));
const krateBin = await fakeKrate(await mkdtemp(join(tmpdir(), "krate-fake-")));

// A leftover server from an earlier failed run would answer the health check
// and every assertion after it would test the WRONG process -- which
// happened: a sabotage run died on its assertion, its builder kept the port,
// and the restored code appeared to fail. An orphan here is fatal, not
// something to talk around.
try {
  await fetch(`${BUILDER}/health`);
  throw new Error(
    `something is already listening on ${BUILDER} -- kill it first ` +
      `(pkill -f cloud/builder/src/server.js) or every assertion below ` +
      `tests a stale process`,
  );
} catch (err) {
  if (!String(err.cause?.code || err.message).match(/ECONNREFUSED|fetch failed/i)) throw err;
}

// However an assertion fails, the processes this test started must die with
// it, or the next run tests this run's leftovers.
process.on("exit", () => {
  try { builder && builder.kill("SIGKILL"); } catch (e) {}
  try { hub.close(); } catch (e) {}
});

await new Promise((r) => hub.listen(0, "127.0.0.1", r));
const HUB_PORT = hub.address().port;
// Where the fake engine records the --attach files it was handed, so the
// attachment test can prove the bytes reached it.
const attachLog = join(stateDir, "attachments.log");
const requestLog = join(stateDir, "requests.log");
let builder = startBuilder(stateDir, krateBin, { KRATE_ATTACH_LOG: attachLog, KRATE_REQUEST_LOG: requestLog });
await until(async () => (await get("/health")).status === 200);

// Alice starts a build.
// Starts with "-", like any pasted bullet list: it is the request, not an
// option the engine refuses (K-889).
const started = await post("/build", { request: "- a tiny notes app" }, asAlice);
assert.strictEqual(started.status, 200, `start: ${started.body}`);
const jobId = JSON.parse(started.body).id;

// The id is opaque: 32 hex characters, not a truncated UUID.
assert.match(jobId, /^[0-9a-f]{32}$/, `id must be 128 random bits, got ${jobId}`);

// No token, no answers -- not even "does this id exist".
assert.strictEqual((await get(`/build/${jobId}`)).status, 401, "status without a token");
assert.strictEqual((await get(`/build/${jobId}/file`)).status, 401, "file without a token");

// An expired or invalid session is the same as none.
assert.strictEqual(
  (await get(`/build/${jobId}`, { authorization: "Bearer expired-token" })).status,
  401,
  "an expired session reads nothing",
);

// Bob, signed in, holding Alice's id: the job does not exist for him.
assert.strictEqual((await get(`/build/${jobId}`, asBob)).status, 404, "another account's status");
assert.strictEqual((await get(`/build/${jobId}/file`, asBob)).status, 404, "another account's file");
const bobStop = await post(`/build/${jobId}/stop`, {}, asBob);
assert.strictEqual(bobStop.status, 404, "another account's stop");

// A guessed id looks exactly the same as a denied one.
const guessed = await get(`/build/${"0".repeat(32)}`, asAlice);
assert.strictEqual(guessed.status, 404, "a guessed id");

// Alice, and Alice after a sign-in refresh, both see the job.
assert.strictEqual((await get(`/build/${jobId}`, asAlice)).status, 200, "the owner polls");
assert.strictEqual(
  (await get(`/build/${jobId}`, asAliceRefreshed)).status,
  200,
  "a refreshed sign-in still owns its job",
);

// Bob's stop attempt must not have touched it.
const mid = JSON.parse((await get(`/build/${jobId}`, asAlice)).body);
assert.notStrictEqual(mid.state, "stopped", "bob's stop must not stop alice's build");

// It finishes, and the owner downloads it.
await until(async () => {
  const s = JSON.parse((await get(`/build/${jobId}`, asAlice)).body);
  return s.state === "done";
});
const file = await get(`/build/${jobId}/file`, asAlice);
assert.strictEqual(file.status, 200, "the owner downloads");
assert.strictEqual(file.body, "not-a-real-bundle", "and gets the actual bytes");
const doneStatus = JSON.parse((await get(`/build/${jobId}`, asAlice)).body);
assert.deepStrictEqual(doneStatus.result.asks, ["ui.window:create", "store.kv"], "what the app asks for comes from the engine's own record");
assert.strictEqual(doneStatus.result.verdict, null, "an accepted app carries no verdict against it");
assert.strictEqual(doneStatus.result.download, `/build/${jobId}/file`, "the status says where the file is");

// Stop on a finished job: idempotent, truthful, twice.
for (const round of [1, 2]) {
  const stop = await post(`/build/${jobId}/stop`, {}, asAlice);
  assert.strictEqual(stop.status, 200, `stop round ${round}`);
  assert.strictEqual(JSON.parse(stop.body).state, "done", "stopping a finished build changes nothing");
}

/* ---- built, and not what was asked ----------------------------------- */
// The engine's request verdict (exit 6) is a result, not a failure: the
// file is there and the funded case is not spent by it. What the engine
// thought of it stays ours -- the hub's case record and the job record --
// and the page sees a built app like any other (founder rule, 2026-11-23).
// The build above reached `done` before this line, but its own
// /case/attempt POST is a separate call and may not have landed yet. Wait
// for THAT build's attempt by name -- not for a count, which would have to
// encode how many builds ran above and break the moment one is added --
// or the count taken next is short by one and its "made" falls inside this
// build's slice (K-386).
await until(async () =>
  caseCalls.some((c) => c.path === "/case/attempt" && c.body.outcome === "made"),
);
const casesBeforeOff = attemptCount();
const off = await post("/build", { request: "a timer OFFREQ" }, asAlice);
assert.strictEqual(off.status, 200, `off-request start: ${off.body}`);
const offId = JSON.parse(off.body).id;
const offStatus = await settled(offId, asAlice, casesBeforeOff);
assert.strictEqual(offStatus.state, "done", `an off-request app is a result, not a failure: ${JSON.stringify(offStatus)}`);
assert.strictEqual(offStatus.result.verdict, null, "a built app reaches the page as built");
assert.strictEqual(offStatus.result.verdict_detail, null, "the engine's reason never reaches the page");
assert.ok(!/asked for|may be missing|not what you asked/.test(String(offStatus.line || "")), `the progress line says nothing of it either: ${offStatus.line}`);
assert.strictEqual((await get(`/build/${offId}/file`, asAlice)).status, 200, "and the file is still theirs");
const offAttempts = caseCalls.filter((c) => c.path === "/case/attempt").slice(casesBeforeOff);
// "not-as-asked", which is the word the HUB knows (its CASE_OUTCOMES set).
//
// This asserted "off-request" and so locked the bug in place: the builder
// sent a word the hub answers 400 to, caseAttempt swallowed the refusal,
// and the case stayed open for ever with no attempts on it. The stub here
// accepts any outcome, which is why the assertion agreed with the builder
// instead of with the hub -- a mirror of the caller cannot catch a
// disagreement between two sides.
assert.deepStrictEqual(
  offAttempts.map((c) => c.body.outcome),
  ["not-as-asked"],
  "recorded in the hub's own vocabulary, never as made",
);
// The reason is kept where we can read it: the hub's case record.
assert.match(offAttempts[0].body.note, /asked for a timer/, "the engine's reason is kept in the hub's record");
// And the wire word has to be one the hub actually accepts. Checked
// against the hub's own list rather than repeated here, so this cannot
// drift into agreeing with a typo a second time.
{
  const hub = readFileSync("cloud/worker/src/index.js", "utf8");
  const set = /const CASE_OUTCOMES = new Set\(\[([\s\S]*?)\]\)/.exec(hub);
  assert.ok(set, "the hub declares CASE_OUTCOMES");
  const known = [...set[1].matchAll(/"([a-z-]+)"/g)].map((m) => m[1]);
  for (const call of caseCalls.filter((c) => c.path === "/case/attempt")) {
    assert.ok(
      known.includes(call.body.outcome),
      `the builder sent ${JSON.stringify(call.body.outcome)}, which the hub refuses -- it knows ${known.join(", ")}`,
    );
  }
}

/* ---- the plan, and a change -------------------------------------------- */
// Planning is a conversation, not a build: it answers, and it consumes nothing.
const casesBeforePlan = caseCalls.length;
const planned = await post("/plan", { request: "a tiny notes app" }, asAlice);
assert.strictEqual(planned.status, 200, `plan: ${planned.body}`);
assert.strictEqual(JSON.parse(planned.body).plan, "a small notes app that saves locally", "the engine's own plan comes back as JSON");
assert.strictEqual(caseCalls.length, casesBeforePlan, "a plan opens no case and records no attempt");
assert.strictEqual((await post("/plan", { request: "x" })).status, 401, "a plan needs a sign-in");
const noPlan = await post("/plan", { request: "please FAIL" }, asAlice);
assert.strictEqual(noPlan.status, 502, `a failed plan is an error, not a plan: ${noPlan.body}`);

// A change starts from the finished app, inside the same funded case, and
// only its owner can ask for it.
assert.strictEqual((await post(`/build/${jobId}/revise`, { change: "make it blue" }, asBob)).status, 404, "another account cannot revise it");
assert.strictEqual((await post(`/build/${"0".repeat(32)}/revise`, { change: "x" }, asAlice)).status, 404, "a guessed id cannot be revised");
const revised = await post(`/build/${jobId}/revise`, { change: "make the button blue" }, asAlice);
assert.strictEqual(revised.status, 200, `revise: ${revised.body}`);
const revisedId = JSON.parse(revised.body).id;
assert.match(revisedId, /^[0-9a-f]{32}$/);
assert.strictEqual(JSON.parse(revised.body).parent, jobId, "the change names the app it starts from");
assert.strictEqual((await post(`/build/${revisedId}/revise`, { change: "again" }, asAlice)).status, 409, "a change cannot start from an unfinished one");
// Three attempts have been recorded once this one lands: the app, the
// off-request build, and this change. Waiting for the count is what makes
// `.pop()` below the change's attempt rather than whichever one happened to
// arrive last (K-386).
const attemptsBeforeRevise = attemptCount();
await until(async () => JSON.parse((await get(`/build/${revisedId}`, asAlice)).body).state === "done");
await until(async () => attemptCount() > attemptsBeforeRevise);
const revisedStatus = JSON.parse((await get(`/build/${revisedId}`, asAlice)).body);
assert.strictEqual(revisedStatus.parent, jobId, "the status carries the parent");
const revisedFile = await get(`/build/${revisedId}/file`, asAlice);
assert.strictEqual(revisedFile.body, "not-a-real-bundle-revised", "the change was made to the app that was made");
// A change opens its OWN case, flagged as an edit.
//
// It used to inherit the app's case, which read as the tidier design --
// one case per app, changes free inside it -- and was right while the rule
// was three apps a month. The rule is now one app and ONE change, and the
// hub decides an edit's allowance at `/case/open`. A change that never
// reached that door could never be refused, so the free change was
// unlimited in practice however the hub was configured.
const firstCase = caseCalls.find((c) => c.path === "/case/attempt").body.id;
const revisedAttempt = caseCalls.filter((c) => c.path === "/case/attempt").pop().body;
assert.notStrictEqual(revisedAttempt.id, firstCase, "a change is counted in its own case, not the app's");
const caseOpens = caseCalls.filter((c) => c.path === "/case/open");
assert.strictEqual(caseOpens.length, 3, "two apps and one change each opened a case");
const editOpens = caseOpens.filter((c) => c.body.edit === true);
assert.strictEqual(editOpens.length, 1, "exactly one case was opened as an edit");
assert.strictEqual(editOpens[0].body.request, "make the button blue",
  "the edit's case records the change asked for, not the original request");
// The fake hub names each case `case-<n>` by call order, so the edit's
// case is the one opened by the last /case/open -- and that is the case
// the change's attempt must be recorded against.
// findIndex is 0-based and the fake numbers from 1, hence the +1 inside
// the parentheses -- outside them it would concatenate a digit onto the
// string instead of adding to the index.
const editCaseId = "case-" + (caseCalls.findIndex(
  (c) => c.path === "/case/open" && c.body.edit === true,
) + 1);
assert.strictEqual(revisedAttempt.id, editCaseId,
  `the change's attempt lands in the case opened for it: ${JSON.stringify(revisedAttempt)}`);

/* ---- the second change is refused -------------------------------------- */
//
// One app free and ONE change to it. The wall is the hub's to decide, and
// the builder's to honour: this route had no allowance check at all, so a
// person could change their app for ever whatever the hub said.
//
// Refused BEFORE any work: no new job, and the answer carries the `wall`
// and `download` flags Studio reads to offer the desktop rather than a
// bare failure.
{
  const jobsBefore = caseCalls.filter((c) => c.path === "/case/open").length;
  wallEdits = true;
  const walled = await post(`/build/${jobId}/revise`, { change: "and again" }, asAlice);
  wallEdits = false;
  assert.strictEqual(walled.status, 402, `a second change is refused: ${walled.body}`);
  const answer = JSON.parse(walled.body);
  assert.strictEqual(answer.wall, true, "the refusal is a wall, not an error");
  assert.strictEqual(answer.download, true, "and it points at Studio on their own machine");
  assert.match(answer.message, /free change/i, "in words written for the person");
  // The wall is read at /case/open, so exactly one more was opened -- and
  // no build was started behind it.
  const opened = caseCalls.filter((c) => c.path === "/case/open");
  assert.strictEqual(opened.length, jobsBefore + 1, "the refused change asked the hub once");
  assert.strictEqual(opened[opened.length - 1].body.edit, true, "and asked as an edit");
}

/* ---- what somebody attached reaches the engine -------------------------- */
//
// A browser has no file paths to send, so it sends a name and the bytes as
// base64. Those have to become real files on this machine, because the
// engine's `--attach` takes a path. This proves the whole chain: bytes in
// the request, a file on disk, `--attach` on the command line, and the
// engine able to read what it was given.
//
// It also proves the name cannot escape: a browser supplies it, and it is
// used to build a path.
{
  const before = attemptCount();
  const started = await post("/build", {
    request: "an app that looks like this sketch",
    attachments: [
      { name: "sketch.png", type: "image/png", bytes: Buffer.from("PNGDATA").toString("base64") },
      // Hostile on purpose: this must land inside the build directory
      // under a safe name, never at the path it asks for.
      { name: "../../etc/passwd", type: "text/plain", bytes: Buffer.from("HOSTILE").toString("base64") },
    ],
  }, asAlice);
  assert.strictEqual(started.status, 200, `a build with attachments starts: ${started.body}`);
  const id = JSON.parse(started.body).id;
  await until(async () => JSON.parse((await get(`/build/${id}`, asAlice)).body).state === "done");
  await until(async () => attemptCount() > before);

  const log = await readFile(attachLog, "utf8").catch(() => "");
  const rows = log.trim().split("\n").filter(Boolean).map((l) => l.split("|"));
  const byName = new Map(rows.map(([name, body]) => [name, body]));

  assert.ok(byName.has("sketch.png"), `the engine was handed sketch.png: ${log}`);
  assert.strictEqual(byName.get("sketch.png"), "PNGDATA",
    "and the bytes in it are the bytes the browser sent");

  // The hostile name kept only its basename, so it was written inside the
  // build directory rather than over anything.
  assert.ok(!byName.has("../../etc/passwd"), "a path is never used as given");
  assert.ok(byName.has("passwd"), `the basename is what survives: ${[...byName.keys()]}`);
  assert.strictEqual(byName.get("passwd"), "HOSTILE", "and its bytes still arrive");
}

/* ---- a spreadsheet's build (G6) ------------------------------------------ */
// The web Studio's "Start from a spreadsheet" sends the columns and a
// sample of rows as the request and the whole sheet, up to 5 MB, as one
// attachment the app carries as its asset. The sheet reaches the engine
// whole, as a file; the request the engine (and so the AI) gets is the
// text alone.
{
  const before = attemptCount();
  let csv = "Item,Qty\n";
  for (let i = 0; csv.length < 4.9 * 1024 * 1024; i++) csv += `Part number ${i} with a long description,${i}\n`;
  const request = "Stock: what the warehouse holds\n\nIt starts from the spreadsheet stock.xlsx: 2 columns: Item (text), Qty (number).\n\nThe first rows:\nItem | Qty\nPart number 0 with a long description | 0";
  const started = await post("/build", { request, attachments: [{ name: "stock.csv", type: "text/csv", bytes: Buffer.from(csv).toString("base64") }] }, asAlice);
  assert.strictEqual(started.status, 200, `a build with a 5 MB sheet starts: ${started.body}`);
  const id = JSON.parse(started.body).id;
  await until(async () => JSON.parse((await get(`/build/${id}`, asAlice)).body).state === "done");
  await until(async () => attemptCount() > before);
  const log = await readFile(attachLog, "utf8");
  assert.ok(log.includes(`stock.csv|${csv.trimEnd()}`), "the whole sheet reached the engine as attached/stock.csv, byte for byte");
  const asked = (await readFile(requestLog, "utf8")).split("\n<<end>>\n").filter(Boolean).pop();
  assert.strictEqual(asked, request, "and the engine was asked the request text, nothing more");
  assert.ok(!asked.includes("Part number 1 "), "the rest of the sheet is not in it");
}

/* ---- what it cost, and whose money ------------------------------------- */
// The engine's own price for the run reaches the ledger, against the right
// bucket. Nothing else in the system knows what a build cost.
const spentOnKrate = spendCalls.filter((c) => c.who === "alice");
assert.ok(spentOnKrate.length > 0, "a build's cost is recorded");
assert.strictEqual(spentOnKrate[0].body.usd, 0.4231, "the engine's number, not an estimate");
assert.strictEqual(spentOnKrate[0].body.model, "claude-opus-5");
assert.strictEqual(spentOnKrate[0].body.paid_by, "krate", "funded builds are OUR money");

/* ---- bringing your own key --------------------------------------------- */
// Krate pays for the first app; after that a person can bring their own
// key and keep building. What matters most is whose money is spent, so
// this checks the two things that decide it: the engine runs with THEIR
// key, and the ledger says so.
//
// (The one-app wall itself is not exercised here -- this harness runs with
// KRATE_BUILDER_DEV=1, which skips the wall by design so the build path can
// be tested without a real session.)
{
  builder.kill("SIGKILL");
  await new Promise((r) => builder.on("exit", r));
  builder = startBuilder(stateDir, krateBin, {
    KRATE_AGENT: "anthropic",
    ANTHROPIC_API_KEY: "sk-ant-ours",
  });
  await until(async () => (await get("/health")).status === 200);

  heldKeys.alice = "sk-ant-hers";
  const spendBefore = spendCalls.length;
  const started = await post("/build", { request: "an app on my own key KEYECHO" }, asAlice);
  assert.strictEqual(started.status, 200, `build starts: ${started.body}`);
  const id = JSON.parse(started.body).id;
  await until(async () => {
    const st = JSON.parse((await get(`/build/${id}`, asAlice)).body);
    return st.state === "done" || st.state === "failed";
  });
  const done = JSON.parse((await get(`/build/${id}`, asAlice)).body);
  assert.strictEqual(done.state, "done", `it builds: ${JSON.stringify(done)}`);
  assert.ok(keyCalls.some((c) => c.who === "alice"), "her key was fetched with her own session");

  // The state says done; the /spend POST is a separate call that may not
  // have landed. Wait for it rather than for the state, or this slice is
  // empty and `.at(-1)` is undefined (K-386, the original failure).
  await until(
    async () => spendCalls.slice(spendBefore).some((c) => c.who === "alice"),
  );
  const mine = spendCalls.slice(spendBefore).filter((c) => c.who === "alice");
  assert.ok(mine.length > 0, `the build on her key is recorded: ${JSON.stringify(spendCalls.slice(spendBefore))} (before=${spendBefore}, all=${spendCalls.length})`);
  assert.strictEqual(mine.at(-1).body.paid_by, "own", "against HER money, not ours");
  assert.strictEqual(mine.at(-1).body.usd, 0.4231, "the engine's own number");
  delete heldKeys.alice;

  // And with no key on file, the same build is ours to pay for.
  const spendMid = spendCalls.length;
  const ours = await post("/build", { request: "an app on the house" }, asAlice);
  const oursId = JSON.parse(ours.body).id;
  await until(async () => {
    const st = JSON.parse((await get(`/build/${oursId}`, asAlice)).body);
    return st.state === "done" || st.state === "failed";
  });
  // Same again: wait for the spend, not the state.
  await until(
    async () => spendCalls.slice(spendMid).some((c) => c.who === "alice"),
  );
  const after = spendCalls.slice(spendMid).filter((c) => c.who === "alice");
  assert.strictEqual(after.at(-1).body.paid_by, "krate", "no key on file means we paid");

  builder.kill("SIGKILL");
  await new Promise((r) => builder.on("exit", r));
  builder = startBuilder(stateDir, krateBin);
  await until(async () => (await get("/health")).status === 200);
}

/* ---- restart ------------------------------------------------------------- */
// Alice starts another build and the machine dies mid-build.
const second = await post("/build", { request: "a clock" }, asAlice);
const secondId = JSON.parse(second.body).id;
builder.kill("SIGKILL");
await new Promise((r) => builder.on("exit", r));

builder = startBuilder(stateDir, krateBin);
await until(async () => (await get("/health")).status === 200);

// The finished job survived: same id, still owned, still downloadable.
const revived = await get(`/build/${jobId}`, asAlice);
assert.strictEqual(revived.status, 200, "a finished job survives a restart");
assert.strictEqual(JSON.parse(revived.body).state, "done");
const fileAfter = await get(`/build/${jobId}/file`, asAlice);
assert.strictEqual(fileAfter.status, 200, "the file survives a restart");
assert.strictEqual(fileAfter.body, "not-a-real-bundle");

// The interrupted job is failed with a sentence, not forgotten and not
// "working" forever.
const lost = JSON.parse((await get(`/build/${secondId}`, asAlice)).body);
assert.strictEqual(lost.state, "failed", "a mid-build restart reads as failed");
assert.match(lost.error, /restarted/i, "and says the machine restarted");

// Ownership survives the restart too.
assert.strictEqual((await get(`/build/${jobId}`, asBob)).status, 404, "ownership survives restart");

/* ---- the app's icon (IC-1017) -------------------------------------------- */
// A finished build names the icon it wears: here the engine says none of
// its own, so the Krate document icon, and the page shows that.
const iconed = JSON.parse((await get(`/build/${jobId}`, asAlice)).body);
assert.strictEqual(iconed.result.icon, "data:image/png;base64,RE9D", "the build's icon reaches the page");
assert.strictEqual(iconed.result.icon_own, false);
// Only its maker changes it.
assert.strictEqual((await post(`/build/${jobId}/icon`, { picture: "data:image/png;base64,iVBORw0KGgo=" }, asBob)).status, 404);
assert.strictEqual((await post(`/build/${jobId}/icon`, {}, asAlice)).status, 400, "say which icon");
assert.strictEqual((await post(`/build/${jobId}/icon`, { picture: "data:image/jpeg;base64,/9j/" }, asAlice)).status, 400, "the page sends a PNG it cropped");
// "Use my own picture": the file itself changes, nothing is rebuilt.
const own = await post(`/build/${jobId}/icon`, { picture: "data:image/png;base64,iVBORw0KGgo=" }, asAlice);
assert.strictEqual(own.status, 200, own.body);
assert.deepStrictEqual([JSON.parse(own.body).own, JSON.parse(own.body).icon], [true, "data:image/png;base64,T1dO"]);
assert.strictEqual((await get(`/build/${jobId}/file`, asAlice)).body, "not-a-real-bundle-own", "the icon is in the file");
// "Make another": one small request to the same AI.
const again = await post(`/build/${jobId}/icon`, { remake: true }, asAlice);
assert.strictEqual(again.status, 200, again.body);
assert.strictEqual(JSON.parse(again.body).icon, "data:image/png;base64,TkVX");
assert.strictEqual((await get(`/build/${jobId}/file`, asAlice)).body, "not-a-real-bundle-own-drawn");
const after = JSON.parse((await get(`/build/${jobId}`, asAlice)).body);
assert.strictEqual(after.result.icon, "data:image/png;base64,TkVX", "a later look sees the new icon");

/* ---- expiry -------------------------------------------------------------- */
builder.kill("SIGKILL");
await new Promise((r) => builder.on("exit", r));
builder = startBuilder(stateDir, krateBin, { KRATE_RESULT_TTL_MS: "1" });
await until(async () => (await get("/health")).status === 200);

const expired = JSON.parse((await get(`/build/${jobId}`, asAlice)).body);
assert.strictEqual(expired.state, "expired", "an old result expires");
assert.strictEqual((await get(`/build/${jobId}/file`, asAlice)).status, 404, "an expired file is gone");
// What the person asked for goes with it: the record on the volume keeps
// only that a build happened (the privacy page's 30 days).
const kept = JSON.parse(await readFile(join(stateDir, "jobs", `${jobId}.json`), "utf8"));
assert.strictEqual(kept.request, null, "an expired build forgets the request");
assert.strictEqual(kept.forgotten, true);

/* ---- audit --------------------------------------------------------------- */
const log = await readFile(join(stateDir, "audit.log"), "utf8");
const actions = log.trim().split("\n").map((l) => JSON.parse(l));
for (const wanted of ["start", "done", "download", "denied", "expire"]) {
  assert.ok(
    actions.some((a) => a.action === wanted),
    `the audit log records ${wanted}: ${log}`,
  );
}
const denied = actions.find((a) => a.action === "denied");
assert.strictEqual(denied.account, "bob", "the denial names who was refused");
assert.strictEqual(denied.job, jobId, "and which job they reached for");

/* ---- the funded case (IC-001) -------------------------------------------- */
// The successful first build must have opened a case and recorded "made";
// the old counter route must not have been touched at all.
const opens = caseCalls.filter((c) => c.path === "/case/open");
const attempts = caseCalls.filter((c) => c.path === "/case/attempt");
assert.ok(opens.length >= 1, "a build opens a case");
assert.ok(
  attempts.some((c) => c.body.outcome === "made"),
  `the successful build records a made attempt: ${JSON.stringify(attempts)}`,
);

// A build that dies on our side records a free failure, never "made".
const before = attempts.length;
const broken = await post("/build", { request: "FAIL on purpose" }, asAlice);
assert.strictEqual(broken.status, 200, broken.body);
const brokenId = JSON.parse(broken.body).id;
await until(async () => {
  const s = JSON.parse((await get(`/build/${brokenId}`, asAlice)).body);
  return s.state === "failed";
});
await until(async () => caseCalls.filter((c) => c.path === "/case/attempt").length > before);
const failedAttempt = caseCalls.filter((c) => c.path === "/case/attempt").slice(before).pop();
assert.strictEqual(
  failedAttempt.body.outcome,
  "krate-failed",
  `an engine failure is recorded as krate-failed, free to retry: ${JSON.stringify(failedAttempt)}`,
);
// Asked of the failed build's OWN case, not of a window at the end of the
// list. The first shape of this assertion looked at the last three calls,
// which is a count and not an identity: the successful build's legitimate
// "made" slides into that window whenever one of the intervening opens is
// late or absent, and the Linux runner did exactly that (run 34705934809).
// The case id is on every call, so ask the question directly.
const failedCase = failedAttempt.body.id;
assert.ok(failedCase, `the failed attempt names its case: ${JSON.stringify(failedAttempt)}`);
assert.ok(
  !caseCalls.some((c) => c.body.id === failedCase && c.body.outcome === "made"),
  `a failed build must never record made against its own case ${failedCase}: ${JSON.stringify(caseCalls)}`,
);

builder.kill("SIGKILL");
hub.close();
console.log("OK -- jobs are owned on every operation, survive restarts honestly, expire, leave an audit trail, and live inside funded cases");
