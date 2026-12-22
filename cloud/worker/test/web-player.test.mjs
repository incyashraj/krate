/* The browser Player's side of the hub (IC-956 Phase 1): each release's web
 * pack made once at publish by the real transpiler (crates/web-transpile
 * compiled to wasm), served at /a/<hash>/web behind exactly /a/'s checks,
 * the Player page cross-origin isolated, and a sign-in that comes back to
 * the app the tab was opening.
 *
 *   scripts/build-hub-validator.sh && scripts/build-web-player.sh
 *   node --experimental-wasm-modules --test cloud/worker/test/web-player.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { orgEnv, call, acme, fixture, worker } from "./org-tools.mjs";
import { sha256Hex } from "./r2-mock.mjs";
import { WEB_PACK_TAG } from "../src/web-player.js";

const here = dirname(fileURLToPath(import.meta.url));
const BOUNCE = new Uint8Array(readFileSync(join(here, "..", "..", "..", "evidence", "ported", "bounce.krate")));

/* The Player's files, as Workers static assets would hold them. */
function withAssets(env) {
  const files = { "/run.html": "<!doctype html><title>Player</title>", "/player.js": "export {}" };
  env.ASSETS = {
    fetch: async (request) => {
      const path = new URL(request.url).pathname;
      return files[path] ? new Response(files[path]) : new Response("not found", { status: 404 });
    },
  };
  return env;
}

function unpack(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const blen = dv.getUint32(0, true);
  const bundle = bytes.subarray(4, 4 + blen);
  const hlen = dv.getUint32(4 + blen, true);
  const header = JSON.parse(new TextDecoder().decode(bytes.subarray(8 + blen, 8 + blen + hlen)));
  return { bundle, header, files: bytes.subarray(8 + blen + hlen) };
}

test("a publish makes the release's web pack once, and /a/<hash>/web serves it with the bundle", async () => {
  const env = withAssets(orgEnv());
  let packPuts = 0;
  const put = env.BUNDLES.put;
  env.BUNDLES.put = (k, ...a) => ((packPuts += String(k).startsWith("web/") ? 1 : 0), put(k, ...a));
  const hash = await sha256Hex(BOUNCE);
  const first = await call(env, "alice", "POST", "/publish", { bytes: BOUNCE });
  assert.strictEqual(first.status, 200, JSON.stringify(first.body));
  assert.ok(env.BUNDLES._blobs.has(`web/${WEB_PACK_TAG}/${hash}`), "made at publish");
  const again = await call(env, "alice", "POST", "/publish", { bytes: BOUNCE });
  assert.strictEqual(again.status, 200);
  assert.strictEqual(packPuts, 1, "the same bytes are never transpiled twice");

  const res = await call(env, null, "GET", `/a/${hash}/web`);
  assert.strictEqual(res.status, 200, JSON.stringify(res.body));
  assert.strictEqual(res.headers.get("cross-origin-resource-policy"), "same-origin");
  const { bundle, header, files } = unpack(res.bytes);
  assert.deepStrictEqual([...bundle], [...BOUNCE], "the bundle exactly as stored");
  assert.strictEqual(header.ok, true);
  assert.ok(header.files.some((f) => f.name === "app.js"));
  const wasm = header.files.filter((f) => f.name.endsWith(".wasm"));
  assert.ok(wasm.length > 0 && wasm.every((f) => f.embedded && header.modules.includes(f.sha256)), "every core file is a module of the component");
  assert.strictEqual(files.length, header.files.reduce((n, f) => n + f.size, 0));
  assert.strictEqual(packPuts, 1, "serving it makes nothing");
});

test("a release published before the Player gets its pack on its first open", async () => {
  const env = withAssets(orgEnv());
  const hash = await sha256Hex(BOUNCE);
  assert.strictEqual((await call(env, "alice", "POST", "/publish", { bytes: BOUNCE })).status, 200);
  env.BUNDLES._blobs.delete(`web/${WEB_PACK_TAG}/${hash}`);
  const res = await call(env, null, "GET", `/a/${hash}/web`);
  assert.strictEqual(res.status, 200);
  assert.ok(env.BUNDLES._blobs.has(`web/${WEB_PACK_TAG}/${hash}`));
  assert.strictEqual((await call(env, null, "GET", `/a/${"0".repeat(64)}/web`)).status, 404);
});

