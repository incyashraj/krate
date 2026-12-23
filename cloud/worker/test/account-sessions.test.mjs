/*
 * Signed-in sessions, and signing out everywhere (src/account-sessions.js),
 * through the hub's real sign-in routes and the real session routes: each
 * sign-in is listed with its kind, the browser it came from and when; the
 * id is not the token; one session or every other one is signed out, and
 * the hub refuses a signed-out token from then on -- for an email sign-in
 * (a Krate session) and for a GitHub sign-in (GitHub's own token, revoked
 * at GitHub). A Krate sign-in costs no more KV writes than before; a GitHub
 * sign-in costs one. GitHub is a stub: nothing here reaches it.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/account-sessions.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert";
import { orgEnv, worker } from "./org-tools.mjs";
import { sessionLabel } from "../src/account-sessions.js";
import { sessionUserOf, sessionKeyOf, indexKeyOf, tokenHash } from "./session-keys.mjs";

const CHROME_MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0.0.0 Safari/537.36";
const SAFARI_IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1";
const FIREFOX_WIN = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:131.0) Gecko/20100101 Firefox/131.0";
const EDGE_WIN = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0.0.0 Safari/537.36 Edg/129.0.0.0";

/* GitHub, for the sign-in round trip and the revocation: each code is
 * exchanged for the next token in `issue`; /user answers zed for those
 * tokens and 401 once one is revoked; the OAuth app's revocation endpoint
 * records what it was asked to revoke. Anything else goes on. */
const gh = { issue: [], tokens: new Set(), revoked: new Set(), revokeCalls: [], grantCalls: [] };
const before = globalThis.fetch;
globalThis.fetch = async (input, init = {}) => {
  const url = String((input && input.url) || input);
  const headers = new Headers((input && input.headers) || init.headers || {});
  if (url === "https://github.com/login/oauth/access_token") {
    const token = gh.issue.shift();
    gh.tokens.add(token);
    return new Response(JSON.stringify({ access_token: token }), { headers: { "content-type": "application/json" } });
  }
  if (url === "https://api.github.com/user") {
    const token = (headers.get("authorization") || "").replace(/^Bearer\s+/i, "");
    if (gh.revoked.has(token)) return new Response("Bad credentials", { status: 401 });
    if (gh.tokens.has(token)) {
      return new Response(JSON.stringify({ id: 7007, login: "zed", name: "Zed", avatar_url: "" }), { headers: { "content-type": "application/json" } });
    }
  }
  const revoke = url.match(/^https:\/\/api\.github\.com\/applications\/([^/]+)\/token$/);
  if (revoke && (init.method || "GET") === "DELETE") {
    const { access_token } = JSON.parse(init.body);
    gh.revokeCalls.push({ client: revoke[1], auth: headers.get("authorization"), token: access_token });
    if (!gh.tokens.has(access_token) || gh.revoked.has(access_token)) return new Response(null, { status: 404 });
    gh.revoked.add(access_token);
    return new Response(null, { status: 204 });
  }
  // The whole grant (every token Krate's OAuth app gave the person): only
  // an account deletion asks for that. Recorded so a test can say so.
  if (/^https:\/\/api\.github\.com\/applications\/[^/]+\/grant$/.test(url) && (init.method || "GET") === "DELETE") {
    gh.grantCalls.push(JSON.parse(init.body).access_token);
    return new Response(null, { status: 204 });
  }
  return before(input, init);
};

async function hit(env, method, path, { token, ua } = {}) {
  const h = {};
  if (token) h.authorization = `Bearer ${token}`;
  if (ua) h["user-agent"] = ua;
  const res = await worker.fetch(new Request(`https://hub.example${path}`, { method, headers: h }), env);
  const text = await res.text();
  let body = null;
  try {
    body = text ? JSON.parse(text) : null;
  } catch {
    body = text;
  }
  return { status: res.status, body, headers: res.headers };
}

/* Count every KV write, so a test can say what a sign-in cost. */
function counting(env) {
  const writes = [];
  const put = env.APPS.put;
  env.APPS.put = async (k, v, o) => {
    writes.push(k);
    return put(k, v, o);
  };
  return writes;
}

/* The real email-link sign-in: the link's record, then the click. */
let links = 0;
async function emailSignIn(env, email, ua) {
  const t = `link${++links}`;
  env._kv.set(`email:${t}`, JSON.stringify({ email, from: "web", nonce: "", app_nonce: "" }));
  const res = await hit(env, "GET", `/login/email/verify?t=${t}`, { ua });
  assert.strictEqual(res.status, 302, JSON.stringify(res.body));
  const token = new URLSearchParams(res.headers.get("location").split("#")[1]).get("token");
  assert.match(token, /^krs_/);
  return token;
}

