/* Words typed through an input method in a browser tab (IC-1020): the page's
 * hidden field (ring.js) and the app's half of krate:ui/composition
 * (hosts.js), without a browser.
 *
 *   node --test cloud/worker/test/player-composition.test.mjs
 *
 * What a real Japanese keyboard sends a real browser is checked by hand; this
 * pins what the Player makes of it.
 */
import { test } from "node:test";
import assert from "node:assert";
import { hiddenField } from "../../../crates/adapter-web/player/web/ring.js";
import { buildImports } from "../../../crates/adapter-web/player/web/hosts.js";

/// A field as the page's textarea, and all the app would hear from it.
const page = () => {
  const heard = [];
  const field = {
    value: "", selectionStart: 0, selectionEnd: 0,
    setSelectionRange(a, b) { this.selectionStart = a; this.selectionEnd = b; },
  };
  const hidden = hiddenField(field, {
    typed: (text) => { if (text) heard.push(text); },
    press: (name) => heard.push(`<${name}>`),
    word: (text, start, end) => heard.push({ word: text, start, end }),
    under: (count) => heard.push({ under: count }),
  });
  // The field's text after the browser changed it, caret at the end.
  const set = (text, inputType = "insertText") => {
    field.value = ` ${text}`;
    field.setSelectionRange(field.value.length, field.value.length);
    hidden.sync({ inputType });
  };
  return { field, hidden, set, take: () => heard.splice(0) };
};

test("plain typing, a deletion and a suggestion reach the app as before", () => {
  const p = page();
  p.set("H"); p.set("He"); p.set("Hel"); p.set("Hello ");
  assert.deepStrictEqual(p.take(), ["H", "e", "l", "lo "]);
  p.set("Hello", "deleteContentBackward");
  assert.deepStrictEqual(p.take(), ["<Backspace>"]);
  p.field.value = "";
  p.hidden.sync({ inputType: "deleteContentBackward" });
  assert.strictEqual(p.take().length, 6, "the front of the field deletes one of the app's own");
});

test("a word composed into a text field is written as it grows, and underlined", () => {
  const p = page();
  p.set("a");
  p.take();
  p.hidden.start({ data: "" });
  p.set("aに"); p.set("aにほ");
  assert.deepStrictEqual(p.take(), ["に", { under: 1 }, "ほ", { under: 2 }]);
  p.set("a日本");
  assert.deepStrictEqual(p.take(), ["<Backspace>", "<Backspace>", "日本", { under: 2 }]);
  p.hidden.end({ data: "日本" });
  assert.deepStrictEqual(p.take(), [{ under: 0 }]);
});

test("an app that draws the word gets it aside, and the text once it is chosen", () => {
  const p = page();
  p.set("a");
  p.take();
  p.hidden.draws(true);
  p.hidden.start({ data: "" });
  p.set("aにほ");
  assert.deepStrictEqual(p.take(), [{ word: "にほ", start: 2, end: 2 }]);
  p.field.value = " a日本";
  p.field.setSelectionRange(2, 4);
  p.hidden.sync({});
  assert.deepStrictEqual(p.take(), [{ word: "日本", start: 0, end: 2 }]);
  p.hidden.end({ data: "日本" });
  assert.deepStrictEqual(p.take(), [{ word: "", start: 0, end: 0 }, "日本"]);
  // The browser's own input event after the end changes nothing more.
  p.hidden.sync({ inputType: "insertCompositionText" });
  assert.deepStrictEqual(p.take(), []);
});

test("a word taken back to be worked on again is changed where it is", () => {
  // Android's keyboard puts a typed word back under composition.
  const p = page();
  p.hidden.draws(true);
  p.set("cat");
  p.take();
  p.hidden.start({ data: "cat" });
  p.set("cart");
  assert.deepStrictEqual(p.take(), ["<Backspace>", "rt", { under: 4 }]);
});

test("a word the app took is not typed a second time", () => {
  const p = page();
  p.hidden.draws(true);
  p.hidden.start({ data: "" });
  p.set("にほ");
  p.take();
  p.hidden.forget();
  p.hidden.end({ data: "にほ" });
  assert.deepStrictEqual(p.take(), []);
});

/// The app's half: what `composing` and `wait` answer as the page's records
/// come in.
const app = () => {
  const ring = [];
  const posted = [];
  const typed = [];
  const imports = buildImports({
    meta: { refusals: {}, imports: [] },
    grants: { allows: () => true },
    bridge: { call: () => ({ json: { ok: null } }) },
    ui: {
      next_event: () => undefined,
      text: (w, text) => typed.push(text),
      window_rect: (x, y, w, h) => [x, y, w, h],
    },
    kv: {}, ring: { take: () => ring.shift() }, output() {}, notice() {}, present() {}, inputAt() {},
    textEntry: (on) => posted.push({ textEntry: on }),
    caretAt: (caret) => posted.push({ caret }),
    wordEnded: () => posted.push("ended"),
  });
  return { ring, posted, typed, word: imports["krate:ui/composition"], entry: imports["krate:ui/text-entry"], events: imports["krate:ui/events"] };
};
const compose = (text, start = text.length, end = start) => ({ type: "compose", window: 1n, text, start, end });

test("the wait ends when the word changes, and the word counts bytes", () => {
  const a = app();
  a.word.setCaret(1n, 10, 20, 1, 16);
  a.word.setCaret(1n, 10, 20, 1, 16);
  assert.deepStrictEqual(a.posted, [{ caret: [10, 20, 1, 16] }], "the same caret is said once");
  a.ring.push(compose("にほ", 1, 2));
  // Without the early return this wait would never end.
  assert.strictEqual(a.events.wait(undefined), undefined);
  assert.deepStrictEqual(a.word.composing(1n), { text: "にほ", start: 3, end: 6 });
  a.ring.push(compose(""));
  assert.strictEqual(a.events.wait(undefined), undefined);
  assert.strictEqual(a.word.composing(1n), undefined);
});

test("finish gives the app the word once, and nothing is typed for it", () => {
  const a = app();
  a.word.setCaret(1n, 0, 0, 1, 16);
  a.ring.push(compose("にほ"));
  assert.strictEqual(a.word.finish(1n), "にほ");
  assert.strictEqual(a.word.finish(1n), "");
  assert.strictEqual(a.word.composing(1n), undefined);
  assert.deepStrictEqual(a.typed, []);
});

test("stopping lets go of a word the app did not take, as on a computer", () => {
  const a = app();
  a.word.setCaret(1n, 0, 0, 1, 16);
  a.ring.push(compose("ほ"));
  a.word.composing(1n);
  a.entry.stop(1n);
  assert.strictEqual(a.word.composing(1n), undefined, "stop leaves no word behind");
  assert.deepStrictEqual(a.typed, []);
  assert.strictEqual(a.posted.filter((p) => p === "ended").length, 1, "the page's field forgets it");
});
