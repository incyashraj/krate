// krate.tech's Worker (cloud/site/site.js): the Claude Desktop downloads
// redirect to the hub's stable address (IC-1005), and nothing else does.
//
//   node cloud/site/site-test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import site, { desktopDownload, movedTo, invitePage, appCardTags, appPage } from "./site.js";
import { inviteFor, checkInvite, seal } from "./invite.js";

assert.equal(desktopDownload("/claude/krate-mac.mcpb"), "https://hub.krate.tech/claude/krate-mac.mcpb");
assert.equal(desktopDownload("/claude/krate-windows.mcpb"), "https://hub.krate.tech/claude/krate-windows.mcpb");
for (const other of ["/claude/", "/claude/krate-linux.mcpb", "/krate-mac.mcpb", "/claude/krate-mac.mcpb/x"]) {
  assert.equal(desktopDownload(other), null, other);
}
const noAssets = { ASSETS: { fetch: () => { throw new Error("a download address never reads an asset"); } } };
const r = await site.fetch(new Request("https://krate.tech/claude/krate-windows.mcpb"), noAssets);
assert.equal(r.status, 302);
assert.equal(r.headers.get("location"), "https://hub.krate.tech/claude/krate-windows.mcpb");

// A page that was taken down sends its readers to the one that answers the
// same question today, and never to another page that moved.
for (const [from, to] of [
  ["/progress/", "/docs/roadmap.html"], ["/progress", "/docs/roadmap.html"], ["/progress.html", "/docs/roadmap.html"],
  ["/docs/phase2/threat-model-v0-2.html", "/docs/threat-model.html"],
  ["/docs/phase2/exit-evidence.html", "/docs/architecture.html"], ["/docs/phases/phase-6.html", "/docs/architecture.html"],
  ["/docs/vision.html", "/docs/"], ["/docs/try-krate-notes.html", "/docs/quickstart.html"],
]) {
  const r = await site.fetch(new Request("https://krate.tech" + from), noAssets);
  assert.equal(r.status, 301, from);
  assert.equal(r.headers.get("location"), to, from);
  assert.equal(movedTo(to), null, `${to} is a live page`);
}
for (const live of ["/", "/docs/", "/docs/architecture.html", "/docs/threat-model.html", "/docs/roadmap.html", "/reports/",
  "/docs/blog/0003-why-sharing-a-desktop-app-is-still-hard.html", "/docs/phase9/x.html", "/constructor"]) {
  assert.equal(movedTo(live), null, live);
}
// Every docs page a redirect points at is in the book's menu.
const menu = readFileSync(new URL("../../docs/book/src/SUMMARY.md", import.meta.url), "utf8");
for (const page of ["architecture", "threat-model", "roadmap", "quickstart"]) assert.match(menu, new RegExp(`\\(${page}\\.md\\)`));

// The page itself is still an asset.
let asked = null;
const page = await site.fetch(new Request("https://krate.tech/claude/"), {
  ASSETS: { fetch: (req) => { asked = new URL(req.url).pathname; return new Response("<h1>page</h1>", { status: 200 }); } },
});
assert.equal(page.status, 200);
assert.equal(asked, "/claude/");
// The invite-only page (invite.js): a real invite opens it, again and again;
// no invite, a made-up one, another secret's or a revoked one answer exactly
// like an address that does not exist.
{
  const secret = "test-secret-that-is-long-enough-0123456789";
  const page = '<link href="/kit/site.css"><h1>Build Krate with me.</h1><script src="/kit/site.js"></script>';
  const sealed = await seal(secret, page);
  const missing = new Response("not found", { status: 404 });
  const env = { COFOUNDERS_SECRET: secret, INVITES_REVOKED: "gone",
    ASSETS: { fetch: (req) => {
      const path = new URL(req.url).pathname;
      if (path === "/") return new Response('<link href="/kit/site.c6ee1c61410e.css"><script src="/kit/site.209999d88992.js">', { status: 200 });
      assert.equal(path, "/__not-a-page__/");
      return missing;
    } } };
  const open = async (path, e = env) => {
    const url = new URL("https://krate.tech" + path);
    return invitePage(new Request(url), e, url, sealed);
  };
  const maya = await inviteFor(secret, "maya");
  assert.match(maya, /^maya\.[A-Za-z0-9_-]{22}$/);
  for (let i = 0; i < 3; i++) {
    const r = await open(`/cofounders/?i=${maya}`);
    assert.equal(r.status, 200, "an invite opens the page every time");
    assert.equal(await r.text(), '<link href="/kit/site.c6ee1c61410e.css"><h1>Build Krate with me.</h1><script src="/kit/site.209999d88992.js"></script>', "the live kit names");
    assert.equal(r.headers.get("cache-control"), "private, no-store");
    assert.match(r.headers.get("x-robots-tag"), /noindex/);
    assert.equal(r.headers.get("referrer-policy"), "no-referrer");
  }
  assert.equal((await open(`/cofounders?i=${maya}`)).status, 200, "without the slash too");
  const other = await inviteFor("a-different-secret-also-long-enough-0123", "maya");
  const sig = maya.split(".")[1];
  for (const bad of ["/cofounders/", "/cofounders/?i=", "/cofounders/?i=maya", `/cofounders/?i=ravi.${sig}`,
    `/cofounders/?i=${other}`, `/cofounders/?i=${maya.slice(0, -1)}x`, `/cofounders/?i=${await inviteFor(secret, "gone")}`]) {
    assert.equal(await open(bad), missing, bad);
  }
  assert.equal(await open(`/cofounders/?i=${maya}`, { ...env, COFOUNDERS_SECRET: undefined }), missing, "no secret, no page");
  assert.equal(await checkInvite(secret, maya, "x, maya"), null, "a revoked name");
  // The Worker routes both addresses here.
  const viaWorker = await site.fetch(new Request(`https://krate.tech/cofounders/?i=${maya}`), env);
  assert.equal(viaWorker.status, 404, "the committed page is sealed with the real secret, not the test one");
}