/* The real GitHub web sign-in: start's state, then GitHub's callback. */
let states = 0;
async function githubSignIn(env, token, ua) {
  const state = `state-${++states}`;
  env._kv.set(`login:${state}`, JSON.stringify({ from: "web", nonce: "", app_nonce: "" }));
  gh.issue.push(token);
  const res = await hit(env, "GET", `/login/callback?state=${state}&code=c${states}`, { ua });
  assert.strictEqual(res.status, 302, JSON.stringify(res.body));
  assert.strictEqual(new URLSearchParams(res.headers.get("location").split("#")[1]).get("token"), token);
  return token;
}

const list = (env, token) => hit(env, "GET", "/account/sessions", { token });

test("each sign-in is listed with its kind, its browser and when; the id is not the token; this one is current", async () => {
  const env = orgEnv();
  const writes = counting(env);
  const a = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  // A Krate sign-in writes what it wrote before: the session and its index entry.
  assert.deepStrictEqual(writes.filter((k) => k.startsWith("session:") || k.startsWith("usess:")).map((k) => k.split(":")[0]), ["session", "usess"]);
  const b = await emailSignIn(env, "ana@corp.example", SAFARI_IPHONE);
  const r = await list(env, a);
  assert.strictEqual(r.status, 200, JSON.stringify(r.body));
  assert.deepStrictEqual(Object.keys(r.body), ["sessions"]);
  assert.strictEqual(r.body.sessions.length, 2);
  for (const s of r.body.sessions) {
    assert.deepStrictEqual(Object.keys(s).sort(), ["created_at", "current", "id", "kind", "label"]);
    assert.match(s.id, /^[0-9a-f]{16}$/);
    assert.strictEqual(s.kind, "email");
    assert.ok(Math.abs(s.created_at - Date.now() / 1000) < 60);
  }
  const [first, second] = r.body.sessions;
  assert.deepStrictEqual([first.current, first.label], [true, "Chrome on Mac"], "the one asking, first");
  assert.deepStrictEqual([second.current, second.label], [false, "Safari on iPhone"]);
  const raw = JSON.stringify(r.body);
  assert.ok(!raw.includes(a.slice(4)) && !raw.includes(b.slice(4)), "no token, or any part of one, in the answer");
  assert.strictEqual(r.headers.get("access-control-allow-origin"), "*");
  assert.deepStrictEqual((await list(env, b)).body.sessions.map((s) => [s.label, s.current]), [["Safari on iPhone", true], ["Chrome on Mac", false]]);
  assert.deepStrictEqual((await list(env, null)).status, 401);
  assert.deepStrictEqual((await list(env, "krs_madeup")).status, 401);
});

test("signing one session out ends it: the hub refuses its token from then on", async () => {
  const env = orgEnv();
  const a = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  const b = await emailSignIn(env, "ana@corp.example", FIREFOX_WIN);
  const other = await emailSignIn(env, "bo@corp.example", EDGE_WIN);
  const bId = (await list(env, a)).body.sessions.find((s) => !s.current).id;
  // Someone else's session is not theirs to end.
  const othersId = (await list(env, other)).body.sessions[0].id;
  assert.deepStrictEqual([(await hit(env, "DELETE", `/account/sessions/${othersId}`, { token: a })).status], [404]);
  assert.strictEqual((await list(env, other)).status, 200, "still signed in");

  const del = await hit(env, "DELETE", `/account/sessions/${bId}`, { token: a });
  assert.deepStrictEqual([del.status, del.body], [200, { ok: true }]);
  assert.strictEqual((await list(env, b)).status, 401, "the signed-out token is refused");
  assert.strictEqual((await hit(env, "GET", "/orgs", { token: b })).status, 401, "everywhere the hub checks a sign-in");
  assert.deepStrictEqual((await list(env, a)).body.sessions.map((s) => s.label), ["Chrome on Mac"]);
  assert.strictEqual((await hit(env, "DELETE", `/account/sessions/${bId}`, { token: a })).status, 404, "already ended");
  // Signing out the session making the call.
  const aId = (await list(env, a)).body.sessions[0].id;
  assert.strictEqual((await hit(env, "DELETE", `/account/sessions/${aId}`, { token: a })).status, 200);
  assert.strictEqual((await list(env, a)).status, 401);
});

