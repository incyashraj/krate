// krate.tech's Worker (cloud/site/site.js): the Claude Desktop downloads
// redirect to the hub's stable address (IC-1005), and nothing else does.
//
//   node cloud/site/site-test.mjs
import assert from "node:assert/strict";
import site, { desktopDownload, invitePage } from "./site.js";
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
console.log("site-test: ok");
