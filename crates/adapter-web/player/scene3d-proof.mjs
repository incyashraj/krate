// 3D in a tab (krate:gfx/scene3d): apps/krate-drift, the racing game, opened
// from its link the way a person opens one -- on a computer, as an Android
// phone, as an iPhone -- against the hub Worker itself, running here in Node
// over the worker tests' stand-ins, with the Player from
// cloud/worker/player-dist (scripts/build-web-player.sh).
//
//   (cd ../../../apps/krate-drift && cargo component build --release)
//   node --experimental-wasm-modules scene3d-proof.mjs [out.json] [shot-dir] [seconds]
//
// Drift is packed here from its manifest and its built component (pack.mjs)
// and published through the hub's own door, then run with `auto`: it drives
// itself round the circuit, so every frame has the whole scene in it.
//
// It checks, per engine and screen:
//   (a) the consent card sends nothing to a computer: 3D is not greyed;
//   (b) the page found WebGPU, the scene drew, and no WebGPU error was
//       raised (a shader the browser refuses is one such error: scene.wgsl
//       was refused by Chromium until its samples named their level);
//   (c) the scene is ON the screen: the pixels where the race is are a
//       picture, not the window's flat background -- the frame is
//       transparent over the scene's widget and the 3D shows through it;
//   (d) the HUD is on top of it: the app's text widgets are on screen;
//   (e) no notice says 3D needs a computer, no console errors, no trap;
//   (f) frames per second over `seconds` (default 10), the page's draw time,
//       the triangles in a frame and the scene's size in device pixels;
//   (g) a browser with no WebGPU: the page says so to the app at bind, in
//       words, and the app ends rather than hanging.
//
// PLAYWRIGHT_MODULE and CHROMIUM may point at a playwright and a browser
// already on the machine.
import http from 'node:http';
import { readFile, writeFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { loadavg } from 'node:os';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';
import { consoleError } from './engine-abilities.mjs';
import { packKrate } from './pack.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = join(repo, 'cloud', 'worker', 'player-dist');
const outJson = process.argv[2] || null;
const shots = process.argv[3] || null;
const seconds = Number(process.argv[4] || 10);
const port = 8952;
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

const drift = join(repo, 'apps', 'krate-drift');
const component = readFileSync(join(drift, 'target', 'wasm32-wasip1', 'release', 'krate_drift.wasm'));
const bytes = packKrate(readFileSync(join(drift, 'manifest.toml'), 'utf8'), component);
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
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail).slice(0, 600)}`}`);
};

/// An 8-bit RGB or RGBA PNG, as Playwright writes them: [width, height,
/// channels, pixels].
function readPng(buf) {
  let at = 8;
  let width = 0, height = 0, type = 0;
  const idat = [];
  while (at < buf.length) {
    const len = buf.readUInt32BE(at);
    const kind = buf.toString('latin1', at + 4, at + 8);
    const data = buf.subarray(at + 8, at + 8 + len);
    if (kind === 'IHDR') { width = data.readUInt32BE(0); height = data.readUInt32BE(4); type = data[9]; }
    if (kind === 'IDAT') idat.push(data);
    at += 12 + len;
  }
  const ch = type === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * ch;
  const px = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    const row = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= ch ? px[y * stride + x - ch] : 0;
      const b = y > 0 ? px[(y - 1) * stride + x] : 0;
      const c = x >= ch && y > 0 ? px[(y - 1) * stride + x - ch] : 0;
      let v = row[x];
      if (f === 1) v += a;
      else if (f === 2) v += b;
      else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) { const p = a + b - c; const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c; }
      px[y * stride + x] = v & 255;
    }
  }
  return { width, height, ch, px };
}

/// Distinct colours (to 4 bits a channel) in a box, in CSS pixels.
function colours(png, box, dpr) {
  const seen = new Set();
  const x0 = Math.round(box.x * dpr), y0 = Math.round(box.y * dpr);
  const x1 = Math.round((box.x + box.width) * dpr), y1 = Math.round((box.y + box.height) * dpr);
  for (let y = y0; y < y1; y += 3) {
    for (let x = x0; x < x1; x += 3) {
      const i = (y * png.width + x) * png.ch;
      seen.add(((png.px[i] >> 4) << 8) | ((png.px[i + 1] >> 4) << 4) | (png.px[i + 2] >> 4));
    }
  }
  return seen.size;
}

