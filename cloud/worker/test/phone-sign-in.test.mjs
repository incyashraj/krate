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
