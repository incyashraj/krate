// A key pasted signed out never sits in localStorage, and signing out takes
// the person's things with it (K-1542).
//
// A key pasted before signing in was kept in localStorage as plain text,
// on disk for whoever used the browser next, for as long as nobody signed
// in. Signing out left the person's conversations (painted by Studio for
// the next visitor, signed in or not), their app links, support threads,
// name, email and that key. Runs the SHIPPED bridge.js code -- the key
// stash, the person's list, account_status, account_logout and the key
// commands -- in a small fake browser with its two storages, and the
// account page's own sign-out list.
//
//   node docs/landing/studio/signout-test.mjs
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { webcrypto } from "node:crypto";
import assert from "node:assert/strict";

const src = readFileSync("docs/landing/studio/bridge.js", "utf8");
const accountHtml = readFileSync("docs/landing/account/index.html", "utf8");

function storage(seed = {}) {
  const m = new Map(Object.entries(seed));
  return {
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => { m.set(k, String(v)); },
    removeItem: (k) => { m.delete(k); },
    keys: () => [...m.keys()].sort(),
    _map: m,
  };
}

// The region of bridge.js that owns the stash and the person's list, and
// the commands that use them, lifted verbatim.
const regionStart = src.indexOf("/* A key pasted before signing in.");
const regionEnd = src.indexOf("/* The browser's half of the second key.");
assert.ok(regionStart > 0 && regionEnd > regionStart, "the stash region is where it was");
const region = src.slice(regionStart, regionEnd);
function grab(name) {
  const at = src.search(new RegExp(`\\n  (async )?${name}\\(`));
  assert.ok(at > 0, `${name} is defined`);
  const end = src.indexOf("\n  },\n", at);
  return src.slice(at + 1, end) + "\n  }";
}
const commands = ["account_status", "account_logout", "api_keys", "api_key_set", "api_key_forget"].map(grab).join(",\n");

/// One tab: a page load runs the region once, as bridge.js does.
function tab({ local = {}, session = {}, token = null, me = { user: { login: "alice" } }, hubDown = false, hubHangs = false, waits = null } = {}) {
  const localStorage = local.getItem ? local : storage(local);
  const sessionStorage = session.getItem ? session : storage(session);
  const calls = [];
  const ctx = {
    localStorage,
    window: { sessionStorage },
    crypto: webcrypto,
    TextEncoder,
    bridge: { token },
    API_VENDOR_LABEL: { anthropic: "Anthropic (Claude)", openai: "OpenAI" },
    TOKEN_KEY: "krate_tok",
    builderHealth: async () => ({ ok: true, agent: "anthropic" }),
    refuse: (m) => Promise.reject(new Error(m)),
    AbortController,
    // A hub that never answers: the give-up timer, run at once and noted.
    setTimeout: waits ? (fn, ms) => { waits.push(ms); return setImmediate(fn); } : setTimeout,
    clearTimeout: waits ? clearImmediate : clearTimeout,
    hub: async (path, opts = {}) => {
      // What the call carried, and what this browser still held when it went.
      calls.push({
        path,
        method: opts.method || "GET",
        body: opts.body ? JSON.parse(opts.body) : null,
        bearer: ctx.bridge.token,
        stored: localStorage.getItem("krate_tok"),
        conversations: localStorage.getItem("krate-sessions"),
        keepalive: Boolean(opts.keepalive),
        signal: Boolean(opts.signal),
      });
      if (hubDown) throw Object.assign(new Error("Failed to fetch"), { status: 0 });
      if (hubHangs) {
        return new Promise((_, reject) => opts.signal && opts.signal.addEventListener("abort", () => reject(new Error("aborted"))));
      }
      if (path === "/me") return ctx.me;
      if (path === "/keys" && !opts.method) return { keys: [] };
      return { ok: true };
    },
    me,
  };
  vm.createContext(ctx);
  vm.runInContext(`${region}\nconst COMMANDS = ({\n${commands}\n});\nthis.api = { stashedKey, forgetThePerson, COMMANDS, KEY_STASH_MS };`, ctx);
  return { ...ctx.api, ctx, localStorage, sessionStorage, calls };
}
const sha = async (s) => [...new Uint8Array(await webcrypto.subtle.digest("SHA-256", new TextEncoder().encode(s)))]
  .map((b) => b.toString(16).padStart(2, "0")).join("");
const KEY = "sk-ant-pasted-signed-out-material-0042";

