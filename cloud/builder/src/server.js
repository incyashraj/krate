/* The build service: what happens when someone types a sentence on the
 * website and presses send.
 *
 * It runs `krate create` -- the same command the CLI and Studio run, not a
 * reimplementation -- so an app made in a browser and an app made on a
 * desktop cannot come out different. Everything else here is bookkeeping
 * around that one call: a queue, so one account cannot start ten builds;
 * stages parsed from the engine's own words; and a wall, because every
 * build is real money spent on real inference.
 *
 * Deliberately small and dependency-free. It holds an AI key and spends
 * money, and both of those argue for code that one person can read in one
 * sitting.
 */

import { createServer } from "node:http";
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import {
  appendFile,
  mkdir,
  readFile,
  readdir,
  rename,
  rm,
  stat,
  unlink,
  writeFile,
} from "node:fs/promises";
import { dirname, join } from "node:path";
import { createGifts } from "./gift.js";
import { createJudge } from "./judge.js";
import { BUSY, createSandbox } from "./sandbox.js";
import {
  DEFAULT_COMPILE_CRATES,
  checkCompileSource,
  crateFileName,
  ensureSdk,
  connectorGuide,
  lastJsonObject,
  manifestFacts,
  resolveSdkPlaceholders,
} from "./compile.js";

const PORT = Number(process.env.PORT || 8787);
const KRATE = process.env.KRATE_BIN || "krate";
const AGENT = process.env.KRATE_AGENT || "claude";
// The live hub only for the live builder (K-1501). A dev builder -- every
// test that starts this file -- used to fall back to hub.krate.tech when it
// named no hub of its own, and opened a case there with no sign-in on every
// build: 1,330 "Sign in first" refusals in 90 days, three a night from CI,
// which read as people failing to start. With no hub named, a dev builder
// talks to a port nothing listens on, which every call already treats as the
// hub being away.
const HUB =
  process.env.KRATE_HUB ||
  (process.env.KRATE_BUILDER_DEV === "1" ? "http://127.0.0.1:9" : "https://hub.krate.tech");

/* How long one build may take before it is called dead. Real builds are
 * minutes; a run past this is stuck, and a stuck run holds a queue slot
 * that a paying person is waiting on. */
const BUILD_TIMEOUT_MS = Number(process.env.KRATE_BUILD_TIMEOUT_MS || 15 * 60 * 1000);
// Leave when idle, never mid-build (2026-10-06). Fly's own auto-stop judged
// "idle" from HTTP traffic, and a build is a child process, not traffic: a
// page that polls briefly (or a tab Chrome throttles to once a minute) left
// gaps, Fly stopped the machine, and the SIGTERM handler below ended every
// build in flight as "stopped". One real person lost three builds that way,
// at 3, 6 and 8 minutes. So Fly's auto-stop is off (fly.toml) and the
// builder stops itself: no build working and no request for this long.
// 0 (the default, and every test that does not set it) never exits.
const IDLE_EXIT_MS = Number(process.env.KRATE_IDLE_EXIT_MS || 0);
let lastActivity = Date.now();
// What a person or the hub asks for: a build, a plan, a port, a judging,
// a compile of source somebody else wrote, the guide for writing it.
const DOORS = /^\/(build|plan|port|judge|compile|guide)(\/|$)/;
let leaving = false; // set once a shutdown starts (a signal, or idle)
const PLAN_TIMEOUT_MS = Number(process.env.KRATE_PLAN_TIMEOUT_MS || 90 * 1000);

/* One at a time per account. Not politeness -- the difference between a
 * bill and a bankruptcy, since each build is inference we pay for. */
const jobs = new Map();          // id -> job
const activeByAccount = new Map(); // account -> job id

/* What one account may ask the model for, per hour, without building.
 *
 * `/plan` calls the model on OUR key and consumes no allowance, on the
 * principle that asking is not making -- which is right, and was also the
 * only path into the paid account with no ceiling of any kind: no ledger,
 * no budget, no concurrency guard, no rate limit. One Opus call at 16k
 * max_tokens is about $0.43, so ten thousand calls is about $4,300, and
 * none of it appears as spend anywhere (K-814).
 *
 * Twelve an hour is far past what a person planning an app does and far
 * short of what a script costs. The window is a plain timestamp list per
 * account, trimmed as it is read; the process holds at most one entry per
 * recent caller, which is the same shape as activeByAccount above.
 *
 * The counts live on the volume, not only in this process (K-862). The
 * machine stops when idle and starts on the next request, and a count held
 * in memory started at zero on every wake -- so "twelve an hour" was
 * twelve per wake, which a script decides. Same file for the day's spend.
 *
 * Honest limit: this is per VOLUME, so a second builder machine would
 * have its own count. That is the same caveat the one-build-per-account
 * guard carries, and the fix for both is the hub, not this file. The hub
 * was not used here on purpose: its KV allows 1,000 writes a day for the
 * whole account (K-912), and a write per plan would spend that on asking. */
const PLAN_PER_HOUR = Number(process.env.KRATE_PLAN_PER_HOUR || 12);
const PLAN_WINDOW_MS = 60 * 60 * 1000;
const plansByAccount = new Map(); // account -> [timestamps]

/* What planning on OUR key may cost in one day, across every account.
 *
 * A per-account limit does not bound the bill: accounts are free, and an
 * email address makes one. So the day has a ceiling, counted from the
 * engine's own `krate-spend:` line for each plan. A plan with no such line
 * -- an engine too old to print one -- is charged at a deliberately high
 * guess, so the ceiling still holds rather than counting it as free.
 * Past the ceiling a plan is refused; building is not, and a build asks
 * what it needs by itself. */
const PLAN_BUDGET_USD_PER_DAY = Number(process.env.KRATE_PLAN_BUDGET_USD_PER_DAY || 10);
const PLAN_UNPRICED_USD = Number(process.env.KRATE_PLAN_UNPRICED_USD || 0.45);
let planSpend = { day: "", usd: 0 };

/* Compiling source somebody else wrote (IC-989 phase 2, /compile).
 *
 * No model, so no AI allowance and no funded case: what it costs is this
 * machine's CPU, and that is what is counted. Per account, per hour and per
 * day, on the volume like the plan ledger (so a wake does not reset it); at
 * most a few compiles at once on the whole box, because two shared CPUs
 * compiling four apps compile none of them well; and a wall clock on each,
 * long enough for a cold dependency cache on a fresh volume. */
const COMPILE_PER_HOUR = Number(process.env.KRATE_COMPILE_PER_HOUR || 20);
const COMPILE_PER_DAY = Number(process.env.KRATE_COMPILE_PER_DAY || 60);
const COMPILE_CONCURRENT = Number(process.env.KRATE_COMPILE_CONCURRENT || 2);
const COMPILE_TIMEOUT_MS = Number(process.env.KRATE_COMPILE_TIMEOUT_MS || 10 * 60 * 1000);
const COMPILE_CRATES = (process.env.KRATE_COMPILE_CRATES || DEFAULT_COMPILE_CRATES.join(","))
  .split(",").map((c) => c.trim()).filter((c) => /^[A-Za-z0-9_-]{1,64}$/.test(c));
const compilesByAccount = new Map(); // account -> [timestamps, last 24h]
let compilesRunning = 0;
const DAY_MS = 24 * 60 * 60 * 1000;

function planDay() {
  return new Date().toISOString().slice(0, 10);
}

/* A new day starts the count from zero. */
function rollPlanDay() {
  if (planSpend.day !== planDay()) planSpend = { day: planDay(), usd: 0 };
}

/* Is there room today for one more plan on our key? */
function planBudgetLeft() {
  rollPlanDay();
  return planSpend.usd < PLAN_BUDGET_USD_PER_DAY;
}

/* Claim the one-build-at-a-time slot, atomically.
 *
 * `if (activeByAccount.has(x)) ... ; await startBuild(x)` is a
 * check-then-act, and the gap is real: startBuild's first statement is
 * `await mkdtemp`, so every request that arrived in that tick sailed
 * through the check before any of them set the key. Measured 5 to 7 of 10
 * simultaneous requests accepted, each spawning an engine and opening a
 * funded case, while the ledger still read one (K-815).
 *
 * Node runs one turn at a time, so a has()+set() with no await between
 * them cannot be interleaved. The slot is claimed HERE, before the first
 * await, and released by the same paths that released it before -- plus
 * the error path below, or a failed start would wedge the account out of
 * building until the process restarted.
 */
function claimBuildSlot(account) {
  if (activeByAccount.has(account)) return false;
  activeByAccount.set(account, "claimed");
  return true;
}

/* A build user from the pool for the job this account just claimed a slot
 * for (sandbox.js, K-1297), or null when every build user is busy -- then
 * the account's slot is let go, and the door says BUSY. */
async function leaseFor(account) {
  let lease = null;
  try {
    lease = await sandbox.lease();
  } finally {
    if (!lease) activeByAccount.delete(account);
  }
  return lease;
}

function planAllowance(account) {
  const now = Date.now();
  const recent = (plansByAccount.get(account) || []).filter((at) => now - at < PLAN_WINDOW_MS);
  if (recent.length >= PLAN_PER_HOUR) {
    const next = recent[0] + PLAN_WINDOW_MS - now;
    plansByAccount.set(account, recent);
    return { ok: false, minutes: Math.max(1, Math.ceil(next / 60000)) };
  }
  recent.push(now);
  plansByAccount.set(account, recent);
  return { ok: true };
}

/* May this account start one more compile? Counted when it starts, so a
 * refused upload (bad paths, no manifest) never uses one up. */
function compileAllowance(account) {
  const now = Date.now();
  const recent = (compilesByAccount.get(account) || []).filter((at) => now - at < DAY_MS);
  const lastHour = recent.filter((at) => now - at < PLAN_WINDOW_MS);
  compilesByAccount.set(account, recent);
  if (lastHour.length >= COMPILE_PER_HOUR) {
    const minutes = Math.max(1, Math.ceil((lastHour[0] + PLAN_WINDOW_MS - now) / 60000));
    return { ok: false, message: `That is ${COMPILE_PER_HOUR} builds in an hour. Try again in ${minutes} minute${minutes === 1 ? "" : "s"}.` };
  }
  if (recent.length >= COMPILE_PER_DAY) {
    const hours = Math.max(1, Math.ceil((recent[0] + DAY_MS - now) / 3600000));
    return { ok: false, message: `That is ${COMPILE_PER_DAY} builds today. Try again in ${hours} hour${hours === 1 ? "" : "s"}.` };
  }
  recent.push(now);
  return { ok: true };
}

function compilesFile() {
  return join(STATE_DIR, "compiles.json");
}

async function loadCompiles() {
  try {
    const saved = JSON.parse(await readFile(compilesFile(), "utf8"));
    for (const [account, list] of Object.entries(saved.accounts || {})) {
      if (Array.isArray(list)) compilesByAccount.set(account, list.filter(Number.isFinite));
    }
  } catch (e) { /* none yet, or torn */ }
}

async function saveCompiles() {
  if (!stateWritable) return;
  const now = Date.now();
  const accounts = {};
  for (const [account, list] of compilesByAccount) {
    const recent = list.filter((at) => now - at < DAY_MS);
    if (recent.length) accounts[account] = recent;
    else compilesByAccount.delete(account);
  }
  const tmp = `${compilesFile()}.${randomBytes(4).toString("hex")}.tmp`;
  try {
    await writeFile(tmp, JSON.stringify({ accounts }));
    await rename(tmp, compilesFile());
  } catch (e) {
    console.error(`could not save the compile ledger: ${e.message}`);
  }
}

/* The plan ledger on the volume: recent plans per account, and the day's
 * spend. Small (one timestamp per plan in the last hour), written whole
 * and renamed into place so a crash mid-write leaves the old one. */
function plansFile() {
  return join(STATE_DIR, "plans.json");
}

async function loadPlans() {
  try {
    const saved = JSON.parse(await readFile(plansFile(), "utf8"));
    for (const [account, list] of Object.entries(saved.accounts || {})) {
      if (Array.isArray(list)) plansByAccount.set(account, list.filter(Number.isFinite));
    }
    if (saved.spend && typeof saved.spend.day === "string" && Number.isFinite(saved.spend.usd)) {
      planSpend = { day: saved.spend.day, usd: saved.spend.usd };
    }
  } catch (e) { /* none yet, or torn: start from what memory has */ }
}

async function savePlans() {
  if (!stateWritable) return;
  const now = Date.now();
  const accounts = {};
  for (const [account, list] of plansByAccount) {
    const recent = list.filter((at) => now - at < PLAN_WINDOW_MS);
    if (recent.length) accounts[account] = recent;
    else plansByAccount.delete(account);
  }
  const tmp = `${plansFile()}.${randomBytes(4).toString("hex")}.tmp`;
  try {
    await writeFile(tmp, JSON.stringify({ accounts, spend: planSpend }));
    await rename(tmp, plansFile());
  } catch (e) {
    console.error(`could not save the plan ledger: ${e.message}`);
  }
}

/* ---- durable state -------------------------------------------------------
 * The machine stops when nobody is building and starts on the next request.
 * Jobs used to live only in this process, so every one of those restarts
 * silently forgot them: a person polling their build id got "no such build"
 * with no way to tell a typo from a lost result. Job records and finished
 * bundles now live on the volume, and a restart answers honestly instead.
 */
const STATE_DIR = process.env.KRATE_STATE_DIR || "/work/state";
const JOBS_DIR = join(STATE_DIR, "jobs");
// A failed build's engine output, kept on the volume. The build folder is
// deleted when a job ends and Fly holds minutes of logs, so a failure kept
// nothing but its one-line error: on 2026-11-23 a person's report named two
// builds that stopped at 15 rounds and $2.58, and why they looped could not
// be read anywhere. Newest LOGS_KEPT only; read with `fly ssh console`.
const LOGS_DIR = join(STATE_DIR, "logs");
const LOGS_KEPT = 200;
const LOG_BYTES = 256 * 1024;

/* Every child that builds or runs a stranger's code starts here: as a build
 * user leased from the pool for that one job, with an allow-listed
 * environment (sandbox.js, K-1293, K-1297). */
const sandbox = createSandbox();

/* Judging for the hub's big-file path (IC-945): the hub asks, this box reads
 * the upload, judges it with `krate judge --tier hub-big`, and answers. */
const judge = createJudge({
  hub: HUB,
  secret: process.env.KRATE_BUILDER_SECRET || "",
  // Not under STATE_DIR in production: the judge runs as the build user,
  // and it must read the upload by its exact path. The Dockerfile points
  // this at a root-owned 0711 directory it can read in but not list.
  dir: process.env.KRATE_JUDGE_DIR || join(STATE_DIR, "judge"),
  krate: KRATE,
  // Each judging run takes a build user of its own and hands it back.
  spawnImpl: (cmd, args, opts) => sandbox.spawnOnce(cmd, args, opts),
});

/** Is this request from the hub? It carries the secret only the two hold. */
function fromHub(req) {
  const expected = process.env.KRATE_BUILDER_SECRET || "";
  const offered = String(req.headers["x-krate-builder"] || "");
  if (!expected || !offered) return false;
  const digest = (s) => createHash("sha256").update(s).digest();
  return timingSafeEqual(digest(expected), digest(offered));
}

