// A gallery app's page finds an app the gallery's shelves left out (K-1469).
//
// docs/cloud/app/index.html looked its app up in the hub's /apps, which
// answers shelves of at most 12 apps each, so a listed app on none of them
// read "That app is not in the gallery". This runs the page's SHIPPED script
// with a stand-in hub whose /apps lacks the app and checks:
//
//   - the page falls back to the app's own record (/meta/<id>) and draws it;
//   - an app its maker unlisted still reads "not in the gallery";
//   - an app on a shelf draws as before.
//
//   node docs/landing/studio/app-page-record-test.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import vm from "node:vm";

const html = readFileSync("docs/cloud/app/index.html", "utf8");
const from = html.indexOf('    const HUB = "https://hub.krate.tech";');
assert.ok(from > 0, "the page's script is found");
const script = html.slice(from, html.indexOf("</script>", from));

const ID = "8091a2066ac2d9d5741f33eccf4bffc9f92fc9cc57cecf76691e3435fffefb3e";
const row = (extra = {}) => ({
  id: ID,
  url: "https://hub.krate.tech/a/v3e49e60c37f",
  shot: `https://hub.krate.tech/shot/${ID}`,
  icon: `https://hub.krate.tech/icon/${ID}`,
  meta: { name: "Rate card", author: "someone", size: 85210, published: "2026-12-01T00:00:00Z", capabilities: [], ...extra },
});

// A stand-in element that takes any call and keeps what it was given.
function el() {
  const node = {
    innerHTML: "", textContent: "", style: {}, dataset: {}, children: [],
    classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
    setAttribute() {}, getAttribute: () => null, addEventListener() {}, appendChild(c) { return c; },
    querySelector: () => el(), querySelectorAll: () => [], showModal() {}, close() {}, remove() {},
  };
  return node;
}

async function open({ apps, record }) {
  const root = el();
  const ids = { app: root };
  const fetches = [];
  const reply = (body, ok = true) => ({ ok, status: ok ? 200 : 404, json: async () => body, text: async () => JSON.stringify(body), arrayBuffer: async () => new ArrayBuffer(0) });
  const ctx = {
    console, URLSearchParams, RegExp, Date, Math, JSON, Promise, encodeURIComponent, setTimeout, Array, Object, String, Number,
    location: { search: `?id=${ID}`, href: `https://krate.tech/cloud/app/?id=${ID}` },
    navigator: { userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", clipboard: { writeText() {} } },
    document: { getElementById: (id) => (ids[id] ||= el()), createElement: () => el(), body: el(), title: "" },
    fetch: async (url) => {
      fetches.push(String(url));
      if (String(url).endsWith("/apps")) return reply({ apps });
      if (String(url).includes("/meta/")) return record ? reply(record) : reply(null, false);
      return reply({});
    },
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  try { vm.runInContext(script, ctx); } catch (e) { /* the drawing after the lookup may need more DOM than this stand-in has */ }
  for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0));
  return { root, fetches };
}

{
  const page = await open({ apps: [], record: row() });
  assert.doesNotMatch(page.root.innerHTML, /not in the gallery/, "an app on no shelf is not called missing");
  assert.match(page.root.innerHTML, /<h1>Rate card<\/h1>/, "it is drawn from its own record");
  assert.match(page.root.innerHTML, /\/run\/8091a206/, "with its Open it here link");
}
{
  const page = await open({ apps: [], record: row({ unlisted: true }) });
  assert.match(page.root.innerHTML, /That app is not in the gallery/, "an unlisted app stays out of the gallery");
}
{
  const page = await open({ apps: [], record: null });
  assert.match(page.root.innerHTML, /That app is not in the gallery/, "an app the hub does not know reads missing");
}
{
  const page = await open({ apps: [row()], record: row() });
  assert.match(page.root.innerHTML, /<h1>Rate card<\/h1>/, "an app on a shelf draws as before");
}
console.log("ok  a gallery app's page finds an app no shelf carries (K-1469)");
