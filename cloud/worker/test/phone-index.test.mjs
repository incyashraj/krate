/* The phones' index (IC-1015, cloud/worker/src/phone-index.js).
 *
 * A publish carries its declaration; the hub checks it in the same request
 * and a pass is on the index at once. A report takes it off; its link keeps
 * opening. An app with unanswered questions is published and not listed.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/phone-index.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call } from "./org-tools.mjs";
import { judgeDeclaration, ratingOf, prefilled, indexPut, canDo, BIGGER_SCREENS } from "../src/phone-index.js";

const here = dirname(fileURLToPath(import.meta.url));
const bytes = new Uint8Array(readFileSync(join(here, "fixtures", "notes-0.1.0.krate")));
// The same app with its design pinned at 920x680 (fixtures/make-notes-desktop.py).
const desktop = new Uint8Array(readFileSync(join(here, "fixtures", "notes-desktop.krate")));
const hubEnv = () => {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.example" });
  env.USAGE = { writeDataPoint() {} };
  return env;
};
const answered = {
  v: 1,
  age: { scary: false, adult: false, strangers: false, money: false },
  category: "productivity",
  summary: "Notes that stay on your phone",
  data: ["Keeps data on this device: your notes"],
};
const publish = (env, listing, extra = {}, body = bytes) =>
  call(env, "alice", "POST", "/publish", {
    bytes: body,
    headers: {
      "x-krate-name": "Notes",
      "x-krate-encoding": "uri",
      ...(listing ? { "x-krate-listing": encodeURIComponent(JSON.stringify(listing)) } : {}),
      ...extra,
    },
  });

test("four answers give one rating; Hush is 13+", () => {
  assert.equal(ratingOf({ scary: true, adult: false, strangers: true, money: false }), "13+");
  assert.equal(ratingOf({ scary: false, adult: false, strangers: false, money: false }), "4+");
  assert.equal(ratingOf({ scary: true, adult: false, strangers: false }), null);
});

test("an app that meets people online cannot say no to strangers", () => {
  const caps = [{ cap: "net.connect:hub.krate.tech:443", rationale: "Rooms" }];
  const said = { ...answered, category: "games", age: { ...answered.age, strangers: false } };
  const out = judgeDeclaration(said, { caps, name: "Hush" });
  assert.equal(out.listed, false);
  assert.match(out.why, /chat with strangers is yes/);
  // A hand-made app is prefilled yes from the same permission.
  assert.equal(prefilled({}, caps).age.strangers, true);
});

test("an app's page says a web address without its usual port, also for words kept from before", () => {
  const words = canDo([
    { cap: "net.connect:hub.krate.tech:443", words: "connect to hub.krate.tech:443 over the network" },
    { cap: "net.connect:127.0.0.1:8787", words: "connect to 127.0.0.1:8787 over the network" },
  ]);
  assert.deepEqual(words, ["connect to hub.krate.tech over the network", "connect to 127.0.0.1:8787 over the network"]);
});

test("an app that takes real money stays off the phones' list (4.7.1, 3.1.1) and says why", () => {
  const out = judgeDeclaration({ ...answered, age: { ...answered.age, money: true } }, { caps: [{ cap: "net.connect:pay.example.com:443" }], name: "Shop" });
  assert.equal(out.listed, false);
  assert.equal(out.age, "18+");
  assert.match(out.why, /real-money spending.*opens from its link/);
  assert.equal(judgeDeclaration(answered, { caps: [], name: "Free" }).listed, true);
});

test("the content rules and the blanks keep an app off the phones, in words that say what to change", () => {
  const out = judgeDeclaration({ ...answered, summary: "Best casino in town" }, { caps: [], name: "X" });
  assert.equal(out.listed, false);
  assert.match(out.why, /content rules/);
  const blank = judgeDeclaration({ v: 1, age: {} }, { caps: [], name: "X" });
  assert.match(blank.why, /answer scary or violent, adult themes, chat with strangers, real-money spending/);
});

test("a passed publish is on the index at once, and a report takes it off while its link keeps working", async () => {
  const env = hubEnv();
  const started = Date.now();
  const out = await publish(env, answered);
  assert.equal(out.status, 200, JSON.stringify(out.body));
  assert.deepEqual(out.body.phone, { listed: true, age: "4+", why: "" });
  const index = await call(env, null, "GET", "/phone/apps");
  assert.equal(index.status, 200);
  assert.deepEqual(index.body.apps.map((a) => [a.name, a.age, a.category, a.url]), [["Notes", "4+", "productivity", out.body.url]]);
  assert.ok(Date.now() - started < 10_000, "listed within ten seconds");

  // Search, category and the person's age setting.
  assert.equal((await call(env, null, "GET", "/phone/apps?q=phone")).body.apps.length, 1);
  assert.equal((await call(env, null, "GET", "/phone/apps?q=zebra")).body.apps.length, 0);
  assert.equal((await call(env, null, "GET", "/phone/apps?category=games")).body.apps.length, 0);

  const report = await call(env, null, "POST", `/report/app/${out.body.id}`, {
    json: { why: "harmful", note: "test" },
  });
  assert.equal(report.status, 200, JSON.stringify(report.body));
  assert.equal((await call(env, null, "GET", "/phone/apps")).body.apps.length, 0, "off the index");
  const opens = await call(env, null, "GET", `/a/${out.body.id}?dl=1`);
  assert.equal(opens.status, 200, "its link still opens");
});

test("unanswered questions publish the app and keep it off the phones, saying what is left", async () => {
  const env = hubEnv();
  const out = await publish(env, { v: 1, age: { scary: false }, category: "tools" });
  assert.equal(out.status, 200);
  assert.equal(out.body.phone.listed, false);
  assert.match(out.body.phone.why, /answer adult themes/);
  assert.equal((await call(env, null, "GET", "/phone/apps")).body.apps.length, 0);
  // A ratings-above-the-setting app is left out for a younger person.
  const env2 = hubEnv();
  await publish(env2, { ...answered, age: { ...answered.age, scary: true } });
  assert.equal((await call(env2, null, "GET", "/phone/apps?age=4")).body.apps.length, 0);
  assert.equal((await call(env2, null, "GET", "/phone/apps?age=9")).body.apps.length, 1);
});

test("two publishes in the same moment both land on the index, and a new version replaces its row (K-1448)", async () => {
  const env = hubEnv();
  // KV answers over the network: a read takes a few milliseconds, which is
  // the gap two publishes fell into when the index was one KV value.
  const get = env.APPS.get;
  env.APPS.get = async (k) => {
    const v = await get(k);
    await new Promise((r) => setTimeout(r, 5));
    return v;
  };
  // A KV value read and rewritten would keep only the last of these. Each
  // is a different maker's app, so its own link.
  const makers = ["alice", "bob", "carol", "dan", "erin", "frank"];
  const names = ["Tide Clock", "Dinner Split", "Plant Water", "Bus Times", "Chore Wheel", "Tip Jar"];
  const outs = await Promise.all(
    names.map((name, i) =>
      call(env, makers[i], "POST", "/publish", {
        bytes,
        headers: {
          "x-krate-name": name,
          "x-krate-encoding": "uri",
          "x-krate-listing": encodeURIComponent(JSON.stringify(answered)),
        },
      }),
    ),
  );
  for (const out of outs) assert.equal(out.status, 200, JSON.stringify(out.body));
  const listed = (await call(env, null, "GET", "/phone/apps")).body.apps;
  const urls = new Set(outs.map((o) => o.body.url));
  assert.equal(urls.size, names.length, "six apps, six links");
  assert.equal(urls.size, listed.length, `every publish is one row: ${listed.map((a) => a.name)}`);
  for (const url of urls) assert.ok(listed.some((a) => a.url === url), `${url} is listed`);
  // A new version of alice's app: still one row for its link, now first.
  const again = await call(env, "alice", "POST", "/publish", {
    bytes: new Uint8Array(readFileSync(join(here, "fixtures", "notes-0.2.0-repacked.krate"))),
    headers: {
      "x-krate-name": "Tide Clock",
      "x-krate-encoding": "uri",
      "x-krate-listing": encodeURIComponent(JSON.stringify({ ...answered, summary: "Tides, now with moon times" })),
    },
  });
  assert.equal(again.status, 200, JSON.stringify(again.body));
  assert.equal(again.body.url, outs[0].body.url, "the same app's link");
  const after = (await call(env, null, "GET", "/phone/apps")).body.apps;
  assert.equal(after.filter((a) => a.url === again.body.url).length, 1);
  assert.equal(after[0].url, again.body.url, "newest first");
  assert.equal(after[0].summary, "Tides, now with moon times");
  assert.equal(after.length, names.length);
  // The index lives in its Durable Object, not in KV.
  assert.equal(env._kv.has("phone-index"), false);
  assert.ok(env.PHONE_INDEX.requests > 0);
});

test("/meta carries the phones' answer, so a link or a received file is gated on the app's own age", async () => {
  const env = hubEnv();
  const out = await publish(env, { ...answered, age: { ...answered.age, scary: true } });
  assert.equal(out.status, 200);
  const meta = await call(env, null, "GET", `/meta/${out.body.id}`);
  assert.equal(meta.status, 200);
  assert.deepEqual(meta.body.meta.phone, { listed: true, age: "9+", data: answered.data });
});

test("a layout pinned at a desktop size is kept off the phones and still opens from its link", async () => {
  const env = hubEnv();
  // Notes pins 320x220, which a 390-point phone shows at 122%: listed.
  const fits = await publish(env, answered);
  assert.equal(fits.body.phone.listed, true);
  const fitsMeta = await call(env, null, "GET", `/meta/${fits.body.id}`);
  assert.deepEqual(fitsMeta.body.meta.screen, { fits: true, scale: fitsMeta.body.meta.screen.scale, words: null });
  assert.ok(fitsMeta.body.meta.screen.scale > 1.2, JSON.stringify(fitsMeta.body.meta.screen));

  // The same app pinned at 920x680: 42% on a phone, below check-app's 75%.
  const env2 = hubEnv();
  const out = await publish(env2, answered, {}, desktop);
  assert.equal(out.status, 200, JSON.stringify(out.body));
  assert.equal(out.body.phone.listed, false);
  assert.match(out.body.phone.why, /made for bigger screens: it draws at 920x680, which a phone shows at 42%/);
  assert.equal((await call(env2, null, "GET", "/phone/apps")).body.apps.length, 0, "not on the phones' list");
  const page = await call(env2, null, "GET", `/meta/${out.body.id}`);
  assert.equal(page.body.meta.screen.fits, false);
  assert.equal(page.body.meta.screen.words, "Made for bigger screens. Opens best on a computer");
  assert.equal(page.body.meta.screen.words, BIGGER_SCREENS);
  assert.equal((await call(env2, null, "GET", `/a/${out.body.id}?dl=1`)).status, 200, "its link still opens");
});

test("the backfill takes an app published before the screen check off the phones", async () => {
  const env = hubEnv();
  env.KRATE_ADMINS = "boss";
  const out = await publish(env, answered, {}, desktop);
  // As it was before the check: listed, with nothing recorded on its screen.
  const key = `app:${out.body.id}`;
  const row = JSON.parse(env._kv.get(key));
  delete row.screen;
  row.phone = { ...row.phone, listed: true, why: "" };
  delete row.phone.screen;
  env._kv.set(key, JSON.stringify(row));
  await indexPut(env, { url: out.body.url, hash: out.body.id, meta: row, phone: row.phone });
  assert.equal((await call(env, null, "GET", "/phone/apps")).body.apps.length, 1, "listed before the backfill");
  assert.equal((await call(env, null, "GET", `/meta/${out.body.id}`)).body.meta.screen, null);

  assert.equal((await call(env, "alice", "POST", "/admin/api/phone/backfill", { json: {} })).status, 404, "the desk only");
  const run = await call(env, "boss", "POST", "/admin/api/phone/backfill", { json: {} });
  assert.equal(run.status, 200, JSON.stringify(run.body));
  assert.equal(run.body.done, true);
  assert.equal(run.body.checked, 1);
  assert.deepEqual(run.body.failing.map((f) => [f.hash, f.size]), [[out.body.id, [920, 680]]]);
  assert.equal((await call(env, null, "GET", "/phone/apps")).body.apps.length, 0, "off the phones' list");
  const page = await call(env, null, "GET", `/meta/${out.body.id}`);
  assert.equal(page.body.meta.screen.words, BIGGER_SCREENS);
  assert.equal(page.body.meta.phone.listed, false);
  assert.equal((await call(env, null, "GET", `/a/${out.body.id}?dl=1`)).status, 200, "its link still opens");

  // A second run finds nothing left to change.
  const again = await call(env, "boss", "POST", "/admin/api/phone/backfill", { json: {} });
  assert.equal(again.body.changed, 0);
});
