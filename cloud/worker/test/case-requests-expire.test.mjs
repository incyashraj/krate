/* What somebody asked Krate's AI for is kept 30 days, then only that the
 * case happened (K-1537).
 *
 * The funded-case ledger (case:acct:<id>:<case>, case:dev:<hash>:<case>)
 * kept the first 200 characters of every request for good. The privacy
 * page promises builds are kept 30 days, then only that a build happened.
 * The case record has to stay -- one free app EVER is a count of records --
 * so the words now live apart, in a key KV deletes 30 days after the case
 * opened, under the account only. Records written before that lose their
 * words through a sweep the nightly run carries on a page at a time.
 *
 * Drives the REAL worker over a KV stand-in that honours expiry, and moves
 * the clock 31 days on to see what is left.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/case-requests-expire.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import worker, { sweepCaseRequests } from "../src/index.js";
import { r2Mock } from "./r2-mock.mjs";

const DAY = 24 * 3600 * 1000;
const realNow = Date.now;
let shift = 0;
Date.now = () => realNow() + shift;

/* KV as it behaves: a key put with an expiry is gone once it has passed;
 * a listing goes in key order, `limit` at a time, with a cursor. Every put
 * is recorded with its options. */
function kv() {
  const map = new Map();
  const puts = [];
  const live = (k) => {
    const e = map.get(k);
    if (!e) return null;
    if (e.expiration && e.expiration * 1000 <= Date.now()) {
      map.delete(k);
      return null;
    }
    return e;
  };
  const APPS = {
    get: async (k) => (live(k) ? live(k).value : null),
    put: async (k, value, opts = {}) => {
      puts.push({ k, value, opts });
      let expiration = opts.expiration || null;
      if (opts.expirationTtl) expiration = Math.floor(Date.now() / 1000) + opts.expirationTtl;
      map.set(k, { value: String(value), expiration });
    },
    delete: async (k) => {
      map.delete(k);
    },
    list: async ({ prefix = "", limit = 1000, cursor } = {}) => {
      const all = [...map.keys()].filter((k) => k.startsWith(prefix) && live(k)).sort();
      const from = cursor ? all.findIndex((k) => k > cursor) : 0;
      const page = from < 0 ? [] : all.slice(from, from + limit);
      const done = from < 0 || from + limit >= all.length;
      return { keys: page.map((name) => ({ name })), list_complete: done, cursor: done ? undefined : page[page.length - 1] };
    },
  };
  return { APPS, map, puts, values: () => [...map.keys()].filter((k) => live(k)).map((k) => [k, map.get(k).value]) };
}

function hub() {
  const store = kv();
  store.map.set("session:krs_ana", { value: "u-ana" });
  store.map.set("user:u-ana", { value: JSON.stringify({ id: "u-ana", login: "ana", email: "ana@corp.example" }) });
  // The export reads the session index for its sign-ins list.
  store.map.set("usess:u-ana:krs_ana", { value: JSON.stringify({ kind: "email", label: "A browser", created_at: 1 }) });
  return { env: { APPS: store.APPS, PUBLIC_BASE: "https://hub.test" }, store };
}

async function call(env, method, path, body, token = "krs_ana") {
  const headers = { "content-type": "application/json" };
  if (token) headers.authorization = `Bearer ${token}`;
  const res = await worker.fetch(
    new Request(`https://hub.test${path}`, { method, headers, body: body ? JSON.stringify(body) : undefined }),
    env,
    { waitUntil() {} },
  );
  const text = await res.text();
  let parsed = null;
  try {
    parsed = JSON.parse(text);
  } catch (_) {
    parsed = text;
  }
  return { status: res.status, body: parsed, text };
}

const DEVICE = "d".repeat(64);
const WORDS = "a packing list for the Lisbon trip";

