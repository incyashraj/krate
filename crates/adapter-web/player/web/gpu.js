// krate:gpu in a tab: an app's own GPU device, on the browser's WebGPU.
//
// krate:gpu is WebGPU's object model (crates/runtime/src/gpu_host.rs keeps
// it over wgpu on a computer), so in a tab it maps almost call for call onto
// the browser's own WebGPU. The calls run on the PAGE, not in the app's
// worker: the worker never returns to its event loop (run() blocks in
// events.wait), and WebGPU needs one -- promises for adapters, devices and
// maps, and a task boundary to put a canvas on screen.
//
// So the worker's half keeps the handles and answers what it can at once:
// every handle the app gets is made here, so a call naming a wrong or dead
// one is refused at the call with the desktop's words ("7 is not a live
// buffer"). Everything else becomes a command, posted to the page in order
// at the next flush (a submit, a present, or anything that needs an
// answer). What must answer -- an adapter, a device, a shader's compile
// messages, a pipeline's validation, a mapped buffer's bytes -- flushes and
// blocks on the bridge (bridge.js) until the page has run every command
// before it and answered.
//
// Differences from a computer, in words an app can read:
//   - most validation errors reach the app later than the call that caused
//     them (the browser reports them asynchronously): they are logged and
//     counted, and a lost device answers `lost` from then on;
//   - immediates (push constants) and the count variants of multi-draw-
//     indirect do not exist in WebGPU: refused `unsupported`.
//
// A surface is a canvas laid under the window's frame, which is transparent
// over the surface's widget (the same hole a 3D scene draws through), and a
// present is paced like one: the worker may be one frame ahead of the page.

const OPEN_IN_KRATE = 'Open the app in Krate on a computer.';

/// What the page knows before the app starts: whether this browser has
/// WebGPU, and the canvas format it prefers.
export async function gpuPageFacts() {
  if (!('gpu' in navigator) || !navigator.gpu) {
    return { ok: false, why: `This browser has no WebGPU. ${OPEN_IN_KRATE}` };
  }
  return { ok: true, preferredFormat: navigator.gpu.getPreferredCanvasFormat() };
}

/// [0]: the newest present the page has shown. [1]: how many maps the page
/// has finished; then a ring of MAP_RING finished maps' handles, two words
/// each (low, high), so the worker hears a map is ready without asking.
export const MAP_RING = 256;
/// The pixels a GPU surface gets for a canvas of css width x height: the
/// screen's density, held under the budget (no budget: none held).
export function surfaceSize(w, h, scale, budget) {
  let k = scale;
  if (budget && w * h * k * k > budget) k = Math.max(Math.min(1, scale), Math.sqrt(budget / (w * h)));
  return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
}

export function makeGpuMemory() {
  return new SharedArrayBuffer(4 * (2 + 2 * MAP_RING));
}

// --------------------------------------------------------------- names

/// WebGPU's limit names as krate:gpu spells them (crates/gpu-names:
/// "max-texture-dimension-2d" for maxTextureDimension2D).
export const limitName = (camel) => camel.replace(/([a-z])([A-Z0-9])/g, '$1-$2').replace(/(\d)D\b/g, '$1d').toLowerCase().replace(/-(\d)-d$/, '-$1d');
export const limitCamel = (name) => name.replace(/-(\d)d$/, '$1D').replace(/-([a-z0-9])/g, (_, c) => c.toUpperCase());

const DIM = { d1: '1d', d2: '2d', d3: '3d' };
const VIEW_DIM = { d1: '1d', d2: '2d', 'd2-array': '2d-array', cube: 'cube', 'cube-array': 'cube-array', d3: '3d' };
const ALPHA = { opaque: 'opaque', 'pre-multiplied': 'premultiplied', 'post-multiplied': 'premultiplied', inherit: 'opaque' };

/// jco carries a WIT flags value as an object of booleans.
const bits = (flags, table) => Object.entries(table).reduce((n, [k, v]) => (flags && flags[k] ? n | v : n), 0);
const BUFFER = () => ({ mapRead: GPUBufferUsage.MAP_READ, mapWrite: GPUBufferUsage.MAP_WRITE, copySrc: GPUBufferUsage.COPY_SRC, copyDst: GPUBufferUsage.COPY_DST,
  index: GPUBufferUsage.INDEX, vertex: GPUBufferUsage.VERTEX, uniform: GPUBufferUsage.UNIFORM, storage: GPUBufferUsage.STORAGE, indirect: GPUBufferUsage.INDIRECT, queryResolve: GPUBufferUsage.QUERY_RESOLVE });
const TEXTURE = () => ({ copySrc: GPUTextureUsage.COPY_SRC, copyDst: GPUTextureUsage.COPY_DST, textureBinding: GPUTextureUsage.TEXTURE_BINDING,
  storageBinding: GPUTextureUsage.STORAGE_BINDING, renderAttachment: GPUTextureUsage.RENDER_ATTACHMENT });
const STAGES = () => ({ vertex: GPUShaderStage.VERTEX, fragment: GPUShaderStage.FRAGMENT, compute: GPUShaderStage.COMPUTE });
const WRITES = () => ({ red: GPUColorWrite.RED, green: GPUColorWrite.GREEN, blue: GPUColorWrite.BLUE, alpha: GPUColorWrite.ALPHA });

// ========================================================== the worker

const GPU_ERRORS = new Set(['invalid-handle', 'validation', 'out-of-memory', 'lost', 'unsupported', 'internal']);

class GpuFail extends Error {
  constructor(payload) { super(typeof payload.val === 'string' ? payload.val : payload.tag); this.payload = payload; }
}

