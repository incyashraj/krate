/* A list<u8> a tab's host copies at once is handed over as a view of the
 * app's memory, not a new copy every call (K-1408). jco lifts every list<u8>
 * with `memory.buffer.slice`: a game drawing its whole 1366x748 frame with
 * draw-pixels made 4 MB of garbage a frame, and WebKit held 2 GB of it.
 *
 * Run on the real thing: Bounce's component through the hub's own
 * transpiler (crates/web-transpile), its glue changed by hosts.js
 * liftCopiedListsAsViews as app-worker.js changes it, run to the end with
 * the real hosts.js and the real Player module (player-dist).
 *
 *   scripts/build-hub-validator.sh && scripts/build-web-player.sh
 *   node --experimental-wasm-modules --test cloud/worker/test/player-glue-views.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { createHash } from "node:crypto";
import { inflateRawSync } from "node:zlib";
import { fileURLToPath, pathToFileURL } from "node:url";
import { dirname, join } from "node:path";
import { transpileComponent } from "../src/web-player.js";
import { directory } from "./zip-tools.mjs";
import { buildImports, liftCopiedListsAsViews } from "../../../crates/adapter-web/player/web/hosts.js";

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, "..", "..", "..");
const dist = join(here, "..", "player-dist");
const { default: init, Ui, Grants, Kv } = await import(pathToFileURL(join(dist, "krate_web.js")).href);
const player = await init({ module_or_path: readFileSync(join(dist, "krate_web_bg.wasm")) });

/// The component in a .krate, inflated.
function component(path) {
  const bytes = new Uint8Array(readFileSync(path));
  const e = directory(bytes).find((x) => x.name === "code.wasm");
  const lh = e.local;
  const start = lh + 30 + (bytes[lh + 26] | (bytes[lh + 27] << 8)) + (bytes[lh + 28] | (bytes[lh + 29] << 8));
  const size = (bytes[e.record + 20] | (bytes[e.record + 21] << 8) | (bytes[e.record + 22] << 16) | (bytes[e.record + 23] << 24)) >>> 0;
  const raw = bytes.subarray(start, start + size);
  return e.method === 0 ? raw : new Uint8Array(inflateRawSync(raw));
}

/// What the hub serves a tab for an app: its glue and its core modules.
function pack(path) {
  const { header, bytes } = transpileComponent(component(path));
  assert.equal(header.ok, true, header.problem);
  const files = new Map();
  let at = 4 + new DataView(bytes.buffer).getUint32(0, true);
  for (const f of header.files) {
    files.set(f.name, bytes.subarray(at, at + f.size));
    at += f.size;
  }
  return { glue: new TextDecoder().decode(files.get("app.js")), files };
}

const BOUNCE = pack(join(repo, "evidence", "ported", "bounce.krate"));
const sliced = (glue, fn) => {
  const i = glue.indexOf(`function="${fn}"] [Instruction::CallInterface]`);
  assert.ok(i > 0, `${fn} is in the glue`);
  return /buffer\.slice\(/.test(glue.slice(glue.lastIndexOf("const _trampoline", i), i));
};

/// The host a tab gives an app, as app-worker.js builds it, minus the page.
function host(ui, extra = {}) {
  const windows = [];
  return {
    windows,
    meta: { imports: [], refusals: {} },
    ui,
    grants: new Grants(JSON.stringify(["ui.window:create", "io.stdout", "io.args", "net.connect:wss://echo.example"])),
    kv: new Kv(false),
    ring: { take: () => null },
    bridge: { call: () => ({ json: {} }) },
    args: "quick",
    output() {},
    notice() {},
    inputAt() {},
    present() {},
    fit: (width, height) => ({ width, height }),
    onWindow: (id) => windows.push(id),
    onResized() {},
    onClose() {},
    onTitle() {},
    screen: () => ({ width: 320, height: 240, touch: false, safe: null }),
    // Set, so the 60 fps pacing in present() never waits in a test.
    sleepCell: new Int32Array(new SharedArrayBuffer(4)).fill(1),
    memory: () => player.memory.buffer,
    ...extra,
  };
}

/// Bounce's quick run (600 frames, the paddle playing itself) on `glue`:
/// what it printed, each frame's picture, and the buffer of every rgba
/// draw-pixels was handed.
async function runBounce(glue) {
  const ui = new Ui(1, false);
  let out = "";
  const frames = [];
  const ctx = host(ui, {
    output: (fd, text) => { out += text; },
    present() {
      const id = ctx.windows[0];
      if (!ui.render(id)) return;
      const [pw, ph] = ui.frame_size(id);
      frames.push(createHash("sha256").update(new Uint8Array(player.memory.buffer, ui.frame_ptr(id), pw * ph * 4)).digest("hex"));
    },
  });
  const imports = buildImports(ctx);
  const handed = [];
  const canvas = imports["krate:gfx/canvas2d"];
  const drawPixels = canvas.drawPixels;
  canvas.drawPixels = (c, a, w, h, rgba) => {
    handed.push({ buffer: rgba.buffer, length: rgba.length });
    return drawPixels(c, a, w, h, rgba);
  };
  const dir = mkdtempSync(join(tmpdir(), "k1408-"));
  try {
    writeFileSync(join(dir, "app.mjs"), glue);
    const mod = await import(pathToFileURL(join(dir, "app.mjs")).href);
    const app = await mod.instantiate((name) => WebAssembly.compile(BOUNCE.files.get(name)), imports);
    const code = (app.run || app["krate:app/run"].run)();
    return { code, out, frames, handed };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a frame drawn with draw-pixels reaches the host as a view of the app's memory, not a new copy each call", async () => {
  const { glue, views } = liftCopiedListsAsViews(BOUNCE.glue);
  assert.deepEqual(views, ["krate:gfx/canvas2d#draw-pixels"]);
  const copied = await runBounce(BOUNCE.glue);
  const viewed = await runBounce(glue);

  // The same game, frame for frame.
  assert.equal(copied.code, 0);
  assert.match(copied.out, /frames:600\n[\s\S]*playable:yes/);
  assert.equal(viewed.code, 0);
  assert.equal(viewed.out.replace(/fps-centi:\d+/, ""), copied.out.replace(/fps-centi:\d+/, ""));
  assert.equal(viewed.frames.length, copied.frames.length);
  assert.deepEqual(viewed.frames, copied.frames, "every frame shows the same picture");

  // As jco made it: a new ArrayBuffer for every call.
  assert.equal(copied.handed.length, 600);
  assert.equal(new Set(copied.handed.map((h) => h.buffer)).size, 600);
  // Changed: no buffer is made at all; each call sees the app's own memory.
  assert.equal(viewed.handed.length, 600);
  const buffers = new Set(viewed.handed.map((h) => h.buffer));
  assert.equal(buffers.size, 1, `draw-pixels was handed ${buffers.size} different buffers for 600 calls: a new copy each frame`);
  const [memory] = buffers;
  assert.ok(memory.byteLength >= 65536 && memory.byteLength > viewed.handed[0].length, "the buffer is the app's memory, not a copy of the sprite");
});

test("only the imports whose host copies at once are changed; every other list stays a copy", () => {
  const { glue } = liftCopiedListsAsViews(BOUNCE.glue);
  assert.equal(sliced(BOUNCE.glue, "draw-pixels"), true);
  assert.equal(sliced(glue, "draw-pixels"), false);
  // stdout keeps the copy: TextDecoder streaming is not on the list.
  assert.equal(sliced(glue, "[method]output-stream.write"), true);

  // A file write and a WebSocket send, from the apps that make them.
  for (const [app, fn, name] of [
    ["file-check", "[method]file.write", "krate:fs/files#[method]file.write"],
    ["ws-check", "send", "krate:net/ws#send"],
  ]) {
    const made = pack(join(repo, "evidence", "web-player", `${app}.krate`)).glue;
    const changed = liftCopiedListsAsViews(made);
    assert.ok(changed.views.includes(name), `${app}: ${JSON.stringify(changed.views)}`);
    assert.equal(sliced(made, fn), true);
    assert.equal(sliced(changed.glue, fn), false);
  }
});

test("a trampoline the check cannot vouch for is left exactly as jco made it", () => {
  const start = BOUNCE.glue.lastIndexOf("const _trampoline", BOUNCE.glue.indexOf('function="draw-pixels"] [Instruction::CallInterface]'));
  const name = /const (_trampoline\d+)/.exec(BOUNCE.glue.slice(start))[1];
  const block = BOUNCE.glue.slice(start, BOUNCE.glue.indexOf(`${name}.fnName = `, start) + `${name}.fnName = 'x';`.length);
  assert.deepEqual(liftCopiedListsAsViews(block).views, ["krate:gfx/canvas2d#draw-pixels"], "the real block is changed");
  const kept = (label, text) => {
    assert.notEqual(text, block, `${label}: the edit landed`);
    const out = liftCopiedListsAsViews(text);
    assert.deepEqual(out.views, [], label);
    assert.equal(out.glue, text, label);
  };
  // A host that queues the bytes and transfers their buffer to the page:
  // with a view, that would send the app's own memory away.
  kept("krate:gpu write-buffer", block.replace('iface="krate:gfx/canvas2d@0.1.0", function="draw-pixels"', 'iface="krate:gpu/gpu@0.1.0", function="write-buffer"'));
  // The app's realloc before the host has copied: memory may grow.
  kept("realloc first", block.replace("const started = task.enterSync();", "realloc0(0, 0, 1, 4);\n    const started = task.enterSync();"));
  kept("async", block.replace(`const ${name} = function(`, `const ${name} = async function(`));
  kept("an await before the host", block.replace("const started = task.enterSync();", "await null;\n    const started = task.enterSync();"));
  // The lifted list read again after the host answered.
  kept("read after", block.replace("var variant5 = ret;", "var variant5 = ret; result0.length;"));
});

/// `bytes` in an ArrayBuffer of its own, as a view at an offset; and a way
/// to take that buffer away, as a memory.grow in the app would.
function inMemory(bytes) {
  const buffer = new ArrayBuffer(bytes.length + 64);
  const view = new Uint8Array(buffer, 32, bytes.length);
  view.set(bytes);
  return { view, detach: () => structuredClone(buffer, { transfer: [buffer] }) };
}

test("every host on the list has its own copy of the bytes before it returns", () => {
  const pixels = new Uint8Array(8 * 4 * 4).map((_, i) => (i % 4 === 3 ? 255 : (i * 37) & 0xff));

  // canvas2d.draw-pixels, draw-sprite and canvas-images.keep: the bytes
  // are taken away the moment the host returns, and the window still shows
  // them when it is painted after.
  const ui = new Ui(1, false);
  const ctx = host(ui);
  const imports = buildImports(ctx);
  const win = imports["krate:ui/window"].create("k1408", { width: 8, height: 4 });
  const node = (id, parent, kind) => ({ id, parent, kind, style: { grow: 1, padding: 0 } });
  imports["krate:ui/tree"].setRoot(win, node(1n, undefined, "stack"));
  imports["krate:ui/tree"].upsertNode(win, node(2n, 1n, "canvas"));
  const canvas2d = imports["krate:gfx/canvas2d"];
  const c = canvas2d.bind(win, 2n);
  const shown = () => {
    canvas2d.present(c);
    const id = ctx.windows[0];
    ui.render(id);
    const [pw, ph] = ui.frame_size(id);
    return new Uint8Array(player.memory.buffer, ui.frame_ptr(id), pw * ph * 4).slice();
  };
  canvas2d.clear(c, { r: 0, g: 0, b: 0, a: 1 });
  const want = (() => { const m = inMemory(pixels); canvas2d.drawPixels(c, { x: 0, y: 0, width: 8, height: 4 }, 8, 4, m.view); return shown(); })();
  assert.ok(new Set(want).size > 2, "the picture is drawn");
  const draws = {
    drawPixels: (v) => canvas2d.drawPixels(c, { x: 0, y: 0, width: 8, height: 4 }, 8, 4, v),
    drawSprite: (v) => canvas2d.drawSprite(c, { x: 4, y: 2 }, { width: 8, height: 4 }, 0, 8, 4, v),
    keep: (v) => {
      const kept = imports["krate:gfx/canvas-images"].keep(c, 8, 4, v);
      return () => imports["krate:gfx/canvas-images"].draw(c, kept, { x: 0, y: 0, width: 8, height: 4 });
    },
  };
  for (const [label, draw] of Object.entries(draws)) {
    canvas2d.clear(c, { r: 0, g: 0, b: 0, a: 1 });
    shown();
    const m = inMemory(pixels);
    const later = draw(m.view);
    m.detach();
    assert.equal(m.view.length, 0, `${label}: the bytes are gone`);
    if (typeof later === "function") later();
    assert.deepEqual(shown(), want, `${label} shows the picture after its bytes were taken away`);
  }

  // net/ws.send: the page gets its own buffer, with the bytes as they were.
  const sent = [];
  const wsImports = buildImports(host(new Ui(1, false), {
    bridge: { call: (op, args, transfer) => { if (op === "ws.send") sent.push({ args, transfer }); return { json: op === "ws.open" ? { ok: "1" } : {} }; } },
  }));
  const m = inMemory(pixels);
  wsImports["krate:net/ws"].send(1n, { tag: "binary", val: m.view });
  m.detach();
  assert.equal(sent.length, 1);
  assert.notEqual(sent[0].transfer[0], undefined);
  assert.deepEqual([...sent[0].args.data], [...pixels], "the bytes the page sends are the app's, untouched by the buffer going");

  // fs/files file.write: a chosen file keeps what was written.
  const fsImports = buildImports(host(new Ui(1, false), {
    bridge: { call: (op) => (op === "file.open" ? { json: { ok: { kind: "chosen", size: 0, modified: 0 } }, body: new Uint8Array(0) } : { json: {} }) },
  }));
  const file = fsImports["krate:fs/files"].openChosen(7n, { tag: "read-write" });
  const w = inMemory(pixels);
  assert.equal(file.write(w.view), pixels.length);
  w.detach();
  file.seekSet(0n);
  assert.deepEqual([...file.read(BigInt(pixels.length))], [...pixels], "the file holds what was written after the bytes were taken away");
});
