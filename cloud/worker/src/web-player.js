// The browser Player's side of the hub (IC-956 Phase 1).
//
// A Krate app opens in a tab on the browser's own WebAssembly engine. Three
// things here make that possible:
//
// 1. The web pack, made once per release at publish: the judged component
//    run through js-component-bindgen (the engine inside `jco transpile`,
//    crates/web-transpile compiled to wasm like the validator), stored in R2
//    beside the bundle at web/<tag>/<hash>. Idempotent: the same bytes are
//    never transpiled twice, and a release published before this existed is
//    made on its first open.
// 2. GET /a/<hash>/web: the bundle and its web pack in one answer, behind
//    exactly the checks /a/<hash> applies (a takedown, an organisation's
//    private release asked of its store with the person's own session).
// 3. GET /run/<hash> and /player/*: the Player page, sent with the headers
//    that make a tab cross-origin isolated (COOP same-origin + COEP
//    require-corp, the pair Phase 0 measured working in Chromium and
//    WebKit) -- which the app's blocking worker needs for shared memory.

import * as transpilerImport from "./transpiler.wasm";
import { currentHash, LINE_ID } from "./lines.js";

/// Which transpiler made a pack; part of its R2 key, so a pack made by
/// another version is never served as this one's. Must name the version
/// crates/web-transpile pins (TRANSPILER there).
export const WEB_PACK_TAG = "jcb-2.12.0";
export const WEB_PACK_TRANSPILER = "js-component-bindgen 2.12.0 (jco 1.35.0)";

/// A bundle larger than this is not unpacked in the Worker to make a pack;
/// such an app opens in Krate.
const MAX_PACK_SOURCE_BYTES = 16 * 1024 * 1024;

let transpilerExports = null;
function transpiler() {
  if (!transpilerExports) {
    transpilerExports =
      transpilerImport.default instanceof WebAssembly.Module
        ? new WebAssembly.Instance(transpilerImport.default, {}).exports
        : transpilerImport;
  }
  return transpilerExports;
}

/// The transpiler's answer for one component: `{ header, bytes }`, where
/// `bytes` is what is stored and served ([u32 header length][header][files]).
export function transpileComponent(component) {
  const t = transpiler();
  const input = t.krate_alloc(component.length);
  new Uint8Array(t.memory.buffer, input, component.length).set(component);
  const out = t.krate_transpile(input, component.length);
  const view = new DataView(t.memory.buffer);
  const length = view.getUint32(out, true);
  const bytes = new Uint8Array(t.memory.buffer, out + 4, length).slice();
  t.krate_free(out, 4 + length);
  t.krate_free(input, component.length);
  const hlen = new DataView(bytes.buffer).getUint32(0, true);
  const header = JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + hlen)));
  return { header, bytes };
}

const packKey = (hash) => `web/${WEB_PACK_TAG}/${hash}`;
/// Where the tab Player's pack for `hash` is kept in R2, for removing it
/// with its app (account-delete.js).
export const webPackKey = packKey;

/// Make the web pack for `hash` if it does not exist yet. `judgedComponent`
/// is the validator's: the component exactly as judged, or the refusal.
/// Answers `{ ok: true, bytes }` or `{ ok: false, problem }`; never throws.
export async function ensureWebPack(env, hash, bundle, judgedComponent) {
  try {
    const existing = await env.BUNDLES.get(packKey(hash));
    if (existing) {
      const bytes = new Uint8Array(await existing.arrayBuffer());
      const failed = existing.customMetadata && existing.customMetadata.failed;
      return failed ? { ok: false, problem: failed } : { ok: true, bytes, cached: true };
    }
    if (bundle.length > MAX_PACK_SOURCE_BYTES) {
      return { ok: false, problem: "too big to open in a tab" };
    }
    const component = judgedComponent(bundle);
    if (!component.ok) return { ok: false, problem: component.problem };
    const { header, bytes } = transpileComponent(component.bytes);
    if (!header.ok) {
      // Remembered, so a component the transpiler refuses costs one try.
      await env.BUNDLES.put(packKey(hash), new Uint8Array(0), {
        customMetadata: { failed: String(header.problem || "the transpiler refused it").slice(0, 500) },
      });
      return { ok: false, problem: header.problem };
    }
    await env.BUNDLES.put(packKey(hash), bytes, {
      customMetadata: { transpiler: WEB_PACK_TRANSPILER, component: header.component_sha256 },
    });
    return { ok: true, bytes };
  } catch (err) {
    return { ok: false, problem: String((err && err.message) || err) };
  }
}

