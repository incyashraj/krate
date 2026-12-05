/* An app's own GPU device in a browser tab (krate:gpu): the worker's half in
 * crates/adapter-web/player/web/gpu.js. The page's WebGPU half is proved in
 * real browsers by crates/adapter-web/player/gpu-proof.mjs.
 *
 *   node --test cloud/worker/test/player-gpu.test.mjs
 *
 * Pins what the worker answers itself, in the desktop's words
 * (crates/runtime/src/gpu_host.rs): a handle never given out, or of the
 * wrong kind, or of a destroyed device; a buffer past the device's limit;
 * what WebGPU has no equivalent for. And that the page sees the commands in
 * the order the app made them, flushed at a submit.
 */
import { test } from "node:test";
import assert from "node:assert";
import { workerGpu, limitName, limitCamel, makeGpuMemory, MAP_RING } from "../../../crates/adapter-web/player/web/gpu.js";

class Fail extends Error {
  constructor(payload) { super(payload.tag); this.payload = payload; }
}

const gpu = ({ facts = { ok: true, preferredFormat: "bgra8unorm" }, memory = makeGpuMemory() } = {}) => {
  const posted = [];
  const asked = [];
  const holes = [];
  const impl = workerGpu({
    facts,
    memory,
    post: (m) => posted.push(...m.cmds),
    bridge: {
      call(op, { op: q, args }) {
        asked.push(q);
        if (q === "requestDevice") return { json: { ok: { maxBufferSize: 1 << 20 } } };
        return { json: { ok: null } };
      },
    },
    scale: 2,
    fail: (p) => new Fail(p),
    rect: (w, g) => (g === 2n ? [0, 0, 320, 200] : null),
    hole: (w, g, on) => holes.push([g, on]),
  });
  return { impl, posted, asked, holes, memory };
};
const device = (g) => {
  const a = g.impl.requestAdapter({ powerPreference: "high-performance", forceFallbackAdapter: false });
  return g.impl.requestDevice(a, { requiredFeatures: [], requiredLimits: [] });
};
const tag = (tagName) => (e) => e.payload && e.payload.tag === tagName;

test("no WebGPU: the adapter is refused in words", () => {
  const g = gpu({ facts: { ok: false, why: "This browser has no WebGPU." } });
  assert.throws(() => g.impl.requestAdapter({ powerPreference: "none" }), (e) => e.payload.tag === "unsupported" && /no WebGPU/.test(e.payload.val));
});

test("a handle never given out, or of another kind, is refused at the call", () => {
  const g = gpu();
  const d = device(g);
  assert.throws(() => g.impl.createTextureView(0xdeadn, {}), (e) => e.payload.tag === "invalid-handle" && e.payload.val === "57005 is not a live texture");
  const b = g.impl.createBuffer(d, { size: 16n, usage: { uniform: true }, mappedAtCreation: false });
  assert.throws(() => g.impl.createTextureView(b, {}), tag("invalid-handle"));
  assert.throws(() => g.impl.submit(d, [b]), tag("invalid-handle"), "a buffer is not a command buffer");
});

test("a buffer larger than the device allows is refused at the call", () => {
  const g = gpu();
  const d = device(g);
  assert.throws(() => g.impl.createBuffer(d, { size: 1n << 50n, usage: { storage: true }, mappedAtCreation: false }), tag("validation"));
  g.impl.createBuffer(d, { size: 1024n, usage: { storage: true }, mappedAtCreation: false });
});

test("a destroyed device answers lost from then on, and a new one works", () => {
  const g = gpu();
  const d = device(g);
  g.impl.destroyDevice(d);
  assert.throws(() => g.impl.createBuffer(d, { size: 16n, usage: { uniform: true }, mappedAtCreation: false }), tag("lost"));
  const fresh = device(g);
  g.impl.createBuffer(fresh, { size: 16n, usage: { uniform: true }, mappedAtCreation: false });
});

test("what WebGPU has no equivalent for is refused unsupported", () => {
  const g = gpu();
  const d = device(g);
  assert.throws(() => g.impl.createPipelineLayout(d, { bindGroupLayouts: [], immediateSize: 16 }), tag("unsupported"));
  const e = g.impl.createCommandEncoder(d);
  assert.throws(() => g.impl.encodeRenderPass(e, { colorAttachments: [] }, [{ tag: "set-immediates", val: { offset: 0, data: new Uint8Array(4) } }]), tag("unsupported"));
});

test("commands reach the page in order, flushed at a submit", () => {
  const g = gpu();
  const d = device(g);
  const b = g.impl.createBuffer(d, { size: 16n, usage: { copyDst: true }, mappedAtCreation: false });
  g.impl.writeBuffer(d, b, 0n, new Uint8Array([1, 2, 3, 4]));
  const e = g.impl.createCommandEncoder(d);
  const before = g.posted.length;
  const cb = g.impl.finishEncoder(e);
  assert.equal(g.posted.length, before, "nothing posted until a flush");
  assert.equal(g.impl.submit(d, [cb]), 1n);
  assert.deepEqual(g.posted.map((c) => c[0]).slice(-5), ["createBuffer", "writeBuffer", "createEncoder", "finish", "submit"]);
  assert.throws(() => g.impl.submit(d, [cb]), tag("invalid-handle"), "a command buffer is submitted once");
});

test("a surface is a hole in its canvas, sized at the tab's density", () => {
  const g = gpu();
  assert.throws(() => g.impl.createSurface(1n, 9n), tag("invalid-handle"), "not a canvas");
  const s = g.impl.createSurface(1n, 2n);
  assert.deepEqual(g.holes, [[2n, true]]);
  assert.deepEqual(g.impl.surfacePixelSize(s), [640, 400]);
  assert.throws(() => g.impl.currentTexture(s), tag("not-configured"));
  g.impl.release(s);
  assert.deepEqual(g.holes.at(-1), [2n, false]);
});

test("limit names are WebGPU's, spelled as krate:gpu spells them", () => {
  for (const [camel, name] of [["maxTextureDimension2D", "max-texture-dimension-2d"], ["maxComputeWorkgroupSizeX", "max-compute-workgroup-size-x"],
    ["minUniformBufferOffsetAlignment", "min-uniform-buffer-offset-alignment"], ["maxBindGroupsPlusVertexBuffers", "max-bind-groups-plus-vertex-buffers"]]) {
    assert.equal(limitName(camel), name);
    assert.equal(limitCamel(name), camel);
  }
});

test("a begun map is polled from shared memory, with no round trip until it is done", () => {
  const g = gpu();
  const d = device(g);
  const b = g.impl.createBuffer(d, { size: 48n, usage: { mapRead: true, copyDst: true }, mappedAtCreation: false });
  g.impl.beginMapBuffer(b, "read", 0n, 48n);
  const asked = g.asked.length;
  assert.equal(g.impl.mapBufferReady(b, false), false);
  assert.equal(g.impl.mapBufferReady(b, false), false);
  assert.equal(g.asked.length, asked, "polling asked the page nothing");
  assert.ok(g.posted.some((c) => c[0] === "beginMap"), "the map was sent before the first poll");
  // The page finishes it: the handle on the ring, as pageGpu writes it.
  const cells = new Int32Array(g.memory);
  const n = Atomics.load(cells, 1);
  cells[2 + 2 * (n % MAP_RING)] = Number(b & 0xffffffffn);
  cells[3 + 2 * (n % MAP_RING)] = Number(b >> 32n);
  Atomics.store(cells, 1, n + 1);
  assert.equal(g.impl.mapBufferReady(b, false), true);
  assert.equal(g.asked.length, asked, "and hearing it was done asked nothing either");
});