/* K-1552: Sign out on the web (Studio's account_logout, the account page's
 * button) ends the session it signs out, on the hub, by the id it works
 * out from its own token: the first 16 hex of its SHA-256, the id the list
 * shows. It must work for a sign-in the index does not list yet (KV's list
 * lags a minute), and a GitHub one ends that one token at GitHub, never
 * Krate's whole grant: the person's other GitHub sign-ins, the desktop
 * app's among them, stay. */
test("signing out on the web ends this session on the hub: its token is refused after, the others stay", async () => {
  const webId = (token) => tokenHash(token).slice(0, 16);
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret", KEY_WRAP_SECRET: "wrap-secret" });

  // An email sign-in, so fresh the index does not list it yet.
  const tab = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  const phone = await emailSignIn(env, "ana@corp.example", SAFARI_IPHONE);
  const userId = sessionUserOf(env, tab);
  env._kv.delete(indexKeyOf(userId, tab));
  assert.strictEqual((await hit(env, "GET", "/me", { token: tab })).status, 200, "signed in before");
  const out = await hit(env, "DELETE", `/account/sessions/${webId(tab)}`, { token: tab });
  assert.deepStrictEqual([out.status, out.body], [200, { ok: true }]);
  assert.strictEqual((await hit(env, "GET", "/me", { token: tab })).status, 401, "a copied token stops working");
  assert.strictEqual((await hit(env, "GET", "/orgs", { token: tab })).status, 401);
  assert.ok(!env._kv.has(sessionKeyOf(tab)), "the session is gone from the hub");
  assert.strictEqual((await hit(env, "GET", "/me", { token: phone })).status, 200, "the phone stays signed in");

  // A GitHub sign-in: that one token is revoked at GitHub; the grant is not.
  const web = await githubSignIn(env, "gho_web_signout", CHROME_MAC);
  const desktop = await githubSignIn(env, "gho_desktop_stays", FIREFOX_WIN);
  assert.strictEqual((await hit(env, "GET", "/me", { token: web })).status, 200);
  const grants = gh.grantCalls.length;
  const gone = await hit(env, "DELETE", `/account/sessions/${webId(web)}`, { token: web });
  assert.deepStrictEqual([gone.status, gone.body], [200, { ok: true }]);
  assert.strictEqual(gh.revokeCalls.at(-1).token, web, "GitHub was asked to end this token");
  assert.strictEqual(gh.grantCalls.length, grants, "and not Krate's whole grant");
  assert.strictEqual((await hit(env, "GET", "/me", { token: web })).status, 401, "a copied GitHub token stops working on the hub");
  assert.strictEqual((await hit(env, "GET", "/me", { token: desktop })).status, 200, "the desktop's GitHub sign-in stays");
});

test("signing out everywhere else keeps this session and ends the rest", async () => {
  const env = orgEnv();
  const a = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  const rest = [await emailSignIn(env, "ana@corp.example", SAFARI_IPHONE), await emailSignIn(env, "ana@corp.example", FIREFOX_WIN), await emailSignIn(env, "ana@corp.example", EDGE_WIN)];
  // An index entry from before sessions carried their details still lists.
  const userId = sessionUserOf(env, a);
  env._kv.set("session:krs_fromlastmonth", userId);
  env._kv.set(`usess:${userId}:krs_fromlastmonth`, "1");
  const old = (await list(env, a)).body.sessions.find((s) => s.created_at === null);
  assert.deepStrictEqual([old.label, old.kind, old.current], ["A browser", "email", false]);
  const r = await hit(env, "POST", "/account/sessions/revoke-others", { token: a });
  assert.deepStrictEqual([r.status, r.body], [200, { revoked: 4 }]);
  for (const t of [...rest, "krs_fromlastmonth"]) assert.strictEqual((await list(env, t)).status, 401, "ended");
  assert.deepStrictEqual((await list(env, a)).body.sessions.map((s) => [s.label, s.current]), [["Chrome on Mac", true]]);
  assert.deepStrictEqual((await hit(env, "POST", "/account/sessions/revoke-others", { token: a })).body, { revoked: 0 });
});