test("an organisation's private release opens in a tab only for whom /a/ would hand it", async () => {
  const env = withAssets(orgEnv());
  await acme(env);
  const up = await call(env, "carol", "POST", "/orgs/acme/candidates", { bytes: fixture("candidate-v1.krate") });
  assert.strictEqual(up.status, 201, JSON.stringify(up.body));
  const digest = up.body.digest;
  assert.ok(env.BUNDLES._blobs.has(`web/${WEB_PACK_TAG}/${digest}`), "made when the candidate arrives");
  assert.strictEqual((await call(env, "bob", "POST", `/orgs/acme/candidates/${digest}/approve`)).status, 200);

  const nobody = await call(env, null, "GET", `/a/${digest}/web`);
  assert.deepStrictEqual([nobody.status, nobody.body.error], [403, "not-signed-in"]);
  const stranger = await call(env, "stranger", "GET", `/a/${digest}/web`);
  assert.deepStrictEqual([stranger.status, stranger.body.error], [403, "not-a-member"]);
  assert.ok(!JSON.stringify(stranger.body).includes("acme"), "a stranger learns no organisation (R8)");
  const member = await call(env, "dan", "GET", `/a/${digest}/web`);
  assert.strictEqual(member.status, 200);
  assert.match(member.headers.get("cache-control"), /private, no-store/);
  assert.ok(unpack(member.bytes).header.ok);
});

test("the hub answers /favicon.ico with Krate's icon, which Claude's directory shows beside the connector", async () => {
  const env = orgEnv();
  const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3]);
  env.ASSETS = {
    fetch: async (request) =>
      new URL(request.url).pathname === "/krate-favicon.png" ? new Response(png) : new Response("not found", { status: 404 }),
  };
  const res = await worker.fetch(new Request("https://hub.example/favicon.ico"), env);
  assert.strictEqual(res.status, 200);
  assert.strictEqual(res.headers.get("content-type"), "image/png");
  assert.deepStrictEqual(new Uint8Array(await res.arrayBuffer()), png);
  const head = await worker.fetch(new Request("https://hub.example/favicon.ico", { method: "HEAD" }), env);
  assert.strictEqual(head.status, 200);
  delete env.ASSETS;
  assert.strictEqual((await worker.fetch(new Request("https://hub.example/favicon.ico"), env)).status, 404);
});

test("the Player page and its files are cross-origin isolated; nothing else is served there", async () => {
  const env = withAssets(orgEnv());
  const page = await worker.fetch(new Request(`https://hub.example/run/${"a".repeat(64)}`), env);
  assert.strictEqual(page.status, 200);
  assert.strictEqual(page.headers.get("cross-origin-opener-policy"), "same-origin");
  assert.strictEqual(page.headers.get("cross-origin-embedder-policy"), "require-corp");
  assert.match(page.headers.get("content-security-policy"), /script-src 'self' blob: 'wasm-unsafe-eval'/);
  // An app's bundled clips play from a Blob (K-1529).
  assert.match(page.headers.get("content-security-policy"), /media-src 'self' blob: https:/);
  assert.match(page.headers.get("content-type"), /text\/html/);
  const js = await worker.fetch(new Request("https://hub.example/player/player.js"), env);
  assert.strictEqual(js.headers.get("cross-origin-embedder-policy"), "require-corp");
  assert.match(js.headers.get("content-type"), /javascript/);
  for (const path of ["/player/secret.txt", "/player/../index.js", "/run/not-a-hash"]) {
    const res = await worker.fetch(new Request(`https://hub.example${path}`), env);
    assert.strictEqual(res.status, 404, path);
  }
  // Without the built Player the page says what to run, never a blank page.
  delete env.ASSETS;
  const bare = await worker.fetch(new Request(`https://hub.example/run/${"a".repeat(64)}`), env);
  assert.strictEqual(bare.status, 503);
  assert.match(await bare.text(), /build-web-player/);
});

test("a sign-in the Player started comes back to that app's page on this hub, with its nonce", async () => {
  const env = withAssets(orgEnv());
  const hash = "b".repeat(64);
  const nonce = "n0nce-n0nce-n0nce-1";
  env._kv.set("email:tok1", JSON.stringify({ email: "erin@example.com", from: `player:${hash}`, nonce, app_nonce: "" }));
  const res = await worker.fetch(new Request("https://hub.example/login/email/verify?t=tok1"), env);
  assert.strictEqual(res.status, 302);
  const location = res.headers.get("location");
  assert.ok(location.startsWith(`/run/${hash}#`), location);
  const hand = new URLSearchParams(location.split("#")[1]);
  assert.strictEqual(hand.get("nonce"), nonce);
  assert.ok(hand.get("token"));
  // A `from` that names anything else is an ordinary web sign-in.
  env._kv.set("email:tok2", JSON.stringify({ email: "erin@example.com", from: "player:https://evil.example", nonce, app_nonce: "" }));
  const other = await worker.fetch(new Request("https://hub.example/login/email/verify?t=tok2"), env);
  assert.ok(other.headers.get("location").startsWith("https://krate.tech/login/done/"), other.headers.get("location"));
});

