// Krate's host interfaces for an app in a browser tab (IC-956 Phase 1).
//
// Runs in the app's Web Worker, beside the app. Every rule that decides
// something -- the widget tree, layout, focus, scroll, the consent words,
// the grants, the net.connect judgement, the store's bounds -- is the
// desktop's own Rust, compiled into the Player module (crates/adapter-web);
// this file only moves values between jco's JavaScript shapes and it.
//
// jco's shapes: a u64 is a BigInt, an option is the value or undefined, a
// variant is {tag, val}, an enum is its case name, a record's fields are
// camelCase, and a failed `result` is a thrown object carrying `payload`.
//
// Anything the tab has no equivalent for is answered by the refusal table
// the hub made at publish (web.json `refusals`): the function's own error
// case, in words that say to open the app in Krate, or a neutral answer
// where the function has no error channel. The page shows the person a
// line saying so, once per thing.

import { workerAudio, makeAudioMemory } from './audio.js';
import { workerGpu } from './gpu.js';

export class HostError extends Error {
  constructor(payload, words) {
    super(words || (typeof payload === 'object' ? JSON.stringify(payload) : String(payload)));
    this.payload = payload;
  }
}

/// Thrown to end the app with words (a trap), e.g. a denied clock read,
/// which traps on desktop too.
export class AppStopped extends Error {}

const camel = (name) => name.replace(/-([a-z0-9])/g, (_, c) => c.toUpperCase());
const bare = (iface) => iface.replace(/@[^@/]*$/, '');

/// K-1408: the imports whose bytes this file copies before it returns and
/// keeps nothing of. jco hands every list<u8> to a host as a copy of the
/// app's memory (`memory.buffer.slice`, a new ArrayBuffer per call); a game
/// that draws its whole 1366x748 frame with draw-pixels made 4 MB of garbage
/// a frame, and WebKit collected it late enough to hold 2 GB. For these
/// functions the copy is pointless: the Player module (wasm-bindgen's
/// Vec<u8> / &[u8], passArray8ToWasm0) or the code here copies the bytes the
/// moment they arrive, so they are handed over as a view of the app's memory
/// instead.
///
/// A view is only safe while the app's memory cannot grow (growing detaches
/// the buffer under it) and only if the host keeps nothing of it. The app is
/// stopped inside the import while the host runs; its memory grows only by
/// the app's own code or the glue's realloc, which liftCopiedListsAsViews
/// checks the glue does not reach before the host returns. Keeping is what
/// this list is for: a host that queues the bytes or transfers their buffer
/// (krate:gpu write-buffer, which posts `data.buffer` to the page) must
/// never be here, or the app's own memory would be the thing sent away.
/// Add a function only after reading its host down to the copy.
const COPIED_AT_ONCE = new Map([
  // ui.c_pixels / c_sprite: Vec<u8> into the Player module.
  ['krate:gfx/canvas2d', ['draw-pixels', 'draw-pixels-round', 'draw-sprite']],
  // ui.c_keep: Vec<u8>.
  ['krate:gfx/canvas-images', ['keep']],
  // ui.s_upload: &[u8], copied in before the texture is taken out.
  ['krate:gfx/scene3d', ['upload-texture']],
  // ui.set_image: Vec<u8>.
  ['krate:ui/image', ['set-pixels']],
  // File.write: this.buf.set(bytes) or bytes.slice() before anything else.
  ['krate:fs/files', ['[method]file.write']],
  // send: message.val.slice() before it is transferred to the page.
  ['krate:net/ws', ['send']],
]);

const SLICE_LIFT = /var (\w+) = new Uint8Array\((memory\d+)\.buffer\.slice\((\w+), \3 \+ (\w+) \* 1\)\);/g;