test("a GitHub sign-in is listed (one write) and signed out at GitHub, so the hub refuses it after", async () => {
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret", KEY_WRAP_SECRET: "wrap-secret" });
  const writes = counting(env);
  const one = await githubSignIn(env, "gho_zed_one", CHROME_MAC);
  assert.deepStrictEqual(writes.filter((k) => k.startsWith("usess:")).length, 1, "the one index entry");
  writes.length = 0;
  const two = await githubSignIn(env, "gho_zed_two", FIREFOX_WIN);
  // A returning GitHub account: the index entry is the only write.
  assert.deepStrictEqual(writes.filter((k) => !k.startsWith("login:")).map((k) => k.split(":")[0]), ["usess"]);

  const r = await list(env, one);
  assert.strictEqual(r.status, 200, JSON.stringify(r.body));
  assert.deepStrictEqual(r.body.sessions.map((s) => [s.kind, s.label, s.current]), [["github", "Chrome on Mac", true], ["github", "Firefox on Windows", false]]);
  assert.ok(!JSON.stringify(r.body).includes("zed_two"));
  // The other one has been used, so the hub holds its six-hour identity cache.
  assert.strictEqual((await list(env, two)).status, 200);
  assert.ok([...env._kv.keys()].some((k) => k.startsWith("token:")), "the cache exists");

  const out = await hit(env, "POST", "/account/sessions/revoke-others", { token: one });
  assert.deepStrictEqual([out.status, out.body], [200, { revoked: 1 }]);
  assert.deepStrictEqual(gh.revokeCalls.at(-1), { client: "Ov23liV2n8Dxi0okyv0F", auth: `Basic ${btoa("Ov23liV2n8Dxi0okyv0F:gh-secret")}`, token: two });
  assert.strictEqual((await list(env, two)).status, 401, "GitHub's token is refused once revoked");
  assert.strictEqual((await hit(env, "GET", "/orgs", { token: two })).status, 401);
  assert.strictEqual((await list(env, one)).status, 200, "this one stays");
  assert.deepStrictEqual((await list(env, one)).body.sessions.length, 1);
});

test("without the GitHub secret a GitHub session cannot be signed out, and says so; a test sign-in is one session", async () => {
  const env = orgEnv();
  const one = await githubSignIn(env, "gho_zed_three", CHROME_MAC);
  await githubSignIn(env, "gho_zed_four", SAFARI_IPHONE);
  const otherId = (await list(env, one)).body.sessions.find((s) => !s.current).id;
  const r = await hit(env, "DELETE", `/account/sessions/${otherId}`, { token: one });
  assert.deepStrictEqual([r.status, r.body.error], [502, "not-revocable"]);
  assert.strictEqual((await list(env, one)).body.sessions.length, 2, "nothing was dropped");
  assert.deepStrictEqual((await hit(env, "POST", "/account/sessions/revoke-others", { token: one })).body, { revoked: 0 });

  const local = orgEnv({ PUBLIC_BASE: "http://127.0.0.1:8787", KRATE_TEST_IDENTITIES: "tok-alice=alice" });
  const t = await hit(local, "GET", "/account/sessions", { token: "tok-alice", ua: CHROME_MAC });
  assert.strictEqual(t.status, 200);
  assert.strictEqual(t.body.sessions.length, 1);
  assert.deepStrictEqual([t.body.sessions[0].current, t.body.sessions[0].kind, t.body.sessions[0].label, t.body.sessions[0].created_at], [true, "github", "Chrome on Mac", null]);
  assert.deepStrictEqual((await hit(local, "POST", "/account/sessions/revoke-others", { token: "tok-alice" })).body, { revoked: 0 });
  assert.strictEqual((await hit(local, "DELETE", `/account/sessions/${t.body.sessions[0].id}`, { token: "tok-alice" })).status, 409);
});

test("labels read as a person says them", () => {
  assert.strictEqual(sessionLabel(CHROME_MAC), "Chrome on Mac");
  assert.strictEqual(sessionLabel(SAFARI_IPHONE), "Safari on iPhone");
  assert.strictEqual(sessionLabel(FIREFOX_WIN), "Firefox on Windows");
  assert.strictEqual(sessionLabel(EDGE_WIN), "Edge on Windows");
  assert.strictEqual(sessionLabel(CHROME_MAC, "app"), "Krate on Mac", "handed to the desktop app");
  assert.strictEqual(sessionLabel("Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/131.0"), "Firefox on Linux");
  assert.strictEqual(sessionLabel(""), "A browser");
});

/* K-1543: a GitHub sign-in's index entry is named by the token's hash and
 * holds the token sealed; nothing in KV names or holds the raw token. */

/* Every put, with its options, so a test can read the expiry it set. */
function puts(env) {
  const seen = [];
  const put = env.APPS.put;
  env.APPS.put = async (k, v, o) => {
    seen.push({ k, v, o: o || {} });
    return put(k, v, o);
  };
  return seen;
}
const sha256 = async (s) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)))].map((b) => b.toString(16).padStart(2, "0")).join("");
const nothingHolds = (env, token) => {
  for (const [k, v] of env._kv) {
    assert.ok(!k.includes(token), `a key names the token: ${k}`);
    assert.ok(!String(v).includes(token), `a value holds the token in the clear: ${k}`);
  }
};