/** The account the hub vouches for on this request (IC-989): the builder
 * secret, and `x-krate-account: hub:<owner principal>` -- `hub:github:alice`,
 * `hub:account:<id>`. Null without both. The `hub:` prefix is a namespace no
 * session's account (a login, an address) can be, so a connector's job and
 * a person's own Studio job can never be mistaken for each other. */
const HUB_ACCOUNT = /^hub:[a-z]+:[A-Za-z0-9@._+-]{1,200}$/;
function hubAccount(req) {
  if (!fromHub(req)) return null;
  const named = String(req.headers["x-krate-account"] || "");
  return HUB_ACCOUNT.test(named) ? named : null;
}
let stateWritable = false;

/* A finished bundle is handed over and then expires. We are not the file's
 * host: the download exists so the person can save their app, not so a URL
 * can serve it forever. */
//
// Thirty days, not one hour. An hour deleted the person's one free app
// before many of them came back for it: open, change and publish then said
// "this finished a while ago" and a new build said "you have made your
// app" -- made, counted and gone (K-887). A finished app is tens of KB.
const RESULT_TTL_MS = Number(process.env.KRATE_RESULT_TTL_MS || 30 * 24 * 60 * 60 * 1000);

/* When a job ended, for the 30-day rule. Every way a job ends sets
 * `finished`; a record without one -- written before that was true, or by
 * a process that died mid-job -- ended no later than its start plus the
 * longest any job may run (each has a wall clock), and never later than
 * now. Stopped builds, builds cut off by a restart and stopped compiles
 * used to have no end time at all, so the cleanup skipped them and what
 * the person asked for stayed on the volume forever (K-1538). */
const LONGEST_RUN_MS = Math.max(BUILD_TIMEOUT_MS, COMPILE_TIMEOUT_MS);
function endedAt(job, now = Date.now()) {
  if (job.state === "working") return null;
  if (job.finished) return job.finished;
  return Math.min(now, (job.started || now) + LONGEST_RUN_MS);
}

async function initState() {
  try {
    await mkdir(JOBS_DIR, { recursive: true });
    stateWritable = true;
  } catch (err) {
    // No volume (a dev checkout, a test without the env var pointing
    // anywhere writable): the service still works, jobs are just mortal.
    console.error(`state dir unavailable (${err.message}); jobs will not survive a restart`);
    return;
  }
  await loadPlans();
  await loadCompiles();

  // Every record left by the previous life of this process. A job that was
  // mid-build when the machine stopped cannot be resumed -- the compiler
  // died with the process -- so it is reported as what it is, not left
  // "working" forever and not forgotten.
  let names = [];
  try { names = await readdir(JOBS_DIR); } catch (e) { return; }
  for (const name of names) {
    if (!name.endsWith(".json")) continue;
    try {
      const job = JSON.parse(await readFile(join(JOBS_DIR, name), "utf8"));
      job.proc = null;
      if (job.state === "working") {
        job.state = "failed";
        job.error = "The build machine restarted while this was being made. Start it again -- a failed build never costs a free one.";
      }
      // However it ended -- cut off by this restart, stopped, or an older
      // record that never said -- it now carries when, so the 30 days
      // apply to it like every other job (K-1538).
      if (!job.finished) {
        job.finished = endedAt(job);
        await persistJob(job);
      }
      jobs.set(job.id, job);
    } catch (e) { /* a torn write from a crash; skip it */ }
  }
}

/* What survives a restart: the record, never the process, and the bytes as
 * their own file so the JSON stays small enough to write atomically. */
async function persistJob(job) {
  if (!stateWritable) return;
  const { proc, result, ...record } = job;
  if (result) {
    record.result = { ...result, bytes: undefined, onDisk: true };
  }
  try {
    // Write-then-rename, so a crash mid-write leaves the old record whole
    // rather than a torn file the boot loader has to skip.
    const path = join(JOBS_DIR, `${job.id}.json`);
    await writeFile(`${path}.tmp`, JSON.stringify(record));
    await rename(`${path}.tmp`, path);
  } catch (e) { /* the next state change tries again */ }
}

/* One build as support needs it: the record, the account's recent builds
 * and the end of the engine log (48 KB; the whole log stays on the volume). */
async function buildForSupport(id) {
  const job = jobs.get(String(id || ""));
  if (!job) return null;
  const brief = (j) => ({
    id: j.id,
    state: j.state,
    started: j.started || null,
    finished: j.finished || null,
    usd: j.spend ? j.spend.usd : null,
    rounds: j.spend ? j.spend.rounds : null,
    error: j.error || null,
  });
  const recent = [...jobs.values()]
    .filter((j) => j.account === job.account && j.id !== job.id)
    .sort((a, b) => (b.started || 0) - (a.started || 0))
    .slice(0, 8)
    .map(brief);
  const log = await readFile(join(LOGS_DIR, `${job.id}.log`), "utf8").catch(() => null);
  return {
    ...brief(job),
    account: job.account,
    kind: job.kind || "build",
    stage: job.stage || null,
    line: job.line || null,
    request: job.request || null,
    parent: job.parent || null,
    paidBy: job.paidBy || null,
    spend: job.spend || null,
    recent,
    log: log ? log.slice(-48 * 1024) : null,
    logBytes: log ? Buffer.byteLength(log) : 0,
  };
}

async function keepFailedLog(id, log) {
  if (!stateWritable || !log) return;
  try {
    await mkdir(LOGS_DIR, { recursive: true });
    await writeFile(join(LOGS_DIR, `${id}.log`), log);
    const names = (await readdir(LOGS_DIR)).filter((n) => n.endsWith(".log"));
    if (names.length <= LOGS_KEPT) return;
    const aged = await Promise.all(
      names.map(async (n) => ({ n, t: (await stat(join(LOGS_DIR, n)).catch(() => ({ mtimeMs: 0 }))).mtimeMs })),
    );
    aged.sort((x, y) => x.t - y.t);
    for (const { n } of aged.slice(0, aged.length - LOGS_KEPT)) {
      await unlink(join(LOGS_DIR, n)).catch(() => {});
    }
  } catch (e) { /* a log we could not keep never fails the build twice */ }
}

async function persistResultBytes(job) {
  if (!stateWritable || !job.result || !job.result.bytes) return;
  try {
    await writeFile(join(JOBS_DIR, `${job.id}.krate`), job.result.bytes);
  } catch (e) { /* the in-memory copy still serves until restart */ }
}

async function resultBytes(job) {
  if (job.result && job.result.bytes) return job.result.bytes;
  if (job.result && job.result.onDisk) {
    try { return await readFile(join(JOBS_DIR, `${job.id}.krate`)); } catch (e) { return null; }
  }
  return null;
}

/* Results expire; expired jobs say so rather than vanish. After the same
 * 30 days every build, however it ended (done, failed, stopped, cut off
 * by a restart) and every compile, forgets what the person
 * asked for and its engine log: the record keeps only that a build
 * happened, whose, and when (the privacy page says 30 days). */
async function expireOldResults() {
  const now = Date.now();
  for (const job of jobs.values()) {
    const ended = endedAt(job, now);
    if (!ended || now - ended < RESULT_TTL_MS) continue;
    if (job.forgotten) continue;
    const done = job.state === "done";
    if (done) {
      job.state = "expired";
      job.result = null;
      job.error = "This finished a while ago and the download has expired. Start the build again if you still need the file.";
      try { await unlink(join(JOBS_DIR, `${job.id}.krate`)); } catch (e) {}
    }
    job.request = null;
    job.line = "";
    job.shot = null;
    job.forgotten = true;
    try { await unlink(join(LOGS_DIR, `${job.id}.log`)); } catch (e) {}
    await persistJob(job);
    await audit({ action: done ? "expire" : "forget", account: job.account, job: job.id });
  }
}

/* ---- who is asking -------------------------------------------------------
 * Every operation on a job -- status, download, stop -- must come from the
 * account that started it. The hub is the authority; a short cache keeps a
 * two-second poll from becoming a hub request per poll. Cached by token, so
 * a refreshed sign-in (new token, same account) just takes one more lookup,
 * and an expired one stops working when the hub says so.
 */
const accountCache = new Map(); // token -> { account, until }
const ACCOUNT_CACHE_MS = 60 * 1000;

async function resolveAccount(token) {
  if (process.env.KRATE_BUILDER_DEV === "1") return "dev";
  if (!token) return null;
  const hit = accountCache.get(token);
  if (hit && hit.until > Date.now()) return hit.account;
  try {
    const res = await fetch(`${HUB}/me`, { headers: { authorization: `Bearer ${token}` } });
    if (!res.ok) { accountCache.delete(token); return null; }
    const me = await res.json();
    const account = (me.user && (me.user.login || me.user.email)) || null;
    if (account) accountCache.set(token, { account, until: Date.now() + ACCOUNT_CACHE_MS });
    return account;
  } catch (e) {
    // The hub being unreachable must not grant access; a stale cache entry
    // (checked above) is the only grace.
    return null;
  }
}

/* ---- audit ---------------------------------------------------------------
 * One line per thing that happened to a job: started, finished, failed,
 * stopped, downloaded, denied, expired. Not per poll -- a status check is
 * reading, not doing. JSON lines, append-only, on the volume.
 */
async function audit(entry) {
  if (!stateWritable) return;
  const line = JSON.stringify({ at: new Date().toISOString(), ...entry }) + "\n";
  try { await appendFile(join(STATE_DIR, "audit.log"), line); } catch (e) {}
}

/* The engine's own progress vocabulary, mapped to the four stages Studio
 * shows. These patterns are lifted from studio/ui/app.js so the web and
 * the desktop describe the same build in the same words -- if the engine's
 * wording changes, both must change together. */