/// The headers a Player page and everything it loads carry: cross-origin
/// isolated (shared memory for the app's blocking worker), loadable by this
/// origin only, and scripts only from here and the Blob the glue becomes.
export const ISOLATED = {
  "cross-origin-opener-policy": "same-origin",
  "cross-origin-embedder-policy": "require-corp",
  "cross-origin-resource-policy": "same-origin",
  "content-security-policy":
    "default-src 'self'; script-src 'self' blob: 'wasm-unsafe-eval'; worker-src 'self' blob:; " +
    // ws: and wss: named: a bare * has not always covered them, and the
    // team data's live socket (org-data-live.js) is one.
    "connect-src * ws: wss:; img-src 'self' data: blob:; style-src 'self'; font-src 'self'; " +
    // An app's own clips and sounds play from a Blob of its bundle, and a
    // video it names by https address plays from there (media.js). Without
    // this, default-src refused every one of them (K-1529).
    "media-src 'self' blob: https:; " +
    "frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
};

const TYPES = {
  html: "text/html; charset=utf-8",
  js: "text/javascript; charset=utf-8",
  css: "text/css; charset=utf-8",
  wasm: "application/wasm",
  woff2: "font/woff2",
  png: "image/png",
  json: "application/json",
  svg: "image/svg+xml",
};

/// The files the Player page is made of, by name. Anything else under
/// /player/ is not found.
const PLAYER_FILES = new Set([
  "run.html",
  "player.js",
  "player.css",
  "app-worker.js",
  "hosts.js",
  "bridge.js",
  "ring.js",
  // Sound (K-1134): the page's and worker's half, and the audio thread.
  "audio.js",
  "audio-worklet.js",
  "org-data.js",
  "org-device.js",
  // An app's database (K-1149): the loader, and SQLite with the desktop's
  // rules, fetched only by an app that imports store.sql.
  "sqldb.js",
  "sql.wasm",
  // An app's shared store and its secrets (IC-974): the page keeps both.
  "shared-store.js",
  "secret-store.js",
  // The device's senses (IC-974): the page's half, and the service worker
  // a notification is shown through (its scope, /player/notify/, holds no
  // page, and it has no fetch handler).
  "senses.js",
  "notify-sw.js",
  // Serial and USB devices the person picks (IC-992): the page's half.
  "devices.js",
  // Video and sound files an app plays (K-1348): the page's half.
  "media.js",
  // 3D (krate:gfx/scene3d): the page's WebGPU half, fetched by both the
  // page and the app's worker.
  "scene3d.js",
  // An app's own GPU device (krate:gpu): both halves.
  "gpu.js",
  // An app's own folder and the folders the person picks (IC-1010): the
  // page's half and the worker that keeps the files in the browser's storage.
  "folders.js",
  "fs-worker.js",
  // A .krate file opened in the tab (/run/file): the transpiler the hub
  // makes each release's web pack with, run in the page instead, so the file
  // never leaves the browser; and the service worker that takes a file
  // shared to the installed Player (Android's share sheet) before it can
  // reach the network.
  "transpiler.wasm",
  "file-sw.js",
  "krate_web.js",
  "krate_web_bg.wasm",
  "validator.wasm",
  "geist-var-latin.woff2",
  "krate-mark-3d-96.png",
  "krate-favicon.png",
  "krate-app-icon.png",
  // The link card a chat shows for an app with no picture of its own, and
  // for a team's private app (receive.js).
  "krate-card.png",
  // What an app with no icon of its own wears everywhere (IC-1017).
  "krate-document-icon.png",
]);

