/* An app's pictures on the web (IC-1015): the gallery's cards, a link's
 * card in a chat, and the page a phone gets for a shared link.
 *
 *   - /apps gives each row a `cover`: a computer's picture first, else a
 *     phone's, with its size; null for an app with none. `shot` is what
 *     it always was, for older Studios.
 *   - A chat's card shows a computer's picture wide, with its real size;
 *     a phone-only app's phone picture as a thumbnail, not a strip.
 *   - A phone opening a link sees the app's phone pictures side by side,
 *     each with its size set and named after the app.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/web-pictures.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call, worker } from "./org-tools.mjs";
import { cardPicture } from "../src/phone-store.js";

const here = dirname(fileURLToPath(import.meta.url));
const fixture = (name) => new Uint8Array(readFileSync(join(here, "fixtures", name)));
const hubEnv = () => {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.example" });
  env.USAGE = { writeDataPoint() {} };
  return env;
};
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const WHATSAPP = "WhatsApp/2.24.20.80 A";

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

async function published(env, name = "Notes") {
  const out = await call(env, "alice", "POST", "/publish", {
    bytes: fixture("notes-0.1.0.krate"),
    headers: { "x-krate-name": encodeURIComponent(name), "x-krate-encoding": "uri" },
  });
  assert.equal(out.status, 200, JSON.stringify(out.body));
  return out.body.id;
}
const picture = (env, id, n, bytes, query = "") =>
  call(env, "alice", "POST", `/shot/${id}/${n}${query}`, { bytes, headers: { "content-type": "image/png" } });

async function page(env, path, ua) {
  const res = await worker.fetch(new Request(`https://hub.example${path}`, { headers: { "user-agent": ua, accept: "text/html" } }), env, { waitUntil() {} });
  return { status: res.status, text: await res.text() };
}
const tag = (html, property) => {
  const m = new RegExp(`<meta (?:property|name)="${property}" content="([^"]*)"`).exec(html);
  return m ? m[1].replace(/&amp;/g, "&") : null;
};
const rowOf = async (env, id) => (await call(env, null, "GET", "/apps")).body.apps.find((a) => a.id === id);

test("the card's picture: a computer's first, else the first phone one, else none", () => {
  const p = { url: "p", kind: "phone" };
  const d = { url: "d", kind: "desktop" };
  assert.equal(cardPicture([p, d]), d);
  assert.equal(cardPicture([p]), p);
  assert.equal(cardPicture([]), null);
  assert.equal(cardPicture(undefined), null);
});

test("a gallery row carries its cover at its real size, and the old shot stays as it was", async () => {
  const env = hubEnv();
  const id = await published(env, "Nova");
  assert.equal((await rowOf(env, id)).cover, null, "no pictures yet: no cover");

  // Phone pictures only: the first of them, marked a phone's.
  assert.equal((await picture(env, id, 0, png(...PHONE, 1), "?fresh=1")).status, 200);
  assert.equal((await picture(env, id, 1, png(...PHONE, 2))).status, 200);
  let row = await rowOf(env, id);
  assert.deepEqual(row.cover, { url: `https://hub.example/shot/${id}/0`, w: PHONE[0], h: PHONE[1], kind: "phone" });
  assert.equal(row.shot, null, "a phone picture never stands in the old single shot");

  // A computer's picture joins: it is the cover, and the old shot is it too.
  assert.equal((await picture(env, id, 2, png(...DESK, 3))).status, 200);
  row = await rowOf(env, id);
  assert.deepEqual(row.cover, { url: `https://hub.example/shot/${id}/2`, w: DESK[0], h: DESK[1], kind: "desktop" });
  assert.equal(row.shot, `https://hub.example/shot/${id}`);
});

test("an app from before, with only its one old shot, is covered by it", async () => {
  const env = hubEnv();
  const id = await published(env);
  assert.equal((await call(env, "alice", "POST", `/shot/${id}`, { bytes: png(1280, 800) })).status, 200);
  const row = await rowOf(env, id);
  assert.deepEqual(row.cover, { url: `https://hub.example/shot/${id}`, w: 1280, h: 800, kind: "desktop" });
});

test("a chat's card: the computer's picture wide at its size; a phone-only app's as a thumbnail", async () => {
  const env = hubEnv();
  const id = await published(env, "Nova");
  await picture(env, id, 0, png(...PHONE, 1), "?fresh=1");
  let card = await page(env, `/a/${id}`, WHATSAPP);
  assert.equal(card.status, 200);
  assert.equal(tag(card.text, "og:image"), `https://hub.example/shot/${id}/0`);
  assert.equal(tag(card.text, "og:image:width"), String(PHONE[0]));
  assert.equal(tag(card.text, "og:image:height"), String(PHONE[1]));
  assert.equal(tag(card.text, "og:image:alt"), "Nova, a Krate app");
  assert.equal(tag(card.text, "twitter:card"), "summary", "a tall picture is not cut to a wide strip");

  await picture(env, id, 1, png(...DESK, 2));
  card = await page(env, `/a/${id}`, WHATSAPP);
  assert.equal(tag(card.text, "og:image"), `https://hub.example/shot/${id}/1`);
  assert.equal(tag(card.text, "og:image:width"), String(DESK[0]));
  assert.equal(tag(card.text, "og:image:height"), String(DESK[1]));
  assert.equal(tag(card.text, "twitter:card"), "summary_large_image");
});

test("a phone opening the link sees its phone pictures side by side, sized and named", async () => {
  const env = hubEnv();
  const id = await published(env, "Nova");
  // None yet: the page is the icon, the name and Open it, with no empty frame.
  let phone = await page(env, `/a/${id}`, IPHONE);
  assert.equal(phone.status, 200);
  assert.ok(!phone.text.includes('class="pics"') && !phone.text.includes('class="card"'), "no picture, no frame");
  assert.ok(phone.text.includes("Open it"));

  for (const n of [0, 1, 2]) await picture(env, id, n, png(...PHONE, n), n ? "" : "?fresh=1");
  await picture(env, id, 3, png(...DESK, 3));
  phone = await page(env, `/a/${id}`, IPHONE);
  const imgs = [...phone.text.matchAll(/<div class="pics">(.*?)<\/div>/g)][0][1].match(/<img [^>]*>/g);
  assert.equal(imgs.length, 3, "the phone pictures, not the computer's");
  for (const [i, img] of imgs.entries()) {
    assert.ok(img.includes(`src="https://hub.example/shot/${id}/${i}"`), img);
    assert.ok(img.includes(`width="${PHONE[0]}" height="${PHONE[1]}"`), "its size is set, so nothing moves as it loads");
    assert.ok(img.includes('alt="Nova on a phone"'), img);
    assert.equal(img.includes('loading="lazy"'), i > 0, "the first comes at once, the rest when scrolled to");
  }

  // An app with a computer's picture only shows that one, as before.
  const other = await published(env, "Ledger");
  await picture(env, other, 0, png(...DESK, 9), "?fresh=1");
  const wide = await page(env, `/a/${other}`, IPHONE);
  assert.ok(wide.text.includes(`<div class="card"><img src="https://hub.example/shot/${other}/0" width="${DESK[0]}" height="${DESK[1]}" alt="Ledger"></div>`), wide.text);
});
