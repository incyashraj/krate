// An app's files in a browser tab (IC-1010).
//
// On a computer an app reads and writes paths in its own folder, and in a
// folder the person picked (`picked/<token>/...`). In a tab the app's own
// folder is the browser's private storage for this site (the Origin Private
// File System), one folder per app under its storage key, so what an app
// keeps -- its settings, its saves, a game's data copied from a folder the
// person picked once -- is there the next time it opens. A picked folder is
// read in place and only read: the browser's folder handle, the files of an
// <input webkitdirectory>, or a .zip of the folder (a phone's only way to
// hand over a folder).
//
// This worker does the browser's async file work for the app, whose own
// worker is blocked in run() and cannot await anything: the app's worker
// asks over a bridge (bridge.js, the same shared-memory call the page
// answers) and waits on Atomics until the answer is written. Files are read
// a window at a time, straight from storage: nothing is held whole, so an
// app's hundreds of MB never meet the tab's 16 MB file door (K-1391).
//
// The app's worker has already judged every path (WebGrants::check_fs, the
// desktop's grant and path rules): what arrives here is normalized, has no
// `..`, and is allowed. This file only maps it onto storage.
//
// Messages from the page: { t: 'start', folder, bridge, port }, then
// { t: 'mount', token, kind, ... } for each folder picked (answered with
// { t: 'mounted', token }), { t: 'usage' } and { t: 'forget' }.

import { pageBridge } from './bridge.js';

let root = null; // this app's folder in the browser's storage
let rootWhy = '';
const picked = new Map(); // token -> a read-only tree
const handles = new Map(); // id -> an open file
let nextId = 1;

const fail = (tag, val) => ({ json: { err: val === undefined ? { tag } : { tag, val } } });
const ok = (value, body) => ({ json: { ok: value === undefined ? null : value }, body });
const READ_ONLY = 'a folder you picked is read in a browser tab, never written';

/// The browser's file errors, as krate:fs's.
function fsError(e) {
  const name = e && e.name;
  if (name === 'NotFoundError') return fail('not-found');
  if (name === 'TypeMismatchError') return fail('not-a-directory');
  if (name === 'InvalidModificationError') return fail('io', 'the folder is not empty');
  if (name === 'NoModificationAllowedError') return fail('io', 'the file is open elsewhere in this app');
  if (name === 'QuotaExceededError') return fail('io', 'this browser has no more room for this app; free some space or open it in Krate on a computer');
  if (name === 'NotAllowedError' || name === 'SecurityError') return fail('permission-denied');
  return fail('io', String((e && e.message) || e));
}

// ---------------------------------------------------------------- the app's folder

/// The app's folder: `krate-apps/<storage key, made a safe name>`.
async function appFolder(folder) {
  const top = await navigator.storage.getDirectory();
  const apps = await top.getDirectoryHandle('krate-apps', { create: true });
  return apps.getDirectoryHandle(folder, { create: true });
}

const parts = (path) => (path === '.' ? [] : path.split('/'));
// Folders already found, by path: an engine opening thousands of files in a
// few folders walks each folder once.
const dirs = new Map();
async function dirAt(segs, create) {
  let dir = root;
  let at = '';
  for (const seg of segs) {
    at = at ? `${at}/${seg}` : seg;
    const known = dirs.get(at);
    if (known) { dir = known; continue; }
    dir = await dir.getDirectoryHandle(seg, { create });
    dirs.set(at, dir);
  }
  return dir;
}
const forgetDirs = (path) => {
  for (const key of [...dirs.keys()]) if (key === path || key.startsWith(`${path}/`)) dirs.delete(key);
};

/// What is at `path` in the app's folder: { dir } or { file } (a handle).
async function entryAt(path) {
  const segs = parts(path);
  if (!segs.length) return { dir: root };
  const parent = await dirAt(segs.slice(0, -1), false);
  const name = segs[segs.length - 1];
  const known = dirs.get(path);
  if (known) return { dir: known };
  try {
    return { file: await parent.getFileHandle(name) };
  } catch (e) {
    if (e && e.name !== 'TypeMismatchError') throw e;
    const dir = await parent.getDirectoryHandle(name);
    dirs.set(path, dir);
    return { dir };
  }
}

// ---------------------------------------------------------------- picked folders

