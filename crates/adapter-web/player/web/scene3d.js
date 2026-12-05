// krate:gfx/scene3d in a tab: the page's half (WebGPU).
//
// The app's worker decides everything a scene is -- the camera, which
// triangles survive, the vertex layout, the lighting, the opaque-then-
// blended order -- with the desktop GPU backend's own Rust
// (crates/scene3d-frame, in the Player module). What reaches this file is a
// finished frame: one vertex buffer, where the blended vertices start, the
// clear colour and the uniform block. This file draws it with the same two
// shaders the desktop's wgpu draws with (scene.wgsl, shadow.wgsl, handed
// over by the Player module), on a canvas laid UNDER the window's frame.
// The frame is transparent over the scene's widget, so the 3D shows through
// and the app's HUD above it stays on top.
//
// Why on the page and not in the worker: a Krate app's worker never returns
// to its event loop (run() blocks in events.wait), and WebGPU needs one --
// promises for the adapter and device, and a task boundary to put a canvas
// on screen (Phase 0 measured a blocked worker's OffscreenCanvas never
// reaching the page). The page's thread is free: the app's own work, the UI
// painter included, is all in the worker.
//
// Pacing, as a double-buffered vsynced present on a computer: the worker
// may be one frame ahead (after posting frame n it waits until the page has
// drawn n-1, `done` in shared memory), and the page draws one frame per
// display refresh, in order, never skipping one. Measured both other ways
// (drift, auto, 1248x684): drawing only the newest frame let a third of the
// app's frames be replaced unseen (WebKit 242 of 839), and allowing no
// frame in flight cost the deadline now and then (58.2 fps in WebKit, 59.1
// in Chromium, against 59.6 and 59.9 with one ahead).

/// What the page can offer a scene: WebGPU or the words why not.
export async function gpuFacts() {
  if (!('gpu' in navigator) || !navigator.gpu) {
    return { ok: false, why: 'This browser has no WebGPU, which 3D in a tab needs. Open the app in a current Chrome, Edge or Safari, or in Krate on a computer.' };
  }
  try {
    const adapter = await navigator.gpu.requestAdapter({ powerPreference: 'high-performance' });
    if (!adapter) return { ok: false, why: 'This browser has WebGPU but no graphics adapter for it here. Open the app in Krate on a computer.' };
    return { ok: true, adapter };
  } catch (e) {
    return { ok: false, why: `WebGPU did not start in this tab (${(e && e.message) || e}).` };
  }
}

export function makeSceneMemory() {
  // [0]: the newest frame the page has drawn.
  return new SharedArrayBuffer(4);
}