test("a GitHub sign-in is indexed by its token's hash, sealed, and still signs out at GitHub", async () => {
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret", KEY_WRAP_SECRET: "wrap-secret" });
  const one = await githubSignIn(env, "gho_hash_one", CHROME_MAC);
  const two = await githubSignIn(env, "gho_hash_two", FIREFOX_WIN);
  const userId = env._kv.get("ghlogin:zed");
  for (const t of [one, two]) {
    const key = `usess:${userId}:gh-${await sha256(t)}`;
    assert.ok(env._kv.has(key), `indexed by hash: ${key}`);
    const held = JSON.parse(env._kv.get(key));
    assert.deepStrictEqual([held.kind, Boolean(held.sealed && held.sealed.iv && held.sealed.body)], ["github", true]);
    nothingHolds(env, t);
  }
  // The list's ids are what they always were: the first 16 hex of the hash.
  const r = await list(env, one);
  assert.deepStrictEqual(r.body.sessions.map((s) => s.id).sort(), [(await sha256(one)).slice(0, 16), (await sha256(two)).slice(0, 16)].sort());
  // Signing the other one out opens its sealed token to ask GitHub.
  const out = await hit(env, "POST", "/account/sessions/revoke-others", { token: one });
  assert.deepStrictEqual(out.body, { revoked: 1 });
  assert.strictEqual(gh.revokeCalls.at(-1).token, two, "GitHub was handed the real token");
  assert.ok(!env._kv.has(`usess:${userId}:gh-${await sha256(two)}`));
  assert.strictEqual((await list(env, two)).status, 401);
  // And the one asking signs itself out by its id.
  const del = await hit(env, "DELETE", `/account/sessions/${(await sha256(one)).slice(0, 16)}`, { token: one });
  assert.deepStrictEqual([del.status, del.body], [200, { ok: true }]);
  assert.ok(![...env._kv.keys()].some((k) => k.startsWith(`usess:${userId}:`)));
});

test("people signed in with GitHub before the change stay signed in; their entry moves to its hash the first time it is read", async () => {
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret", KEY_WRAP_SECRET: "wrap-secret" });
  const fresh = await githubSignIn(env, "gho_move_new", CHROME_MAC);
  const userId = env._kv.get("ghlogin:zed");
  // A sign-in from last month, indexed the old way: by the token itself.
  const old = "gho_move_lastmonth";
  gh.tokens.add(old);
  const created = Math.floor(Date.now() / 1000) - 30 * 24 * 3600;
  env._kv.set(`usess:${userId}:${old}`, JSON.stringify({ kind: "github", label: "Safari on iPhone", created_at: created }));
  const seen = puts(env);

  // Still signed in: the hub checks GitHub tokens against GitHub, not the index.
  assert.strictEqual((await hit(env, "GET", "/orgs", { token: old })).status, 200);
  const listed = await list(env, old);
  assert.strictEqual(listed.status, 200, JSON.stringify(listed.body));
  const mine = listed.body.sessions.find((s) => s.current);
  assert.deepStrictEqual([mine.id, mine.label, mine.kind, mine.created_at], [(await sha256(old)).slice(0, 16), "Safari on iPhone", "github", created], "the same session, the same id");
  assert.strictEqual(listed.body.sessions.length, 2);
  // Moved: the old key is gone, the hashed one holds it sealed, on the
  // same one-year clock it had.
  const moved = `usess:${userId}:gh-${await sha256(old)}`;
  assert.ok(!env._kv.has(`usess:${userId}:${old}`), "the key naming the token is gone");
  assert.ok(env._kv.has(moved));
  assert.strictEqual(seen.find((p) => p.k === moved).o.expiration, created + 365 * 24 * 3600);
  nothingHolds(env, old);
  // Reading again moves nothing more.
  seen.length = 0;
  await list(env, old);
  assert.deepStrictEqual(seen.map((p) => p.k), []);
  // And it can still be signed out from the other session, at GitHub.
  const out = await hit(env, "POST", "/account/sessions/revoke-others", { token: fresh });
  assert.deepStrictEqual(out.body, { revoked: 1 });
  assert.strictEqual(gh.revokeCalls.at(-1).token, old);
  assert.strictEqual((await list(env, old)).status, 401);
});