/// A folder of the person's, read only, as a tree of { dirs, files }: a
/// directory handle walked as asked, or files known up front (an <input
/// webkitdirectory>'s list, a zip's entries).
function tree() { return { dirs: new Map(), files: new Map() }; }
function addTo(t, path, file) {
  const segs = path.split('/').filter((s) => s && s !== '.');
  if (!segs.length || segs.some((s) => s === '..')) return;
  let node = t;
  for (const seg of segs.slice(0, -1)) {
    if (!node.dirs.has(seg)) node.dirs.set(seg, tree());
    node = node.dirs.get(seg);
  }
  node.files.set(segs[segs.length - 1], file);
}
/// One top folder holding everything (a folder dragged into a zip, or the
/// folder an <input webkitdirectory> was pointed at) is the folder picked.
function unwrap(t) {
  while (t.files.size === 0 && t.dirs.size === 1) t = [...t.dirs.values()][0];
  return t;
}
const HIDDEN_JUNK = /(^|\/)(__MACOSX|\.DS_Store|Thumbs\.db|desktop\.ini)(\/|$)/i;

async function pickedAt(token, rest) {
  const p = picked.get(token);
  if (!p) return null;
  if (p.handle) {
    let dir = p.handle;
    const segs = parts(rest);
    if (!segs.length) return { pdir: dir };
    for (const seg of segs.slice(0, -1)) dir = await dir.getDirectoryHandle(seg);
    const name = segs[segs.length - 1];
    try { return { pfile: await (await dir.getFileHandle(name)).getFile() }; } catch (e) {
      if (e && e.name !== 'TypeMismatchError') throw e;
      return { pdir: await dir.getDirectoryHandle(name) };
    }
  }
  let node = p.tree;
  const segs = parts(rest);
  for (let i = 0; i < segs.length; i++) {
    const seg = segs[i];
    if (i === segs.length - 1 && node.files.has(seg)) return { pfile: node.files.get(seg) };
    node = node.dirs.get(seg);
    if (!node) throw Object.assign(new Error('not found'), { name: 'NotFoundError' });
  }
  return { ptree: node };
}
const splitPicked = (path) => {
  const m = /^picked\/([^/]+)(?:\/(.*))?$/.exec(path);
  return m ? { token: m[1], rest: m[2] || '.' } : null;
};

// ---- zip: the central directory read once, each entry read as asked
const u16 = (v, i) => v.getUint16(i, true);
const u32 = (v, i) => v.getUint32(i, true);
const u64 = (v, i) => Number(v.getBigUint64(i, true));
async function zipTree(file) {
  const tailLen = Math.min(file.size, 65557);
  const tail = new DataView(await file.slice(file.size - tailLen).arrayBuffer());
  let eocd = -1;
  for (let i = tailLen - 22; i >= 0; i--) if (u32(tail, i) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) throw new Error('this is not a .zip file');
  let count = u16(tail, eocd + 10);
  let cdSize = u32(tail, eocd + 12);
  let cdAt = u32(tail, eocd + 16);
  // Zip64: the real numbers are in the zip64 record the locator points at.
  if ((cdAt === 0xffffffff || count === 0xffff) && eocd >= 20 && u32(tail, eocd - 20) === 0x07064b50) {
    const at = u64(tail, eocd - 12);
    const rec = new DataView(await file.slice(at, at + 56).arrayBuffer());
    count = u64(rec, 32);
    cdSize = u64(rec, 40);
    cdAt = u64(rec, 48);
  }
  const cd = new DataView(await file.slice(cdAt, cdAt + cdSize).arrayBuffer());
  const t = tree();
  const dec = new TextDecoder();
  let i = 0;
  for (let n = 0; n < count && i + 46 <= cd.byteLength; n++) {
    if (u32(cd, i) !== 0x02014b50) break;
    const method = u16(cd, i + 10);
    const flags = u16(cd, i + 8);
    const time = u16(cd, i + 12), date = u16(cd, i + 14);
    let csize = u32(cd, i + 20), size = u32(cd, i + 24);
    const nameLen = u16(cd, i + 28), extraLen = u16(cd, i + 30), commentLen = u16(cd, i + 32);
    let local = u32(cd, i + 42);
    const name = dec.decode(new Uint8Array(cd.buffer, i + 46, nameLen));
    // Zip64 sizes and offset, in the order the standard gives them.
    let x = i + 46 + nameLen;
    const xend = x + extraLen;
    while (x + 4 <= xend) {
      const id = u16(cd, x), len = u16(cd, x + 2);
      if (id === 1) {
        let at = x + 4;
        if (size === 0xffffffff) { size = u64(cd, at); at += 8; }
        if (csize === 0xffffffff) { csize = u64(cd, at); at += 8; }
        if (local === 0xffffffff) { local = u64(cd, at); }
      }
      x += 4 + len;
    }
    i = xend + commentLen;
    if (name.endsWith('/') || HIDDEN_JUNK.test(name)) continue;
    const modified = new Date(1980 + (date >> 9), ((date >> 5) & 15) - 1, date & 31, time >> 11, (time >> 5) & 63, (time & 31) * 2).getTime();
    addTo(t, name, { zip: file, local, method, csize, size, encrypted: (flags & 1) === 1, modified });
  }
  return unwrap(t);
}
/// Where an entry's bytes start: after its local header, whose name and
/// extra lengths can differ from the central directory's.
async function zipDataAt(e) {
  if (e.dataAt === undefined) {
    const h = new DataView(await e.zip.slice(e.local, e.local + 30).arrayBuffer());
    if (u32(h, 0) !== 0x04034b50) throw new Error('the .zip is damaged');
    e.dataAt = e.local + 30 + u16(h, 26) + u16(h, 28);
  }
  return e.dataAt;
}

