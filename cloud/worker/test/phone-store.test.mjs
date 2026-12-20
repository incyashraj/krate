/* The Krate store on a phone (IC-1015, cloud/worker/src/phone-store.js).
 *
 * Several pictures per app, phone ones first; an app's page with
 * everything the store shows; the store front's shelves; search that
 * forgives a typo; a maker's page; and the backfill that gives apps
 * published before all this their phone pictures without a KV write.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/phone-store.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call } from "./org-tools.mjs";
import { CATEGORY_WORDS } from "../src/phone-index.js";
import { searchScore, wordMatch, pngSize } from "../src/phone-store.js";

const here = dirname(fileURLToPath(import.meta.url));
const fixture = (name) => new Uint8Array(readFileSync(join(here, "fixtures", name)));
const hubEnv = (extra = {}) => {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.example", ...extra });
  env.USAGE = { writeDataPoint() {} };
  return env;
};
const declared = (over = {}) => ({
  v: 1,
  age: { scary: false, adult: false, strangers: false, money: false },
  category: "productivity",
  summary: "Notes that stay on your phone",
  data: ["Keeps data on this device: your notes"],
  ...over,
});
const publish = (env, who, bytes, { name = "Notes", listing = declared(), notes = "", extra = {} } = {}) =>
  call(env, who, "POST", "/publish", {
    bytes,
    headers: {
      "x-krate-name": encodeURIComponent(name),
      "x-krate-encoding": "uri",
      "x-krate-listing": encodeURIComponent(JSON.stringify(listing)),
      ...(notes ? { "x-krate-notes": encodeURIComponent(notes) } : {}),
      ...extra,
    },
  });

/* A PNG as far as the hub reads one: the signature, an IHDR with its size,
 * and a tag so two pictures differ. */
function png(w, h, tag = 0) {
  const b = new Uint8Array(40);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  b.set([0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52], 8);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  b[39] = tag;
  return b;
}
const PHONE = [1206, 2622];
const DESK = [2560, 1600];
const shot = (env, who, id, n, bytes, query = "") =>
  call(env, who, "POST", `/shot/${id}/${n}${query}`, { bytes, headers: { "content-type": "image/png" } });

test("several pictures per app: phone ones first, by their shape or the maker's word, and the old single shot stays", async () => {
  const env = hubEnv();
  const out = await publish(env, "alice", fixture("notes-0.1.0.krate"));
  assert.equal(out.status, 200, JSON.stringify(out.body));
  const id = out.body.id;
  // A computer's picture first, then three phone ones: one marked, two by shape.
  assert.equal((await shot(env, "alice", id, 0, png(...DESK, 1), "?fresh=1")).status, 200);
  for (const n of [1, 2]) assert.equal((await shot(env, "alice", id, n, png(...PHONE, n))).status, 200);
  const marked = await shot(env, "alice", id, 3, png(900, 900, 3), "?kind=phone");
  assert.equal(marked.status, 200, JSON.stringify(marked.body));
  assert.equal(marked.body.kind, "phone");

  const meta = await call(env, null, "GET", `/meta/${id}`);
  assert.equal(meta.status, 200);
  assert.deepEqual(
    meta.body.shots.map((s) => [s.kind, s.w, s.h, s.url.split("/").pop()]),
    [["phone", ...PHONE, "1"], ["phone", ...PHONE, "2"], ["phone", 900, 900, "3"], ["desktop", ...DESK, "0"]],
  );
  // Every older page shows /shot/<hash>: the computer's picture stands there.
  assert.equal(meta.body.shot, `https://hub.example/shot/${id}`);
  const old = await call(env, null, "GET", `/shot/${id}`);
  assert.equal(old.status, 200);
  assert.deepEqual([...old.bytes], [...png(...DESK, 1)]);
  const second = await call(env, null, "GET", `/shot/${id}/2`);
  assert.equal(second.status, 200);
  assert.equal(second.headers.get("content-type"), "image/png");
  assert.deepEqual([...second.bytes], [...png(...PHONE, 2)]);

  // The phones' list carries the same pictures, no reads per row.
  const listed = (await call(env, null, "GET", "/phone/apps")).body.apps[0];
  assert.deepEqual(listed.shots, meta.body.shots);
  assert.equal(listed.shot, meta.body.shot);

  // A new set starts fresh: the pictures before it go.
  assert.equal((await shot(env, "alice", id, 0, png(...PHONE, 9), "?fresh=1")).status, 200);
  const after = await call(env, null, "GET", `/meta/${id}`);
  assert.deepEqual(after.body.shots.map((s) => s.url.split("/").pop()), ["0"]);
  assert.equal((await call(env, null, "GET", `/shot/${id}/2`)).status, 404);
  assert.equal(after.body.shot, `https://hub.example/shot/${id}/0`, "no computer picture: the first one");

  // Only the maker, at most eight, only PNGs.
  assert.equal((await shot(env, "bob", id, 1, png(...PHONE))).status, 403);
  assert.equal((await shot(env, null, id, 1, png(...PHONE))).status, 401);
  assert.equal((await shot(env, "alice", id, 8, png(...PHONE))).status, 404);
  assert.equal((await shot(env, "alice", id, 1, new Uint8Array([1, 2, 3]))).status, 422);
});

