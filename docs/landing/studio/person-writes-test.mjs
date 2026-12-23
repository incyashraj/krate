// A second Studio tab writes none of the person's things back after a
// sign-out (K-1559).
//
// K-1553 stopped another tab writing the conversations back once it heard
// of the sign-out. The rest of what signing out clears -- the links to
// running apps (krate.run.urls.v1), a build in flight
// (krate.web.running.v1), support threads (krateSupKeys), the name
// (krate-name) and the email (krateMakeitEmail) -- had no check at all,
// and the conversations' check only began when the storage event arrived:
// a write that landed in between put the person's things back for whoever
// used the browser next.
//
// Runs the SHIPPED code in one fake browser shared by two tabs: bridge.js's
// owner region, account_status, account_logout and its writers, with
// studio/ui/app.js's writers in the same scope, as they share one in a tab.
// Every write is tried twice: before the other tab has heard of the
// sign-out (its storage event held back) and after.
//
//   node docs/landing/studio/person-writes-test.mjs
import { readFileSync, readdirSync } from "node:fs";
import vm from "node:vm";
import { webcrypto } from "node:crypto";
import assert from "node:assert/strict";

const bridgeJs = readFileSync("docs/landing/studio/bridge.js", "utf8");
const appJs = readFileSync("studio/ui/app.js", "utf8");

function fnOf(src, name, file) {
  const at = src.search(new RegExp(`\\n(async )?function ${name}\\(`));
  assert.ok(at >= 0, `${name} is defined in ${file}`);
  return src.slice(at + 1, src.indexOf("\n}\n", at) + 2);
}
function grab(name) {
  const at = bridgeJs.search(new RegExp(`\\n  (async )?${name}\\(`));
  assert.ok(at > 0, `${name} is defined`);
  return bridgeJs.slice(at + 1, bridgeJs.indexOf("\n  },\n", at)) + "\n  }";
}
const regionStart = bridgeJs.indexOf("/* A key pasted before signing in.");
const regionEnd = bridgeJs.indexOf("/* The browser's half of the second key.");
assert.ok(regionStart > 0 && regionEnd > regionStart, "the owner region is where it was");
const region = bridgeJs.slice(regionStart, regionEnd);
const bridgeWriters = ["localSessions", "saveLocalSessions", "savedRunUrl", "saveRunUrl", "rememberRunningJob"]
  .map((n) => fnOf(bridgeJs, n, "bridge.js")).join("\n");
const appWriters = ["lsGet", "lsSet", "lsRemove", "personSet", "supKeys", "rememberSupKey", "saveNick", "finishOnboarding"]
  .map((n) => fnOf(appJs, n, "app.js")).join("\n");
const commands = ["account_status", "account_logout"].map(grab).join(",\n");

/* One browser's localStorage, shared by its tabs. A write reaches the other
 * tabs as a storage event; `hold` keeps the events back, the moment between
 * one tab clearing and another hearing of it. */
function browserStore(seed = {}) {
  const m = new Map(Object.entries(seed));
  const tabs = [];
  let held = null;
  const tell = (from, key, oldValue, newValue) => {
    if (oldValue === newValue) return;
    const send = () => { for (const t of tabs) if (t !== from) for (const fn of t.listeners) fn({ key, oldValue, newValue }); };
    if (held) held.push(send);
    else send();
  };
  return {
    tabs,
    hold() { held = []; },
    deliver() { const q = held || []; held = null; for (const send of q) send(); },
    view(tab) {
      return {
        getItem: (k) => (m.has(k) ? m.get(k) : null),
        setItem: (k, v) => { const was = m.has(k) ? m.get(k) : null; m.set(k, String(v)); tell(tab, k, was, String(v)); },
        removeItem: (k) => { const was = m.has(k) ? m.get(k) : null; m.delete(k); tell(tab, k, was, null); },
      };
    },
    _map: m,
  };
}

function tab(browser, { token = "krs_alice", login = "alice" } = {}) {
  const me = { listeners: [], went: null };
  browser.tabs.push(me);
  const els = { obName: { value: "Alice" } };
  const ctx = {
    localStorage: browser.view(me),
    window: {
      sessionStorage: { getItem: () => null, setItem() {}, removeItem() {} },
      addEventListener: (type, f) => { if (type === "storage") me.listeners.push(f); },
      location: { reload: () => { me.went = "reload"; }, replace: (to) => { me.went = to; } },
    },
    crypto: webcrypto,
    TextEncoder,
    AbortController,
    setTimeout: () => 0,
    clearTimeout() {},
    Date,
    bridge: { token },
    TOKEN_KEY: "krate_tok",
    RUN_URLS_KEY: "krate.run.urls.v1",
    RUNNING_KEY: "krate.web.running.v1",
    toSecs: (v) => v,
    hub: async (path) => (path === "/me" ? { user: { login } } : { ok: true }),
    // app.js's screen, which onboarding touches after saving the name.
    $: (id) => els[id] || null,
    markOnboarded() {}, showView() {}, paintGreeting() {}, paintExamples() {},
  };
  vm.createContext(ctx);
  vm.runInContext(`${region}\n${bridgeWriters}\n${appWriters}\nconst COMMANDS = ({\n${commands}\n});\n` +
    "this.api = { COMMANDS, saveLocalSessions, saveRunUrl, rememberRunningJob, rememberSupKey, saveNick, finishOnboarding, lsSet, personSet };", ctx);
  me.api = ctx.api;
  me.ctx = ctx;
  return me;
}

