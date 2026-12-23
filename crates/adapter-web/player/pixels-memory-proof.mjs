// What a tab holds while an app draws its whole window with draw-pixels
// every frame (K-1408): Pixels Check (fixtures/pixels-check,
// evidence/web-player/pixels-check.krate) holds 200 MB, as a game engine
// holds its level and textures, paints 1366x748 RGBA, 4 MB, into one buffer
// it keeps and hands it to canvas2d.draw-pixels about 60 times a second --
// what a game with its own software renderer does.
//
//   node --experimental-wasm-modules pixels-memory-proof.mjs <chromium|webkit> [seconds] [out.json]
//
// Publishes the app through the hub Worker's own door (here, in Node over
// the worker tests' stand-ins), opens its link with the Player in
// cloud/worker/player-dist (or KRATE_PLAYER_DIST), allows it, and samples
// every 5 seconds: frames shown, and the resident size (ps) and footprint
// (top's MEM, what iOS judges a tab by) of each process the browser started
// -- in WebKit the WebContent process holds the page and its workers. One
// engine per run, nothing else using that engine meanwhile: the processes
// are told apart by being new since the launch. A measurement, not a proof:
// it prints, and fails only if the app never ran.
//
// To compare: once with the Player before the change and once after,
// KRATE_PLAYER_DIST pointing at each; KRATE_APP opens another .krate. The
// app is remade with:
//   (cd fixtures/pixels-check && cargo component build --release)
//   node pack.mjs fixtures/pixels-check/manifest.toml \
//     fixtures/pixels-check/target/wasm32-wasip1/release/krate_pixels_check.wasm \
//     ../../../evidence/web-player/pixels-check.krate
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { readFileSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const dist = process.env.KRATE_PLAYER_DIST || join(here, '..', '..', '..', 'cloud', 'worker', 'player-dist');
const [engine = 'webkit', secondsArg = '150', outPath] = process.argv.slice(2);
const seconds = Number(secondsArg);
const port = 8957;
const base = `http://127.0.0.1:${port}`;

const env = orgEnv({
  PUBLIC_BASE: base,
  VISITOR_SALT: 'pixels-memory',
  ASSETS: {
    async fetch(request) {
      const name = normalize(new URL(request.url).pathname).replace(/^\/+/, '');
      if (name.includes('..')) return new Response('no', { status: 404 });
      try { return new Response(await readFile(join(dist, name))); } catch { return new Response('not found', { status: 404 }); }
    },
  },
});
env.USAGE = { writeDataPoint() {} };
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

/// Every process of this engine's Playwright build: pid -> { rss MB, name }.
const browserDir = engine === 'webkit' ? 'ms-playwright/webkit-' : 'ms-playwright/chromium';
function processes() {
  const out = new Map();
  for (const line of execFileSync('ps', ['-axo', 'pid=,rss=,command=']).toString().split('\n')) {
    const m = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line);
    if (!m || !m[3].includes(browserDir)) continue;
    const exe = m[3].split(' ')[0];
    out.set(Number(m[1]), { rss: Math.round(Number(m[2]) / 1024), name: exe.slice(exe.lastIndexOf('/') + 1) + (/--type=(\w+)/.exec(m[3])?.[1] ? ` ${/--type=(\w+)/.exec(m[3])[1]}` : '') });
  }
  return out;
}
/// top's MEM (physical footprint) in MB for `pids`.
function footprints(pids) {
  if (!pids.length) return new Map();
  const args = ['-l', '1', '-stats', 'pid,mem'];
  for (const p of pids) args.push('-pid', String(p));
  const out = new Map();
  for (const line of execFileSync('top', args).toString().split('\n')) {
    const m = /^\s*(\d+)\s+([\d.]+)([BKMG])\+?\s*$/.exec(line);
    if (!m) continue;
    const mb = Number(m[2]) * { B: 1 / 1048576, K: 1 / 1024, M: 1, G: 1024 }[m[3]];
    out.set(Number(m[1]), Math.round(mb));
  }
  return out;
}

const bytes = new Uint8Array(readFileSync(process.env.KRATE_APP || join(here, '..', '..', '..', 'evidence', 'web-player', 'pixels-check.krate')));
const up = await call(env, 'alice', 'POST', '/publish', { bytes, headers: { 'x-krate-name': 'pixels-check' } });
if (up.status !== 200) throw new Error(`publish refused ${up.status} ${JSON.stringify(up.body)}`);

const before = new Set(processes().keys());
const browser = await engines[engine].launch({ headless: true });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 })).newPage();
await page.goto(`${base}/run/${up.body.id}`);
for (let i = 0; i < 100 && (await page.evaluate(() => window.__krate.state)) !== 'consent'; i++) await page.waitForTimeout(100);
if ((await page.evaluate(() => window.__krate.state)) === 'consent') await page.click('#consentAllow');
await page.waitForFunction(() => window.__krate.frames > 30, null, { timeout: 30000 });
const facts = await page.evaluate(() => {
  const c = document.querySelector('canvas');
  return { views: window.__krate.views, canvas: c ? [c.width, c.height] : null };
});
console.log(`${engine}: Player ${dist}; glue changed for ${JSON.stringify(facts.views)}; canvas ${JSON.stringify(facts.canvas)}`);

const samples = [];
const t0 = Date.now();
let lastFrames = await page.evaluate(() => window.__krate.frames);
let lastAt = t0;
while (Date.now() - t0 < seconds * 1000) {
  await page.waitForTimeout(5000);
  const now = Date.now();
  const k = await page.evaluate(() => ({ frames: window.__krate.frames, state: window.__krate.state, heap: performance.memory ? Math.round(performance.memory.usedJSHeapSize / 1048576) : null }));
  const mine = [...processes()].filter(([pid]) => !before.has(pid));
  const foot = footprints(mine.map(([pid]) => pid));
  const procs = mine.map(([pid, p]) => ({ pid, name: p.name, rss: p.rss, footprint: foot.get(pid) ?? null })).sort((a, b) => b.rss - a.rss);
  const sample = {
    t: Math.round((now - t0) / 1000),
    fps: Math.round(((k.frames - lastFrames) * 1000) / (now - lastAt)),
    state: k.state,
    totalRss: procs.reduce((s, p) => s + p.rss, 0),
    top: procs[0],
    pageHeap: k.heap,
  };
  lastFrames = k.frames;
  lastAt = now;
  samples.push({ ...sample, procs });
  console.log(`t=${String(sample.t).padStart(3)}s fps=${sample.fps} ${sample.top.name} rss=${sample.top.rss} MB footprint=${sample.top.footprint} MB; all ${procs.length} processes ${sample.totalRss} MB${k.heap !== null ? `; page heap ${k.heap} MB` : ''}`);
}
await browser.close();
server.close();

const tops = samples.map((s) => s.top.rss).sort((a, b) => a - b);
const feet = samples.map((s) => s.top.footprint).filter((x) => x !== null).sort((a, b) => a - b);
const median = (xs) => xs[Math.floor(xs.length / 2)];
const fpsMed = median(samples.map((s) => s.fps).sort((a, b) => a - b));
const summary = { engine, dist, seconds, views: facts.views, canvas: facts.canvas, fps: fpsMed, rss: { median: median(tops), max: tops[tops.length - 1] }, footprint: { median: median(feet), max: feet[feet.length - 1] } };
console.log(JSON.stringify(summary));
if (outPath) writeFileSync(outPath, JSON.stringify({ summary, samples }, null, 1));
if (!(fpsMed > 0)) process.exit(1);
