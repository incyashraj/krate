// An app's own folder and the folder dialog in a browser tab (IC-1010).
//
// Folder Check (evidence/web-player/folder-check.krate, built from
// fixtures/folder-check) published through the hub Worker's own door, here
// in Node over the worker tests' stand-ins, and opened from its link with
// the Player in cloud/worker/player-dist. In Chromium and WebKit, on a
// computer and as a phone, it checks by what the app printed:
//
//   (a) its own folder: a note saved through a rename, 3 MB written in
//       small pieces and read back in others, a seek, a list, a folder made,
//       a non-empty folder kept, `..` and a path outside its grant refused,
//       as on a computer;
//   (b) the folder dialog: a folder picked with the browser's folder input,
//       a .zip of it, and (Chromium) the browser's folder picker, each read
//       the same -- a nested file, a 2 MB file whole and by seeking -- and
//       never written; the app reaches nothing above it;
//   (c) keep it: a second open in the same browser reads what the first
//       saved; the page says how much the app keeps, and its Remove takes
//       it all away, so the next open starts afresh;
//   (d) a phone gets the .zip as its first choice.
//
//   node --experimental-wasm-modules folder-proof.mjs [out.json]
//
// ENGINES limits the engines (chromium,webkit).
import http from 'node:http';
import { readFile, writeFile, mkdtemp, mkdir } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { deflateRawSync, crc32 } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = process.env.DIST || join(repo, 'cloud', 'worker', 'player-dist');
const outJson = process.argv[2] || null;
const port = 8963;
const base = `http://127.0.0.1:${port}`;

// ---- the folder the person picks: a, a nested b, a 2 MB file
const bigOf = (n) => { const b = new Uint8Array(n); for (let i = 0; i < n; i++) b[i] = (i * 7 + (i >> 8)) & 255; return b; };
const BIG = bigOf(2 * 1024 * 1024);
const fnv = (bytes) => {
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) { h ^= BigInt(b); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; }
  return h.toString(16).padStart(16, '0');
};
const BIG_LINE = `len=${BIG.length} fnv=${fnv(BIG)} at1500000=${fnv(BIG.subarray(1500000, 1500004))}`;
const scratch = await mkdtemp(join(tmpdir(), 'krate-folder-proof-'));
const folder = join(scratch, 'Test Folder');
await mkdir(join(folder, 'sub', 'deeper'), { recursive: true });
await writeFile(join(folder, 'a.txt'), 'hello from a');
await writeFile(join(folder, 'sub', 'deeper', 'b.txt'), 'nested b');
await writeFile(join(folder, 'big.bin'), BIG);
// The same folder as a .zip with its top folder inside, as a phone's Files
// app or a computer's "Compress" makes it: one entry stored, the rest
// deflated, a macOS resource fork beside them.
function zip(entries) {
  const locals = [], centrals = [];
  let at = 0;
  for (const { name, data, store } of entries) {
    const body = store ? data : deflateRawSync(data);
    const nameBytes = Buffer.from(name);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0); head.writeUInt16LE(20, 4); head.writeUInt16LE(store ? 0 : 8, 8);
    head.writeUInt32LE(crc32(data), 14); head.writeUInt32LE(body.length, 18); head.writeUInt32LE(data.length, 22);
    head.writeUInt16LE(nameBytes.length, 26);
    const cen = Buffer.alloc(46);
    cen.writeUInt32LE(0x02014b50, 0); cen.writeUInt16LE(20, 4); cen.writeUInt16LE(20, 6); cen.writeUInt16LE(store ? 0 : 8, 10);
    cen.writeUInt32LE(crc32(data), 16); cen.writeUInt32LE(body.length, 20); cen.writeUInt32LE(data.length, 24);
    cen.writeUInt16LE(nameBytes.length, 28); cen.writeUInt32LE(at, 42);
    locals.push(head, nameBytes, body);
    centrals.push(cen, nameBytes);
    at += 30 + nameBytes.length + body.length;
  }
  const cd = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(at, 16);
  return Buffer.concat([...locals, cd, end]);
}
const zipPath = join(scratch, 'Test Folder.zip');
await writeFile(zipPath, zip([
  { name: 'Test Folder/a.txt', data: Buffer.from('hello from a'), store: true },
  { name: 'Test Folder/sub/deeper/b.txt', data: Buffer.from('nested b') },
  { name: 'Test Folder/big.bin', data: Buffer.from(BIG) },
  { name: '__MACOSX/Test Folder/._a.txt', data: Buffer.from('fork') },
]));

