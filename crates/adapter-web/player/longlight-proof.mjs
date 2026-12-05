// Long Light (apps/krate-longlight, IC-1009) in a browser tab: the packed
// .krate through the hub Worker's own publish door (here, in Node over the
// worker tests' stand-ins), then opened from its link with the Player from
// cloud/worker/player-dist. One engine per run, so two browsers never share
// the GPU while one is being measured.
//
//   node --experimental-wasm-modules longlight-proof.mjs <chromium|webkit> <longlight.krate> [out.json] [shot-dir]
//
// 1. the app's own check run (`quick`): every pipeline, every control, exit 0
// 2. 45 s flying by itself: its own frames per second, screenshots
// 3. by hand: arrows, a mouse drag, F, Q, E and R, each read back from the
//    app's own once-a-second line (heading, height, sun, position)
import http from 'node:http';
import { readFile, writeFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { loadavg } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';
import { consoleError } from './engine-abilities.mjs';
import { readPng, colours } from './png-read.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = join(repo, 'cloud', 'worker', 'player-dist');
const engine = process.argv[2] || 'chromium';
const bundlePath = process.argv[3];
const outJson = process.argv[4] || null;
const shots = process.argv[5] || null;
const port = 8954;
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

const bytes = readFileSync(bundlePath);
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

const viewport = { width: 1280, height: 800 };
const dpr = 2;
const browser = await engines[engine].launch({ headless: true, ...(engine === 'chromium' ? { channel: 'chromium' } : {}) });
const tag = `[${engine}]`;
const results = { measured: new Date().toISOString(), engine, version: browser.version(), bundleBytes: bytes.length, hash, loadBefore: loadavg().map((n) => Number(n.toFixed(2))) };
console.log(`${tag} ${browser.version()}, bundle ${bytes.length} bytes, published as ${hash}`);

async function open(args) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: dpr });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}/run/${hash}?probe=1&${args.map((a) => `arg=${encodeURIComponent(a)}`).join('&')}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  return { context, page, errors };
}

const parse = (l) => Object.fromEntries(l.split(' ').map((kv) => kv.split('=')).filter((p) => p.length === 2));
const lines = async (page) => (await page.evaluate(() => window.__krate.out)).split('\n').filter((l) => /^fps=/.test(l)).map(parse);

const only = process.env.ONLY || '';
// 1. The check run.
if (!only || only === 'quick') {
  const { context, page, errors } = await open(['quick']);
  await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 120000 }).catch(() => {});
  const r = await page.evaluate(() => ({ out: window.__krate.out, exit: window.__krate.exit, trap: window.__krate.trap, gpu: window.__krate.gpu }));
  results.quick = r.out.split('\n').filter(Boolean);
  check(r.exit === 0 && !r.trap, `${tag} the check run passes in the tab: every pipeline, every control`, { exit: r.exit, trap: r.trap, out: results.quick });
  check(r.gpu && r.gpu.errors.length === 0, `${tag} no WebGPU error in the check run`, r.gpu && r.gpu.errors.slice(0, 3));
  check(errors.length === 0, `${tag} no console errors`, errors.slice(0, 3));
  await context.close();
}

// 2. Flying by itself.
if (!only || only === 'auto') {
  const { context, page, errors } = await open(['auto', 'seconds=60']);
  await page.waitForFunction(() => /fps=/.test(window.__krate.out) || window.__krate.trap, null, { timeout: 60000 }).catch(() => {});
  const shotAt = [12, 30, 48];
  let t = 0;
  results.shots = [];
  let last = null;
  for (const at of shotAt) {
    await page.waitForTimeout((at - t) * 1000);
    t = at;
    const frame = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height }; });
    const path = shots ? join(shots, `longlight-${engine}-${at}s.png`) : undefined;
    last = await page.screenshot(path ? { path } : {});
    results.shots.push({ at, path, colours: colours(readPng(last), { x: frame.x + frame.width * 0.2, y: frame.y + frame.height * 0.2, width: frame.width * 0.6, height: frame.height * 0.6 }, dpr) });
  }
  const r = await page.evaluate(() => ({ trap: window.__krate.trap, gpu: window.__krate.gpu, notices: window.__krate.notices }));
  check(r.notices.length === 0, `${tag} no notice that something needs a computer`, r.notices);
  const all = await lines(page);
  // Leave out the first five seconds (shaders compiling) and the seconds a
  // screenshot was taken in.
  const steady = all.slice(5).filter((_, i) => !shotAt.includes(i + 6));
  const rates = steady.map((l) => Number(l.fps));
  const mean = rates.length ? rates.reduce((a, b) => a + b, 0) / rates.length : 0;
  results.auto = { seconds: all.length, fps: Number(mean.toFixed(1)), min: Math.min(...rates), max: Math.max(...rates),
    frameMs: Number((steady.reduce((a, l) => a + Number(l['frame-ms']), 0) / Math.max(steady.length, 1)).toFixed(2)),
    size: all.at(-1) && all.at(-1).size, render: all.at(-1) && all.at(-1).render, rings: all.at(-1) && all.at(-1).rings, crashes: all.at(-1) && all.at(-1).crashes,
    presents: r.gpu && r.gpu.presents, errors: r.gpu && r.gpu.errors.slice(0, 3) };
  check(all.length >= 40 && !r.trap, `${tag} it flies for its minute`, { seconds: all.length, trap: r.trap });
  check(r.gpu && r.gpu.errors.length === 0 && !r.gpu.lost, `${tag} no WebGPU error while flying`, r.gpu && r.gpu.errors.slice(0, 3));
  check(results.shots.every((s) => s.colours > 40), `${tag} the picture shows through the frame (${results.shots.map((s) => s.colours).join(', ')} colours)`, results.shots);
  check(Number(results.auto.rings) >= 2, `${tag} the autopilot passes rings (${results.auto.rings})`, results.auto);
  check(errors.length === 0, `${tag} no console errors`, errors.slice(0, 3));
  console.log(`     ${tag} ${results.auto.fps} fps mean (min ${results.auto.min}, max ${results.auto.max}), frame ${results.auto.frameMs} ms, surface ${results.auto.size}, render ${results.auto.render}`);
  await context.close();
}