/// The glue with each list<u8> an import in COPIED_AT_ONCE is handed lifted
/// as a view of the app's memory rather than a copy of it, and the imports
/// that were changed. Anything that does not read exactly as checked below
/// is left as jco made it, so a glue from another jco only costs the copy.
export function liftCopiedListsAsViews(glue) {
  const views = [];
  let out = '';
  let at = 0;
  for (const m of glue.matchAll(/const (_trampoline\d+) = (async )?function\s*\(/g)) {
    const end = glue.indexOf(`${m[1]}.fnName = `, m.index);
    if (end < 0 || m[2]) continue;
    const changed = viewsIn(glue.slice(m.index, end));
    if (!changed) continue;
    out += glue.slice(at, m.index) + changed.text;
    at = end;
    views.push(changed.name);
  }
  return { glue: out + glue.slice(at), views };
}

/// One trampoline with its lists lifted as views, or null to leave it as
/// it is.
function viewsIn(block) {
  const call = /\[iface="([^"]+)", function="([^"]+)"\] \[Instruction::CallInterface\]/.exec(block);
  if (!call) return null;
  const iface = bare(call[1]);
  if (!(COPIED_AT_ONCE.get(iface) || []).includes(call[2])) return null;
  // From the lift to the host's answer: synchronous, and never into the app
  // (its realloc, its exports) nor growing its memory.
  const host = block.indexOf('_trackHostOperation(');
  const answered = block.indexOf('ret = hostRet', host);
  if (host < 0 || answered < 0) return null;
  if (/\bawait\b|realloc|\bexports\d*\b|\.grow\(/.test(block.slice(0, answered))) return null;
  const names = [];
  const lifted = block.slice(0, host).replace(SLICE_LIFT, (_, name, memory, ptr, len) => {
    names.push(name);
    return `var ${name} = new Uint8Array(${memory}.buffer, ${ptr}, ${len} * 1);`;
  });
  // The view is the host's alone: nothing after its answer reads it again.
  const after = block.slice(answered);
  if (!names.length || names.some((name) => new RegExp(`\\b${name}\\b`).test(after))) return null;
  return { text: lifted + block.slice(host), name: `${iface}#${call[2]}` };
}

/// u64 fields cross into the Player module as strings.
export const toJson = (value) =>
  JSON.stringify(value, (_, v) => (typeof v === 'bigint' ? v.toString() : v));

/// One answer from the Player module: the value, or throw the WIT error.
function unwrap(text) {
  const answer = JSON.parse(text);
  if (Object.prototype.hasOwnProperty.call(answer, 'err')) throw new HostError(answer.err);
  return answer.ok;
}

/// u64 fields of the events the Player module emits, by event case.
function liftEvent(e) {
  const big = (v) => (v === null || v === undefined ? undefined : BigInt(v));
  switch (e.tag) {
    case 'close-requested':
    case 'redraw-requested':
    case 'action':
      return { tag: e.tag, val: BigInt(e.val) };
    case 'focus-changed':
      return { tag: e.tag, val: big(e.val) };
    case 'pointer':
    case 'wheel':
    case 'key':
      return { tag: e.tag, val: { ...e.val, window: BigInt(e.val.window), widget: big(e.val.widget),
        button: e.val.button === null ? undefined : e.val.button } };
    case 'text-changed':
      return { tag: e.tag, val: { ...e.val, window: BigInt(e.val.window), widget: BigInt(e.val.widget) } };
    default:
      return e;
  }
}

const OPEN_IN_KRATE = 'This works in Krate on a computer, not in a browser tab yet. Open the app in Krate to use it.';

/// What the hub's table says to answer for a function the tab lacks.
function refusalStub(iface, fname, shape, notice) {
  return (...args) => {
    notice(iface, fname);
    if (!shape || shape.trap) {
      throw new AppStopped(`${bare(iface)}.${fname}: ${OPEN_IN_KRATE}`);
    }
    if (shape.throw === 'variant') {
      throw new HostError(shape.words ? { tag: shape.case, val: OPEN_IN_KRATE } : { tag: shape.case }, OPEN_IN_KRATE);
    }
    if (shape.throw === 'enum') throw new HostError(shape.case, OPEN_IN_KRATE);
    if (shape.throw === 'string') throw new HostError(OPEN_IN_KRATE, OPEN_IN_KRATE);
    if (shape.throw === 'unit') throw new HostError(undefined, OPEN_IN_KRATE);
    if (shape.bigint) return 0n;
    return shape.value === null ? undefined : shape.value;
  };
}

/// Build the import object jco's `instantiate` takes.
///
/// ctx: { meta, ui, grants, kv, ring, bridge, args, output, notice,
///        present, onWindow, onTitle, screen, sleepCell, audio, audioPost }
export function buildImports(ctx) {
  const { ui, grants, kv, ring, bridge } = ctx;
  const allows = (cap) => grants.allows(cap);
  const need = (cap, words) => {
    if (!allows(cap)) throw new AppStopped(`${words} (this app was not allowed ${cap})`);
  };

  // ---------------------------------------------------------------- io
  const decoders = new Map();
  const write = (fd, bytes) => {
    if (!decoders.has(fd)) decoders.set(fd, new TextDecoder());
    ctx.output(fd, decoders.get(fd).decode(bytes, { stream: true }));
  };
  class OutputStream {
    constructor(fd) { this.fd = fd; }
    write(bytes) { write(this.fd, bytes); return bytes.length; }
    writeAll(bytes) { write(this.fd, bytes); }
    flush() {}
  }
  // A tab has no terminal to type into: stdin is closed, as when a desktop
  // app is run with nothing piped in.
  class InputStream {
    read() { throw new HostError({ tag: 'closed' }); }
    readToString() { return ''; }
  }

  // --------------------------------------------------------------- input
  // Events the page makes rather than the ui host: a dropped file, a hover.
  const fileEvents = [];
  // The person's own Cmd/Ctrl+C or X: for a moment after it the app may
  // put text on the clipboard once without ui.clipboard:write, as the
  // desktop allows (K-1190). The browser still decides: Safari refuses a
  // write that is not inside the keystroke itself, and a cut then keeps
  // its text.
  let copyKeyAt = 0;
  const isCopyKey = (r) => (r.mods & (2 | 8)) !== 0 && (r.mods & 4) === 0 && /^[cx]$/i.test(r.key);
  const takeCopyKey = () => {
    const fresh = Date.now() - copyKeyAt < 1000;
    copyKeyAt = 0;
    return fresh;
  };
  // The word an input method is composing for an app that draws it itself
  // (krate:ui/composition, IC-1020). `drawn` once the app gave its caret;
  // `wake` when the word changed since the app last waited.
  const compose = { drawn: false, word: undefined, wake: false, caret: '' };
  const composed = (r) => {
    // The page counts in UTF-16 units; the app is told bytes.
    const bytes = (to) => new TextEncoder().encode(r.text.slice(0, to)).length;
    compose.word = r.text ? { text: r.text, start: bytes(r.start), end: bytes(Math.max(r.start, r.end)) } : undefined;
    compose.wake = true;
  };
  // Apply one record from the page's ring to the ui host.
  const apply = (r) => {
    const w = r.window;
    switch (r.type) {
      case 'down': ui.pointer(w, r.x, r.y, r.button, true, r.mods); ctx.inputAt(r.at); break;
      case 'up': ui.pointer(w, r.x, r.y, r.button, false, r.mods); break;
      case 'move': ui.pointer_moved(w, r.x, r.y); break;
      case 'leave': ui.pointer_left(w); break;
      case 'wheel': ui.wheel(w, r.x, r.y, r.dx, r.dy, r.mods); ctx.inputAt(r.at); break;
      case 'touch': ui.touch(w, r.phase, r.finger, r.x, r.y); if (r.phase !== 'move') ctx.inputAt(r.at); break;
      case 'key':
        ui.key(w, r.key, r.pressed, r.mods, r.text);
        if (r.pressed) { ctx.inputAt(r.at); if (isCopyKey(r)) copyKeyAt = Date.now(); }
        break;
      case 'text': ui.text(w, r.text); ctx.inputAt(r.at); break;
      case 'compose': composed(r); ctx.inputAt(r.at); break;
      case 'under': ui.composing(w, r.count); break;
      case 'close': ui.close_requested(w); break;
      case 'resize': if (r.safe) ctx.setSafe(r.safe, r.fill); ctx.resize(w, r.width, r.height); break;
      case 'theme': ui.theme(r.dark); break;
      case 'blur': ui.blurred(); break;
      // A file dropped on the app, or a drag over it: the page already
      // judged the drop by the app's ui.dropzone grant and made the token.
      case 'drop': fileEvents.push({ tag: 'file-dropped', val: { name: r.name, token: r.token } }); ctx.inputAt(r.at); break;
      case 'hover': fileEvents.push({ tag: 'file-hovering', val: Boolean(r.over) }); break;
      default: break;
    }
  };
  const drain = () => {
    for (let r = ring.take(0); r; r = ring.take(0)) apply(r);
  };
  // The app takes the word as it stands; the page's field forgets it.
  const takeWord = () => {
    const word = compose.word;
    if (!word) return '';
    compose.word = undefined;
    ctx.wordEnded();
    return word.text;
  };
  const nextEvent = () => {
    if (fileEvents.length) return fileEvents.shift();
    const e = ui.next_event();
    return e === undefined ? undefined : liftEvent(JSON.parse(e));
  };

  // ---------------------------------------------------------------- http
  const methods = { get: 'GET', post: 'POST', put: 'PUT', delete: 'DELETE', patch: 'PATCH', head: 'HEAD', options: 'OPTIONS' };
  const judged = (url, headers, body) => {
    const answer = JSON.parse(grants.check_http(url, JSON.stringify(headers || []), body ? body.length : 0));
    if (answer.err) throw new HostError(answer.err);
  };
  const toResponse = ({ json, body }) => {
    if (json.err) throw new HostError(json.err);
    return { status: json.ok.status, headers: json.ok.headers, body: new Uint8Array(body) };
  };
  const request = (req) => ({
    method: methods[req.method] || 'GET',
    url: req.url,
    headers: req.headers,
    timeout: req.timeoutMillis,
  });

  // ----------------------------------------------------------------- org
  // An organisation's team data (store.org, G1). The page holds the copy,
  // the merge and the sealing (org-data.js over crates/orgdata in the
  // validator module); this only moves values between jco's shapes and the
  // copy's wire shapes: null, {t}, {n}, {b}, {x: base64}.
  const toB64 = (bytes) => {
    let s = '';
    for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    return btoa(s);
  };
  const fromB64 = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  const toWire = (v) => {
    switch (v.tag) {
      case 'text': return { t: v.val };
      case 'number': return { n: v.val };
      case 'boolean': return { b: v.val };
      case 'bytes': return { x: toB64(v.val) };
      default: return null;
    }
  };
  const fromWire = (w) => {
    if (w === null || w === undefined) return { tag: 'null' };
    if ('t' in w) return { tag: 'text', val: w.t };
    if ('n' in w) return { tag: 'number', val: w.n };
    if ('b' in w) return { tag: 'boolean', val: w.b };
    return { tag: 'bytes', val: fromB64(w.x) };
  };
  const entry = (e) => ({
    id: e.id,
    fields: e.fields.map(([name, w]) => [name, fromWire(w)]),
    changedBy: e.changed_by,
    changedAt: BigInt(e.changed_at),
  });
  const big = (n) => (n === null || n === undefined ? undefined : BigInt(n));
  const orgCall = (op, args) => {
    if (!allows('store.org')) throw new HostError({ tag: 'denied' });
    // Not an organisation's app opened as its release: no team data, as on
    // a computer. `unsupported` when this browser cannot be a device.
    if (ctx.org !== 'on') throw new HostError({ tag: ctx.org === 'unsupported' ? 'unsupported' : 'not-an-org-app' });
    const { json } = bridge.call(op, args);
    if (json.err) throw new HostError(json.err);
    return json.ok;
  };

  // ------------------------------------------------------------------ kv
  const kvCall = (op, args, value) => {
    const { json } = bridge.call(op, { store: ctx.storeKey, ...args }, value ? [] : undefined);
    if (json.err) throw new HostError(json.err);
  };

  // ------------------------------------------- store.shared, store.secret
  // The shared store and the secrets live on the page (shared-store.js,
  // secret-store.js): the shared copy syncs with the hub in the background,
  // which a blocked worker cannot, and the secrets' key is the page's. A
  // call without the grant is denied here, as on desktop, before anything
  // reaches the page.
  const storeCall = (cap, op, args, transfer) => {
    if (!allows(cap)) throw new HostError({ tag: 'denied' });
    const answer = bridge.call(op, args || {}, transfer);
    if (answer.json.err) throw new HostError(answer.json.err);
    return answer;
  };
  const bytesOf = ({ json, body }) => (json.ok ? new Uint8Array(body) : undefined);

  // ---------------------------------------------------------- store.sql
  // The app's database (sqldb.js, crates/sql-web): SQLite and the desktop's
  // rules, in this worker. Every write is kept before the call returns, so
  // an app that was told its change went through can rely on it.
  const sql = ctx.sql;
  const hex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  const unhex = (t) => { const o = new Uint8Array(t.length / 2); for (let i = 0; i < o.length; i++) o[i] = parseInt(t.substr(i * 2, 2), 16); return o; };
  const toSql = (v) => {
    switch (v.tag) {
      case 'integer': return { t: 'integer', v: v.val.toString() };
      case 'real': return { t: 'real', v: Number.isFinite(v.val) ? v.val : String(v.val) };
      case 'text': return { t: 'text', v: v.val };
      case 'blob': return { t: 'blob', v: hex(v.val) };
      default: return { t: 'null' };
    }
  };
  const fromSql = (v) => {
    switch (v.t) {
      case 'integer': return { tag: 'integer', val: BigInt(v.v) };
      case 'real': return { tag: 'real', val: Number(v.v) };
      case 'text': return { tag: 'text', val: v.v };
      case 'blob': return { tag: 'blob', val: unhex(v.v) };
      default: return { tag: 'null' };
    }
  };
  const sqlCall = (request) => {
    // The database module itself could not start in this tab.
    if (sql.startFailed) throw new HostError({ tag: 'io', val: sql.startFailed });
    const answer = sql.call(request);
    if (sql.dirty()) {
      const image = sql.image();
      const { json } = bridge.call('sql.save', { image }, [image.buffer]);
      if (json.err) throw new HostError({ tag: 'io', val: json.err.val || 'the browser did not keep the change' });
    }
    if (answer.err) throw new HostError(answer.err);
    return answer.ok;
  };

  // ------------------------------------------------------- picked files
  // A file the person chose in the browser's picker, named in a save, or
  // dropped on the app (IC-974). As on desktop the app holds a name and a
  // token, never a path (crates/runtime/src/chosen_files.rs). The page keeps
  // the file itself -- the browser's File, which is not read until asked --
  // and its list of tokens dies with the tab, so a token is good for this
  // run only. Reads come from the page a window at a time; what the app
  // writes is kept here until it lets go of the file, and then goes to the
  // page, which hands it to the person as a download: the phone's save
  // (K-1032), since a tab cannot write into a folder of theirs.
  const DISPOSE = Symbol.dispose || Symbol.for('dispose');
  // The desktop's limit for one read or one write (MAX_PHASE2_READ_BYTES).
  const MAX_IO = 8 * 1024 * 1024;
  const READ_WINDOW = 1 << 20;
  const writers = new Set();
  const fsFail = (payload) => new HostError(payload);
  class File {
    constructor(token, mode, info, bytes) {
      this.token = token;
      this.mode = mode;
      this.kind = info.kind;
      this.pos = 0;
      this.size = info.size;
      this.modified = info.modified;
      this.cache = null;
      this.closed = false;
      this.writes = mode !== 'read';
      if (this.writes) {
        // write truncates; read-write and append start from what is there.
        this.buf = bytes && bytes.length ? new Uint8Array(bytes) : new Uint8Array(0);
        this.len = this.buf.length;
        this.dirty = mode === 'write';
        writers.add(this);
      }
    }
    read(n) {
      if (this.mode !== 'read' && this.mode !== 'read-write') throw fsFail({ tag: 'permission-denied' });
      // "Up to n bytes", the most one call moves (K-1335): never refused.
      n = Math.min(Number(n), MAX_IO);
      if (this.writes) {
        const out = this.buf.slice(this.pos, Math.min(this.len, this.pos + n));
        this.pos += out.length;
        return out;
      }
      const want = Math.min(n, Math.max(0, this.size - this.pos));
      if (want === 0) return new Uint8Array(0);
      const c = this.cache;
      if (!c || this.pos < c.at || this.pos + want > c.at + c.bytes.length) {
        const { json, body } = bridge.call('file.read', { token: this.token, at: this.pos, len: Math.max(want, READ_WINDOW) });
        if (json.err) throw fsFail(json.err);
        this.cache = { at: this.pos, bytes: body };
      }
      const from = this.pos - this.cache.at;
      const out = this.cache.bytes.slice(from, from + want);
      this.pos += out.length;
      return out;
    }
    write(bytes) {
      if (!this.writes) throw fsFail({ tag: 'permission-denied' });
      // The most one call moves; the caller's write_all sends the rest (K-1335).
      if (bytes.length > MAX_IO) bytes = bytes.subarray(0, MAX_IO);
      const at = this.mode === 'append' ? this.len : this.pos;
      const end = at + bytes.length;
      if (end > this.buf.length) {
        const grown = new Uint8Array(Math.max(end, this.buf.length * 2, 4096));
        grown.set(this.buf.subarray(0, this.len));
        this.buf = grown;
      }
      this.buf.set(bytes, at);
      this.len = Math.max(this.len, end);
      this.pos = end;
      this.dirty = true;
      this.modified = Date.now();
      return bytes.length;
    }
    seekSet(pos) { this.pos = Number(pos); return pos; }
    seekEnd() { this.pos = this.writes ? this.len : this.size; return BigInt(this.pos); }
    stat() {
      return { size: BigInt(this.writes ? this.len : this.size), modifiedMillis: BigInt(Math.floor(this.modified || 0)), isDir: false };
    }
    // The app let go of the file: what it wrote is the save.
    [DISPOSE]() {
      if (this.closed) return;
      this.closed = true;
      if (!this.writes) return;
      writers.delete(this);
      const data = this.buf.slice(0, this.len);
      this.buf = null;
      // A save always reaches the person; a picked file only when written.
      bridge.call('file.close', { token: this.token, data, offer: this.dirty || this.kind === 'save' }, [data.buffer]);
    }
  }
  // ------------------------------------------------- the app's own files
  // Paths (IC-1010): the app's own folder, kept in the browser's private
  // storage for this site, and folders the person picked (`picked/<token>/`),
  // read only. Every path is judged here first by the desktop's own rule
  // (WebGrants::check_fs: the grant for the path the app named, then
  // LogicalPath), and only a judged, normalized path goes on to the file
  // worker (fs-worker.js), which does the browser's async file work while
  // this worker waits, as it waits on the page.
  const fsJudged = (op, path) => {
    const answer = JSON.parse(grants.check_fs(op, String(path)));
    if (Object.prototype.hasOwnProperty.call(answer, 'err')) throw fsFail(answer.err);
    return answer.ok;
  };
  // What a stat or a list answered, kept until this app changes anything:
  // only this app writes its folder, and a picked folder is only read. An
  // engine looking for its files asks the same questions tens of thousands
  // of times (measured: a game's map load made 152,208 stats and 8,639
  // lists, 12 s of the file worker's time in Chromium and 35 s in WebKit).
  const fsMeta = new Map();
  const MUTATES = new Set(['fs.write', 'fs.remove-file', 'fs.remove-dir', 'fs.mkdir', 'fs.rename']);
  const fsCall = (op, args, transfer) => {
    if (!ctx.fs) throw fsFail({ tag: 'io', val: 'this browser keeps no files for this tab' });
    if (MUTATES.has(op) || (op === 'fs.open' && args.mode !== 'read') || (op === 'fs.close' && args.wrote)) fsMeta.clear();
    const key = op === 'fs.stat' || op === 'fs.list' ? `${op}\n${args.path}` : null;
    const known = key && fsMeta.get(key);
    if (known) {
      if (known.err) throw fsFail(known.err);
      return { ok: known.ok };
    }
    const { json, body } = ctx.fs.call(op, args, transfer);
    if (key && (!json.err || json.err.tag === 'not-found')) {
      if (fsMeta.size >= 65536) fsMeta.clear();
      fsMeta.set(key, json.err ? { err: json.err } : { ok: json.ok });
    }
    if (json.err) throw fsFail(json.err);
    return { ok: json.ok, body };
  };
  // Reads come from storage a window at a time, so an engine reading a
  // file in small pieces asks the worker once per window; writes in a row
  // go together, at most a window's worth (a big write goes at once, so an
  // error such as a full disk is said by the write that met it).
  const PATH_WINDOW = 512 * 1024;
  const WRITE_BATCH = 1 << 20;
  const pathFiles = new Set();
  class PathFile extends File {
    constructor(id, mode, size, modified) {
      super(null, 'read', { kind: 'path', size, modified }, null);
      this.id = id;
      this.mode = mode;
      this.writes = mode !== 'read';
      this.size = Number(size);
      this.modified = modified;
      this.pend = null;
      pathFiles.add(this);
    }
    flush() {
      const p = this.pend;
      if (!p) return;
      this.pend = null;
      let data = p.parts[0];
      if (p.parts.length > 1) {
        data = new Uint8Array(p.len);
        let at = 0;
        for (const part of p.parts) { data.set(part, at); at += part.length; }
      }
      fsCall('fs.write', { id: this.id, at: p.at, data }, [data.buffer]);
    }
    read(n) {
      if (this.closed) throw fsFail({ tag: 'io', val: 'the file is closed' });
      if (this.mode !== 'read' && this.mode !== 'read-write') throw fsFail({ tag: 'permission-denied' });
      this.flush();
      n = Math.min(Number(n), MAX_IO);
      const want = Math.min(n, Math.max(0, this.size - this.pos));
      if (want === 0) return new Uint8Array(0);
      const c = this.cache;
      if (!c || this.pos < c.at || this.pos + want > c.at + c.bytes.length) {
        // A read as big as a window is not kept: it is never asked again.
        const len = want >= PATH_WINDOW ? want : PATH_WINDOW;
        const { body } = fsCall('fs.read', { id: this.id, at: this.pos, len });
        if (want >= PATH_WINDOW) {
          const out = body.slice(0, want);
          this.pos += out.length;
          return out;
        }
        this.cache = { at: this.pos, bytes: body };
      }
      const from = this.pos - this.cache.at;
      const out = this.cache.bytes.slice(from, from + want);
      this.pos += out.length;
      return out;
    }
    write(bytes) {
      if (this.closed) throw fsFail({ tag: 'io', val: 'the file is closed' });
      if (!this.writes) throw fsFail({ tag: 'permission-denied' });
      if (bytes.length > MAX_IO) bytes = bytes.subarray(0, MAX_IO);
      const at = this.mode === 'append' ? this.size : this.pos;
      const p = this.pend;
      if (p && p.at + p.len === at && p.len + bytes.length <= WRITE_BATCH) {
        p.parts.push(bytes.slice());
        p.len += bytes.length;
      } else {
        this.flush();
        this.pend = { at, parts: [bytes.slice()], len: bytes.length };
      }
      if (this.pend.len >= WRITE_BATCH) this.flush();
      this.pos = at + bytes.length;
      this.size = Math.max(this.size, this.pos);
      this.modified = Date.now();
      this.cache = null;
      return bytes.length;
    }
    seekSet(pos) { this.pos = Number(pos); return pos; }
    seekEnd() { this.pos = this.size; return BigInt(this.pos); }
    stat() {
      return { size: BigInt(this.size), modifiedMillis: BigInt(Math.floor(this.modified || 0)), isDir: false };
    }
    [DISPOSE]() {
      if (this.closed) return;
      try { this.flush(); } finally {
        this.closed = true;
        pathFiles.delete(this);
        this.cache = null;
        fsCall('fs.close', { id: this.id, wrote: this.writes });
      }
    }
  }
  // An app that ends while still holding a file it wrote has let go of it.
  ctx.closeFiles = () => {
    for (const f of [...writers]) f[DISPOSE]();
    for (const f of [...pathFiles]) { try { f[DISPOSE](); } catch (e) { /* the app has ended */ } }
  };
  const dialogCall = (cap, op, args) => {
    if (!allows(cap)) throw new HostError({ tag: 'permission-denied' });
    // What the app drew last is on screen while the person answers.
    ctx.present();
    const { json } = bridge.call(op, args);
    if (json.err) throw new HostError(json.err);
    return json.ok;
  };

  const impl = {
    'krate:io/types': {},
    'krate:io/streams': { OutputStream, InputStream },
    'krate:io/stdio': {
      stdout: () => new OutputStream(1),
      stderr: () => new OutputStream(2),
      stdin: () => new InputStream(),
    },
    'krate:io/args': {
      raw: () => { need('io.args', 'reading what the app was started with'); return ctx.args; },
    },
    'krate:io/log': {
      emit(level, message) { if (allows('io.log')) ctx.output(2, `[${level}] ${message}\n`); },
    },
    'krate:random/bytes': {
      get(count) {
        if (!allows('random.bytes')) throw new HostError({ tag: 'denied' });
        if (count > 64 * 1024) throw new HostError({ tag: 'too-large' });
        const out = new Uint8Array(count);
        for (let at = 0; at < count; at += 65536) crypto.getRandomValues(out.subarray(at, Math.min(count, at + 65536)));
        return out;
      },
      nextU64() {
        if (!allows('random.bytes')) throw new HostError({ tag: 'denied' });
        return new DataView(crypto.getRandomValues(new Uint8Array(8)).buffer).getBigUint64(0, true);
      },
      below(bound) {
        if (!allows('random.bytes')) throw new HostError({ tag: 'denied' });
        if (bound === 0n) throw new HostError({ tag: 'empty-range' });
        // Rejection sampling, as the desktop does: `%` alone would favour
        // the low end whenever `bound` does not divide 2^64.
        const max = (1n << 64n) - 1n;
        const limit = max - (max % bound) - 1n;
        for (;;) {
          const v = new DataView(crypto.getRandomValues(new Uint8Array(8)).buffer).getBigUint64(0, true);
          if (v <= limit) return v % bound;
        }
      },
    },
    'krate:time/clock': {
      nowMillis: () => { need('time.clock', 'reading the current time'); return BigInt(Date.now()); },
      monotonicNanos: () => { need('time.monotonic', 'measuring time'); return BigInt(Math.floor(performance.now() * 1e6)); },
    },
    'krate:time/sleep': {
      sleepMillis(ms) { need('time.sleep', 'waiting'); Atomics.wait(ctx.sleepCell, 0, 0, ms); },
    },
    'krate:locale/types': {},
    'krate:locale/info': {
      current: () => { need('locale.info', 'reading your language'); return { bcp47: navigator.language || 'en-US' }; },
      timezone: () => { need('locale.info', 'reading your time zone'); return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'; },
      // Minutes east of UTC in the zone `timezone` names, at that instant,
      // daylight saving included (IC-991). getTimezoneOffset answers in the
      // browser's own zone with the opposite sign; `|| 0` keeps a -0 out.
      utcOffset(millis) {
        need('locale.info', 'reading your time zone');
        const offset = -new Date(Number(millis)).getTimezoneOffset();
        return Number.isFinite(offset) ? (offset || 0) : 0;
      },
    },
    'krate:locale/format': {
      formatDate(millis, tz, style, loc) {
        need('locale.format', 'formatting a date');
        try { return new Intl.DateTimeFormat(loc.bcp47, { dateStyle: style, timeZone: tz || undefined }).format(Number(millis)); }
        catch { return new Intl.DateTimeFormat('en-US', { dateStyle: style, timeZone: 'UTC' }).format(Number(millis)); }
      },
      formatNumber(value, style, loc) {
        need('locale.format', 'formatting a number');
        const opts = style === 'percent' ? { style: 'percent' } : {};
        try { return new Intl.NumberFormat(loc.bcp47, opts).format(value); }
        catch { return new Intl.NumberFormat('en-US', opts).format(value); }
      },
    },
    'krate:net/types': {},
    'krate:net/http-client': {
      get(url) {
        judged(url, [], null);
        return toResponse(bridge.call('http.fetch', { method: 'GET', url, headers: [] })).body;
      },
      fetch(req) {
        judged(req.url, req.headers, req.body);
        const body = req.body && req.body.length ? req.body.slice() : undefined;
        return toResponse(bridge.call('http.fetch', { ...request(req), body }, body ? [body.buffer] : []));
      },
      begin(req) {
        // The grant is judged here, before anything leaves the tab, as on
        // desktop: a handle is only issued for a host the person allowed.
        judged(req.url, req.headers, req.body);
        const body = req.body && req.body.length ? req.body.slice() : undefined;
        const { json } = bridge.call('http.begin', { ...request(req), body }, body ? [body.buffer] : []);
        return BigInt(json.ok);
      },
      poll(handle) {
        const { json, body } = bridge.call('http.poll', { handle: handle.toString() });
        if (json.state === 'pending') return { tag: 'pending' };
        if (json.state === 'unknown') return { tag: 'unknown-handle' };
        if (json.err) return { tag: 'failed', val: json.err };
        return { tag: 'ready', val: { status: json.ok.status, headers: json.ok.headers, body: new Uint8Array(body) } };
      },
      cancel(handle) { bridge.call('http.cancel', { handle: handle.toString() }); },
    },
    // Live connections (IC-974): the socket lives on the page, which has an
    // event loop while this worker runs the app, and its events wait there
    // until the app polls, as on desktop. The grant is net.connect's,
    // judged here before anything leaves the tab: ws:// is judged as
    // http://, wss:// as https://, for the same host and port.
    'krate:net/ws': {
      open(url) {
        const asked = String(url);
        const m = /^(wss?):\/\/(.*)$/i.exec(asked);
        if (!m) throw new HostError({ tag: 'invalid-url' });
        judged(`${m[1].toLowerCase() === 'wss' ? 'https' : 'http'}://${m[2]}`, [], null);
        const { json } = bridge.call('ws.open', { url: asked });
        if (json.err) throw new HostError(json.err);
        return BigInt(json.ok);
      },
      send(handle, message) {
        const text = message.tag === 'text';
        const data = text ? undefined : message.val.slice();
        const { json } = bridge.call('ws.send', { handle: handle.toString(), text: text ? message.val : undefined, data }, data ? [data.buffer] : []);
        if (json.err) throw new HostError(json.err);
      },
      poll(handle) {
        const { json, body } = bridge.call('ws.poll', { handle: handle.toString() });
        switch (json.state) {
          case 'pending': return { tag: 'pending' };
          case 'opened': return { tag: 'opened' };
          case 'text': return { tag: 'message', val: { tag: 'text', val: json.text } };
          case 'binary': return { tag: 'message', val: { tag: 'binary', val: new Uint8Array(body) } };
          case 'closed': return { tag: 'closed' };
          case 'failed': return { tag: 'failed', val: json.why || 'the connection failed' };
          default: return { tag: 'unknown-handle' };
        }
      },
      close(handle) { bridge.call('ws.close', { handle: handle.toString() }); },
    },
    ...(sql ? {
      'krate:store/sql': {
        query(statement, params) {
          const ok = sqlCall({ op: 'query', statement, params: params.map(toSql) });
          return { columns: ok.columns, rows: ok.rows.map((values) => ({ values: values.map(fromSql) })) };
        },
        execute: (statement, params) => BigInt(sqlCall({ op: 'execute', statement, params: params.map(toSql) })),
        transaction(statements) { sqlCall({ op: 'transaction', statements }); },
      },
    } : {}),
    'krate:store/kv': {
      get(key) {
        if (unwrap(kv.get(key))) return kv.value(key);
        return undefined;
      },
      set(key, value) {
        unwrap(kv.check_set(key, value.length));
        const copy = value.slice();
        kvCall('kv.set', { key, value: copy });
        kv.commit_set(key, copy);
      },
      delete(key) {
        if (unwrap(kv.check_delete(key))) {
          kvCall('kv.delete', { key });
          kv.commit_delete(key);
        }
      },
      keys: () => unwrap(kv.keys()),
      clear() {
        unwrap(kv.check_clear());
        kvCall('kv.clear', {});
        kv.commit_clear();
      },
    },
    'krate:store/shared': {
      code: () => storeCall('store.shared', 'shared.code').json.ok ?? undefined,
      create: () => storeCall('store.shared', 'shared.create').json.ok,
      join(code) { storeCall('store.shared', 'shared.join', { code: String(code) }); },
      leave() { storeCall('store.shared', 'shared.leave'); },
      get: (key) => bytesOf(storeCall('store.shared', 'shared.get', { key })),
      set(key, value) {
        const copy = value.slice();
        storeCall('store.shared', 'shared.set', { key, value: copy }, [copy.buffer]);
      },
      delete(key) { storeCall('store.shared', 'shared.delete', { key }); },
      keys: () => storeCall('store.shared', 'shared.keys').json.ok,
      sync: () => storeCall('store.shared', 'shared.sync').json.ok === true,
    },
    'krate:store/secret': {
      get: (name) => bytesOf(storeCall('store.secret', 'secret.get', { name })),
      set(name, secret) {
        const copy = secret.slice();
        storeCall('store.secret', 'secret.set', { name, value: copy }, [copy.buffer]);
      },
      delete(name) { storeCall('store.secret', 'secret.delete', { name }); },
      names: () => storeCall('store.secret', 'secret.names').json.ok,
    },
    'krate:store/org': {
      put(collection, id, fields) {
        orgCall('org.put', { collection, id, fields: fields.map(([name, v]) => [name, toWire(v)]) });
      },
      get(collection, id) {
        const e = orgCall('org.get', { collection, id });
        return e ? entry(e) : undefined;
      },
      delete(collection, id) { orgCall('org.delete', { collection, id }); },
      records(collection, since) {
        const p = orgCall('org.records', { collection, since: since === undefined ? null : since });
        return { entries: p.entries.map(entry), removed: p.removed, next: p.next, more: p.more };
      },
      sync() {
        const s = orgCall('org.sync', {});
        return { online: s.online, changed: s.changed, pending: s.pending, lastSynced: big(s.last_synced) };
      },
      who() {
        const m = orgCall('org.who', {});
        return m ? { name: m.name, role: m.role, org: m.org } : undefined;
      },
      members() {
        return orgCall('org.members', {}).map((m) => ({ name: m.name, role: m.role, org: m.org }));
      },
      // Where this tab stands, never waiting (K-1108's status).
      status() {
        const s = orgCall('org.status', {});
        return { link: s.link, pending: s.pending, reachedAt: big(s.reached_at), org: s.org };
      },
    },
    'krate:fs/files': {
      File,
      // A file the person chose, by its token.
      openChosen(token, mode) {
        const { json, body } = bridge.call('file.open', { token: String(token), mode: mode.tag });
        if (json.err) throw fsFail(json.err);
        return new File(String(token), mode.tag, json.ok, mode.tag === 'read-write' || mode.tag === 'append' ? body : null);
      },
      // A path (IC-1010): judged as on a computer, opened in storage.
      // read-write needs both grants, as on a computer.
      open(path, mode) {
        const m = mode.tag;
        if (m === 'read-write') fsJudged('read', path);
        const p = fsJudged(m === 'read' ? 'read' : 'write', path);
        const { ok } = fsCall('fs.open', { path: p, mode: m });
        return new PathFile(ok.id, m, ok.size, ok.modified);
      },
      stat(path) {
        const { ok } = fsCall('fs.stat', { path: fsJudged('read', path) });
        return { size: BigInt(ok.size), modifiedMillis: BigInt(Math.floor(ok.modified || 0)), isDir: ok.dir };
      },
      list: (path) => fsCall('fs.list', { path: fsJudged('list', path) }).ok.slice(),
      removeFile(path) { fsCall('fs.remove-file', { path: fsJudged('remove', path) }); },
      removeDir(path) { fsCall('fs.remove-dir', { path: fsJudged('remove', path) }); },
      mkdir(path) { fsCall('fs.mkdir', { path: fsJudged('mkdir', path) }); },
      rename(from, to) {
        const f = fsJudged('rename-from', from);
        fsCall('fs.rename', { from: f, to: fsJudged('rename-to', to) });
      },
    },
    'krate:ui/dialog': {
      // The folder dialog (IC-1010): the browser's folder picker, or a .zip
      // of the folder, read in place for this run (player.js folders).
      openFolder(w, title) {
        const chosen = dialogCall('ui.dialog:open-folder', 'dialog.folder', { title });
        return chosen ? { name: chosen.name, token: chosen.token } : undefined;
      },
      message(w, title, body) { dialogCall('ui.dialog:message', 'dialog.ask', { kind: 'message', title, body }); },
      // Dismissed counts as no, as on desktop.
      confirm: (w, title, body) => dialogCall('ui.dialog:confirm', 'dialog.ask', { kind: 'confirm', title, body }) === true,
      openFile(w, title, filter) {
        const chosen = dialogCall('ui.dialog:file-open', 'dialog.open', { title, filter });
        return chosen ? { name: chosen.name, token: chosen.token } : undefined;
      },
      saveFile(w, title, suggested, filter) {
        const chosen = dialogCall('ui.dialog:file-save', 'dialog.save', { title, suggested, filter });
        return chosen ? { name: chosen.name, token: chosen.token } : undefined;
      },
    },
    'krate:ui/types': {},
    'krate:ui/window': {
      create(title, size) {
        if (!allows('ui.window:create')) throw new HostError({ tag: 'permission-denied' });
        const fit = ctx.fit(size.width, size.height);
        const id = unwrap(ui.create_window(title, fit.width, fit.height, size.width, size.height));
        ctx.onWindow(id, title, size);
        return BigInt(id);
      },
      show: (w) => { unwrap(ui.show_window(w.toString())); },
      close: (w) => { unwrap(ui.close_window(w.toString())); ctx.onClose(w.toString()); },
      setTitle: (w, title) => { unwrap(ui.set_title(w.toString(), title)); ctx.onTitle(title); },
      setSize: (w, size) => {
        const fit = ctx.fit(size.width, size.height);
        unwrap(ui.set_size(w.toString(), fit.width, fit.height, false));
        ctx.onResized(w.toString(), size);
      },
      setState: () => { throw new HostError({ tag: 'unsupported', val: 'window state changes are not implemented yet' }); },
      requestRedraw: (w) => { unwrap(ui.request_redraw(w.toString())); },
      setFullBleed: () => {},
    },
    'krate:ui/tree': {
      setRoot: (w, node) => { unwrap(ui.set_root(w.toString(), toJson(node))); },
      upsertNode: (w, node) => { unwrap(ui.upsert(w.toString(), toJson(node))); },
      removeNode: (w, id) => { unwrap(ui.remove(w.toString(), id.toString())); },
      focusNode: (w, id) => { unwrap(ui.focus(w.toString(), id.toString())); },
      setEnabled: () => { throw new HostError({ tag: 'unsupported', val: 'widget enable state is not implemented yet' }); },
    },
    'krate:ui/image': {
      setPixels: (w, id, px) => { unwrap(ui.set_image(w.toString(), id.toString(), px.width, px.height, px.rgba)); },
      clear: (w, id) => { unwrap(ui.clear_image(w.toString(), id.toString())); },
    },
    'krate:ui/events': {
      poll() {
        drain();
        ctx.present();
        return nextEvent();
      },
      wait(timeout) {
        // The app asking for its next event is the frame boundary: whatever
        // it changed since the last wait is painted now, once.
        drain();
        const until = timeout === undefined ? Infinity : performance.now() + timeout;
        for (;;) {
          const e = nextEvent();
          if (e) return e;
          // The word changed and this app draws it: there is no event for
          // that, so the wait ends and the app looks.
          if (compose.wake) { compose.wake = false; return undefined; }
          ctx.present();
          const left = until === Infinity ? undefined : Math.max(0, until - performance.now());
          if (left === 0) return undefined;
          const r = ring.take(left);
          if (!r) {
            if (until !== Infinity && performance.now() >= until) return undefined;
            continue;
          }
          apply(r);
          drain();
        }
      },
      keyHeld: (name) => { drain(); return ui.key_held(name); },
      gamepadConnected: () => false,
      gamepadHeld: () => false,
      gamepadAxis: () => 0,
    },
    // The finger the page follows (a tab follows one), so a game that asks
    // for touches gets it instead of a notice that it needs a computer.
    'krate:ui/touch': {
      touches: (w) => {
        drain();
        const f = ui.touches(w.toString());
        const out = [];
        for (let i = 0; i + 2 < f.length; i += 3) out.push({ id: BigInt(f[i]), x: f[i + 1], y: f[i + 2] });
        return out;
      },
    },
    'krate:ui/pointer': {
      position: (w) => { drain(); const p = ui.position(w.toString()); return p ? [p[0], p[1]] : undefined; },
      buttonHeld: (b) => { drain(); return ui.button_held({ primary: 0, middle: 1, secondary: 2 }[b] ?? 3); },
      // Mouse-look (IC-1010): the page's Pointer Lock, which a browser
      // gives only inside the person's click, so capture asks the page to
      // take it now if it can and on the next click if not. The mouse's
      // motion adds up in shared memory (fixed point, 1/64 of a pixel)
      // until the app takes it; while held it does not stop at the edge.
      // Escape gives it back, as on a computer.
      takeMotion: () => {
        const m = ctx.pointerLock;
        if (!m) return [0, 0];
        return [Atomics.exchange(m, 0, 0) / 64, Atomics.exchange(m, 1, 0) / 64];
      },
      capture: () => {
        if (!ctx.pointerLock) throw new HostError({ tag: 'unsupported', val: OPEN_IN_KRATE });
        if (Atomics.exchange(ctx.pointerLock, 3, 1) !== 1) ctx.lockPointer(true);
      },
      release: () => {
        if (ctx.pointerLock && Atomics.exchange(ctx.pointerLock, 3, 0) !== 0) ctx.lockPointer(false);
      },
      captured: () => Boolean(ctx.pointerLock && Atomics.load(ctx.pointerLock, 2) === 1),
    },
    'krate:ui/text-entry': {
      start: (w) => { ctx.textEntry(true); return true; },
      stop: () => {
        // An app that wanted the word called `finish` first.
        takeWord();
        compose.drawn = false;
        compose.caret = '';
        ctx.textEntry(false);
      },
    },
    'krate:ui/composition': {
      setCaret: (w, x, y, width, height) => {
        const caret = Array.from(ui.window_rect(x, y, width, height));
        const key = caret.join(',');
        if (compose.drawn && key === compose.caret) return;
        compose.drawn = true;
        compose.caret = key;
        ctx.caretAt(caret);
      },
      composing: () => { drain(); return compose.word; },
      finish: () => { drain(); return takeWord(); },
    },
    'krate:ui/screen': {
      facts(w) {
        // Asking is laying out from the answer: the app's canvases are the
        // window's own size from here on (K-1579).
        ui.screen_asked(w.toString());
        const s = ctx.screen(w.toString());
        const cls = (side, compact, large) => (side < compact ? 'compact' : side >= large ? 'large' : 'medium');
        return {
          width: s.width, height: s.height,
          widthClass: cls(s.width, 600, 1000), heightClass: cls(s.height, 500, 900),
          input: s.touch ? 'touch' : 'pointer',
          // What the notch, the rounded corners and the home bar cover, in
          // the window's points (the page fills the screen edge to edge on
          // a phone, so the app keeps its controls out of these).
          safe: s.safe || { top: 0, right: 0, bottom: 0, left: 0 },
        };
      },
    },
    'krate:ui/appearance': {
      current: () => ({ dark: ui.dark(), highContrast: false, textScale: 1 }),
    },
    'krate:ui/accessibility': {
      describe: () => {},
      screenReaderOn: () => false,
    },
    'krate:ui/clipboard': {
      readText() {
        if (!allows('ui.clipboard:read')) throw new HostError({ tag: 'permission-denied' });
        const { json } = bridge.call('clipboard.read', {});
        if (json.err) throw new HostError(json.err);
        return json.ok;
      },
      writeText(text) {
        if (!allows('ui.clipboard:write') && !takeCopyKey()) {
          throw new HostError({ tag: 'permission-denied' });
        }
        const { json } = bridge.call('clipboard.write', { text });
        if (json.err) throw new HostError(json.err);
      },
    },
    'krate:ui/launcher': {
      openUrl(url) {
        if (!allows('ui.open-url')) throw new HostError({ tag: 'denied' });
        if (!/^https?:\/\/[^\s]+$/i.test(url)) throw new HostError({ tag: 'invalid-url', val: 'only http and https links open' });
        const { json } = bridge.call('open-url', { url });
        if (json.err) throw new HostError(json.err);
      },
    },
  };

  // ------------------------------------------------------------ canvas2d
  // Every op goes to the desktop's own rasterizer in the Player module;
  // present() puts the frame on screen and paces a loop that never waits
  // to the display, as the desktop does (16.7 ms).
  const g = (err) => { if (err !== undefined) throw new HostError(JSON.parse(err)); };
  const col = (c) => [c.r, c.g, c.b, c.a];
  const geo = (a, r) => (r ? [a.x, a.y, a.width, a.height, r.topLeft, r.topRight, r.bottomRight, r.bottomLeft] : [a.x, a.y, a.width, a.height]);
  const sty = (s) => [s.weight, s.italic ? 1 : 0, s.letterSpacing, { sans: 0, serif: 1, mono: 2 }[s.family] ?? 0];
  let lastPresent = 0;
  // The bundle's own pictures and files, as a computer serves them from
  // the unpacked assets/ folder (runtime phase2_host.rs): the same path
  // rules, the same errors, list sorted, a folder is not a file. No
  // permission: an app reads what it shipped with.
  const assetPath = (path, root) => {
    const p = String(path);
    if ((!root && !p) || p.includes('\\') || /[\u0000-\u001f\u007f]/.test(p) || p.startsWith('/')) {
      throw new HostError({ tag: 'invalid-path' });
    }
    const parts = p.split('/').filter(Boolean);
    if (parts.some((part) => part === '.' || part === '..')) throw new HostError({ tag: 'invalid-path' });
    return parts.join('/');
  };
  const assets = ctx.assets || { files: new Map(), large: new Set() };
  impl['krate:resources/assets'] = {
    read(path) {
      const p = assetPath(path, false);
      if (assets.large.has(p)) throw new HostError({ tag: 'too-large' });
      const bytes = assets.files.get(p);
      if (!bytes) throw new HostError({ tag: 'not-found' });
      return bytes.slice();
    },
    list(path) {
      const p = assetPath(path, true);
      const prefix = p ? `${p}/` : '';
      const names = new Set();
      for (const key of [...assets.files.keys(), ...assets.large]) {
        if (!key.startsWith(prefix)) continue;
        names.add(key.slice(prefix.length).split('/')[0]);
      }
      if (!names.size) throw new HostError({ tag: 'not-found' });
      return [...names].sort();
    },
  };

  impl['krate:gfx/types'] = {};
  impl['krate:gfx/canvas2d'] = {
    bind: (w, widget) => BigInt(unwrap(ui.c_bind(w.toString(), widget.toString()))),
    canvasSize: (c) => { const [width, height] = unwrap(ui.c_size(c)); return { width, height }; },
    setDesignSize: (c, s) => g(ui.c_design(c, s.width, s.height)),
    setClip: (c, x, y, w, h) => g(ui.c_clip(c, x, y, w, h)),
    clearClip: (c) => g(ui.c_unclip(c)),
    clear: (c, f) => g(ui.c_clear(c, f.r, f.g, f.b, f.a)),
    fillRect: (c, a, f) => g(ui.c_fill_rect(c, a.x, a.y, a.width, a.height, f.r, f.g, f.b, f.a)),
    strokeRect: (c, a, s, width) => g(ui.c_stroke_rect(c, a.x, a.y, a.width, a.height, s.r, s.g, s.b, s.a, width)),
    fillRoundRect: (c, a, r, f) => g(ui.c_fill_round_rect(c, geo(a, r), col(f))),
    strokeRoundRect: (c, a, r, width, s) => g(ui.c_stroke_round_rect(c, geo(a, r), width, col(s))),
    dropShadowRoundRect: (c, a, r, blur, s) => g(ui.c_drop_shadow(c, geo(a, r), blur, col(s))),
    linearGradientStops: (c, a, angle, stops) => g(ui.c_gradient_stops(c, geo(a), angle, stops.flatMap((s) => [s.offset, ...col(s.color)]))),
    drawTextStyled: (c, text, o, size, ink, s) => g(ui.c_text(c, text, o.x, o.y, size, col(ink), sty(s))),
    measureTextStyled: (c, text, size, s) => { const [width, height, ascent, descent] = unwrap(ui.c_measure(c, text, size, sty(s))); return { width, height, ascent, descent }; },
    strokeArc: (c, ctr, radius, start, sweep, width, s) => g(ui.c_stroke_arc(c, [ctr.x, ctr.y, radius, start, sweep, width], col(s))),
    drawPixelsRound: (c, a, r, w, h, rgba) => g(ui.c_pixels(c, geo(a, r), w, h, rgba)),
    fillCircle: (c, ctr, radius, f) => g(ui.c_fill_circle(c, ctr.x, ctr.y, radius, col(f))),
    strokeCircle: (c, ctr, radius, width, s) => g(ui.c_stroke_circle(c, ctr.x, ctr.y, radius, width, col(s))),
    radialGradient: (c, ctr, radius, inner, outer) => g(ui.c_radial_gradient(c, ctr.x, ctr.y, radius, col(inner), col(outer))),
    linearGradient: (c, a, top, bottom) => g(ui.c_linear_gradient(c, geo(a), col(top), col(bottom))),
    drawText: (c, text, o, size, ink) => g(ui.c_text(c, text, o.x, o.y, size, col(ink), [])),
    measureText: (c, text, size) => { const [width, height, ascent, descent] = unwrap(ui.c_measure(c, text, size, [])); return { width, height, ascent, descent }; },
    drawPixels: (c, a, w, h, rgba) => g(ui.c_pixels(c, geo(a), w, h, rgba)),
    drawSprite: (c, ctr, dst, angle, w, h, rgba) => g(ui.c_sprite(c, [ctr.x, ctr.y, dst.width, dst.height, angle], w, h, rgba)),
    present(c) {
      g(ui.c_present(c));
      drain();
      ctx.present();
      const left = 16.7 - (performance.now() - lastPresent);
      if (left > 1) Atomics.wait(ctx.sleepCell, 0, 0, left);
      lastPresent = performance.now();
    },
  };
  // ------------------------------------------------------------- scene3d
  // krate:gfx/scene3d (scene3d.js): the scene is the desktop GPU backend's
  // own (crates/scene3d-frame in the Player module); present() hands the
  // finished vertices to the page, whose WebGPU draws them under the
  // window's frame, and waits for the frame before last to be drawn.
  // Without WebGPU, bind says so in words and the app takes its own path.
  const f32 = (v) => (v instanceof Float32Array ? v : Float32Array.from(v));
  const tint = (c) => new Float32Array([c.r, c.g, c.b, c.a]);
  // The app's own time between two presents, for the page's numbers.
  let lastPresent3d = 0;
  const sinceLast = (t) => { const d = lastPresent3d ? t - lastPresent3d : 0; lastPresent3d = t; return d; };
  impl['krate:gfx/scene3d'] = {
    bind(w, widget) {
      if (!ctx.scenes || !ctx.scenes.gpu) {
        const why = (ctx.scenes && ctx.scenes.why) || 'This tab cannot draw 3D. Open the app in Krate on a computer.';
        // The person hears it too: an app refused here often just stops.
        if (ctx.scenes) ctx.scenes.refused(why);
        throw new HostError({ tag: 'unsupported', val: why });
      }
      return BigInt(unwrap(ui.s_bind(w.toString(), widget.toString())));
    },
    clear: (s, c) => g(ui.s_clear(s, new Float32Array([c.r, c.g, c.b, c.a]))),
    camera: (s, eye, at, fov) => g(ui.s_camera(s, f32(eye), f32(at), fov)),
    light: (s, d) => g(ui.s_light(s, f32(d))),
    // The two calls an app makes thousands of a frame write their vertices
    // straight into the Player module's memory and cross with numbers only
    // (web_scene3d.rs, `scratch`).
    triangles(s, v, c) {
      new Float32Array(ctx.memory(), ui.s_scratch(v.length), v.length).set(v);
      if (!ui.s_triangles_scratch(s, c.r, c.g, c.b, c.a)) throw new HostError({ tag: 'invalid-target' });
    },
    place(s, v, t, r, scale, c) {
      if (t.length !== 3 || r.length !== 3) return g(ui.s_place(s, f32(v), f32(t), f32(r), scale, tint(c)));
      new Float32Array(ctx.memory(), ui.s_scratch(v.length), v.length).set(v);
      if (!ui.s_place_scratch(s, t[0], t[1], t[2], r[0], r[1], r[2], scale, c.r, c.g, c.b, c.a)) throw new HostError({ tag: 'invalid-target' });
    },
    uploadTexture(s, width, height, rgba) {
      const handle = BigInt(unwrap(ui.s_upload(s, width, height, rgba)));
      const pixels = ui.s_take_texture(s, handle);
      if (pixels) ctx.scenes.texture(s.toString(), Number(handle) - 1, pixels);
      return handle;
    },
    textured: (s, v, uv, t, c) => g(ui.s_textured(s, f32(v), f32(uv), t, tint(c))),
    smooth: (s, v, n, uv, t, c) => g(ui.s_smooth(s, f32(v), f32(n), f32(uv), t, tint(c))),
    normalMapped: (s, v, n, tg, uv, t, nt, c) => g(ui.s_normal_mapped(s, f32(v), f32(n), f32(tg), f32(uv), t, nt, tint(c))),
    unlit: (s, v, uv, t, c) => g(ui.s_unlit(s, f32(v), f32(uv), t, tint(c))),
    cullBackFaces: (s, on) => g(ui.s_cull(s, on)),
    setLighting: (s, l) => g(ui.s_lighting(s,
      new Float32Array([l.ambient, l.specular, l.shininess, l.fogDensity, l.shadowRadius, l.shadowSoftness, l.exposure]),
      new Float32Array([l.fogColor.r, l.fogColor.g, l.fogColor.b]),
      f32(l.fillDirection),
      new Float32Array([l.fillColor.r, l.fillColor.g, l.fillColor.b]))),
    present(s) {
      const t0 = performance.now();
      g(ui.s_present(s));
      const frame = ui.s_frame(s);
      const [ptr, len] = ui.s_vertices(s);
      // One copy out of the module's memory, handed to the page whole.
      const verts = new Uint8Array(ctx.memory(), ptr, len).slice();
      const key = s.toString();
      // The window's frame first (the hole and the HUD over it), then the
      // scene, so the two land together.
      const t1 = performance.now();
      drain();
      ctx.present();
      const t2 = performance.now();
      ctx.scenes.frame({ scene: key, frame, verts: verts.buffer, spent: [t1 - t0, t2 - t1, sinceLast(t0)] }, [verts.buffer, frame.buffer]);
    },
  };
  // ----------------------------------------------------------------- gpu
  // krate:gpu (gpu.js): the app's own device, on the page's WebGPU. Handles
  // and their checks are here; the GPU work is the page's.
  if (ctx.gpu) {
    impl['krate:gpu/types'] = {};
    impl['krate:gpu/gpu'] = workerGpu({
      facts: ctx.gpu.facts,
      memory: ctx.gpu.memory,
      post: ctx.gpu.post,
      bridge,
      scale: ui.scale ? ui.scale() : 1,
      // A phone's GPU is not a computer's: a GPU surface on a touch screen
      // is held to about a million pixels however dense the screen (a
      // Pixel at DPR 2.6 would otherwise hand the app 2.6 million to fill
      // every frame). The browser stretches it to the canvas. A computer
      // keeps up to 4K's worth.
      pixelBudget: ctx.screen && ctx.screen('0').touch ? 1_000_000 : 8_300_000,
      fail: (payload) => new HostError(payload),
      rect: (w, widget) => { const r = ui.canvas_rect(w.toString(), widget.toString()); return r.length ? Array.from(r) : null; },
      hole: (w, widget, on) => ui.surface_hole(w.toString(), widget.toString(), on),
      // The window's frame (the hole, and anything over the surface) lands
      // with the frame the surface presents.
      beforePresent: () => { drain(); ctx.present(); },
    });
  }
  // --------------------------------------------------------------- audio
  // Sound out (K-1134): audio.js converts and queues, the page's
  // AudioWorklet plays, from the person's first tap or key.
  Object.assign(impl, workerAudio({
    allows,
    fail: (payload) => new HostError(payload),
    post: ctx.audioPost || (() => {}),
    memory: ctx.audio || makeAudioMemory(),
  }));
  // Turned text (K-1341): the same picture the computer draws.
  impl['krate:gfx/canvas-text'] = {
    drawTurned: (c, text, at, size, ink, s, turns) => g(ui.c_text_turned(c, text, at.x, at.y, size, col(ink), sty(s), turns)),
  };
  // The computer's Trash (K-1337): a tab has none, so it says so and the app
  // deletes for good or keeps its own bin.
  impl['krate:ui/trash'] = {
    moveToTrash() {
      throw new HostError({ tag: 'unavailable', val: 'A browser tab has no Trash. Open the app in Krate on your computer to use it.' });
    },
  };
  // Spelling (K-1340): a tab cannot reach the computer's spell checker, so
  // it says there is none and nothing is ever marked.
  impl['krate:ui/spelling'] = { available: () => false, check: () => [], suggest: () => [], learn() {} };
  // Menus (IC-1002): the tab keeps what the app set, so `checked` answers,
  // and says the bar and the right-click menu are not drawn in a tab yet
  // (K-1349): the app keeps working without them.
  const menuMarks = new Map();
  const noMenus = 'Menus show in Krate on a computer; a browser tab does not draw them yet.';
  const keepMarks = (items) => { for (const i of items) if (i.kind === 'check' || i.kind === 'radio') menuMarks.set(String(i.id), !!i.checked); };
  impl['krate:ui/menus'] = {
    setBar: (_w, items) => { keepMarks(items); throw new HostError({ tag: 'unsupported', val: noMenus }); },
    setContext: () => { throw new HostError({ tag: 'unsupported', val: noMenus }); },
    popup: () => { throw new HostError({ tag: 'unsupported', val: noMenus }); },
    setEnabled() {},
    setChecked: (id, on) => { menuMarks.set(String(id), !!on); },
    checked: (id) => menuMarks.get(String(id)) === true,
  };
  // A tray icon (IC-1003): a browser tab has no tray, so it says so and
  // the app keeps its window.
  const noTray = 'A browser tab has no tray. Open the app in Krate on a computer to keep an icon in the menu bar.';
  const trayRefused = () => { throw new HostError({ tag: 'unsupported', val: noTray }); };
  // A web app inside the app (IC-1004): not in a tab yet (K-1361); it opens
  // in Krate on a Mac or Windows.
  const noAppView = 'This web app opens in Krate on a computer; a browser tab cannot show it inside the app yet.';
  impl['krate:ui/app-view'] = {
    open: () => { throw new HostError({ tag: 'unsupported', val: noAppView }); },
    post: () => { throw new HostError({ tag: 'invalid-widget' }); },
    receive: () => [],
    close() {},
  };
  impl['krate:ui/tray'] = {
    available: () => false,
    show: trayRefused, setIcon: trayRefused, setTooltip: trayRefused, setTitle: trayRefused,
    setMenu: trayRefused, onClick: trayRefused, remove() {},
  };
  // PDF pages (K-1342): drawn by Krate on a computer; a tab says so.
  const noPdf = () => { throw new HostError({ tag: 'unsupported', val: 'PDF pages are drawn in Krate on a computer; a browser tab cannot draw them yet.' }); };
  impl['krate:gfx/pdf'] = { open: noPdf, pageCount: noPdf, pageSize: noPdf, render: noPdf, pageText: noPdf, close() {} };
  impl['krate:gfx/canvas-images'] = {
    keep: (c, w, h, rgba) => BigInt(unwrap(ui.c_keep(c, w, h, rgba))),
    draw: (c, image, a) => g(ui.c_draw_kept(c, image, geo(a))),
    drawRound: (c, image, a, r) => g(ui.c_draw_kept(c, image, geo(a, r))),
    forget: (c, image) => ui.c_forget(c, image),
  };
  // Video and sound files (krate:gfx/video, K-1348): the browser's own
  // <video> plays them on the page (media.js); the app draws the newest
  // picture by handle, kept once per canvas as a kept image, so only a new
  // picture crosses the bridge. Sources are judged here as on a computer
  // (phase4_gui_host.rs): a path inside the app's assets, or an address the
  // app may reach with net.connect.
  const VIDEO_PICKED = "A video in a folder you picked plays in Krate on a computer; in a browser tab an app plays its own clips and web addresses.";
  const videos = new Map(); // id -> { frame: { seq, width, height, rgba } | null, kept: Map(canvas -> { image, seq }) }
  const videoOf = (v) => {
    const entry = videos.get(String(v));
    if (!entry) throw new HostError({ tag: 'invalid-target' });
    return entry;
  };
  const videoCall = (op, args) => {
    const answer = bridge.call(op, args);
    if (answer.json.err) throw new HostError(answer.json.err);
    return answer;
  };
  const videoControl = (v, kind, value) => {
    videoOf(v);
    videoCall('video.control', { id: String(v), kind, value });
  };
  const drawVideo = (c, v, geometry) => {
    const entry = videoOf(v);
    const { json, body } = videoCall('video.frame', { id: String(v) });
    if (json.ok) {
      entry.frame = { seq: (entry.frame ? entry.frame.seq : 0) + 1, width: json.ok.width, height: json.ok.height, rgba: new Uint8Array(body) };
    }
    if (!entry.frame) return;
    const key = String(c);
    let kept = entry.kept.get(key);
    if (!kept || kept.seq !== entry.frame.seq) {
      if (kept) ui.c_forget(c, kept.image);
      kept = { image: BigInt(unwrap(ui.c_keep(c, entry.frame.width, entry.frame.height, entry.frame.rgba))), seq: entry.frame.seq, canvas: c };
      entry.kept.set(key, kept);
    }
    g(ui.c_draw_kept(c, kept.image, geometry));
  };
  impl['krate:gfx/video'] = {
    open(source) {
      source = String(source);
      if (/^https?:\/\//i.test(source)) {
        try { judged(source, [], null); } catch { throw new HostError({ tag: 'permission-denied' }); }
      } else if (source.startsWith('picked/')) {
        throw new HostError({ tag: 'unsupported', val: VIDEO_PICKED }, VIDEO_PICKED);
      } else if (!source || source.startsWith('/') || source.includes('\\') || source.split('/').some((p) => !p || p === '.' || p === '..')) {
        throw new HostError({ tag: 'unsupported', val: `${source} is not a path inside the app's assets` });
      }
      const id = String(videoCall('video.open', { source }).json.ok);
      videos.set(id, { frame: null, kept: new Map() });
      return BigInt(id);
    },
    play: (v) => videoControl(v, 'play'),
    pause: (v) => videoControl(v, 'pause'),
    seek: (v, millis) => videoControl(v, 'seek', Number(millis)),
    setLooping: (v, looping) => videoControl(v, 'looping', !!looping),
    setMuted: (v, muted) => videoControl(v, 'muted', !!muted),
    setVolume(v, volume) {
      if (!Number.isFinite(volume)) throw new HostError({ tag: 'unsupported', val: 'a volume is a number from 0.0 to 1.0' });
      videoControl(v, 'volume', Math.min(1, Math.max(0, volume)));
    },
    startFloating(v) {
      videoOf(v);
      videoCall('video.float', { id: String(v), on: true });
    },
    stopFloating(v) {
      if (!videos.has(String(v))) return;
      bridge.call('video.float', { id: String(v), on: false });
    },
    floating(v) {
      if (!videos.has(String(v))) return false;
      return Boolean(bridge.call('video.floating', { id: String(v) }).json.ok);
    },
    setRate(v, rate) {
      if (!Number.isFinite(rate)) throw new HostError({ tag: 'unsupported', val: 'a rate is a number from 0.25 to 4.0' });
      videoControl(v, 'rate', Math.min(4, Math.max(0.25, rate)));
    },
    state(v) {
      videoOf(v);
      const s = videoCall('video.state', { id: String(v) }).json.ok;
      return { ...s, positionMillis: BigInt(s.positionMillis), durationMillis: BigInt(s.durationMillis) };
    },
    draw: (c, v, a) => drawVideo(c, v, geo(a)),
    drawRound: (c, v, a, r) => drawVideo(c, v, geo(a, r)),
    close(v) {
      const entry = videos.get(String(v));
      if (!entry) return;
      videos.delete(String(v));
      for (const kept of entry.kept.values()) ui.c_forget(kept.canvas, kept.image);
      bridge.call('video.close', { id: String(v) });
    },
  };
  Object.assign(impl, senses({ allows, bridge, present: () => ctx.present(), facts: ctx.senses || {} }));
  // Serial and USB devices the person picks (IC-992), through the
  // browser's Web Serial and WebUSB where it has them.
  Object.assign(impl, tabDevices({ allows, bridge, present: () => ctx.present(), facts: ctx.devices || {} }));
  // Haptics, motion and unlock: a tab has no sensor or sheet for them, so it
  // answers as a computer without the feature does (not available, nothing to
  // read, nothing to tap, unlock unavailable with a reason) and shows no
  // notice. A Mac with Touch ID can unlock; a tab cannot, so it says no.
  impl['krate:ui/haptics'] = { available: () => false, play() {}, impact() {} };
  impl['krate:ui/motion'] = { available: () => false, read: () => undefined };
  impl['krate:ui/unlock'] = {
    available: () => false,
    check: () => ({ tag: 'unavailable', val: 'This device cannot check it is you.' }),
  };
  // Printing what the window shows (krate:ui/print, IC-992): through the
  // browser's own print dialog, where the person picks the printer (or a
  // PDF), as the system's dialog does on a computer. Each page is the
  // window's frame as it is when the app asks, the desktop's limits and
  // words (phase3_gui_host.rs). A browser does not say whether the person
  // printed or cancelled, so once its dialog closes the answer is printed.
  const MAX_PRINT_PAGES = 100;
  const printPages = [];
  const printPage = (w) => {
    const page = ctx.capture ? ctx.capture(w.toString()) : null;
    if (!page) throw new HostError({ tag: 'invalid-window' });
    return page;
  };
  const printNow = (title, pages) => {
    const { json } = bridge.call('print.pages', { title: String(title || ''), pages }, pages.map((p) => p.rgba.buffer));
    if (json.err) throw new HostError(json.err);
    return json.ok;
  };
  impl['krate:ui/print'] = {
    window: (w, title) => printNow(title, [printPage(w)]),
    addPage(w) {
      if (printPages.length >= MAX_PRINT_PAGES) {
        throw new HostError({ tag: 'platform', val: `a document holds at most ${MAX_PRINT_PAGES} pages; finish this one first` });
      }
      printPages.push(printPage(w));
      return printPages.length;
    },
    finish(w, title) {
      // The window must still be the app's, like every other call.
      printPage(w);
      const pages = printPages.splice(0);
      if (!pages.length) throw new HostError({ tag: 'platform', val: 'no pages were added to print' });
      return printNow(title, pages);
    },
  };
  // A printer the person picks (krate:print, IC-986): a tab reaches no
  // printer without the browser's own dialog each time, and an app on this
  // interface prints with no dialog, so every call answers unavailable, in
  // words, rather than pretend. In a tab an app prints what its window
  // shows (krate:ui/print, above), and raw ZPL or ESC/POS goes to a label
  // printer the manifest names as a USB device (krate:usb).
  const PRINT_HERE = 'Printing to a printer you pick works in Krate on a computer, not in a browser tab. Open the app in Krate to print.';
  const noPrinter = () => { throw new HostError({ tag: 'unavailable', val: PRINT_HERE }, PRINT_HERE); };
  impl['krate:print/printers'] = {
    remembered: noPrinter,
    pick: noPrinter,
    printDocument: noPrinter,
    printRaw: noPrinter,
  };

  // Every interface the component imports: what this file implements,
  // and the hub's refusal for anything else -- including whole interfaces.
  const imports = {};
  const refusals = ctx.meta.refusals || {};
  const names = new Set([...Object.keys(refusals).map(bare), ...Object.keys(impl), ...(ctx.meta.imports || []).map(bare)]);
  for (const name of names) {
    const own = impl[name] || {};
    const table = Object.entries(refusals).find(([k]) => bare(k) === name)?.[1] || {};
    const byCamel = Object.fromEntries(Object.entries(table).map(([f, shape]) => [camel(f), [f, shape]]));
    const iface = new Proxy(own, {
      get(target, prop) {
        if (prop in target) return target[prop];
        if (typeof prop !== 'string') return undefined;
        const [fname, shape] = byCamel[prop] || [prop, null];
        return refusalStub(name, fname, shape, ctx.notice);
      },
      has() { return true; },
    });
    imports[name] = iface;
  }
  if (ctx.meta && ctx.meta.profile3d) profileImports(imports, ctx);
  return imports;
}

/// `?profile3d=1` (the proofs): every import's calls and time, written
/// to stderr each 120 presents of a 3D scene or a GPU surface, beside the
/// whole loop's time.
function profileImports(imports, ctx) {
  const tally = {};
  let n = 0;
  let since = performance.now();
  for (const [iname, iface] of Object.entries(imports)) {
    const short = iname.replace(/^krate:/, '').replace(/@.*$/, '');
    imports[iname] = new Proxy(iface, {
      get(target, prop) {
        const fn = target[prop];
        if (typeof fn !== 'function' || typeof prop !== 'string' || /^[A-Z]/.test(prop)) return fn;
        const key = `${short}.${prop}`;
        return (...a) => {
          const t = performance.now();
          try { return fn(...a); } finally {
            const e = tally[key] || (tally[key] = [0, 0]);
            e[0] += 1; e[1] += performance.now() - t;
            if ((key === 'gfx/scene3d.present' || key === 'gpu/gpu.present') && ++n % 120 === 0) {
              const now = performance.now();
              const top = Object.entries(tally).sort((x, y) => y[1][1] - x[1][1]).slice(0, 8)
                .map(([k, [c, ms]]) => `${k} x${(c / 120).toFixed(0)} ${(ms / 120).toFixed(2)}ms`);
              ctx.output(2, `profile3d loop ${((now - since) / 120).toFixed(2)}ms: ${top.join(', ')}\n`);
              since = now;
              for (const k in tally) delete tally[k];
            }
          }
        };
      },
    });
  }
}

// ------------------------------------------------------------ devices
// Serial and USB devices the person picks, in a tab (IC-992): krate:serial
// through the browser's Web Serial, krate:usb through WebUSB, in Chrome and
// Edge. As on desktop (crates/runtime/src/phase2_host.rs admit_serial,
// admit_usb_any; serial_host.rs; usb_host.rs) every call is admitted here
// first -- the grant, then what the app handed over, in the desktop's own
// words -- before anything reaches the page (devices.js), which holds the
// handles and the picked devices and asks the browser. A browser without
// the API answers every call `unavailable`, in words that say where it
// works.

/// The words a browser without Web Serial or WebUSB gives (devices.js).
export const NO_SERIAL = 'This browser cannot reach a serial device. Open the app in Chrome or Edge, or in Krate on a computer.';
export const NO_USB = 'This browser cannot reach a USB device. Open the app in Chrome or Edge, or in Krate on a computer.';
/// serial_host.rs and usb_host.rs.
const SERIAL_MIN_BAUD = 50;
const SERIAL_MAX_BAUD = 4000000;
const DEVICE_MAX_WAIT_MS = 60000;
const DEVICE_MAX_IO = 65536;
const USB_MAX_CONTROL = 4096;

function tabDevices({ allows, bridge, present, facts }) {
  const fail = (payload) => new HostError(payload);
  const ask = (op, args, transfer) => {
    const answer = bridge.call(op, args || {}, transfer);
    if (answer.json.err) throw fail(answer.json.err);
    return answer;
  };
  // A handle crosses as a number; one past what a number holds exactly was
  // never handed out (handles count up from 1).
  const handleOf = (h) => (typeof h === 'bigint' ? (h <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(h) : -1) : Number(h));
  const copy = (b) => (b instanceof Uint8Array ? b.slice() : new Uint8Array(b || []));

  // ------------------------------------------------------------ serial
  const serialAdmit = () => {
    if (!facts.serial) throw fail({ tag: 'unavailable', val: NO_SERIAL });
    if (!allows('device.serial')) {
      throw fail({ tag: 'not-allowed', val: 'this app did not ask for device.serial, so it cannot talk to a serial device' });
    }
  };
  const serialWait = (ms) => {
    if (ms > DEVICE_MAX_WAIT_MS) throw fail({ tag: 'bad-settings', val: `a wait is at most ${DEVICE_MAX_WAIT_MS} milliseconds, not ${ms}` });
  };
  const ports = {
    pick(title) {
      serialAdmit();
      present();
      const port = ask('serial.pick', { title: String(title) }).json.ok;
      return port ? { handle: BigInt(port.handle), name: port.name } : undefined;
    },
    open(port, settings) {
      serialAdmit();
      // serial_host.rs Settings::check, before the handle is looked at.
      if (!(settings.baudRate >= SERIAL_MIN_BAUD && settings.baudRate <= SERIAL_MAX_BAUD)) {
        throw fail({ tag: 'bad-settings', val: `a baud rate is from ${SERIAL_MIN_BAUD} to ${SERIAL_MAX_BAUD}, not ${settings.baudRate}` });
      }
      if (!(settings.dataBits >= 5 && settings.dataBits <= 8)) {
        throw fail({ tag: 'bad-settings', val: `data bits are 5, 6, 7 or 8, not ${settings.dataBits}` });
      }
      serialWait(settings.readTimeoutMs);
      ask('serial.open', {
        handle: handleOf(port),
        settings: { baudRate: settings.baudRate, dataBits: settings.dataBits, parity: settings.parity, stopBits: settings.stopBits, readTimeoutMs: settings.readTimeoutMs },
      });
    },
    read(port, max, timeoutMs) {
      serialAdmit();
      if (timeoutMs !== undefined) serialWait(timeoutMs);
      const { body } = ask('serial.read', { handle: handleOf(port), max, timeout: timeoutMs === undefined ? null : timeoutMs });
      return new Uint8Array(body);
    },
    write(port, bytes) {
      serialAdmit();
      if (bytes.length > DEVICE_MAX_IO) {
        throw fail({ tag: 'bad-settings', val: `a write is at most ${DEVICE_MAX_IO} bytes, not ${bytes.length}; write the rest in another call` });
      }
      const data = copy(bytes);
      ask('serial.write', { handle: handleOf(port), bytes: data }, [data.buffer]);
    },
    close(port) {
      if (!facts.serial) return;
      bridge.call('serial.close', { handle: handleOf(port) });
    },
  };

  // --------------------------------------------------------------- usb
  // phase2_host.rs admit_usb_any: some model the manifest names, allowed.
  // The page checks the picked device's own ids against the same list.
  const usbAdmit = () => {
    if (!facts.usb) throw fail({ tag: 'unavailable', val: NO_USB });
    const models = (facts.usbModels || []).filter((ids) => allows(`device.usb:${ids}`));
    if (!models.length) {
      throw fail({ tag: 'not-allowed', val: 'this app did not ask for device.usb, so it cannot talk to a USB device' });
    }
  };
  const usbWait = (ms) => {
    if (!(ms >= 1 && ms <= DEVICE_MAX_WAIT_MS)) throw fail({ tag: 'bad-request', val: `a wait is from 1 to ${DEVICE_MAX_WAIT_MS} milliseconds, not ${ms}` });
  };
  const transferSize = (n) => {
    if (n > DEVICE_MAX_IO) throw fail({ tag: 'bad-request', val: `a transfer is at most ${DEVICE_MAX_IO} bytes, not ${n}; send the rest in another call` });
  };
  const controlSize = (n) => {
    if (n > USB_MAX_CONTROL) throw fail({ tag: 'bad-request', val: `a control transfer is at most ${USB_MAX_CONTROL} bytes, not ${n}` });
  };
  const setupOf = (s) => ({ requestType: s.requestType, recipient: s.recipient, request: s.request, value: s.value, index: s.index });
  const usbIn = (kind) => (device, endpoint, max, timeoutMs) => {
    usbAdmit();
    usbWait(timeoutMs);
    const { body } = ask('usb.in', { handle: handleOf(device), kind, endpoint, max, timeout: timeoutMs });
    return new Uint8Array(body);
  };
  const usbOut = (kind) => (device, endpoint, bytes, timeoutMs) => {
    usbAdmit();
    usbWait(timeoutMs);
    transferSize(bytes.length);
    const data = copy(bytes);
    ask('usb.out', { handle: handleOf(device), kind, endpoint, bytes: data, timeout: timeoutMs }, [data.buffer]);
  };
  const usbDevices = {
    pick(title) {
      usbAdmit();
      present();
      const d = ask('usb.pick', { title: String(title) }).json.ok;
      return d ? { handle: BigInt(d.handle), name: d.name, vendorId: d.vendorId, productId: d.productId } : undefined;
    },
    claim(device, number) {
      usbAdmit();
      ask('usb.claim', { handle: handleOf(device), number });
    },
    bulkIn: usbIn('bulk'),
    bulkOut: usbOut('bulk'),
    interruptIn: usbIn('interrupt'),
    interruptOut: usbOut('interrupt'),
    controlIn(device, setup, length, timeoutMs) {
      usbAdmit();
      usbWait(timeoutMs);
      controlSize(length);
      const { body } = ask('usb.control-in', { handle: handleOf(device), setup: setupOf(setup), length, timeout: timeoutMs });
      return new Uint8Array(body);
    },
    controlOut(device, setup, data, timeoutMs) {
      usbAdmit();
      usbWait(timeoutMs);
      controlSize(data.length);
      const bytes = copy(data);
      ask('usb.control-out', { handle: handleOf(device), setup: setupOf(setup), data: bytes, timeout: timeoutMs }, [bytes.buffer]);
    },
    close(device) {
      if (!facts.usb) return;
      bridge.call('usb.close', { handle: handleOf(device) });
    },
  };

  return {
    'krate:serial/ports': ports,
    'krate:usb/devices': usbDevices,
  };
}

// ------------------------------------------------------------- senses
// The device's senses in a tab (IC-974): notifications, where the device
// is, the share sheet, speaking aloud, the camera and the microphone. Each
// is the desktop's interface with the desktop's grant, checked here before
// anything reaches the page, so an app without the capability is refused
// without the browser ever asking the person. With the grant, the page
// asks the browser (player.js), and the browser's own "no" comes back as
// the refusal the desktop gives when the system says no. The checks on
// what an app hands over -- a notification's length, a file's name, a
// line's length, a camera's size -- are the desktop's, word for word, from
// the files named beside each.

/// What crates/runtime/src/desktop_host.rs check_notification refuses.
const MAX_TITLE_BYTES = 256;
const MAX_BODY_BYTES = 2048;
// char::is_control: the C0 and C1 control characters.
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;
const utf8 = (s) => new TextEncoder().encode(s).length;
/// crates/runtime/src/speech_synthesis.rs.
const MAX_TEXT_CHARS = 4000;
const MIN_RATE = 0.5;
const MAX_RATE = 2.0;
/// crates/runtime/src/camera_capture.rs.
const MAX_FRAME_PIXELS = 3840 * 2160;
/// crates/runtime/src/audio_capture.rs.
const MIN_SAMPLE_RATE = 8000;
const MAX_SAMPLE_RATE = 192000;
const MAX_CHANNELS = 8;
const MAX_READ_BYTES = 1024 * 1024;
const MAX_CAPTURE_BUFFER_BYTES = 8 * 1024 * 1024;
/// The microphone's ring between the page's audio thread and this worker:
/// samples as the browser hears them, newest kept, 8 MB as on desktop.
export const MIC_SAMPLES = 1 << 21;
// Its control words.
export const MIC_WRITTEN = 0;
export const MIC_CHANNELS = 1;
export const MIC_RATE = 2;
export const MIC_FAILED = 3;
export const MIC_WORDS = 8;
/// What the page puts in MIC_FAILED, and what each says to the app.
export const MIC_FAILURES = {
  1: { tag: 'platform', val: 'the microphone was not allowed: the browser said no. Allow it in the browser\'s settings for this site, then open the app again' },
  2: { tag: 'device-unavailable' },
  3: { tag: 'platform', val: 'the microphone could not start: another app may be using it' },
  4: { tag: 'unsupported', val: 'this browser cannot use a microphone' },
};
/// An f32 as Rust's Display writes it ("2.5", "3", "0.1").
const f32 = (v) => String(Number.isFinite(v) ? Number(Math.fround(v).toPrecision(7)) : v);

function senses({ allows, bridge, present, facts }) {
  const fail = (payload) => new HostError(payload);
  const ask = (op, args, transfer) => {
    const answer = bridge.call(op, args || {}, transfer);
    if (answer.json.err) throw fail(answer.json.err);
    return answer;
  };

  // ------------------------------------------------------- notifications
  // As desktop_host::notify: the grant, then the text, then the service.
  const notify = {
    show(title, body) {
      if (!allows('ui.notify')) throw fail({ tag: 'denied' });
      if (!String(title).trim()) throw fail({ tag: 'invalid-content', val: 'a notification needs a title' });
      if (utf8(title) > MAX_TITLE_BYTES || utf8(body) > MAX_BODY_BYTES) throw fail({ tag: 'invalid-content', val: 'the notification text was too long' });
      if (CONTROL.test(title) || CONTROL.test(body)) throw fail({ tag: 'invalid-content', val: 'the notification text contained control characters' });
      // What the app drew last stays on screen if the person is asked.
      present();
      ask('notify.show', { title, body });
    },
  };

  // As Phase3GuiHost::notice_post: the grant, the id, then as notify.
  const NOTICE_ID = /^[A-Za-z0-9_-]{1,64}$/;
  const notifications = {
    post(id, title, body) {
      if (!allows('ui.notify')) throw fail({ tag: 'denied' });
      if (!NOTICE_ID.test(String(id))) throw fail({ tag: 'invalid-content', val: 'a notification id is letters, digits, - and _, up to 64' });
      if (!String(title).trim()) throw fail({ tag: 'invalid-content', val: 'a notification needs a title' });
      if (utf8(title) > MAX_TITLE_BYTES || utf8(body) > MAX_BODY_BYTES) throw fail({ tag: 'invalid-content', val: 'the notification text was too long' });
      if (CONTROL.test(title) || CONTROL.test(body)) throw fail({ tag: 'invalid-content', val: 'the notification text contained control characters' });
      present();
      ask('notify.show', { title, body, id });
    },
    withdraw(id) {
      if (!allows('ui.notify') || !NOTICE_ID.test(String(id))) return;
      ask('notify.withdraw', { id });
    },
  };

  // ------------------------------------------------------------ location
  // As Phase3GuiHost::location: without location.read the answer is
  // not-allowed and the browser is never asked. The first ask starts the
  // browser looking and answers finding.
  const location = {
    available: () => Boolean(facts.geolocation),
    current() {
      if (!allows('location.read')) throw fail({ tag: 'not-allowed' });
      const p = ask('location.current').json.ok;
      const opt = (v) => (v === null || v === undefined || !Number.isFinite(v) ? undefined : v);
      return {
        latitude: p.latitude,
        longitude: p.longitude,
        accuracy: p.accuracy,
        altitude: opt(p.altitude),
        speed: opt(p.speed),
        course: opt(p.course),
        ageMs: BigInt(Math.max(0, Math.round(p.age_ms))),
      };
    },
  };

  // --------------------------------------------------------------- share
  // As Phase3GuiHost::share: no capability (the person's pick in the sheet
  // is the grant), and the same checks on what is offered.
  const share = {
    share(w, text, url, files) {
      const empty = (s) => s === undefined || s === null || !String(s).trim();
      if (empty(text) && empty(url) && !files.length) throw fail({ tag: 'invalid', val: 'nothing to share' });
      for (const f of files) {
        const n = String(f.name);
        // A plain name: no folder in it, not hidden, not empty. A tab
        // refuses \ as Windows does, wherever it runs.
        if (!n.trim() || /[\/\\]/.test(n) || n === '.' || n === '..' || n.startsWith('.')) {
          throw fail({ tag: 'invalid', val: `a file name must be a plain name, not ${JSON.stringify(n)}` });
        }
      }
      const total = files.reduce((t, f) => t + f.data.length, 0) + (text ? utf8(text) : 0) + (url ? utf8(url) : 0);
      if (total > 64 * 1024 * 1024) throw fail({ tag: 'invalid', val: 'more than 64 MB to share' });
      present();
      const copies = files.map((f) => ({ name: String(f.name), data: f.data.slice() }));
      return ask('share', { text: text ?? null, url: url ?? null, files: copies }, copies.map((c) => c.data.buffer)).json.ok === true;
    },
  };

  // ------------------------------------------------------ speaking aloud
  // As the desktop's speech::synthesis host: speech is sound, so it is
  // audio.playback's to allow, and stop is always allowed.
  const sound = () => { if (!allows('audio.playback')) throw fail({ tag: 'permission-denied' }); };
  const synthesis = {
    voices() {
      sound();
      return ask('speech.voices').json.ok.map((v) => ({ id: v.id, name: v.name, language: v.language }));
    },
    say(text, voice, rate) {
      sound();
      if (!String(text).trim()) throw fail({ tag: 'invalid-request', val: 'there is no text to say' });
      const chars = [...String(text)].length;
      if (chars > MAX_TEXT_CHARS) throw fail({ tag: 'invalid-request', val: `${chars} characters is more than one say takes (${MAX_TEXT_CHARS}); split it` });
      const r = rate === undefined ? 1 : rate;
      if (!(r >= MIN_RATE && r <= MAX_RATE)) throw fail({ tag: 'invalid-request', val: `rate ${f32(r)} is outside ${f32(MIN_RATE)} to ${f32(MAX_RATE)}` });
      ask('speech.say', { text: String(text), voice: voice ?? null, rate: r });
    },
    stop() { bridge.call('speech.stop', {}); },
    speaking() {
      sound();
      return ask('speech.speaking').json.ok === true;
    },
  };

  // -------------------------------------------------------------- camera
  // As camera_capture.rs: the grant on every call but stop and close, the
  // config checked before any device is touched, at most four streams,
  // nothing captured (and the browser's camera light off) until start, the
  // newest frame only. The stream lives on the page, which has the camera.
  const camDenied = () => !allows('camera.capture');
  const camera = {
    devices() {
      if (camDenied()) throw fail({ tag: 'permission-denied' });
      return ask('camera.devices').json.ok;
    },
    open(device, config) {
      if (camDenied()) throw fail({ tag: 'permission-denied' });
      const { width, height, fps } = config;
      if (width === 0 || height === 0) throw fail({ tag: 'unsupported', val: 'width and height must both be greater than zero' });
      if (width * height > MAX_FRAME_PIXELS) throw fail({ tag: 'unsupported', val: `${width}x${height} is larger than the ${MAX_FRAME_PIXELS}-pixel limit` });
      if (fps === 0 || fps > 240) throw fail({ tag: 'unsupported', val: 'fps must be between 1 and 240' });
      return BigInt(ask('camera.open', { device: String(device), width, height, fps }).json.ok);
    },
    info(id) {
      if (camDenied()) throw fail({ tag: 'permission-denied' });
      const i = ask('camera.info', { id: id.toString() }).json.ok;
      return { width: i.width, height: i.height, fps: i.fps, format: 'rgba8' };
    },
    start(id) {
      if (camDenied()) throw fail({ tag: 'permission-denied' });
      ask('camera.start', { id: id.toString() });
    },
    // Not behind the grant: stopping and closing are how an app turns the
    // camera off.
    stop(id) { ask('camera.stop', { id: id.toString() }); },
    read(id) {
      if (camDenied()) throw fail({ tag: 'permission-denied' });
      const { json, body } = ask('camera.read', { id: id.toString() });
      if (!json.ok) return undefined;
      return { bytes: new Uint8Array(body), width: json.ok.width, height: json.ok.height, elapsedMillis: BigInt(json.ok.elapsed) };
    },
    close(id) { ask('camera.close', { id: id.toString() }); },
  };

  // ---------------------------------------------------------- microphone
  // As audio_capture.rs: the grant on every call, the config checked first,
  // nothing heard until start, the default microphone converted to exactly
  // the rate, channels and format the app asked for -- the desktop's own
  // converter (CaptureConverter), here -- and at most 8 MB kept unread,
  // the oldest dropped first. The page's audio thread writes what the
  // browser hears into shared memory; read takes it from there, with no
  // call to the page.
  const mics = new Map();
  const micDenied = () => { if (!allows('audio.capture')) throw fail({ tag: 'permission-denied' }); };
  const mic = (id) => {
    const m = mics.get(id.toString());
    if (!m) throw fail({ tag: 'invalid-stream' });
    return m;
  };
  const pushSample = (m, v) => {
    const s = Math.max(-1, Math.min(1, v));
    if (m.float) { m.dv.setFloat32(m.len, s, true); m.len += 4; } else { m.dv.setInt16(m.len, Math.trunc(s * 32767), true); m.len += 2; }
  };
  // Everything the browser heard since the last read, converted.
  const drain = (m) => {
    const written = Atomics.load(m.ctrl, MIC_WRITTEN);
    let avail = (written - m.at) | 0;
    if (avail > MIC_SAMPLES) { m.at = (written - MIC_SAMPLES) | 0; avail = MIC_SAMPLES; }
    const ch = Atomics.load(m.ctrl, MIC_CHANNELS) || 1;
    const inRate = Atomics.load(m.ctrl, MIC_RATE);
    const frames = Math.floor(avail / ch);
    if (!frames || !inRate) return;
    const most = Math.ceil((frames * m.rate) / inRate + 1) * m.channels * m.width;
    if (m.len + most > m.out.length) {
      const grown = new Uint8Array(Math.max(m.out.length * 2, m.len + most));
      grown.set(m.out.subarray(0, m.len));
      m.out = grown;
      m.dv = new DataView(grown.buffer);
    }
    const mask = MIC_SAMPLES - 1;
    const frame = new Float32Array(ch);
    let at = m.at;
    for (let i = 0; i < frames; i++) {
      for (let c = 0; c < ch; c++) { frame[c] = m.ring[at & mask]; at = (at + 1) | 0; }
      m.acc += m.rate;
      while (m.acc >= inRate) {
        m.acc -= inRate;
        if (m.channels === 1) {
          let sum = 0;
          for (let c = 0; c < ch; c++) sum += frame[c];
          pushSample(m, sum / ch);
        } else {
          for (let c = 0; c < m.channels; c++) pushSample(m, frame[ch === 1 ? 0 : Math.min(c, ch - 1)]);
        }
      }
    }
    m.at = at;
    // Bounded as on desktop: the newest 8 MB, whole samples.
    if (m.len > MAX_CAPTURE_BUFFER_BYTES) {
      const drop = m.len - MAX_CAPTURE_BUFFER_BYTES;
      m.out.copyWithin(0, drop, m.len);
      m.len -= drop;
    }
  };
  const capture = {
    open(config) {
      micDenied();
      const { sampleRate, channels, format, bufferFrames } = config;
      if (!(sampleRate >= MIN_SAMPLE_RATE && sampleRate <= MAX_SAMPLE_RATE)) throw fail({ tag: 'unsupported', val: `sample rate must be between ${MIN_SAMPLE_RATE} and ${MAX_SAMPLE_RATE} Hz` });
      if (!(channels >= 1 && channels <= MAX_CHANNELS)) throw fail({ tag: 'unsupported', val: `channels must be between 1 and ${MAX_CHANNELS}` });
      if (!(bufferFrames > 0)) throw fail({ tag: 'unsupported', val: 'buffer-frames must be greater than zero' });
      const ring = new SharedArrayBuffer(MIC_SAMPLES * 4);
      const ctrl = new SharedArrayBuffer(MIC_WORDS * 4);
      const id = ask('mic.open', { ring, ctrl }).json.ok;
      const float = format === 'float32';
      const out = new Uint8Array(1 << 16);
      mics.set(String(id), {
        ring: new Float32Array(ring), ctrl: new Int32Array(ctrl), at: 0, acc: 0, started: false,
        rate: sampleRate, channels, float, width: float ? 4 : 2, out, dv: new DataView(out.buffer), len: 0,
      });
      return BigInt(id);
    },
    start(id) {
      micDenied();
      const m = mic(id);
      ask('mic.start', { id: id.toString() });
      m.started = true;
    },
    stop(id) {
      micDenied();
      const m = mic(id);
      ask('mic.stop', { id: id.toString() });
      m.started = false;
    },
    read(id, maxBytes) {
      micDenied();
      const m = mic(id);
      const failed = MIC_FAILURES[Atomics.load(m.ctrl, MIC_FAILED)];
      if (failed) throw fail(failed);
      if (!m.started) return new Uint8Array(0);
      drain(m);
      const n = Math.min(maxBytes, MAX_READ_BYTES, m.len);
      const out = m.out.slice(0, n);
      m.out.copyWithin(0, n, m.len);
      m.len -= n;
      return out;
    },
  };

  return {
    'krate:ui/notify': notify,
    'krate:ui/notifications': notifications,
    'krate:ui/location': location,
    'krate:ui/share': share,
    'krate:speech/synthesis': synthesis,
    'krate:camera/types': {},
    'krate:camera/capture': camera,
    'krate:audio/capture': capture,
  };
}
