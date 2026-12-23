// The failure card carries the Details button its words name (K-1547).
//
// Every failure sentence says "Press Details for the compiler output". The
// card (studio/ui/redesign.js failBlock) put a Details button on itself only
// when the build log had lines, so a failure read back after a restart, with
// no log, told the person to press a button that was not there -- and on a
// phone the panel's Details tab is an icon with no word. This runs the
// SHIPPED failBlock against a stand-in card and checks:
//
//   - with log lines, Details opens them (data-fa="log"), as before;
//   - with no log lines and words that name Details, Details is still there,
//     and opens the panel's Details (data-fa="details");
//   - words that name no Details, and no log, add no button;
//   - the card repaints when the log fills in later.
//
//   node docs/landing/studio/fail-card-details-test.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import vm from "node:vm";

const src = readFileSync("studio/ui/redesign.js", "utf8");
const at = src.indexOf("\n    function failBlock() {");
assert.ok(at > 0, "redesign.js has failBlock");
const fn = src.slice(at, src.indexOf("\n    }\n", at) + 7);

function el(text = "") {
  return {
    textContent: text, hidden: false, dataset: {}, children: [], className: "", type: "",
    classList: { contains: () => false },
    set innerHTML(v) { this._html = v; if (v === "") this.children = []; },
    get innerHTML() { return this._html || ""; },
    appendChild(c) { this.children.push(c); return c; },
    addEventListener() {},
  };
}

function card({ why, log = "", raw = "" }) {
  const ids = {
    failTitle: el("That one didn't come together."),
    failWhy: el(why),
    retryBtn: el("Try again"),
    switchAiBtn: el("Use a different AI"),
    reportBtn: el("Report an issue"),
    buildLog: el(log),
    failRaw: el(raw),
  };
  const parts = { ".kr-ffail h5 span": el(), ".kr-ffail p": el(), ".kr-facts2": el() };
  const ctx = {
    $: (id) => ids[id] || null,
    q: (sel) => parts[sel],
    f: {},
    ico: () => "",
    press: () => {},
    document: { createElement: () => el() },
  };
  vm.createContext(ctx);
  vm.runInContext(fn + "\nglobalThis.failBlock = failBlock;", ctx);
  return { ctx, ids, acts: parts[".kr-facts2"] };
}
const details = (acts) => acts.children.filter((b) => /<span>Details<\/span>/.test(b.innerHTML));

const WHY = "The generated code did not compile. Press Details for the compiler output.";

{
  const c = card({ why: WHY, log: "==> writing the code\nerror[E0425]: cannot find value" });
  c.ctx.failBlock();
  const d = details(c.acts);
  assert.equal(d.length, 1, "one Details button with log lines");
  assert.equal(d[0].dataset.fa, "log", "and it opens the log");
}
{
  const c = card({ why: WHY });
  c.ctx.failBlock();
  const d = details(c.acts);
  assert.equal(d.length, 1, "the card whose words say Press Details has a Details button with no log lines");
  assert.equal(d[0].dataset.fa, "details", "and it opens the panel's Details");

  // The log fills in later: the card repaints and Details opens the lines.
  c.ids.buildLog.textContent = "==> checking it builds";
  c.ctx.failBlock();
  const again = details(c.acts);
  assert.equal(again.length, 1, "still one Details button");
  assert.equal(again[0].dataset.fa, "log", "now opening the log");
}
{
  const c = card({ why: "The free app is used." });
  c.ctx.failBlock();
  assert.equal(details(c.acts).length, 0, "no Details button when the words name none and there is no log");
}
{
  const c = card({ why: WHY, raw: "error: could not compile `notes`" });
  c.ctx.failBlock();
  assert.equal(details(c.acts)[0].dataset.fa, "log", "the failure's own lines count as a log");
}
console.log("ok  the failure card carries the Details button its words name (K-1547)");
