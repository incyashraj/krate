// The ad question in a real browser (Plan/growth/ADS-PLAN-2026-12-22): the hub
// Worker runs here in Node over the worker tests' stand-ins, the Player is the
// one in cloud/worker/player-dist (scripts/build-web-player.sh), and Chromium
// opens an ad's link -- the app's own link with ?via=ad-1 -- on phones and a
// computer.
//
//   node --experimental-wasm-modules ad-ask-proof.mjs [shot-dir]
//
// It checks, by what the page and the hub actually did:
//   - someone from an ad, after using the app a while (?ask_after shortens
//     it), sees one card: "What would you make with this?";
//   - it fits the screen at 320x568 to 430x932, sits low on a full-screen
//     app above the Krate button, and leaves most of the app showing;
//   - an answer sent reaches the hub with the ad's tag and the words, beside
//     the open the same tag counted, and the card thanks them with a way to
//     make it;
//   - it is asked once per app: after an answer or a "not now" it does not
//     come back;
//   - nobody who came any other way is asked.
// PLAYWRIGHT_MODULE and CHROMIUM may point at a playwright-core and a
// browser already on the machine.
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = join(repo, 'cloud', 'worker', 'player-dist');
const shots = process.argv[2] || null;
const port = 8934;
const base = `http://127.0.0.1:${port}`;

const points = [];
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
env.USAGE = { writeDataPoint: (p) => points.push(p) };

const bytes = new Uint8Array(readFileSync(join(repo, 'evidence', 'ported', 'savings.krate')));
const up = await call(env, 'alice', 'POST', '/publish', { bytes });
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

const browser = await chromium.launch({ headless: true, ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}) });
let failed = 0;
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail)}`}`);
};
const IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Instagram 350.0.0.0 (iPhone14,5; iOS 18_0; en_US)';
// A real browser's words: headless Chromium says HeadlessChrome, which the hub
// rightly treats as a bot and keeps nothing from.
const MAC_CHROME = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';
const IPHONE_SAFARI = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';

