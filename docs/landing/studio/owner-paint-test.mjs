// The conversations kept in this browser are painted only for the sign-in
// the hub confirmed as theirs, and a second tab does not write them back
// after a sign-out (K-1553).
//
// Studio paints the browser's copy of the conversations before the hub
// answers. Signed in over another account, the first person's list showed
// as the second's until account_status cleared it -- for good, when the
// hub did not answer. And a second Studio tab, still holding a
// conversation in memory, wrote it back after the first tab signed out.
// Runs the SHIPPED bridge.js code -- the owner region, sessions_local,
// sessions_list, account_status, account_logout and the list's own
// reader and writer -- in a small fake browser shared by two tabs.
//
//   node docs/landing/studio/owner-paint-test.mjs
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { webcrypto } from "node:crypto";
import assert from "node:assert/strict";

const src = readFileSync("docs/landing/studio/bridge.js", "utf8");

function storage(seed = {}) {
  const m = new Map(Object.entries(seed));
  return {
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => { m.set(k, String(v)); },
    removeItem: (k) => { m.delete(k); },
    _map: m,
  };
}
/* One browser's localStorage, shared by its tabs: every write reaches the
 * OTHER tabs as a storage event, the way a browser sends it. */
function browserStore(seed = {}) {
  const s = storage(seed);
  const tabs = [];
  const tell = (from, key, oldValue, newValue) => {
    if (oldValue === newValue) return;
    for (const t of tabs) if (t !== from) for (const fn of t.listeners) fn({ key, oldValue, newValue });
  };
  return {
    tabs,
    view(tab) {
      return {
        getItem: s.getItem,
        setItem: (k, v) => { const was = s.getItem(k); s.setItem(k, v); tell(tab, k, was, String(v)); },
        removeItem: (k) => { const was = s.getItem(k); s.removeItem(k); tell(tab, k, was, null); },
      };
    },
    _map: s._map,
  };
}

const regionStart = src.indexOf("/* A key pasted before signing in.");
const regionEnd = src.indexOf("/* The browser's half of the second key.");
assert.ok(regionStart > 0 && regionEnd > regionStart, "the owner region is where it was");
const region = src.slice(regionStart, regionEnd);
function fn(name) {
  const at = src.indexOf(`\nfunction ${name}(`);
  assert.ok(at > 0, `${name} is defined`);
  return src.slice(at + 1, src.indexOf("\n}\n", at) + 2);
}
function grab(name) {
  const at = src.search(new RegExp(`\\n  (async )?${name}\\(`));
  assert.ok(at > 0, `${name} is defined`);
  return src.slice(at + 1, src.indexOf("\n  },\n", at)) + "\n  }";
}
const helpers = ["localSessions", "saveLocalSessions", "inSeconds"].map(fn).join("\n");
const commands = ["account_status", "account_logout", "sessions_local", "sessions_list"].map(grab).join(",\n");

/// One tab of the browser: a page load runs the region once.
function tab(browser, { token = null, login = "alice", hubAnswers = true, remote = [] } = {}) {
  const me = { listeners: [], went: null };
  browser.tabs.push(me);
  const localStorage = browser.view(me);
  const calls = [];
  const ctx = {
    localStorage,
    window: {
      sessionStorage: storage(),
      addEventListener: (type, f) => { if (type === "storage") me.listeners.push(f); },
      location: { reload: () => { me.went = "reload"; }, replace: (to) => { me.went = to; } },
    },
    crypto: webcrypto,
    TextEncoder,
    AbortController,
    setTimeout,
    clearTimeout,
    bridge: { token },
    TOKEN_KEY: "krate_tok",
    toSecs: (v) => v,
    hub: async (path, opts = {}) => {
      calls.push({ path, method: opts.method || "GET" });
      if (!hubAnswers) throw Object.assign(new Error("Failed to fetch"), { status: 0 });
      if (path === "/me") return { user: { login } };
      if (path === "/sessions") return { sessions: remote };
      return { ok: true };
    },
  };
  vm.createContext(ctx);
  vm.runInContext(`${region}\n${helpers}\nconst COMMANDS = ({\n${commands}\n});\nthis.api = { COMMANDS, saveLocalSessions, localSessions };`, ctx);
  me.api = ctx.api;
  me.ctx = ctx;
  me.calls = calls;
  return me;
}
const sha = async (s) => [...new Uint8Array(await webcrypto.subtle.digest("SHA-256", new TextEncoder().encode(s)))]
  .map((b) => b.toString(16).padStart(2, "0")).join("");
const ids = (list) => Array.from(list, (s) => s.id);
const ALICE = [{ id: "a1", updated: 2, messages: [{ who: "YOU", body: "a diary only alice reads" }] }];

