// /make's free-app wall offers ways on that work from that page (K-1251).
//
// The hub's 402 words end "-- or add your own API key in Settings and keep
// going here", which is Studio's way on; /make has no Settings, so the page
// sent people looking for a screen that is not there. This runs the page's
// own wallWords() on the hub's two messages (copied from caseOpen in
// cloud/worker/src/index.js) and checks the wall offers Claude and Studio.
//
//   node docs/landing/studio/make-wall-test.mjs
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const make = readFileSync("docs/landing/make/make.js", "utf8");

const said = [
  "The free change is used. Krate Studio on your own machine is free and unlimited with your own AI, and this session is waiting there -- or add your own API key in Settings and keep going here.",
  "The free app is used. Krate Studio on your own machine is free and unlimited with your own AI, and this session is waiting there -- or add your own API key in Settings and keep going here.",
];

const at = make.indexOf("function wallWords(");
assert.ok(at > 0, "make.js has wallWords");
const fn = make.slice(at, make.indexOf("\n}\n", at) + 3);
const ctx = vm.createContext({});
vm.runInContext(fn, ctx);
for (const words of said) {
  const shown = ctx.wallWords(words);
  assert.doesNotMatch(shown, /Settings|API key/, `the wall does not send people to a Settings this page lacks: ${shown}`);
  assert.match(shown, /Krate Studio on your own machine is free/, "the rest of the hub's words stay");
  assert.ok(shown.endsWith("waiting there."), shown);
}
assert.equal(ctx.wallWords(""), "");
assert.equal(ctx.wallWords("Something else."), "Something else.");

const from = make.indexOf("function hitTheWall(");
const wall = make.slice(from, make.indexOf("\n}\n", from));
assert.match(wall, /id="goClaude"/, "the wall offers Claude, which works on a phone");
assert.match(wall, /#goClaude"\)\.onclick = \(\) => \{ location\.href = CLAUDE_CONNECTOR_URL; \}/);
assert.match(wall, /id="goStudio"/, "and Studio");
assert.match(wall, /escapeHtml\(words\)/, "and shows the cleaned words, not the hub's");
console.log("ok  /make's wall offers the ways on that work from it");