test("an app published before has its one shot listed as a computer's picture", async () => {
  const env = hubEnv();
  const out = await publish(env, "alice", fixture("notes-0.1.0.krate"));
  const id = out.body.id;
  // As the old CLI does it, one picture at /shot/<hash>.
  assert.equal((await call(env, "alice", "POST", `/shot/${id}`, { bytes: png(1280, 800) })).status, 200);
  const meta = await call(env, null, "GET", `/meta/${id}`);
  assert.deepEqual(meta.body.shots, [{ url: `https://hub.example/shot/${id}`, w: 1280, h: 800, kind: "desktop" }]);
  assert.equal(meta.body.shot, `https://hub.example/shot/${id}`);
  // And one written before the list existed at all is measured from its bytes.
  await env.BUNDLES.delete(`shots:${id}`);
  const again = await call(env, null, "GET", `/meta/${id}`);
  assert.deepEqual(again.body.shots, meta.body.shots);
});

test("an app's page has what a store page shows: version, what is new, its maker, what it does and the links", async () => {
  const env = hubEnv({ CF_ACCOUNT_ID: "acct", CF_ANALYTICS_TOKEN: "tok" });
  const first = await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Tide Notes", notes: "First version" });
  const out = await publish(env, "alice", fixture("notes-0.2.0.krate"), { name: "Tide Notes", notes: "Search your notes.\nDark mode." });
  assert.equal(out.status, 200, JSON.stringify(out.body));
  assert.equal(out.body.url, first.body.url, "the same app, updated");
  // Another of alice's apps, and two of bob's in the same category.
  const other = await publish(env, "alice", fixture("bounce-signed.krate"), { name: "Bounce", listing: declared({ category: "games", summary: "A ball that bounces" }) });
  assert.equal(other.status, 200, JSON.stringify(other.body));
  // Busy List first, so newest-first alone would put Quiet List ahead.
  const busy = await publish(env, "carol", fixture("notes-0.1.0-icon.krate"), { name: "Busy List" });
  await new Promise((r) => setTimeout(r, 1100));
  const quiet = await publish(env, "bob", fixture("notes-0.3.0.krate"), { name: "Quiet List" });
  assert.equal(quiet.status, 200, JSON.stringify(quiet.body));
  assert.equal(busy.status, 200, JSON.stringify(busy.body));

  // Opens, as Analytics Engine answers them: Busy List is opened more.
  const realFetch = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    if (String(url).includes("analytics_engine")) {
      return Response.json({ data: [{ app: busy.body.id, opens: 40 }, { app: quiet.body.id, opens: 3 }] });
    }
    return realFetch(url, init);
  };
  try {
    const page = await call(env, null, "GET", `/phone/app/${out.body.id}`);
    assert.equal(page.status, 200, JSON.stringify(page.body));
    const { app } = page.body;
    assert.equal(page.body.listed, true);
    assert.deepEqual(page.body.open, { label: "Open", url: out.body.url });
    assert.equal(app.name, "Tide Notes");
    assert.equal(app.age, "4+");
    assert.equal(app.category, "productivity");
    assert.equal(app.category_words, "Productivity");
    assert.equal(app.version, "0.2.0");
    assert.equal(app.version_n, 2);
    assert.equal(app.notes, "Search your notes.\nDark mode.");
    assert.ok(app.size > 0 && /KB$/.test(app.size_words), app.size_words);
    assert.ok(app.updated >= app.published);
    assert.deepEqual(app.maker, { id: "alice", name: "alice", avatar_url: "", verified: true });
    assert.deepEqual(app.data, ["Keeps data on this device: your notes"]);
    assert.ok(Array.isArray(app.can_do));
    assert.ok(app.icon.startsWith("https://hub.example/"));
    assert.deepEqual(app.shots, []);
    // More from this maker, then the same category by opens.
    assert.deepEqual(page.body.more_from_maker.map((a) => a.name), ["Bounce"]);
    assert.deepEqual(page.body.you_might_also_like.map((a) => a.name), ["Busy List", "Quiet List"]);
    assert.deepEqual(page.body.links, {
      report: `https://hub.example/report/app/${out.body.id}`,
      report_reasons: ["scam", "harmful", "copyright", "other"],
      privacy: "https://krate.tech/privacy/",
      terms: "https://krate.tech/terms/",
      maker: "https://hub.example/phone/maker/alice",
    });
    // The app's own link reaches the same page.
    const byLink = await call(env, null, "GET", `/phone/app/${out.body.url.split("/").pop()}`);
    assert.equal(byLink.body.app.id, out.body.id);
    // A younger person's Player does not suggest an app rated above them.
    await publish(env, "dan", fixture("notes-0.2.0-repacked.krate"), { name: "Night List", listing: declared({ age: { scary: true, adult: false, strangers: false, money: false } }) });
    const young = await call(env, null, "GET", `/phone/app/${out.body.id}?age=4`);
    assert.ok(!young.body.you_might_also_like.some((a) => a.name === "Night List"));
    const older = await call(env, null, "GET", `/phone/app/${out.body.id}?age=9`);
    assert.ok(older.body.you_might_also_like.some((a) => a.name === "Night List"));
  } finally {
    globalThis.fetch = realFetch;
  }
  // /meta carries the version and the notes too.
  const meta = await call(env, null, "GET", `/meta/${out.body.id}`);
  assert.equal(meta.body.meta.version, "0.2.0");
  assert.equal(meta.body.meta.notes, "Search your notes.\nDark mode.");
  assert.equal((await call(env, null, "GET", "/phone/app/0000")).status, 404);
});