/// Open the link, allow the app if asked, and wait `wait` ms of use.
async function openApp(page, query, wait = 1500) {
  await page.goto(`${base}/run/${hash}${query}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 30000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  await page.waitForFunction(() => window.__krate.frames > 0 && window.__krate.asked, null, { timeout: 30000 }).catch(() => {});
  await page.waitForTimeout(wait);
  return page.evaluate(() => {
    const a = document.getElementById('ask'), r = a.getBoundingClientRect(), i = document.getElementById('askWords').getBoundingClientRect();
    return {
      shown: !a.hidden, asked: window.__krate.asked, text: a.innerText,
      top: r.top, bottom: r.bottom, left: r.left, right: r.right, inputH: i.height,
      width: innerWidth, height: innerHeight, scroll: document.documentElement.scrollWidth,
      immersive: document.body.classList.contains('immersive'),
      menuTop: document.getElementById('immersiveMenu').getBoundingClientRect().top || innerHeight,
    };
  });
}

// From an ad, on phones of every size we promise, and a computer.
const SIZES = [['phone 320x568', { width: 320, height: 568 }, IPHONE], ['phone 390x844', { width: 390, height: 844 }, IPHONE], ['phone 430x932', { width: 430, height: 932 }, IPHONE_SAFARI], ['desktop', { width: 1280, height: 800 }, MAC_CHROME]];
for (const [label, viewport, ua] of SIZES) {
  points.length = 0;
  for (const k of [...env._kv.keys()]) if (k.startsWith('opinion:')) env._kv.delete(k);
  const phone = ua !== MAC_CHROME;
  const context = await browser.newContext({ viewport, userAgent: ua, isMobile: phone, hasTouch: phone });
  await context.route('https://krate.tech/**', (route) => route.fulfill({ status: 204, body: '' }));
  const page = await context.newPage();
  const first = await openApp(page, '?via=ad-1&ask_after=400');
  check(first.shown && /What would you make with this\?/.test(first.text), `[${label}] someone from an ad is asked what they would make`, first);
  check(first.left >= 0 && first.right <= first.width && first.top >= 0 && first.bottom <= first.height && first.scroll <= first.width,
    `[${label}] the card is inside the screen and nothing scrolls sideways`, first);
  check(first.inputH >= 36, `[${label}] the box is big enough to tap`, first.inputH);
  check((first.bottom - first.top) <= first.height * 0.3, `[${label}] most of the app still shows`, { h: first.bottom - first.top, screen: first.height });
  if (phone) check(first.immersive && first.top > first.height * 0.6 && first.bottom <= first.menuTop, `[${label}] low on the full-screen app, in reach of the thumb, above the Krate button`, first);
  if (shots && label === 'phone 390x844') await page.screenshot({ path: join(shots, 'ad-ask-card.png') });

  // Typed key by key and sent with the keyboard's own Send (Enter), so the
  // app's key handling is proven not to swallow it.
  await page.click('#askWords');
  await page.keyboard.type('A packing list for my family trips');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => window.__krate.asked === 'sent', null, { timeout: 5000 }).catch(() => {});
  const opens = points.filter((p) => p.blobs[0] === 'open');
  const said = points.filter((p) => p.blobs[0] === 'opinion');
  check(opens.length === 1 && opens[0].blobs[10] === 'ad-1', `[${label}] the open is counted with the ad's tag`, opens.map((p) => p.blobs));
  check(said.length === 1 && said[0].blobs[10] === 'ad-1' && said[0].blobs[13] === 'A packing list for my family trips' && said[0].blobs[7] === hash,
    `[${label}] the answer reaches the hub with the ad's tag and the words`, said.map((p) => p.blobs));
  const kept = [...env._kv.keys()].filter((k) => k.startsWith('opinion:'));
  check(kept.length === 1, `[${label}] and is kept as one record`, kept);
  const after = await page.evaluate(() => ({ text: document.getElementById('ask').innerText, make: !document.getElementById('askMake').hidden, href: document.getElementById('askMake').href, row: document.getElementById('askRow').hidden }));
  check(/Thank you\./.test(after.text) && after.make && after.row && after.href === `https://krate.tech/app/?via=player&from=${hash}#idea=${encodeURIComponent('A packing list for my family trips')}`,
    `[${label}] it says thank you, with a way to make it`, after);
  if (shots && label === 'phone 390x844') await page.screenshot({ path: join(shots, 'ad-ask-thanks.png') });
  const [popup] = await Promise.all([context.waitForEvent('page', { timeout: 5000 }).catch(() => null), page.click('#askMake')]);
  await page.waitForTimeout(300);
  check(points.some((p) => p.blobs[0] === 'badge' && p.blobs[10] === 'ad-1'), `[${label}] Make it is counted for the ad, like Make your own`, points.map((p) => p.blobs[0]));
  if (popup) await popup.close();

  const again = await openApp(page, '?via=ad-1&ask_after=400');
  check(!again.shown && again.asked === 'before', `[${label}] asked once: after an answer it does not come back`, again);
  await context.close();
}

// "Not now" is remembered too.
{
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, userAgent: IPHONE, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  const first = await openApp(page, '?via=ad-2&ask_after=400');
  check(first.shown, '[phone] ad-2 asks too', first);
  await page.click('#askClose');
  const again = await openApp(page, '?via=ad-2&ask_after=400');
  check(!again.shown && again.asked === 'before', '[phone] Not now is remembered: the card does not come back', again);
  check(!points.some((p) => p.blobs[0] === 'opinion' && p.blobs[10] === 'ad-2'), '[phone] closing it sends nothing', null);
  await context.close();
}

// Nobody who came any other way is asked: a shared link, a post's tag, no tag.
for (const query of ['', '?via=insta-post', '?via=adam', '?via=reddit']) {
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, userAgent: IPHONE, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  const seen = await openApp(page, `${query}${query ? '&' : '?'}ask_after=200`, 1200);
  check(!seen.shown && seen.asked === 'not-asked', `[phone] not asked when the link is ${query || 'untagged'}`, seen);
  await context.close();
}

await browser.close();
server.close();
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
