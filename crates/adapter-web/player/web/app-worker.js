// The app's own thread in a tab (IC-956 Phase 1).
//
// The page judged the bundle, checked that every core module it was handed
// is one of the judged component's own, and asked the person. This worker
// then runs the app: the hub-made jco glue, the verified core modules, the
// Player module (crates/adapter-web) for every rule, and hosts.js between
// them. run() blocks here -- in events.wait on the input ring, in a bridge
// call on the page's answer -- exactly as a desktop app blocks.

import init, { Ui, Grants, Kv } from './krate_web.js';
import { buildImports, AppStopped, liftCopiedListsAsViews } from './hosts.js';
import { workerBridge } from './bridge.js';
import { workerRing } from './ring.js';
import { openSqlDatabase } from './sqldb.js';
import { workerScenes } from './scene3d.js';

const post = (msg, transfer) => self.postMessage(msg, transfer || []);
const now = () => performance.timeOrigin + performance.now();

self.onmessage = async ({ data }) => {
  if (data.t !== 'start') return;
  const marks = { workerStart: now() };
  try {
    // An app with its own database starts downloading SQLite now, beside
    // the Player module, rather than after it: on a phone the download is
    // nearly all of the wait.
    const wantsSql = (data.meta.imports || []).some((n) => /^krate:store\/sql(@|$)/.test(n));
    const sqlUrl = new URL('./sql.wasm', import.meta.url);
    const sqlFetch = wantsSql ? fetch(sqlUrl) : null;
    if (sqlFetch) sqlFetch.catch(() => {});
    const player = await init({ module_or_path: data.playerModule });
    marks.playerReady = now();
    const ui = new Ui(data.scale, data.dark);
    const grants = new Grants(JSON.stringify(data.granted));
    const kv = new Kv(grants.allows('store.kv'));
    for (const [key, value] of data.kv || []) kv.load(key, value);

    // store.sql: only for an app that imports it, so no other app fetches
    // SQLite. Opened before the app runs; a database that cannot start is
    // said on each call rather than leaving the app without the interface.
    const sql = wantsSql
      ? await openSqlDatabase({ url: sqlUrl, granted: grants.allows('store.sql'), image: data.sqlImage, fetched: sqlFetch })
        .catch((e) => ({ startFailed: `the database could not start in this tab (${(e && e.message) || e})` }))
      : null;
    marks.sqlReady = now();

    const ring = workerRing(data.ring);
    // No rows waiting: top past any frame, bottom at 0.
    const ROWS_EMPTY = 0x7fff0000;
    const mergeRows = (cell, top, bottom, height) => {
      // A frame taller than 16 bits of rows is copied whole every time.
      if (height > 0x7fff) { top = 0; bottom = 0xffff; }
      for (;;) {
        const was = Atomics.load(cell, 0);
        const t = Math.min(top, (was >>> 16) & 0x7fff), b = Math.max(bottom, was & 0xffff);
        if (Atomics.compareExchange(cell, 0, was, (t << 16) | b) === was) return;
      }
    };
    const bridge = workerBridge(data.bridge, post);
    const windows = new Map();
    const signal = data.signal ? new Int32Array(data.signal) : null;
    let pendingInputAt;
    const noticed = new Set();

    // A window's frame goes to the page through shared memory: a blocked
    // worker's OffscreenCanvas never reaches the screen (measured in Phase 0).
    //
    // Only the rows a paint changed are copied, and the rows changed since
    // the page last took them ride in one shared word (top << 16 | bottom),
    // merged here and taken there in single atomic steps, so a frame the
    // page never saw still has its rows copied by the one it does see.
    const attachFrame = (id) => {
      const size = ui.frame_size(id);
      if (!size.length) return;
      const [pw, ph, lw, lh] = size;
      const frame = new SharedArrayBuffer(pw * ph * 4);
      const rows = new SharedArrayBuffer(4);
      new Int32Array(rows)[0] = ROWS_EMPTY;
      windows.set(id, { ...(windows.get(id) || {}), frame, pw, ph, rows: new Int32Array(rows) });
      post({ t: 'window', id, frame, pw, ph, lw, lh, rows });
    };
    // What keeps WebKit collecting (K-1408). The app never gives this
    // worker back to its event loop, so JavaScriptCore collects only once
    // enough has been allocated, and it sizes "enough" by all the worker
    // holds, the app's memory included. With the 4 MB copy of every frame
    // gone, the few KB each frame still leaves (the glue's bookkeeping) piled
    // up: with an app holding 200 MB, the tab's footprint went from 330 MB
    // to 930 MB in eleven minutes, never collected. A 4 MB buffer made and
    // dropped every tenth present -- never written, so it costs no real
    // memory -- counts toward that threshold: the same app stayed under
    // 400 MB for five minutes (pixels-memory-proof.mjs). Chromium collects
    // either way.
    let presents = 0;
    let nudge = null;
    const present = () => {
      presents += 1;
      if (presents % 10 === 0) nudge = new ArrayBuffer(4 << 20);
      for (const [id, w] of windows) {
        if (!ui.render(id)) continue;
        const [top = 0, bottom = w.ph] = ui.frame_rows(id);
        const start = top * w.pw * 4;
        const view = new Uint8Array(player.memory.buffer, ui.frame_ptr(id) + start, (bottom - top) * w.pw * 4);
        new Uint8Array(w.frame, start, view.length).set(view);
        mergeRows(w.rows, top, bottom, w.ph);
        // The page wakes on this counter (Atomics.waitAsync) rather than on
        // the message below, which Chromium hands the page only at its next
        // rendering opportunity: ~9 ms of every click (measured).
        let seq = 0;
        if (signal) {
          Atomics.store(signal, 1, Number(id));
          seq = Atomics.add(signal, 0, 1) + 1;
          Atomics.notify(signal, 0);
        }
        // ?probe=1 (the proofs): what is on screen rides with the frame.
        const screen = data.probe ? ui.on_screen(id) : undefined;
        // Where the text fields are, when that changed: on a phone the page
        // raises the keyboard inside the tap that lands on one, and on a
        // computer a click on one gives the hidden field the focus, where
        // dictation and an input method put their text (K-1299).
        let fields;
        {
          const r = Array.from(ui.text_rects(id));
          const key = r.join(',');
          if (key !== w.fieldsKey) { w.fieldsKey = key; fields = r; }
        }
        // And where the caret of the focused one is, for an input method.
        let caret;
        if (ui.text_focused(id)) {
          const c = Array.from(ui.text_caret(id));
          const key = c.join(',');
          if (key !== w.caretKey) { w.caretKey = key; caret = c; }
        }
        post({ t: 'frame', id, seq, inputAt: pendingInputAt, paintedAt: now(), screen, fields, caret });
        pendingInputAt = undefined;
      }
    };

    const host = {
      meta: data.meta,
      ui, grants, kv, ring, bridge, sql,
      args: data.args,
      storeKey: data.storeKey,
      // store.org: on, not-org or unsupported, as the page found it.
      org: data.org,
      // What this browser has of the device's senses (IC-974), as the page
      // found it: a worker cannot see geolocation itself.
      senses: data.senses,
      // Whether it has Web Serial and WebUSB, and the USB models the person
      // allowed (IC-992, devices.js).
      devices: data.devices,
      sleepCell: new Int32Array(new SharedArrayBuffer(4)),
      // Sound: the page's shared stats and command ring (audio.js), and the
      // streams and sounds this run makes, posted to the page.
      audio: data.audio,
      audioPost: (msg, transfer) => post({ t: 'audio', ...msg }, transfer),
      output: (fd, text) => post({ t: 'out', fd, text }),
      notice: (iface, fname) => {
        const key = `${iface}#${fname}`;
        if (noticed.has(key)) return;
        noticed.add(key);
        post({ t: 'notice', iface, fname });
      },
      inputAt: (at) => { if (at !== undefined && pendingInputAt === undefined) pendingInputAt = at; },
      present,
      // The window the app asked for, unless the tab is smaller: then the
      // tab's size, as a phone does (the app hears it as its size).
      // On a phone, the whole screen.
      fit: (width, height) => (data.fill ? { width: Math.max(1, data.avail.width), height: Math.max(1, data.avail.height) } : {
        width: Math.max(1, Math.min(width, data.avail.width)),
        height: Math.max(1, Math.min(height, data.avail.height)),
      }),
      onWindow: (id, title, asked) => {
        windows.set(id, { asked });
        post({ t: 'title', title });
        attachFrame(id);
        if (marks.firstWindow === undefined) marks.firstWindow = now();
      },
      onResized: (id) => attachFrame(id),
      onClose: (id) => { windows.delete(id); post({ t: 'closed', id }); },
      onTitle: (title) => post({ t: 'title', title }),
      resize: (id, width, height) => {
        data.avail = { width, height };
        const w = windows.get(id);
        const asked = (w && w.asked) || { width, height };
        // A phone gives a window the whole screen, whatever size it asked
        // for on a computer: there is nothing else to show around it.
        const fit = data.fill ? { width, height } : { width: Math.min(asked.width, width), height: Math.min(asked.height, height) };
        const [, , lw, lh] = ui.frame_size(id);
        if (fit.width === lw && fit.height === lh) return;
        ui.set_size(id, fit.width, fit.height, true);
        attachFrame(id);
      },
      // What window `id` shows now, for printing it (krate:ui/print): its
      // last painted frame, RGBA, after any change is painted. Null for a
      // window that is not the app's.
      capture: (id) => {
        present();
        const size = ui.frame_size(id);
        const ptr = size.length ? ui.frame_ptr(id) : 0;
        if (!ptr) return null;
        const [pw, ph, lw, lh] = size;
        return { width: pw, height: ph, logicalWidth: lw, logicalHeight: lh, rgba: new Uint8Array(player.memory.buffer, ptr, pw * ph * 4).slice() };
      },
      screen: (id) => {
        const size = ui.frame_size(id);
        return { width: size[2] || data.avail.width, height: size[3] || data.avail.height, touch: data.touch, safe: data.safe };
      },
      setSafe: (safe, fill) => { data.safe = safe; if (fill !== undefined) data.fill = fill; },
      textEntry: (on) => post({ t: 'text-entry', on }),
      // krate:ui/composition: where the app's own caret is, and a word the
      // app took or dropped.
      caretAt: (caret) => post({ t: 'caret', caret }),
      wordEnded: () => post({ t: 'word-ended' }),
      // The Player module's memory, for handing a scene's vertices over.
      memory: () => player.memory.buffer,
      // krate:gfx/scene3d: whether the page has WebGPU, and the way to it.
      scenes: data.scene3d
        ? { gpu: data.scene3d.ok, why: data.scene3d.why, ...workerScenes({ memory: data.scene3d.memory, post }) }
        : null,
      // krate:gpu: what the page found, its pacing cell, and the way to it.
      gpu: data.gpu ? { facts: data.gpu.facts, memory: data.gpu.memory, post } : null,
      // The app's own files and the folders the person picks (IC-1010):
      // the file worker, called over its own bridge on a port of its own.
      fs: data.fs ? workerBridge(data.fs.memory, (msg, transfer) => data.fs.port.postMessage(msg, transfer || [])) : null,
      // Mouse-look (IC-1010): motion, held and wanted, shared with the page.
      pointerLock: data.pointerLock ? new Int32Array(data.pointerLock) : null,
      // The bundle's assets/ (krate:resources/assets), read by the page.
      assets: data.assets || null,
      lockPointer: (on) => post({ t: 'pointer-lock', on }),
    };
    // ?profile3d=1 (the proofs): every import timed (hosts.js profileImports).
    if (data.profile3d) host.meta = { ...host.meta, profile3d: true };
    const imports = buildImports(host);

    // The glue the hub made at publish, and the core modules the page
    // checked against the judgement; nothing else is compiled. A frame an
    // app hands draw-pixels reaches the Player as a view of the app's
    // memory, not a new 4 MB copy every frame (K-1408, hosts.js).
    const { glue: glueText, views } = liftCopiedListsAsViews(data.glue);
    const glueUrl = URL.createObjectURL(new Blob([glueText], { type: 'text/javascript' }));
    const glue = await import(glueUrl);
    marks.glueLoaded = now();
    const compiled = new Map();
    for (const [name, bytes] of data.modules) compiled.set(name, WebAssembly.compile(bytes));
    const getCoreModule = (name) => {
      const m = compiled.get(name);
      if (!m) throw new Error(`the app asked for ${name}, which is not one of its judged modules`);
      return m;
    };
    const app = await glue.instantiate(getCoreModule, imports);
    marks.instantiated = now();
    post({ t: 'marks', marks, views });
    const run = app.run || (app['krate:app/run'] && app['krate:app/run'].run);
    const code = run();
    // A file the app wrote and still held is let go of with the app.
    host.closeFiles();
    present();
    post({ t: 'exit', code });
  } catch (e) {
    const stopped = e instanceof AppStopped;
    post({ t: 'trap', message: String((e && e.message) || e), stopped, stack: e && e.stack });
  }
};
