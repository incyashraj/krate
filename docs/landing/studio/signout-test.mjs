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
function tab({ local = {}, session = {}, token = null, me = { user: { login: "alice" } } } = {}) {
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
    hub: async (path, opts = {}) => {
      calls.push({ path, method: opts.method || "GET", body: opts.body ? JSON.parse(opts.body) : null });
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
  for (const door of ['$("signout").addEventListener("click", function (e) {\n    e.preventDefault();\n    forgetHere();', "function done(result) {\n    forgetHere();"]) {
    assert.ok(accountHtml.includes(door), `the account page calls forgetHere on: ${door.split("\n")[0]}`);
  }
  console.log("ok  the account page's sign-out and account deletion clear the same things");
}

console.log("OK -- a pasted key stays out of localStorage, and signing out takes the person's things with it");
