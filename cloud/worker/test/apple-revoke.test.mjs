/* Deleting an account ends its Sign in with Apple at Apple (K-1497).
 *
 * Apple asks apps with Sign in with Apple to revoke the person's token
 * when they delete their account. The hub swaps the authorization code a
 * sign-in brings for a refresh token (POST appleid.apple.com/auth/token),
 * keeps it by the Apple account's id, and the deletion's `apple` step
 * hands it back (POST /auth/revoke). Both calls carry a client secret: an
 * ES256 JWT signed with the team's .p8 key.
 *
 * Drives the REAL worker on the org tests' environment. Apple is a stub
 * that checks every client secret against the key's public half, so a
 * secret Apple would refuse fails here too. Nothing reaches Apple.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/apple-revoke.test.mjs
 */
import assert from "node:assert/strict";
import test from "node:test";
import { generateKeyPairSync, createSign, createHash, createVerify } from "node:crypto";
import { orgEnv, worker } from "./org-tools.mjs";
import { CONFIRM_PHRASE } from "../src/account-delete.js";
import { appleClientSecret } from "../src/apple-tokens.js";

const PLAYER_UA = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 KratePlayer/1";
const TEAM = "TEAM123456";
const KID = "KEY1234567";

// The team's Sign in with Apple key, as Apple's .p8 holds it.
const team = generateKeyPairSync("ec", { namedCurve: "P-256" });
const P8 = team.privateKey.export({ format: "pem", type: "pkcs8" });

// Apple's ID-token keys, for the sign-in itself.
const idKeys = generateKeyPairSync("rsa", { modulusLength: 2048 });
const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
const idToken = (claims) => {
  const head = b64({ alg: "RS256", kid: "k1" });
  const body = b64(claims);
  return `${head}.${body}.${createSign("RSA-SHA256").update(`${head}.${body}`).sign(idKeys.privateKey).toString("base64url")}`;
};

/// Whether a client secret is one Apple would take for `clientId`.
function secretOk(secret, clientId) {
  const [h, c, s] = String(secret).split(".");
  const head = JSON.parse(Buffer.from(h, "base64url"));
  const claims = JSON.parse(Buffer.from(c, "base64url"));
  const now = Math.floor(Date.now() / 1000);
  const signed = createVerify("SHA256").update(`${h}.${c}`).verify({ key: team.publicKey, dsaEncoding: "ieee-p1363" }, Buffer.from(s, "base64url"));
  return signed && head.alg === "ES256" && head.kid === KID && claims.iss === TEAM && claims.sub === clientId &&
    claims.aud === "https://appleid.apple.com" && claims.iat <= now && claims.exp > now && claims.exp - claims.iat <= 15777000;
}

/// A stand-in for Apple's token and revoke doors.
function appleStub({ revokeStatus = 200 } = {}) {
  const calls = [];
  const live = new Set();
  const fetch = async (url, init) => {
    const form = new URLSearchParams(init.body);
    calls.push({ url, form });
    if (!secretOk(form.get("client_secret"), form.get("client_id"))) return new Response('{"error":"invalid_client"}', { status: 400 });
    if (url.endsWith("/auth/token")) {
      if (form.get("grant_type") !== "authorization_code" || !form.get("code")) return new Response('{"error":"invalid_grant"}', { status: 400 });
      const refresh = `r.${form.get("code")}`;
      live.add(refresh);
      return Response.json({ access_token: "a", token_type: "Bearer", expires_in: 3600, refresh_token: refresh, id_token: "x" });
    }
    if (url.endsWith("/auth/revoke")) {
      if (revokeStatus !== 200) return new Response("", { status: revokeStatus });
      live.delete(form.get("token"));
      return new Response("", { status: 200 });
    }
    return new Response("", { status: 404 });
  };
  return { calls, live, fetch };
}

function appleEnv(extra = {}) {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.test", APPLE_CLIENT_ID: "tech.krate.signin", APPLE_TEAM_ID: TEAM, APPLE_KEY_ID: KID, APPLE_PRIVATE_KEY: P8, KEY_WRAP_SECRET: "wrap-secret", ...extra });
  env.__appleKeys = async () => [{ ...idKeys.publicKey.export({ format: "jwk" }), kid: "k1", alg: "RS256", use: "sig" }];
  return env;
}

const raw = "phone-nonce-0123456789abcdef";
const claims = (sub) => ({
  iss: "https://appleid.apple.com", aud: "tech.krate.player", exp: Math.floor(Date.now() / 1000) + 600, sub,
  nonce: createHash("sha256").update(raw).digest("hex"), email: `${sub}@privaterelay.appleid.com`, email_verified: true,
});
const call = (env, method, path, { body, token, form } = {}) => worker.fetch(new Request(`https://hub.test${path}`, {
  method,
  headers: { "user-agent": PLAYER_UA, ...(body ? { "content-type": "application/json" } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}) },
  body: form || (body ? JSON.stringify(body) : undefined),
}), env, { waitUntil() {} });

