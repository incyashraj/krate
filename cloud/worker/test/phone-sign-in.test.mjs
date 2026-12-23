/* Signing in from the phone Player (IC-1015).
 *
 * The Krate Player for iPhone opens the hub's own sign-in pages in a
 * sign-in sheet (ASWebAuthenticationSession) with `from=phone` and its own
 * nonce. A finished sign-in comes back to krate-player://signed-in with the
 * session and that nonce in the fragment, and nowhere else. An emailed link
 * is opened in the browser and lands at the same address, which opens the
 * Player. The account is the same one the web and Studio use, so a person
 * signs up on the phone just by signing in the first time, and can delete
 * it from the phone (App Store guideline 5.1.1(v)).
 *
 * Drives the REAL worker on the org tests' environment, with GitHub and the
 * mail provider stubbed.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/phone-sign-in.test.mjs
 */
import assert from "node:assert/strict";
import test from "node:test";
import { orgEnv, worker } from "./org-tools.mjs";
import { sessionUserOf } from "./session-keys.mjs";
import { CONFIRM_PHRASE } from "../src/account-delete.js";
import { sessionLabel } from "../src/account-sessions.js";

const env = orgEnv({ PUBLIC_BASE: "https://hub.test", GITHUB_CLIENT_SECRET: "gh-secret", RESEND_API_KEY: "resend-key" });

let mailed = null;
const realFetch = globalThis.fetch;
globalThis.fetch = async (input, init = {}) => {
  const url = String(input.url || input);
  const reply = (v) => new Response(JSON.stringify(v), { headers: { "content-type": "application/json" } });
  if (url === "https://github.com/login/oauth/access_token") return reply({ access_token: "gho_phoneperson" });
  if (url === "https://api.github.com/user") return reply({ id: 4242, login: "phoneperson", name: "Phone Person" });
  if (url === "https://api.resend.com/emails") {
    mailed = JSON.parse(init.body);
    return reply({ id: "sent" });
  }
  return realFetch(input, init);
};

const PLAYER_UA = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 KratePlayer/1";
async function go(method, path, { body, token } = {}) {
  const headers = { "user-agent": PLAYER_UA };
  if (body) headers["content-type"] = "application/json";
  if (token) headers.authorization = `Bearer ${token}`;
  return worker.fetch(
    new Request(`https://hub.test${path}`, { method, headers, body: body ? JSON.stringify(body) : undefined }),
    env,
    { waitUntil() {} },
  );
}

/// The Player's own address, and what it carries.
function atPlayer(res) {
  assert.strictEqual(res.status, 302, "a finished sign-in redirects");
  const where = res.headers.get("location");
  assert.ok(where.startsWith("krate-player://signed-in#"), `lands in the Player, not ${where}`);
  return new URLSearchParams(where.slice(where.indexOf("#") + 1));
}

const NONCE = "0123456789abcdef0123456789abcdef";

test("GitHub, started from the phone, comes back to the Player with its nonce", async () => {
  const start = await go("GET", `/login/start?from=phone&nonce=${NONCE}`);
  assert.strictEqual(start.status, 302);
  const state = new URL(start.headers.get("location")).searchParams.get("state");
  const fields = atPlayer(await go("GET", `/login/callback?state=${state}&code=abc`));
  assert.strictEqual(fields.get("token"), "gho_phoneperson");
  assert.strictEqual(fields.get("login"), "phoneperson");
  assert.strictEqual(fields.get("nonce"), NONCE);
});