test("the store front: curated picks first, then new this week, then a shelf per category, never by opens", async () => {
  const env = hubEnv({ CF_ACCOUNT_ID: "acct", CF_ANALYTICS_TOKEN: "tok" });
  const a = await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Tide Notes" });
  const b = await publish(env, "bob", fixture("bounce-signed.krate"), { name: "Bounce", listing: declared({ category: "games", summary: "A ball that bounces" }) });
  const c = await publish(env, "carol", fixture("notes-0.3.0.krate"), { name: "Shop List" });
  for (const r of [a, b, c]) assert.equal(r.status, 200, JSON.stringify(r.body));
  // The pick names Tide Notes' first build; it is then updated.
  env.GALLERY_PICKS = `${a.body.id.slice(0, 10)},ffffffffff`;
  const update = await publish(env, "alice", fixture("notes-0.2.0.krate"), { name: "Tide Notes" });
  assert.notEqual(update.body.id, a.body.id);
  // Bounce is opened far more: the shelves must not care.
  const realFetch = globalThis.fetch;
  globalThis.fetch = async () => Response.json({ data: [{ app: b.body.id, opens: 999 }] });
  try {
    const store = await call(env, null, "GET", "/phone/store");
    assert.equal(store.status, 200);
    const s = store.body.sections;
    assert.deepEqual(s.map((x) => [x.id, x.kind, x.title]), [
      ["start", "hero", "Start here"],
      ["new", "shelf", "New this week"],
      ["category:games", "shelf", "Games"],
      ["category:productivity", "shelf", "Productivity"],
    ]);
    assert.deepEqual(s[0].apps.map((x) => [x.name, x.id]), [["Tide Notes", update.body.id]], "the pick follows its update");
    assert.deepEqual(s[1].apps.map((x) => x.name), ["Tide Notes", "Shop List", "Bounce"], "newest first");
    assert.deepEqual(s[3].apps.map((x) => x.name), ["Tide Notes", "Shop List"]);
    assert.deepEqual(store.body.categories, [{ id: "games", title: "Games" }, { id: "productivity", title: "Productivity" }]);
    // A tile has what a Player draws.
    const tile = s[1].apps[0];
    for (const k of ["id", "url", "name", "summary", "category", "category_words", "age", "icon", "maker", "shot", "shots", "size_words", "published", "updated"]) {
      assert.ok(k in tile, `a tile has ${k}`);
    }
    // Nothing older than a week is "new": eight days old is not.
    for (const [url, rowText] of env.PHONE_INDEX.objects.get("phones").sql.exec("SELECT url, row FROM apps").toArray().map((r) => [r.url, r.row])) {
      const row = JSON.parse(rowText);
      row.since = row.published = Math.floor(Date.now() / 1000) - 8 * 86400;
      env.PHONE_INDEX.objects.get("phones").sql.exec("UPDATE apps SET row = ? WHERE url = ?", JSON.stringify(row), url);
    }
    const later = await call(env, null, "GET", "/phone/store");
    assert.ok(!later.body.sections.some((x) => x.id === "new"));
    // The person's age setting reaches the store front too.
    const young = await call(env, null, "GET", "/phone/store?age=4");
    assert.equal(young.body.total, 3);
  } finally {
    globalThis.fetch = realFetch;
  }
});

