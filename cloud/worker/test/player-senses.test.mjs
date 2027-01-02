/* Who a page says signed an app, without a browser.
 *
 *   node --test cloud/worker/test/player-senses.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { madeHere, signedLine } from "../../../crates/adapter-web/player/web/senses.js";

/* K-1705: the name in a signature is the signer's own choice. */
test("a page names a signer only when the hub stands behind it", () => {
  const maker = "Signed by its maker";
  assert.equal(signedLine("acme-bank/vault", null), maker);
  assert.equal(signedLine("krate.tech/3f2b8c1e-7a4d-4e5f-9b6a-1c2d3e4f5a6b/com.a.b", null), maker);
  assert.equal(signedLine("com.acme.trips", null), maker);
  assert.equal(signedLine("acme/com.acme.trips", "acme"), "Signed by acme");
  assert.equal(signedLine("acme-bank/vault", "acme"), maker, "another company's name on this one's page");
});

test("the hub is asked with the key that signed, and only for an account", () => {
  const account = "3f2b8c1e-7a4d-4e5f-9b6a-1c2d3e4f5a6b";
  const key = "ab".repeat(32);
  assert.equal(madeHere(`krate.tech/${account}/com.a.b`, key), `/made-for/${account}?key=${key}`);
  assert.equal(madeHere(`krate.tech/${account}/com.a.b`, undefined), null);
  assert.equal(madeHere("acme-bank/vault", key), null);
  assert.equal(madeHere(`krate.tech/${account}`, key), null);
});