test("an emailed link signs up, signs in, and the account can be deleted from the phone", async () => {
  // First sign-in with an address nobody has used: that is the sign-up.
  const sent = await go("POST", "/login/email", { body: { email: "new@example.com", from: "phone", nonce: NONCE } });
  assert.strictEqual(sent.status, 200, await sent.text());
  const link = new URL(mailed.text.match(/https:\/\/\S+/)[0]);
  const fields = atPlayer(await go("GET", link.pathname + link.search));
  const token = fields.get("token");
  assert.match(token, /^krs_/, "a Krate session, the same kind the web gets");
  assert.strictEqual(fields.get("nonce"), NONCE);

  const me = await (await go("GET", "/me", { token })).json();
  assert.strictEqual(me.user.email, "new@example.com");

  // The same address again is the same account.
  await go("POST", "/login/email", { body: { email: "new@example.com", from: "phone", nonce: NONCE } });
  const again = atPlayer(await go("GET", new URL(mailed.text.match(/https:\/\/\S+/)[0]).pathname + new URL(mailed.text.match(/https:\/\/\S+/)[0]).search));
  const meAgain = await (await go("GET", "/me", { token: again.get("token") })).json();
  assert.strictEqual(meAgain.user.email, "new@example.com");
  assert.strictEqual(meAgain.user.created, me.user.created, "signing in again finds the account it made");

  // Sign out, as the Player's Sign out does: find this session, end it.
  const mine = (await (await go("GET", "/account/sessions", { token: again.get("token") })).json()).sessions.find((s) => s.current);
  assert.ok(mine?.id, "the list marks the session asking");
  assert.strictEqual((await go("DELETE", `/account/sessions/${mine.id}`, { token: again.get("token") })).status, 200);
  assert.strictEqual((await go("GET", "/me", { token: again.get("token") })).status, 401, "signed out means the token no longer works");
  assert.strictEqual((await go("GET", "/me", { token })).status, 200, "and only that session ended");

  // Delete it, as the Player's Delete account page does: look, then confirm.
  const look = await (await go("GET", "/me/delete", { token })).json();
  assert.strictEqual(look.fresh, true, "a sign-in just made is fresh enough to delete with");
  assert.strictEqual(look.confirm_phrase, CONFIRM_PHRASE);
  assert.ok(look.deletes.length > 0 && look.stays.length > 0, "the page can say what goes and what stays");
  const wrong = await go("POST", "/me/delete", { token, body: { confirm: "yes" } });
  assert.strictEqual(wrong.status, 400, "the phrase has to be typed");
  const done = await go("POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } });
  const answer = await done.json();
  assert.strictEqual(done.status, 200, JSON.stringify(answer));
  assert.strictEqual(answer.state, "done");
  assert.strictEqual((await go("GET", "/me", { token })).status, 401, "the session is gone with the account");
});

// The phone's sheet must never end on a web page (2026-12-20). The hub live
// from 11:21 to 15:04 that day did not know "phone" yet: it stored the
// Player's start as "web", and the founder's iPhone ended its GitHub
// sign-in on krate.tech/login/done ("You're signed in") instead of back in
// the Player. The start now says "phone" in its own state too.
const stateOf = (res) => new URL(res.headers.get("location")).searchParams.get("state");
const failedAtPlayer = (res) => {
  assert.strictEqual(res.status, 302);
  const where = res.headers.get("location");
  assert.ok(where.startsWith("krate-player://signed-in#error="), `a failed phone sign-in closes the sheet, not ${where}`);
  assert.ok(!where.includes("token="));
  return new URLSearchParams(where.slice(where.indexOf("#") + 1)).get("error");
};

test("a phone start says phone in its state; a web start does not", async () => {
  assert.match(stateOf(await go("GET", `/login/start?from=phone&nonce=${NONCE}`)), /^phone-[0-9a-f-]{36}$/);
  assert.match(stateOf(await go("GET", `/login/start?from=web&nonce=${NONCE}`)), /^[0-9a-f-]{36}$/);
  assert.match(stateOf(await go("GET", `/login/start?nonce=${NONCE}`)), /^[0-9a-f-]{36}$/);
});

test("a phone start whose record lost its from still lands in the Player", async () => {
  // What the 11:21 hub wrote for the Player's start.
  const state = `phone-${crypto.randomUUID()}`;
  env._kv.set(`login:${state}`, JSON.stringify({ from: "web", nonce: NONCE, app_nonce: "" }));
  const fields = atPlayer(await go("GET", `/login/callback?state=${state}&code=abc`));
  assert.strictEqual(fields.get("nonce"), NONCE, "and still with the Player's nonce");
  assert.strictEqual(fields.get("token"), "gho_phoneperson");
});

test("a phone sign-in that fails closes the sheet with the reason", async () => {
  assert.strictEqual(failedAtPlayer(await go("GET", `/login/callback?state=phone-${crypto.randomUUID()}&code=abc`)), "expired");
  const cancelled = stateOf(await go("GET", `/login/start?from=phone&nonce=${NONCE}`));
  assert.strictEqual(failedAtPlayer(await go("GET", `/login/callback?state=${cancelled}&error=access_denied`)), "cancelled");
  // The web keeps krate.tech/login for the same failures.
  const web = await go("GET", `/login/callback?state=${crypto.randomUUID()}&code=abc`);
  assert.ok(web.headers.get("location").startsWith("https://krate.tech/login/?error=expired"));
});

test("Google, started from the phone, comes back to the Player", async () => {
  const gEnv = orgEnv({ PUBLIC_BASE: "https://hub.test", GOOGLE_CLIENT_ID: "g-id", GOOGLE_CLIENT_SECRET: "g-secret" });
  const was = globalThis.fetch;
  globalThis.fetch = async (input, init = {}) => {
    const url = String(input.url || input);
    const reply = (v) => new Response(JSON.stringify(v), { headers: { "content-type": "application/json" } });
    if (url === "https://oauth2.googleapis.com/token") return reply({ id_token: "g.id.token" });
    if (url.startsWith("https://oauth2.googleapis.com/tokeninfo")) return reply({ aud: "g-id", sub: "g-phone-1", email: "g@example.com", email_verified: "true", name: "G Person" });
    return was(input, init);
  };
  try {
    const at = (path) => worker.fetch(new Request(`https://hub.test${path}`, { headers: { "user-agent": PLAYER_UA } }), gEnv, { waitUntil() {} });
    const state = stateOf(await at(`/login/google/start?from=phone&nonce=${NONCE}`));
    assert.match(state, /^phone-/);
    const fields = atPlayer(await at(`/login/google/callback?state=${state}&code=abc`));
    assert.match(fields.get("token"), /^krs_/);
    assert.strictEqual(fields.get("nonce"), NONCE);
    assert.strictEqual(failedAtPlayer(await at(`/login/google/callback?state=phone-${crypto.randomUUID()}&code=abc`)), "expired");
  } finally {
    globalThis.fetch = was;
  }
});

test("Apple's web page, started from the phone, comes back to the Player", async () => {
  const { generateKeyPairSync, createSign } = await import("node:crypto");
  const aEnv = orgEnv({ PUBLIC_BASE: "https://hub.test", APPLE_CLIENT_ID: "tech.krate.signin" });
  const { privateKey, publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  aEnv.__appleKeys = async () => [{ ...publicKey.export({ format: "jwk" }), kid: "k1", alg: "RS256", use: "sig" }];
  const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
  const head = b64({ alg: "RS256", kid: "k1" });
  const at = (path, init = {}) => worker.fetch(new Request(`https://hub.test${path}`, { ...init, headers: { "user-agent": PLAYER_UA } }), aEnv, { waitUntil() {} });
  const state = stateOf(await at(`/login/apple/start?from=phone&nonce=${NONCE}`));
  assert.match(state, /^phone-/);
  const body = b64({ iss: "https://appleid.apple.com", aud: "tech.krate.signin", exp: Math.floor(Date.now() / 1000) + 600, sub: "apple-web-phone", nonce: state, email: "a@example.com", email_verified: true });
  const form = new FormData();
  form.set("state", state);
  form.set("id_token", `${head}.${body}.${createSign("RSA-SHA256").update(`${head}.${body}`).sign(privateKey).toString("base64url")}`);
  const fields = atPlayer(await at("/login/apple/callback", { method: "POST", body: form }));
  assert.match(fields.get("token"), /^krs_/);
  assert.strictEqual(fields.get("nonce"), NONCE);
});

test("only the phone start lands in the Player; anything else keeps its old home", async () => {
  const start = await go("GET", `/login/start?from=krate-player%3A%2F%2Fevil&nonce=${NONCE}`);
  const state = new URL(start.headers.get("location")).searchParams.get("state");
  const done = await go("GET", `/login/callback?state=${state}&code=abc`);
  assert.ok(done.headers.get("location").startsWith("https://krate.tech/login/done/"), "a made-up start goes to the website");
});

test("a phone Player's sessions are listed as Krate on that phone", () => {
  assert.match(sessionLabel(PLAYER_UA, "phone"), /Krate/);
  assert.match(sessionLabel(PLAYER_UA, "phone"), /iPhone/);
});

// The emailed code (IC-1015): the person stays in the Player and types the
// six digits, or iOS fills them in from Mail.
const codeOf = () => mailed.subject.match(/^(\d{6}) is your Krate sign-in code$/)?.[1];

test("the phone's email carries a code that signs in once, from the app", async () => {
  const sent = await go("POST", "/login/email", { body: { email: "Code@Example.com", from: "phone", nonce: NONCE } });
  assert.strictEqual(sent.status, 200, await sent.text());
  const code = codeOf();
  assert.match(code || "", /^\d{6}$/, `the subject leads with the code: ${mailed.subject}`);
  assert.ok(mailed.text.includes(code) && mailed.html.includes(code), "both parts say the code");
  assert.match(mailed.text, /https:\/\/hub\.test\/login\/email\/verify\?t=/, "and the link still rides along");

  const res = await go("POST", "/login/email/code", { body: { email: "code@example.com", code } });
  const done = await res.json();
  assert.strictEqual(res.status, 200, JSON.stringify(done));
  assert.match(done.token, /^krs_/, "a Krate session, answered straight to the app");
  const me = await (await go("GET", "/me", { token: done.token })).json();
  assert.strictEqual(me.user.email, "code@example.com");

  const again = await go("POST", "/login/email/code", { body: { email: "code@example.com", code } });
  assert.strictEqual(again.status, 410, "a code works once");
  const link = new URL(mailed.text.match(/https:\/\/\S+/)[0]);
  const used = await go("GET", link.pathname + link.search);
  assert.ok(!String(used.headers.get("location") || "").includes("token="), "and using it spends the link too");
});

test("wrong codes are told apart, and five of them spend the code", async () => {
  await go("POST", "/login/email", { body: { email: "tries@example.com", from: "phone", nonce: NONCE } });
  const code = codeOf();
  const wrong = String((Number(code) + 1) % 1000000).padStart(6, "0");
  for (let i = 1; i < 5; i++) {
    const r = await go("POST", "/login/email/code", { body: { email: "tries@example.com", code: wrong } });
    const said = await r.json();
    assert.strictEqual(r.status, 400);
    assert.match(said.message, /isn't right/);
    assert.strictEqual(said.left, 5 - i);
  }
  const fifth = await go("POST", "/login/email/code", { body: { email: "tries@example.com", code: wrong } });
  assert.strictEqual(fifth.status, 429);
  const late = await go("POST", "/login/email/code", { body: { email: "tries@example.com", code } });
  assert.strictEqual(late.status, 410, "the right code is no good once it is spent");
  const junk = await go("POST", "/login/email/code", { body: { email: "tries@example.com", code: "12ab" } });
  assert.strictEqual(junk.status, 400);
});

test("a new email replaces the code before it", async () => {
  await go("POST", "/login/email", { body: { email: "twice@example.com", from: "phone", nonce: NONCE } });
  const first = codeOf();
  await go("POST", "/login/email", { body: { email: "twice@example.com", from: "phone", nonce: NONCE } });
  const second = codeOf();
  if (first !== second) {
    const old = await go("POST", "/login/email/code", { body: { email: "twice@example.com", code: first } });
    assert.strictEqual(old.status, 400, "the first code no longer signs in");
  }
  const ok = await go("POST", "/login/email/code", { body: { email: "twice@example.com", code: second } });
  assert.strictEqual(ok.status, 200);
});

test("the web's email has no code; only the phone's does", async () => {
  await go("POST", "/login/email", { body: { email: "web@example.com", from: "web", nonce: NONCE } });
  assert.strictEqual(mailed.subject, "Sign in to Krate");
  const r = await go("POST", "/login/email/code", { body: { email: "web@example.com", code: "000000" } });
  assert.strictEqual(r.status, 410, "no code was made, so none can be guessed");
});

// Sign in with Apple from the system's own sheet (IC-996, IC-1015).
test("Apple's native token signs in only with the nonce behind it, for the Player's bundle", async () => {
  const { generateKeyPairSync, createSign, createHash } = await import("node:crypto");
  const appleEnv = orgEnv({ PUBLIC_BASE: "https://hub.test", APPLE_CLIENT_ID: "tech.krate.signin" });
  const { privateKey, publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  appleEnv.__appleKeys = async () => [{ ...publicKey.export({ format: "jwk" }), kid: "k1", alg: "RS256", use: "sig" }];
  const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
  const tokenFor = (claims, key = privateKey) => {
    const head = b64({ alg: "RS256", kid: "k1" });
    const body = b64(claims);
    return `${head}.${body}.${createSign("RSA-SHA256").update(`${head}.${body}`).sign(key).toString("base64url")}`;
  };
  const raw = "phone-nonce-0123456789abcdef";
  const hashed = createHash("sha256").update(raw).digest("hex");
  const claims = { iss: "https://appleid.apple.com", aud: "tech.krate.player", exp: Math.floor(Date.now() / 1000) + 600, sub: "apple-phone-1", nonce: hashed, email: "p@privaterelay.appleid.com", email_verified: true };
  const ask = (body) => worker.fetch(
    new Request("https://hub.test/login/apple/native", { method: "POST", headers: { "content-type": "application/json", "user-agent": PLAYER_UA }, body: JSON.stringify(body) }),
    appleEnv, { waitUntil() {} },
  );

  const noNonce = await ask({ identity_token: tokenFor(claims), nonce: "another-nonce-0123456789" });
  assert.strictEqual(noNonce.status, 401, "a token without its nonce signs nobody in");
  const web = await ask({ identity_token: tokenFor({ ...claims, aud: "tech.krate.signin" }), nonce: raw });
  assert.strictEqual(web.status, 401, "a token for the website's Services ID is not the app's");
  const forged = await ask({ identity_token: tokenFor(claims, generateKeyPairSync("rsa", { modulusLength: 2048 }).privateKey), nonce: raw });
  assert.strictEqual(forged.status, 401, "a token Apple never signed");

  const ok = await ask({ identity_token: tokenFor(claims), nonce: raw, name: "Ada Lovelace" });
  const done = await ok.json();
  assert.strictEqual(ok.status, 200, JSON.stringify(done));
  assert.match(done.token, /^krs_/);
  assert.strictEqual(done.name, "Ada Lovelace", "the name Apple gives once is kept");
  const user = JSON.parse(appleEnv._kv.get(`user:${sessionUserOf(appleEnv, done.token)}`));
  assert.deepEqual(user.ways.map((w) => w.kind), ["apple"]);

  // The same Apple ID again is the same account, with no name this time.
  const back = await (await ask({ identity_token: tokenFor(claims), nonce: raw })).json();
  assert.strictEqual(sessionUserOf(appleEnv, back.token), sessionUserOf(appleEnv, done.token));

  const off = orgEnv({ PUBLIC_BASE: "https://hub.test" });
  const closed = await worker.fetch(new Request("https://hub.test/login/apple/native", { method: "POST", body: "{}" }), off, { waitUntil() {} });
  assert.strictEqual(closed.status, 503, "hidden until the hub has Apple's Services ID");
});