test("the words a case asked for live apart, under the account, and go after 30 days; the count stays", async () => {
  shift = 0;
  const { env, store } = hub();
  const opened = await call(env, "POST", "/case/open", { device: DEVICE, request: WORDS });
  assert.equal(opened.status, 200, opened.text);
  const made = await call(env, "POST", "/case/attempt", { device: DEVICE, id: opened.body.id, outcome: "made" });
  assert.equal(made.status, 200, made.text);

  // Neither case record holds the words; one key under the account does,
  // put to expire 30 days after the case opened.
  for (const [k, v] of store.values()) {
    if (k.startsWith("case:")) assert.ok(!v.includes(WORDS), `a case record holds the words: ${k}`);
  }
  const holders = store.values().filter(([, v]) => v.includes(WORDS)).map(([k]) => k);
  assert.deepEqual(holders, [`casereq:acct:u-ana:${opened.body.id}`], "only the account's expiring key holds them");
  const put = store.puts.find((p) => p.k === holders[0]);
  const record = JSON.parse(store.map.get(`case:acct:u-ana:${opened.body.id}`).value);
  assert.equal(put.opts.expiration, Math.floor(Date.parse(record.opened) / 1000) + 30 * 24 * 3600);

  // The person's own copy has them while they are kept.
  const early = await call(env, "GET", "/me/export");
  assert.equal(early.status, 200, early.text);
  assert.equal(early.body.build_cases[0].request, WORDS);

  const before = await call(env, "POST", "/case/list", { device: DEVICE });
  assert.equal(before.body.n, 1);

  // A month and a day on.
  shift = 31 * DAY;
  for (const [k, v] of store.values()) assert.ok(!v.includes(WORDS), `still kept after 30 days: ${k}`);
  // What stays is that the case happened, and how it went ...
  const after = await call(env, "POST", "/case/list", { device: DEVICE });
  assert.equal(after.status, 200, after.text);
  assert.equal(after.body.n, 1, "the free app is still spent");
  assert.equal(after.body.cases.length, 1);
  assert.deepEqual([after.body.cases[0].made, after.body.cases[0].attempts.map((a) => a.outcome)], [true, ["made"]]);
  assert.ok(!JSON.stringify(after.body).includes(WORDS));
  // ... and the wall is exactly where it was.
  const again = await call(env, "POST", "/case/open", { device: DEVICE, request: "another app" });
  assert.equal(again.status, 402, "one free app, ever: the count did not reset with the words");
  const plan = await call(env, "POST", "/plan/get", { device: DEVICE });
  assert.equal(plan.body.n, 1);
  const late = await call(env, "GET", "/me/export");
  assert.equal(late.body.build_cases.length, 1);
  assert.equal(late.body.build_cases[0].request, undefined, "the export no longer has them either");
  shift = 0;
});

test("a case opened on a machine with nobody signed in keeps no words at all", async () => {
  shift = 0;
  const { env, store } = hub();
  const opened = await call(env, "POST", "/case/open", { device: DEVICE, request: WORDS }, null);
  assert.equal(opened.status, 200, opened.text);
  assert.ok(store.map.has(`case:dev:${DEVICE}:${opened.body.id}`));
  for (const [k, v] of store.values()) assert.ok(!v.includes(WORDS), `kept for a device: ${k}`);
});