test("deleting an account checks a fresh GitHub sign-in by its hash, moving an old entry once", async () => {
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret", KEY_WRAP_SECRET: "wrap-secret" });
  await githubSignIn(env, "gho_fresh_seed", CHROME_MAC);
  const userId = env._kv.get("ghlogin:zed");
  const old = "gho_fresh_old";
  gh.tokens.add(old);
  env._kv.set(`usess:${userId}:${old}`, JSON.stringify({ kind: "github", label: "A browser", created_at: Math.floor(Date.now() / 1000) - 60 }));
  const view = await hit(env, "GET", "/me/delete", { token: old });
  assert.strictEqual(view.status, 200, JSON.stringify(view.body));
  assert.strictEqual(view.body.fresh, true, "a sign-in a minute old is fresh");
  assert.ok(!env._kv.has(`usess:${userId}:${old}`) && env._kv.has(`usess:${userId}:gh-${await sha256(old)}`));
  assert.strictEqual((await hit(env, "GET", "/me/delete", { token: old })).body.fresh, true, "and found by its hash after");
});

test("the nightly run moves old GitHub entries nobody reads, a page a night, then lists no more", async () => {
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret", KEY_WRAP_SECRET: "wrap-secret" });
  const userId = "u-sleepy";
  const tokens = ["gho_sleepy_a", "gho_sleepy_b", "gho_sleepy_c"];
  for (const t of tokens) env._kv.set(`usess:${userId}:${t}`, JSON.stringify({ kind: "github", label: "A browser", created_at: 1 }));
  env._kv.set(`usess:${userId}:krs_untouched`, JSON.stringify({ kind: "email" }));
  let lists = 0;
  const list0 = env.APPS.list;
  env.APPS.list = async (o) => {
    if (o && o.prefix === "usess:") lists += 1;
    return list0(o);
  };
  await worker.scheduled({ cron: "17 3 * * *" }, env);
  for (const t of tokens) {
    nothingHolds(env, t);
    assert.ok(env._kv.has(`usess:${userId}:gh-${await sha256(t)}`));
  }
  assert.ok(!env._kv.has(`usess:${userId}:gh-${await sha256("krs_untouched")}`), "a Krate session's entry is never taken for a GitHub one");
  assert.strictEqual(JSON.parse(env._kv.get("sweep:github-index")).done, true);
  const after = lists;
  await worker.scheduled({ cron: "17 3 * * *" }, env);
  assert.strictEqual(lists, after, "done: the next night lists nothing");
});

test("without KEY_WRAP_SECRET a GitHub sign-in keeps no token at all: listed, and it signs itself out", async () => {
  const env = orgEnv({ GITHUB_CLIENT_SECRET: "gh-secret" });
  const one = await githubSignIn(env, "gho_nowrap_one", CHROME_MAC);
  const two = await githubSignIn(env, "gho_nowrap_two", SAFARI_IPHONE);
  for (const t of [one, two]) nothingHolds(env, t);
  const other = (await list(env, one)).body.sessions.find((s) => !s.current).id;
  assert.strictEqual((await hit(env, "DELETE", `/account/sessions/${other}`, { token: one })).status, 502, "nothing to hand GitHub, and it says so");
  const self = (await list(env, one)).body.sessions.find((s) => s.current).id;
  assert.strictEqual((await hit(env, "DELETE", `/account/sessions/${self}`, { token: one })).status, 200);
  assert.strictEqual(gh.revokeCalls.at(-1).token, one);
});

/* K-1549: a Krate session (an email link, Google, Apple, a company sign-in)
 * is kept under its token's hash, `session:ks-<hex>` and
 * `usess:<user>:ks-<hex>`; one from before the change still signs in and
 * moves there the first time it is used, keeping its expiry. */
const oldToken = (digit) => `krs_${String(digit).repeat(32)}`;
const nowSec = () => Math.floor(Date.now() / 1000);
const holdsNoKrateToken = (env, token) => {
  nothingHolds(env, token);
  nothingHolds(env, token.slice(4));
};

test("no KV key or value holds a Krate sign-in token, signed in, used, listed or signed out", async () => {
  const env = orgEnv();
  const a = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  const b = await emailSignIn(env, "ana@corp.example", SAFARI_IPHONE);
  const userId = sessionUserOf(env, a);
  assert.ok(userId, "found under the token's hash");
  for (const t of [a, b]) {
    assert.ok(env._kv.has(sessionKeyOf(t)) && env._kv.has(indexKeyOf(userId, t)), "kept under its hash");
    holdsNoKrateToken(env, t);
  }
  assert.strictEqual((await hit(env, "GET", "/me", { token: a })).status, 200);
  const r = await list(env, a);
  assert.deepStrictEqual(r.body.sessions.map((s) => s.id).sort(), [tokenHash(a).slice(0, 16), tokenHash(b).slice(0, 16)].sort(), "the ids are what they always were");
  assert.strictEqual((await hit(env, "DELETE", `/account/sessions/${tokenHash(b).slice(0, 16)}`, { token: a })).status, 200);
  assert.ok(!env._kv.has(sessionKeyOf(b)) && !env._kv.has(indexKeyOf(userId, b)), "signing out takes both");
  assert.strictEqual((await list(env, b)).status, 401);
  for (const t of [a, b]) holdsNoKrateToken(env, t);
});