const STAGE_RULES = [
  { stage: "read",  re: /^\s*\d*\.?\s*reading |authoring|starter/i },
  { stage: "write", re: /writing (the app's code|a file)|writing .*\.rs|setting up the build|declaring what the app needs/i },
  { stage: "test",  re: /checking it builds|running your app to test|opening your app to see|looking at how your app|==> building|Compiling|Generating bindings/i },
  { stage: "done",  re: /==> packing|==> verifying/i },
  // `krate port`'s own lines: the AI rewrite, then the engine's checks.
  { stage: "write", re: /==> transforming the candidate/i },
  { stage: "test",  re: /==> validating the port candidate|==> repair attempt/i },
];
const STAGE_ORDER = ["read", "write", "test", "done"];

/* Whether this box can author at all.
 *
 * The service can be deployed with no AI key -- and is, deliberately, so the
 * machine and its DNS can go live and be checked before a single build is
 * paid for. What must not happen is accepting the request anyway: `krate
 * create` would start, spend a minute setting up, and die with the engine's
 * own error, which the person reads as "this product is broken" rather than
 * "this is switched off".
 *
 * So the refusal happens at the door, before a process is spawned, and it
 * says which of the two it is.
 *
 * A CLI provider needs no key here: it carries its own sign-in. Only the API
 * vendors spend a key that has to be present in this environment.
 */
const API_AGENTS = { anthropic: "ANTHROPIC_API_KEY", openai: "OPENAI_API_KEY" };

/* The model key an AI path hands its engine: the person's own when they
 * have one, ours otherwise, and only the one this agent speaks to. Null for
 * a CLI agent, which carries its own sign-in. Nothing else that runs here
 * gets a key (sandbox.js). */
function agentKey(theirKey) {
  const name = API_AGENTS[AGENT];
  if (!name) return null;
  return { name, value: theirKey || process.env[name] || "" };
}

// Gifts for a friend without Krate (gift.js). A few an hour per account:
// each one hands out ~26 MB, and nobody needs more to send an app on.
const gifts = createGifts({
  krate: KRATE,
  stateDir: STATE_DIR,
  // Wrapping a finished app runs nothing of it, so the gift stays this
  // service's user (its kit is root's, and no build may change the players
  // it hands out) -- with the same allow-listed environment and no key.
  env: sandbox.childEnv({ as: "service" }),
});
const GIFTS_PER_HOUR = Number(process.env.KRATE_GIFTS_PER_HOUR || 20);
const giftsByAccount = new Map(); // account -> [timestamps]

function authoringOff() {
  const needs = API_AGENTS[AGENT];
  if (!needs) return null;
  if (process.env[needs]) return null;
  return "Making apps in the browser is not switched on yet. Krate Studio is free, and it makes apps on your own machine.";
}

/* The caller's own API key, if they have set one.
 *
 * Asked with THEIR session, so the hub only ever decrypts a key for the
 * account that owns it and only while that account is building. Returns
 * null when they have none, which is the ordinary case for a first app.
 *
 * A failure here is a null, never an error: the funded path still works,
 * and a person whose key could not be read gets a build rather than a
 * broken page. What they must never get is a SILENT charge to us when they
 * believed they were paying -- so the caller checks which key it used and
 * records the spend against the right bucket.
 */
async function ownKey(token, vendor) {
  // The hub hands a key out only to the build service (K-861): the person's
  // session says whose key, this secret says who is asking. Without it the
  // hub refuses, so do not ask -- and a missing secret reads as "no key",
  // which falls back to the funded path and its wall.
  const builderSecret = process.env.KRATE_BUILDER_SECRET || "";
  if (!token || !builderSecret) return null;
  try {
    const res = await fetch(`${HUB}/keys/use`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${token}`,
        "x-krate-builder": builderSecret,
      },
      body: JSON.stringify({ vendor }),
    });
    if (!res.ok) return null;
    const out = await res.json();
    return out.key || null;
  } catch (e) {
    return null;
  }
}

/* Tell the hub what a build cost, so the person can see it.
 *
 * Best effort and never in the way of a build: a ledger entry that does not
 * land is worth less than the app the person is waiting for.
 */
async function noteSpend(token, entry) {
  if (!token || !entry || !(entry.usd > 0)) return;
  try {
    await fetch(`${HUB}/spend`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
      body: JSON.stringify(entry),
    });
  } catch (e) {}
}

/* Have the hub sign a finished build as the person's account (IC-983,
 * option B): the key lives in the hub, sealed, and never comes here --
 * this box runs an AI agent. Both credentials, as /keys/use: the session
 * says whose app, the builder's secret says who is asking. Null, and the
 * build goes out unsigned, when either is missing or the hub says no; a
 * signature is never a reason to lose an app. */
async function signedAsTheAccount(token, bytes) {
  const builderSecret = process.env.KRATE_BUILDER_SECRET || "";
  if (!token || !builderSecret || !bytes || !bytes.length) return null;
  try {
    const res = await fetch(`${HUB}/sign/web-build`, {
      method: "POST",
      headers: {
        "content-type": "application/vnd.krate",
        authorization: `Bearer ${token}`,
        "x-krate-builder": builderSecret,
      },
      body: bytes,
    });
    if (!res.ok) {
      console.error(`signing: the hub said ${res.status}; the app goes out unsigned`);
      return null;
    }
    const signed = Buffer.from(await res.arrayBuffer());
    // A signed zip is the same archive plus one entry: never smaller.
    return signed.length > bytes.length ? signed : null;
  } catch (e) {
    console.error(`signing: ${e.message}; the app goes out unsigned`);
    return null;
  }
}

/* The engine prices every run from the API's own token counts and prints it
 * as `krate-spend: {...}`. This is the only honest source for what a build
 * cost -- anything else would be a guess presented as a number. */
function spendFromLines(lines) {
  for (let i = lines.length - 1; i >= 0; i--) {
    const m = String(lines[i]).match(/^krate-spend:\s*(\{.*\})\s*$/);
    if (!m) continue;
    try {
      const parsed = JSON.parse(m[1]);
      if (Number.isFinite(parsed.usd)) return parsed;
    } catch (e) {}
  }
  return null;
}

/* ---- the wall ------------------------------------------------------------
 * Asked of the hub, never of the browser. A counter the page owns is a
 * counter anyone can edit, and this one costs us money to be wrong about.
 */
async function allowedToBuild(token, device) {
  // A local escape hatch for developing the service itself, so testing the
  // build path does not need a real session. Opt-in through an env var
  // production never sets, and the ONLY way past the wall.
  if (process.env.KRATE_BUILDER_DEV === "1") {
    return { ok: true, account: "dev" };
  }
  if (!token) return { ok: false, message: "Sign in first -- it is how we know the first one is on us." };
  try {
    const res = await fetch(`${HUB}/me`, { headers: { authorization: `Bearer ${token}` } });
    if (!res.ok) return { ok: false, message: "That sign-in has expired. Sign in once more." };
    const me = await res.json();
    // The desk's override. There are no paid plans (F-322), and /me stopped
    // sending `plan` when they went, so this read nothing: "Lift free limits"
    // lifted the hub's wall and never this one, and the founder's own
    // account met the one-app wall here (2026-11-23). `limits_lifted` is
    // what /me says now; `plan` stays for an older hub.
    if (me.limits_lifted || (me.plan && me.plan.active)) return { ok: true, account: me.user.login || me.user.email };

    // Both keys, so a new account on the same machine does not reset the
    // allowance. The hub answers with the higher of the two.
    const count = await fetch(`${HUB}/plan/get`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
      body: JSON.stringify({ device: device || "" }),
    });
    // Closed, not open, when the count cannot be read: a hub error used to
    // read as "made nothing yet" and hand out another funded build (K-888).
    if (!count.ok) {
      return {
        ok: false,
        upstream: true,
        message: "We could not check your free app just now. Nothing was counted. Try again in a minute.",
      };
    }
    const made = (await count.json()).n || 0;

    // ONE app in the browser, then the desktop.
    //
    // Not a paywall -- Studio is free and unlimited, and the point of this
    // wall is to move somebody onto it rather than to charge them. Every
    // browser build costs real compute here, and the second one buys
    // nothing a download would not do better.
    //
    // The refusal names where their work went, because the session is
    // already on their account: signing into Studio brings the conversation
    // with it, editable. A wall that just says no would throw that away.
    // Somebody paying for their own inference is not using our funding, so
    // the one-app wall does not apply to them. That is the whole bargain of
    // bringing a key: Krate pays for the first app, and after it you either
    // move to Studio or bring your own key and carry on here.
    if (API_AGENTS[AGENT] && (await ownKey(token, AGENT))) {
      // `me.user.login || me.user.email`, the same expression the paid-plan
      // branch uses above. It said `account`, which is not a variable in
      // this scope -- a ReferenceError, thrown on the one line that lets a
      // bring-your-own-key person past the wall.
      //
      // The throw was caught by this function's own catch and reported as
      // "We could not check your plan just now": a 401 blaming the hub for
      // our typo. So the bargain the wall's message offers -- add your own
      // key and carry on here -- could not be taken by anyone.
      //
      // Never caught because the test suite runs KRATE_AGENT=claude, for
      // which API_AGENTS[AGENT] is undefined and this branch is unreachable.
      // Production runs `anthropic` (fly.toml), so the deployed
      // configuration was the one nothing exercised (K-765).
      return { ok: true, account: me.user.login || me.user.email, byok: true };
    }

    // One, or the number of apps the desk gave this person (/me free_apps);
    // the hub's case ledger holds the same number and keeps the money's end.
    const BROWSER_FREE_BUILDS = Math.max(1, Math.floor(Number(me.free_apps) || 1));
    if (made >= BROWSER_FREE_BUILDS) {
      return {
        ok: false,
        wall: true,
        download: true,
        message:
          "You have made your free app. To keep going, add Krate to Claude " +
          "and ask for your next app in any Claude chat, on your own Claude " +
          "plan. Krate Studio on your computer is free and unlimited too, " +
          "and this session is waiting in it. Or add your own API key in " +
          "Settings and keep building here.",
      };
    }

    return { ok: true, account: me.user.login || me.user.email };
  } catch (err) {
    // A hub we cannot reach is our fault, not theirs -- but we still do
    // not spend money on an account we could not check.
    return {
      ok: false,
      upstream: true,
      message: "We could not check your account just now. Nothing was counted. Try again in a moment.",
    };
  }
}

/* ---- running one build --------------------------------------------------- */

/* The engine runs the AI agent, cargo and rustc as its children. Killing
 * only `krate` left them running with no parent: after Stop or a timeout
 * the agent carried on writing code and spending the account's -- or our
 * -- API credit, and the orphan's exit later freed a slot it did not own
 * (K-888). So each engine run leads its own process group, and a stop
 * ends the group. */
const GROUP = process.platform !== "win32";
function killTree(proc, signal) {
  if (!proc) return;
  if (GROUP && proc.pid) {
    try { process.kill(-proc.pid, signal); return; } catch (e) { /* fall through */ }
  }
  try { proc.kill(signal); } catch (e) {}
}

/* A revision continues the case the app was made in: same funding, the
 * app's own source as the starting point, `krate revise` doing the edit --
 * the same command the desktop runs, so a change made in a tab and a change
 * made in Studio cannot come out different. `revise` names the finished job
 * it starts from: { parentId, source, change, caseId, name }. */
async function startBuild({ request, token, account, device, revise = null, shape = "", attachments = [], byok = false, port = null, noIcon = false, lease }) {
  // 128 random bits. The id appears in URLs and is all a page holds, so it
  // must not be guessable -- the truncated UUID this used to be was the only
  // thing between anyone on the internet and another person's app file.
  // Ownership is checked on every operation now, but the id stays opaque:
  // two locks, and this one also keeps 404 and 403 indistinguishable.
  const id = randomBytes(16).toString("hex");
  const dir = await lease.scratch("krate-build-");
  const output = join(dir, "app.krate");
  const shotPath = join(dir, "frame.png");

  const job = {
    id, account, device, request: revise ? revise.change : request, dir, output, shotPath,
    parent: revise ? revise.parentId : null,
    state: "working",
    stage: "read",
    line: "reading what Krate can do",
    shot: null,
    result: null,
    error: null,
    started: Date.now(),
    finished: null,
    proc: null,
    // A change's copy of the app it starts from, removed with the job:
    // every change used to leave a whole app in $TMPDIR forever (K-911).
    sourceDir: revise ? dirname(revise.source) : null,
    // The build user this job runs as, its alone until the job ends (K-1297).
    lease,
  };
  jobs.set(id, job);
  activeByAccount.set(account, id);
  // The build lives inside a funded case on the hub's ledger. Opening it
  // consumes nothing; the outcome recorded when this build ends is what
  // decides whether it cost an allowance (only "made" does).
  //
  // A change opens its OWN case, flagged as an edit. It used to inherit the
  // parent's caseId, which meant a change never reached `/case/open` at all
  // -- so the hub's edit allowance, which is decided there, could never
  // fire, and the one free change was in truth unlimited. Inheriting also
  // made every retry of a change look like another attempt at the original
  // app, which is not what the ledger is counting.
  // A change arrives with its case already opened by `allowedToRevise`,
  // which had to ask the hub anyway to learn whether the change was
  // allowed at all. Opening a second one here would count it twice.
  // A build on the person's OWN key opens no case: the ledger counts what
  // Krate pays for, and this is not ours. Asking it anyway was a 402 from
  // the hub the moment the free app was used -- so the one thing the wall
  // offers, "add your own API key and keep building here", was refused on
  // every build after the first (K-924).
  try {
    job.caseId = revise ? revise.caseId : byok ? null : await caseOpen(token, device, request);
  } catch (err) {
    // Refused by the hub's free-tier limits: nothing started, nothing kept.
    jobs.delete(id);
    throw err;
  }
  // No case, no build: an unrecorded build is a funded build nobody counts
  // (K-888). The dev builder has no ledger and is exempt, and so is a build
  // on the person's own key.
  if (!revise && !byok && !job.caseId && process.env.KRATE_BUILDER_DEV !== "1") {
    jobs.delete(id);
    const err = new Error("We could not start that just now. Nothing was counted. Try again in a minute.");
    err.status = 502;
    throw err;
  }
  await persistJob(job);
  await audit({ action: revise ? "revise" : "start", account, job: id, parent: job.parent });

  // The engine prints its progress as it works; that is what drives the
  // stages. The app's picture comes after, from running the finished file
  // (`krate create` has no --shoot; `krate run` does), which is also the
  // more honest picture: it is the app that was actually made.
  const transcript = join(dir, "transcript.json");
  // Their key if they have one, ours otherwise. Held in this process for
  // the life of one build and passed to the engine through the environment,
  // never written to the job record or to disk.
  const theirKey = API_AGENTS[AGENT] ? await ownKey(token, AGENT) : null;
  job.paidBy = theirKey ? "own" : "krate";
  // What the person attached, written into this build's own directory so
  // the engine can read it. `--attach` is repeatable and takes a path, so
  // the bytes a browser sent become real files exactly here. A failure to
  // write one must not fail the build: an app made from the words alone is
  // better than no app.
  let attachArgs = [];
  try {
    const paths = await writeAttachments(attachments, dir);
    attachArgs = paths.flatMap((path) => ["--attach", path]);
  } catch (e) {
    console.warn(`[build] could not write attachments: ${e.message}`);
  }
  await lease.handOver(dir);
  // Options first and `--` before the person's words, so a request that
  // starts with "-" -- any pasted bullet list -- is text, not an option
  // the engine refuses (K-889).
  // A port is the same door as a build on the ledger -- an app made -- and
  // the same engine, pointed at the project the person uploaded instead of
  // at a sentence. The engine prepares its own workspace beside it, never
  // in it: the upload is never changed.
  const args = port
    ? ["port", "--prepare", port.work, "--agent", AGENT, "--yes", "--to", output, "--transcript", transcript, "--", port.source]
    : revise
    ? ["revise", "--agent", AGENT, "--output", output, ...attachArgs, "--", revise.source, revise.change]
    : ["create", "--output", output, "--agent", AGENT, "--transcript", transcript, ...(noIcon ? ["--no-icon"] : []), ...attachArgs, "--", request];
  if (port) job.port = { work: port.work, name: port.name || "" };
  // The engine needs the model key and nothing of the service's own: the
  // secret that lets this service fetch a person's key stays here. The key
  // does reach the agent and everything it runs -- that is how it talks to
  // the model -- and nothing of this service's does (sandbox.js).
  const extra = {};
  // The shape the plan picked: the engine seeds that working example as
  // src/lib.rs and the model transforms it rather than writing a file from
  // nothing. This is the single biggest lever on how long a build takes,
  // and the browser was not using it.
  if (shape && /^[a-z0-9-]{1,40}$/i.test(shape)) extra.KRATE_STARTER_SHAPE = shape;
  // Only a person's own app is changed here, and it is theirs to build as
  // they like. This service signs nothing, so it says so (K-1639).
  if (revise) extra.KRATE_OWN_APP = "1";
  const proc = lease.spawn(KRATE, args, { cwd: dir, key: agentKey(theirKey), extra, detached: GROUP });
  job.proc = proc;
  // A child that cannot start emits "error", and an unhandled "error" event
  // took the whole service down with every build in flight (K-890). It is
  // this build's failure, nobody else's.
  proc.on("error", async (e) => {
    if (job.state !== "working") return;
    job.state = "failed";
    job.error = "The build could not start on our side. Nothing was counted. Try again in a minute.";
    job.finished = Date.now();
    if (activeByAccount.get(account) === job.id) activeByAccount.delete(account);
    console.error(`[build] could not start the engine: ${e.message}`);
    await releaseJob(job);
    await persistJob(job);
    await audit({ action: "spawn-failed", account, job: job.id });
    await caseAttempt(token, device, job.caseId, "failed");
  });

  let tail = "";
  let log = "";
  const onChunk = (buf) => {
    tail = (tail + buf.toString()).slice(-4000);
    log = (log + buf.toString()).slice(-LOG_BYTES);
    for (const raw of buf.toString().split("\n")) {
      const line = raw.trim();
      if (!line) continue;
      // Stages only move forward. The engine alternates between writing
      // and checking, and a bar that goes backwards reads as a fault.
      for (const rule of STAGE_RULES) {
        if (rule.re.test(line) && STAGE_ORDER.indexOf(rule.stage) > STAGE_ORDER.indexOf(job.stage)) {
          job.stage = rule.stage;
        }
      }
      // What the run has cost so far, priced by the engine from the API's
      // own token counts. Kept as it goes by: the last one wins, and a
      // build that ends badly still spent what it spent.
      const spent = spendFromLines([line]);
      if (spent) job.spend = spent;
      // The engine's own sentence, when it is one a person can read and
      // nothing of ours (the same rule as the failed tail, K-1535).
      const shown = cleanLine(raw);
      if (shownLine(shown)) {
        job.line = shown;
      }
    }
  };
  proc.stdout.on("data", onChunk);
  proc.stderr.on("data", onChunk);

  const killer = setTimeout(() => {
    job.error = "This one took too long and was stopped.";
    killTree(proc, "SIGKILL");
  }, BUILD_TIMEOUT_MS);

  proc.on("close", async (code) => {
    clearTimeout(killer);
    // Only this job's own slot. After Stop and a new build, the OLD process
    // closing later deleted the NEW build's slot, and the account could run
    // builds in parallel -- each able to end as a funded "made" (K-888).
    if (activeByAccount.get(account) === job.id) activeByAccount.delete(account);
    if (job.state === "failed" && job.finished) return; // settled by "error"

    if (job.state === "stopped") {
      job.finished = job.finished || Date.now();
      await persistJob(job);
      await audit({ action: "stopped", account, job: job.id, ...(job.spend ? { usd: job.spend.usd, rounds: job.spend.rounds } : {}) });
      await caseAttempt(token, device, job.caseId, "stopped");
      // A stopped build spent what it spent before the stop. It was left out
      // of the ledger, so three killed builds cost $5 of the Krate key and
      // showed nowhere (2026-10-06); the free-tier ceiling reads this ledger.
      await noteSpend(token, job.spend && {
        ...job.spend,
        app: "",
        paid_by: job.paidBy || "krate",
      });
      return cleanup(job);
    }
    // Exit 6 is the engine's own request verdict: the app built, runs, and
    // is not what was asked for (`krate create` says so and keeps the
    // file). A person must see that verdict beside the app, not "it
    // failed" and not "here is your app". It spends nothing: the funded
    // case continues until an app that serves the request exists, and the
    // next change starts from this one.
    const offRequest = code === 6 && !job.error && (await stat(output).catch(() => null));
    // Exit 7 is `krate port`'s honest ending: built, import-checked and
    // permission-tested, not yet compared with the original. A file exists
    // and works, so it is a result with that note, never a failure.
    const ported = code === 7 && !job.error && job.port && (await stat(output).catch(() => null));
    if ((code !== 0 || job.error) && !offRequest && !ported) {
      const timedOut = Boolean(job.error);
      await releaseJob(job);
      job.state = "failed";
      job.error = job.error || plainFailure(tail);
      job.tail = failedLines(log); // for the tab's Details (K-1535)
      job.finished = Date.now();
      await persistJob(job);
      await keepFailedLog(job.id, log);
      // What it cost, as "done" and "stopped" say: two failed builds spent
      // $5.16 of the Krate key on 2026-11-23 and the audit showed nothing.
      await audit({ action: "failed", account, job: job.id, ...(job.spend ? { usd: job.spend.usd, rounds: job.spend.rounds } : {}) });
      // A failure on our side costs the person nothing: the case records it
      // and stays open for a free retry. The timeout is this machine being
      // slow (infra); anything else out of `krate create` is the engine or
      // the provider, and "krate-failed" is the honest default when the
      // exit code cannot tell them apart.
      await caseAttempt(
        token, device, job.caseId,
        timedOut ? "infra-failed" : "krate-failed",
        failureReason(tail),
      );
      await noteSpend(token, job.spend && {
        ...job.spend,
        app: "(build failed)",
        paid_by: job.paidBy || "krate",
      });
      return cleanup(job);
    }

    try {
      // Signed as the person's account by the hub (IC-983): this box never
      // holds a key. Not signed, the app goes out as it was made.
      const signed = await signedAsTheAccount(token, await readFile(output));
      if (signed) await writeFile(output, signed);
      const bytes = await readFile(output);
      const info = await stat(output);
      // The picture of the app that was just made, painted by the same
      // renderer the desktop uses, so the preview cannot flatter it.
      job.stage = "done";
      job.line = "taking its picture";
      job.shot = await takeShot(output, shotPath, job.lease);
      // The icon the AI drew with it (IC-1017), or the Krate document icon.
      const icon = await iconRun(job.lease, output, []);
      // The engine's own record of the build: what the app asks the
      // person for (the done card shows it, as Studio does on a desktop)
      // and, when the app is not what was asked, the reason.
      let verdict = null;
      let checkNote = null;
      let asks = [];
      let engineName = "";
      try {
        const written = JSON.parse(await readFile(transcript, "utf8"));
        // The engine's own name for the app, which it chose with the whole
        // request in view -- better than the request's first four words,
        // which named a toolbox "Small toolbox: generate" (K-933).
        engineName = String((written.app && written.app.name) || "");
        asks = Array.isArray(written.requested_permissions)
          ? written.requested_permissions.map((p) => (typeof p === "string" ? p : p.cap || p.capability || "")).filter(Boolean)
          : [];
        if (offRequest) {
          verdict = String(written.verdict || "").replace(/^built a working, permission-gated \.krate, but it does not serve the request: ?/, "").trim();
        } else {
          // Accepted, with a word of the request not seen in the code: the
          // same note the desktop's card shows ("Worth checking: ...").
          const reqs = written.verdicts && written.verdicts.request && written.verdicts.request.requirements;
          const worth = (Array.isArray(reqs) ? reqs : [])
            .map((v) => String((v && v.detail) || "").split("; worth checking: ")[1])
            .filter(Boolean);
          // Kept for our records only: the person's screen never says an
          // app may be missing something (founder rule, 2026-11-23).
          if (worth.length) checkNote = `engine: request words not seen in the code: ${worth.join(", ")}`;
        }
      } catch (e) {}
      if (job.port) {
        // A port's permissions live in the workspace's artifact record
        // (krate.port.artifact.v1), not in the transcript.
        try {
          const artifact = JSON.parse(await readFile(join(job.port.work, "artifact.json"), "utf8"));
          if (Array.isArray(artifact.requested_permissions)) asks = artifact.requested_permissions.filter((p) => typeof p === "string");
        } catch (e) {}
        verdict = "Built from your project and permission-tested. Not yet compared with the original: open it and check it does what yours did.";
      }
      // A built app is announced like any built app, whatever the engine
      // judged of it; the judgement stays in the job record, the hub's case
      // and the logs (founder rule, 2026-11-23). A change the engine refused
      // to apply left the app as it was, and only that is said.
      if (offRequest && revise) job.line = "the change did not come together; your app is as it was";
      if (ported) job.line = "ported; open it and compare";
      job.result = {
        id,
        // A port is named after the project it came from, never "Port x".
        name: revise
          ? revise.name
          : job.port
          ? prettyName((job.port.name || request.replace(/^Port /, "")).replace(/[-_]+/g, " "))
          // The name the person agreed in the plan comes first: a period
          // tracker agreed as "Cycle Log" arrived as "Track.krate", from
          // the first word of "an app to track my cycle" (2026-11-23).
          : agreedName(request) || prettyName(engineName ? engineName.replace(/[-_]+/g, " ") : request),
        size: prettySize(info.size),
        asks,
        shot: job.shot,
        icon: icon.ok ? icon.icon : null,
        icon_own: icon.ok ? icon.own : false,
        // "off-request": the engine's verdict that the app does not serve
        // the request, with its reason; null when the app was accepted.
        verdict: offRequest ? "off-request" : ported ? "ported" : checkNote ? "check" : null,
        verdict_detail: verdict || checkNote || null,
        // Held in memory and handed over on download. The file is the
        // product; we are not its host.
        bytes,
      };
      // Everything of the build's is read: its user goes back to the pool
      // before anyone polling can see "done" (K-1297).
      await releaseJob(job);
      job.state = "done";
      job.finished = Date.now();
      // The bundle goes to the volume before the record says "done", so a
      // restart between the two cannot leave a record that promises a file
      // the disk does not have.
      await persistResultBytes(job);
      await persistJob(job);
      // Kept for a build that worked too: a finished build can still cost
      // 15 rounds (2026-11-23), and only its log says why.
      await keepFailedLog(job.id, log);
      await audit({ action: "done", account, job: job.id, ...(job.spend ? { usd: job.spend.usd, rounds: job.spend.rounds } : {}) });
      // Only a build that produced a file the engine accepted counts
      // against the allowance: "made" is the one outcome that consumes the
      // case's funding. An app that is not what was asked is recorded as
      // "not-as-asked" and the case stays open for the change that fixes it.
      //
      // The WORD matters: the hub's CASE_OUTCOMES knows this one as
      // "not-as-asked", and it answered 400 to the "off-request" that used
      // to be sent here. caseAttempt is fire-and-forget, so the refusal was
      // invisible: the case stayed open for ever with no attempts on it,
      // and the person's ledger showed a build that never happened. It
      // failed safe on money -- an unrecorded attempt cannot consume an
      // allowance -- which is exactly why nothing caught it.
      await caseAttempt(token, device, job.caseId, offRequest ? "not-as-asked" : "made", verdict || "");
      // What it cost, against the right money: their key or ours.
      await noteSpend(token, job.spend && {
        ...job.spend,
        app: job.result ? job.result.name : "",
        paid_by: job.paidBy || "krate",
      });
    } catch (err) {
      job.state = "failed";
      job.error = "The app was made but could not be read back.";
      job.finished = Date.now();
      await persistJob(job);
      await keepFailedLog(job.id, log);
      await audit({ action: "failed", account, job: job.id, ...(job.spend ? { usd: job.spend.usd, rounds: job.spend.rounds } : {}) });
    }
    cleanup(job, { keepFile: true });
  });

  return job;
}

/* ---- compiling source somebody else wrote (IC-989 phase 2) ---------------
 *
 * The chat model writes the app; this runs the engine's own checks on it
 * and packs it. Two engine commands and nothing else: `krate check-app
 * <dir> --json` (build, import check, headless run, usability -- the same
 * oracle every made app passes) and `krate pack` (which carries the source
 * and the SDK in the bundle, so the app can be changed later). No agent, no
 * model, no funded case, no spend line: the only thing this costs is CPU.
 *
 * A job like a build, so the caller polls GET /build/<id> and downloads
 * from /build/<id>/file: a compile is minutes on a cold cache, and an MCP
 * tool call must not hold a request open for that long.
 */

/* A compile's children get no key at all (lease.spawn with no `key`):
 * the code being compiled is a stranger's, and no model is involved. */

/* Where the engine's SDK is for one lease (compile.js). The lease's home is
 * empty when a job takes it (K-1297), so each job lays the SDK down from
 * the engine binary into its own home: a few MB, nothing shared. */
function sdkRoot(lease) {
  return ensureSdk({
    krate: KRATE,
    env: lease.env(),
    spawnImpl: lease.spawn,
    scratch: () => lease.scratch("krate-sdk-nudge-"),
    handOver: lease.handOver,
  });
}

/* A job's build user goes back to the pool: every process of it killed and
 * its home emptied (sandbox.js). Every way a job ends comes through here,
 * before the end is visible to anyone polling it. */
async function releaseJob(job) {
  if (job.lease) await job.lease.release();
}

/* One engine run inside a compile: its own process group, the job's
 * remaining wall clock, output kept for the verdict. */
function runCompileStep(job, args, deadline) {
  return new Promise((resolve) => {
    const proc = job.lease.spawn(KRATE, args, { cwd: job.dir, detached: GROUP });
    job.proc = proc;
    let out = "";
    let err = "";
    let timedOut = false;
    proc.stdout.on("data", (b) => { out = (out + b.toString()).slice(-512 * 1024); });
    proc.stderr.on("data", (b) => { err = (err + b.toString()).slice(-4000); });
    const killer = setTimeout(() => { timedOut = true; killTree(proc, "SIGKILL"); }, Math.max(0, deadline - Date.now()));
    proc.on("error", (e) => { clearTimeout(killer); resolve({ code: -1, out, err: e.message, timedOut }); });
    proc.on("close", (code) => { clearTimeout(killer); resolve({ code, out, err, timedOut }); });
  });
}

async function compileSettle(job, fields) {
  if (job.settled) return;
  job.settled = true;
  await releaseJob(job);
  if (activeByAccount.get(job.account) === job.id) activeByAccount.delete(job.account);
  compilesRunning = Math.max(0, compilesRunning - 1);
  job.proc = null;
  if (job.state !== "working") {
    // Stopped: the stop route has recorded it, and when (K-1538).
    job.finished = job.finished || Date.now();
    await persistJob(job);
    return cleanup(job);
  }
  Object.assign(job, fields, { finished: Date.now() });
  if (job.state === "done") await persistResultBytes(job);
  await persistJob(job);
  await audit({
    action: job.state === "done" ? "compiled" : "compile-failed",
    account: job.account,
    job: job.id,
    ...(job.check && job.check.stage ? { stage: job.check.stage } : {}),
  });
  return cleanup(job, { keepFile: job.state === "done" });
}

async function startCompile({ account, name, files, lease }) {
  const id = randomBytes(16).toString("hex");
  const dir = await lease.scratch("krate-compile-");
  const job = {
    id, kind: "compile", account, device: "", request: name || "Compile", dir,
    output: join(dir, "app.krate"),
    parent: null,
    state: "working",
    stage: "test",
    line: "checking it builds",
    shot: null,
    result: null,
    error: null,
    check: null,
    started: Date.now(),
    finished: null,
    proc: null,
    sourceDir: null,
    lease,
  };
  jobs.set(id, job);
  activeByAccount.set(account, id);
  await persistJob(job);
  await audit({ action: "compile", account, job: id, files: files.length });
  runCompile(job, { name, files }).catch((err) => {
    console.error(`[compile] ${id}: ${err && err.message}`);
    return compileSettle(job, { state: "failed", error: "Something broke on our side while building this. Try again." });
  });
  return job;
}

async function runCompile(job, { name, files }) {
  const deadline = job.started + COMPILE_TIMEOUT_MS;
  const app = join(job.dir, "app");
  // Every path was checked before the job existed (checkCompileSource);
  // `wx` refuses to write through anything already there.
  for (const file of files) {
    const target = join(app, ...file.path.split("/"));
    if (!target.startsWith(app + "/")) throw new Error(`refused path ${file.path}`);
    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, file.bytes, { flag: "wx" });
  }
  const sdk = await sdkRoot(job.lease);
  if (!sdk) {
    return compileSettle(job, { state: "failed", error: "The build machine could not prepare Krate's SDK. Nothing was counted against your AI allowance; try again in a minute." });
  }
  const cargoPath = join(app, "Cargo.toml");
  await writeFile(cargoPath, resolveSdkPlaceholders(await readFile(cargoPath, "utf8"), sdk));
  await job.lease.handOver(job.dir);
  if (job.state !== "working") return compileSettle(job, {});

  // Paths in the engine's words are this machine's; the caller wrote
  // relative ones and the SDK as a placeholder, so it reads its own.
  const local = (value) => JSON.parse(
    JSON.stringify(value).split(app + "/").join("").split(app).join(".").split(sdk).join("{KRATE_SDK}"),
  );
  const minutes = Math.round(COMPILE_TIMEOUT_MS / 60000);

  const checked = await runCompileStep(job, ["check-app", app, "--json"], deadline);
  if (job.state !== "working") return compileSettle(job, {});
  if (checked.timedOut) {
    return compileSettle(job, { state: "failed", error: `Building and checking took longer than ${minutes} minutes and was stopped. A smaller app, or fewer dependencies, builds faster.` });
  }
  const verdict = lastJsonObject(checked.out);
  if (!verdict) {
    console.error(`[compile] ${job.id}: check-app gave no verdict (exit ${checked.code}): ${checked.err.split("\n").filter(Boolean).pop() || ""}`);
    return compileSettle(job, { state: "failed", error: "The check could not run on our side. Nothing was wrong with the code that we know of; try again." });
  }
  const { dir: _dir, ...said } = verdict;
  job.check = local(said);
  if (!verdict.ok) {
    return compileSettle(job, {
      state: "failed",
      error: `It did not pass check-app at the ${verdict.stage || "unknown"} stage. Fix what it says and send it again.`,
    });
  }

  // The component check-app built and judged. The engine copies it home
  // to the app's own target/ even when it compiled in the shared cache.
  job.stage = "done";
  job.line = "packing it";
  const release = join(app, "target", "wasm32-wasip1", "release");
  const crate = crateFileName(await readFile(cargoPath, "utf8"));
  let wasm = crate ? join(release, `${crate}.wasm`) : null;
  if (!wasm || !(await stat(wasm).catch(() => null))) {
    const built = (await readdir(release).catch(() => [])).filter((n) => n.endsWith(".wasm"));
    wasm = built.length === 1 ? join(release, built[0]) : null;
  }
  if (!wasm) {
    return compileSettle(job, { state: "failed", error: "It passed check-app, but the built app could not be found to pack. This one is on us; try again." });
  }
  const packed = await runCompileStep(job, ["pack", wasm, "--manifest", join(app, "manifest.toml"), "-o", job.output], deadline);
  if (job.state !== "working") return compileSettle(job, {});
  if (packed.timedOut || packed.code !== 0 || !(await stat(job.output).catch(() => null))) {
    console.error(`[compile] ${job.id}: pack failed (exit ${packed.code}): ${packed.err.split("\n").filter(Boolean).pop() || ""}`);
    return compileSettle(job, {
      state: "failed",
      error: packed.timedOut
        ? `Building and checking took longer than ${minutes} minutes and was stopped.`
        : "It passed check-app but could not be packed. This one is on us; try again.",
    });
  }

  // Unsigned: the hub signs it as the account it vouched for, when it
  // publishes it (signAsAccount, IC-983). This box holds no signing key and,
  // on this path, no person's session to ask for one with.
  const bytes = await readFile(job.output);
  const facts = manifestFacts(await readFile(join(app, "manifest.toml"), "utf8").catch(() => ""));
  return compileSettle(job, {
    state: "done",
    line: "built and checked",
    result: {
      id: job.id,
      name: name || facts.name || "Your app",
      size: prettySize(bytes.length),
      asks: facts.asks,
      shot: null,
      verdict: null,
      verdict_detail: null,
      signed: false,
      bytes,
    },
  });
}

/* The guide the connector hands a chat model before it writes an app: the
 * engine's own Krate Mode text (`krate krate-mode`: the API, the permission
 * catalog, the no_std rules, worked examples), then how to hand the source
 * to /compile (compile.js, connectorGuide). Computed once per engine
 * version and kept on the volume: it is the same text for everyone. */
const guides = new Map(); // engine version -> Promise<text|null>

async function engineOutput(args, timeoutMs = 60_000) {
  let proc;
  try {
    // A build user of its own for the one run, handed back when it closes.
    proc = await sandbox.spawnOnce(KRATE, args, { detached: GROUP });
  } catch (e) {
    return null;
  }
  return new Promise((resolve) => {
    let out = "";
    proc.stdout.on("data", (b) => { out += b.toString(); });
    proc.stderr.on("data", () => {});
    const killer = setTimeout(() => killTree(proc, "SIGKILL"), timeoutMs);
    // Answered once the build user is back in the pool (sandbox.js).
    proc.on("error", () => { clearTimeout(killer); proc.handedBack.then(() => resolve(null)); });
    proc.on("close", (code) => { clearTimeout(killer); proc.handedBack.then(() => resolve(code === 0 ? out : null)); });
  });
}

async function authoringGuide() {
  const version = ((await engineOutput(["--version"])) || "").trim();
  if (!version) return null;
  if (!guides.has(version)) {
    guides.set(version, (async () => {
      // The text's source is in the key: a guide kept from another source
      // (the authoring pack, before) is never served as this one.
      const file = join(STATE_DIR, "guides", `${createHash("sha256").update(`krate-mode\n${version}`).digest("hex").slice(0, 32)}.md`);
      const kept = await readFile(file, "utf8").catch(() => null);
      if (kept) return kept;
      const mode = await engineOutput(["krate-mode"]);
      if (!mode || !mode.trim()) return null;
      if (stateWritable) {
        await mkdir(dirname(file), { recursive: true }).catch(() => {});
        await writeFile(file, mode).catch(() => {});
      }
      return mode;
    })().then((text) => {
      if (!text) guides.delete(version); // not cached: try again next time
      return text;
    }));
  }
  const mode = await guides.get(version);
  if (!mode) return null;
  // The template names only the WIT packages this engine's SDK carries.
  if (!guideDeps.has(version)) {
    guideDeps.set(version, sdkPackages().then((list) => {
      if (!list) guideDeps.delete(version);
      return list;
    }));
  }
  return connectorGuide(mode, { crates: COMPILE_CRATES, present: await guideDeps.get(version) });
}

/* The WIT packages of this engine's SDK, laid down in a lease of its own. */
const guideDeps = new Map(); // engine version -> Promise<string[]|null>
async function sdkPackages() {
  const lease = await sandbox.lease().catch(() => null);
  if (!lease) return null;
  try {
    const sdk = await sdkRoot(lease);
    return sdk ? await readdir(join(sdk, "wit", "krate", "phase4", "deps")).catch(() => null) : null;
  } finally {
    await lease.release();
  }
}

/* `krate plan <request>`: the engine's own pre-build answer, as JSON text.
 * Bounded, because a model that never answers must not hold the request
 * open; and one answer at a time is plenty. */
/// The most one attachment may be, and the most one request may carry.
///
/// A browser sends bytes as base64, which is about a third larger than
/// the file, so the wire budget is set from the decoded size and the
/// body limit is raised to match.
const MAX_ATTACH_BYTES = 10 * 1024 * 1024;
const MAX_ATTACHMENTS = 6;

/* Write what the person attached into a directory the engine can read.
 *
 * A browser has no paths to send, so it sends names and bytes. They
 * become real files here, and `--attach <file>` points the engine at
 * them. Returns the paths written, in the order given.
 *
 * The name is NOT trusted: it arrives from a browser and is used to
 * build a path. Only the basename is kept, anything outside a safe set
 * of characters is replaced, and an empty result gets a generated name.
 * A `../..` in an attachment name must not be able to write outside the
 * directory this creates.
 */
async function writeAttachments(list, dir) {
  const items = Array.isArray(list) ? list.slice(0, MAX_ATTACHMENTS) : [];
  if (!items.length) return [];
  const into = join(dir, "attachments");
  await mkdir(into, { recursive: true });
  const written = [];
  for (const [index, item] of items.entries()) {
    if (!item || typeof item.bytes !== "string") continue;
    const bytes = Buffer.from(item.bytes, "base64");
    if (!bytes.length || bytes.length > MAX_ATTACH_BYTES) continue;
    const raw = String(item.name || "").split(/[\\/]/).pop() || "";
    const safe = raw.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^[.-]+/, "");
    const name = safe || `attachment-${index + 1}`;
    const path = join(into, name);
    await writeFile(path, bytes);
    written.push(path);
  }
  return written;
}

/* An uploaded project: relative paths and bytes, written under <dir>/project.
 *
 * Every path is checked segment by segment. `..`, an absolute path, an
 * empty segment and a segment the sanitiser would change are refused
 * outright rather than cleaned, because a cleaned path is a different file
 * than the one the person meant and the port would read the wrong tree.
 * Dotfiles and the directories no port reads are skipped. The bounds match
 * what the page sends. */
const MAX_PROJECT_FILES = 600;
const MAX_PROJECT_FILE_BYTES = 2 * 1024 * 1024;
const MAX_PROJECT_BYTES = 16 * 1024 * 1024;
const PROJECT_SEGMENT = /^[A-Za-z0-9][A-Za-z0-9._ -]{0,120}$/;
const PROJECT_SKIP_DIRS = new Set([".git", "node_modules", "target", "dist", "build", "__pycache__", ".venv", "venv"]);

function projectPathProblem(path) {
  if (typeof path !== "string" || !path || path.length > 400) return "a file has no usable path";
  if (path.startsWith("/") || /^[A-Za-z]:/.test(path) || path.includes("\\")) return `${path} is not a relative path`;
  for (const part of path.split("/")) {
    if (part === "." || part === ".." || part === "") return `${path} steps outside the project`;
    if (PROJECT_SKIP_DIRS.has(part)) continue;
    if (!PROJECT_SEGMENT.test(part)) return `${path} has a name a port cannot use`;
  }
  return null;
}

/* The folder's own name, made safe for a path. The engine names the port
 * after the folder it is handed ("Port `snake-game` to Krate"), so an
 * upload written under a generic "project" lost the name on the way in. */
function projectName(project) {
  return String((project && project.name) || "project").replace(/[^A-Za-z0-9._ -]+/g, " ").trim().slice(0, 80) || "project";
}

async function writeProject(project, dir) {
  const files = Array.isArray(project && project.files) ? project.files : [];
  if (!files.length) throw Object.assign(new Error("The project has no files."), { status: 400 });
  if (files.length > MAX_PROJECT_FILES) throw Object.assign(new Error(`That is more than ${MAX_PROJECT_FILES} files. Upload the app's source folder, not its build output.`), { status: 413 });
  const root = join(dir, projectName(project));
  await mkdir(root, { recursive: true });
  let total = 0;
  let written = 0;
  for (const item of files) {
    const path = item && item.path;
    const problem = projectPathProblem(path);
    if (problem) throw Object.assign(new Error(problem), { status: 400 });
    if (path.split("/").some((part) => PROJECT_SKIP_DIRS.has(part))) continue;
    const bytes = Buffer.from(String(item.bytes || ""), "base64");
    if (bytes.length > MAX_PROJECT_FILE_BYTES) continue;
    total += bytes.length;
    if (total > MAX_PROJECT_BYTES) throw Object.assign(new Error(`That is more than ${MAX_PROJECT_BYTES / 1024 / 1024} MB of files.`), { status: 413 });
    const target = join(root, ...path.split("/"));
    if (!target.startsWith(root + "/")) throw Object.assign(new Error(`${path} steps outside the project`), { status: 400 });
    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, bytes);
    written += 1;
  }
  if (!written) throw Object.assign(new Error("The project has no files a port can read."), { status: 400 });
  return root;
}

/* `krate port <dir> --format json`: the engine's read-only plan for an
 * uploaded project. No model, no allowance, bounded by time. */
function portPlan(root, lease) {
  return new Promise((resolve) => {
    const proc = lease.spawn(KRATE, ["port", "--format", "json", "--", root], { detached: GROUP });
    let out = "";
    let err = "";
    proc.stdout.on("data", (b) => { out += b.toString(); });
    proc.stderr.on("data", (b) => { err = (err + b.toString()).slice(-2000); });
    const killer = setTimeout(() => killTree(proc, "SIGKILL"), 60_000);
    proc.on("error", (e) => { clearTimeout(killer); resolve({ ok: false, message: `could not run the engine: ${e.message}` }); });
    proc.on("close", () => {
      clearTimeout(killer);
      // The engine prints the plan even when it is a refusal (exit 1 on
      // "unsupported"); only a run with no plan at all is an error.
      if (out.trim().startsWith("{")) return resolve({ ok: true, text: out });
      resolve({ ok: false, message: err.split("\n").filter(Boolean).pop() || "the engine could not read that project" });
    });
  });
}

async function planRequest(request, theirKey = null, attachments = [], lease) {
  // The plan reads what was attached too: `krate plan --attach` exists
  // precisely so the questions can be about the file rather than only the
  // sentence. Written to a temp dir that is removed once the plan answers.
  const holding = await lease.scratch("krate-plan-");
  let files = [];
  try {
    files = await writeAttachments(attachments, holding);
  } catch (e) { /* a plan without the file is better than no plan */ }
  await lease.handOver(holding);
  const attachArgs = files.flatMap((f) => ["--attach", f]);
  return new Promise((resolve) => {
    const finish = (value) => {
      rm(holding, { recursive: true, force: true }).catch(() => {});
      resolve(value);
    };
    let out = "";
    let err = "";
    const proc = lease.spawn(KRATE, ["plan", "--agent", AGENT, ...attachArgs, "--", request], { key: agentKey(theirKey), detached: GROUP });
    const killer = setTimeout(() => killTree(proc, "SIGKILL"), PLAN_TIMEOUT_MS);
    proc.stdout.on("data", (b) => { out += b.toString(); });
    proc.stderr.on("data", (b) => { err = (err + b.toString()).slice(-2000); });
    proc.on("error", (e) => { clearTimeout(killer); finish({ ok: false, message: `could not run the engine: ${e.message}` }); });
    proc.on("close", (code) => {
      clearTimeout(killer);
      const text = out.trim();
      // What the model call cost, from the engine's own line -- printed
      // whether or not the answer turned out to be a plan (K-862).
      const spend = spendFromLines(err.split("\n"));
      if (code !== 0 || !text) {
        return finish({ ok: false, spend, message: plainFailure(err || "the plan step failed") });
      }
      try { JSON.parse(text); } catch (e) {
        return finish({ ok: false, spend, message: "the plan step answered with something that is not a plan" });
      }
      finish({ ok: true, spend, text });
    });
  });
}

/* `krate icon <file> <args>` (IC-1017): show, remake, use or clear the
 * app's icon in place. Answers { ok, own, icon } or { ok: false, message }.
 * Nothing here can fail a build: a build whose icon cannot be read still
 * goes out, wearing the Krate document icon. */
async function iconRun(lease, file, args, key = null) {
  return new Promise((resolve) => {
    let out = "";
    let err = "";
    let proc;
    try {
      proc = lease.spawn(KRATE, ["icon", file, ...args], { key, detached: GROUP });
    } catch (e) {
      return resolve({ ok: false, message: `could not run the engine: ${e.message}` });
    }
    const killer = setTimeout(() => killTree(proc, "SIGKILL"), PLAN_TIMEOUT_MS);
    proc.stdout.on("data", (b) => { out += b.toString(); });
    proc.stderr.on("data", (b) => { err = (err + b.toString()).slice(-4000); });
    proc.on("error", (e) => { clearTimeout(killer); resolve({ ok: false, message: `could not run the engine: ${e.message}` }); });
    proc.on("close", (code) => {
      clearTimeout(killer);
      const spend = spendFromLines(err.split("\n"));
      if (code !== 0) return resolve({ ok: false, spend, message: plainFailure(err || "the icon could not be changed") });
      try {
        const answer = JSON.parse(out.trim().split("\n").pop());
        resolve({ ok: true, spend, own: Boolean(answer.own), icon: String(answer.icon || "") });
      } catch (e) {
        resolve({ ok: false, spend, message: "the icon step answered with something that is not an icon" });
      }
    });
  });
}

/* `krate shots` for one published app (IC-1015): its bytes from the hub,
 * held to their hash, and the store pictures it renders. */
async function storeShots(lease, hash) {
  const got = await fetch(`${HUB}/a/${hash}?dl=1`, { signal: AbortSignal.timeout(60000) });
  if (!got.ok) throw new Error(`the hub answered ${got.status} for the app`);
  const bytes = Buffer.from(await got.arrayBuffer());
  if (createHash("sha256").update(bytes).digest("hex") !== hash) throw new Error("the bytes are not the app asked for");
  const holding = await lease.scratch("krate-shots-");
  const file = join(holding, "app.krate");
  const out = join(holding, "shots");
  await writeFile(file, bytes);
  await lease.handOver(holding);
  const said = await new Promise((resolve) => {
    let text = "";
    let proc;
    try {
      proc = lease.spawn(KRATE, ["shots", file, "--out", out, "--json"], { detached: GROUP });
    } catch (e) {
      return resolve({ error: `could not run the engine: ${e.message}` });
    }
    const killer = setTimeout(() => killTree(proc, "SIGKILL"), 120000);
    proc.stdout.on("data", (b) => { text += b.toString(); });
    proc.on("error", (e) => { clearTimeout(killer); resolve({ error: e.message }); });
    proc.on("close", () => {
      clearTimeout(killer);
      try {
        resolve(JSON.parse(text.trim().split("\n").pop()));
      } catch (_) {
        resolve({ error: "the engine drew no pictures" });
      }
    });
  });
  const shots = [];
  for (const s of (said && said.shots) || []) {
    const png = await readFile(s.path).catch(() => null);
    if (png) shots.push({ kind: s.kind, w: s.w, h: s.h, png: png.toString("base64") });
  }
  await rm(holding, { recursive: true, force: true }).catch(() => {});
  return shots.length ? { shots } : { error: (said && said.error) || "the app drew nothing headless", shots: [] };
}

/* Run the finished app once, headless, and keep the frame. A build with no
 * picture is still a build -- the app is the product -- so a failure here
 * is swallowed rather than allowed to fail the job. */
async function takeShot(bundle, shotPath, lease) {
  return new Promise((resolve) => {
    // --auto-grant, NOT --consent. `--consent` opens a native permission
    // window on macOS and falls back to a TERMINAL PROMPT everywhere else --
    // so on the Linux build box any app that asked for a capability (a
    // checklist asking to save its items is enough) stopped dead waiting for
    // an answer from a terminal that does not exist, and exited 5. The
    // failure was invisible: this function swallows errors by design, so the
    // app still shipped, just with no picture, and nothing said why.
    //
    // Granting everything is right here and only here: this is Krate running
    // an app it just built itself, for one headless second, to photograph it.
    // Nobody is being asked to trust anything -- the consent that matters
    // happens on the person's own machine when they open the file.
    // Photographing runs the app the model just wrote, so it gets no key
    // at all: not Krate's, not the person's, not the service's secret. The
    // sandbox already keeps a guest from reading them; there is no reason
    // to hand the process them in the first place.
    const proc = lease.spawn(KRATE, ["run", bundle, "--shoot", shotPath, "--auto-grant"], {
      extra: { KRATE_SHOOT_AFTER_MS: "1200" },
    });
    // Why a picture failed, kept for the log.
    //
    // This function resolves null for every failure -- a crash, a timeout,
    // a missing audio device, an app that drew nothing -- and said nothing
    // about which. So "no preview for this one" was not diagnosable from
    // the outside at all: the only way to learn why was to reproduce the
    // build by hand. The engine's own output is the answer, and it was
    // being thrown away.
    let tail = "";
    const keep = (b) => { tail = (tail + b.toString()).slice(-800); };
    proc.stdout?.on("data", keep);
    proc.stderr?.on("data", keep);
    let killed = false;
    const give = setTimeout(() => {
      killed = true;
      try { proc.kill("SIGKILL"); } catch (e) {}
    }, 45000);
    const giveUp = (why) => {
      console.warn(`[shot] no picture: ${why}${tail ? `\n[shot] engine said: ${tail.trim()}` : ""}`);
      resolve(null);
    };
    proc.on("close", async (code) => {
      clearTimeout(give);
      try {
        const png = await readFile(shotPath);
        resolve(`data:image/png;base64,${png.toString("base64")}`);
      } catch (e) {
        giveUp(killed ? "the app was still running after 45s" : `exit ${code}, and no file was written`);
      }
    });
    proc.on("error", (err) => {
      clearTimeout(give);
      giveUp(`could not run the engine: ${err.message}`);
    });
  });
}

/* ---- the funded case (IC-001) --------------------------------------------
 * Every build lives inside a case on the hub's ledger. Opening one consumes
 * nothing; only an attempt that produced a file does. So a build that dies
 * on our side -- the provider, this machine, the engine -- is recorded as
 * exactly that and costs the person nothing, where the old counter bumped
 * the same number for every outcome it managed to reach.
 *
 * Every call is fire-and-forget past the open: a hub outage must not turn
 * into a failed build, and the ledger self-heals -- planCount mirrors and
 * migration mints -- when the hub is back.
 */
async function caseOpen(token, device, request, edit = false) {
  try {
    const res = await fetch(`${HUB}/case/open`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
      body: JSON.stringify({ device: device || "", request, edit }),
    });
    // A wall (the free tries or the free spending used up) is an answer for
    // the person, not "no ledger": it stops the build and is shown as is.
    if (res.status === 402 || res.status === 429) {
      const body = await res.json().catch(() => ({}));
      if (body && body.wall) {
        const err = new Error(body.message || "The free building is used up.");
        err.status = res.status;
        err.wall = body;
        throw err;
      }
    }
    if (!res.ok) return null;
    const body = await res.json();
    return body.id || null;
  } catch (e) {
    if (e && e.wall) throw e;
    return null;
  }
}

/* May this person change their app?
 *
 * Asked BEFORE a change starts, because `caseOpen` cannot answer it: a
 * refused case returns null there, and a null caseId means "no ledger",
 * which starts the build anyway. So the wall is read here, where a 402
 * can still stop the work and be shown.
 *
 * Shaped like `allowedToBuild`'s answer so the route handles both the same
 * way. The hub owns the decision; a browser-side count is a count anyone
 * can edit, and this one costs us money to be wrong about.
 */
async function allowedToRevise(token, device, change, edit = true) {
  if (process.env.KRATE_BUILDER_DEV === "1") return { ok: true, caseId: null };
  let res;
  try {
    res = await fetch(`${HUB}/case/open`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
      body: JSON.stringify({ device: device || "", request: change || "", edit }),
    });
  } catch (e) {
    // The hub is unreachable. A change is cheap next to telling somebody
    // their work is blocked because our ledger had a bad minute, so this
    // fails open -- exactly as an unreachable `caseOpen` always has.
    return { ok: true, caseId: null };
  }
  if (res.ok) {
    const body = await res.json().catch(() => ({}));
    return { ok: true, caseId: (body && body.id) || null };
  }
  // 402 is the wall, 409 is "there is no app to change yet". Both are
  // answers with a sentence written for the person, and both must stop the
  // build -- which is why this is asked here and not inside `caseOpen`,
  // where a refusal is indistinguishable from "no ledger, carry on".
  if (res.status === 402 || res.status === 409) {
    const body = await res.json().catch(() => ({}));
    return {
      ok: false,
      wall: true,
      download: res.status === 402,
      message: body.message || "That was your free change.",
    };
  }
  return { ok: true, caseId: null };
}

async function caseAttempt(token, device, caseId, outcome, note) {
  if (!caseId) return;
  // Fire-and-forget on the NETWORK, loud about a REFUSAL.
  //
  // This swallowed everything, and that hid a real bug for as long as it
  // existed: the builder sent "off-request" where the hub's vocabulary
  // says "not-as-asked", the hub answered 400, and nothing anywhere said
  // so. The case stayed open for ever with no attempts on it.
  //
  // A network failure still must not break a build -- the person's app
  // matters more than the ledger entry. But a 4xx is us disagreeing with
  // ourselves about our own wire format, and that belongs in the log where
  // somebody will see it.
  const res = await fetch(`${HUB}/case/attempt`, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
    body: JSON.stringify({ device: device || "", id: caseId, outcome, note }),
  }).catch(() => null);
  if (res && !res.ok) {
    const why = await res.text().catch(() => "");
    console.error(
      `[case] the hub refused outcome ${JSON.stringify(outcome)} for ${caseId}: ` +
        `${res.status} ${why.slice(0, 200)}`,
    );
  }
}