// ---------------------------------------------------------------- open files

/// One open file. Reads come a window at a time; a file the app writes is
/// written through the browser's synchronous handle where it has one (a
/// worker's createSyncAccessHandle), else a writable stream kept until close.
class Reader {
  constructor(blob) { this.blob = blob; this.size = blob.size; this.modified = blob.lastModified || 0; }
  async read(at, len) { return new Uint8Array(await this.blob.slice(at, at + len).arrayBuffer()); }
  async close() {}
}
/// A compressed zip entry: inflated as a stream, in order; a read behind
/// where the stream has reached starts it again (rare: engines read files
/// front to back, and a copy always does).
class ZipReader {
  constructor(e) { this.e = e; this.size = e.size; this.modified = e.modified; this.stream = null; }
  async start() {
    const from = await zipDataAt(this.e);
    const body = this.e.zip.slice(from, from + this.e.csize).stream();
    this.stream = body.pipeThrough(new DecompressionStream('deflate-raw')).getReader();
    this.pos = 0;
    this.left = new Uint8Array(0);
  }
  async read(at, len) {
    if (!this.stream || at < this.pos) await this.start();
    const out = new Uint8Array(Math.max(0, Math.min(len, this.size - at)));
    let filled = 0;
    while (filled < out.length) {
      if (!this.left.length) {
        const { done, value } = await this.stream.read();
        if (done) break;
        this.left = value;
      }
      // Bytes before `at` are passed over.
      const skip = Math.min(this.left.length, Math.max(0, at - this.pos));
      if (skip) { this.left = this.left.subarray(skip); this.pos += skip; continue; }
      const take = Math.min(this.left.length, out.length - filled);
      out.set(this.left.subarray(0, take), filled);
      this.left = this.left.subarray(take);
      this.pos += take;
      filled += take;
    }
    return out.subarray(0, filled);
  }
  async close() { if (this.stream) await this.stream.cancel().catch(() => {}); }
}
class Writer {
  constructor(path, fileHandle) { this.path = path; this.fh = fileHandle; }
  async open(mode) {
    if (typeof this.fh.createSyncAccessHandle === 'function') {
      this.sync = await this.fh.createSyncAccessHandle();
      if (mode === 'write') this.sync.truncate(0);
      this.size = this.sync.getSize();
    } else {
      this.stream = await this.fh.createWritable({ keepExistingData: mode !== 'write' });
      this.size = mode === 'write' ? 0 : (await this.fh.getFile()).size;
    }
    this.modified = Date.now();
  }
  async read(at, len) {
    if (this.sync) {
      const out = new Uint8Array(Math.max(0, Math.min(len, this.size - at)));
      const n = this.sync.read(out, { at });
      return out.subarray(0, n);
    }
    // Without a synchronous handle what was written shows only once closed.
    const f = await this.fh.getFile();
    return new Uint8Array(await f.slice(at, at + len).arrayBuffer());
  }
  async write(at, data) {
    if (this.sync) {
      const n = this.sync.write(data, { at });
      this.size = Math.max(this.size, at + n);
      this.modified = Date.now();
      return n;
    }
    await this.stream.write({ type: 'write', position: at, data });
    this.size = Math.max(this.size, at + data.length);
    this.modified = Date.now();
    return data.length;
  }
  async close() {
    if (this.sync) { this.sync.flush(); this.sync.close(); this.sync = null; }
    if (this.stream) { await this.stream.close(); this.stream = null; }
  }
}
// The files the app holds open for writing, by path: a read of one goes
// through its handle (a synchronous handle locks the file to everything
// else), and a second open shares it.
const writing = new Map();
const readPaths = new Map();
const stats = {};