test("a company app can go on a home screen as itself: its manifest, its icon, and an address that opens the current release", async () => {
  const env = withAssets(orgEnv());
  const hash = "c".repeat(64);
  const get = (path) => worker.fetch(new Request(`https://hub.example${path}`), env);
  // The organisation's address for an app serves the same page.
  const page = await get("/run/org/acme/dev.acme.inspections");
  assert.strictEqual(page.status, 200);
  assert.strictEqual(page.headers.get("cross-origin-embedder-policy"), "require-corp");
  for (const bad of ["/run/org/Acme/x", "/run/org/acme/", "/run/org/acme/a/b", `/run/${hash}/other.json`, "/run/org/a/x"]) {
    assert.strictEqual((await get(bad)).status, 404, bad);
  }
  const res = await get("/run/org/acme/dev.acme.inspections/app.webmanifest?name=" + encodeURIComponent("Site inspections\u0007<b>"));
  assert.strictEqual(res.status, 200);
  assert.match(res.headers.get("content-type"), /application\/manifest\+json/);
  const m = await res.json();
  assert.deepStrictEqual(
    [m.id, m.start_url, m.scope, m.display, m.name, m.short_name],
    ["/run/org/acme/dev.acme.inspections", "/run/org/acme/dev.acme.inspections", "/run/", "standalone", "Site inspectionsb", "Site"],
  );
  // A team's app is never given a public icon: it wears the Krate document
  // icon on a home screen, never a letter (IC-1017).
  assert.deepStrictEqual(m.icons, [{ src: "/player/krate-document-icon.png", sizes: "1024x1024", type: "image/png", purpose: "any" }]);
  // The letter icon a home screen kept before now sends it to the real one.
  const old = await get(`/run/${hash}/icon.svg?name=${encodeURIComponent("\"/><script>1</script>")}`);
  assert.strictEqual(old.status, 301);
  assert.strictEqual(old.headers.get("location"), `/run/${hash}/icon.png`);
  const one = await (await get(`/run/${hash}/app.webmanifest`)).json();
  assert.deepStrictEqual([one.start_url, one.name], [`/run/${hash}`, "Krate app"]);
});

test("a sign-in started from an organisation's app address comes back to it", async () => {
  const env = withAssets(orgEnv());
  const nonce = "n0nce-n0nce-n0nce-2";
  env._kv.set("email:tok3", JSON.stringify({ email: "erin@example.com", from: "player:org/acme/dev.acme.inspections", nonce, app_nonce: "" }));
  const res = await worker.fetch(new Request("https://hub.example/login/email/verify?t=tok3"), env);
  assert.ok(res.headers.get("location").startsWith("/run/org/acme/dev.acme.inspections#"), res.headers.get("location"));
  for (const from of ["player:org/acme/../x", "player:org/ACME/x", "player:org/acme/x/y"]) {
    env._kv.set("email:tok4", JSON.stringify({ email: "erin@example.com", from, nonce, app_nonce: "" }));
    const other = await worker.fetch(new Request("https://hub.example/login/email/verify?t=tok4"), env);
    assert.ok(other.headers.get("location").startsWith("https://krate.tech/login/done/"), `${from}: ${other.headers.get("location")}`);
  }
});

/* K-1129: a shared link tapped on a phone opens the app in the tab. It used
 * to say the app runs on computers and offer only to copy the link, though
 * the Player runs in the phone's own browser. */
test("a phone that opens a shared link is offered to open it here, in the tab", async () => {
  const env = withAssets(orgEnv());
  const hash = await sha256Hex(BOUNCE);
  assert.strictEqual((await call(env, "alice", "POST", "/publish", { bytes: BOUNCE })).status, 200);
  const iphone =
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1";
  const page = await call(env, null, "GET", `/a/${hash}`, { headers: { "user-agent": iphone, accept: "text/html" } });
  assert.strictEqual(page.status, 200);
  const html = String(page.body);
  assert.match(html, new RegExp(`<a class="go" href="[^"]*/run/${hash}">Open it</a>`), html);
  assert.ok(!/runs on computers/.test(html), "no longer sends a phone to a computer");
  // No dead ends on a phone: the link itself opens on a computer too, and a
  // phone cannot open the downloaded file.
  assert.ok(!/Copy the link/.test(html), "no copying the link for a computer");
  assert.ok(!/\?dl=1/.test(html), "no download a phone cannot open");
});