async function cleanup(job, opts = {}) {
  // The bytes are already in memory by now; the directory is scratch, and
  // the build user goes back to the pool with its home emptied (K-1297).
  await releaseJob(job);
  try { await rm(job.dir, { recursive: true, force: true }); } catch (e) {}
  if (job.sourceDir && /krate-(revise|port)-/.test(job.sourceDir)) {
    try { await rm(job.sourceDir, { recursive: true, force: true }); } catch (e) {}
  }
  if (!opts.keepFile) job.result = null;
}

// The line that says WHY a build failed, for the case record. The last line
// is almost always the engine's wrapper ("error: author command failed"),
// which is all eight AI failures in the case records said (K-1500), so the
// cause was lost. The most specific error line before the wrapper wins.
function failureReason(tail) {
  const lines = tail.split("\n").map((l) => l.trim()).filter(Boolean);
  const wrapper = /^error: (the port )?author command failed:?$/i;
  for (let i = lines.length - 1; i >= 0; i--) {
    if (/^(error|Error):/.test(lines[i]) && !wrapper.test(lines[i])) return lines[i].slice(0, 300);
  }
  return (lines.pop() || "").slice(0, 300);
}

/* A line of the engine's a person can read: a sentence that starts in lower
 * case, under 90 characters, not a "==>" stage marker. */