const PERSON = ["krate-sessions", "krate.run.urls.v1", "krate.web.running.v1", "krateSupKeys", "krate-name", "krateMakeitEmail"];
// Every one of the person's things, written the way Studio writes it.
const writes = {
  "krate-sessions": (t) => t.api.saveLocalSessions([{ id: "a2", updated: 9 }]),
  "krate.run.urls.v1": (t) => t.api.saveRunUrl("https://hub.krate.tech/u/alice/diary.krate", "https://diary.krate.tech/"),
  "krate.web.running.v1": (t) => t.api.rememberRunningJob("job-7", "a2", "a diary only alice reads"),
  krateSupKeys: (t) => t.api.rememberSupKey("sup-alice-1"),
  "krate-name": (t) => t.api.saveNick("Alice"),
  "krate-name (onboarding)": (t) => t.api.finishOnboarding(),
  krateMakeitEmail: (t) => t.api.personSet("krateMakeitEmail", "alice@example.com"),
};
const keyOf = (w) => w.replace(/ \(.*\)$/, "");

async function twoTabs() {
  const b = browserStore({ krate_tok: "krs_alice" });
  const one = tab(b);
  await one.api.COMMANDS.account_status();
  const two = tab(b);
  await two.api.COMMANDS.account_status();
  return { b, one, two };
}

/* ---- the control: signed in, every write lands ----------------------------- */
{
  const { b, two } = await twoTabs();
  for (const [w, write] of Object.entries(writes)) {
    write(two);
    assert.ok(b._map.get(keyOf(w)), `signed in, ${w} is kept (control)`);
  }
  console.log("ok  signed in, a tab keeps every one of the person's things (control)");
}

/* ---- signed out in tab one, before tab two has heard ------------------------ */
for (const [w, write] of Object.entries(writes)) {
  const { b, one, two } = await twoTabs();
  b.hold();
  await one.api.COMMANDS.account_logout();
  for (const k of PERSON) assert.equal(b._map.get(k), undefined, `signed out in tab one, ${k} is cleared`);
  // Tab two's work was already queued; the storage event has not come.
  assert.equal(two.went, null, "tab two has not heard yet");
  write(two);
  assert.equal(b._map.get(keyOf(w)), undefined, `tab two does not write ${w} back before it hears of the sign-out`);
  b.deliver();
  assert.equal(two.went, "/", "and leaves for the front page when it does");
}
console.log("ok  signed out in one tab, another tab writes none of the person's things back, even before it hears");

/* ---- and after it has heard ------------------------------------------------- */
for (const [w, write] of Object.entries(writes)) {
  const { b, one, two } = await twoTabs();
  await one.api.COMMANDS.account_logout();
  assert.equal(two.went, "/", "tab two heard and is leaving");
  write(two);
  assert.equal(b._map.get(keyOf(w)), undefined, `tab two does not write ${w} back on its way out`);
}
console.log("ok  and none once it has heard, while the page is leaving");

/* ---- another account signing in in another tab ------------------------------ */
{
  const b = browserStore({ krate_tok: "krs_alice" });
  const alice = tab(b);
  await alice.api.COMMANDS.account_status();
  b.hold();
  b.view({}).setItem("krate_tok", "krs_bob");
  const bob = tab(b, { token: "krs_bob", login: "bob" });
  await bob.api.COMMANDS.account_status();
  for (const [w, write] of Object.entries(writes)) {
    write(alice);
    assert.equal(b._map.get(keyOf(w)), undefined, `alice's tab does not write ${w} in as bob's`);
  }
  // bob's own tab writes his.
  bob.api.saveNick("Bob");
  assert.equal(b._map.get("krate-name"), "Bob", "bob's tab keeps bob's name");
  b.deliver();
  assert.equal(alice.went, "reload", "alice's tab reloads as bob");
  console.log("ok  another account signing in in another tab: the first tab writes nothing in as the second's");
}

/* ---- signed out from the start: drafts stay the browser's ------------------- */
{
  const b = browserStore({});
  const t = tab(b, { token: null });
  t.api.saveNick("Sam");
  t.api.saveRunUrl("https://hub.krate.tech/x.krate", "https://x.krate.tech/");
  assert.equal(b._map.get("krate-name"), "Sam", "nobody's yet: the name is kept for the next sign-in");
  assert.ok(b._map.get("krate.run.urls.v1"), "and so is an app link");
  console.log("ok  signed out from the start, what is typed is kept for the next sign-in, as before");
}

/* ---- every writer of the person's things is one of the guarded ones -------- */
{
  // A new place that writes one of these keys straight to localStorage
  // would bring the hole back. In Studio's UI they go through personSet;
  // in the bridge only the writers run above may write them.
  const keyed = /(?:localStorage\.setItem|lsSet)\(\s*("krate-sessions"|"krate\.run\.urls\.v1"|"krate\.web\.running\.v1"|"krateSupKeys"|"krate-name"|"krateMakeitEmail"|RUN_URLS_KEY|RUNNING_KEY)/g;
  for (const f of readdirSync("studio/ui").filter((n) => n.endsWith(".js"))) {
    const hits = [...readFileSync(`studio/ui/${f}`, "utf8").matchAll(keyed)].map((m) => m[1]);
    assert.deepEqual(hits, [], `studio/ui/${f} writes ${hits.join(", ")} without personSet`);
  }
  const inBridge = [...bridgeJs.matchAll(keyed)].map((m) => bridgeJs.lastIndexOf("\nfunction ", m.index));
  const owners = new Set(inBridge.map((at) => bridgeJs.slice(at + 10, bridgeJs.indexOf("(", at))));
  assert.deepEqual([...owners].sort(), ["rememberRunningJob", "saveLocalSessions", "saveRunUrl"], "bridge.js writes the person's things only from the guarded writers");
  console.log("ok  every place that writes the person's things is one of the guarded writers");
}

console.log("OK -- after a sign-out no Studio tab writes the person's things back");