test("search forgives a typo and finds an app by its name, maker, category or line", async () => {
  const env = hubEnv();
  await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Calculator Pro", listing: declared({ category: "tools", summary: "Sums and tips" }) });
  await publish(env, "bob", fixture("bounce-signed.krate"), { name: "Bounce", listing: declared({ category: "games", summary: "A ball that bounces off walls" }) });
  const find = async (q) => (await call(env, null, "GET", `/phone/search?q=${encodeURIComponent(q)}`)).body.apps.map((a) => a.name);
  assert.deepEqual(await find("calculater"), ["Calculator Pro"], "one letter wrong");
  assert.deepEqual(await find("calc"), ["Calculator Pro"], "the start of a word");
  assert.deepEqual(await find("bob"), ["Bounce"], "the maker");
  assert.deepEqual(await find("games"), ["Bounce"], "the category");
  assert.deepEqual(await find("walls"), ["Bounce"], "the one line");
  assert.deepEqual(await find("zebra"), []);
  assert.deepEqual(await find("calc zebra"), [], "every word must match something");
  assert.deepEqual((await call(env, null, "GET", "/phone/search?q=")).body, { query: "", apps: [], total: 0 });
  // A name match outranks a line match.
  const row = (name, summary) => ({ name, summary, category: "apps", maker: { id: "x", name: "x" } });
  assert.ok(searchScore(row("Timer", "x"), "timer") > searchScore(row("Clock", "a timer"), "timer"));
  assert.equal(wordMatch("ab", ["ac"]), 0, "two letters is too short to guess at");
});

test("a maker's page lists their apps; an email sign-in is named by an id that says nothing about it", async () => {
  const env = hubEnv();
  await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Tide Notes" });
  await publish(env, "alice", fixture("bounce-signed.krate"), { name: "Bounce", listing: declared({ category: "games", summary: "A ball" }) });
  await publish(env, "bob", fixture("notes-0.3.0.krate"), { name: "Bob List" });
  const page = await call(env, null, "GET", "/phone/maker/alice");
  assert.equal(page.status, 200);
  assert.deepEqual(page.body.maker, { id: "alice", name: "alice", avatar_url: "", verified: true });
  assert.deepEqual(page.body.apps.map((a) => a.name).sort(), ["Bounce", "Tide Notes"]);
  assert.equal((await call(env, null, "GET", "/phone/maker/nobody")).status, 404);

  const mail = await publish(env, "sam@example.com", fixture("notes-0.2.0.krate"), { name: "Sam List" });
  assert.equal(mail.status, 200, JSON.stringify(mail.body));
  const tile = (await call(env, null, "GET", "/phone/apps")).body.apps.find((a) => a.name === "Sam List");
  assert.match(tile.maker.id, /^k[0-9a-f]{16}$/);
  assert.equal(tile.maker.verified, false);
  assert.ok(!JSON.stringify(tile).includes("example.com"), "no address in the store");
  assert.equal((await call(env, null, "GET", `/phone/maker/${tile.maker.id}`)).body.apps[0].name, "Sam List");
  assert.equal((await call(env, null, "GET", "/phone/maker/sam")).status, 404, "the part before the @ names no page");
});

