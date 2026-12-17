// A first-person 3D game in a tab (krate:gfx/scene3d, krate:ui/pointer,
// krate:ui/touch): apps/krate-hollow, the 3D starter a game request is built
// from (IC-1012), opened from its link and PLAYED the way a person plays it
// -- on a computer with the mouse and keys, and as an Android phone with two
// thumbs -- against the hub Worker itself, running here in Node over the
// worker tests' stand-ins, with the Player from cloud/worker/player-dist
// (scripts/build-web-player.sh).
//
//   (cd ../../../apps/krate-hollow && cargo component build --release)
//   node --experimental-wasm-modules hollow-proof.mjs [out.json] [shot-dir] [seconds]
//
// It checks, per engine and screen:
//   (a) it opens and its scene draws with no WebGPU error and no trap;
//   (b) the house is ON the screen: the middle of the window is a picture,
//       and the floor and ceiling are there -- the bands above and below the
//       middle are not the clear colour (K-1414: on the GPU a face with a
//       corner behind the camera vanished, and a first-person floor is
//       exactly such a face);
//   (c) the title's words are over the scene, and a click (a tap) starts it;
//   (d) the hands move you: on a computer a click takes the pointer (Pointer
//       Lock) and the mouse turns the view, W walks; on a phone the left
//       thumb walks and the right thumb looks -- each changes the picture;
//   (e) frames per second over `seconds` (default 8) while playing;
//   (f) `quick`, the autopilot, plays the whole loop in the tab: keys picked
//       up, and the chaser walked and hunted (`playable:yes`).
//
// PLAYWRIGHT_MODULE and CHROMIUM may point at a playwright and a browser
// already on the machine.
import http from 'node:http';
import { readFile, writeFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { loadavg } from 'node:os';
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
const seconds = Number(process.argv[4] || 8);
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

const app = join(repo, 'apps', 'krate-hollow');
const component = readFileSync(join(app, 'target', 'wasm32-wasip1', 'release', 'krate_hollow.wasm'));
const bytes = packKrate(readFileSync(join(app, 'manifest.toml'), 'utf8'), component);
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

const ANDROID = 'Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36';
const IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1';
// A phone is held sideways for a game like this one.
const RUNS = [
  ['chromium', 'desktop', { width: 1280, height: 800 }, 2, undefined],
  ['chromium', 'android', { width: 915, height: 412 }, 2.625, ANDROID],
  ['webkit', 'desktop', { width: 1280, height: 800 }, 2, undefined],
  ['webkit', 'iphone', { width: 844, height: 390 }, 3, IPHONE],
];
const launch = (engine) => engines[engine].launch({
  headless: true,
  ...(engine === 'chromium' ? { channel: 'chromium', ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}) } : {}),
});

