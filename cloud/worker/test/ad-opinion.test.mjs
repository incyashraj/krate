/* The ad question's answer (Plan/growth/ADS-PLAN-2026-12-22), pinned against
 * the REAL worker: POST /tab {event: "opinion", app, via, words}.
 *
 *   - kept with no account: one KV record per person per app per day, and
 *     one point carrying the ad's tag and the words, never an address;
 *   - the same person again that day replaces the answer, no second key;
 *   - empty words are refused; long words are cut;
 *   - a bot, a proof run and a made-up app keep nothing.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/ad-opinion.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call, worker } from "./org-tools.mjs";
import { sha256Hex } from "./r2-mock.mjs";
import { OPINION_MAX } from "../src/receive.js";

const here = dirname(fileURLToPath(import.meta.url));
const BOUNCE = new Uint8Array(readFileSync(join(here, "..", "..", "..", "evidence", "ported", "bounce.krate")));
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Instagram 350.0";
const BOT = "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)";

async function hub() {
  const env = orgEnv({ VISITOR_SALT: "test-salt", KRATE_ADMINS: "boss" });
  env.points = [];
  env.USAGE = { writeDataPoint: (p) => env.points.push(p) };
  const hash = await sha256Hex(BOUNCE);
  const up = await call(env, "alice", "POST", "/publish", { bytes: BOUNCE });
  assert.equal(up.status, 200, JSON.stringify(up.body));
  env.points.length = 0;
  let writes = 0;
  const put = env.APPS.put;
  env.APPS.put = async (...a) => {
    writes += 1;
    return put(...a);
  };
  env.kvWrites = () => writes;
  return { env, hash };
}

async function tab(env, body, { ua = IPHONE, ip = "203.0.113.9" } = {}) {
  const req = new Request("https://hub.example/tab", {
    method: "POST",
    headers: { "user-agent": ua, "cf-connecting-ip": ip, "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  Object.defineProperty(req, "cf", { value: { asOrganization: "Reliance Jio", country: "IN" } });
  const res = await worker.fetch(req, env, { waitUntil() {} });
  const text = await res.text();
  let parsed = text;
  try { parsed = JSON.parse(text); } catch (_) {}
  return { status: res.status, body: parsed };
}

const opinions = (env) => [...env._kv.keys()].filter((k) => k.startsWith("opinion:"));

test("an answer from an ad is kept with no account: one record, one point with the tag and the words, no address", async () => {
  const { env, hash } = await hub();
  const res = await tab(env, { event: "opinion", app: hash, via: "ad-1", words: "A list for my kid's school things" });
  assert.deepEqual([res.status, res.body], [200, { ok: true }]);
  assert.equal(env.kvWrites(), 1);
  const keys = opinions(env);
  assert.equal(keys.length, 1);
  const record = JSON.parse(env._kv.get(keys[0]));
  assert.equal(record.words, "A list for my kid's school things");
  assert.equal(record.via, "ad-1");
  assert.equal(record.app, hash);
  assert.equal(record.country, "IN");
  assert.ok(!JSON.stringify(record).includes("203.0.113.9"), "no address is kept");
  const points = env.points.filter((p) => p.blobs[0] === "opinion");
  assert.equal(points.length, 1);
  assert.equal(points[0].blobs[10], "ad-1", "the ad's tag, in the slot opens use");
  assert.equal(points[0].blobs[13], "A list for my kid's school things");
  assert.match(points[0].indexes[0], /^[0-9a-f]{24}$/);
  assert.ok(!JSON.stringify(points).includes("203.0.113.9"));
});

test("the same person again that day replaces the answer; someone else adds one", async () => {
  const { env, hash } = await hub();
  await tab(env, { event: "opinion", app: hash, via: "ad-1", words: "a gym log" });
  await tab(env, { event: "opinion", app: hash, via: "ad-1", words: "actually a gym log with charts" });
  assert.equal(opinions(env).length, 1, "one key per person per app per day");
  assert.equal(JSON.parse(env._kv.get(opinions(env)[0])).words, "actually a gym log with charts");
  await tab(env, { event: "opinion", app: hash, via: "ad-2", words: "is it free?" }, { ip: "198.51.100.4" });
  assert.equal(opinions(env).length, 2);
});

test("empty words are refused, long words are cut", async () => {
  const { env, hash } = await hub();
  for (const words of ["", "   ", undefined]) {
    const res = await tab(env, { event: "opinion", app: hash, via: "ad-1", words });
    assert.equal(res.status, 400);
    assert.equal(res.body.error, "words");
  }
  assert.equal(env.kvWrites(), 0);
  await tab(env, { event: "opinion", app: hash, via: "ad-1", words: "word ".repeat(300) });
  const kept = JSON.parse(env._kv.get(opinions(env)[0])).words;
  assert.ok(kept.length <= OPINION_MAX + 3, `cut to about ${OPINION_MAX} (${kept.length})`);
});

test("a bot, a proof run and a made-up app keep nothing", async () => {
  const { env, hash } = await hub();
  assert.equal((await tab(env, { event: "opinion", app: hash, via: "ad-1", words: "hi" }, { ua: BOT })).status, 200);
  assert.equal((await tab(env, { event: "opinion", app: hash, via: "ad-1", words: "hi", probe: true })).status, 200);
  assert.equal((await tab(env, { event: "opinion", app: "e".repeat(64), via: "ad-1", words: "hi" })).status, 204);
  assert.equal(env.kvWrites(), 0);
  assert.equal(env.points.length, 0);
});
