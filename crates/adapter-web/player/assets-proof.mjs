// An app's own pictures and files in a tab (krate:resources/assets, K-1525):
// the hub Worker itself runs here in Node over the worker tests' stand-ins,
// the Player is the one in cloud/worker/player-dist
// (scripts/build-web-player.sh), in Chromium on a computer and WebKit as an
// iPhone.
//
//   node --experimental-wasm-modules assets-proof.mjs
//
// The app is Sprite Proof (apps/krate-spriteproof), packed with only its
// manifest, code and assets/ as evidence/web-player/assets-check.krate. It
// reads assets/bg.rgba and assets/sprite.rgba and prints "assets:loaded",
// or exits 40 or 41 when either read fails, which is what every tab did
// before the Player served assets/.
//
// It checks, by what the app printed and what the page showed:
//   - both reads succeed: the app prints assets:loaded and draws;
//   - the page never says the app wanted something a tab cannot do.
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = process.env.DIST || join(repo, 'cloud', 'worker', 'player-dist');
const port = 8961;
const base = `http://127.0.0.1:${port}`;
const fileBytes = new Uint8Array(readFileSync(join(repo, 'evidence', 'web-player', 'assets-check.krate')));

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

let failed = 0;
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail)}`}`);
};

const up = await call(env, 'alice', 'POST', '/publish', { bytes: fileBytes });
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(up.body)}`);
const link = up.body.id;

const server = http.createServer(async (req, res) => {
  const chunks = [];
  try { for await (const c of req) chunks.push(c); } catch { return; }
  const body = Buffer.concat(chunks);
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) headers.set(k, Array.isArray(v) ? v.join(', ') : v);
  const request = new Request(base + req.url, { method: req.method, headers, body: req.method === 'GET' || req.method === 'HEAD' ? undefined : body });
  const answer = await worker.fetch(request, env, { waitUntil() {} }).catch((e) => new Response(String(e && e.stack), { status: 500 }));
  const out = {};
  answer.headers.forEach((v, k) => { out[k] = v; });
  out['cache-control'] = 'no-store';
  res.writeHead(answer.status, out);
  res.end(Buffer.from(await answer.arrayBuffer()));
}).listen(port, '127.0.0.1');

const plan = [
  ['chromium', 'desktop', { viewport: { width: 1280, height: 800 } }],
  ['webkit', 'iphone', { ...engines.devices['iPhone 13'] }],
].filter(([e]) => !process.env.ENGINES || process.env.ENGINES.split(',').includes(e));

try {
  for (const [engine, label, options] of plan) {
    const browser = await engines[engine].launch();
    const context = await browser.newContext(options);
    const page = await context.newPage();
    await page.goto(`${base}/run/${link}?probe=1&arg=--quick`);
    await page.waitForFunction(() => window.__krate && (window.__krate.state === 'consent' || window.__krate.state === 'refused'), null, { timeout: 45000 }).catch(() => {});
    if (await page.evaluate(() => window.__krate.state === 'consent')) await page.click('#consentAllow');
    await page.waitForFunction(() => window.__krate && (/assets:loaded|asset:/.test(window.__krate.out || '') || window.__krate.exit !== undefined || window.__krate.trap), null, { timeout: 45000 }).catch(() => {});
    const got = await page.evaluate(() => ({
      out: window.__krate.out || '',
      exit: window.__krate.exit,
      trap: window.__krate.trap || null,
      notice: document.getElementById('notice') && !document.getElementById('notice').hidden ? document.getElementById('noticeWords').textContent : '',
    }));
    check(/(^|\n)assets:loaded\n/.test(got.out) && !/asset:/.test(got.out), `[${label}] the app reads both of its bundled pictures`, got);
    check(!got.notice, `[${label}] the page does not say a tab cannot do it`, got.notice);
    await browser.close();
  }
} finally {
  server.close();
}
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log('all passed');