const ANDROID = 'Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36';
const IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1';
// Each engine a person opens a link in, at the density of a real screen.
const RUNS = [
  ['chromium', 'desktop', { width: 1280, height: 800 }, 2, undefined],
  ['chromium', 'android', { width: 412, height: 915 }, 2.625, ANDROID],
  ['webkit', 'desktop', { width: 1280, height: 800 }, 2, undefined],
  ['webkit', 'iphone', { width: 390, height: 844 }, 3, IPHONE],
];
// Chromium's own build in its new headless mode, which has the GPU; the
// headless shell Playwright uses by default has no WebGPU adapter.
const launch = (engine) => engines[engine].launch({
  headless: true,
  ...(engine === 'chromium' ? { channel: 'chromium', ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}) } : {}),
});

// The machine's load, before and after: other work on it lowers every
// frame rate here, so a number is read beside the load it was taken under.
const results = { measured: new Date().toISOString(), app: 'apps/krate-drift (auto)', hash, seconds, loadBefore: loadavg().map((n) => Number(n.toFixed(2))), runs: [] };
const launched = {};
for (const [engine, label, viewport, dpr, ua] of RUNS) {
  const tag = `[${engine} ${label}]`;
  if (!(engine in launched)) {
    launched[engine] = await launch(engine).catch((e) => { console.log(`SKIP ${tag} ${engine} did not start here: ${String(e.message).split('\n')[0]}`); return null; });
  }
  const browser = launched[engine];
  if (!browser) continue;
  const context = await browser.newContext({ viewport, deviceScaleFactor: dpr, userAgent: ua, isMobile: Boolean(ua), hasTouch: Boolean(ua) });
  const page = await context.newPage();
  const errors = [];
  // A screenshot injects a style, which WebKit's content policy logs; that
  // line is the proof's own doing (open-file-proof.mjs says the same).
  page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}/run/${hash}?probe=1&arg=auto`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 30000 }).catch(() => {});
  // (a)
  const state = await page.evaluate(() => window.__krate.state);
  if (state === 'consent') {
    const card = await page.evaluate(() => document.getElementById('consent').innerText);
    check(!/computer/i.test(card), `${tag} the consent card sends nothing to a computer`, card.slice(0, 300));
    await page.click('#consentAllow');
  } else {
    check(state === 'app', `${tag} the app opens`, state);
  }
  // (b)
  await page.waitForFunction(() => window.__krate.scene3d && window.__krate.scene3d.frames > 60, null, { timeout: 60000 }).catch(() => {});
  await page.waitForTimeout(2000);
  const a = await page.evaluate(() => ({ f: window.__krate.scene3d ? window.__krate.scene3d.frames : 0, t: performance.now() }));
  await page.waitForTimeout(seconds * 1000);
  const r = await page.evaluate(() => {
    const k = window.__krate;
    const s = k.scene3d || {};
    const draw = (s.drawMs || []).slice().sort((x, y) => x - y);
    const q = (p) => (draw.length ? draw[Math.min(draw.length - 1, Math.floor(draw.length * p))] : null);
    const frame = document.getElementById('screen').getBoundingClientRect();
    const scene = document.querySelector('canvas.scene3d');
    const sr = scene ? scene.getBoundingClientRect() : null;
    return {
      t: performance.now(), frames: s.frames || 0, triangles: s.triangles, size: s.size, queued: s.queued,
      drawP50: q(0.5), drawP95: q(0.95), errors: s.errors || [], lost: s.lost, webgpu: k.webgpu,
      trap: k.trap, out: k.out, notices: k.notices, screen: k.screen,
      notice: document.getElementById('notice').hidden ? '' : document.getElementById('notice').innerText,
      frameRect: { x: frame.x, y: frame.y, width: frame.width, height: frame.height },
      sceneRect: sr && { x: sr.x, y: sr.y, width: sr.width, height: sr.height },
    };
  });
  const fps = (r.frames - a.f) / ((r.t - a.t) / 1000);
  check(r.webgpu && r.webgpu.ok, `${tag} the page found WebGPU`, r.webgpu);
  check(r.frames > 60 && r.errors.length === 0 && !r.lost, `${tag} the scene draws with no WebGPU error`, { frames: r.frames, errors: r.errors.slice(0, 2), lost: r.lost });
  // (c)
  const shot = await page.screenshot(shots ? { path: join(shots, `scene3d-${engine}-${label}.png`) } : {});
  const png = readPng(shot);
  // Where the race is: the middle of the window (drift's scene fills it),
  // measured on the window, not on the 3D canvas, so a canvas that is
  // there but hidden still fails.
  const f = r.frameRect;
  const box = { x: f.x + f.width * 0.2, y: f.y + f.height * 0.3, width: f.width * 0.6, height: f.height * 0.4 };
  const distinct = colours(png, box, dpr);
  check(distinct > 40 && r.sceneRect && Math.abs(r.sceneRect.width - f.width) < 2, `${tag} the race shows through the frame (${distinct} colours where it is)`, { distinct, sceneRect: r.sceneRect, frameRect: f });
  // (d)
  const words = (r.screen || []).map((p) => p.label || '').join(' | ');
  check(/LAP\s*\d/.test(words), `${tag} the HUD's words are on screen over the race`, words.slice(0, 200));
  // (e)
  check(!r.trap && !r.notices.some((n) => /scene3d|gfx/.test(n.iface)) && !/computer/i.test(r.notice), `${tag} no trap, no notice that 3D needs a computer`, { trap: r.trap, notices: r.notices, notice: r.notice });
  check(errors.length === 0, `${tag} no console errors`, errors.slice(0, 3));
  // (f)
  console.log(`     ${tag} ${fps.toFixed(1)} fps over ${seconds} s, ${r.triangles} triangles a frame at ${r.size && r.size.join('x')}, page draw p50 ${r.drawP50 && r.drawP50.toFixed(2)} ms p95 ${r.drawP95 && r.drawP95.toFixed(2)} ms`);
  // A floor, not the number: this Mac is shared with other builds, and the
  // load is recorded beside every rate (scene3d.json).
  check(fps >= 20, `${tag} at least 20 frames a second`, fps);
  results.runs.push({ engine, label, viewport, deviceScaleFactor: dpr, fps: Number(fps.toFixed(1)), triangles: r.triangles, sceneSize: r.size,
    pageDrawMs: { p50: r.drawP50 && Number(r.drawP50.toFixed(3)), p95: r.drawP95 && Number(r.drawP95.toFixed(3)) }, colours: distinct });
  await context.close();
}