test("a takedown or an unpublish takes the app off the store", async () => {
  const env = hubEnv({ KRATE_ADMINS: "boss" });
  const out = await publish(env, "alice", fixture("notes-0.1.0.krate"));
  assert.equal((await call(env, null, "GET", "/phone/store")).body.total, 1);
  const down = await call(env, "boss", "POST", `/admin/takedown/${out.body.id}`, { json: { reason: "test", scope: "listing" } });
  assert.equal(down.status, 200, JSON.stringify(down.body));
  assert.equal((await call(env, null, "GET", "/phone/store")).body.total, 0);
  assert.equal((await call(env, null, "GET", "/phone/search?q=notes")).body.total, 0);

  const env2 = hubEnv();
  const two = await publish(env2, "alice", fixture("notes-0.1.0.krate"));
  await shot(env2, "alice", two.body.id, 0, png(...PHONE), "?fresh=1");
  const gone = await call(env2, "alice", "DELETE", `/app/${two.body.id}`);
  assert.ok(gone.status < 300, JSON.stringify(gone.body));
  assert.equal((await call(env2, null, "GET", "/phone/apps")).body.apps.length, 0);
  assert.equal(await env2.BUNDLES.head(`shot:${two.body.id}:0`), null, "its pictures went with it");
});

test("the backfill gives listed apps phone pictures a page at a time, writing nothing to KV", async () => {
  const env = hubEnv({ KRATE_ADMINS: "boss" });
  const one = await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "One" });
  const two = await publish(env, "bob", fixture("notes-0.3.0.krate"), { name: "Two" });
  // One has the old single picture; Two has a phone picture already.
  await call(env, "alice", "POST", `/shot/${one.body.id}`, { bytes: png(1280, 800) });
  await shot(env, "bob", two.body.id, 0, png(...PHONE), "?fresh=1");
  let writes = 0;
  const put = env.APPS.put;
  env.APPS.put = async (k, v, o) => {
    // The desk's own sign-in is remembered once (token:); that is not the backfill.
    if (!/^(session|user|token):/.test(k)) writes += 1;
    return put(k, v, o);
  };

  assert.equal((await call(env, "alice", "POST", "/admin/api/phone/shots", { json: {} })).status, 404, "the desk only");
  // No build service: it says which apps wait for pictures.
  const dry = await call(env, "boss", "POST", "/admin/api/phone/shots", { json: { limit: 5 } });
  assert.equal(dry.status, 200, JSON.stringify(dry.body));
  assert.deepEqual(dry.body.waiting.map((w) => w.name), ["One"]);
  assert.equal(dry.body.had, 1);

  // With one, the frames it renders become the app's phone pictures.
  env.KRATE_BUILDER_URL = "https://build.example";
  env.KRATE_BUILDER_SECRET = "s3cret";
  const asked = [];
  const realFetch = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    if (String(url) === "https://build.example/shots") {
      assert.equal(init.headers["x-krate-builder"], "s3cret");
      asked.push(JSON.parse(init.body).hash);
      const b64 = (bytes) => btoa(String.fromCharCode(...bytes));
      return Response.json({ shots: [1, 2, 3].map((t) => ({ kind: "phone", w: 1206, h: 2622, png: b64(png(...PHONE, t)) })).concat([{ kind: "desktop", png: b64(png(...DESK)) }]) });
    }
    return realFetch(url, init);
  };
  try {
    const first = await call(env, "boss", "POST", "/admin/api/phone/shots", { json: { limit: 1 } });
    assert.equal(first.body.checked, 1);
    assert.equal(first.body.done, false);
    const rest = await call(env, "boss", "POST", "/admin/api/phone/shots", { json: { cursor: first.body.cursor, limit: 5 } });
    assert.equal(rest.body.done, true);
    assert.equal(first.body.rendered + rest.body.rendered, 1);
    assert.deepEqual(asked, [one.body.id], "only the app with no phone picture");
  } finally {
    globalThis.fetch = realFetch;
  }
  const meta = await call(env, null, "GET", `/meta/${one.body.id}`);
  assert.deepEqual(meta.body.shots.map((s) => [s.kind, s.url.split("/").pop()]), [
    ["phone", "0"], ["phone", "1"], ["phone", "2"], ["desktop", one.body.id],
  ]);
  assert.equal(meta.body.shot, `https://hub.example/shot/${one.body.id}`, "the old picture stays the single one");
  const tile = (await call(env, null, "GET", "/phone/apps")).body.apps.find((a) => a.name === "One");
  assert.equal(tile.shots.length, 4);
  assert.equal(writes, 0, "no KV writes");
  // A second run finds nothing left to render.
  const again = await call(env, "boss", "POST", "/admin/api/phone/shots", { json: { limit: 10 } });
  assert.equal(again.body.rendered, 0);
  assert.equal(again.body.had, 2);
});