/* ---- a key pasted signed out --------------------------------------------- */
{
  const t = tab();
  const said = await t.COMMANDS.api_key_set({ vendor: "anthropic", key: KEY });
  assert.match(said, /Kept in this tab/);
  assert.equal(t.localStorage.getItem("krate_key_pending"), null, "the pasted key is not in localStorage");
  assert.ok(!JSON.stringify([...t.localStorage._map]).includes(KEY), "nor anywhere else in localStorage");
  const held = JSON.parse(t.sessionStorage.getItem("krate_key_pending"));
  assert.equal(held.key, KEY, "it waits in this tab");
  const rows = await t.COMMANDS.api_keys();
  assert.match(rows[0].where_kept, /^kept in this tab until you sign in, ends 0042$/);
  assert.ok(!JSON.stringify(rows).includes("sk-"), "never shown back");
  assert.equal(t.calls.length, 0, "signed out, nothing went to the hub");

  // The sign-in's trip to GitHub and back is a new page in the same tab:
  // sessionStorage carries it, and the sign-in moves it to the account.
  const back = tab({ local: t.localStorage, session: t.sessionStorage, token: "krs_alice" });
  const who = await back.COMMANDS.account_status();
  assert.equal(who.signed_in, true);
  const put = back.calls.find((c) => c.path === "/keys" && c.method === "POST");
  assert.deepEqual(put && put.body, { vendor: "anthropic", key: KEY }, "the key reaches the account");
  assert.equal(back.sessionStorage.getItem("krate_key_pending"), null, "and leaves the tab the moment it does");
  assert.equal(back.localStorage.getItem("krate_key_pending"), null);
  console.log("ok  a key pasted signed out waits in the tab, never in localStorage, and leaves once it reaches the account");
}

/* ---- a key an older page left on disk ------------------------------------ */
{
  const t = tab({ local: { krate_key_pending: JSON.stringify({ vendor: "anthropic", key: KEY }) } });
  assert.equal(t.localStorage.getItem("krate_key_pending"), null, "an old page's key leaves localStorage on load");
  assert.equal(t.stashedKey().key, KEY, "and is not lost: it waits in this tab");
  console.log("ok  a key an older page left in localStorage is moved off the disk on load");
}

/* ---- and not for long ---------------------------------------------------- */
{
  const old = Date.now() - 31 * 60 * 1000;
  const t = tab({ session: { krate_key_pending: JSON.stringify({ vendor: "anthropic", key: KEY, at: old }) } });
  assert.ok(t.KEY_STASH_MS <= 60 * 60 * 1000, "a key waits an hour at most");
  assert.equal(t.stashedKey(), null, "a key past its time is not used");
  assert.equal(t.sessionStorage.getItem("krate_key_pending"), null, "and is removed");
  console.log("ok  a waiting key is dropped after its time");
}

/* ---- signing out --------------------------------------------------------- */
const theirs = {
  "krate-sessions": JSON.stringify([{ id: "s1", messages: [{ who: "YOU", body: "a diary only I read" }] }]),
  "krate.run.urls.v1": JSON.stringify({ "https://hub.krate.tech/a.krate": "https://a.krate.tech" }),
  "krate.web.running.v1": JSON.stringify({ job: "j1", session: "s1", request: "a diary" }),
  krateSupKeys: JSON.stringify(["sup-1"]),
  krateMakeitEmail: "alice@example.com",
  "krate-name": "Alice",
  krate_pending_request: "half a sentence",
  krate_start_request: JSON.stringify({ text: "a tide clock", at: 1 }),
  krate_tok: "krs_alice",
};
const browsers = {
  krate_device: "d".repeat(64),
  krateMakes: JSON.stringify({ month: "2026-12", n: 1 }),
  "krate-theme": "dark",
  "krate-onboarded": "1",
};
{
  const t = tab({
    local: { ...theirs, ...browsers, "krate-owner": await sha("alice") },
    session: { krate_key_pending: JSON.stringify({ vendor: "anthropic", key: KEY, at: Date.now() }), krate_return: "{}", krate_start_words: "hi" },
    token: "krs_alice",
  });
  await t.COMMANDS.account_logout();
  assert.equal(t.ctx.bridge.token, null);
  assert.deepEqual(t.localStorage.keys(), Object.keys(browsers).sort(),
    "signing out leaves only what belongs to the browser");
  assert.deepEqual(t.sessionStorage.keys(), [], "and nothing of theirs in the tab");
  assert.equal(t.localStorage.getItem("krate_device"), browsers.krate_device,
    "the device id stays: clearing it would make every sign-out another free app");
  assert.equal(t.localStorage.getItem("krateMakes"), browsers.krateMakes, "so does this browser's free-app count");
  console.log("ok  signing out clears the person's conversations, links, threads, name, email and key; the free-app count stays");
}