test("an org app's link opened by a browser goes to the app's page; the CLI and the console still get its answer (K-1166)", async () => {
  const env = withAssets(orgEnv());
  const at = "https://hub.example/orgs/acme/apps/dev.acme.inspections/current";
  const browser = await worker.fetch(new Request(at, { headers: { accept: "text/html,application/xhtml+xml,*/*;q=0.8" } }), env);
  assert.strictEqual(browser.status, 303);
  assert.strictEqual(browser.headers.get("location"), "/run/org/acme/dev.acme.inspections");
  // A tool asks without text/html; the console asks with its session.
  for (const headers of [{ accept: "application/json" }, { accept: "text/html", authorization: "Bearer gho_dan" }]) {
    const res = await worker.fetch(new Request(at, { headers }), env);
    assert.notStrictEqual(res.status, 303, JSON.stringify(headers));
  }
  // Only that address: no other org path, and no made-up slug, is sent anywhere.
  for (const other of ["/orgs/acme/apps", "/orgs/Acme/apps/x/current", "/orgs/acme/apps/a/b/current"]) {
    const res = await worker.fetch(new Request(`https://hub.example${other}`, { headers: { accept: "text/html" } }), env);
    assert.notStrictEqual(res.status, 303, other);
  }
});

// K-1406: a public app's tab bytes carry a version tag; a browser that
// has them is told "not changed" with no body -- after the takedown and
// access checks, so a taken-down app still stops. A team's private app
// is never kept.
test("an app opened again in a tab is not downloaded again, and a takedown still stops it", async () => {
  const env = withAssets(orgEnv());
  env.KRATE_ADMINS = "root";
  const hash = await sha256Hex(BOUNCE);
  assert.strictEqual((await call(env, "alice", "POST", "/publish", { bytes: BOUNCE })).status, 200);
  const first = await call(env, null, "GET", `/a/${hash}/web`);
  assert.strictEqual(first.status, 200);
  const etag = first.headers.get("etag");
  assert.strictEqual(etag, `"${hash}.${WEB_PACK_TAG}"`, "named by the bundle and the pack version");
  assert.strictEqual(first.headers.get("cache-control"), "public, no-cache", "kept, and asked about each time");

  const again = await call(env, null, "GET", `/a/${hash}/web`, { headers: { "if-none-match": etag } });
  assert.strictEqual(again.status, 304, "not changed");
  assert.strictEqual(again.bytes.length, 0, "no body");
  assert.strictEqual(again.headers.get("etag"), etag);
  const other = await call(env, null, "GET", `/a/${hash}/web`, { headers: { "if-none-match": `"${hash}.an-older-pack"` } });
  assert.strictEqual(other.status, 200, "an older pack version gets the new bytes");

  assert.strictEqual((await call(env, "root", "POST", `/admin/takedown/${hash}`, { json: { reason: "test" } })).status, 200);
  const down = await call(env, null, "GET", `/a/${hash}/web`, { headers: { "if-none-match": etag } });
  assert.strictEqual(down.status, 451, "a taken-down app is refused, not told it has not changed");
});

test("a team's private app in a tab carries no version tag and is never kept", async () => {
  const env = withAssets(orgEnv());
  await acme(env);
  const up = await call(env, "carol", "POST", "/orgs/acme/candidates", { bytes: fixture("candidate-v1.krate") });
  const digest = up.body.digest;
  assert.strictEqual((await call(env, "bob", "POST", `/orgs/acme/candidates/${digest}/approve`)).status, 200);
  const res = await call(env, "carol", "GET", `/a/${digest}/web`, { headers: { "if-none-match": `"${digest}.${WEB_PACK_TAG}"` } });
  assert.strictEqual(res.status, 200, "a member gets the bytes, never a 304");
  assert.strictEqual(res.headers.get("etag"), null);
  assert.match(res.headers.get("cache-control"), /no-store/);
});

test("the Player's files carry their version tag and answer not-changed", async () => {
  const env = withAssets(orgEnv());
  env.ASSETS = {
    fetch: async (request) => {
      if (request.headers.get("if-none-match") === '"v1"') return new Response(null, { status: 304, headers: { etag: '"v1"' } });
      return new Response("export {}", { headers: { etag: '"v1"' } });
    },
  };
  const first = await call(env, null, "GET", "/player/player.js");
  assert.strictEqual(first.status, 200);
  assert.strictEqual(first.headers.get("etag"), '"v1"');
  const again = await call(env, null, "GET", "/player/player.js", { headers: { "if-none-match": '"v1"' } });
  assert.strictEqual(again.status, 304);
  assert.strictEqual(again.bytes.length, 0);
});