// An app's gallery page carries its own link card (IC-1015): the name, a
// line, its best picture at its real size. A chat's previewer runs no
// script, so the page's own drawing never reaches it.
{
  const id = "a".repeat(64);
  const shot = (n, w, h, kind) => ({ url: `https://hub.krate.tech/shot/${id}/${n}`, w, h, kind });
  const rec = (shots, over = {}) => ({ id, icon: `https://hub.krate.tech/player/krate-document-icon.png`, icon_own: false,
    shots, meta: { name: "Krate Nova", description: "Dodge and shoot through a field of stars.", ...over } });
  const tagOf = (tags, prop) => (tags.find((t) => t.includes(`"${prop}"`)) || "").replace(/.*content="([^"]*)".*/, "$1") || null;

  let card = appCardTags(id, rec([shot(0, 1206, 2622, "phone"), shot(1, 2560, 1600, "desktop")]));
  assert.equal(tagOf(card.tags, "og:image"), `https://hub.krate.tech/shot/${id}/1`, "a computer's picture first");
  assert.equal(tagOf(card.tags, "og:image:width"), "2560");
  assert.equal(tagOf(card.tags, "og:image:height"), "1600");
  assert.equal(tagOf(card.tags, "twitter:card"), "summary_large_image");
  assert.equal(tagOf(card.tags, "og:title"), "Krate Nova");
  assert.equal(tagOf(card.tags, "og:url"), `https://krate.tech/cloud/app/?id=${id}`);
  assert.equal(card.title, "Krate Nova | Krate gallery");

  card = appCardTags(id, rec([shot(0, 1206, 2622, "phone")]));
  assert.equal(tagOf(card.tags, "og:image"), `https://hub.krate.tech/shot/${id}/0`);
  assert.equal(tagOf(card.tags, "twitter:card"), "summary", "a phone's picture as a thumbnail, not a strip");

  card = appCardTags(id, rec([], { description: "make me a weather app" }));
  assert.equal(tagOf(card.tags, "og:image"), "https://hub.krate.tech/player/krate-card.png", "no picture: Krate's card");
  assert.equal(tagOf(card.tags, "og:image:width"), "1200");
  assert.ok(!card.description.includes("make me"), "the request that made it describes nothing");
  card = appCardTags(id, rec([{ url: "https://evil.example/x.png", kind: "desktop" }], { name: '"><script>' }));
  assert.equal(tagOf(card.tags, "og:image"), "https://hub.krate.tech/player/krate-card.png", "only the hub's own pictures");
  assert.ok(card.tags.every((t) => !t.includes("<script>")), "the name is escaped");
  assert.equal(appCardTags(id, rec([], { name: "" })), null, "no name, no card");

  // The page itself: the card written into its head; the page as it was
  // when the hub is away or the address names no app.
  const html = '<head><title>App | Krate gallery</title>\n<meta name="description" content="What this app does." />\n</head><body>page</body>';
  const env = { ASSETS: { fetch: () => new Response(html, { status: 200, headers: { "content-type": "text/html" } }) } };
  const hub = (body, status = 200) => async (u) => { assert.equal(u, `https://hub.krate.tech/meta/${id}`); return new Response(JSON.stringify(body), { status }); };
  const open = (q, f) => { const url = new URL(`https://krate.tech/cloud/app/${q}`); return appPage(new Request(url), env, url, f); };
  const written = await (await open(`?id=${id}`, hub(rec([shot(1, 2560, 1600, "desktop")])))).text();
  assert.match(written, /<title>Krate Nova \| Krate gallery<\/title>/);
  assert.match(written, /<meta name="description" content="Dodge and shoot through a field of stars." \/>/);
  assert.ok(written.includes(`<meta property="og:image" content="https://hub.krate.tech/shot/${id}/1">\n<meta property="og:image:width" content="2560">`));
  assert.ok(written.indexOf("og:title") < written.indexOf("</head>"));
  assert.equal(await (await open(`?id=${id}`, hub({}, 404))).text(), html, "an app the hub does not know: the page as it is");
  assert.equal(await (await open(`?id=${id}`, async () => { throw new Error("offline"); })).text(), html, "the hub away: the page as it is");
  assert.equal(await (await open("?id=nothex", () => { throw new Error("never asked"); })).text(), html, "no app named: the hub is not asked");
}
console.log("site-test: ok");