// ---- the hub, with Folder Check published
const env = orgEnv({
  PUBLIC_BASE: base,
  VISITOR_SALT: 'proof',
  ASSETS: {
    async fetch(request) {
      const name = normalize(new URL(request.url).pathname).replace(/^\/+/, '');
      if (name.includes('..')) return new Response('no', { status: 404 });
      try { return new Response(await readFile(join(dist, name))); } catch { return new Response('not found', { status: 404 }); }
    },
  },
});
env.USAGE = { writeDataPoint() {} };
const bundle = readFileSync(join(repo, 'evidence', 'web-player', 'folder-check.krate'));
const up = await call(env, 'alice', 'POST', '/publish', { bytes: new Uint8Array(bundle) });
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(up.body)}`);
const hash = up.body.id;
const server = http.createServer(async (req, res) => {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) headers.set(k, Array.isArray(v) ? v.join(', ') : v);
  const request = new Request(base + req.url, { method: req.method, headers, body: req.method === 'GET' || req.method === 'HEAD' ? undefined : Buffer.concat(chunks) });
  const answer = await worker.fetch(request, env, { waitUntil() {} }).catch((e) => new Response(String(e && e.stack), { status: 500 }));
  const out = {};
  answer.headers.forEach((v, k) => { out[k] = v; });
  res.writeHead(answer.status, out);
  res.end(Buffer.from(await answer.arrayBuffer()));
}).listen(port, '127.0.0.1');

let failed = 0;
const results = { measured: new Date().toISOString(), runs: [] };
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail).slice(0, 900)}`}`);
};
const lines = (out) => Object.fromEntries(out.split('\n').filter((l) => l.startsWith('fc ')).map((l) => {
  const i = l.indexOf('=');
  return [l.slice(3, i), l.slice(i + 1)];
}));

// The browser's folder picker, as the browser would answer it: a folder in
// this page's own private storage with the same files (a test cannot drive
// the operating system's folder window).
const stubPicker = () => {
  window.showDirectoryPicker = async () => {
    const top = await navigator.storage.getDirectory();
    const dir = await top.getDirectoryHandle('picker-fixture', { create: true });
    const put = async (d, name, data) => {
      const w = await (await d.getFileHandle(name, { create: true })).createWritable();
      await w.write(data);
      await w.close();
    };
    await put(dir, 'a.txt', 'hello from a');
    const deeper = await (await dir.getDirectoryHandle('sub', { create: true })).getDirectoryHandle('deeper', { create: true });
    await put(deeper, 'b.txt', 'nested b');
    const big = new Uint8Array(2 * 1024 * 1024);
    for (let i = 0; i < big.length; i++) big[i] = (i * 7 + (i >> 8)) & 255;
    await put(dir, 'big.bin', big);
    return dir;
  };
};
const noPicker = () => { window.showDirectoryPicker = undefined; };

async function open(context, how) {
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}/run/${hash}?probe=1`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 });
  const state = await page.evaluate(() => window.__krate.state);
  let consent = null;
  if (state === 'consent') {
    consent = await page.evaluate(() => [...document.querySelectorAll('#consentRows li')].map((li) => ({ away: li.className === 'away', text: li.textContent })));
    await page.click('#consentAllow');
  }
  await page.waitForSelector('#askSheet:not([hidden])', { timeout: 60000 });
  const sheet = await page.evaluate(() => ({ yes: document.getElementById('askYes').textContent, alt: document.getElementById('askAlt').textContent, body: document.getElementById('askBody').textContent }));
  const zipFirst = /zip/i.test(sheet.yes);
  if (how === 'handle') {
    await page.click('#askYes');
  } else {
    const chooser = page.waitForEvent('filechooser');
    const wantZip = how === 'zip';
    await page.click(wantZip === zipFirst ? '#askYes' : '#askAlt');
    await (await chooser).setFiles(wantZip ? zipPath : folder);
  }
  await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 60000 });
  const r = await page.evaluate(() => ({ out: window.__krate.out, exit: window.__krate.exit, trap: window.__krate.trap, dialogs: window.__krate.dialogs }));
  await page.waitForFunction(() => window.__krate.kept !== undefined, null, { timeout: 15000 }).catch(() => {});
  const space = await page.evaluate(() => ({ kept: window.__krate.kept, words: document.getElementById('space').hidden ? null : document.getElementById('space').textContent }));
  return { page, state, consent, sheet, zipFirst, fc: lines(r.out), exit: r.exit, trap: r.trap, dialogs: r.dialogs, space, errors };
}