async function asset(env, url, name, request) {
  if (!env.ASSETS || !PLAYER_FILES.has(name)) return null;
  // The file's version tag goes out with it, and a browser that has it asks
  // with If-None-Match: once the five minutes are up it hears "not changed"
  // instead of downloading the Player again (1.6 MB of wasm, K-1406).
  const ask = request && request.headers.get("if-none-match");
  const res = await env.ASSETS.fetch(new Request(new URL(`/${name}`, url), ask ? { headers: { "if-none-match": ask } } : undefined));
  if (!res || (res.status !== 200 && res.status !== 304)) return null;
  const ext = name.slice(name.lastIndexOf(".") + 1);
  const etag = res.headers.get("etag");
  return new Response(res.status === 304 ? null : res.body, {
    status: res.status,
    headers: {
      ...(etag ? { etag } : {}),
      "content-type": TYPES[ext] || "application/octet-stream",
      "cache-control": name === "run.html" ? "no-cache" : "public, max-age=300",
      ...ISOLATED,
      // The link card is fetched by chat apps from anywhere, not by this page.
      // The Krate document icon is shown by krate.tech's own pages (the
      // gallery, Studio in a tab) for an app with no icon (IC-1017).
      ...(name === "krate-card.png" || name === "krate-document-icon.png" ? { "cross-origin-resource-policy": "cross-origin" } : {}),
      // The file page's service worker answers for /run/file and nothing else.
      ...(name === "file-sw.js" ? { "service-worker-allowed": FILE_PAGE } : {}),
    },
  });
}

/// The Player's addresses: one release (`/run/<hash>`), or an
/// organisation's app as it is now (`/run/org/<slug>/<app-id>`, which the
/// page resolves to the current release with the person's session -- the
/// address a phone keeps on its home screen, so an update never breaks it),
/// or a public app as it is now (`/run/v<line>`, the app's own link,
/// IC-976: what a home screen keeps for it, so an update reaches it too),
/// each with its web app manifest and icon; or `/run/file`, a .krate file the
/// person has, opened in the page without being sent anywhere. Neither the
/// line nor `file` is a group of its own, so the groups others read keep
/// their numbers.
export const RUN_PATH = /^\/run\/(?:([0-9a-f]{64})|org\/([a-z][a-z0-9-]{1,38})\/([a-z0-9][a-z0-9._-]{0,127})|v[0-9a-f]{11}|file)(?:\/(app\.webmanifest|icon\.svg|icon\.png))?\/?$/;

/// The Player's page for a .krate file the person has.
export const FILE_PAGE = "/run/file";

/// What a home screen calls an app: the name the page judged, trimmed, with
/// nothing that is not printable.
function appName(raw) {
  const name = String(raw || "").replace(/[\u0000-\u001f\u007f-\u009f<>]/g, "").replace(/\s+/g, " ").trim().slice(0, 45);
  return name || "Krate app";
}

/// The build an address names, for its icon: a release by its hash, a
/// line by the build it opens now. A team's app has none here: its icon is
/// never served from a public address.
async function hashOfBase(env, base) {
  const m = /^\/run\/([0-9a-f]{64})$/.exec(base);
  if (m) return m[1];
  const line = base.slice("/run/".length);
  if (LINE_ID.test(line)) return currentHash(env, line).catch(() => null);
  return null;
}

/// The side of a square PNG, from its header.
function pngSide(bytes) {
  if (!bytes || bytes.length < 24) return 0;
  return ((bytes[16] << 24) | (bytes[17] << 16) | (bytes[18] << 8) | bytes[19]) >>> 0;
}

/// The icon an address's app wears (IC-1017): its own, kept beside it by
/// the publish door, else null.
async function ownIcon(env, base) {
  const hash = await hashOfBase(env, base);
  if (!hash || !env.BUNDLES) return null;
  try {
    const object = await env.BUNDLES.get(`icon:${hash}`);
    return object ? new Uint8Array(await object.arrayBuffer()) : null;
  } catch (_) {
    return null;
  }
}

/// GET /run/<...>/app.webmanifest?name=<name>: what lets a phone (or a
/// computer's browser) add the app to its home screen as itself -- its name,
/// its icon, opening on its own without the browser's bar.
async function manifestFor(env, base, name) {
  // The app's own icon at its real size, else the Krate document icon: a
  // home screen never shows a letter or a blank (IC-1017).
  const own = await ownIcon(env, base);
  const side = pngSide(own);
  const body = {
    id: base,
    name,
    short_name: name.length > 12 ? name.split(" ")[0].slice(0, 12) : name,
    description: `${name}, a Krate app`,
    start_url: base,
    // The whole Player, so the address a release opens from is inside it too.
    scope: "/run/",
    display: "standalone",
    background_color: "#fbfbfd",
    theme_color: "#fbfbfd",
    icons: own && side
      ? [{ src: `${base}/icon.png`, sizes: `${side}x${side}`, type: "image/png", purpose: "any" }]
      : [{ src: "/player/krate-document-icon.png", sizes: "1024x1024", type: "image/png", purpose: "any" }],
  };
  return new Response(JSON.stringify(body), {
    headers: { "content-type": "application/manifest+json; charset=utf-8", "cache-control": "public, max-age=300", ...ISOLATED },
  });
}

