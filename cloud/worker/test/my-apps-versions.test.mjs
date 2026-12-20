/* Your apps on a phone (IC-1015): /my/apps lists publishes, and a phone
 * shows them as apps with their versions. Each publish says which app and
 * version it is (its line, the version's number, whether the line opens
 * another version now) and where it stands on the phones' list, so two
 * versions of one app read as one app, newest first.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/my-apps-versions.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call } from "./org-tools.mjs";
import "./github-stub.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const build = (v) => new Uint8Array(readFileSync(join(here, "fixtures", `notes-${v}.krate`)));
const as = (token) => ({ authorization: `Bearer ${token}` });

test("two versions of one app come back as one line, each with its number", async () => {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.example" });
  env.USAGE = { writeDataPoint() {} };
  const publish = (v) => call(env, null, "POST", "/publish", { bytes: build(v), headers: { ...as("gho_alice"), "x-krate-name": "Notes" } });
  const v1 = await publish("0.1.0");
  assert.equal(v1.status, 200, JSON.stringify(v1.body));
  const v2 = await publish("0.2.0");
  assert.equal(v2.status, 200, JSON.stringify(v2.body));
  const mine = await call(env, null, "GET", "/my/apps", { headers: as("gho_alice") });
  assert.equal(mine.status, 200, JSON.stringify(mine.body));
  const apps = mine.body.apps.filter((a) => a.name === "Notes");
  assert.equal(apps.length, 2, "both publishes are listed");
  const [newer, older] = [apps.find((a) => a.hash === v2.body.id), apps.find((a) => a.hash === v1.body.id)];
  assert.ok(newer && older, "each publish by its own hash");
  assert.match(newer.line, /^v[0-9a-f]{11}$/, "the app's line, whose link follows every update");
  assert.equal(newer.line, older.line, "one app, so one line");
  assert.equal(older.version_n, 1);
  assert.equal(newer.version_n, 2);
  assert.equal(newer.superseded, false, "the line opens the new version");
  assert.equal(older.superseded, true, "and not the old one any more");
  for (const a of apps) {
    assert.ok("phone" in a && "category" in a && "version" in a, "where it stands on the phones' list rides along");
    assert.ok(a.phone === null || typeof a.phone.listed === "boolean");
    assert.ok("icon" in a && "icon_own" in a, "its icon, as before");
  }
});