/* ---- signing out ends the sign-in on the hub (K-1552) --------------------- */
{
  // Forgetting the token here left it working everywhere else: a copy of
  // it signed in for the rest of its 90 days.
  const t = tab({ local: { ...theirs, ...browsers, "krate-owner": await sha("alice") }, token: "krs_alice" });
  await t.COMMANDS.account_logout();
  const ended = t.calls.filter((c) => c.method === "DELETE");
  assert.deepEqual(ended.map((c) => c.path), [`/account/sessions/${(await sha("krs_alice")).slice(0, 16)}`],
    "Sign out asks the hub to end this sign-in, by the id the sessions list shows");
  assert.equal(ended[0].bearer, "krs_alice", "with the token itself as the proof");
  assert.equal(ended[0].stored, "krs_alice", "before the token is forgotten here");
  assert.ok(ended[0].conversations, "and before the person's things are cleared");
  assert.ok(ended[0].keepalive, "the call outlives the page leaving for the front page");
  assert.equal(t.localStorage.getItem("krate_tok"), null, "then the token is forgotten");
  assert.equal(t.localStorage.getItem("krate-sessions"), null, "and their conversations with it");
  console.log("ok  signing out asks the hub to end this sign-in, then forgets it here");
}
{
  // Offline, or the hub refuses: signed out here all the same, nothing thrown.
  const t = tab({ local: { ...theirs, ...browsers }, token: "krs_alice", hubDown: true });
  await t.COMMANDS.account_logout();
  assert.equal(t.calls.filter((c) => c.method === "DELETE").length, 1, "it tried");
  assert.equal(t.ctx.bridge.token, null);
  assert.deepEqual(t.localStorage.keys(), Object.keys(browsers).sort(), "and signed out here regardless");

  // A hub that never answers: given up on after a few seconds.
  const waits = [];
  const slow = tab({ local: { ...theirs, ...browsers }, token: "krs_alice", hubHangs: true, waits });
  await slow.COMMANDS.account_logout();
  assert.equal(waits.length, 1);
  assert.ok(waits[0] > 0 && waits[0] <= 5000, `gives up within five seconds (${waits[0]} ms)`);
  assert.equal(slow.localStorage.getItem("krate_tok"), null, "then signs out here");

  // Signed out already: nothing to end.
  const none = tab({ local: { ...browsers } });
  await none.COMMANDS.account_logout();
  assert.equal(none.calls.length, 0, "no token, no call");
  console.log("ok  offline, refused or slow, signing out still signs out here, quietly");
}

/* ---- another account signing in over the first --------------------------- */
{
  // alice left without signing out (a new sign-in on the login page); bob
  // signs in having typed a request and pasted a key while signed out.
  const t = tab({
    local: { ...theirs, krate_tok: "krs_bob", ...browsers, "krate-owner": await sha("alice") },
    session: { krate_key_pending: JSON.stringify({ vendor: "anthropic", key: KEY, at: Date.now() }), krate_return: "{}" },
    token: "krs_bob",
    me: { user: { login: "bob" } },
  });
  await t.COMMANDS.account_status();
  for (const k of ["krate-sessions", "krate.run.urls.v1", "krate.web.running.v1", "krateSupKeys", "krateMakeitEmail", "krate-name"]) {
    assert.equal(t.localStorage.getItem(k), null, `alice's ${k} is not shown as bob's`);
  }
  assert.equal(t.sessionStorage.getItem("krate_return"), null);
  assert.equal(t.localStorage.getItem("krate_start_request"), theirs.krate_start_request, "bob's own request, typed before signing in, carries on");
  assert.ok(t.calls.some((c) => c.path === "/keys" && c.method === "POST" && c.body.key === KEY), "bob's key went to bob's account");
  assert.equal(t.localStorage.getItem("krate-owner"), await sha("bob"), "the copy is bob's now, by a hash of the login");
  assert.ok(!JSON.stringify([...t.localStorage._map]).includes('"bob"'), "never the login itself");
  assert.equal(t.localStorage.getItem("krate_device"), browsers.krate_device);

  // The same person again keeps their copy.
  const again = tab({ local: t.localStorage, token: "krs_bob", me: { user: { login: "bob" } } });
  again.localStorage.setItem("krate-sessions", "[{\"id\":\"b1\"}]");
  await again.COMMANDS.account_status();
  assert.equal(again.localStorage.getItem("krate-sessions"), "[{\"id\":\"b1\"}]", "signing in as the same account keeps the copy");
  console.log("ok  a different account signing in never sees the first one's conversations");
}

