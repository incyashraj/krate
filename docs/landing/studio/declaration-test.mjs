// The phone declaration in a tab (IC-1015): docs/landing/studio/bridge.js's
// own publish_declaration and publishWebApp, against a stand-in hub.
//
// - The declaration a build wrote into the bundle (ext/krate/listing/
//   listing.json) comes back for the publish sheet, answers and all.
// - An app with no declaration that plays in hub rooms is prefilled with
//   chat with strangers = yes, and its data lines from what it asks for;
//   the other answers stay blank for the maker.
// - Publish sends what the sheet holds as the x-krate-listing header.
//
//   node docs/landing/studio/declaration-test.mjs
import { readFileSync } from "node:fs";

const src = readFileSync("docs/landing/studio/bridge.js", "utf8");
let bad = 0;
function check(ok, name) {
  if (!ok) bad++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
}
function fn(name) {
  const m = new RegExp(`\\n(async )?function ${name}\\(`).exec(src);
  if (!m) throw new Error(`no function ${name}`);
  return src.slice(m.index, src.indexOf("\n}\n", m.index + 1) + 3);
}
function line(name) {
  const m = new RegExp(`\\nfunction ${name}\\(.*\\n`).exec(src);
  if (!m) throw new Error(`no function ${name}`);
  return m[0];
}
const at = src.indexOf("  async publish_declaration(");
if (at < 0) throw new Error("no command publish_declaration");
const method = src.slice(at, src.indexOf("\n  },\n", at)) + "\n  }";

function world(asks) {
  return new Function(`
    const HUB = "https://hub.test";
    const bridge = { token: "t", jobResult: { asks: ${JSON.stringify(asks)} } };
    function currentWebApp() { return { url: "built://app.krate", name: "app.krate" }; }
    async function fileFetchError(r) { return new Error("fetch " + r.status); }
    ${fn("publishScreen").replace("function publishScreen", "let publishScreenAsked = null;\nfunction publishScreen")}
    ${fn("dataWords")}
    ${line("zipU16")}${line("zipU32")}
    ${fn("zipEntries")}
    ${fn("zipRead")}
    ${fn("zipWrite")}
    ${fn("publishWebApp")}
    const cmds = { ${method} };
    return { cmds, publishWebApp, zipWrite };`)();
}

const listing = { v: 1, category: "games", summary: "Hide from the Keeper with friends", data: ["Uses the microphone for voice chat"], age: { scary: true, adult: false, strangers: true, money: false } };
const sent = [];
let bundle = null;
// The sheet's own file, beside the page, as the tab serves it.
const SCREEN = readFileSync("studio/ui/publish-screen.json", "utf8");
globalThis.fetch = async (url, opts = {}) => {
  if (url === "built://app.krate") return new Response(bundle);
  if (url === "publish-screen.json") return new Response(SCREEN);
  sent.push({ url, headers: opts.headers || {} });
  return new Response(JSON.stringify({ id: "v1", url: "https://hub.test/a/v1", phone: { listed: true, age: "13+" } }));
};

{
  const w = world(["ui.window:create", "net.connect:hub.krate.tech:443", "audio.capture"]);
  bundle = w.zipWrite([
    ["manifest.toml", new TextEncoder().encode("[app]\n")],
    ["ext/krate/listing/listing.json", new TextEncoder().encode(JSON.stringify(listing))],
  ]);
  const got = await w.cmds.publish_declaration({ path: "app.krate" });
  check(got.listing.category === "games" && got.listing.summary === listing.summary, "the build's declaration comes back for the sheet");
  check(got.listing.age.scary === true && got.listing.age.strangers === true && got.listing.age.money === false, "with its four answers");
  check(got.listing.data[0] === "Uses the microphone for voice chat", "and its data lines");
  check(got.source === "app", "said to be the app's own (Krate's AI wrote it)");

  const out = await w.publishWebApp({ path: "app.krate", name: "Hush", listing: got.listing }, "t");
  const pub = sent.find((s) => s.url === "https://hub.test/publish");
  const header = pub && pub.headers["x-krate-listing"];
  check(header && JSON.parse(decodeURIComponent(header)).age.scary === true, "publish sends the sheet's declaration");
  check(out.phone && out.phone.listed === true, "and hands back what the hub said about phones");
}

{
  const w = world(["ui.window:create", "net.connect:hub.krate.tech:443", "store.kv"]);
  bundle = w.zipWrite([["manifest.toml", new TextEncoder().encode("[app]\n")]]);
  const got = await w.cmds.publish_declaration({ path: "app.krate" });
  check(got.listing.v === 1, "a hand-made app gets a declaration of this format");
  check(got.listing.age.strangers === true, "one that plays in hub rooms is prefilled: chat with strangers");
  check(!("scary" in got.listing.age) && !("money" in got.listing.age), "what nothing says stays blank for the maker");
  check(got.listing.data.includes("Sends data over the internet") && got.listing.data.includes("Keeps data on this device"), "data lines come from what it asks for");
  check(!got.listing.data.some((l) => /window/i.test(l)), "a permission that touches no data gives no line");
  check(got.source === "prefilled", "said to be prefilled, so the sheet says who filled it in");
}

{
  // A capability no table knows yet still reads as something, and the
  // screen does not break.
  const w = world(["ui.window:create", "teleport.self", "device.printer:*"]);
  bundle = w.zipWrite([["manifest.toml", new TextEncoder().encode("[app]\n")]]);
  const got = await w.cmds.publish_declaration({ path: "app.krate" });
  check(got.listing.data.includes("Uses teleport.self"), "an unknown capability falls back to its name");
  check(got.listing.data.includes("Prints on your printers"), "printing has its line");
}

if (bad) {
  console.log(`\n${bad} failed`);
  process.exit(1);
}
console.log("\nall passed");