/// The worker's half: the import object for krate:gpu/gpu.
///
/// ctx: { facts, post, bridge, memory (the pacing cell), ui, scale,
///        hole(window, widget), rect(window, widget), fail(payload) }
export function workerGpu(ctx) {
  const fail = ctx.fail || ((p) => new GpuFail(p));
  const objects = new Map(); // handle -> { kind, device, ...what the worker must know }
  let next = 1n;
  let queue = [];
  let transfer = [];
  let seq = 0;
  let submissions = 0n;
  const done = new Int32Array(ctx.memory);
  // Maps the page has finished, read off the shared ring (pageGpu `mapped`).
  let mapsSeen = 0;
  const finished = new Set();
  const drainMaps = () => {
    const total = Atomics.load(done, 1);
    for (; mapsSeen < total; mapsSeen++) {
      const at = 2 + 2 * (mapsSeen % MAP_RING);
      finished.add((BigInt(done[at + 1] >>> 0) << 32n) | BigInt(done[at] >>> 0));
    }
  };

  const make = (kind, device, extra) => {
    const h = next;
    next += 1n;
    objects.set(h, { kind, device, ...extra });
    return h;
  };
  const invalid = (h, wanted) => fail({ tag: 'invalid-handle', val: `${h} is not a live ${wanted}` });
  const get = (h, kind, wanted = kind) => {
    const o = objects.get(h);
    if (!o || (kind && o.kind !== kind)) throw invalid(h, wanted);
    const d = o.kind === 'device' ? o : o.device && objects.get(o.device);
    if (d && d.lost) throw fail({ tag: 'lost', val: d.lost });
    return o;
  };
  const cmd = (op, args, data) => {
    queue.push([op, args]);
    if (data) for (const d of data) if (d && d.buffer && !transfer.includes(d.buffer)) transfer.push(d.buffer);
    if (queue.length >= 8192) flush();
  };
  const flush = () => {
    if (!queue.length) return;
    ctx.post({ t: 'gpu', cmds: queue }, transfer);
    queue = [];
    transfer = [];
  };
  /// Flush, then wait for the page to run it all and answer `op`.
  const ask = (op, args) => {
    flush();
    const { json, body } = ctx.bridge.call('gpu', { op, args });
    // A page that could not answer at all says so in a case the app knows.
    if (json && json.err && !GPU_ERRORS.has(json.err.tag) && json.err.tag !== 'shader') {
      json.err = { tag: 'internal', val: String(json.err.val || json.err.tag) };
    }
    if (json && json.err) {
      if (json.err.tag === 'lost' && args && args.device) {
        const d = objects.get(args.device);
        if (d) d.lost = json.err.val;
      }
      throw fail(json.err);
    }
    return { ok: json ? json.ok : undefined, body };
  };
  const unsupported = (what) => fail({ tag: 'unsupported', val: `${what} is not in a browser's WebGPU. ${OPEN_IN_KRATE}` });
  // Every handle a descriptor names must be live, and of the kind it is
  // named as, before anything reaches the page.
  const handles = (list, kind, wanted) => { for (const h of list) if (h !== undefined && h !== null) get(h, kind, wanted); };

  const impl = {
    requestAdapter(options) {
      if (!ctx.facts || !ctx.facts.ok) throw fail({ tag: 'unsupported', val: (ctx.facts && ctx.facts.why) || `This tab has no WebGPU. ${OPEN_IN_KRATE}` });
      const h = make('adapter', 0n, {});
      ask('requestAdapter', { h, powerPreference: options.powerPreference, fallback: options.forceFallbackAdapter });
      return h;
    },
    describeAdapter: (a) => { get(a, 'adapter'); return ask('describeAdapter', { a }).ok; },
    adapterFeatures: (a) => { get(a, 'adapter'); return ask('adapterFeatures', { a }).ok; },
    adapterLimits: (a) => { get(a, 'adapter'); return ask('adapterLimits', { a }).ok.map(([name, value]) => ({ name, value: BigInt(value) })); },
    adapterFormatFeatures(a, format) {
      get(a, 'adapter');
      const f = ask('adapterFormatFeatures', { a, format }).ok;
      return { allowedUsages: f.allowedUsages, sampleCounts: Uint32Array.from(f.sampleCounts), filterable: f.filterable, blendable: f.blendable, storageReadWrite: f.storageReadWrite };
    },
    requestDevice(a, desc) {
      get(a, 'adapter');
      const h = make('device', 0n, {});
      try {
        // The device's limits come back with it, so a buffer past them is
        // refused at the call, as on a computer.
        objects.get(h).limits = ask('requestDevice', { a, h, features: desc.requiredFeatures, limits: desc.requiredLimits.map((l) => [l.name, Number(l.value)]), label: desc.label }).ok;
      } catch (e) { objects.delete(h); throw e; }
      return h;
    },
    deviceFeatures: (d) => { get(d, 'device'); return ask('deviceFeatures', { d }).ok; },
    deviceLimits: (d) => { get(d, 'device'); return ask('deviceLimits', { d }).ok.map(([name, value]) => ({ name, value: BigInt(value) })); },
    destroyDevice(d) { const o = get(d, 'device'); cmd('destroyDevice', { d }); o.lost = 'the device was destroyed'; },
    deviceLostReason(d) {
      const o = objects.get(d);
      if (!o || o.kind !== 'device') return undefined;
      if (o.lost) return o.lost;
      const r = ask('deviceLostReason', { d }).ok;
      if (r) o.lost = r;
      return r || undefined;
    },
    poll(d, wait) {
      get(d, 'device');
      if (!wait) { flush(); return true; }
      return ask('poll', { d, device: d }).ok;
    },

    createBuffer(d, desc) {
      const dev = get(d, 'device');
      const max = dev.limits && dev.limits.maxBufferSize;
      if (max !== undefined && desc.size > BigInt(max)) {
        throw fail({ tag: 'validation', val: `a buffer of ${desc.size} bytes is larger than this device allows (${max})` });
      }
      const h = make('buffer', d, { size: desc.size, mapped: desc.mappedAtCreation ? [0n, desc.size, true] : null });
      cmd('createBuffer', { d, h, size: Number(desc.size), usage: desc.usage, mapped: desc.mappedAtCreation, label: desc.label });
      return h;
    },
    mapBuffer(b, mode, offset, size) {
      const o = get(b, 'buffer');
      ask('mapBuffer', { b, mode, offset: Number(offset), size: Number(size), device: o.device });
      o.mapped = [offset, offset + size, mode === 'write'];
    },
    beginMapBuffer(b, mode, offset, size) {
      const o = get(b, 'buffer');
      cmd('beginMap', { b, mode, offset: Number(offset), size: Number(size) });
      o.pending = [offset, offset + size, mode === 'write'];
    },
    mapBufferReady(b, wait) {
      const o = get(b, 'buffer');
      if (o.mapped) return true;
      if (!o.pending) throw fail({ tag: 'validation', val: 'no map was begun on this buffer' });
      // Not waiting: the page's ring says whether it is done, so an app's
      // wgpu (wgpu-krate polls every pending map at each poll and submit)
      // never pays a round trip to the page to hear "not yet".
      flush();
      drainMaps();
      if (!wait && !finished.has(b)) return false;
      const ready = finished.has(b) || ask('mapReady', { b, wait, device: o.device }).ok;
      finished.delete(b);
      if (ready) { o.mapped = o.pending; o.pending = null; }
      return ready;
    },
    readMapped(b, offset, size) {
      const o = get(b, 'buffer');
      const range = o.mapped;
      if (!range) throw fail({ tag: 'validation', val: 'the buffer is not mapped' });
      if (offset < range[0] || offset + size > range[1]) {
        throw fail({ tag: 'validation', val: `bytes ${offset}..+${size} are outside the mapped range ${range[0]}..${range[1]}` });
      }
      return new Uint8Array(ask('readMapped', { b, offset: Number(offset), size: Number(size), device: o.device }).body);
    },
    writeMapped(b, offset, data) {
      const o = get(b, 'buffer');
      const range = o.mapped;
      if (!range || !range[2]) throw fail({ tag: 'validation', val: 'the buffer is not mapped for writing' });
      const end = offset + BigInt(data.length);
      if (offset < range[0] || end > range[1]) {
        throw fail({ tag: 'validation', val: `bytes ${offset}..+${data.length} are outside the mapped range ${range[0]}..${range[1]}` });
      }
      cmd('writeMapped', { b, offset: Number(offset), data }, [data]);
    },
    unmapBuffer(b) { const o = get(b, 'buffer'); cmd('unmap', { b }); o.mapped = null; o.pending = null; },
    destroyBuffer(b) { get(b, 'buffer'); cmd('destroy', { h: b }); },

    createTexture(d, desc) {
      get(d, 'device');
      const h = make('texture', d, {});
      cmd('createTexture', { d, h, desc });
      return h;
    },
    destroyTexture(t) { get(t, 'texture'); cmd('destroy', { h: t }); },
    createTextureView(t, desc) {
      const o = get(t, null, 'texture');
      if (o.kind !== 'texture' && o.kind !== 'frame') throw invalid(t, 'texture');
      const h = make('view', o.device, {});
      cmd('createView', { t, h, desc });
      return h;
    },
    createSampler(d, desc) { get(d, 'device'); const h = make('sampler', d, {}); cmd('createSampler', { d, h, desc }); return h; },
    createQuerySet(d, desc) { get(d, 'device'); const h = make('query-set', d, {}); cmd('createQuerySet', { d, h, desc }); return h; },
    createBindGroupLayout(d, desc) { get(d, 'device'); const h = make('bind-group-layout', d, {}); cmd('createBindGroupLayout', { d, h, desc }); return h; },
    createBindGroup(d, desc) {
      get(d, 'device');
      get(desc.layout, 'bind-group-layout', 'bind group layout');
      for (const e of desc.entries) {
        const r = e.resource;
        if (r.tag === 'buffer') get(r.val.buffer, 'buffer');
        else if (r.tag === 'buffer-array') handles(r.val.map((b) => b.buffer), 'buffer');
        else if (r.tag === 'sampler') get(r.val, 'sampler');
        else if (r.tag === 'sampler-array') handles(r.val, 'sampler');
        else if (r.tag === 'texture-view') get(r.val, 'view', 'texture view');
        else if (r.tag === 'texture-view-array') handles(r.val, 'view', 'texture view');
      }
      const h = make('bind-group', d, {});
      cmd('createBindGroup', { d, h, desc });
      return h;
    },
    createPipelineLayout(d, desc) {
      get(d, 'device');
      if (desc.immediateSize) throw unsupported('Immediates (push constants)');
      handles(desc.bindGroupLayouts, 'bind-group-layout', 'bind group layout');
      const h = make('pipeline-layout', d, {});
      cmd('createPipelineLayout', { d, h, desc });
      return h;
    },
    createShaderModule(d, desc) {
      get(d, 'device');
      const h = make('shader', d, {});
      try {
        const { ok } = ask('createShaderModule', { d, h, desc, device: d });
        objects.get(h).messages = ok;
      } catch (e) {
        objects.delete(h);
        // The desktop's shader door: the first error, with where it is.
        if (e.payload && e.payload.tag === 'shader') throw fail(e.payload.val);
        throw e;
      }
      return h;
    },
    shaderCompilationInfo(m) {
      const o = get(m, 'shader', 'shader module');
      return (o.messages || []).map((x) => ({ ...x }));
    },
    createRenderPipeline(d, desc) {
      get(d, 'device');
      if (desc.layout !== undefined) get(desc.layout, 'pipeline-layout', 'pipeline layout');
      get(desc.vertex.stage.module, 'shader', 'shader module');
      if (desc.fragment) get(desc.fragment.stage.module, 'shader', 'shader module');
      const h = make('render-pipeline', d, {});
      try { ask('createRenderPipeline', { d, h, desc, device: d }); } catch (e) { objects.delete(h); throw e; }
      return h;
    },
    createComputePipeline(d, desc) {
      get(d, 'device');
      if (desc.layout !== undefined) get(desc.layout, 'pipeline-layout', 'pipeline layout');
      get(desc.stage.module, 'shader', 'shader module');
      const h = make('compute-pipeline', d, {});
      try { ask('createComputePipeline', { d, h, desc, device: d }); } catch (e) { objects.delete(h); throw e; }
      return h;
    },
    pipelineBindGroupLayout(p, index) {
      const o = objects.get(p);
      if (!o || (o.kind !== 'render-pipeline' && o.kind !== 'compute-pipeline')) throw invalid(p, 'pipeline');
      const h = make('bind-group-layout', o.device, {});
      cmd('pipelineLayout', { p, h, index });
      return h;
    },

    createCommandEncoder(d, label) { get(d, 'device'); const h = make('encoder', d, {}); cmd('createEncoder', { d, h, label }); return h; },
    encodeRenderPass(e, desc, commands) {
      get(e, 'encoder', 'command encoder');
      for (const c of commands) {
        if (c.tag === 'set-immediates') throw unsupported('Immediates (push constants)');
        if (c.tag === 'multi-draw-indirect-count' || c.tag === 'multi-draw-indexed-indirect-count') throw unsupported('A counted multi-draw');
      }
      cmd('renderPass', { e, desc, commands });
    },
    encodeComputePass(e, desc, commands) {
      get(e, 'encoder', 'command encoder');
      if (commands.some((c) => c.tag === 'set-immediates')) throw unsupported('Immediates (push constants)');
      cmd('computePass', { e, desc, commands });
    },
    copyBufferToBuffer(e, s, so, dst, dof, size) { get(e, 'encoder', 'command encoder'); get(s, 'buffer'); get(dst, 'buffer'); cmd('copyBB', { e, s, so: Number(so), dst, dof: Number(dof), size: size === undefined ? undefined : Number(size) }); },
    copyBufferToTexture(e, src, dst, size) { get(e, 'encoder', 'command encoder'); get(src.buffer, 'buffer'); texLike(dst.texture); cmd('copyBT', { e, src, dst, size }); },
    copyTextureToBuffer(e, src, dst, size) { get(e, 'encoder', 'command encoder'); texLike(src.texture); get(dst.buffer, 'buffer'); cmd('copyTB', { e, src, dst, size }); },
    copyTextureToTexture(e, src, dst, size) { get(e, 'encoder', 'command encoder'); texLike(src.texture); texLike(dst.texture); cmd('copyTT', { e, src, dst, size }); },
    clearBuffer(e, b, offset, size) { get(e, 'encoder', 'command encoder'); get(b, 'buffer'); cmd('clearBuffer', { e, b, offset: Number(offset), size: size === undefined ? undefined : Number(size) }); },
    resolveQuerySet(e, q, first, count, dst, dof) { get(e, 'encoder', 'command encoder'); get(q, 'query-set', 'query set'); get(dst, 'buffer'); cmd('resolveQuerySet', { e, q, first, count, dst, dof: Number(dof) }); },
    writeTimestamp() { throw unsupported('A timestamp written between passes'); },
    finishEncoder(e, label) {
      const o = get(e, 'encoder', 'command encoder');
      objects.delete(e);
      const h = make('command-buffer', o.device, {});
      cmd('finish', { e, h, label });
      return h;
    },
    submit(d, buffers) {
      get(d, 'device');
      for (const b of buffers) { get(b, 'command-buffer', 'command buffer'); objects.delete(b); }
      cmd('submit', { d, buffers });
      flush();
      submissions += 1n;
      return submissions;
    },
    writeBuffer(d, b, offset, data) {
      get(d, 'device');
      get(b, 'buffer');
      cmd('writeBuffer', { d, b, offset: Number(offset), data }, [data]);
    },
    writeTexture(d, dst, data, layout, size) {
      get(d, 'device');
      texLike(dst.texture);
      cmd('writeTexture', { d, dst, data, layout, size }, [data]);
    },
    timestampPeriod: () => 1,

    createSurface(w, widget) {
      const rect = ctx.rect(w, widget);
      if (!rect) throw invalid(widget, `canvas in window ${w}`);
      ctx.hole(w, widget, true);
      return make('surface', 0n, { window: w, widget, configured: null, frame: null });
    },
    surfacePixelSize(s) {
      const o = get(s, 'surface');
      const rect = ctx.rect(o.window, o.widget);
      if (!rect) throw fail({ tag: 'invalid-handle', val: "the surface's canvas is gone" });
      return surfaceSize(rect[2], rect[3], ctx.scale, ctx.pixelBudget);
    },
    getSurfaceCapabilities(s, a) {
      get(s, 'surface');
      get(a, 'adapter');
      const preferred = ctx.facts.preferredFormat || 'bgra8unorm';
      const other = preferred === 'bgra8unorm' ? 'rgba8unorm' : 'bgra8unorm';
      // The sRGB forms too: the app draws into a texture of the format it
      // asks for, and a present copies it onto the plain-format canvas.
      const formats = [preferred, `${preferred}-srgb`, other, `${other}-srgb`, 'rgba16float'];
      return {
        formats,
        presentModes: ['fifo'],
        alphaModes: ['opaque', 'pre-multiplied'],
        usages: { copySrc: true, copyDst: true, textureBinding: true, storageBinding: false, renderAttachment: true },
      };
    },
    configureSurface(s, d, config) {
      const o = get(s, 'surface');
      get(d, 'device');
      o.configured = { device: d, config };
      const rect = ctx.rect(o.window, o.widget);
      cmd('configure', { s, d, config, rect });
    },
    currentTexture(s) {
      const o = objects.get(s);
      if (!o || o.kind !== 'surface') throw fail({ tag: 'other', val: `${s} is not a live surface` });
      if (!o.configured) throw fail({ tag: 'not-configured' });
      const dev = objects.get(o.configured.device);
      if (dev && dev.lost) throw fail({ tag: 'lost', val: dev.lost });
      if (o.frame) return { texture: o.frame, suboptimal: false };
      const h = make('frame', o.configured.device, { surface: s });
      o.frame = h;
      cmd('currentTexture', { s, h });
      return { texture: h, suboptimal: false };
    },
    present(s) {
      const o = get(s, 'surface');
      if (!o.frame) throw fail({ tag: 'validation', val: 'present with no current texture taken' });
      objects.delete(o.frame);
      o.frame = null;
      seq += 1;
      cmd('present', { s, seq, rect: ctx.rect(o.window, o.widget) });
      if (ctx.beforePresent) ctx.beforePresent();
      flush();
      // Paced as a double-buffered vsynced present: wait until the page has
      // shown the frame before this one (or 250 ms, for a hidden tab).
      const want = seq - 1;
      const until = performance.now() + 250;
      for (;;) {
        const have = Atomics.load(done, 0);
        if (have >= want) break;
        const left = until - performance.now();
        if (left <= 0) break;
        Atomics.wait(done, 0, have, left);
      }
    },
    release(h) {
      const o = objects.get(h);
      if (!o) return;
      objects.delete(h);
      if (o.kind === 'surface') ctx.hole(o.window, o.widget, false);
      cmd('release', { h });
    },
  };
  function texLike(t) {
    const o = objects.get(t);
    if (!o || (o.kind !== 'texture' && o.kind !== 'frame')) throw invalid(t, 'texture');
  }
  return impl;
}

