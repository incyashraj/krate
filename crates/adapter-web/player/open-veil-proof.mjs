// K-1406: opening an app in a tab never shows an empty frame, the app's
// worker loads while the permission card is up, and an app opened again
// is not downloaded again. A real GPU app (Long Light) through the hub
// Worker in Node, the Player from cloud/worker/player-dist, Chromium on the
// machine's GPU.
//
//   [ENGINE=webkit] node --experimental-wasm-modules open-veil-proof.mjs <app.krate>
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { readFileSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';
const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const dist = join(here, '..', '..', '..', 'cloud', 'worker', 'player-dist');
const port = 8955;
const base = `http://127.0.0.1:${port}`;
const env = orgEnv({
  PUBLIC_BASE: base, VISITOR_SALT: 'proof',
  ASSETS: { async fetch(request) {
    const name = normalize(new URL(request.url).pathname).replace(/^\/+/, '');
    if (name.includes('..')) return new Response('no', { status: 404 });
    try { return new Response(await readFile(join(dist, name))); } catch { return new Response('not found', { status: 404 }); }
  } },
});
env.USAGE = { writeDataPoint() {} };
const up = await call(env, 'alice', 'POST', '/publish', { bytes: new Uint8Array(readFileSync(process.argv[2])) });
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(up.body)}`);
const hash = up.body.id;
// What the hub answered for the app's bytes, as it sent it (a browser
// shows the page its kept copy as a 200 after a 304).
const served = [];
const server = http.createServer(async (req, res) => {
  const chunks = []; for await (const c of req) chunks.push(c);
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) headers.set(k, Array.isArray(v) ? v.join(', ') : v);
  const request = new Request(base + req.url, { method: req.method, headers, body: req.method === 'GET' || req.method === 'HEAD' ? undefined : Buffer.concat(chunks) });
  const answer = await worker.fetch(request, env, { waitUntil() {} }).catch((e) => new Response(String(e && e.stack), { status: 500 }));
  if (req.url.startsWith(`/a/${hash}/web`)) served.push(answer.status);
  const out = {}; answer.headers.forEach((v, k) => { out[k] = v; });
  res.writeHead(answer.status, out);
  res.end(Buffer.from(await answer.arrayBuffer()));
}).listen(port, '127.0.0.1');

let failed = 0;
const check = (ok, what, detail) => { if (!ok) failed += 1; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail === undefined ? '' : ` -- ${JSON.stringify(detail)}`}`); };
// ENGINE=webkit for Safari's engine; Chromium on the machine's GPU otherwise.
const engine = process.env.ENGINE === 'webkit' ? 'webkit' : 'chromium';
// WebKit in a profile of its own: Playwright's throwaway WebKit session
// forgets Cache Storage across a navigation, which Safari does not.
const profile = engine === 'webkit' ? mkdtempSync(join(tmpdir(), 'krate-veil-webkit-')) : null;
const context = engine === 'webkit'
  ? await engines.webkit.launchPersistentContext(profile, { headless: true, viewport: { width: 1280, height: 800 } })
  : await (await engines.chromium.launch({ channel: 'chromium', headless: true, args: ['--enable-unsafe-webgpu', '--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist'] })).newContext({ viewport: { width: 1280, height: 800 } });
console.log(`${engine} ${context.browser() ? context.browser().version() : '(persistent profile)'}`);
// The second open is the same link opened again, in the same tab.
let tab = null;

async function openOnce(label) {
  const page = tab || (tab = await context.newPage());
  const log = [];
  page.on('response', (r) => { const u = r.url().replace(base, ''); if (u.startsWith(`/a/${hash}/web`) || u === '/player/app-worker.js') log.push({ u, status: r.status(), at: Date.now() }); });
  await page.goto(`${base}/run/${hash}`);
  const allow = page.getByRole('button', { name: /Allow and open/ });
  const asked = await allow.waitFor({ timeout: 30000 }).then(() => true, () => false);
  // Give the warm-up its moment, as a person reading the card would.
  if (asked) await page.waitForTimeout(800);
  const clickAt = Date.now();
  const workerBefore = log.some((e) => e.u === '/player/app-worker.js' && e.at < clickAt);
  if (asked) await allow.click();
  // What the page shows, every 60 ms, until the app's first frame and the veil is gone.
  const states = [];
  for (let i = 0; i < 200; i++) {
    const s = await page.evaluate(() => {
      const k = window.__krate;
      const vis = (id) => { const e = document.getElementById(id); return !!e && !e.hidden && e.getClientRects().length > 0; };
      return { appBytes: k.appBytes, state: k.state, veil: vis('veil'), frame: vis('frame'), loading: vis('loading'), first: k.marks.firstFrame !== undefined, gpu: k.gpu ? k.gpu.presents : 0, unveiled: k.marks.unveiled, allowed: k.marks.allowed, firstFrame: k.marks.firstFrame };
    });
    states.push(s);
    if (s.first && !s.veil && s.gpu > 0) break;
    await page.waitForTimeout(60);
  }
  const last = states[states.length - 1];
  // An empty frame: the frame up, no veil over it, and nothing drawn yet.
  const empty = states.filter((s) => s.frame && !s.veil && !(s.first && s.gpu > 0));
  console.log(`${label}: first frame ${Math.round(last.firstFrame - last.allowed)} ms after Allow, veil lifted at ${Math.round(last.unveiled - last.allowed)} ms`);
  page.removeAllListeners('response');
  const kept = states[0].appBytes || null;
  return { asked, workerBefore, empty: empty.length, samples: states.length, web: served.splice(0), drawn: last.first && last.gpu > 0, kept };
}

const one = await openOnce('first');
check(one.asked, 'the permission card is shown');
check(one.workerBefore, "the app's worker loads while the card is up");
check(one.drawn, 'the app draws its first frame');
check(one.empty === 0, 'from Allow to the first frame the frame is never shown empty', { emptySamples: one.empty, of: one.samples });
check(one.web.length === 1 && one.web[0] === 200, 'first open: the bundle is downloaded', one.web);
const two = await openOnce('again');
check(two.drawn, 'opened again, it draws');
check(two.web.length === 1 && two.web[0] === 304 && two.kept === 'kept', 'opened again: the hub says not changed and the page uses its kept copy', { hub: two.web, page: two.kept });
check(two.empty === 0, 'opened again: never an empty frame', { emptySamples: two.empty });
await context.close();
if (profile) rmSync(profile, { recursive: true, force: true });
server.close();
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