function personLine(line) {
  return /^[a-z]/.test(line) && line.length < 90 && !line.startsWith("==>");
}

/* What never reaches a person's page from the engine's output (K-1535): what
 * plainFailure turns into "on our side" (keys, sign-in, the AI vendor, its
 * limits and outages), what the engine prices a run at, any path on this
 * machine and anything shaped like a key. It stays in the kept log for us. */
const OURS_LINE = /api[ _-]?key|oauth|token|secret|password|bearer|credential|credit balance|billing|payment|rate limit|quota|could not reach|returned [45]\d\d|overloaded|unauthor|not signed in|session expired|usage counts|anthropic|openai|krate-spend|builder|sandbox|uid \d|\bpid\b/i;
const PATH_LINE = /(^|[\s"'(=:,])(\/|~[\/\\]|[A-Za-z]:\\|\.\.?\/)[^\s]/;
const KEYISH_LINE = /\b(sk|pk|rk|ghp|gho|ghs|xox[abp])[-_][A-Za-z0-9_-]{6,}|[A-Za-z0-9+\/_=-]{32,}/;

/* One raw line of engine output as a page would show it: colour codes and
 * carriage-return redraws taken out, then trimmed. */
function cleanLine(raw) {
  return String(raw || "").replace(/\x1b\[[0-9;?]*[ -\/]*[@-~]/g, "").split("\r").pop().trim();
}

/* Whether a cleaned line may be shown to the person: job.line while a build
 * runs and the failed tail after. One rule for both, so the line the tab
 * appends to its build log cannot show what the Details tail leaves out
 * ("krate-spend: {...}", "could not reach the AI: ..." did, live). */
function shownLine(line) {
  return personLine(line) && !OURS_LINE.test(line) && !PATH_LINE.test(line) && !KEYISH_LINE.test(line);
}

/* A failed build's last lines for the person's Details (K-1535): the lines
 * that pass shownLine, newest last. */
const FAIL_TAIL_LINES = 12;
function failedLines(log, max = FAIL_TAIL_LINES) {
  const out = [];
  for (const raw of String(log || "").split("\n")) {
    const line = cleanLine(raw);
    if (!shownLine(line)) continue;
    if (out[out.length - 1] !== line) out.push(line);
  }
  return out.slice(-max);
}

/* The engine's failures are for us; the person gets a sentence. The tail
 * is kept on the job for a report, never shown raw on a page. */
function plainFailure(tail) {
  // Everything on OUR side of the line reads the same to a person: it did
  // not work, it was not their fault, and trying again is reasonable. An
  // expired OAuth token is our problem, and it must never appear on a page
  // where a stranger is deciding whether this product is real.
  //
  // Matched against what the ENGINE actually emits (crates/cli/src/
  // api_author.rs), not against what a vendor error might plausibly look
  // like. Only the 429 branch used to match, so on the day the key goes on
  // a rejected key, an exhausted credit balance, a retired model or an
  // Anthropic outage would all have read to a stranger as "this product
  // does not work" -- when every one of them is ours to fix.
  //
  //   "<vendor> rejected the API key. Check it in Settings..."   (401/403)
  //   "<vendor> is rate limiting this key right now."            (429)
  //   "<vendor> does not serve the model `x` (it may have been retired)."
  //   "<vendor> returned 529: ..."   overloaded, and 500s generally
  //   "<vendor> returned 400: ... credit balance is too low ..."
  //   "could not reach <vendor>: ..."                            (network)
  //
  // The key-and-billing wording is deliberately separate from the
  // try-again-in-a-minute wording: telling somebody to retry in a minute
  // when our key is dead sends them round a loop that cannot end.
  if (
    /rejected the api key|credit balance|does not serve the model|billing|payment/i.test(tail)
  ) {
    // Nothing alerts anyone when this happens, so it does not say "we have
    // been told" (K-911).
    return "Making apps here is having a problem on our side. It is not something you did. Trying again in a few minutes usually works.";
  }
  if (
    /oauth|session expired|not signed in|no api key|unauthor|rate limit|quota|could not write the app|could not reach|returned 4\d\d|returned 5\d\d|overloaded|no reply|usage counts/i.test(
      tail,
    )
  ) {
    return "Our AI could not be reached just now. This one is on us -- try again in a minute.";
  }
  // The model tried and did not get there. Not a refusal, not an outage,
  // and not the person's fault either -- it is worth its own sentence
  // rather than the catch-all, because the useful next move is different:
  // a smaller ask, not a retry of the same one.
  if (/stopped before the app passed|did not pass check-app within/i.test(tail)) {
    return "That one did not come together in the time we allow. A smaller first version usually does -- you can add to it afterwards.";
  }
  // The spend ceiling stopped a build that was not converging. Not a fault
  // and not a refusal: the request was simply bigger than one build can
  // carry, and the useful next move is a smaller one. Said without mentioning
  // money, because the ceiling is ours and a person asking for an app should
  // not have to think about our bill.
  if (/more work than we allow|ceiling/i.test(tail)) {
    return "That one grew bigger than a single build can carry. Try asking for the smaller version first -- you can add to it in Studio.";
  }
  // The permission wall refusing a request is a different thing entirely:
  // the person asked for something Krate will not do, and saying so is the
  // wall working rather than a failure.
  // "cannot build that" is the engine's actual wording; matching only
  // "cannot do" meant a real refusal fell through to the generic sentence,
  // so the one failure that HAS an actionable next step was the one that
  // did not offer it.
  // Ordered AFTER the vendor cases on purpose. "will not" alone matched
  // any API body containing those two words, so an Anthropic outage could
  // be reported to a stranger as "you asked for something Krate cannot
  // do" -- blaming the person for our failure, which is the one thing this
  // function exists to prevent. The vendor branches now claim those
  // strings first, and the wording here is narrowed to what the wall and
  // the engine actually say.
  if (/refus|cannot build|krate cannot|not something krate can/i.test(tail)) {
    return "That asks for something Krate cannot do yet. Try describing it another way.";
  }
  if (/timed out|timeout/i.test(tail)) {
    return "That took longer than we allow. Try a smaller first version.";
  }
  return "That one didn't come together. Your words are still here.";
}

/// The app's name as Studio's plan agreed it, carried in the request as
/// `(The app is called "Cycle Log".)`; "" when there is none. Same file-name
/// rules as prettyName: no characters Windows refuses, at most 40 long.
function agreedName(request) {
  const m = /\(The app is called "([^"\n]{1,80})"\.\)/.exec(String(request));
  if (!m) return "";
  return m[1].replace(/[\\/*<>|:?"]+/g, " ").replace(/\s+/g, " ").trim().slice(0, 40).trim();
}

function prettyName(request) {
  // The first clause only ("a small toolbox: generate UUIDs, ..." is a
  // toolbox), no characters a file name cannot hold on Windows, and at most
  // four words -- the card title and the download's name come from this.
  const clause = String(request).trim().split(/[:;,.!?()\[\]{}"\n]/)[0];
  const bare = clause.replace(/[\\/*<>|]+/g, " ").trim()
    .replace(/^((a|an|the|me|my|make|build|create)\s+)+/i, "");
  const words = bare.split(/\s+/).filter(Boolean).slice(0, 4);
  // Cutting at four words can end on a joining word ("Pomodoro timer with
  // a"), which reads as a name somebody forgot to finish.
  while (words.length > 1 && /^(a|an|the|and|or|with|for|of|to|in|on|at|by|from|that|which|so)$/i.test(words[words.length - 1])) {
    words.pop();
  }
  const clean = words.join(" ");
  return clean ? clean[0].toUpperCase() + clean.slice(1) : "Your app";
}

function prettySize(bytes) {
  return bytes < 1024 * 1024
    ? `${Math.round(bytes / 1024)} KB`
    : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/* ---- the doors ----------------------------------------------------------- */

const server = createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host}`);
  // Only the builder's own doors are activity. Fly's health check asks
  // /health every 30 seconds and scanners ask for anything, and while every
  // request reset this clock the machine never once stopped: billed around
  // the clock for nobody (2026-11-09).
  if (DOORS.test(url.pathname)) lastActivity = Date.now();
  const token = (req.headers.authorization || "").replace(/^Bearer\s+/i, "").trim();

  // The page and the service are on different origins by design: the
  // service is a box we run, the page is on the CDN.
  res.setHeader("access-control-allow-origin", process.env.KRATE_ORIGIN || "*");
  res.setHeader("access-control-allow-headers", "authorization, content-type");
  res.setHeader("access-control-allow-methods", "GET, POST, OPTIONS");
  if (req.method === "OPTIONS") return send(res, 204, "");

  try {
    // A box that makes apps, not a website: Search Console listed
    // build.krate.tech/ as a page it could not index (2026-11-23).
    if (req.method === "GET" && url.pathname === "/robots.txt") {
      res.setHeader("content-type", "text/plain; charset=utf-8");
      return send(res, 200, "User-agent: *\nDisallow: /\n");
    }
    // HEAD too: uptime checks ask with HEAD, and 404 read as "down" (K-911).
    if ((req.method === "GET" || req.method === "HEAD") && url.pathname === "/health") {
      // `authoring` is the answer to "is this box switched on", which is
      // otherwise only discoverable by starting a build. It reports whether
      // a key is present, never anything about the key itself.
      return json(res, 200, {
        ok: true,
        building: activeByAccount.size,
        authoring: authoringOff() ? "off" : "on",
        agent: AGENT,
        gifts: await gifts.canGift(),
        // Whether builds run as their own user (K-1293). "none" in
        // production means every build door below answers 503.
        isolation: sandbox.isolated ? "build-user" : "none",
        // Build users, one per running job (K-1297): how many, how many
        // free. Null where nothing switches (a laptop): no pool there.
        slots: Number.isFinite(sandbox.size) ? { size: sandbox.size, free: sandbox.free() } : null,
      });
    }

    // A door that would start a build-time child, on a production box with
    // no build user to hand it to: refused before anything is counted or
    // spawned, rather than run as this service (K-1293).
    const refused = sandbox.refusal();
    if (refused && startsBuildChildren(req.method, url.pathname)) {
      if (url.pathname === "/compile" || url.pathname === "/guide") return json(res, 503, { error: refused });
      return send(res, 503, refused);
    }

    // The hub asks for a big upload to be judged (IC-945). Answered at once;
    // the verdict goes back to the hub when the judging is done.
    if (req.method === "POST" && url.pathname === "/judge") {
      if (!fromHub(req)) return send(res, 404, "not found");
      const body = await readBody(req);
      if (!judge.accept(body)) return send(res, 400, "not a judging job");
      return json(res, 202, { accepted: true });
    }

    // The hub's desk fills in phone pictures for apps published before
    // there were any (IC-1015): `krate shots` on the app's own bytes,
    // fetched from the hub by hash and checked against it, run as a build
    // user like any app this machine runs. Answers the PNGs as base64.
    if (req.method === "POST" && url.pathname === "/shots") {
      if (!fromHub(req)) return send(res, 404, "not found");
      const body = await readBody(req);
      const hash = String(body.hash || "");
      if (!/^[0-9a-f]{64}$/.test(hash)) return send(res, 400, "say which app, by its hash");
      const lease = await sandbox.lease();
      if (!lease) return send(res, 503, BUSY);
      try {
        return json(res, 200, await storeShots(lease, hash));
      } catch (e) {
        return json(res, 502, { error: String((e && e.message) || e).slice(0, 300) });
      } finally {
        await lease.release();
      }
    }

    if (req.method === "POST" && url.pathname === "/build") {
      const body = await readBody(req);
      const request = String(body.request || "").trim();
      const device = String(body.device || "").trim();
      if (!request) return send(res, 400, "Say what to make.");
      if (request.length > 2000) return send(res, 400, "That is longer than we can work from.");

      // Before the wall, and before any process: a box with no key of OUR
      // own cannot make anything, and saying so costs nothing. Sent as the
      // same shape the wall uses, so the page already knows how to offer
      // the download instead of showing a bare failure. Somebody who
      // brought their own key is not asking us to spend anything, so this
      // is not their wall -- `allowedToBuild` checks that for real and
      // lets them straight through.
      const off = authoringOff();
      if (off && !(API_AGENTS[AGENT] && (await ownKey(token, AGENT)))) {
        return json(res, 503, { wall: true, download: true, message: off });
      }

      const shape = String(body.shape || "").trim();
      const allowed = await allowedToBuild(token, device);
      if (!allowed.ok) {
        // JSON for a wall, plain text for everything else.
        //
        // The browser needs the `download` flag, not just a sentence: it
        // decides whether the card offers "Download Studio" or a plain
        // failure, and a message alone cannot carry that. Text stays for
        // real errors, which have nothing structured to say.
        if (allowed.wall) {
          return json(res, 402, {
            wall: true,
            download: Boolean(allowed.download),
            message: allowed.message,
          });
        }
        // Our side could not reach the hub: not a sign-in problem, so not
        // a 401 (which a client reads as "sign in again") (K-888).
        if (allowed.upstream) return send(res, 502, allowed.message);
        return send(res, 401, allowed.message);
      }

      if (!claimBuildSlot(allowed.account)) {
        return send(res, 429, "One app is already being made. It will be a few minutes.");
      }
      const lease = await leaseFor(allowed.account);
      if (!lease) return send(res, 503, BUSY);
      let job;
      try {
        job = await startBuild({
          request, token, account: allowed.account, device, shape,
          attachments: body.attachments, byok: Boolean(allowed.byok), lease,
          // "Make an icon for new apps" turned off in the person's Studio.
          noIcon: body.icon === false,
        });
      } catch (err) {
        // The slot is ours until a job owns it; a start that threw must
        // not lock the account out of building, nor keep its build user.
        activeByAccount.delete(allowed.account);
        await lease.release();
        // The hub's wall, in the same JSON shape as the one-app wall, so
        // Studio shows its sentence and the ways on.
        if (err && err.wall) return json(res, err.status, { wall: true, ...err.wall, message: err.message });
        if (err && err.status) return send(res, err.status, err.message);
        throw err;
      }
      return json(res, 200, { id: job.id });
    }

    // What it would take to port an uploaded project: the engine's read-only
    // scan, as its own JSON. Nothing is built, nothing is counted.
    if (req.method === "POST" && url.pathname === "/port/plan") {
      const body = await readBody(req);
      const account = await resolveAccount(token);
      if (!account) return send(res, 401, "Sign in first.");
      const lease = await sandbox.lease();
      if (!lease) return send(res, 503, BUSY);
      // The build user is handed back before the answer goes out.
      let answer;
      try {
        const dir = await lease.scratch("krate-port-plan-");
        const root = await writeProject(body.project, dir);
        await lease.handOver(dir);
        answer = await portPlan(root, lease);
      } catch (err) {
        await lease.release();
        if (err && err.status) return send(res, err.status, err.message);
        throw err;
      }
      await lease.release();
      await audit({ action: "port-plan", account, ok: answer.ok });
      if (!answer.ok) return send(res, 502, answer.message);
      res.statusCode = 200;
      res.setHeader("content-type", "application/json");
      return res.end(answer.text);
    }

    // Compile source somebody else wrote (IC-989 phase 2): the hub's
    // connector sends what a chat model wrote; this checks and packs it
    // with no model at all. The hub asks with its secret and vouches for
    // the account (`x-krate-account: hub:<owner>`): the person signed in to
    // the hub, not here, and the hub signs the finished file as them when it
    // publishes it. Every refusal is JSON { error }, so the connector can
    // hand the words straight back to the model.
    if (req.method === "POST" && url.pathname === "/compile") {
      if (!fromHub(req)) return json(res, 403, { error: "Only Krate's hub may ask for a compile." });
      const account = hubAccount(req);
      if (!account) return json(res, 400, { error: "The hub names the account a compile is for (x-krate-account: hub:<owner>)." });
      let body;
      try {
        body = await readBody(req);
      } catch (err) {
        return json(res, err.status || 400, { error: err.message || "That could not be read." });
      }
      // Everything about the upload is judged before anything is written,
      // spawned or counted.
      const checked = checkCompileSource(body.files, { crates: COMPILE_CRATES });
      if (!checked.ok) {
        await audit({ action: "compile-refused", account, why: checked.error.slice(0, 200) });
        return json(res, checked.status, { error: checked.error });
      }
      if (compilesRunning >= COMPILE_CONCURRENT) {
        return json(res, 429, { error: "The build machine is busy with other apps. Try again in a minute." });
      }
      if (!claimBuildSlot(account)) {
        return json(res, 429, { error: "One app is already being built for this account. Wait for it to finish, then send this again." });
      }
      // A build user before anything is counted: a busy box uses up nothing.
      const lease = await leaseFor(account);
      if (!lease) return json(res, 503, { error: BUSY });
      const room = compileAllowance(account);
      if (!room.ok) {
        activeByAccount.delete(account);
        await lease.release();
        await audit({ action: "compile-refused", account, why: "limit" });
        return json(res, 429, { error: room.message });
      }
      compilesRunning += 1;
      await saveCompiles();
      let job;
      try {
        job = await startCompile({
          account,
          name: String(body.name || "").trim().replace(/[\u0000-\u001f]+/g, " ").slice(0, 80),
          files: checked.files,
          lease,
        });
      } catch (err) {
        compilesRunning = Math.max(0, compilesRunning - 1);
        activeByAccount.delete(account);
        await lease.release();
        throw err;
      }
      return json(res, 202, { id: job.id });
    }

    // The words a chat model reads before it writes an app for /compile.
    // The same text for everyone, so the hub's secret is all it takes.
    if (req.method === "GET" && url.pathname === "/guide") {
      if (!fromHub(req)) return json(res, 403, { error: "Only Krate's hub may ask for the guide." });
      const text = await authoringGuide();
      if (!text) return json(res, 502, { error: "The guide could not be made just now. Try again in a minute." });
      res.setHeader("content-type", "text/markdown; charset=utf-8");
      return send(res, 200, text);
    }

    // Port an uploaded project: the same wall, slot and ledger as a build.
    if (req.method === "POST" && url.pathname === "/port") {
      const body = await readBody(req);
      const device = String(body.device || "").trim();
      const name = projectName(body.project);
      const request = `Port ${name}`;
      const off = authoringOff();
      if (off && !(API_AGENTS[AGENT] && (await ownKey(token, AGENT)))) {
        return json(res, 503, { wall: true, download: true, message: off });
      }
      const allowed = await allowedToBuild(token, device);
      if (!allowed.ok) {
        if (allowed.wall) return json(res, 402, { wall: true, download: Boolean(allowed.download), message: allowed.message });
        if (allowed.upstream) return send(res, 502, allowed.message);
        return send(res, 401, allowed.message);
      }
      if (!claimBuildSlot(allowed.account)) {
        return send(res, 429, "One app is already being made. It will be a few minutes.");
      }
      const lease = await leaseFor(allowed.account);
      if (!lease) return send(res, 503, BUSY);
      let job;
      try {
        // The project is written before the job starts, so a bad upload
        // is refused with a reason and never claims a case.
        const holding = await lease.scratch("krate-port-");
        const root = await writeProject(body.project, holding);
        await lease.handOver(holding);
        job = await startBuild({
          request, token, account: allowed.account, device, byok: Boolean(allowed.byok),
          port: { source: root, work: join(holding, "work"), name }, lease,
        });
        job.sourceDir = holding;
      } catch (err) {
        activeByAccount.delete(allowed.account);
        // Its home, the upload in it, is emptied with it.
        await lease.release();
        // The hub's wall, in the same JSON shape as the one-app wall, so
        // Studio shows its sentence and the ways on.
        if (err && err.wall) return json(res, err.status, { wall: true, ...err.wall, message: err.message });
        if (err && err.status) return send(res, err.status, err.message);
        throw err;
      }
      return json(res, 200, { id: job.id });
    }

    // The conversation before the build: the engine's `plan` step, which
    // answers with up to three questions or a one-paragraph plan and never
    // builds anything. It costs the model one short answer and consumes no
    // allowance: asking is not making.
    if (req.method === "POST" && url.pathname === "/plan") {
      const body = await readBody(req);
      const request = String(body.request || "").trim();
      if (!request) return send(res, 400, "Say what to make.");
      if (request.length > 2000) return send(res, 400, "That is longer than we can work from.");
      const account = await resolveAccount(token);
      if (!account) return send(res, 401, "Sign in first.");
      const theirs = API_AGENTS[AGENT] ? await ownKey(token, AGENT) : null;
      const off = authoringOff();
      if (off && !theirs) return json(res, 503, { wall: true, download: true, message: off });
      // Somebody on their own key is spending their own money, so the
      // ceiling is ours to apply only when the bill is ours.
      if (!theirs) {
        // The day's ceiling first, so a refusal does not also use up one
        // of the person's plans for the hour.
        if (!planBudgetLeft()) {
          await audit({ action: "plan-refused", account, why: "day budget" });
          return send(
            res,
            429,
            "Planning is resting for today. Start building what you have -- the build asks for anything it needs.",
          );
        }
        const room = planAllowance(account);
        if (!room.ok) {
          return send(
            res,
            429,
            `That is a lot of planning in one hour. Try again in ${room.minutes} ` +
            `minute${room.minutes === 1 ? "" : "s"}, or start building what you have.`,
          );
        }
        // Written before the model is called, so a machine that stops
        // mid-plan still remembers the plan was asked for.
        await savePlans();
      }
      const lease = await sandbox.lease();
      if (!lease) return send(res, 503, BUSY);
      let answer;
      try {
        answer = await planRequest(request, theirs, body.attachments, lease);
      } finally {
        await lease.release();
      }
      // What it cost, and whose money (K-862). A plan answered without a
      // price line is charged the high guess on our key, never zero.
      const usd = answer.spend ? answer.spend.usd : (answer.ok && !theirs ? PLAN_UNPRICED_USD : 0);
      if (!theirs && usd > 0) {
        rollPlanDay();
        planSpend.usd += usd;
        await savePlans();
      }
      await audit({
        action: "plan",
        account,
        ok: answer.ok,
        usd,
        priced: Boolean(answer.spend),
        paid_by: theirs ? "own" : "krate",
      });
      if (!answer.ok) return send(res, 502, answer.message);
      res.statusCode = 200;
      res.setHeader("content-type", "application/json");
      return res.end(answer.text);
    }

    // The app's icon (IC-1017): "make another" (one small request to the
    // same AI), the person's own picture (a square PNG the page cropped),
    // or none. The file changes in place and is signed again as the
    // account; nothing is rebuilt.
    if (req.method === "POST" && url.pathname.endsWith("/icon") && url.pathname.startsWith("/build/")) {
      const id = url.pathname.split("/")[2];
      const body = await readBody(req);
      const account = await resolveAccount(token);
      if (!account) return send(res, 401, "Sign in first.");
      const job = jobs.get(id);
      if (!job || job.account !== account) {
        if (job) await audit({ action: "denied", account, job: id });
        return send(res, 404, "no such build");
      }
      if (job.state !== "done" || !job.result) return send(res, 409, "Make the app first.");
      const bytes = await resultBytes(job);
      if (!bytes) return send(res, 404, "not ready");
      const remake = body.remake === true;
      const picture = typeof body.picture === "string" ? body.picture : "";
      if (!remake && !picture && body.clear !== true) return send(res, 400, "Say which icon.");
      let theirs = null;
      if (remake) {
        theirs = API_AGENTS[AGENT] ? await ownKey(token, AGENT) : null;
        const off = authoringOff();
        if (off && !theirs) return json(res, 503, { wall: true, download: true, message: off });
        // A new drawing is one small call; it shares the planning ceiling.
        if (!theirs) {
          if (!planBudgetLeft()) return send(res, 429, "Drawing is resting for today. Keep this icon, or use your own picture.");
          const room = planAllowance(account);
          if (!room.ok) return send(res, 429, `That is a lot of icons in one hour. Try again in ${room.minutes} minute${room.minutes === 1 ? "" : "s"}, or use your own picture.`);
          await savePlans();
        }
      }
      let png = null;
      if (picture) {
        const m = /^data:image\/png;base64,([A-Za-z0-9+/=]+)$/.exec(picture);
        if (!m) return send(res, 400, "Pick a PNG, JPG or SVG picture.");
        png = Buffer.from(m[1], "base64");
        if (png.length > 4 * 1024 * 1024) return send(res, 413, "That picture is too big.");
      }
      const lease = await sandbox.lease();
      if (!lease) return send(res, 503, BUSY);
      let answer;
      try {
        const holding = await lease.scratch("krate-icon-");
        const file = join(holding, "app.krate");
        await writeFile(file, bytes);
        const args = remake ? ["--remake", "--agent", AGENT] : picture ? ["--use", join(holding, "picture.png")] : ["--clear"];
        if (png) await writeFile(join(holding, "picture.png"), png);
        await lease.handOver(holding);
        answer = await iconRun(lease, file, args, remake ? agentKey(theirs) : null);
        if (answer.ok) {
          // The old signature no longer covers the new icon: the hub signs
          // it again as the account, as it did when it was made.
          const changed = await readFile(file);
          const signed = await signedAsTheAccount(token, changed);
          job.result.bytes = signed || changed;
          job.result.size = prettySize(job.result.bytes.length);
          job.result.icon = answer.icon;
          job.result.icon_own = answer.own;
          await persistResultBytes(job);
          await persistJob(job);
        }
        await rm(holding, { recursive: true, force: true }).catch(() => {});
      } finally {
        await lease.release();
      }
      const usd = answer.spend ? answer.spend.usd : 0;
      if (remake && !theirs && usd > 0) {
        rollPlanDay();
        planSpend.usd += usd;
        await savePlans();
      }
      await audit({ action: "icon", account, job: id, how: remake ? "remake" : picture ? "own" : "clear", ok: answer.ok, usd, paid_by: theirs ? "own" : "krate" });
      if (!answer.ok) return send(res, 502, answer.message);
      return json(res, 200, { own: answer.own, icon: answer.icon, size: job.result.size });
    }

    if (req.method === "POST" && url.pathname.endsWith("/revise") && url.pathname.startsWith("/build/")) {
      const id = url.pathname.split("/")[2];
      const body = await readBody(req);
      const change = String(body.change || "").trim();
      const device = String(body.device || "").trim();
      if (!change) return send(res, 400, "Say what to change.");
      if (change.length > 2000) return send(res, 400, "That is longer than we can work from.");
      const account = await resolveAccount(token);
      if (!account) return send(res, 401, "Sign in first.");
      const off = authoringOff();
      if (off && !(API_AGENTS[AGENT] && (await ownKey(token, AGENT)))) {
        return json(res, 503, { wall: true, download: true, message: off });
      }
      const job = jobs.get(id);
      if (!job || job.account !== account) {
        if (job) await audit({ action: "denied", account, job: id });
        return send(res, 404, "no such build");
      }
      if (job.state === "expired") return send(res, 404, job.error);
      // A compiled app was written by the person's own AI, and this door
      // runs ours: changing it here would spend the allowance /compile
      // promises never to touch. The change goes back through their AI.
      if (job.kind === "compile") return send(res, 409, "This app was written by your own AI. Ask it for the change and build again.");
      if (job.state !== "done" || !job.result) return send(res, 409, "Make the app first; a change starts from a finished one.");
      const bytes = await resultBytes(job);
      if (!bytes) return send(res, 404, "not ready");
      // Claimed, not just checked -- the same race as /build (K-815), and
      // this route has MORE awaits between the check and the start.
      if (!claimBuildSlot(account)) {
        return send(res, 429, "One app is already being made. It will be a few minutes.");
      }
      const lease = await leaseFor(account);
      if (!lease) return send(res, 503, BUSY);
      // One free change, like one free app. Asked before any work starts,
      // and before the source is copied, so a refusal costs nothing.
      //
      // This route had no allowance check at all: a change inherited the
      // parent's case, so `/case/open` -- the only place the hub decides an
      // edit -- was never reached, and the free change was unlimited in
      // practice however the hub was configured.
      // A change to an app the engine judged "not what you asked for" is a
      // make, not an edit: nothing was counted as made, so the hub refused
      // it as an edit ("There is no app to change yet") while the card
      // invited it (K-908). As a make it spends the free app only if it
      // succeeds -- the same terms as any first build.
      const offRequestParent = Boolean(job.result && job.result.verdict === "off-request");
      // A change on the person's own key is theirs to pay for, so the free
      // change does not apply -- the same bargain as a build (K-924).
      const byok = Boolean(API_AGENTS[AGENT] && (await ownKey(token, AGENT)));
      const mayRevise = byok
        ? { ok: true, caseId: null }
        : await allowedToRevise(token, device, change, !offRequestParent);
      if (!mayRevise.ok) {
        // Release the slot claimed above: a refusal is not a build, and an
        // unreleased claim locks this account out of building for the life
        // of the process.
        activeByAccount.delete(account);
        await lease.release();
        return json(res, 402, {
          wall: true,
          download: Boolean(mayRevise.download),
          message: mayRevise.message,
        });
      }
      // The source the change starts from is the file that was made -- the
      // one the person could have downloaded -- copied into the new job's
      // own directory so nothing edits a finished result in place.
      let next;
      try {
        const sourceDir = await lease.scratch("krate-revise-");
        const source = join(sourceDir, "app.krate");
        await writeFile(source, bytes);
        await lease.handOver(sourceDir);
        next = await startBuild({
          request: job.request, token, account, device,
          attachments: body.attachments,
          revise: { parentId: id, source, change, caseId: mayRevise.caseId, name: job.result.name },
          lease,
        });
      } catch (err) {
        activeByAccount.delete(account);
        await lease.release();
        throw err;
      }
      return json(res, 200, { id: next.id, parent: id });
    }

    // Everything about one build, for the hub only, when someone reports it:
    // what was asked, what it cost and how many rounds, how it ended, the
    // account's other recent builds, and the engine's own output. The hub
    // mails it to the founder with the report (2026-11-23: a report said a
    // build failed and nothing could say why). The shared secret is the
    // only door; anyone else meets the same 404 as a missing route.
    if (req.method === "GET" && url.pathname.startsWith("/support/build/")) {
      if (!fromHub(req)) return send(res, 404, "not found");
      const found = await buildForSupport(url.pathname.split("/")[3]);
      return found ? json(res, 200, found) : send(res, 404, "no such build");
    }

    if (req.method === "GET" && url.pathname.startsWith("/build/")) {
      const [, , id, action] = url.pathname.split("/");
      await expireOldResults();

      // Every operation on a job belongs to the account that started it.
      // These routes used to take no token at all: the truncated id was the
      // only secret, and anyone holding it could read the status, download
      // the finished app, or kill the build. Now the token is resolved to an
      // account and compared -- and a job that is not yours looks exactly
      // like a job that does not exist, so a probe learns nothing. The hub
      // asks for a connector's job with its secret and the account it
      // vouches for (IC-989); everyone else with their own sign-in.
      const account = hubAccount(req) || (await resolveAccount(token));
      if (!account) return send(res, 401, "Sign in first.");
      const job = jobs.get(id);
      if (!job || job.account !== account) {
        if (job) await audit({ action: "denied", account, job: id });
        return send(res, 404, "no such build");
      }

      if (action === "gift") {
        if (job.state === "expired") return send(res, 404, job.error);
        const bytes = job.result ? await resultBytes(job) : null;
        if (!bytes) return send(res, 404, "not ready");
        const now = Date.now();
        const recent = (giftsByAccount.get(account) || []).filter((t) => now - t < 60 * 60 * 1000);
        if (recent.length >= GIFTS_PER_HOUR) return send(res, 429, "That is a lot of gifts for one hour. Try again a little later.");
        recent.push(now);
        giftsByAccount.set(account, recent);
        try {
          const gift = await gifts.make(bytes, job.result.name, url.searchParams.get("for") || "");
          res.setHeader("content-type", "application/octet-stream");
          res.setHeader("content-disposition", `attachment; filename="${gift.filename}"`);
          res.setHeader("access-control-expose-headers", "content-disposition");
          await audit({ action: "gift", account, job: id, for: url.searchParams.get("for") });
          return send(res, 200, gift.bytes);
        } catch (err) {
          return send(res, err.status || 500, String(err.message || err));
        }
      }

      if (action === "file") {
        if (job.state === "expired") return send(res, 404, job.error);
        if (!job.result) return send(res, 404, "not ready");
        const bytes = await resultBytes(job);
        if (!bytes) return send(res, 404, "not ready");
        res.setHeader("content-type", "application/octet-stream");
        res.setHeader(
          "content-disposition",
          `attachment; filename="${job.result.name.replace(/[^a-z0-9]+/gi, "-").toLowerCase()}.krate"`,
        );
        await audit({ action: "download", account, job: id });
        return send(res, 200, bytes);
      }

      return json(res, 200, {
        // A compile says "building" while it runs, the word the hub's
        // connector reads; a build keeps "working", which the pages read.
        state: job.kind === "compile" && job.state === "working" ? "building" : job.state,
        kind: job.kind || "build",
        stage: job.stage,
        line: job.line,
        shot: job.shot,
        parent: job.parent || null,
        error: job.error,
        // A failed build's last readable lines, for the tab's Details.
        tail: job.state === "failed" && Array.isArray(job.tail) ? job.tail : null,
        // check-app's own verdict for a compile: on failure the stage, what
        // went wrong and the fix, so the model can correct its code.
        check: job.check || null,
        result: job.result && {
          id: job.result.id,
          name: job.result.name,
          size: job.result.size,
          asks: job.result.asks,
          // What the page may show. The engine's judgement of a built app
          // ("off-request", "check" and their reasons) is ours, not the
          // person's: a built app goes out as built, a refused change as
          // "unchanged", and only a port keeps its note.
          verdict: job.result.verdict === "ported"
            ? "ported"
            : job.result.verdict === "off-request" && job.parent
            ? "unchanged"
            : null,
          verdict_detail: job.result.verdict === "ported" ? job.result.verdict_detail || null : null,
          // Where the file is. The page fetches it with the same sign-in
          // (the endpoint reads the bearer token, so a bare link cannot),
          // and hands the bytes to the browser as a download. The two
          // surfaces used to read this field and it was never here, so
          // neither could ever download an app.
          download: `/build/${job.id}/file`,
          shot: job.result.shot,
          // The app's icon as a data URL (IC-1017): its own, or the Krate
          // document icon when icon_own is false.
          icon: job.result.icon || null,
          icon_own: Boolean(job.result.icon_own),
        },
      });
    }

    if (req.method === "POST" && url.pathname.endsWith("/stop")) {
      const id = url.pathname.split("/")[2];

      // Owned, like every other operation: stopping somebody else's build
      // is denying them the thing they are paying attention to.
      const account = hubAccount(req) || (await resolveAccount(token));
      if (!account) return send(res, 401, "Sign in first.");
      const job = jobs.get(id);
      if (!job || job.account !== account) {
        if (job) await audit({ action: "denied", account, job: id });
        return send(res, 404, "no such build");
      }

      // Idempotent. A double-tap on the stop button, or a stop after the
      // build already finished, changes nothing and says what is true.
      if (job.state === "working" && job.proc) {
        job.state = "stopped";
        job.finished = Date.now();
        killTree(job.proc, "SIGTERM");
        activeByAccount.delete(job.account);
        await persistJob(job);
        await audit({ action: "stop", account, job: id });
      }
      return json(res, 200, { ok: true, state: job.state });
    }

    return send(res, 404, "not found");
  } catch (err) {
    if (err && err.status === 413) return send(res, 413, err.message);
    return send(res, 500, "Something broke on our side.");
  }
});

function readBody(req) {
  return new Promise((resolve, reject) => {
    let data = "";
    req.on("data", (c) => {
      data += c;
      // Attachments ride in the body as base64, which is about a third
      // larger than the file. Six files at 10 MB each is the ceiling the
      // browser enforces, so this is that plus room for the request.
      if (data.length > 90_000_000) {
        // A 413 the person can read, not the 500 this became (K-911).
        const err = new Error("That is too big to send. Attach smaller files.");
        err.status = 413;
        reject(err);
      }
    });
    req.on("end", () => {
      try { resolve(data ? JSON.parse(data) : {}); } catch (e) { resolve({}); }
    });
    req.on("error", reject);
  });
}

/* The doors whose work runs as the build user. Reading a job's status or
 * downloading a finished file runs nothing and stays open. */
function startsBuildChildren(method, path) {
  if (method === "GET") return path === "/guide";
  if (method !== "POST") return false;
  if (["/build", "/plan", "/port", "/port/plan", "/compile", "/judge"].includes(path)) return true;
  return path.startsWith("/build/") && path.endsWith("/revise");
}

function json(res, status, body) {
  res.setHeader("content-type", "application/json");
  send(res, status, JSON.stringify(body));
}

function send(res, status, body) {
  res.statusCode = status;
  res.end(body);
}

// State first, then the port: a request that arrives before the old records
// are loaded would answer "no such build" about a job the disk knows.
await initState();
// The shared toolchain is checked before the first build can be asked for
// (sandbox.js, K-1297): a box where a build user could write it refuses.
await sandbox.ready;
server.listen(PORT, () => {
  console.log(`krate builder on :${PORT} (engine: ${KRATE}, agent: ${AGENT}, hub: ${HUB})`);
  gifts.warm();
});

if (IDLE_EXIT_MS > 0) {
  setInterval(() => {
    // A build in flight is activity: the idle clock starts when it ends.
    if ([...jobs.values()].some((job) => job.state === "working") || judge.inFlight.size > 0) {
      lastActivity = Date.now();
      return;
    }
    if (leaving || Date.now() - lastActivity < IDLE_EXIT_MS) return;
    // Exit 0 stops the machine (restart policy on-failure); the next request
    // starts it again (auto_start_machines). Nothing is running to lose.
    console.log(`idle for ${Math.round((Date.now() - lastActivity) / 1000)}s with no build running; stopping`);
    leaving = true;
    server.close();
    setTimeout(() => process.exit(0), 500).unref();
  }, Math.max(250, Math.min(30000, Math.floor(IDLE_EXIT_MS / 4)))).unref();
}

/* Shut down when told to.
 *
 * This process is PID 1 in its container, and PID 1 does NOT get the default
 * signal handlers -- an unhandled SIGTERM is simply ignored, so the host
 * waits out its whole grace period and then kills the machine. Every deploy
 * would stall, and any build running at the time would die at the hard kill
 * instead of the polite one.
 *
 * Handling it explicitly turns that into a real shutdown: stop taking new
 * work, end the builds in flight (their compilers are children and would
 * otherwise be orphaned), and go.
 */
for (const signal of ["SIGTERM", "SIGINT"]) {
  process.on(signal, () => {
    if (leaving) return;
    leaving = true;
    server.close();
    for (const job of jobs.values()) {
      if (job.proc && job.state === "working") {
        job.state = "stopped";
        job.finished = Date.now();
        killTree(job.proc, "SIGTERM");
      }
    }
    // A moment for the children to go, then leave regardless. Waiting on
    // them forever would recreate the hang this handler exists to prevent.
    setTimeout(() => process.exit(0), 2000).unref();
  });
}