test("a Krate sign-in from before the change still signs in, and moves once to its hash with the expiry it had", async () => {
  const env = orgEnv();
  const a = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  const userId = sessionUserOf(env, a);
  // A Google sign-in from last month, kept the old way: named by its token.
  const old = oldToken(7);
  const created = nowSec() - 30 * 24 * 3600;
  const meta = { kind: "google", label: "Safari on iPhone", created_at: created };
  env._kv.set(`session:${old}`, userId);
  env._kv.set(`usess:${userId}:${old}`, JSON.stringify(meta));
  const seen = puts(env);

  assert.strictEqual((await hit(env, "GET", "/me", { token: old })).status, 200, "still signed in");
  const until = created + 90 * 24 * 3600;
  assert.deepStrictEqual(
    seen.filter((p) => /^(session|usess):/.test(p.k)).map((p) => [p.k, p.o.expiration]),
    [[sessionKeyOf(old), until], [indexKeyOf(userId, old), until]],
    "moved in two writes, on the 90-day clock it started",
  );
  assert.ok(!env._kv.has(`session:${old}`) && !env._kv.has(`usess:${userId}:${old}`), "the keys naming it are gone");
  assert.strictEqual(env._kv.get(sessionKeyOf(old)), userId, "the same account");
  assert.deepStrictEqual(JSON.parse(env._kv.get(indexKeyOf(userId, old))), meta);
  holdsNoKrateToken(env, old);
  const mine = (await list(env, old)).body.sessions.find((s) => s.current);
  assert.deepStrictEqual([mine.id, mine.kind, mine.label, mine.created_at], [tokenHash(old).slice(0, 16), "google", "Safari on iPhone", created], "the same session in the list");

  // Every lookup after that is one read and no write.
  seen.length = 0;
  for (const path of ["/me", "/account/sessions", "/me"]) assert.strictEqual((await hit(env, "GET", path, { token: old })).status, 200);
  assert.deepStrictEqual(seen.map((p) => p.k), [], "a lookup writes nothing");

  // A session from before its list entry carried a time: KV's own expiry.
  const older = oldToken(8);
  const kvSays = nowSec() + 5 * 24 * 3600;
  env._kv.set(`session:${older}`, userId);
  env._kv.set(`usess:${userId}:${older}`, "1");
  const list0 = env.APPS.list;
  env.APPS.list = async (o) => {
    const r = await list0(o);
    return { ...r, keys: r.keys.map((k) => (k.name === `session:${older}` ? { ...k, expiration: kvSays } : k)) };
  };
  assert.strictEqual((await hit(env, "GET", "/me", { token: older })).status, 200);
  assert.deepStrictEqual(seen.filter((p) => /^(session|usess):/.test(p.k)).map((p) => [p.k, p.o.expiration]), [[sessionKeyOf(older), kvSays], [indexKeyOf(userId, older), kvSays]]);
  holdsNoKrateToken(env, older);
  // A token nobody issued is still refused, and writes nothing.
  seen.length = 0;
  assert.strictEqual((await hit(env, "GET", "/me", { token: oldToken(9) })).status, 401);
  assert.deepStrictEqual(seen.map((p) => p.k), []);
});

