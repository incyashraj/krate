/* 3D in a browser tab (krate:gfx/scene3d): the worker's half in hosts.js
 * and the pacing in scene3d.js. The scene's rules are the desktop's Rust
 * (crates/scene3d-frame, tested there and in crates/adapter-web); the page's
 * WebGPU half is proved in a real browser by
 * crates/adapter-web/player/scene3d-proof.mjs.
 *
 *   node --test cloud/worker/test/player-scene3d.test.mjs
 *
 * Pins that a tab without WebGPU refuses at bind in words the person also
 * hears, that the thousands-a-frame calls cross into the Player module with
 * numbers only, that present paints the window before handing the frame
 * over, and that the worker never runs more than one frame ahead.
 */
import { test } from "node:test";
import assert from "node:assert";
import { buildImports } from "../../../crates/adapter-web/player/web/hosts.js";
import { workerScenes, makeSceneMemory } from "../../../crates/adapter-web/player/web/scene3d.js";

/// The imports with a stand-in Player module that records each call.
const worker = ({ gpu = true, why = "no WebGPU here", known = [1n] } = {}) => {
  const calls = [];
  const memory = new ArrayBuffer(1 << 16);
  const posted = [];
  const refused = [];
  const order = [];
  const ui = new Proxy({}, {
    get(_, name) {
      if (name === "s_bind") return (w, g) => { calls.push([name, w, g]); return JSON.stringify({ ok: "1" }); };
      if (name === "s_scratch") return (len) => { calls.push([name, len]); return 64; };
      if (name === "s_place_scratch" || name === "s_triangles_scratch") {
        return (scene, ...nums) => { calls.push([name, scene, ...nums]); return known.includes(scene); };
      }
      if (name === "s_frame") return () => new Float32Array(72);
      if (name === "s_vertices") return () => [64, 12];
      return (...a) => { calls.push([name, ...a]); return undefined; };
    },
  });
  const imports = buildImports({
    meta: { refusals: {}, imports: [] },
    grants: { allows: () => false },
    ui, kv: {}, ring: { take: () => undefined }, bridge: {},
    memory: () => memory,
    present: () => order.push("window"),
    notice() {},
    scenes: {
      gpu, why,
      refused: (words) => refused.push(words),
      frame: (msg, transfer) => { order.push("scene"); posted.push({ msg, transfer }); },
      texture() {},
    },
  });
  return { scene: imports["krate:gfx/scene3d"], calls, memory, posted, refused, order };
};

test("without WebGPU, bind refuses in words and the person hears them", () => {
  const w = worker({ gpu: false, why: "This browser has no WebGPU, which 3D in a tab needs." });
  assert.throws(() => w.scene.bind(1n, 2n), (e) => e.payload.tag === "unsupported" && /WebGPU/.test(e.payload.val));
  assert.deepEqual(w.refused, ["This browser has no WebGPU, which 3D in a tab needs."]);
  assert.equal(w.calls.length, 0, "the Player module was never asked");
});

test("place and triangles write their vertices into the module and cross with numbers", () => {
  const w = worker();
  const mesh = new Float32Array([1, 2, 3, 4, 5, 6, 7, 8, 9]);
  w.scene.place(1n, mesh, new Float32Array([10, 11, 12]), new Float32Array([0, 90, 0]), 2, { r: 1, g: 0.5, b: 0.25, a: 1 });
  assert.deepEqual([...new Float32Array(w.memory, 64, 9)], [...mesh], "the vertices are in the module's memory");
  assert.deepEqual(w.calls[0], ["s_scratch", 9]);
  assert.deepEqual(w.calls[1], ["s_place_scratch", 1n, 10, 11, 12, 0, 90, 0, 2, 1, 0.5, 0.25, 1]);
  w.scene.triangles(1n, mesh, { r: 0, g: 1, b: 0, a: 1 });
  assert.deepEqual(w.calls[3], ["s_triangles_scratch", 1n, 0, 1, 0, 1]);
  // A scene the module does not know is the desktop's invalid-target.
  assert.throws(() => w.scene.place(7n, mesh, new Float32Array(3), new Float32Array(3), 1, { r: 1, g: 1, b: 1, a: 1 }),
    (e) => e.payload.tag === "invalid-target");
  // A malformed transform takes the checked path, which refuses in words.
  w.scene.place(1n, mesh, new Float32Array(2), new Float32Array(3), 1, { r: 1, g: 1, b: 1, a: 1 });
  assert.equal(w.calls.at(-1)[0], "s_place");
});

test("present paints the window first, then hands over one copy of the vertices", () => {
  const w = worker();
  new Uint8Array(w.memory, 64, 12).set([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  w.scene.present(1n);
  assert.deepEqual(w.order, ["window", "scene"], "the hole and the HUD land with the scene");
  const { msg, transfer } = w.posted[0];
  assert.equal(msg.scene, "1");
  assert.deepEqual([...new Uint8Array(msg.verts)], [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  assert.notEqual(msg.verts, w.memory, "a copy, not the module's memory");
  assert.ok(transfer.includes(msg.verts), "transferred, not cloned again");
});

test("the worker is never more than one frame ahead of the page", () => {
  const memory = makeSceneMemory();
  const done = new Int32Array(memory);
  const posted = [];
  const scenes = workerScenes({ memory, post: (m) => posted.push(m.seq) });
  let t = performance.now();
  scenes.frame({ scene: "1" }, []);
  assert.ok(performance.now() - t < 50, "the first frame waits for nothing");
  // The page has drawn nothing: the second frame waits, and gives up after
  // 250 ms so a hidden tab cannot stop the app for good.
  t = performance.now();
  scenes.frame({ scene: "1" }, []);
  const waited = performance.now() - t;
  assert.ok(waited >= 200 && waited < 1000, `waited ${waited} ms`);
  // Once the page has drawn frame 2, frame 3 goes at once.
  Atomics.store(done, 0, 2);
  t = performance.now();
  scenes.frame({ scene: "1" }, []);
  assert.ok(performance.now() - t < 50);
  assert.deepEqual(posted, [1, 2, 3]);
});
