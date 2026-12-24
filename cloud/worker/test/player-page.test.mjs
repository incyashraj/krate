/**
 * The Player's page (crates/adapter-web/player/web/run.html): no id twice.
 *
 * player.js finds everything by id, and the first one wins. The question an
 * ad's visitor is asked once took the id "askTitle" and the class "ask" the
 * app's own dialogs already had, so every message, yes or no and device list
 * an app showed in a tab had no title, and its words at the bottom of the
 * page.
 */
import { test } from "node:test";
import assert from "node:assert";
import { readFileSync } from "node:fs";

const web = new URL("../../../crates/adapter-web/player/web/", import.meta.url);
const page = readFileSync(new URL("run.html", web), "utf8");

test("no id is on the page twice", () => {
  const ids = Array.from(page.matchAll(/\bid="([^"]+)"/g), (m) => m[1]);
  assert.ok(ids.length > 50, "the page's ids were read");
  assert.deepStrictEqual(ids.filter((id, at) => ids.indexOf(id) !== at), []);
});

test("a dialog's words are not styled as the bar that floats over the page", () => {
  const words = /class="([^"]+)" id="askBody"/.exec(page)[1].split(" ");
  assert.ok(words.includes("lede"));
  assert.ok(!words.includes("ask"), words.join(" "));
});
