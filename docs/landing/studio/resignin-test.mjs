// Signing in over an existing sign-in ends the one it replaces on the hub
// (K-1560, the website's part).
//
// /login/done wrote the new session over the browser's krate_tok and
// nothing else, so the token it replaced kept working on the hub for the
// rest of its 90 days -- a GitHub token for good -- with nothing left in
// this browser that could ever end it. Runs the SHIPPED /login/signin.js
// and /login/done's own script in a small fake browser that records every
// request and the moment the page leaves.
//
//   node docs/landing/studio/resignin-test.mjs
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { webcrypto } from "node:crypto";
import assert from "node:assert/strict";

const signinJs = readFileSync("docs/landing/login/signin.js", "utf8");
const doneHtml = readFileSync("docs/landing/login/done/index.html", "utf8");
const doneScript = (() => {
  const blocks = [...doneHtml.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
  return blocks[blocks.length - 1];
})();

const sha = async (s) => [...new Uint8Array(await webcrypto.subtle.digest("SHA-256", new TextEncoder().encode(s)))]
  .map((b) => b.toString(16).padStart(2, "0")).join("");
const idOf = async (t) => (await sha(t)).slice(0, 16);
const settle = () => new Promise((r) => setTimeout(r, 30));

/// One browser with `seed` in its storage, finishing a sign-in at /login/done.
async function finish({ seed = {}, token = "krs_bob", next = "studio", ours = true, app = false, hub = "answers", digest = "works" } = {}) {
  const m = new Map(Object.entries(seed));
  const localStorage = {
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => { m.set(k, String(v)); },
    removeItem: (k) => { m.delete(k); },
  };
  const events = [];
  const els = {};
  const element = () => ({ textContent: "", href: "", classList: { add() {}, remove() {} } });
  const leave = (to) => events.push({ left: to, stored: localStorage.getItem("krate_tok") });
  const location = {
    search: app ? "?app=1" : "", pathname: "/login/done/", origin: "https://krate.tech",
    replace: leave,
    set href(to) { leave(to); },
    get href() { return "https://krate.tech/login/done/"; },
  };
  const subtle = digest === "hangs"
    ? { digest: () => new Promise(() => {}) }
    : webcrypto.subtle;
  const ctx = {
    localStorage, location, URLSearchParams, Date, JSON, Uint8Array, TextEncoder, setTimeout, clearTimeout,
    crypto: { getRandomValues: (b) => webcrypto.getRandomValues(b), subtle },
    history: { replaceState() {} },
    document: { title: "", getElementById: (id) => (els[id] ||= element()) },
    fetch: (url, init = {}) => {
      const headers = init.headers || {};
      events.push({
        url: String(url),
        method: init.method || "GET",
        bearer: String(headers.authorization || headers.Authorization || ""),
        keepalive: Boolean(init.keepalive),
        stored: localStorage.getItem("krate_tok"),
      });
      if (hub === "down") return Promise.reject(new TypeError("Failed to fetch"));
      if (hub === "hangs") return new Promise(() => {});
      if (hub === "refuses") return Promise.resolve({ ok: false, status: 401, json: async () => ({}) });
      return Promise.resolve({ ok: true, status: 200, json: async () => ({ ok: true }) });
    },
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(signinJs, ctx);
  // The nonce this browser kept when the sign-in began, or a stranger's.
  const nonce = ours ? ctx.KrateSignIn.begin() : "f".repeat(32);
  if (next) localStorage.setItem("krate_next", next);
  const fields = new URLSearchParams({ token, login: "bob", nonce });
  if (app) fields.set("app_nonce", "a".repeat(32));
  location.hash = "#" + fields.toString();
  vm.runInContext(doneScript, ctx);
  await settle();
  const ends = events.filter((e) => e.method === "DELETE");
  const left = events.findIndex((e) => e.left);
  return { m, events, ends, left: left < 0 ? null : events[left], leftAt: left };
}

/* ---- bob signs in over alice's sign-in ------------------------------------ */
{
  const r = await finish({ seed: { krate_tok: "krs_alice" } });
  assert.equal(r.m.get("krate_tok"), "krs_bob", "bob is signed in");
  assert.equal(r.ends.length, 1, "the sign-in it replaced is ended, once");
  const end = r.ends[0];
  assert.equal(end.url, `https://hub.krate.tech/account/sessions/${await idOf("krs_alice")}`, "by alice's session id");
  assert.equal(end.bearer, "Bearer krs_alice", "with alice's token as the proof");
  assert.ok(end.keepalive, "as a request that outlives the page");
  assert.ok(r.leftAt > r.events.indexOf(end), "asked before the page leaves for Studio");
  assert.equal(r.left.left, "/app/", "and the page goes on to Studio as before");
  const bob = await idOf("krs_bob");
  assert.ok(!r.ends.some((e) => e.url.endsWith(bob) || e.bearer === "Bearer krs_bob"), "bob's own sign-in is never ended");
  console.log("ok  a sign-in over another one ends the one it replaced on the hub, with its own token, before the page leaves");
}

/* ---- the same alice, signing in again ------------------------------------- */
{
  const r = await finish({ seed: { krate_tok: "krs_alice_old" }, token: "krs_alice_new", next: "account" });
  assert.equal(r.m.get("krate_tok"), "krs_alice_new");
  assert.deepEqual(r.ends.map((e) => e.bearer), ["Bearer krs_alice_old"], "the old one of the same account is ended too");
  assert.equal(r.left.left, "/account/");
  console.log("ok  signing in again as the same person ends the older sign-in");
}

/* ---- nothing replaced, nothing ended --------------------------------------- */
{
  // The harness does see requests: the referral claim goes out.
  const r = await finish({ seed: { krate_ref: "ref-1" } });
  assert.equal(r.m.get("krate_tok"), "krs_bob");
  assert.ok(r.events.some((e) => e.url.endsWith("/referral/claim")), "requests are seen (control)");
  assert.equal(r.ends.length, 0, "no sign-in before: nothing to end");
  assert.equal(r.left.left, "/app/");
  const same = await finish({ seed: { krate_tok: "krs_bob" } });
  assert.equal(same.ends.length, 0, "the very same token again: nothing ended");
  assert.equal(same.m.get("krate_tok"), "krs_bob");
  console.log("ok  with nothing replaced, nothing is ended");
}

/* ---- the hub never stands in the way of the new sign-in -------------------- */
for (const hub of ["down", "refuses", "hangs"]) {
  const r = await finish({ seed: { krate_tok: "krs_alice" }, hub });
  assert.equal(r.m.get("krate_tok"), "krs_bob", `hub ${hub}: bob is signed in`);
  assert.equal(r.ends.length, 1, `hub ${hub}: it was asked`);
  assert.equal(r.left && r.left.left, "/app/", `hub ${hub}: the page goes on without waiting for an answer`);
}
{
  // Even a browser whose hashing never finishes moves on, soon.
  const started = Date.now();
  const r = await finish({ seed: { krate_tok: "krs_alice" }, digest: "hangs" });
  await new Promise((res) => setTimeout(res, 700));
  const leftNow = r.events.find((e) => e.left);
  assert.equal(r.m.get("krate_tok"), "krs_bob");
  assert.equal(leftNow && leftNow.left, "/app/", "a hashing that never finishes still lets the page go on");
  assert.ok(Date.now() - started < 2000);
  console.log("ok  offline, refused, silent or stuck, the new sign-in goes on at once");
}

/* ---- a sign-in this browser did not start ends nothing --------------------- */
{
  const forged = await finish({ seed: { krate_tok: "krs_alice" }, ours: false });
  assert.equal(forged.m.get("krate_tok"), "krs_alice", "a forged link leaves alice signed in");
  assert.equal(forged.ends.length, 0, "and cannot end her sign-in");
  const desk = await finish({ seed: { krate_tok: "krs_alice" }, app: true, next: "" });
  assert.equal(desk.m.get("krate_tok"), "krs_alice", "a desktop sign-in leaves the website's alone");
  assert.equal(desk.ends.length, 0, "and ends nothing here");
  console.log("ok  a forged link or a desktop sign-in ends nothing in this browser");
}

console.log("OK -- signing in over another sign-in ends the one it replaced");