function remember(file) {
  const id = nextId++;
  handles.set(id, file);
  return id;
}

// ---------------------------------------------------------------- the calls

async function stat(path) {
  const pk = splitPicked(path);
  if (pk) {
    const at = await pickedAt(pk.token, pk.rest);
    if (!at) return fail('not-found');
    if (at.pfile) return ok({ size: at.pfile.size, modified: at.pfile.modified ?? at.pfile.lastModified ?? 0, dir: false });
    return ok({ size: 0, modified: 0, dir: true });
  }
  const open = writing.get(path);
  if (open) return ok({ size: open.size, modified: open.modified, dir: false });
  const at = await entryAt(path);
  if (at.dir) return ok({ size: 0, modified: 0, dir: true });
  const f = await at.file.getFile();
  return ok({ size: f.size, modified: f.lastModified, dir: false });
}

async function list(path) {
  const pk = splitPicked(path);
  const names = [];
  if (pk) {
    const at = await pickedAt(pk.token, pk.rest);
    if (!at) return fail('not-found');
    if (at.pfile) return fail('not-a-directory');
    if (at.ptree) names.push(...at.ptree.dirs.keys(), ...at.ptree.files.keys());
    else for await (const name of at.pdir.keys()) names.push(name);
  } else {
    const at = await entryAt(path);
    if (!at.dir) return fail('not-a-directory');
    for await (const name of at.dir.keys()) {
      // The browser's own unfinished writes (Safari's .crswap) are not the app's.
      if (!name.endsWith('.crswap')) names.push(name);
    }
  }
  names.sort();
  return ok(names);
}

async function openFile(path, mode) {
  const pk = splitPicked(path);
  if (pk) {
    if (mode !== 'read') return fail('permission-denied', READ_ONLY);
    const at = await pickedAt(pk.token, pk.rest);
    if (!at) return fail('not-found');
    if (!at.pfile) return fail('is-a-directory');
    const e = at.pfile;
    if (e.zip) {
      if (e.encrypted) return fail('io', 'this .zip is locked with a password; make it again without one');
      if (e.method !== 0 && e.method !== 8) return fail('io', 'this .zip uses a kind of compression a browser cannot read; make it again with ordinary compression');
      let reader;
      if (e.method === 0) {
        const from = await zipDataAt(e);
        reader = new Reader(e.zip.slice(from, from + e.size));
      } else reader = new ZipReader(e);
      reader.modified = e.modified;
      return ok({ id: remember(reader), size: e.size, modified: e.modified });
    }
    const r = new Reader(e);
    return ok({ id: remember(r), size: r.size, modified: r.modified });
  }
  const shared = writing.get(path);
  if (shared) {
    if (mode === 'write' && shared.sync) { shared.sync.truncate(0); shared.size = 0; }
    shared.users += 1;
    return ok({ id: remember(shared), size: shared.size, modified: shared.modified });
  }
  const segs = parts(path);
  if (!segs.length) return fail('is-a-directory');
  if (mode === 'read') {
    const at = await entryAt(path);
    if (at.dir) return fail('is-a-directory');
    const r = new Reader(await at.file.getFile());
    // Which of its files an app really reads, and how big each is: the
    // smallest set a person must hand over for it (the page asks, `opened`).
    if (!readPaths.has(path)) readPaths.set(path, r.size);
    return ok({ id: remember(r), size: r.size, modified: r.modified });
  }
  // A write-mode open makes the folders above it, as on a computer.
  const parent = await dirAt(segs.slice(0, -1), true);
  let fh;
  try { fh = await parent.getFileHandle(segs[segs.length - 1], { create: true }); } catch (e) {
    if (e && e.name === 'TypeMismatchError') return fail('is-a-directory');
    throw e;
  }
  const w = new Writer(path, fh);
  await w.open(mode);
  w.users = 1;
  writing.set(path, w);
  return ok({ id: remember(w), size: w.size, modified: w.modified });
}

async function closeFile(id) {
  const f = handles.get(id);
  if (!f) return ok();
  handles.delete(id);
  if (f instanceof Writer) {
    f.users -= 1;
    if (f.users > 0) return ok();
    writing.delete(f.path);
  }
  await f.close();
  return ok();
}