// 3. By hand.
if (!only || only === 'manual') {
  const { context, page, errors } = await open(['seconds=80']);
  await page.waitForFunction(() => /fps=/.test(window.__krate.out) || window.__krate.trap, null, { timeout: 60000 }).catch(() => {});
  await page.waitForTimeout(3000);
  const box = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
  const now = async () => (await lines(page)).at(-1);
  const hold = async (key, ms) => { await page.keyboard.down(key); await page.waitForTimeout(ms); await page.keyboard.up(key); await page.waitForTimeout(1100); };
  const before0 = await now();
  check(before0 && before0.auto === 'yes', `${tag} it flies itself until touched`, before0);
  // Focus the canvas with a click, as a person would.
  await page.mouse.click(box.x, box.y);
  const turn = async (key) => { const a = await now(); await hold(key, 1800); const b = await now(); return Number(b.yaw) - Number(a.yaw); };
  const wrapDeg = (d) => ((d + 540) % 360) - 180;
  const right = wrapDeg(await turn('ArrowRight'));
  const left = wrapDeg(await turn('ArrowLeft'));
  const manual = await now();
  check(manual.auto === 'no', `${tag} a key takes the controls from the autopilot`, manual);
  check(right > 5, `${tag} ArrowRight banks right (heading ${right.toFixed(0)} degrees)`, right);
  check(left < -5, `${tag} ArrowLeft banks left (heading ${left.toFixed(0)} degrees)`, left);
  const a1 = await now(); await hold('ArrowDown', 1800); const a2 = await now();
  check(Number(a2.speed) > Number(a1.speed) && Number(a2.alt) < Number(a1.alt), `${tag} ArrowDown dives: faster and lower (${a1.speed}->${a2.speed} km/h, ${a1.alt}->${a2.alt} m)`, { a1, a2 });
  await hold('ArrowUp', 1800); const a3 = await now();
  check(Number(a3.speed) < Number(a2.speed), `${tag} ArrowUp climbs: trades speed for height (${a2.speed}->${a3.speed} km/h)`, { a2, a3 });
  const w1 = await now(); await hold('d', 1500); const w2 = await now();
  check(wrapDeg(Number(w2.yaw) - Number(w1.yaw)) > 3, `${tag} D banks right too`, { w1, w2 });
  // A mouse drag is a stick: press, pull right, hold.
  const d1 = await now();
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  await page.mouse.move(box.x + 100, box.y, { steps: 5 });
  await page.waitForTimeout(1800);
  const dHeld = await now();
  await page.mouse.up();
  await page.waitForTimeout(1100);
  const d2 = await now();
  check(wrapDeg(Number(d2.yaw) - Number(d1.yaw)) > 5, `${tag} dragging right banks right (heading ${wrapDeg(Number(d2.yaw) - Number(d1.yaw)).toFixed(0)} degrees)`, { d1, dHeld, d2 });
  await page.keyboard.press('f'); await page.waitForTimeout(1200);
  check((await now()).fpsshown === 'yes', `${tag} F shows the frame rate`, await now());
  const s1 = await now(); await hold('e', 1500); const s2 = await now(); await hold('q', 2500); const s3 = await now();
  check(Number(s2.sun) > Number(s1.sun) && Number(s3.sun) < Number(s2.sun), `${tag} E raises the sun and Q lowers it (${s1.sun} -> ${s2.sun} -> ${s3.sun} degrees)`, { s1, s2, s3 });
  const shotPath = shots ? join(shots, `longlight-${engine}-manual.png`) : undefined;
  await page.screenshot(shotPath ? { path: shotPath } : {});
  await page.keyboard.press('r'); await page.waitForTimeout(1200);
  const rr = await now();
  check(Math.abs(Number(rr.z) - 2300) < 120 && Math.abs(Number(rr.x) + 200) < 120, `${tag} R starts again from the start (x=${rr.x} z=${rr.z})`, rr);
  // Dive into the sea: a crash, then the start again.
  const c0 = Number((await now()).crashes);
  await page.keyboard.down('ArrowDown');
  await page.waitForFunction((c) => { const l = window.__krate.out.trim().split('\n').filter((x) => /^fps=/.test(x)).at(-1) || ''; const m = /crashes=(\d+)/.exec(l); return m && Number(m[1]) > c; }, c0, { timeout: 40000 }).catch(() => {});
  await page.keyboard.up('ArrowDown');
  const c1 = Number((await now()).crashes);
  check(c1 > c0, `${tag} diving into the sea crashes (${c0} -> ${c1}) and it carries on`, { c0, c1 });
  const r = await page.evaluate(() => ({ trap: window.__krate.trap, gpu: window.__krate.gpu }));
  check(!r.trap && r.gpu && r.gpu.errors.length === 0, `${tag} no trap and no WebGPU error by hand`, r);
  check(errors.length === 0, `${tag} no console errors`, errors.slice(0, 3));
  const n = await page.evaluate(() => window.__krate.notices);
  check(n.length === 0, `${tag} no notice that something needs a computer, by hand`, n);
  results.manual = { right, left, dive: [a1, a2], climb: a3, drag: [d1, d2], sun: [s1.sun, s2.sun, s3.sun], restart: rr, crashes: [c0, c1] };
  await context.close();
}