async function open(page, arg) {
  await page.goto(`${base}/run/${hash}?probe=1${arg ? `&arg=${arg}` : ''}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 30000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  await page.waitForFunction(() => window.__krate.scene3d && window.__krate.scene3d.frames > 30, null, { timeout: 60000 }).catch(() => {});
}

const read = (page) => page.evaluate(() => {
  const k = window.__krate;
  const s = k.scene3d || {};
  const frame = document.getElementById('screen').getBoundingClientRect();
  return {
    t: performance.now(), frames: s.frames || 0, triangles: s.triangles, size: s.size, errors: s.errors || [], lost: s.lost,
    webgpu: k.webgpu, trap: k.trap, exit: k.exit, out: k.out, notices: k.notices,
    words: (k.screen || []).map((p) => p.label || '').join(' | '),
    locked: Boolean(k.pointerLocked), lockWanted: Boolean(k.lockWanted), lockRefused: k.lockRefused,
    frameRect: { x: frame.x, y: frame.y, width: frame.width, height: frame.height },
  };
});

/// Mean brightness (0-255) of a box, in CSS pixels.
function brightness(png, box, dpr) {
  let sum = 0;
  let n = 0;
  for (let y = Math.round(box.y * dpr); y < Math.round((box.y + box.height) * dpr); y += 3) {
    for (let x = Math.round(box.x * dpr); x < Math.round((box.x + box.width) * dpr); x += 3) {
      const i = (y * png.width + x) * png.ch;
      sum += (png.px[i] + png.px[i + 1] + png.px[i + 2]) / 3;
      n += 1;
    }
  }
  return n ? sum / n : 0;
}

// How different two screenshots are: the share of sampled pixels that moved.
function changed(a, b) {
  const pa = readPng(a);
  const pb = readPng(b);
  if (pa.width !== pb.width || pa.height !== pb.height) return 1;
  let moved = 0;
  let seen = 0;
  for (let y = 0; y < pa.height; y += 7) {
    for (let x = 0; x < pa.width; x += 7) {
      const i = (y * pa.width + x) * pa.ch;
      seen += 1;
      const d = Math.abs(pa.px[i] - pb.px[i]) + Math.abs(pa.px[i + 1] - pb.px[i + 1]) + Math.abs(pa.px[i + 2] - pb.px[i + 2]);
      if (d > 24) moved += 1;
    }
  }
  return moved / seen;
}

const results = { measured: new Date().toISOString(), app: 'apps/krate-hollow', hash, seconds, loadBefore: loadavg().map((n) => Number(n.toFixed(2))), runs: [] };
const launched = {};
for (const [engine, label, viewport, dpr, ua] of RUNS) {
  const tag = `[${engine} ${label}]`;
  if (!(engine in launched)) {
    launched[engine] = await launch(engine).catch((e) => { console.log(`SKIP ${tag} ${engine} did not start here: ${String(e.message).split('\n')[0]}`); return null; });
  }
  const browser = launched[engine];
  if (!browser) continue;
  const phone = Boolean(ua);
  const context = await browser.newContext({ viewport, deviceScaleFactor: dpr, userAgent: ua, isMobile: phone, hasTouch: phone });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  const shot = async (name) => page.screenshot(shots ? { path: join(shots, `hollow-${engine}-${label}-${name}.png`) } : {});

  // (a) (c) The title over the house.
  await open(page, '');
  await page.waitForTimeout(1500);
  let r = await read(page);
  check(r.webgpu && r.webgpu.ok && r.frames > 30 && r.errors.length === 0 && !r.lost && !r.trap, `${tag} it opens and the scene draws`, { webgpu: r.webgpu, frames: r.frames, errors: r.errors.slice(0, 2), trap: r.trap });
  check(/HOLLOW/.test(r.words) && /(Tap|Click)/.test(r.words), `${tag} the title's words are over the scene`, r.words.slice(0, 200));
  await shot('title');
  const f = r.frameRect;
  const cx = f.x + f.width / 2;
  const cy = f.y + f.height / 2;

  // Start: a click, or a tap.
  if (phone) await page.touchscreen.tap(cx, cy);
  else await page.mouse.click(cx, cy);
  await page.waitForTimeout(800);
  r = await read(page);
  check(/KEYS 0\/3/.test(r.words), `${tag} a ${phone ? 'tap' : 'click'} starts the game`, r.words.slice(0, 200));
  const start = await shot('start');
  // (b) The house fills the screen: picture in the middle, and floor and
  // ceiling in the bands where only they can be.
  const png = readPng(start);
  // A low-pixel house has few colours by design, so the floor and ceiling
  // are judged by light: the clear colour is near black (about 3 of 255).
  const middle = colours(png, { x: f.x + f.width * 0.2, y: f.y + f.height * 0.35, width: f.width * 0.6, height: f.height * 0.3 }, dpr);
  const floor = brightness(png, { x: f.x + f.width * 0.45, y: f.y + f.height * 0.86, width: f.width * 0.5, height: f.height * 0.08 }, dpr);
  const ceiling = brightness(png, { x: f.x + f.width * 0.45, y: f.y + f.height * 0.1, width: f.width * 0.5, height: f.height * 0.08 }, dpr);
  check(middle > 6 && floor > 10 && ceiling > 10, `${tag} the house is drawn: walls ${middle} colours, floor ${floor.toFixed(0)} and ceiling ${ceiling.toFixed(0)} of 255 bright`, { middle, floor, ceiling });

  // (d) The hands.
  let walked;
  let looked;
  if (!phone) {
    // A second click takes the pointer: a browser locks it only inside a
    // click, and the first one asked for it.
    await page.mouse.click(cx, cy);
    await page.waitForTimeout(300);
    r = await read(page);
    const lockNote = engine === 'webkit' ? ' (WebKit headless may refuse Pointer Lock; the held-button drag still looks)' : '';
    if (r.locked) check(true, `${tag} the click took the pointer for mouse-look`);
    else console.log(`note ${tag} the pointer was not locked${lockNote}: ${JSON.stringify({ wanted: r.lockWanted, refused: r.lockRefused })}`);
    const before = await shot('before-look');
    if (r.locked) {
      for (let i = 0; i < 20; i += 1) await page.mouse.move(cx + 18 * (i + 1), cy, { steps: 1 });
    } else {
      await page.mouse.move(cx, cy);
      // At a hand's pace: a drag a person makes lasts a few frames.
      await page.mouse.down();
      for (let i = 1; i <= 20; i += 1) {
        await page.mouse.move(cx + 18 * i, cy);
        await page.waitForTimeout(30);
      }
      await page.mouse.up();
    }
    await page.waitForTimeout(400);
    const after = await shot('after-look');
    looked = changed(before, after);
    await page.keyboard.down('w');
    await page.waitForTimeout(1500);
    await page.keyboard.up('w');
    await page.waitForTimeout(300);
    walked = changed(after, await shot('after-walk'));
  } else if (engine !== 'chromium') {
    console.log(`note ${tag} thumbs not driven: WebKit has no way here to hold two fingers (the Android run drives them)`);
  } else {
    // Two thumbs at once, through the browser's own touch input.
    const cdp = await context.newCDPSession(page);
    const touch = (type, points) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: points });
    const before = await shot('before-thumbs');
    const lx = f.x + f.width * 0.2;
    const ly = f.y + f.height * 0.7;
    await touch('touchStart', [{ x: lx, y: ly, id: 1 }]);
    for (let i = 1; i <= 30; i += 1) {
      await touch('touchMove', [{ x: lx, y: ly - Math.min(i * 4, 60), id: 1 }]);
      await page.waitForTimeout(50);
    }
    await touch('touchEnd', []);
    await page.waitForTimeout(300);
    const after = await shot('after-walk');
    walked = changed(before, after);
    const rx = f.x + f.width * 0.75;
    await touch('touchStart', [{ x: rx, y: ly, id: 2 }]);
    for (let i = 1; i <= 15; i += 1) {
      await touch('touchMove', [{ x: rx - i * 12, y: ly, id: 2 }]);
      await page.waitForTimeout(40);
    }
    await touch('touchEnd', []);
    await page.waitForTimeout(300);
    looked = changed(after, await shot('after-look'));
    r = await read(page);
    check(/Left thumb walks/.test(r.words) || /KEYS/.test(r.words), `${tag} a phone is told how to play with thumbs`, r.words.slice(0, 200));
  }
  if (walked !== undefined) check(walked > 0.05, `${tag} walking changes the view (${(walked * 100).toFixed(0)}% of the picture)`, walked);
  if (looked !== undefined) check(looked > 0.05, `${tag} looking turns the view (${(looked * 100).toFixed(0)}% of the picture)`, looked);

  // (e) Frames a second while playing.
  const a = await read(page);
  await page.waitForTimeout(seconds * 1000);
  const b = await read(page);
  const fps = (b.frames - a.frames) / ((b.t - a.t) / 1000);
  console.log(`     ${tag} ${fps.toFixed(1)} fps over ${seconds} s, ${b.triangles} triangles a frame at ${b.size && b.size.join('x')}`);
  check(fps >= 20, `${tag} at least 20 frames a second`, fps);
  check(!b.trap && errors.length === 0, `${tag} no trap, no console errors`, { trap: b.trap, errors: errors.slice(0, 3) });
  results.runs.push({ engine, label, viewport, deviceScaleFactor: dpr, fps: Number(fps.toFixed(1)), triangles: b.triangles, sceneSize: b.size,
    walked: walked && Number(walked.toFixed(3)), looked: looked && Number(looked.toFixed(3)), locked: b.locked, colours: { middle, floor, ceiling } });
  await context.close();
}

// (f) The autopilot in a tab: the whole loop, through the same code.
{
  const browser = launched.chromium;
  if (browser) {
    const tag = '[chromium quick]';
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    await open(page, 'quick');
    await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 120000 }).catch(() => {});
    const r = await read(page);
    check(r.exit === 0 && /playable:yes/.test(r.out) && /keys:[1-3]/.test(r.out), `${tag} the autopilot picks up keys and she hunts it`, { exit: r.exit, out: r.out, trap: r.trap });
    results.quick = r.out;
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