// (g) No WebGPU: the browser's navigator.gpu taken away before the page runs.
{
  const browser = launched.chromium;
  if (browser) {
    const tag = '[chromium no-webgpu]';
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    await context.addInitScript(() => { try { delete Navigator.prototype.gpu; } catch { /* already gone */ } });
    const page = await context.newPage();
    await page.goto(`${base}/run/${hash}?probe=1&arg=auto`);
    await page.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 30000 }).catch(() => {});
    if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
    await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 30000 }).catch(() => {});
    const r = await page.evaluate(() => ({ webgpu: window.__krate.webgpu, exit: window.__krate.exit, trap: window.__krate.trap, out: window.__krate.out,
      notice: document.getElementById('notice').hidden ? '' : document.getElementById('notice').innerText }));
    check(r.webgpu && r.webgpu.ok === false && /WebGPU/.test(r.webgpu.why), `${tag} the page finds no WebGPU and says why`, r.webgpu);
    check(/draws in 3D/.test(r.notice) && /WebGPU/.test(r.notice), `${tag} the person is told, not left with a blank window`, r.notice);
    check(r.exit !== undefined && r.exit !== 0, `${tag} the app is refused at bind and ends, not hangs`, r);
    results.noWebgpu = r;
    await context.close();
  }
}

results.loadAfter = loadavg().map((n) => Number(n.toFixed(2)));
for (const [name, b] of Object.entries(launched)) if (b) results[`${name}Version`] = b.version();
if (outJson) await writeFile(outJson, JSON.stringify(results, null, 2) + '\n');
for (const b of Object.values(launched)) if (b) await b.close();
server.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