/* ---- the account page's sign-out clears the same things ------------------ */
{
  const list = (name) => {
    const m = new RegExp(`var ${name} = (\\[[^\\]]*\\]);`).exec(accountHtml);
    assert.ok(m, `the account page names ${name}`);
    return JSON.parse(m[1]).sort();
  };
  const t = tab();
  const fromBridge = (names) => names.flatMap((n) => vm.runInContext(n, t.ctx)).filter((v, i, a) => a.indexOf(v) === i).sort();
  assert.deepEqual(list("STUDIO_KEPT"), fromBridge(["PERSON_KEPT", "IN_FLIGHT_KEPT"]), "the account page clears what Studio's sign-out clears");
  assert.deepEqual(list("STUDIO_TAB"), fromBridge(["PERSON_TAB", "IN_FLIGHT_TAB"]));

  const at = accountHtml.indexOf("function forgetHere()");
  const fn = accountHtml.slice(at, accountHtml.indexOf("\n  }\n", at) + 4);
  const local = storage({ ...theirs, ...browsers });
  const session = storage({ krate_key_pending: "{}", krate_return: "{}" });
  vm.runInContext(`var STUDIO_KEPT = ${JSON.stringify(list("STUDIO_KEPT"))}; var STUDIO_TAB = ${JSON.stringify(list("STUDIO_TAB"))};\n${fn}\nforgetHere();`,
    vm.createContext({ localStorage: local, sessionStorage: session }));
  assert.deepEqual(local.keys(), Object.keys(browsers).sort(), "the account page's sign-out leaves only the browser's things");
  assert.deepEqual(session.keys(), []);
  for (const door of ["function done(result) {\n    forgetHere();"]) {
    assert.ok(accountHtml.includes(door), `the account page calls forgetHere on: ${door.split("\n")[0]}`);
  }
  console.log("ok  the account page's sign-out and account deletion clear the same things");
}

/* ---- the account page's Sign out ends the sign-in on the hub (K-1552) ---- */
{
  const slice = (from, to) => {
    const at = accountHtml.indexOf(from);
    assert.ok(at > 0, `the account page has: ${from}`);
    return accountHtml.slice(at, accountHtml.indexOf(to, at) + to.length);
  };
  const forgetFn = slice("function forgetHere()", "\n  }\n");
  const endFn = slice("function endHere()", "\n  }\n");
  const button = slice('$("signout").addEventListener("click"', "\n  });\n");
  const STUDIO = `var STUDIO_KEPT = ${JSON.stringify(vm.runInContext("[...PERSON_KEPT, ...IN_FLIGHT_KEPT]", tab().ctx))}; var STUDIO_TAB = ${JSON.stringify(vm.runInContext("[...PERSON_TAB, ...IN_FLIGHT_TAB]", tab().ctx))};`;
  async function press({ down = false } = {}) {
    const local = storage({ ...theirs, ...browsers });
    const session = storage({ krate_return: "{}" });
    const fetched = [];
    let clicked = null;
    let shown = 0;
    const ctx = vm.createContext({
      localStorage: local,
      sessionStorage: session,
      window: { crypto: webcrypto },
      crypto: webcrypto,
      TextEncoder,
      AbortController,
      setTimeout,
      clearTimeout,
      HUB: "https://hub.krate.tech",
      tok: local.getItem("krate_tok"),
      $: () => ({ addEventListener: (_, fn) => { clicked = fn; } }),
      showLogin: () => { shown += 1; },
      fetch: async (url, opts = {}) => {
        fetched.push({ url, method: opts.method, auth: opts.headers && opts.headers.authorization, stored: local.getItem("krate_tok"), keepalive: Boolean(opts.keepalive) });
        if (down) throw new TypeError("Failed to fetch");
        return new Response(JSON.stringify({ ok: true }), { status: 200 });
      },
    });
    vm.runInContext(`${STUDIO}\n${forgetFn}\n${endFn}\n${button}`, ctx);
    assert.ok(clicked, "Sign out has its handler");
    clicked({ preventDefault() {} });
    for (let i = 0; i < 50 && !shown; i += 1) await new Promise((r) => setImmediate(r));
    return { local, session, fetched, shown };
  }
  const id = (await sha("krs_alice")).slice(0, 16);
  const ok = await press();
  assert.deepEqual(ok.fetched.map((f) => [f.method, f.url, f.auth]), [["DELETE", `https://hub.krate.tech/account/sessions/${id}`, "Bearer krs_alice"]],
    "the account page's Sign out asks the hub to end this sign-in");
  assert.equal(ok.fetched[0].stored, "krs_alice", "before forgetting it");
  assert.ok(ok.fetched[0].keepalive);
  assert.equal(ok.shown, 1, "then shows the sign-in");
  assert.deepEqual(ok.local.keys(), Object.keys(browsers).sort(), "and clears what Studio's sign-out clears");
  const down = await press({ down: true });
  assert.equal(down.shown, 1, "offline, it signs out all the same");
  assert.deepEqual(down.local.keys(), Object.keys(browsers).sort());
  console.log("ok  the account page's Sign out ends the sign-in on the hub first, and signs out here even offline");
}