/// The page's scenes. `host` is the element the canvases go in (the window
/// frame, positioned), `under` the window's 2D canvas they sit beneath.
export function pageScenes({ facts, memory, host, under, report, info }) {
  const done = new Int32Array(memory);
  const scenes = new Map();
  const stats = { frames: 0, queued: 0, gpuMs: [], drawMs: [], lastError: null };
  if (report) report.scene3d = stats;
  let device = null;
  let shared = null; // pipelines, samplers, the shadow map: one set per device
  let format = null;
  let pending = false;

  const ready = (async () => {
    if (!facts || !facts.ok) return false;
    device = await facts.adapter.requestDevice({
      requiredLimits: { maxTextureArrayLayers: Math.min(256, facts.adapter.limits.maxTextureArrayLayers) },
    });
    device.addEventListener('uncapturederror', (e) => {
      stats.lastError = String((e.error && e.error.message) || e.error);
      (stats.errors = stats.errors || []).push(stats.lastError);
    });
    device.lost.then((l) => { stats.lost = l.message || l.reason || 'lost'; });
    format = navigator.gpu.getPreferredCanvasFormat();
    shared = build(device, format, info);
    return true;
  })().catch((e) => { stats.lastError = String((e && e.message) || e); return false; });

  function sceneOf(id) {
    let s = scenes.get(id);
    if (s) return s;
    const canvas = document.createElement('canvas');
    canvas.className = 'scene3d';
    canvas.setAttribute('aria-hidden', 'true');
    host.insertBefore(canvas, under);
    s = { id, canvas, context: null, layers: [], atlas: null, atlasLayers: 0, depth: null, size: [0, 0],
      verts: null, vertBytes: 0, uniform: null, shadowUniform: null, bind: null, queue: [] };
    scenes.set(id, s);
    return s;
  }

  function onMessage(msg) {
    if (msg.t === 'scene-texture') {
      const s = sceneOf(msg.scene);
      s.layers[msg.layer] = new Uint8Array(msg.pixels);
      s.atlasDirty = true;
    } else if (msg.t === 'scene-frame') {
      const s = sceneOf(msg.scene);
      s.queue.push(msg);
      stats.queued = Math.max(stats.queued, s.queue.length);
      if (!pending) { pending = true; requestAnimationFrame(drawAll); }
    }
  }

  async function drawAll() {
    pending = false;
    if (!(await ready)) return;
    let newest = 0;
    let more = false;
    for (const s of scenes.values()) {
      const f = s.queue.shift();
      if (!f) continue;
      more = more || s.queue.length > 0;
      const t0 = performance.now();
      try { draw(s, f); } catch (e) { stats.lastError = String((e && e.message) || e); }
      stats.drawMs.push(performance.now() - t0);
      if (stats.drawMs.length > 600) stats.drawMs.shift();
      stats.frames += 1;
      // The worker's side of this frame: the scene made ready (vertices
      // built and copied), the window's frame painted, and the whole loop
      // since its last present -- the app's own work and the wait included.
      if (f.spent) {
        (stats.worker = stats.worker || []).push([...f.spent, f.waited]);
        if (stats.worker.length > 600) stats.worker.shift();
      }
      stats.triangles = f.frame[6] / 3;
      stats.size = [f.frame[4], f.frame[5]];
      newest = Math.max(newest, f.seq);
    }
    if (newest) {
      Atomics.store(done, 0, newest);
      Atomics.notify(done, 0);
    }
    if (more && !pending) { pending = true; requestAnimationFrame(drawAll); }
  }

  function draw(s, f) {
    const n = f.frame; // Float32Array: rect, size, counts, clear, uniform
    const [x, y, lw, lh, pw, ph, count, blendFrom] = n;
    const clear = [n[8], n[9], n[10], n[11]];
    const uniform = n.subarray(12, 12 + info.uniformBytes / 4);
    const c = s.canvas;
    if (c.width !== pw || c.height !== ph) { c.width = pw; c.height = ph; }
    c.style.left = `${x}px`; c.style.top = `${y}px`;
    c.style.width = `${lw}px`; c.style.height = `${lh}px`;
    if (!s.context) {
      s.context = c.getContext('webgpu');
      s.context.configure({ device, format, alphaMode: 'opaque' });
    }
    if (!s.depth || s.size[0] !== pw || s.size[1] !== ph) {
      if (s.depth) s.depth.destroy();
      s.depth = device.createTexture({ size: [pw, ph], format: 'depth32float', usage: GPUTextureUsage.RENDER_ATTACHMENT });
      s.size = [pw, ph];
    }
    if (!s.uniform) {
      s.uniform = device.createBuffer({ size: info.uniformBytes, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
      s.shadowUniform = device.createBuffer({ size: 64, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
      s.shadowBind = device.createBindGroup({ layout: shared.shadowLayout, entries: [{ binding: 0, resource: { buffer: s.shadowUniform } }] });
    }
    ensureAtlas(s);
    device.queue.writeBuffer(s.uniform, 0, uniform);
    // The light's matrix is the block's floats 40..56 (light_view_proj).
    device.queue.writeBuffer(s.shadowUniform, 0, uniform.subarray(40, 56));
    const bytes = f.verts.byteLength;
    if (bytes > s.vertBytes) {
      if (s.verts) s.verts.destroy();
      // Grown with room to spare, so a scene whose size wobbles from frame
      // to frame does not make a new buffer each time.
      s.vertBytes = Math.max(4096, Math.ceil(bytes * 1.25 / 4) * 4);
      s.verts = device.createBuffer({ size: s.vertBytes, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST });
    }
    if (bytes) device.queue.writeBuffer(s.verts, 0, f.verts, 0, bytes);

    const encoder = device.createCommandEncoder({ label: 'scene3d frame' });
    // The shadow pass first, cleared even when shadows are off: a stale map
    // would shadow the scene with whatever was there last (scene3d-gpu).
    {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: { view: shared.shadowView, depthClearValue: 1, depthLoadOp: 'clear', depthStoreOp: 'store' },
      });
      if (uniform[56] > 0 && blendFrom > 0) {
        pass.setPipeline(shared.shadowPipeline);
        pass.setBindGroup(0, s.shadowBind);
        pass.setVertexBuffer(0, s.verts);
        pass.draw(blendFrom, 1, 0, 0);
      }
      pass.end();
    }
    {
      const pass = encoder.beginRenderPass({
        colorAttachments: [{
          view: s.context.getCurrentTexture().createView(),
          clearValue: { r: clear[0], g: clear[1], b: clear[2], a: clear[3] },
          loadOp: 'clear', storeOp: 'store',
        }],
        depthStencilAttachment: { view: s.depth.createView(), depthClearValue: 1, depthLoadOp: 'clear', depthStoreOp: 'store' },
      });
      if (count > 0) {
        pass.setBindGroup(0, s.bind);
        pass.setVertexBuffer(0, s.verts);
        if (blendFrom > 0) { pass.setPipeline(shared.opaque); pass.draw(blendFrom, 1, 0, 0); }
        if (blendFrom < count) { pass.setPipeline(shared.blend); pass.draw(count - blendFrom, 1, blendFrom, 0); }
      }
      pass.end();
    }
    device.queue.submit([encoder.finish()]);
    if (report && report.scene3dGpuTiming) {
      const t = performance.now();
      device.queue.onSubmittedWorkDone().then(() => {
        stats.gpuMs.push(performance.now() - t);
        if (stats.gpuMs.length > 600) stats.gpuMs.shift();
      });
    }
  }

  /// The texture array, rebuilt when a texture arrived: every layer the
  /// same size (scaled in the worker, as on desktop), one white layer when
  /// the scene has none, so the shader always has an array to sample.
  function ensureAtlas(s) {
    if (s.atlas && !s.atlasDirty) return;
    const edge = info.layerEdge;
    const count = Math.max(1, s.layers.length);
    const atlas = device.createTexture({
      size: [edge, edge, count], format: 'rgba8unorm',
      usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
    });
    const encoder = device.createCommandEncoder();
    let copied = false;
    for (let layer = 0; layer < count; layer++) {
      const pixels = s.layers[layer];
      if (pixels) {
        device.queue.writeTexture({ texture: atlas, origin: [0, 0, layer] }, pixels, { bytesPerRow: edge * 4, rowsPerImage: edge }, [edge, edge, 1]);
        // Written once: the GPU keeps it from here.
        s.layers[layer] = true;
      } else if (s.layers[layer] === true && s.atlas && layer < s.atlasLayers) {
        encoder.copyTextureToTexture({ texture: s.atlas, origin: [0, 0, layer] }, { texture: atlas, origin: [0, 0, layer] }, [edge, edge, 1]);
        copied = true;
      } else {
        device.queue.writeTexture({ texture: atlas, origin: [0, 0, layer] }, shared.white, { bytesPerRow: edge * 4, rowsPerImage: edge }, [edge, edge, 1]);
      }
    }
    if (copied) device.queue.submit([encoder.finish()]);
    const old = s.atlas;
    s.atlas = atlas;
    s.atlasLayers = count;
    s.atlasDirty = false;
    if (old) device.queue.onSubmittedWorkDone().then(() => old.destroy());
    s.bind = device.createBindGroup({
      layout: shared.layout,
      entries: [
        { binding: 0, resource: { buffer: s.uniform } },
        { binding: 1, resource: atlas.createView({ dimension: '2d-array', baseArrayLayer: 0, arrayLayerCount: count }) },
        { binding: 2, resource: shared.sampler },
        { binding: 3, resource: shared.shadowView },
        { binding: 4, resource: shared.shadowSampler },
      ],
    });
  }

  return { onMessage, ready, stats, done };
}

/// The pipelines, samplers and shadow map, as crates/scene3d-gpu builds
/// them, for a canvas of `format`.
function build(device, format, info) {
  const shader = device.createShaderModule({ label: 'scene3d', code: info.scene });
  const shadowShader = device.createShaderModule({ label: 'scene3d shadow', code: info.shadow });
  const layout = device.createBindGroupLayout({
    entries: [
      { binding: 0, visibility: GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, buffer: { type: 'uniform' } },
      { binding: 1, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'float', viewDimension: '2d-array' } },
      { binding: 2, visibility: GPUShaderStage.FRAGMENT, sampler: { type: 'filtering' } },
      { binding: 3, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'depth', viewDimension: '2d' } },
      { binding: 4, visibility: GPUShaderStage.FRAGMENT, sampler: { type: 'comparison' } },
    ],
  });
  // The vertex as crates/scene3d-frame lays it out (Vertex, repr(C)).
  const vertexLayout = {
    arrayStride: info.stride,
    stepMode: 'vertex',
    attributes: [
      { shaderLocation: 0, offset: 0, format: 'float32x3' },
      { shaderLocation: 1, offset: 12, format: 'float32x3' },
      { shaderLocation: 2, offset: 24, format: 'float32x2' },
      { shaderLocation: 3, offset: 32, format: 'float32x4' },
      { shaderLocation: 4, offset: 48, format: 'uint32' },
      { shaderLocation: 5, offset: 52, format: 'float32x3' },
      { shaderLocation: 6, offset: 64, format: 'uint32' },
    ],
  };
  const alphaBlend = {
    color: { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha', operation: 'add' },
    alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
  };
  const pipelineLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });
  // Culling is the worker's, by the sign of the screen area, as on desktop.
  const pipeline = (blended) => device.createRenderPipeline({
    label: blended ? 'scene3d blended' : 'scene3d opaque',
    layout: pipelineLayout,
    vertex: { module: shader, entryPoint: 'vs_main', buffers: [vertexLayout] },
    fragment: { module: shader, entryPoint: 'fs_main', targets: [{ format, blend: alphaBlend, writeMask: GPUColorWrite.ALL }] },
    primitive: { topology: 'triangle-list', cullMode: 'none' },
    depthStencil: { format: 'depth32float', depthWriteEnabled: !blended, depthCompare: 'less' },
  });
  const shadowLayout = device.createBindGroupLayout({
    entries: [{ binding: 0, visibility: GPUShaderStage.VERTEX, buffer: { type: 'uniform' } }],
  });
  const shadowPipeline = device.createRenderPipeline({
    label: 'scene3d shadow',
    layout: device.createPipelineLayout({ bindGroupLayouts: [shadowLayout] }),
    vertex: { module: shadowShader, entryPoint: 'vs_main', buffers: [vertexLayout] },
    primitive: { topology: 'triangle-list', cullMode: 'none' },
    depthStencil: { format: 'depth32float', depthWriteEnabled: true, depthCompare: 'less' },
  });
  const shadowMap = device.createTexture({
    size: [info.shadowEdge, info.shadowEdge], format: 'depth32float',
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING,
  });
  return {
    layout,
    opaque: pipeline(false),
    blend: pipeline(true),
    shadowLayout,
    shadowPipeline,
    shadowView: shadowMap.createView(),
    sampler: device.createSampler({ addressModeU: 'repeat', addressModeV: 'repeat', addressModeW: 'repeat', magFilter: 'linear', minFilter: 'linear' }),
    shadowSampler: device.createSampler({ addressModeU: 'clamp-to-edge', addressModeV: 'clamp-to-edge', addressModeW: 'clamp-to-edge', magFilter: 'linear', minFilter: 'linear', compare: 'less-equal' }),
    white: new Uint8Array(info.layerEdge * info.layerEdge * 4).fill(255),
  };
}

/// The worker's half: post a presented frame, then wait for the page to
/// have drawn the one before it (or 250 ms, so a hidden tab whose animation
/// frames stop does not stop the app for good).
export function workerScenes({ memory, post }) {
  const done = new Int32Array(memory);
  let seq = 0;
  // How long the last present waited for the page, sent with the next.
  let waited = 0;
  return {
    frame(msg, transfer) {
      seq += 1;
      post({ t: 'scene-frame', seq, waited, ...msg }, transfer);
      const want = seq - 1;
      const start = performance.now();
      const until = start + 250;
      for (;;) {
        const have = Atomics.load(done, 0);
        if (have >= want) break;
        const left = until - performance.now();
        if (left <= 0) break;
        Atomics.wait(done, 0, have, left);
      }
      waited = performance.now() - start;
    },
    refused(why) {
      post({ t: 'scene-refused', why });
    },
    texture(scene, layer, pixels) {
      post({ t: 'scene-texture', scene, layer, pixels: pixels.buffer }, [pixels.buffer]);
    },
  };
}