/* ---- signed in over another account ---------------------------------------- */
{
  // alice used this browser and left without signing out; bob signs in on
  // the login page. Studio paints before account_status has answered.
  const b = browserStore({
    "krate-sessions": JSON.stringify(ALICE),
    "krate-owner": await sha("alice"),
    "krate-owner-tok": (await sha("krs_alice")).slice(0, 16),
    krate_tok: "krs_bob",
  });
  const t = tab(b, { token: "krs_bob", login: "bob", remote: [{ id: "b1", updated: 5 }] });
  assert.deepEqual(ids(await t.api.COMMANDS.sessions_local()), [], "alice's list is not painted for bob's sign-in");
  const listed = await t.api.COMMANDS.sessions_list();
  assert.deepEqual(ids(listed), ["b1"], "the hub's list for bob, without alice's");
  assert.deepEqual(ids(JSON.parse(b._map.get("krate-sessions"))), ["a1"], "and alice's copy is not merged into it");

  // The hub never answers: still not shown.
  const offline = tab(browserStore(Object.fromEntries(b._map)), { token: "krs_bob", login: "bob", hubAnswers: false });
  assert.equal((await offline.api.COMMANDS.account_status()).offline, true);
  assert.deepEqual(ids(await offline.api.COMMANDS.sessions_local()), [], "with the hub away, alice's list is still not bob's");
  assert.deepEqual(ids(await offline.api.COMMANDS.sessions_list()), []);

  // Once the hub says this is bob, alice's copy is gone and bob's is his.
  await t.api.COMMANDS.account_status();
  assert.equal(b._map.get("krate-sessions"), undefined, "account_status cleared alice's copy");
  t.api.saveLocalSessions([{ id: "b1", updated: 5 }]);
  assert.deepEqual(ids(await t.api.COMMANDS.sessions_local()), ["b1"], "bob's own copy paints at once");
  console.log("ok  signed in over another account, the first one's conversations never paint, the hub away or not");
}

/* ---- the owner's own copy still paints at once ----------------------------- */
{
  const b = browserStore({ "krate-sessions": JSON.stringify(ALICE), krate_tok: "krs_alice" });
  const first = tab(b, { token: "krs_alice" });
  assert.deepEqual(ids(await first.api.COMMANDS.sessions_local()), ["a1"], "nobody's yet: drafts typed signed out are shown");
  await first.api.COMMANDS.account_status();
  assert.equal(b._map.get("krate-owner-tok"), (await sha("krs_alice")).slice(0, 16), "the confirmed sign-in, by its session id");
  const full = await sha("krs_alice");
  assert.ok(![...b._map.entries()].some(([k, v]) => k !== "krate_tok" && v.includes(full)), "never the token's full hash, the hub's key for it");
  // Next visit, hub away: alice's own list paints without waiting.
  const next = tab(browserStore(Object.fromEntries(b._map)), { token: "krs_alice", hubAnswers: false });
  assert.deepEqual(ids(await next.api.COMMANDS.sessions_local()), ["a1"], "the owner's list paints instantly, offline too");
  assert.deepEqual(ids(await next.api.COMMANDS.sessions_list()), ["a1"]);
  // Her session expired: signed out, the list she left is not shown.
  const expired = tab(browserStore(Object.fromEntries(b._map)), { token: null });
  assert.deepEqual(ids(await expired.api.COMMANDS.sessions_local()), [], "signed out, nobody sees a list somebody left");
  console.log("ok  the owner's own conversations still paint at once, offline too; nobody else's do");
}

/* ---- a second tab after sign-out -------------------------------------------- */
{
  const b = browserStore({ "krate-sessions": JSON.stringify(ALICE), krate_tok: "krs_alice" });
  const one = tab(b, { token: "krs_alice" });
  await one.api.COMMANDS.account_status();
  const two = tab(b, { token: "krs_alice" });
  await two.api.COMMANDS.account_status();
  // The second tab has a conversation open; the first signs out.
  const open = two.api.localSessions();
  await one.api.COMMANDS.account_logout();
  assert.equal(b._map.get("krate-sessions"), undefined, "signed out in tab one");
  assert.equal(two.went, "/", "tab two leaves for the front page");
  assert.equal(two.ctx.bridge.token, null, "and forgets the token");
  // Whatever tab two was doing finishes before the page goes.
  two.api.saveLocalSessions([...open, { id: "a2", updated: 9 }]);
  assert.equal(b._map.get("krate-sessions"), undefined, "tab two does not write alice's conversations back");
  assert.equal(one.went, null, "the tab that signed out goes its own way");
  console.log("ok  signed out in one tab, another tab stops writing the conversations back and leaves");
}

/* ---- another account in another tab ---------------------------------------- */
{
  const b = browserStore({ "krate-sessions": JSON.stringify(ALICE), krate_tok: "krs_alice" });
  const alice = tab(b, { token: "krs_alice" });
  await alice.api.COMMANDS.account_status();
  // bob signs in on the login page, which lands in a new Studio tab.
  b.view({}).setItem("krate_tok", "krs_bob");
  const bob = tab(b, { token: "krs_bob", login: "bob" });
  await bob.api.COMMANDS.account_status();
  assert.equal(alice.went, "reload", "alice's tab reloads as the account now signed in");
  alice.api.saveLocalSessions(ALICE);
  assert.equal(b._map.get("krate-sessions"), undefined, "and does not write alice's list in as bob's");
  console.log("ok  another account signing in in another tab: the first tab reloads and writes nothing back");
}

/* ---- a session that only expired moves no tab ------------------------------ */
{
  const b = browserStore({ "krate-sessions": JSON.stringify(ALICE), krate_tok: "krs_alice" });
  const one = tab(b, { token: "krs_alice" });
  await one.api.COMMANDS.account_status();
  const two = tab(b, { token: "krs_alice" });
  b.view({}).removeItem("krate_tok");
  assert.equal(two.went, null, "the token going alone is not a sign-out");
  assert.ok(b._map.get("krate-sessions"), "and keeps the person's copy");
  console.log("ok  a session that expired moves no tab and keeps the copy for its owner");
}

console.log("OK -- the browser's conversations paint only for their confirmed owner, and stay gone after a sign-out");