// ============================================================ the page

/// The page's half. `host` is the window's frame element, `under` its 2D
/// canvas, `memory` the pacing cell.
export function pageGpu({ facts, memory, host, under, report }) {
  const done = new Int32Array(memory);
  const objs = new Map(); // String(handle) -> GPU object or record
  const stats = { commands: 0, presents: 0, errors: [], first: [], lost: null };
  if (report) report.gpu = stats;
  let chain = Promise.resolve();
  let pendingShow = false;
  // One frame a display refresh, per surface, in order: each refresh copies
  // the oldest presented frame onto its canvas, in that task, where the
  // canvas's texture is good (a copy may differ in sRGB-ness only), and
  // tells the worker it is shown. The app's commands never wait for a
  // refresh -- only this copy does. First the whole batch after a present
  // waited for the refresh, and two measured costs came of it: a Bevy
  // frame's buffer map waited for vsync (16.6 of its 19.8 ms), and without
  // waiting at all two presents landed in one refresh (the probe counted
  // 108 frames a second, half never seen).
  function show() {
    pendingShow = false;
    let shownSeq = 0;
    let more = false;
    for (const sf of objs.values()) {
      if (!sf || !sf.waiting || !sf.waiting.length) continue;
      const w = sf.waiting.shift();
      more = more || sf.waiting.length > 0;
      place(sf.canvas, w.rect);
      try {
        const enc = sf.device.createCommandEncoder({ label: 'krate present' });
        enc.copyTextureToTexture({ texture: w.frame }, { texture: sf.context.getCurrentTexture() }, [w.frame.width, w.frame.height, 1]);
        sf.device.queue.submit([enc.finish()]);
      } catch (e) { note(e); }
      shownSeq = Math.max(shownSeq, w.seq);
    }
    if (shownSeq) { Atomics.store(done, 0, shownSeq); Atomics.notify(done, 0); }
    if (more) { pendingShow = true; requestAnimationFrame(show); }
  }
  const key = (h) => String(h);
  const obj = (h) => objs.get(key(h));
  const put = (h, v) => objs.set(key(h), v);
  // The first errors are kept as well as the latest: the first is usually
  // the cause, and an app that then fails every frame would push it out.
  const note = (e) => {
    const m = String((e && e.message) || e);
    if (stats.first.length < 10) stats.first.push(m);
    stats.errors.push(m);
    if (stats.errors.length > 50) stats.errors.shift();
  };

  /// Tell the worker a begun map is done (workerGpu `drainMaps`).
  function mapped(h) {
    const n = Atomics.load(done, 1);
    const at = 2 + 2 * (n % MAP_RING);
    const v = BigInt(h);
    done[at] = Number(v & 0xffffffffn) | 0;
    done[at + 1] = Number(v >> 32n) | 0;
    Atomics.store(done, 1, n + 1);
  }

  const devices = new Map();
  const deviceOf = (d) => devices.get(key(d));

  const bufferDesc = (b) => ({ buffer: obj(b.buffer), offset: Number(b.offset), size: b.size === undefined ? undefined : Number(b.size) });
  const texInfo = (i) => ({ texture: obj(i.texture), mipLevel: i.mipLevel, origin: [i.origin.x, i.origin.y, i.origin.z], aspect: i.aspect });
  const bufInfo = (i) => ({ buffer: obj(i.buffer), offset: Number(i.layout.offset), bytesPerRow: i.layout.bytesPerRow, rowsPerImage: i.layout.rowsPerImage });
  const extent = (e) => [e.width, e.height, e.depthOrArrayLayers];
  const stage = (s) => ({ module: obj(s.module), entryPoint: s.entryPoint, constants: Object.fromEntries((s.constants || []).map((c) => [c.name, c.value])) });
  const stencilFace = (f) => ({ compare: f.compare, failOp: f.failOp, depthFailOp: f.depthFailOp, passOp: f.passOp });
  const blendComp = (c) => ({ srcFactor: c.srcFactor, dstFactor: c.dstFactor, operation: c.operation });
  const color = (c) => ({ r: c.r, g: c.g, b: c.b, a: c.a });

  function renderPipelineDesc(desc) {
    return {
      label: desc.label,
      layout: desc.layout === undefined ? 'auto' : obj(desc.layout),
      vertex: {
        ...stage(desc.vertex.stage),
        buffers: desc.vertex.buffers.map((b) => ({ arrayStride: Number(b.arrayStride), stepMode: b.stepMode,
          attributes: b.attributes.map((a) => ({ format: a.format, offset: Number(a.offset), shaderLocation: a.shaderLocation })) })),
      },
      primitive: { topology: desc.primitive.topology, stripIndexFormat: desc.primitive.stripIndexFormat, frontFace: desc.primitive.frontFace,
        cullMode: desc.primitive.cullMode, unclippedDepth: desc.primitive.unclippedDepth || undefined },
      depthStencil: desc.depthStencil && {
        format: desc.depthStencil.format, depthWriteEnabled: desc.depthStencil.depthWriteEnabled, depthCompare: desc.depthStencil.depthCompare,
        stencilFront: stencilFace(desc.depthStencil.stencilFront), stencilBack: stencilFace(desc.depthStencil.stencilBack),
        stencilReadMask: desc.depthStencil.stencilReadMask, stencilWriteMask: desc.depthStencil.stencilWriteMask,
        depthBias: desc.depthStencil.depthBias, depthBiasSlopeScale: desc.depthStencil.depthBiasSlopeScale, depthBiasClamp: desc.depthStencil.depthBiasClamp,
      },
      multisample: { count: desc.multisample.count, mask: Number(desc.multisample.mask & 0xffffffffn), alphaToCoverageEnabled: desc.multisample.alphaToCoverageEnabled },
      fragment: desc.fragment && {
        ...stage(desc.fragment.stage),
        targets: desc.fragment.targets.map((t) => t && ({ format: t.format, blend: t.blend && { color: blendComp(t.blend.color), alpha: blendComp(t.blend.alpha) },
          writeMask: bits(t.writeMask, WRITES()) })),
      },
    };
  }
  function layoutEntry(e) {
    const out = { binding: e.binding, visibility: bits(e.visibility, STAGES()) };
    const k = e.kind;
    if (k.tag === 'buffer') {
      out.buffer = { type: k.val.kind.tag === 'uniform' ? 'uniform' : k.val.kind.val ? 'read-only-storage' : 'storage',
        hasDynamicOffset: k.val.hasDynamicOffset, minBindingSize: Number(k.val.minBindingSize) };
    } else if (k.tag === 'sampler') out.sampler = { type: k.val };
    else if (k.tag === 'texture') {
      const st = k.val.sampleType;
      out.texture = { sampleType: st.tag === 'float' ? (st.val ? 'float' : 'unfilterable-float') : st.tag, viewDimension: VIEW_DIM[k.val.viewDimension], multisampled: k.val.multisampled };
    } else if (k.tag === 'storage-texture') out.storageTexture = { access: k.val.access, format: k.val.format, viewDimension: VIEW_DIM[k.val.viewDimension] };
    return out;
  }
  function resource(r) {
    switch (r.tag) {
      case 'buffer': return bufferDesc(r.val);
      case 'sampler': return obj(r.val);
      case 'texture-view': return obj(r.val);
      default: throw new Error(`${r.tag} (binding arrays) is not in a browser's WebGPU`);
    }
  }
  function view(o, desc) {
    return o.createView({
      label: desc.label, format: desc.format, dimension: desc.dimension && VIEW_DIM[desc.dimension],
      usage: desc.usage ? bits(desc.usage, TEXTURE()) : undefined, aspect: desc.aspect,
      baseMipLevel: desc.baseMipLevel, mipLevelCount: desc.mipLevelCount, baseArrayLayer: desc.baseArrayLayer, arrayLayerCount: desc.arrayLayerCount,
    });
  }
  function surfaceOf(s) {
    let o = obj(s);
    if (o) return o;
    const canvas = document.createElement('canvas');
    canvas.className = 'scene3d';
    canvas.setAttribute('aria-hidden', 'true');
    host.insertBefore(canvas, under);
    o = { canvas, context: canvas.getContext('webgpu') };
    put(s, o);
    return o;
  }
  const place = (canvas, rect) => {
    if (!rect) return;
    canvas.style.left = `${rect[0]}px`; canvas.style.top = `${rect[1]}px`;
    canvas.style.width = `${rect[2]}px`; canvas.style.height = `${rect[3]}px`;
  };

  function run([op, a]) {
    stats.commands += 1;
    const dev = a.d !== undefined ? deviceOf(a.d) : null;
    switch (op) {
      case 'createBuffer': {
        const b = dev.createBuffer({ label: a.label, size: a.size, usage: bits(a.usage, BUFFER()), mappedAtCreation: a.mapped });
        put(a.h, b);
        if (a.mapped) b.krateMapped = { offset: 0, bytes: new Uint8Array(b.getMappedRange()) };
        return;
      }
      case 'beginMap': {
        const b = obj(a.b);
        b.krateMap = b.mapAsync(a.mode === 'write' ? GPUMapMode.WRITE : GPUMapMode.READ, a.offset, a.size)
          .then(() => { b.krateMapped = { offset: a.offset, bytes: new Uint8Array(b.getMappedRange(a.offset, a.size)) }; mapped(a.b); return true; });
        b.krateMap.catch(note);
        return;
      }
      case 'writeMapped': { const b = obj(a.b); b.krateMapped.bytes.set(a.data, a.offset - b.krateMapped.offset); return; }
      case 'unmap': { const b = obj(a.b); b.unmap(); b.krateMapped = null; b.krateMap = null; return; }
      case 'destroy': { const o = obj(a.h); if (o && o.destroy) o.destroy(); objs.delete(key(a.h)); return; }
      case 'release': {
        // Letting go of a handle is not destroying the object: a view or a
        // bind group made from a texture keeps it alive, as wgpu's own
        // handles do. Measured: wgpu 29's cube drops its texture handle once
        // the bind group holds it, and destroying it there broke every
        // later submit. Only destroy-texture and destroy-buffer destroy.
        const o = obj(a.h);
        if (o && o.canvas) o.canvas.remove();
        objs.delete(key(a.h));
        return;
      }
      case 'destroyDevice': dev.destroy(); return;
      case 'createTexture': {
        const t = a.desc;
        put(a.h, dev.createTexture({ label: t.label, size: extent(t.size), mipLevelCount: t.mipLevelCount, sampleCount: t.sampleCount,
          dimension: DIM[t.dimension], format: t.format, usage: bits(t.usage, TEXTURE()), viewFormats: t.viewFormats }));
        return;
      }
      case 'createView': put(a.h, view(obj(a.t), a.desc)); return;
      case 'createSampler': {
        const s = a.desc;
        const addr = (m) => (m === 'clamp-to-border' ? 'clamp-to-edge' : m);
        put(a.h, dev.createSampler({ label: s.label, addressModeU: addr(s.addressModeU), addressModeV: addr(s.addressModeV), addressModeW: addr(s.addressModeW),
          magFilter: s.magFilter, minFilter: s.minFilter, mipmapFilter: s.mipmapFilter, lodMinClamp: s.lodMinClamp, lodMaxClamp: s.lodMaxClamp,
          compare: s.compare, maxAnisotropy: Math.max(1, s.anisotropyClamp) }));
        return;
      }
      case 'createQuerySet': put(a.h, dev.createQuerySet({ label: a.desc.label, type: a.desc.kind, count: a.desc.count })); return;
      case 'createBindGroupLayout': put(a.h, dev.createBindGroupLayout({ label: a.desc.label, entries: a.desc.entries.map(layoutEntry) })); return;
      case 'createBindGroup':
        put(a.h, dev.createBindGroup({ label: a.desc.label, layout: obj(a.desc.layout), entries: a.desc.entries.map((e) => ({ binding: e.binding, resource: resource(e.resource) })) }));
        return;
      case 'createPipelineLayout':
        put(a.h, dev.createPipelineLayout({ label: a.desc.label, bindGroupLayouts: a.desc.bindGroupLayouts.map((h) => (h === undefined ? null : obj(h))) }));
        return;
      case 'pipelineLayout': put(a.h, obj(a.p).getBindGroupLayout(a.index)); return;
      case 'createEncoder': put(a.h, dev.createCommandEncoder({ label: a.label })); return;
      case 'renderPass': return renderPass(obj(a.e), a.desc, a.commands);
      case 'computePass': return computePass(obj(a.e), a.desc, a.commands);
      case 'copyBB': obj(a.e).copyBufferToBuffer(obj(a.s), a.so, obj(a.dst), a.dof, a.size); return;
      case 'copyBT': obj(a.e).copyBufferToTexture(bufInfo(a.src), texInfo(a.dst), extent(a.size)); return;
      case 'copyTB': obj(a.e).copyTextureToBuffer(texInfo(a.src), bufInfo(a.dst), extent(a.size)); return;
      case 'copyTT': obj(a.e).copyTextureToTexture(texInfo(a.src), texInfo(a.dst), extent(a.size)); return;
      case 'clearBuffer': obj(a.e).clearBuffer(obj(a.b), a.offset, a.size); return;
      case 'resolveQuerySet': obj(a.e).resolveQuerySet(obj(a.q), a.first, a.count, obj(a.dst), a.dof); return;
      case 'finish': { put(a.h, obj(a.e).finish({ label: a.label })); objs.delete(key(a.e)); return; }
      // A list<handle> arrives from jco as a BigUint64Array, whose map()
      // cannot hold objects: Array.from.
      case 'submit': { dev.queue.submit(Array.from(a.buffers, obj)); for (const b of a.buffers) objs.delete(key(b)); return; }
      case 'writeBuffer': dev.queue.writeBuffer(obj(a.b), a.offset, a.data); return;
      case 'writeTexture':
        dev.queue.writeTexture(texInfo(a.dst), a.data, { offset: Number(a.layout.offset), bytesPerRow: a.layout.bytesPerRow, rowsPerImage: a.layout.rowsPerImage }, extent(a.size));
        return;
      case 'configure': {
        const s = surfaceOf(a.s);
        const c = a.config;
        s.canvas.width = c.width; s.canvas.height = c.height;
        place(s.canvas, a.rect);
        // A canvas takes no sRGB format: it takes the plain one and an sRGB
        // view of it, which is what an app's frame is then seen through
        // (wgpu's own web backend does the same). Measured: wgpu 29's cube
        // asks for bgra8unorm-srgb, and the browser refused the configure.
        const plain = c.format.replace(/-srgb$/, '');
        s.context.configure({ device: dev, format: plain, usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT, alphaMode: ALPHA[c.alphaMode] || 'opaque' });
        // The app draws into a texture of its own, the size and format it
        // configured, and a present copies that onto the canvas. A canvas's
        // own texture lasts one page task, and an app's frame can span
        // several: Bevy takes the frame, then submits in several batches,
        // and drew into an expired canvas texture on most frames ("Destroyed
        // texture used in a submit"). The desktop host keeps an offscreen
        // texture per surface for its own reasons; this is the same shape.
        //
        // Two of them, used in turn, as a swapchain does: the app draws the
        // next frame into one while the other waits for the display.
        for (const f of s.frames || []) f.destroy();
        s.device = dev;
        s.frames = [0, 1].map(() => dev.createTexture({ label: 'krate surface frame', size: [c.width, c.height], format: c.format,
          usage: bits(c.usage, TEXTURE()) | GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC, viewFormats: c.viewFormats }));
        s.turn = 0;
        s.waiting = [];
        return;
      }
      case 'currentTexture': {
        const s = surfaceOf(a.s);
        s.current = s.frames[s.turn];
        s.turn ^= 1;
        put(a.h, s.current);
        return;
      }
      case 'present': {
        const sf = surfaceOf(a.s);
        sf.waiting.push({ frame: sf.current, seq: a.seq, rect: a.rect });
        stats.presents += 1;
        if (!pendingShow) { pendingShow = true; requestAnimationFrame(show); }
        return;
      }
      default: throw new Error(`no gpu command ${op}`);
    }
  }

  function renderPass(encoder, desc, commands) {
    const pass = encoder.beginRenderPass({
      label: desc.label,
      colorAttachments: desc.colorAttachments.map((c) => c && ({
        view: obj(c.view), depthSlice: c.depthSlice, resolveTarget: c.resolveTarget === undefined ? undefined : obj(c.resolveTarget),
        loadOp: c.load.tag === 'clear' ? 'clear' : 'load', clearValue: c.load.tag === 'clear' ? color(c.load.val) : undefined, storeOp: c.store,
      })),
      depthStencilAttachment: desc.depthStencilAttachment && (() => {
        const d = desc.depthStencilAttachment;
        const out = { view: obj(d.view) };
        if (d.depthOps) {
          out.depthLoadOp = d.depthOps.load.tag === 'clear' ? 'clear' : 'load';
          if (d.depthOps.load.tag === 'clear') out.depthClearValue = d.depthOps.load.val;
          out.depthStoreOp = d.depthOps.store;
        } else out.depthReadOnly = undefined;
        if (d.stencilOps) {
          out.stencilLoadOp = d.stencilOps.load.tag === 'clear' ? 'clear' : 'load';
          if (d.stencilOps.load.tag === 'clear') out.stencilClearValue = d.stencilOps.load.val;
          out.stencilStoreOp = d.stencilOps.store;
        }
        return out;
      })(),
      occlusionQuerySet: desc.occlusionQuerySet === undefined ? undefined : obj(desc.occlusionQuerySet),
      timestampWrites: desc.timestampWrites && { querySet: obj(desc.timestampWrites.querySet),
        beginningOfPassWriteIndex: desc.timestampWrites.beginningOfPassWriteIndex, endOfPassWriteIndex: desc.timestampWrites.endOfPassWriteIndex },
    });
    for (const c of commands) {
      const v = c.val;
      switch (c.tag) {
        case 'set-pipeline': pass.setPipeline(obj(v)); break;
        case 'set-bind-group': pass.setBindGroup(v.index, v.group === undefined ? null : obj(v.group), v.offsets); break;
        case 'set-vertex-buffer': pass.setVertexBuffer(v.slot, obj(v.buffer), Number(v.offset), v.size === undefined ? undefined : Number(v.size)); break;
        case 'set-index-buffer': pass.setIndexBuffer(obj(v.buffer), v.format, Number(v.offset), v.size === undefined ? undefined : Number(v.size)); break;
        case 'set-viewport': pass.setViewport(v.x, v.y, v.width, v.height, v.minDepth, v.maxDepth); break;
        case 'set-scissor-rect': pass.setScissorRect(v.x, v.y, v.width, v.height); break;
        case 'set-blend-constant': pass.setBlendConstant(color(v)); break;
        case 'set-stencil-reference': pass.setStencilReference(v); break;
        case 'draw': pass.draw(v.vertexCount, v.instanceCount, v.firstVertex, v.firstInstance); break;
        case 'draw-indexed': pass.drawIndexed(v.indexCount, v.instanceCount, v.firstIndex, v.baseVertex, v.firstInstance); break;
        case 'draw-indirect': pass.drawIndirect(obj(v.buffer), Number(v.offset)); break;
        case 'draw-indexed-indirect': pass.drawIndexedIndirect(obj(v.buffer), Number(v.offset)); break;
        // Not in WebGPU: drawn one by one, which is what it means.
        case 'multi-draw-indirect': for (let i = 0; i < v.count; i++) pass.drawIndirect(obj(v.buffer), Number(v.offset) + i * 16); break;
        case 'multi-draw-indexed-indirect': for (let i = 0; i < v.count; i++) pass.drawIndexedIndirect(obj(v.buffer), Number(v.offset) + i * 20); break;
        case 'begin-occlusion-query': pass.beginOcclusionQuery(v); break;
        case 'end-occlusion-query': pass.endOcclusionQuery(); break;
        case 'push-debug-group': pass.pushDebugGroup(v); break;
        case 'pop-debug-group': pass.popDebugGroup(); break;
        case 'insert-debug-marker': pass.insertDebugMarker(v); break;
        default: throw new Error(`${c.tag} is not in a browser's WebGPU`);
      }
    }
    pass.end();
  }
  function computePass(encoder, desc, commands) {
    const pass = encoder.beginComputePass({ label: desc.label, timestampWrites: desc.timestampWrites && { querySet: obj(desc.timestampWrites.querySet),
      beginningOfPassWriteIndex: desc.timestampWrites.beginningOfPassWriteIndex, endOfPassWriteIndex: desc.timestampWrites.endOfPassWriteIndex } });
    for (const c of commands) {
      const v = c.val;
      switch (c.tag) {
        case 'set-pipeline': pass.setPipeline(obj(v)); break;
        case 'set-bind-group': pass.setBindGroup(v.index, v.group === undefined ? null : obj(v.group), v.offsets); break;
        case 'dispatch': pass.dispatchWorkgroups(v.x, v.y, v.z); break;
        case 'dispatch-indirect': pass.dispatchWorkgroupsIndirect(obj(v.buffer), Number(v.offset)); break;
        case 'push-debug-group': pass.pushDebugGroup(v); break;
        case 'pop-debug-group': pass.popDebugGroup(); break;
        case 'insert-debug-marker': pass.insertDebugMarker(v); break;
        default: throw new Error(`${c.tag} is not in a browser's WebGPU`);
      }
    }
    pass.end();
  }

  /// Run one posted batch, in order. A command that throws is the app's
  /// error, reported and counted; the rest still run, as on a computer.
  function onBatch(cmds) {
    chain = chain.then(() => {
      for (const c of cmds) {
        try { run(c); } catch (e) { note(e); }
      }
    });
  }

  /// A device's validation, as an answer: an error scope around `fn`.
  async function scoped(device, fn) {
    device.pushErrorScope('validation');
    device.pushErrorScope('out-of-memory');
    let value;
    try { value = fn(); } catch (e) { device.popErrorScope(); device.popErrorScope(); return { err: { tag: 'validation', val: String(e.message || e) } }; }
    const oom = await device.popErrorScope();
    const val = await device.popErrorScope();
    if (oom) return { err: { tag: 'out-of-memory' } };
    if (val) return { err: { tag: 'validation', val: val.message } };
    return { ok: value };
  }

  /// The questions the worker blocks on, answered after every command it
  /// posted before asking.
  async function answer({ op, args: a }) {
    await chain;
    const dev = a.d !== undefined ? deviceOf(a.d) : null;
    const lostWith = (d) => (d && d.krateLost ? { json: { err: { tag: 'lost', val: d.krateLost } } } : null);
    switch (op) {
      case 'requestAdapter': {
        const adapter = await navigator.gpu.requestAdapter({ powerPreference: a.powerPreference === 'none' ? undefined : a.powerPreference, forceFallbackAdapter: a.fallback });
        if (!adapter) return { json: { err: { tag: 'unsupported', val: `This browser has WebGPU but no graphics adapter for it here. ${OPEN_IN_KRATE}` } } };
        put(a.h, adapter);
        return { json: { ok: null } };
      }
      case 'describeAdapter': {
        const ad = obj(a.a);
        const i = ad.info || {};
        return { json: { ok: { name: i.description || [i.vendor, i.architecture].filter(Boolean).join(' ') || 'WebGPU adapter', vendor: 0, device: 0,
          deviceType: ad.isFallbackAdapter ? 'cpu' : 'other', backend: 'WebGPU (browser)', driver: i.vendor || '', driverInfo: i.architecture || '' } } };
      }
      case 'adapterFeatures': return { json: { ok: [...obj(a.a).features] } };
      case 'deviceFeatures': return { json: { ok: [...dev.features] } };
      case 'adapterLimits': return { json: { ok: limits(obj(a.a).limits) } };
      case 'deviceLimits': return { json: { ok: limits(dev.limits) } };
      case 'adapterFormatFeatures': {
        // The browser says no more than WebGPU's own format table; what a
        // canvas and a sampled texture need is what an app asks this for.
        const f = a.format;
        const filterable = !/(uint|sint|32float|depth|stencil)/.test(f);
        return { json: { ok: { allowedUsages: { copySrc: true, copyDst: true, textureBinding: true, storageBinding: /^(rgba8|rgba16|rgba32|r32|rg32)/.test(f) && !/srgb/.test(f), renderAttachment: !/snorm|^r(g)?11|rgb9e5/.test(f) },
          sampleCounts: [1, 4], filterable, blendable: filterable && !/depth/.test(f), storageReadWrite: /^r32(float|uint|sint)$/.test(f) } } };
      }
      case 'requestDevice': {
        const adapter = obj(a.a);
        try {
          const device = await adapter.requestDevice({ label: a.label, requiredFeatures: a.features,
            // A limit wgpu has and WebGPU does not (the app's wgpu asks for
            // its whole table) is left out rather than refusing the device.
            requiredLimits: Object.fromEntries(a.limits.map(([n, v]) => [limitCamel(n), v]).filter(([n]) => n in adapter.limits)) });
          device.addEventListener('uncapturederror', (e) => note(e.error && e.error.message));
          device.lost.then((l) => { device.krateLost = l.message || l.reason || 'the device was lost'; stats.lost = device.krateLost; });
          devices.set(key(a.h), device);
          put(a.h, device);
          return { json: { ok: { maxBufferSize: device.limits.maxBufferSize } } };
        } catch (e) {
          return { json: { err: { tag: 'unsupported', val: String((e && e.message) || e) } } };
        }
      }
      case 'deviceLostReason': return { json: { ok: (dev && dev.krateLost) || null } };
      case 'poll': {
        const l = lostWith(dev);
        if (l) return l;
        await dev.queue.onSubmittedWorkDone();
        return { json: { ok: true } };
      }
      case 'mapBuffer': {
        const b = obj(a.b);
        stats.maps = stats.maps || {};
        const mk = `${b.label || 'unlabeled'} ${b.size}`;
        stats.maps[mk] = (stats.maps[mk] || 0) + 1;
        try {
          await b.mapAsync(a.mode === 'write' ? GPUMapMode.WRITE : GPUMapMode.READ, a.offset, a.size);
          b.krateMapped = { offset: a.offset, bytes: new Uint8Array(b.getMappedRange(a.offset, a.size)) };
          return { json: { ok: null } };
        } catch (e) {
          return { json: { err: { tag: 'validation', val: String((e && e.message) || e) } } };
        }
      }
      case 'mapReady': {
        const b = obj(a.b);
        if (b.krateMapped) return { json: { ok: true } };
        if (!b.krateMap) return { json: { err: { tag: 'validation', val: 'no map was begun on this buffer' } } };
        if (!a.wait) {
          const settled = await Promise.race([b.krateMap.then(() => true, () => 'failed'), Promise.resolve(false)]);
          if (settled === 'failed') return { json: { err: { tag: 'validation', val: 'the map failed' } } };
          return { json: { ok: settled } };
        }
        try { await b.krateMap; return { json: { ok: true } }; } catch (e) { return { json: { err: { tag: 'validation', val: String((e && e.message) || e) } } }; }
      }
      case 'readMapped': {
        const m = obj(a.b).krateMapped;
        if (!m) return { json: { err: { tag: 'validation', val: 'the buffer is not mapped' } } };
        return { json: { ok: null }, body: m.bytes.slice(a.offset - m.offset, a.offset - m.offset + a.size) };
      }
      case 'createShaderModule': {
        const l = lostWith(dev);
        if (l) return l;
        const module = dev.createShaderModule({ label: a.desc.label, code: a.desc.code });
        const info = await module.getCompilationInfo();
        const messages = info.messages.map((m) => ({ message: m.message, kind: m.type, line: m.lineNum, column: m.linePos, offset: m.offset, length: m.length }));
        const error = messages.find((m) => m.kind === 'error');
        if (error) {
          return { json: { err: { tag: 'shader', val: { message: error.message, line: error.line, column: error.column, offset: error.offset, length: error.length } } } };
        }
        put(a.h, module);
        return { json: { ok: messages } };
      }
      case 'createRenderPipeline':
      case 'createComputePipeline': {
        const l = lostWith(dev);
        if (l) return l;
        const out = await scoped(dev, () => (op === 'createRenderPipeline'
          ? dev.createRenderPipeline(renderPipelineDesc(a.desc))
          : dev.createComputePipeline({ label: a.desc.label, layout: a.desc.layout === undefined ? 'auto' : obj(a.desc.layout), compute: stage(a.desc.stage) })));
        if (out.err) return { json: out };
        put(a.h, out.ok);
        return { json: { ok: null } };
      }
      default: throw new Error(`no gpu question ${op}`);
    }
  }
  function limits(l) {
    const out = [];
    for (const k in l) if (typeof l[k] === 'number') out.push([limitName(k), l[k]]);
    return out;
  }

  return { onBatch, answer, stats };
}