test("signing out ends Krate sign-ins from before the change: used, unused, one by one or all the others", async () => {
  const env = orgEnv();
  const a = await emailSignIn(env, "ana@corp.example", CHROME_MAC);
  const userId = sessionUserOf(env, a);
  const [used, unused, byId] = [oldToken(1), oldToken(2), oldToken(3)];
  for (const t of [used, unused, byId]) {
    env._kv.set(`session:${t}`, userId);
    env._kv.set(`usess:${userId}:${t}`, JSON.stringify({ kind: "email", label: "A browser", created_at: nowSec() - 3600 }));
  }
  // An entry whose session ended another way is left off, as before.
  env._kv.set(`usess:${userId}:${oldToken(4)}`, JSON.stringify({ kind: "email", label: "A browser", created_at: nowSec() - 3600 }));
  assert.strictEqual((await hit(env, "GET", "/me", { token: used })).status, 200);
  // The list moves the ones nobody has used since.
  const r = await list(env, a);
  assert.strictEqual(r.body.sessions.length, 4);
  for (const t of [used, unused, byId]) holdsNoKrateToken(env, t);
  const del = await hit(env, "DELETE", `/account/sessions/${tokenHash(byId).slice(0, 16)}`, { token: a });
  assert.deepStrictEqual([del.status, del.body], [200, { ok: true }]);
  assert.strictEqual((await list(env, byId)).status, 401);
  const out = await hit(env, "POST", "/account/sessions/revoke-others", { token: a });
  assert.deepStrictEqual(out.body, { revoked: 2 });
  for (const t of [used, unused]) assert.strictEqual((await hit(env, "GET", "/me", { token: t })).status, 401, "ended");
  assert.deepStrictEqual((await list(env, a)).body.sessions.map((s) => s.current), [true]);
  assert.ok(![...env._kv.keys()].some((k) => k.startsWith(`session:`) && env._kv.get(k) === userId && k !== sessionKeyOf(a)), "only this session still names the account");
});

/* A listing that honours limit and cursor, as KV's does, and counts itself. */
function paged(env, counted) {
  const lists = { n: 0 };
  env.APPS.list = async ({ prefix = "", limit = 1000, cursor } = {}) => {
    if (counted.includes(prefix)) lists.n += 1;
    const all = [...env._kv.keys()].filter((k) => k.startsWith(prefix)).sort();
    const from = cursor ? all.findIndex((k) => k > cursor) : 0;
    const page = from < 0 ? [] : all.slice(from, from + limit);
    const done = from < 0 || from + limit >= all.length;
    return { keys: page.map((name) => ({ name })), list_complete: done, cursor: done ? undefined : page[page.length - 1] };
  };
  return lists;
}

test("the nightly run moves Krate sessions nobody uses, a page a night, then lists no more", async () => {
  const env = orgEnv({ SESSION_SWEEP_PAGE: "2" });
  const lists = paged(env, ["session:", "usess:"]);
  const userId = "u-quiet";
  env._kv.set(`user:${userId}`, JSON.stringify({ id: userId, login: "quiet", name: "", avatar_url: "" }));
  const created = nowSec() - 10 * 24 * 3600;
  const quiet = [oldToken("a"), oldToken("b"), oldToken("c")];
  for (const t of quiet) {
    env._kv.set(`session:${t}`, userId);
    env._kv.set(`usess:${userId}:${t}`, JSON.stringify({ kind: "email", label: "A browser", created_at: created }));
  }
  // A list entry whose session has ended: nothing to move, so it goes.
  env._kv.set(`usess:${userId}:${oldToken("d")}`, JSON.stringify({ kind: "email", label: "A browser", created_at: created }));
  const seen = puts(env);
  const oldShape = () => [...env._kv.keys()].filter((k) => /^session:krs_|^usess:[^:]+:krs_/.test(k));
  assert.ok(oldShape().length >= 10, "the fixture holds old sessions: orgEnv's people and these");

  let nights = 0;
  while (!(env._kv.get("sweep:krate-index") && JSON.parse(env._kv.get("sweep:krate-index")).done) && nights < 30) {
    await worker.scheduled({ cron: "17 3 * * *" }, env);
    nights += 1;
  }
  assert.ok(nights > 3, `a page a night, not all at once (${nights} nights)`);
  assert.deepStrictEqual(oldShape(), [], "no key names a Krate token");
  for (const t of quiet) {
    holdsNoKrateToken(env, t);
    assert.strictEqual(seen.find((p) => p.k === sessionKeyOf(t)).o.expiration, created + 90 * 24 * 3600, "on the clock it had");
  }
  assert.ok(!env._kv.has(indexKeyOf(userId, oldToken("d"))), "an ended session's entry is not moved");
  seen.length = 0;
  assert.strictEqual((await hit(env, "GET", "/me", { token: quiet[0] })).status, 200, "still signed in, already moved");
  assert.strictEqual((await hit(env, "GET", "/me", { token: "krs_alice" })).status, 200, "everyone else too");
  assert.deepStrictEqual(seen.map((p) => p.k).filter((k) => /^(session|usess):/.test(k)), []);
  const after = lists.n;
  await worker.scheduled({ cron: "17 3 * * *" }, env);
  await worker.scheduled({ cron: "17 3 * * *" }, env);
  assert.strictEqual(lists.n, after, "done: later nights list nothing");
});
