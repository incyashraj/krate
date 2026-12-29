/* An app that asks for the screen it draws on, in a browser tab (K-1579).
 *
 *   node --test cloud/worker/test/player-screen.test.mjs
 *
 * `krate:ui/screen` facts is answered in hosts.js, and the canvases are kept
 * by the Player module. The module has to hear that the app asked, or it
 * takes a phone-sized drawing for a desktop-sized one and shrinks it.
 */
import { test } from "node:test";
import assert from "node:assert";
import { buildImports } from "../../../crates/adapter-web/player/web/hosts.js";

test("asking for the screen tells the Player module, before the app hears its size", () => {
  const heard = [];
  const imports = buildImports({
    meta: { imports: ["krate:ui/screen@0.1.0"], grants: [] },
    ui: { screen_asked: (window) => heard.push(["asked", window]) },
    grants: [],
    kv: new Map(),
    bridge: {},
    args: "",
    screen: (window) => {
      heard.push(["size", window]);
      return { width: 390, height: 844, touch: true, safe: null };
    },
  });
  const screen = imports["krate:ui/screen"] || imports["krate:ui/screen@0.1.0"];
  const facts = screen.facts(7n);
  assert.deepStrictEqual(heard, [["asked", "7"], ["size", "7"]]);
  assert.equal(facts.width, 390);
  assert.equal(facts.widthClass, "compact");
  assert.equal(facts.input, "touch");
});