async function removeEntry(path, wantDir) {
  if (splitPicked(path)) return fail('permission-denied', READ_ONLY);
  if (writing.has(path)) return fail('io', 'the file is still open');
  const segs = parts(path);
  const parent = await dirAt(segs.slice(0, -1), false);
  const at = await entryAt(path);
  if (wantDir && !at.dir) return fail('not-a-directory');
  if (!wantDir && at.dir) return fail('is-a-directory');
  // Not recursive, as on a computer: a folder with anything in it stays.
  await parent.removeEntry(segs[segs.length - 1]);
  if (wantDir) forgetDirs(path);
  return ok();
}

async function mkdir(path) {
  if (splitPicked(path)) return fail('permission-denied', READ_ONLY);
  const segs = parts(path);
  if (!segs.length) return fail('already-exists');
  const parent = await dirAt(segs.slice(0, -1), false);
  const name = segs[segs.length - 1];
  // Already there is an error, as std::fs::create_dir says.
  try { await parent.getDirectoryHandle(name); return fail('already-exists'); } catch (e) {
    if (e && e.name === 'TypeMismatchError') return fail('already-exists');
    if (!e || e.name !== 'NotFoundError') throw e;
  }
  dirs.set(path, await parent.getDirectoryHandle(name, { create: true }));
  return ok();
}

/// Copy a whole file, a window at a time, for a rename the browser cannot
/// do in place.
async function copyFile(fromHandle, toParent, toName) {
  const src = await fromHandle.getFile();
  const dst = await toParent.getFileHandle(toName, { create: true });
  const out = await dst.createWritable({ keepExistingData: false });
  for (let at = 0; at < src.size; at += 8 << 20) await out.write(await src.slice(at, at + (8 << 20)).arrayBuffer());
  await out.close();
}

async function rename(from, to) {
  if (splitPicked(from) || splitPicked(to)) return fail('permission-denied', READ_ONLY);
  if (writing.has(from) || writing.has(to)) return fail('io', 'the file is still open');
  const src = await entryAt(from);
  const toSegs = parts(to);
  const toParent = await dirAt(toSegs.slice(0, -1), false);
  const toName = toSegs[toSegs.length - 1];
  const fromSegs = parts(from);
  const fromParent = await dirAt(fromSegs.slice(0, -1), false);
  if (src.file) {
    // Replacing a file is allowed, as on a computer.
    if (typeof src.file.move === 'function') {
      try { await src.file.move(toParent, toName); return ok(); } catch (e) {
        if (!e || (e.name !== 'NotSupportedError' && e.name !== 'InvalidModificationError')) throw e;
      }
    }
    await copyFile(src.file, toParent, toName);
    await fromParent.removeEntry(fromSegs[fromSegs.length - 1]);
    return ok();
  }
  if (typeof src.dir.move === 'function') {
    await src.dir.move(toParent, toName);
    forgetDirs(from);
    return ok();
  }
  return fail('io', 'this browser cannot move a folder');
}

/// Everything in this app's folder: how many bytes, how many files.
async function usage(dir = root) {
  let bytes = 0, files = 0;
  for await (const [name, h] of dir.entries()) {
    if (h.kind === 'directory') {
      const u = await usage(h);
      bytes += u.bytes;
      files += u.files;
    } else if (!name.endsWith('.crswap')) {
      bytes += (await h.getFile()).size;
      files += 1;
    }
  }
  return { bytes, files };
}