/// GET /run/file/app.webmanifest: the Player as an app that opens .krate
/// files. Installed (Chromium on a computer), the computer opens a .krate
/// with it (file_handlers, read by the page's launchQueue); on Android, a
/// .krate shared from any app comes to it (share_target, which the page's
/// service worker, file-sw.js, takes before it can reach the network).
/// Browsers without either ignore them, and the page's own picker is the
/// way in.
function fileManifest() {
  const body = {
    id: FILE_PAGE,
    name: "Krate",
    short_name: "Krate",
    description: "Open .krate apps in this browser. The file is not uploaded.",
    start_url: FILE_PAGE,
    scope: FILE_PAGE,
    display: "standalone",
    background_color: "#fbfbfd",
    theme_color: "#fbfbfd",
    icons: [{ src: "/player/krate-app-icon.png", sizes: "1024x1024", type: "image/png", purpose: "any" }],
    file_handlers: [{ action: FILE_PAGE, accept: { "application/x-krate": [".krate"] } }],
    // Each file in its own window, so an app already open keeps running.
    launch_handler: { client_mode: "navigate-new" },
    share_target: {
      action: FILE_PAGE,
      method: "POST",
      enctype: "multipart/form-data",
      // A chat app hands a .krate over as whatever type it guessed.
      params: { files: [{ name: "file", accept: [".krate", "application/x-krate", "application/octet-stream", "application/zip"] }] },
    },
  };
  return new Response(JSON.stringify(body), {
    headers: { "content-type": "application/manifest+json; charset=utf-8", "cache-control": "public, max-age=300", ...ISOLATED },
  });
}

/// POST /run/file: a share that reached the hub instead of the page's
/// service worker (one not installed yet, or cleared). The file is not read,
/// kept or answered with: the body is dropped unread and the person is sent
/// to the page, which asks them to choose the file there.
export async function fileShareFallback(request) {
  try { if (request.body && request.body.cancel) await request.body.cancel(); } catch (_) {}
  return new Response(null, { status: 303, headers: { location: `${FILE_PAGE}?share=lost`, "cache-control": "no-store" } });
}

/// GET /run/<...>/icon.png: the app's own icon, else the Krate document
/// icon (IC-1017). icon.svg, the letter a home screen kept before, now
/// sends it here.
async function iconFor(env, url, base) {
  const own = await ownIcon(env, base);
  if (own) {
    return new Response(own, {
      headers: { "content-type": "image/png", "cache-control": "public, max-age=3600", ...ISOLATED },
    });
  }
  const doc = await asset(env, url, "krate-document-icon.png");
  return doc || new Response("not found", { status: 404, headers: { "content-type": "text/plain", ...ISOLATED } });
}

/// GET /run/<hash> or /run/org/<slug>/<app-id>: the Player page for one
/// app. The page itself decides nothing about the app until it has fetched
/// and judged it.
export async function playerPage(request, url, env) {
  const m = RUN_PATH.exec(url.pathname);
  if (!m) return null;
  if (!m[1] && !m[2] && url.pathname.startsWith(FILE_PAGE)) {
    if (m[4] === "app.webmanifest") return fileManifest();
    if (m[4] === "icon.svg" || m[4] === "icon.png") return iconFor(env, url, FILE_PAGE);
  }
  const base = m[1] ? `/run/${m[1]}` : m[2] ? `/run/org/${m[2]}/${m[3]}` : url.pathname.slice(0, "/run/v".length + 11);
  if (m[4] === "app.webmanifest") return manifestFor(env, base, appName(url.searchParams.get("name")));
  if (m[4] === "icon.svg") return new Response(null, { status: 301, headers: { location: `${base}/icon.png`, "cache-control": "public, max-age=86400", ...ISOLATED } });
  if (m[4] === "icon.png") return iconFor(env, url, base);
  const page = await asset(env, url, "run.html");
  if (page) return page;
  return new Response("The Player is not installed on this hub yet: run scripts/build-web-player.sh before deploying.", {
    status: 503,
    headers: { "content-type": "text/plain; charset=utf-8", ...ISOLATED },
  });
}

