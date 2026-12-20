/* A hub link opens in the Krate Player on a phone (IC-1014,
 * cloud/worker/src/app-links.js).
 *
 * Android 12 and later open an https link in the browser unless the site
 * names the app's signing key; an iPhone does the same without
 * apple-app-site-association. The app page also carries a krate: link,
 * which opens the Player whatever the browser does.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/app-links.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call } from "./org-tools.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const KEY = Array.from({ length: 32 }, (_, i) => i.toString(16).padStart(2, "0").toUpperCase()).join(":");
const hubEnv = (vars = {}) => {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.example", ...vars });
  env.USAGE = { writeDataPoint() {} };
  return env;
};
const PHONE = {
  "user-agent":
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36",
  accept: "text/html,application/xhtml+xml",
};

test("assetlinks.json names the Player and its signing keys", async () => {
  const env = hubEnv({ ANDROID_CERT_SHA256: `${KEY.toLowerCase()}, not-a-key` });
  const got = await call(env, null, "GET", "/.well-known/assetlinks.json");
  assert.equal(got.status, 200);
  assert.match(got.headers.get("content-type") || "", /application\/json/);
  const [statement] = got.body;
  assert.deepEqual(statement.relation, ["delegate_permission/common.handle_all_urls"]);
  assert.equal(statement.target.package_name, "tech.krate.player");
  assert.deepEqual(statement.target.sha256_cert_fingerprints, [KEY], "upper case, junk dropped");
});

test("with no key configured there is no statement, not an empty one", async () => {
  const got = await call(hubEnv(), null, "GET", "/.well-known/assetlinks.json");
  assert.equal(got.status, 404);
  const apple = await call(hubEnv(), null, "GET", "/.well-known/apple-app-site-association");
  assert.equal(apple.status, 404);
});

test("apple-app-site-association claims /a/ and /run/ for the team's app", async () => {
  const got = await call(hubEnv({ APPLE_TEAM_ID: "ABCDE12345" }), null, "GET", "/.well-known/apple-app-site-association");
  assert.equal(got.status, 200);
  const [detail] = got.body.applinks.details;
  assert.deepEqual(detail.appIDs, ["ABCDE12345.tech.krate.player"]);
  assert.deepEqual(detail.components.map((c) => c["/"]), ["/a/*", "/run/*"]);
});

test("a phone's app page offers the Krate app by its krate: link", async () => {
  const env = hubEnv();
  const bytes = new Uint8Array(readFileSync(join(here, "fixtures", "notes-0.1.0.krate")));
  const made = await call(env, "alice", "POST", "/publish", { bytes, headers: { "x-krate-name": "Notes" } });
  const page = await call(env, null, "GET", `/a/${made.body.id}`, { headers: PHONE });
  assert.equal(page.status, 200);
  assert.ok(
    String(page.body).includes(`href="krate://hub.krate.tech/a/${made.body.id}">Open in the Krate app<`),
    "the page links the Player",
  );
});