async function signInOnPhone(env, sub, code) {
  const res = await call(env, "POST", "/login/apple/native", { body: { identity_token: idToken(claims(sub)), nonce: raw, name: "Ada", authorization_code: code } });
  const done = await res.json();
  assert.strictEqual(res.status, 200, JSON.stringify(done));
  return done.token;
}

test("the client secret is an ES256 JWT Apple would take", async () => {
  const secret = await appleClientSecret({ APPLE_TEAM_ID: TEAM, APPLE_KEY_ID: KID, APPLE_PRIVATE_KEY: P8 }, "tech.krate.player");
  assert.ok(secretOk(secret, "tech.krate.player"));
  assert.ok(!secretOk(secret, "tech.krate.signin"), "it names the one client it is for");
});

test("a phone sign-in keeps Apple's token, and deleting the account hands it back", async () => {
  const env = appleEnv();
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-del-1", "code-one");
  const swap = apple.calls.find((c) => c.url.endsWith("/auth/token"));
  assert.ok(swap, "the code was swapped at Apple");
  assert.strictEqual(swap.form.get("client_id"), "tech.krate.player", "for the app the code was issued to");
  assert.strictEqual(swap.form.get("redirect_uri"), null, "a code from the app's own sheet has no return page");
  assert.ok(env._kv.get("appletok:apple-del-1"), "the refresh token is kept by the Apple id");

  const done = await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } });
  const answer = await done.json();
  assert.strictEqual(done.status, 200, JSON.stringify(answer));
  assert.strictEqual(answer.state, "done");
  const revoke = apple.calls.find((c) => c.url.endsWith("/auth/revoke"));
  assert.ok(revoke, "Apple was asked to revoke");
  assert.strictEqual(revoke.form.get("token"), "r.code-one");
  assert.strictEqual(revoke.form.get("token_type_hint"), "refresh_token");
  assert.strictEqual(apple.live.size, 0, "Apple no longer holds a live token for Krate");
  assert.strictEqual(env._kv.get("appletok:apple-del-1"), undefined, "and the hub keeps nothing of it");
});

test("the web page's code is swapped with its return page, and revoked the same way", async () => {
  const env = appleEnv();
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const at = (path, init = {}) => worker.fetch(new Request(`https://hub.test${path}`, { ...init, headers: { "user-agent": PLAYER_UA } }), env, { waitUntil() {} });
  const started = await at(`/login/apple/start?from=phone&nonce=${"n".repeat(32)}`);
  const state = new URL(started.headers.get("location")).searchParams.get("state");
  const form = new FormData();
  form.set("state", state);
  form.set("code", "web-code");
  form.set("id_token", idToken({ ...claims("apple-web-1"), aud: "tech.krate.signin", nonce: state }));
  const back = await at("/login/apple/callback", { method: "POST", body: form });
  const fields = new URLSearchParams(new URL(back.headers.get("location")).hash.slice(1));
  const token = fields.get("token");
  assert.match(token || "", /^krs_/);
  const swap = apple.calls.find((c) => c.url.endsWith("/auth/token"));
  assert.strictEqual(swap.form.get("client_id"), "tech.krate.signin");
  assert.strictEqual(swap.form.get("redirect_uri"), "https://hub.test/login/apple/callback");

  const done = await (await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } })).json();
  assert.strictEqual(done.state, "done");
  assert.strictEqual(apple.live.size, 0);
});

test("without the key, Apple sign-in works as before and nothing is kept", async () => {
  const env = appleEnv({ APPLE_PRIVATE_KEY: undefined });
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-nokey", "code-two");
  assert.strictEqual(apple.calls.length, 0, "Apple is not called");
  assert.strictEqual(env._kv.get("appletok:apple-nokey"), undefined);
  const done = await (await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } })).json();
  assert.strictEqual(done.state, "done", "deleting still finishes");
});

test("Apple refusing the swap never stops the sign-in", async () => {
  const env = appleEnv();
  env.__appleFetch = async () => new Response('{"error":"invalid_grant"}', { status: 400 });
  await signInOnPhone(env, "apple-badcode", "spent-code");
  assert.strictEqual(env._kv.get("appletok:apple-badcode"), undefined);
});