const handlers = {
  'fs.stat': ({ path }) => stat(path),
  'fs.list': ({ path }) => list(path),
  'fs.open': ({ path, mode }) => openFile(path, mode),
  'fs.read': async ({ id, at, len }) => {
    const f = handles.get(id);
    if (!f) return fail('io', 'the file is closed');
    return ok(null, await f.read(at, len));
  },
  'fs.write': async ({ id, at, data }) => {
    const f = handles.get(id);
    if (!(f instanceof Writer)) return fail('permission-denied');
    return ok(await f.write(at, data));
  },
  'fs.size': ({ id }) => {
    const f = handles.get(id);
    return f ? ok({ size: f.size, modified: f.modified }) : fail('io', 'the file is closed');
  },
  'fs.close': ({ id }) => closeFile(id),
  'fs.remove-file': ({ path }) => removeEntry(path, false),
  'fs.remove-dir': ({ path }) => removeEntry(path, true),
  'fs.mkdir': ({ path }) => mkdir(path),
  'fs.rename': ({ from, to }) => rename(from, to),
};
// Every call: a path in the app's own folder needs that folder (a private
// window keeps none: Safari's has no storage for a page at all), while a
// picked folder and files already open do not; and a browser error is the
// app's fs-error, never a stopped app.
const guarded = Object.fromEntries(Object.entries(handlers).map(([op, fn]) => [op, async (args) => {
  const own = op === 'fs.rename' || (typeof args.path === 'string' && !splitPicked(args.path));
  if (own && !root) return fail('io', rootWhy || 'this browser keeps no files for this tab');
  const t0 = performance.now();
  try { return await fn(args); } catch (e) { return fsError(e); } finally {
    // What each kind of call costs, for the proofs (`opened`).
    const name = op === 'fs.open' ? `${op}:${args.mode}` : op;
    const st = stats[name] || (stats[name] = { n: 0, ms: 0, bytes: 0 });
    st.n += 1;
    st.ms += performance.now() - t0;
    if (op === 'fs.read') st.bytes += args.len || 0;
  }
}]));

/// Remove everything under `dir`, entry by entry; answers what stayed, by
/// path, with the browser's reason.
async function removeTree(dir, at) {
  const left = [];
  for await (const [name, h] of dir.entries()) {
    if (h.kind === 'directory') left.push(...await removeTree(h, `${at}/${name}`));
    try { await dir.removeEntry(name, { recursive: h.kind === 'directory' }); } catch (e) {
      left.push(`${at}/${name} (${(e && e.name) || e})`);
    }
  }
  return left;
}

let busy = Promise.resolve();
let bridge = null;
self.onmessage = async ({ data }) => {
  switch (data.t) {
    case 'start': {
      try { root = await appFolder(data.folder); } catch (e) {
        rootWhy = 'this browser window keeps no files (a private window keeps none); open the app in an ordinary window';
      }
      bridge = pageBridge(data.bridge, guarded);
      data.port.onmessage = ({ data: msg }) => bridge.onMessage(msg);
      self.postMessage({ t: 'started', ok: Boolean(root), why: rootWhy });
      break;
    }
    case 'mount': {
      try {
        let entry;
        if (data.kind === 'handle') entry = { handle: data.handle };
        else if (data.kind === 'files') {
          const t = tree();
          for (const { file, path } of data.files) {
            if (!HIDDEN_JUNK.test(path)) addTo(t, path, file);
          }
          // webkitRelativePath starts with the folder picked itself.
          entry = { tree: t.files.size === 0 && t.dirs.size === 1 ? [...t.dirs.values()][0] : t };
        } else entry = { tree: await zipTree(data.file) };
        picked.set(data.token, entry);
        self.postMessage({ t: 'mounted', token: data.token });
      } catch (e) {
        self.postMessage({ t: 'mounted', token: data.token, why: String((e && e.message) || e) });
      }
      break;
    }
    case 'usage': {
      let u = { bytes: 0, files: 0 };
      // One walk at a time, and none while the folder is being removed.
      const walk = busy.then(async () => { if (root) u = await usage(); }).catch(() => {});
      busy = walk;
      await walk;
      self.postMessage({ t: 'usage', ...u });
      break;
    }
    case 'opened': {
      self.postMessage({ t: 'opened', files: [...readPaths], stats });
      break;
    }
    case 'forget': {
      // Everything this app kept here, gone; the app must not be running.
      // A file it still held open (a game keeps its log open) locks it, and
      // an app stopped by the page never let go: let go of each first.
      let why = '';
      for (const f of new Set(handles.values())) await f.close().catch(() => {});
      handles.clear();
      writing.clear();
      await busy;
      try {
        const top = await navigator.storage.getDirectory();
        const apps = await top.getDirectoryHandle('krate-apps', { create: true });
        try {
          await apps.removeEntry(data.folder, { recursive: true });
        } catch (e) {
          if (e && e.name === 'NotFoundError') throw e;
          // One entry at a time, so what cannot go is named, and the rest goes.
          const left = await removeTree(await apps.getDirectoryHandle(data.folder), data.folder);
          if (left.length) throw new Error(`${left.length} could not be removed, first ${left[0]}`);
          await apps.removeEntry(data.folder);
        }
      } catch (e) {
        if (!e || e.name !== 'NotFoundError') why = String((e && e.message) || e);
      }
      root = null;
      dirs.clear();
      self.postMessage({ t: 'forgotten', why });
      break;
    }
    default: break;
  }
};
