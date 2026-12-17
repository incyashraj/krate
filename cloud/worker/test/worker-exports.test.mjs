// The Worker's main module may export only what workerd can bind: the
// default handler, classes (Durable Objects) and functions. Anything else --
// a constant, an object -- makes workerd refuse to start the whole hub
// ("Incorrect type for map entry ... not of type 'function or
// ExportedHandler'"), which Node, running these tests, never notices.
// K-1412: a room constant exported from index.js passed every test here and
// would have taken the hub down on deploy.
// Run with: node --experimental-wasm-modules --test test/worker-exports.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import * as hub from "../src/index.js";

test("index.js exports only the handler, classes and functions workerd can bind", () => {
  for (const [name, value] of Object.entries(hub)) {
    if (name === "default") {
      assert.equal(typeof value.fetch, "function", "the default export is the fetch handler");
      continue;
    }
    assert.equal(typeof value, "function", `export ${name} is a ${typeof value}: move it to its own module`);
  }
});

test("every Durable Object the hub is configured with is exported", () => {
  for (const name of ["Room", "Crowd", "Org", "RateGate", "SyncAccount"]) {
    assert.equal(typeof hub[name], "function", `${name} is exported`);
  }
});
