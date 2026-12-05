// An app's own GPU device in a tab (krate:gpu): apps/krate-gpu-probe,
// opened from its link against the hub Worker itself (here, in Node over the
// worker tests' stand-ins), with the Player from cloud/worker/player-dist.
//
//   (cd ../../../apps/krate-gpu-probe && cargo component build --release)
//   node --experimental-wasm-modules gpu-proof.mjs [out.json] [shot-dir]
//
// The probe's own checks (`check`), the lines a computer prints:
//   adapter=<name> backend=<backend>     an adapter and a device
//   shader=refused line=4 ...            a broken shader refused with its line
//   pixel=255,0,0,255                    a triangle drawn and read back
//   compute=<words>                      a compute pass and a mapped read
//   invalid-handle=refused oversized-buffer=refused
//   lost=yes recovered=yes               a destroyed device, then a new one
// and the spinning cube (`seconds=8`): on screen through the frame's hole,
// with the probe's own frames per second.
import http from 'node:http';
import { readFile, writeFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { loadavg } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';
import { consoleError } from './engine-abilities.mjs';
import { packKrate } from './pack.mjs';
import { readPng, colours } from './png-read.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = join(repo, 'cloud', 'worker', 'player-dist');
const outJson = process.argv[2] || null;
const shots = process.argv[3] || null;
const port = 8953;
const base = `http://127.0.0.1:${port}`;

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

const app = join(repo, 'apps', 'krate-gpu-probe');
const bytes = packKrate(readFileSync(join(app, 'manifest.toml'), 'utf8'), readFileSync(join(app, 'target', 'wasm32-wasip1', 'release', 'krate_gpu_probe.wasm')));
const up = await call(env, 'alice', 'POST', '/publish', { bytes: new Uint8Array(bytes) });
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(up.body)}`);
const hash = up.body.id;

const server = http.createServer(async (req, res) => {
  const chunks = [];
  try { for await (const c of req) chunks.push(c); } catch { return; }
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
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail).slice(0, 700)}`}`);
};

const RUNS = [
  ['chromium', 'desktop', { width: 1280, height: 800 }, 2],
  ['webkit', 'desktop', { width: 1280, height: 800 }, 2],
];
const launch = (engine) => engines[engine].launch({ headless: true, ...(engine === 'chromium' ? { channel: 'chromium' } : {}) });
const results = { measured: new Date().toISOString(), app: 'apps/krate-gpu-probe', hash, loadBefore: loadavg().map((n) => Number(n.toFixed(2))), runs: [] };

async function open(browser, viewport, dpr, args) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: dpr });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}/run/${hash}?probe=1&${args.map((a) => `arg=${encodeURIComponent(a)}`).join('&')}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 30000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  return { context, page, errors };
}

for (const [engine, label, viewport, dpr] of RUNS) {
  const tag = `[${engine} ${label}]`;
  const browser = await launch(engine).catch((e) => { console.log(`SKIP ${tag} ${String(e.message).split('\n')[0]}`); return null; });
  if (!browser) continue;
  const run = { engine, label, version: browser.version() };

  // The probe's checks.
  {
    const { context, page, errors } = await open(browser, viewport, dpr, ['check']);
    await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 60000 }).catch(() => {});
    const r = await page.evaluate(() => ({ out: window.__krate.out, exit: window.__krate.exit, trap: window.__krate.trap, notices: window.__krate.notices, gpu: window.__krate.gpu }));
    const lines = r.out.split('\n').filter(Boolean);
    run.check = lines;
    const line = (re) => lines.find((l) => re.test(l)) || '';
    check(/^adapter=.+ backend=/.test(line(/^adapter=/)), `${tag} an adapter and a device`, lines);
    check(/^shader=refused/.test(line(/^shader=/)) && /line[= ]4\b/.test(line(/^shader=/)), `${tag} a broken shader is refused, with its line`, line(/^shader=/));
    check(/^pixel=255,0,0,255$/.test(line(/^pixel=/)), `${tag} a triangle drawn and read back is red`, line(/^pixel=/));
    check(/^compute=/.test(line(/^compute=/)) && !/error/.test(line(/^compute=/)), `${tag} a compute pass and a mapped read`, line(/^compute=/));
    check(line(/^invalid-handle=/) === 'invalid-handle=refused oversized-buffer=refused', `${tag} a bad handle and an oversized buffer are refused at the call`, line(/^invalid-handle=/));
    check(line(/^lost=/) === 'lost=yes recovered=yes', `${tag} a destroyed device says lost, and a new one works`, line(/^lost=/));
    check(r.exit === 0 && !r.trap, `${tag} the checks end cleanly`, { exit: r.exit, trap: r.trap });
    check(!r.notices.some((n) => /gpu/.test(n.iface)), `${tag} no notice that the graphics card needs a computer`, r.notices);
    check(errors.length === 0, `${tag} no console errors`, errors.slice(0, 3));
    await context.close();
  }

  // The cube.
  {
    const { context, page, errors } = await open(browser, viewport, dpr, ['seconds=8']);
    await page.waitForFunction(() => /fps=/.test(window.__krate.out) || window.__krate.trap || window.__krate.exit !== undefined, null, { timeout: 30000 }).catch(() => {});
    await page.waitForTimeout(4000);
    // Where the window is while the cube spins (its frame hides when the
    // app ends).
    const frame = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height }; });
    const shot = await page.screenshot(shots ? { path: join(shots, `gpu-${engine}-${label}.png`) } : {});
    await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 30000 }).catch(() => {});
    const r = await page.evaluate(() => ({ out: window.__krate.out, exit: window.__krate.exit, trap: window.__krate.trap, gpu: window.__krate.gpu }));
    const fps = r.out.split('\n').filter((l) => /fps=/.test(l));
    run.cube = { lines: fps, presents: r.gpu && r.gpu.presents, errors: r.gpu && r.gpu.errors.slice(0, 3) };
    const last = fps.slice(1).map((l) => Number(/fps=([\d.]+)/.exec(l)[1]));
    run.fps = last.length ? Number((last.reduce((a, b) => a + b, 0) / last.length).toFixed(1)) : 0;
    check(fps.length >= 3 && r.exit === 0 && !r.trap, `${tag} the cube spins for its seconds and ends cleanly`, { fps, exit: r.exit, trap: r.trap });
    check(r.gpu && r.gpu.errors.length === 0 && !r.gpu.lost, `${tag} no WebGPU error`, r.gpu && r.gpu.errors.slice(0, 3));
    // The cube is on screen: the middle of the window holds the cube's lit
    // faces and the clear colour, not only the window's flat background.
    const distinct = colours(readPng(shot), { x: frame.x + frame.width * 0.25, y: frame.y + frame.height * 0.25, width: frame.width * 0.5, height: frame.height * 0.5 }, dpr);
    run.colours = distinct;
    check(distinct >= 2, `${tag} the cube shows through the frame (${distinct} colours in the middle)`, distinct);
    console.log(`     ${tag} ${run.fps} fps (the probe's own count), ${r.gpu && r.gpu.presents} presents`);
    check(errors.length === 0, `${tag} no console errors`, errors.slice(0, 3));
    await context.close();
  }
  results.runs.push(run);
  await browser.close();
}

results.loadAfter = loadavg().map((n) => Number(n.toFixed(2)));
server.close();
if (outJson) await writeFile(outJson, JSON.stringify(results, null, 2) + '\n');
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