/* ---- the publish page's Sign out ends the sign-in on the hub too ---- */
{
  const html = readFileSync("docs/landing/publish/index.html", "utf8");
  const take = (from, to) => {
    const at = html.indexOf(from);
    assert.ok(at > 0, `the publish page has: ${from}`);
    return html.slice(at, html.indexOf(to, at) + to.length);
  };
  const code = take("async function endOnHub(tok)", "\n    });\n");
  const t = tab();
  const fromBridge = (names) => names.flatMap((n) => vm.runInContext(n, t.ctx)).filter((v, i, a) => a.indexOf(v) === i).sort();
  const named = (name) => JSON.parse(new RegExp(`const ${name} = (\\[[^\\]]*\\]);`).exec(code)[1]).sort();
  assert.deepEqual(named("STUDIO_KEPT"), fromBridge(["PERSON_KEPT", "IN_FLIGHT_KEPT"]), "the publish page clears what Studio's sign-out clears");
  assert.deepEqual(named("STUDIO_TAB"), fromBridge(["PERSON_TAB", "IN_FLIGHT_TAB"]));
  async function press({ down = false } = {}) {
    const local = storage({ ...theirs, ...browsers });
    const session = storage({ krate_return: "{}" });
    const fetched = [];
    let clicked = null;
    const el = { hidden: false, disabled: false, addEventListener: (_, fn) => { clicked = fn; } };
    const ctx = vm.createContext({
      localStorage: local, sessionStorage: session, window: { crypto: webcrypto }, crypto: webcrypto, TextEncoder, AbortController,
      setTimeout, clearTimeout, HUB: "https://hub.krate.tech", identity: {}, refresh: () => {}, $: () => el,
      fetch: async (url, opts = {}) => {
        fetched.push({ url, method: opts.method, auth: opts.headers && opts.headers.authorization, stored: local.getItem("krate_tok"), keepalive: Boolean(opts.keepalive) });
        if (down) throw new TypeError("Failed to fetch");
        return new Response("{}", { status: 200 });
      },
    });
    vm.runInContext(code, ctx);
    assert.ok(clicked, "the publish page's Sign out has its handler");
    await clicked();
    return { local, session, fetched };
  }
  const id = (await sha("krs_alice")).slice(0, 16);
  const ok = await press();
  assert.deepEqual(ok.local.keys(), Object.keys(browsers).sort(), "the publish page's Sign out leaves only the browser's things");
  assert.deepEqual(ok.session.keys(), []);
  assert.deepEqual(ok.fetched.map((f) => [f.method, f.url, f.auth]), [["DELETE", `https://hub.krate.tech/account/sessions/${id}`, "Bearer krs_alice"]],
    "the publish page's Sign out asks the hub to end this sign-in");
  assert.equal(ok.fetched[0].stored, "krs_alice", "before forgetting it");
  assert.ok(ok.fetched[0].keepalive);
  assert.equal(ok.local.getItem("krate_tok"), null, "then forgets it here");
  const down = await press({ down: true });
  assert.equal(down.local.getItem("krate_tok"), null, "offline, it signs out all the same");
  console.log("ok  the publish page's Sign out ends the sign-in on the hub first");
}

console.log("OK -- a pasted key stays out of localStorage, and signing out takes the person's things with it");