const want = (fc, tag, first) => {
  const folderName = 'Test Folder';
  return {
    kept: first ? 'not-found' : 'run 1',
    saved: first ? 'run 1' : 'run 2',
    'tmp-gone': 'not-found',
    'big-write': 'ok',
    'big-read': `size=${3 * 1024 * 1024} same=true seek=true`,
    mkdir: first ? 'ok' : 'already-exists',
    list: 'data,kept.txt,sub',
    'rmdir-full': 'io',
    parent: 'permission-denied',
    outside: 'permission-denied',
    missing: 'not-found',
    folder: tag === 'handle' ? 'picker-fixture' : folderName,
    'folder-list': 'a.txt,big.bin,sub',
    'folder-a': 'hello from a',
    'folder-nested': 'nested b',
    'folder-sub': 'dir=true',
    'folder-big': BIG_LINE,
    'folder-write': 'permission-denied',
    'folder-escape': 'invalid-path',
    done: 'yes',
  };
};

const list = (process.env.ENGINES || 'chromium,webkit').split(',');
for (const engine of list) {
  const tag = `[${engine}]`;
  const browser = await engines[engine].launch({ headless: true, ...(engine === 'chromium' ? { channel: 'chromium' } : {}) });
  const run = { engine, version: browser.version() };
  results.runs.push(run);
  // (a), (b), (c): one browser profile, three opens.
  // A profile on disk, as an ordinary window has: Safari keeps no files
  // for a private window, and Playwright's own contexts are private.
  const profile = async (opts) => engines[engine].launchPersistentContext(await mkdtemp(join(scratch, 'profile-')),
    { headless: true, ...(engine === 'chromium' ? { channel: 'chromium' } : {}), ...opts });
  const context = await profile({ viewport: { width: 1100, height: 760 } });
  // Playwright's WebKit keeps a site's storage across profiles: start empty.
  {
    const p = context.pages()[0] || await context.newPage();
    await p.goto(`${base}/player/krate-card.png`);
    await p.evaluate(async () => { try { await (await navigator.storage.getDirectory()).removeEntry('krate-apps', { recursive: true }); } catch (e) {} });
  }
  await context.addInitScript(noPicker);
  const first = await open(context, 'input');
  run.first = { fc: first.fc, dialogs: first.dialogs, space: first.space, consent: first.consent };
  check(first.consent && first.consent.length >= 6 && first.consent.every((r) => !r.away), `${tag} the consent card offers its own folder and the folder dialog in a tab (none greyed)`, first.consent);
  check(first.exit === 0 && !first.trap, `${tag} the app ran to its end`, { exit: first.exit, trap: first.trap, errors: first.errors });
  const w1 = want(first.fc, 'input', true);
  for (const [k, v] of Object.entries(w1)) check(first.fc[k] === v, `${tag} first open (folder input): ${k} = ${v}`, first.fc[k]);
  check(first.dialogs.some((d) => d.kind === 'folder' && d.how === 'files'), `${tag} the folder came through the browser's folder input`, first.dialogs);
  check(/kept$/.test(first.space.words || '') && first.space.kept.bytes > 3 * 1024 * 1024, `${tag} the page says what the app keeps here (${first.space.words})`, first.space);
  await first.page.close();

  const second = await open(context, 'zip');
  run.second = { fc: second.fc, dialogs: second.dialogs };
  const w2 = want(second.fc, 'zip', false);
  for (const [k, v] of Object.entries(w2)) check(second.fc[k] === v, `${tag} second open (.zip): ${k} = ${v}`, second.fc[k]);

  // Remove: the page's own control takes everything the app kept.
  await second.page.click('#space');
  await second.page.waitForSelector('#askSheet:not([hidden])');
  const removeSheet = await second.page.evaluate(() => ({ title: document.getElementById('askTitle').textContent, body: document.getElementById('askBody').textContent, yes: document.getElementById('askYes').textContent }));
  run.removeSheet = removeSheet;
  check(/keeps .* here/.test(removeSheet.title) && removeSheet.yes === 'Remove it', `${tag} the space sheet says it plainly: "${removeSheet.title}"`, removeSheet);
  await second.page.click('#askYes');
  await second.page.waitForFunction(() => window.__krate.forgotten !== undefined, null, { timeout: 15000 });
  check(await second.page.evaluate(() => window.__krate.forgotten) === 'yes', `${tag} Remove took it away`, await second.page.evaluate(() => window.__krate.forgotten));
  await second.page.close();

  const third = await open(context, engine === 'chromium' ? 'input' : 'zip');
  check(third.fc.kept === 'not-found' && third.fc.saved === 'run 1', `${tag} after Remove the app starts afresh`, third.fc);
  await third.page.close();
  await context.close();

  // The browser's own folder picker (Chromium has showDirectoryPicker).
  if (engine === 'chromium') {
    const ctx = await profile({ viewport: { width: 1100, height: 760 } });
    await ctx.addInitScript(stubPicker);
    const viaPicker = await open(ctx, 'handle');
    run.picker = { fc: viaPicker.fc, dialogs: viaPicker.dialogs };
    const w3 = want(viaPicker.fc, 'handle', true);
    for (const k of ['folder', 'folder-list', 'folder-a', 'folder-nested', 'folder-sub', 'folder-big', 'folder-write', 'folder-escape']) {
      check(viaPicker.fc[k] === w3[k], `${tag} folder picker: ${k} = ${w3[k]}`, viaPicker.fc[k]);
    }
    check(viaPicker.dialogs.some((d) => d.kind === 'folder' && d.how === 'handle'), `${tag} the folder came through showDirectoryPicker`, viaPicker.dialogs);
    await ctx.close();
  }

  // (d) A phone: the .zip first.
  const device = engine === 'webkit' ? engines.devices['iPhone 13'] : engines.devices['Pixel 7'];
  const phone = await profile({ ...device });
  await phone.addInitScript(noPicker);
  const onPhone = await open(phone, 'zip');
  run.phone = { sheet: onPhone.sheet, fc: onPhone.fc };
  check(onPhone.zipFirst, `${tag} on a phone the sheet offers the .zip first ("${onPhone.sheet.yes}")`, onPhone.sheet);
  check(onPhone.fc['folder-big'] === BIG_LINE && onPhone.fc['folder-nested'] === 'nested b' && onPhone.fc.done === 'yes', `${tag} on a phone the .zip is read like a folder`, onPhone.fc);
  await phone.close();

  // A private window: no files of its own, said plainly; a picked folder
  // still reads.
  const priv = await browser.newContext({ viewport: { width: 1100, height: 760 } });
  await priv.addInitScript(noPicker);
  const inPrivate = await open(priv, 'zip');
  const said = await inPrivate.page.evaluate(() => ({ files: window.__krate.files, notice: document.getElementById('notice').hidden ? null : document.getElementById('noticeWords').textContent }));
  run.private = { files: said.files, notice: said.notice, fc: inPrivate.fc };
  check(inPrivate.fc['folder-big'] === BIG_LINE, `${tag} private window: a picked folder still reads`, inPrivate.fc);
  check(said.files.ok || (/private window/.test(said.notice || '') && inPrivate.fc.saved === 'io'), `${tag} private window: its own files ${said.files.ok ? 'are kept' : 'are refused in words'} (${said.notice || 'kept'})`, said);
  await priv.close();
  await browser.close();
}

if (outJson) await writeFile(outJson, JSON.stringify(results, null, 1));
server.close();
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