/* K-1464: rows written before makerOf (5ea01e335) had no maker, so every
 * answer named one with an empty id and the Player's maker tap opened
 * nothing. The old row is made the way the old code made it: the same row
 * with no maker, put on the index directly. */
const indexDo = (env) => env.PHONE_INDEX.get(env.PHONE_INDEX.idFromName("phones"));
async function makeOld(env, hash) {
  const rows = (await (await indexDo(env).fetch("https://phone-index/list")).json()).rows;
  const row = rows.find((r) => r.hash === hash);
  const { maker, builds, since, ...old } = row;
  const put = await indexDo(env).fetch("https://phone-index/put", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ url: row.url, hash, row: old }),
  });
  assert.equal(put.status, 200);
  return row;
}
const indexed = async (env) => (await (await indexDo(env).fetch("https://phone-index/list")).json()).rows;

/* Every maker an answer carries: a real id with its page, or none at all. */
function makersIn(body) {
  const out = [];
  const walk = (v) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === "object") {
      if (v.maker && typeof v.maker === "object") out.push(v.maker);
      Object.values(v).forEach(walk);
    }
  };
  walk(body);
  return out;
}

test("an answer never carries an empty maker id, and links a maker only when it has a page (K-1464)", async () => {
  const env = hubEnv();
  const one = await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Tide Notes" });
  const two = await publish(env, "alice", fixture("bounce-signed.krate"), { name: "Bounce", listing: declared({ category: "games", summary: "A ball" }) });
  await makeOld(env, one.body.id);
  await makeOld(env, two.body.id);
  const answers = [
    (await call(env, null, "GET", "/phone/store")).body,
    (await call(env, null, "GET", "/phone/apps")).body,
    (await call(env, null, "GET", "/phone/search?q=alice")).body,
    (await call(env, null, "GET", `/phone/app/${one.body.id}`)).body,
  ];
  const makers = answers.flatMap(makersIn);
  assert.ok(makers.length >= 5, `makers seen: ${makers.length}`);
  for (const m of makers) {
    assert.notEqual(m.id, "", `an empty maker id: ${JSON.stringify(m)}`);
    assert.equal(m.id, null, "an old row has no maker page to name");
    assert.equal(m.name, "alice", "its maker is still named");
  }
  const page = answers[3];
  assert.equal(page.links.maker, null, "no link to a maker page the index cannot find");
  assert.deepEqual(page.more_from_maker, []);
  assert.equal(answers[2].total, 2, "search still finds the maker's apps by name");
});