/// GET /player/<file>.
export async function playerAsset(request, url, env) {
  const name = url.pathname.slice("/player/".length);
  const res = await asset(env, url, name, request);
  return res || new Response("not found", { status: 404, headers: { "content-type": "text/plain", ...ISOLATED } });
}

/// GET /validator.wasm: the same module, for krate.tech's pages, which
/// load it cross-origin (a tab signing as an organisation's device,
/// IC-958). Not isolated, and readable from any origin.
export async function validatorFile(request, url, env) {
  const res = env.ASSETS && (await env.ASSETS.fetch(new Request(new URL("/validator.wasm", url))));
  if (!res || res.status !== 200) {
    return new Response("not found", { status: 404, headers: { "content-type": "text/plain", "access-control-allow-origin": "*" } });
  }
  return new Response(request.method === "HEAD" ? null : res.body, {
    status: 200,
    headers: {
      "content-type": "application/wasm",
      "access-control-allow-origin": "*",
      "cache-control": "no-cache",
      "cross-origin-resource-policy": "cross-origin",
    },
  });
}

/// GET /a/<hash>/web. `access(object)` applies /a/<hash>'s own checks and
/// answers null (go ahead) or the refusal Response.
export async function webPackRoute(env, hash, { lookup, access, judgedComponent, storeTag, ifNoneMatch }) {
  const found = await lookup(hash);
  if (found.response) return found.response;
  const { object, privateOrg } = found;
  if (privateOrg) {
    const refused = await access(object, privateOrg);
    if (refused) return refused;
  }
  const noStore = { "cache-control": "private, no-store", vary: "authorization" };
  const cache = privateOrg ? noStore : { "cache-control": "public, max-age=300" };
  // A public app's bytes here are named by its hash and the pack version,
  // so they carry that as their version tag. The browser keeps them and asks
  // each time; the answer comes after the takedown and access checks above,
  // and is "not changed" with no body when it has them (K-1406): an app
  // opened again downloads nothing, and a taken-down one still stops.
  const etag = privateOrg ? null : `"${hash}.${WEB_PACK_TAG}"`;
  if (etag && ifNoneMatch && ifNoneMatch.split(",").some((t) => t.trim().replace(/^W\//, "") === etag)) {
    try { if (object.body && object.body.cancel) await object.body.cancel(); } catch (_) {}
    return new Response(null, { status: 304, headers: { etag, "cache-control": "public, no-cache", "cross-origin-resource-policy": "same-origin" } });
  }
  if (object.size > MAX_PACK_SOURCE_BYTES) {
    try { if (object.body && object.body.cancel) await object.body.cancel(); } catch (_) {}
    return webJson({ error: "no-tab", message: "This app is too big to open in a tab. It opens in Krate on a computer." }, 422, cache);
  }
  const bundle = new Uint8Array(await object.arrayBuffer());
  const pack = await ensureWebPack(env, hash, bundle, judgedComponent);
  if (!pack.ok) {
    return webJson({ error: "no-tab", message: "This app opens in Krate, not in a tab yet.", detail: pack.problem }, 422, cache);
  }
  const body = new Uint8Array(4 + bundle.length + pack.bytes.length);
  new DataView(body.buffer).setUint32(0, bundle.length, true);
  body.set(bundle, 4);
  body.set(pack.bytes, 4 + bundle.length);
  // Whose app this is, as the hub knows it from the publisher's sign-in: the
  // Player keys the app's storage by it, so another publisher declaring the
  // same app id never reaches this one's data (security review, 2026-11-03).
  const tag = storeTag ? await storeTag().catch(() => null) : null;
  return new Response(body, {
    headers: {
      "content-type": "application/octet-stream",
      "content-length": String(body.length),
      "cross-origin-resource-policy": "same-origin",
      "x-krate-web-pack": WEB_PACK_TAG,
      ...(tag ? { "x-krate-store": tag } : {}),
      ...(etag ? { etag, "cache-control": "public, no-cache" } : cache),
    },
  });
}

function webJson(value, status, extra) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json", "cross-origin-resource-policy": "same-origin", ...(extra || {}) },
  });
}
