/* Every app wears an icon on the hub (IC-1017, cloud/worker/src/app-icon.js).
 *
 * The icon rides inside the bundle (ext/krate/icon/icon.png, the one
 * Krate's AI drew or the maker chose). The publish door keeps it beside the
 * app, and every surface names it: the publish answer, /meta, the app page,
 * the Player's home-screen manifest and icon. An app with none wears the
 * Krate document icon, never a blank or a letter.
 *
 *   node --experimental-wasm-modules --test cloud/worker/test/app-icon.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call } from "./org-tools.mjs";
import { iconInBundle, isIconPng } from "../src/app-icon.js";

const here = dirname(fileURLToPath(import.meta.url));
const fixture = (name) => new Uint8Array(readFileSync(join(here, "fixtures", name)));
const DOC = new Uint8Array(readFileSync(join(here, "..", "..", "..", "docs", "landing", "krate-document-icon.png")));

const hubEnv = () => {
  const env = orgEnv({ PUBLIC_BASE: "https://hub.example" });
  env.USAGE = { writeDataPoint() {} };
  env.ASSETS = {
    fetch: async (request) => {
      const path = new URL(request.url).pathname;
      if (path === "/krate-document-icon.png") return new Response(DOC);
      if (path === "/run.html") return new Response("<!doctype html><title>Player</title>");
      return new Response("not found", { status: 404 });
    },
  };
  return env;
};
const PHONE = {
  "user-agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
  accept: "text/html,application/xhtml+xml",
};
const PREVIEWER = { "user-agent": "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)", accept: "text/html" };
const side = (png) => ((png[16] << 24) | (png[17] << 16) | (png[18] << 8) | png[19]) >>> 0;

test("the fixture really carries a drawn icon, and the plain one does not", async () => {
  const drawn = await iconInBundle(fixture("notes-0.1.0-icon.krate"));
  assert.ok(drawn && isIconPng(drawn), "a square PNG inside the bundle");
  assert.equal(side(drawn), 512);
  assert.equal(await iconInBundle(fixture("notes-0.1.0.krate")), null);
});

test("a published app's own icon is kept beside it and named everywhere", async () => {
  const env = hubEnv();
  const bytes = fixture("notes-0.1.0-icon.krate");
  const made = await call(env, "alice", "POST", "/publish", { bytes, headers: { "x-krate-name": "Notes" } });
  assert.equal(made.status, 200, JSON.stringify(made.body));
  const id = made.body.id;
  assert.equal(made.body.icon, `https://hub.example/icon/${id}`);
  assert.equal(made.body.icon_own, true);

  const icon = await call(env, null, "GET", `/icon/${id}`);
  assert.equal(icon.status, 200);
  assert.equal(icon.headers.get("content-type"), "image/png");
  assert.deepEqual(icon.bytes, await iconInBundle(bytes), "the very icon the bundle carries");

  const meta = await call(env, null, "GET", `/meta/${id}`);
  assert.equal(meta.body.icon, `https://hub.example/icon/${id}`);
  assert.equal(meta.body.icon_own, true);

  // A phone opening the link sees it above the app's name.
  const phone = await call(env, null, "GET", `/a/${id}`, { headers: PHONE });
  assert.ok(String(phone.body).includes(`<img class="icon" src="https://hub.example/icon/${id}"`), "the phone page shows it");
  // A chat's link preview draws it, small beside the words, when there is
  // no screenshot.
  const card = String((await call(env, null, "GET", `/a/${id}`, { headers: PREVIEWER })).body);
  assert.ok(card.includes(`<meta property="og:image" content="https://hub.example/icon/${id}">`), card);
  assert.ok(card.includes(`<meta name="twitter:card" content="summary">`));
  assert.ok(card.includes(`<link rel="icon" href="https://hub.example/icon/${id}">`));

  // The Player: a home screen gets the app's icon at its real size.
  const m = (await call(env, null, "GET", `/run/${id}/app.webmanifest?name=Notes`)).body;
  assert.deepEqual(m.icons, [{ src: `/run/${id}/icon.png`, sizes: "512x512", type: "image/png", purpose: "any" }]);
  const run = await call(env, null, "GET", `/run/${id}/icon.png`);
  assert.equal(run.status, 200);
  assert.deepEqual(run.bytes, icon.bytes);
});

test("an app with no icon wears the Krate document icon, never a letter", async () => {
  const env = hubEnv();
  const made = await call(env, "alice", "POST", "/publish", { bytes: fixture("notes-0.1.0.krate"), headers: { "x-krate-name": "Notes" } });
  assert.equal(made.status, 200, JSON.stringify(made.body));
  const id = made.body.id;
  assert.equal(made.body.icon, "https://hub.example/player/krate-document-icon.png");
  assert.equal(made.body.icon_own, false);
  assert.equal((await call(env, null, "GET", `/icon/${id}`)).status, 404);
  assert.equal((await call(env, null, "GET", `/meta/${id}`)).body.icon, "https://hub.example/player/krate-document-icon.png");
  assert.ok(String((await call(env, null, "GET", `/a/${id}`, { headers: PHONE })).body).includes(`<img class="icon" src="https://hub.example/player/krate-document-icon.png"`));
  const card = String((await call(env, null, "GET", `/a/${id}`, { headers: PREVIEWER })).body);
  assert.ok(card.includes(`<link rel="icon" href="https://hub.example/player/krate-document-icon.png">`), card);
  assert.ok(card.includes("summary_large_image"), "the Krate card, wide, as before");

  const m = (await call(env, null, "GET", `/run/${id}/app.webmanifest?name=Notes`)).body;
  assert.deepEqual(m.icons, [{ src: "/player/krate-document-icon.png", sizes: "1024x1024", type: "image/png", purpose: "any" }]);
  const run = await call(env, null, "GET", `/run/${id}/icon.png`);
  assert.equal(run.status, 200);
  assert.deepEqual(run.bytes, DOC);
  // krate.tech's own pages show it from the hub, so another origin may load it.
  const doc = await call(env, null, "GET", "/player/krate-document-icon.png");
  assert.equal(doc.status, 200);
  assert.equal(doc.headers.get("cross-origin-resource-policy"), "cross-origin");
  // The letter a home screen kept before now leads to the real icon.
  const old = await call(env, null, "GET", `/run/${id}/icon.svg?name=Notes`);
  assert.equal(old.status, 301);
  assert.equal(old.headers.get("location"), `/run/${id}/icon.png`);
});

test("an icon the maker uploaded is kept over the one in the bundle", async () => {
  const env = hubEnv();
  const bytes = fixture("notes-0.1.0-icon.krate");
  const hash = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)), (b) => b.toString(16).padStart(2, "0")).join("");
  await env.BUNDLES.put(`icon:${hash}`, DOC, { httpMetadata: { contentType: "image/png" } });
  const made = await call(env, "alice", "POST", "/publish", { bytes, headers: { "x-krate-name": "Notes" } });
  assert.equal(made.body.id, hash);
  assert.deepEqual((await call(env, null, "GET", `/icon/${hash}`)).bytes, DOC);
});

test("an uploaded icon must be square", async () => {
  const env = hubEnv();
  const made = await call(env, "alice", "POST", "/publish", { bytes: fixture("notes-0.1.0.krate"), headers: { "x-krate-name": "Notes" } });
  const wide = DOC.slice();
  wide[19] = wide[19] ^ 1; // the width no longer equals the height
  const got = await call(env, "alice", "POST", `/icon/${made.body.id}`, { bytes: wide, headers: { "content-type": "image/png" } });
  assert.equal(got.status, 422);
});