test("reindex gives an old row its maker from the stored record, keeps its place, and a rerun writes nothing (K-1464)", async () => {
  const env = hubEnv({ KRATE_ADMINS: "boss" });
  const one = await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Tide Notes" });
  const two = await publish(env, "bob", fixture("notes-0.3.0.krate"), { name: "Bob List" });
  const three = await publish(env, "sam@example.com", fixture("notes-0.2.0.krate"), { name: "Sam List" });
  const fresh = await indexed(env);
  const old = await makeOld(env, one.body.id);
  await makeOld(env, three.body.id);
  const before = await indexed(env);
  assert.equal(before.filter((r) => !r.maker).length, 2, "two rows as the old code wrote them");
  assert.equal((await call(env, null, "GET", "/phone/maker/alice")).status, 404, "before: alice's page finds nothing");

  let writes = 0;
  const put = env.APPS.put;
  env.APPS.put = async (k, v, o) => {
    if (!/^(session|user|token):/.test(k)) writes += 1;
    return put(k, v, o);
  };
  assert.equal((await call(env, "alice", "POST", "/admin/api/phone/reindex", { json: {} })).status, 404, "the desk only");
  const first = await call(env, "boss", "POST", "/admin/api/phone/reindex", { json: { limit: 2 } });
  assert.equal(first.status, 200, JSON.stringify(first.body));
  assert.equal(first.body.done, false);
  assert.equal(first.body.cursor, 2);
  const rest = await call(env, "boss", "POST", "/admin/api/phone/reindex", { json: { cursor: first.body.cursor, limit: 2 } });
  assert.equal(rest.body.done, true);
  assert.equal(rest.body.cursor, null);
  assert.equal(first.body.checked + rest.body.checked, 3);
  assert.equal(first.body.changed + rest.body.changed, 2, "the two old rows, and not the one already right");
  assert.deepEqual([...first.body.skipped, ...rest.body.skipped], []);
  assert.equal(writes, 0, "no KV writes");

  // Each row is what a publish today writes, in the same place on the list.
  const after = await indexed(env);
  assert.deepEqual(after.map((r) => r.hash), before.map((r) => r.hash), "every row keeps its place");
  const byHash = (rows) => Object.fromEntries(rows.map((r) => [r.hash, r]));
  assert.deepEqual(byHash(after), byHash(fresh), "every row equals the one its publish wrote");
  const repaired = after.find((r) => r.hash === one.body.id);
  assert.deepEqual(repaired.maker, { id: "alice", name: "alice", avatar_url: "", verified: true });
  assert.equal(repaired.since, old.since, "its first day stays");
  assert.deepEqual(repaired.builds, old.builds);

  // The maker's page finds the repaired maker, and the app page links it.
  const page = await call(env, null, "GET", "/phone/maker/alice");
  assert.equal(page.status, 200);
  assert.deepEqual(page.body.apps.map((a) => a.name), ["Tide Notes"]);
  const app = (await call(env, null, "GET", `/phone/app/${one.body.id}`)).body;
  assert.equal(app.app.maker.id, "alice");
  assert.equal(app.links.maker, "https://hub.example/phone/maker/alice");
  const sam = (await call(env, null, "GET", "/phone/apps")).body.apps.find((a) => a.name === "Sam List");
  assert.match(sam.maker.id, /^k[0-9a-f]{16}$/);
  assert.equal((await call(env, null, "GET", `/phone/maker/${sam.maker.id}`)).body.apps[0].name, "Sam List");

  // A rerun reads and changes nothing.
  const again = await call(env, "boss", "POST", "/admin/api/phone/reindex", { json: { limit: 100 } });
  assert.deepEqual([again.body.checked, again.body.changed, again.body.unchanged, again.body.done], [3, 0, 3, true]);
  assert.deepEqual(await indexed(env), after);
  assert.ok(two.body.id);
});

test("reindex never takes a row off: a row whose record is gone is reported and left (K-1464)", async () => {
  const env = hubEnv({ KRATE_ADMINS: "boss" });
  const one = await publish(env, "alice", fixture("notes-0.1.0.krate"), { name: "Tide Notes" });
  await makeOld(env, one.body.id);
  await env.APPS.delete(`app:${one.body.id}`);
  const out = await call(env, "boss", "POST", "/admin/api/phone/reindex", { json: {} });
  assert.equal(out.status, 200, JSON.stringify(out.body));
  assert.equal(out.body.changed, 0);
  assert.deepEqual(out.body.skipped.map((s) => [s.hash, s.why]), [[one.body.id, "no stored record"]]);
  assert.equal((await indexed(env)).length, 1);
});

test("the store's category words are the publish screen's", () => {
  const screen = JSON.parse(readFileSync(join(here, "..", "..", "..", "crates", "bundle", "src", "publish-screen.json"), "utf8"));
  assert.deepEqual(Object.entries(CATEGORY_WORDS), screen.categories);
  assert.deepEqual(pngSize(png(3, 4)), { w: 3, h: 4 });
  assert.equal(pngSize(new Uint8Array(30)), null);
});