test("records from before lose their words: past 30 days at once, younger ones on their own clock", async () => {
  shift = 0;
  const { env, store } = hub();
  const at = (days) => new Date(Date.now() - days * DAY).toISOString();
  const legacy = {
    "case:acct:u-ana:old40": { id: "old40", opened: at(40), state: "accepted", made: true, request: "a recipe box for grandma", attempts: [{ at: at(40), outcome: "made" }] },
    "case:acct:u-ana:new5": { id: "new5", opened: at(5), state: "open", made: false, request: "a shift rota for the cafe", attempts: [] },
    [`case:dev:${DEVICE}:old40`]: { id: "old40", opened: at(40), state: "accepted", made: true, request: "a recipe box for grandma", attempts: [{ at: at(40), outcome: "made" }] },
    [`case:dev:${DEVICE}:dev10`]: { id: "dev10", opened: at(10), state: "abandoned", made: false, request: "a timer for climbing", attempts: [] },
  };
  for (const [k, v] of Object.entries(legacy)) store.map.set(k, { value: JSON.stringify(v) });
  store.map.set("mkacct:u-ana", { value: "1" });

  // Read before any sweep: a listing never shows words past 30 days.
  const listed = await call(env, "POST", "/case/list", { device: DEVICE });
  assert.equal(listed.status, 200, listed.text);
  assert.ok(!listed.text.includes("grandma"), "a 40-day-old request is not shown");
  const countBefore = listed.body.n;
  assert.equal(countBefore, 1);

  // The sweep, a key a run, the way the cron carries it on.
  let runs = 0;
  for (;;) {
    const r = await sweepCaseRequests(env, { page: 1 });
    runs += 1;
    assert.ok(runs < 20, "it finishes");
    if (r.done) break;
  }
  assert.ok(runs >= 4, `one key a run is several runs (${runs})`);
  // Done means one read a run from then on.
  const reads = store.puts.length;
  assert.deepEqual(await sweepCaseRequests(env, { page: 1 }), { done: true, moved: 0 });
  assert.equal(store.puts.length, reads, "nothing more is written once done");

  for (const [k, v] of store.values()) {
    if (k.startsWith("case:")) assert.ok(!JSON.parse(v).request, `a record still carries words: ${k}`);
  }
  const words = store.values().filter(([k]) => k.startsWith("casereq:"));
  assert.deepEqual(words.map(([k, v]) => [k, v]), [["casereq:acct:u-ana:new5", "a shift rota for the cafe"]], "only the young account case keeps its words, apart");
  const put = store.puts.find((p) => p.k === "casereq:acct:u-ana:new5");
  assert.equal(put.opts.expiration, Math.floor(Date.parse(legacy["case:acct:u-ana:new5"].opened) / 1000) + 30 * 24 * 3600, "on the case's own 30-day clock");
  // The count is the same; every case is still there.
  const after = await call(env, "POST", "/case/list", { device: DEVICE });
  assert.equal(after.body.n, countBefore);
  assert.deepEqual(after.body.cases.map((c) => c.id).sort(), ["dev10", "new5", "old40"]);
  // Twenty-six days on, the young one's words go too.
  shift = 26 * DAY;
  assert.ok(!store.values().some(([, v]) => v.includes("shift rota")));
  shift = 0;
});

test("the nightly run carries the sweep on", async () => {
  shift = 0;
  const { env, store } = hub();
  store.map.set("case:acct:u-ana:old40", { value: JSON.stringify({ id: "old40", opened: new Date(Date.now() - 40 * DAY).toISOString(), made: true, request: "a recipe box for grandma", attempts: [] }) });
  await worker.scheduled({ cron: "17 3 * * *" }, { ...env, BUNDLES: r2Mock() });
  assert.ok(!store.map.get("case:acct:u-ana:old40").value.includes("grandma"));
  assert.equal(JSON.parse(store.map.get("sweep:case-words").value).done, true);
});

/* K-1551: an attempt's note -- the builder's verdict or failure reason, up
 * to 200 characters -- can repeat the request ("does not serve the request:
 * ..."), and it was kept on the record for good. It now lives apart, like
 * the request, on the same 30-day clock. */
const NOTE = `does not serve the request: ${WORDS}`;

test("an attempt's note lives apart, under the account, and goes after 30 days; the count stays", async () => {
  shift = 0;
  const { env, store } = hub();
  const opened = await call(env, "POST", "/case/open", { device: DEVICE, request: WORDS });
  assert.equal(opened.status, 200, opened.text);
  const id = opened.body.id;
  assert.equal((await call(env, "POST", "/case/attempt", { device: DEVICE, id, outcome: "not-as-asked", note: NOTE })).status, 200);
  assert.equal((await call(env, "POST", "/case/attempt", { device: DEVICE, id, outcome: "made" })).status, 200);

  for (const [k, v] of store.values()) {
    if (k.startsWith("case:")) assert.ok(!v.includes("does not serve"), `a case record holds the note: ${k}`);
  }
  const holders = store.values().filter(([, v]) => v.includes("does not serve")).map(([k]) => k);
  assert.deepEqual(holders, [`casenote:acct:u-ana:${id}:0`], "only the account's expiring key holds it");
  const record = JSON.parse(store.map.get(`case:acct:u-ana:${id}`).value);
  assert.equal(store.puts.find((p) => p.k === holders[0]).opts.expiration, Math.floor(Date.parse(record.opened) / 1000) + 30 * 24 * 3600, "on the case's 30-day clock");
  assert.deepEqual(record.attempts.map((a) => a.outcome), ["not-as-asked", "made"], "the record still says how each attempt went");

  const early = await call(env, "GET", "/me/export");
  assert.deepEqual(early.body.build_cases[0].attempts.map((a) => [a.outcome, a.note]), [["not-as-asked", NOTE], ["made", undefined]], "the person's own copy has it while it is kept");

  shift = 31 * DAY;
  for (const [k, v] of store.values()) assert.ok(!v.includes("does not serve"), `still kept after 30 days: ${k}`);
  const late = await call(env, "GET", "/me/export");
  assert.deepEqual(late.body.build_cases[0].attempts.map((a) => [a.outcome, a.note]), [["not-as-asked", undefined], ["made", undefined]]);
  assert.equal((await call(env, "POST", "/case/open", { device: DEVICE, request: "another app" })).status, 402, "the count did not reset with the note");
  assert.equal((await call(env, "POST", "/plan/get", { device: DEVICE })).body.n, 1);
  shift = 0;

  // A machine with nobody signed in keeps no note at all.
  const { env: env2, store: store2 } = hub();
  const dev = await call(env2, "POST", "/case/open", { device: DEVICE, request: WORDS }, null);
  assert.equal((await call(env2, "POST", "/case/attempt", { device: DEVICE, id: dev.body.id, outcome: "krate-failed", note: NOTE }, null)).status, 200);
  for (const [k, v] of store2.values()) assert.ok(!v.includes("does not serve"), `kept for a device: ${k}`);
});