// 4. A phone: touch, landscape, 3x. A finger dragged on the game steers it
// (Chromium only: Playwright drives a moving finger through Chromium's own
// touch input).
if (engine === 'chromium' && (!only || only === 'phone')) {
  const context = await browser.newContext({ viewport: { width: 844, height: 390 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}/run/${hash}?probe=1&arg=seconds%3D60`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.tap('#consentAllow');
  await page.waitForFunction(() => /fps=/.test(window.__krate.out) || window.__krate.trap, null, { timeout: 60000 }).catch(() => {});
  await page.waitForTimeout(5000);
  const box = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
  const cdp = await context.newCDPSession(page);
  const touch = (type, x, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y, id: 1 }] });
  const now = async () => (await lines(page)).at(-1);
  const t1 = await now();
  await touch('touchStart', box.x, box.y);
  for (let i = 1; i <= 8; i++) { await touch('touchMove', box.x + i * 12, box.y); await page.waitForTimeout(30); }
  await page.waitForTimeout(2000);
  const shotPath = shots ? join(shots, `longlight-${engine}-phone.png`) : undefined;
  await page.screenshot(shotPath ? { path: shotPath } : {});
  await touch('touchEnd', 0, 0);
  await page.waitForTimeout(1100);
  const t2 = await now();
  const turned = (((Number(t2.yaw) - Number(t1.yaw)) + 540) % 360) - 180;
  const r = await page.evaluate(() => ({ trap: window.__krate.trap, gpu: window.__krate.gpu, notices: window.__krate.notices }));
  const rates = (await lines(page)).slice(4).map((l) => Number(l.fps));
  results.phone = { turned, t1, t2, fps: rates.length ? Number((rates.reduce((a, b) => a + b, 0) / rates.length).toFixed(1)) : 0, size: t2 && t2.size, render: t2 && t2.render };
  check(t2 && t2.auto === 'no', `${tag} phone: a finger takes the controls`, t2);
  check(turned > 5, `${tag} phone: a finger dragged right banks right (heading ${turned.toFixed(0)} degrees)`, { t1, t2 });
  check(r.notices.length === 0 && !r.trap && r.gpu && r.gpu.errors.length === 0, `${tag} phone: no notice, trap or WebGPU error`, r);
  check(errors.length === 0, `${tag} phone: no console errors`, errors.slice(0, 3));
  console.log(`     ${tag} phone-shaped tab: ${results.phone.fps} fps, surface ${results.phone.size}, render ${results.phone.render}`);
  await context.close();
}

results.loadAfter = loadavg().map((n) => Number(n.toFixed(2)));
await browser.close();
server.close();
if (outJson) await writeFile(outJson, JSON.stringify(results, null, 2) + '\n');
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