test("a revoke Apple does not take is counted, and the token is kept to try again", async () => {
  const env = appleEnv();
  const apple = appleStub({ revokeStatus: 503 });
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-down", "code-three");
  const done = await (await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } })).json();
  assert.strictEqual(done.state, "done", "the account still goes");
  assert.strictEqual(done.counts.apple_not_revoked, 1, JSON.stringify(done.counts));
  assert.ok(env._kv.get("appletok:apple-down"), "kept, so it can be handed back later");
});

/* K-1543: the refresh token is kept sealed with KEY_WRAP_SECRET, never in
 * the clear; one kept in the clear before is still handed back, and is
 * sealed by the nightly run or by a deletion that cannot hand it back yet. */

const clear = (env, token) => {
  for (const [k, v] of env._kv) assert.ok(!k.includes(token) && !String(v).includes(token), `held in the clear: ${k}`);
};

test("the refresh token is kept sealed, and opened to hand it back", async () => {
  const env = appleEnv();
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-sealed", "code-sealed");
  const kept = JSON.parse(env._kv.get("appletok:apple-sealed"));
  assert.deepStrictEqual(Object.keys(kept).sort(), ["at", "client_id", "sealed"]);
  clear(env, "r.code-sealed");
  const done = await (await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } })).json();
  assert.strictEqual(done.state, "done");
  assert.strictEqual(apple.calls.find((c) => c.url.endsWith("/auth/revoke")).form.get("token"), "r.code-sealed");
  assert.strictEqual(apple.live.size, 0);
});

test("without KEY_WRAP_SECRET no refresh token is kept, and Apple sign-in works as before", async () => {
  const env = appleEnv({ KEY_WRAP_SECRET: "" });
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-nowrap", "code-nowrap");
  assert.match(token || "", /^krs_/);
  assert.strictEqual(env._kv.get("appletok:apple-nowrap"), undefined);
  assert.strictEqual(apple.calls.length, 0, "not swapped: there is nothing to keep it under");
});

test("a token kept in the clear before is still handed back on deletion", async () => {
  const env = appleEnv();
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-old", "code-old");
  env._kv.set("appletok:apple-old", JSON.stringify({ client_id: "tech.krate.player", refresh_token: "r.from-before", at: 1 }));
  const done = await (await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } })).json();
  assert.strictEqual(done.state, "done");
  assert.strictEqual(apple.calls.filter((c) => c.url.endsWith("/auth/revoke")).at(-1).form.get("token"), "r.from-before");
  assert.strictEqual(env._kv.get("appletok:apple-old"), undefined);
});

test("one kept in the clear that Apple does not take back yet is sealed while it waits", async () => {
  const env = appleEnv();
  const apple = appleStub({ revokeStatus: 503 });
  env.__appleFetch = apple.fetch;
  const token = await signInOnPhone(env, "apple-old-down", "code-od");
  env._kv.set("appletok:apple-old-down", JSON.stringify({ client_id: "tech.krate.player", refresh_token: "r.waiting", at: 1 }));
  const done = await (await call(env, "POST", "/me/delete", { token, body: { confirm: CONFIRM_PHRASE, apps: "remove" } })).json();
  assert.strictEqual(done.counts.apple_not_revoked, 1);
  clear(env, "r.waiting");
  assert.ok(JSON.parse(env._kv.get("appletok:apple-old-down")).sealed, "kept to try again, sealed");
});

test("the nightly run seals every token kept in the clear, then lists no more", async () => {
  const env = appleEnv();
  for (const n of [1, 2, 3]) env._kv.set(`appletok:apple-night-${n}`, JSON.stringify({ client_id: "tech.krate.player", refresh_token: `r.night-${n}`, at: 1 }));
  let lists = 0;
  const list0 = env.APPS.list;
  env.APPS.list = async (o) => {
    if (o && o.prefix === "appletok:") lists += 1;
    return list0(o);
  };
  await worker.scheduled({ cron: "17 3 * * *" }, env);
  for (const n of [1, 2, 3]) {
    clear(env, `r.night-${n}`);
    const kept = JSON.parse(env._kv.get(`appletok:apple-night-${n}`));
    assert.deepStrictEqual([kept.client_id, Boolean(kept.sealed), kept.at], ["tech.krate.player", true, 1]);
  }
  const after = lists;
  await worker.scheduled({ cron: "17 3 * * *" }, env);
  assert.strictEqual(lists, after, "done: the next night lists nothing");
  // And a sealed one is still handed back.
  const apple = appleStub();
  env.__appleFetch = apple.fetch;
  const { revokeAppleTokens } = await import("../src/apple-tokens.js");
  assert.deepStrictEqual(await revokeAppleTokens(env, ["apple-night-2"]), { revoked: 1, left: 0 });
  assert.strictEqual(apple.calls.at(-1).form.get("token"), "r.night-2");
});