test("records from before lose their attempts' notes: past 30 days at once, younger ones on their own clock; the hub's own notes stay", async () => {
  shift = 0;
  const { env, store } = hub();
  const at = (days) => new Date(Date.now() - days * DAY).toISOString();
  const legacy = {
    "case:acct:u-ana:old40": { id: "old40", opened: at(40), state: "accepted", made: true, attempts: [{ at: at(40), outcome: "not-as-asked", note: "does not serve the request: a recipe box for grandma" }, { at: at(40), outcome: "made" }] },
    "case:acct:u-ana:new5": { id: "new5", opened: at(5), state: "open", made: false, attempts: [{ at: at(5), outcome: "provider-failed", note: "the AI stopped halfway through the shift rota" }] },
    "case:acct:u-ana:mig": { id: "mig", opened: at(60), state: "accepted", made: true, request: "", attempts: [{ at: at(60), outcome: "made", note: "migrated from the counter" }] },
  };
  for (const [k, v] of Object.entries(legacy)) store.map.set(k, { value: JSON.stringify(v) });
  store.map.set("mkacct:u-ana", { value: "2" });

  // Read before any sweep: a 40-day-old note is shown nowhere.
  const listed = await call(env, "POST", "/case/list", { device: DEVICE });
  assert.equal(listed.status, 200, listed.text);
  assert.ok(!listed.text.includes("grandma"));
  const countBefore = listed.body.n;
  const early = await call(env, "GET", "/me/export");
  assert.ok(!early.text.includes("grandma") && early.text.includes("shift rota"), "the export shows only the young note");

  for (let runs = 0; !(await sweepCaseRequests(env, { page: 1 })).done; runs += 1) assert.ok(runs < 20, "it finishes");
  for (const [k, v] of store.values()) {
    if (k.startsWith("case:")) assert.ok(!v.includes("grandma") && !v.includes("shift rota"), `a record still carries a note: ${k}`);
  }
  assert.equal(JSON.parse(store.map.get("case:acct:u-ana:mig").value).attempts[0].note, "migrated from the counter", "the hub's own note stays");
  const kept = store.values().filter(([k]) => k.startsWith("casenote:"));
  assert.deepEqual(kept, [["casenote:acct:u-ana:new5:0", "the AI stopped halfway through the shift rota"]], "only the young case keeps its note, apart");
  assert.equal(store.puts.find((p) => p.k === "casenote:acct:u-ana:new5:0").opts.expiration, Math.floor(Date.parse(legacy["case:acct:u-ana:new5"].opened) / 1000) + 30 * 24 * 3600);
  const after = await call(env, "POST", "/case/list", { device: DEVICE });
  assert.equal(after.body.n, countBefore, "the count is the same");
  assert.deepEqual(after.body.cases.map((c) => c.id).sort(), ["mig", "new5", "old40"]);
  shift = 26 * DAY;
  assert.ok(!store.values().some(([, v]) => v.includes("shift rota")), "and the young note goes on its own clock");
  shift = 0;
});
