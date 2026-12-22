// The receive loop in a real browser (F-320, K-1132): the hub Worker itself
// runs here in Node over the worker tests' stand-ins, the Player is the one
// in cloud/worker/player-dist (scripts/build-web-player.sh), and Chromium
// opens a shared link the way a person does -- a desktop and a phone.
//
//   node --experimental-wasm-modules receive-proof.mjs [shot-dir]
//
// It checks, by what the page and the hub actually did:
//   - the open is counted once, after the app is on the screen, as kind
//     "open" from client "tab", with the post's ?via= tag;
//   - "Made with Krate / Make your own" is under the app, linking to Studio
//     with the app's hash, and pressing it is counted;
//   - Report sends with no account and lands in the hub's record;
//   - a phone is never told "your computer";
//   - a phone that used the app is offered a way to keep it, once, with
//     the steps for that phone, and the app's data is asked to stay;
//   - the home screen keeps the app's own link (/run/v<line>), which opens
//     the current version, so an update reaches a kept app too;
//   - a phone held sideways can read a tall permission card from its top,
//     and a phone or a tablet is never offered Krate for a computer;
//   - an in-app browser that cannot run the app sends the person to the
//     phone's own browser (Chrome on Android, Safari on an iPhone);
//   - krate.tech/open on an iPad (which says it is a Mac) leads with the
//     tab and offers no Mac download, and on a computer says the app opens
//     in the tab before it says anything about installing.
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
const port = 8932;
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

// An app that asks for its own storage, so the permission card shows.
const bytes = new Uint8Array(readFileSync(join(repo, 'evidence', 'ported', 'savings.krate')));
const up = await call(env, 'alice', 'POST', '/publish', { bytes });
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(up.body)}`);
const hash = up.body.id;
const line = (/\/a\/(v[0-9a-f]{11})$/.exec(up.body.url) || [])[1];
// An app with a long list of asks, for the card on a phone held sideways.
const tall = await call(env, 'alice', 'POST', '/publish', { bytes: new Uint8Array(readFileSync(join(repo, 'evidence', 'ported', 'ddh.krate'))) });
if (tall.status !== 200) throw new Error(`publish ddh: ${tall.status}`);

const server = http.createServer(async (req, res) => {
  const chunks = [];
  // A request the browser abandons as the proof closes it ends "aborted";
  // uncaught, that ended the whole proof after every check had passed.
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
const IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';

for (const [label, viewport, ua] of [['desktop', { width: 1280, height: 800 }, undefined], ['phone', { width: 375, height: 812 }, IPHONE]]) {
  points.length = 0;
  const context = await browser.newContext({ viewport, userAgent: ua, isMobile: Boolean(ua), hasTouch: Boolean(ua) });
  // krate.tech is not this machine: "Make your own" opens a blank answer.
  await context.route('https://krate.tech/**', (route) => route.fulfill({ status: 204, body: '' }));
  const page = await context.newPage();
  await page.goto(`${base}/run/${hash}?via=proof`);
  await page.waitForFunction(() => window.__krate && window.__krate.state === 'consent', null, { timeout: 30000 }).catch(() => {});
  const consent = await page.evaluate(() => document.body.innerText);
  check(!points.some((p) => p.blobs[0] === 'open'), `[${label}] nothing is counted before the app is allowed`, points.map((p) => p.blobs[0]));
  await page.click('#consentAllow');
  await page.waitForFunction(() => window.__krate.frames > 0 && window.__krate.counted, null, { timeout: 30000 }).catch(() => {});
  await page.waitForTimeout(300);
  const opens = points.filter((p) => p.blobs[0] === 'open');
  check(opens.length === 1 && opens[0].blobs[2] === 'tab' && opens[0].blobs[7] === hash && opens[0].blobs[10] === 'proof',
    `[${label}] one open, from the tab, for this app, with the post's tag`, opens.map((p) => p.blobs));
  // A phone gives a running app the whole screen: Krate's bar and the
  // Made with line are behind the small Krate button over it.
  if (label === 'phone') {
    const full = await page.evaluate(() => { const f = document.getElementById('screen').getBoundingClientRect(); return { immersive: document.body.classList.contains('immersive'), made: getComputedStyle(document.getElementById('made')).display, cover: (f.width * f.height) / (innerWidth * innerHeight) }; });
    check(full.immersive && full.made === 'none' && full.cover >= 0.95, '[phone] the app has the whole screen, the Made with line behind the Krate button', full);
    await page.click('#immersiveMenu');
    await page.waitForTimeout(200);
  }
  const made = await page.evaluate(() => ({ shown: !document.getElementById('made').hidden && getComputedStyle(document.getElementById('made')).display !== 'none', href: document.getElementById('makeOwn').href, text: document.getElementById('made').innerText }));
  check(made.shown && made.href.startsWith(`https://krate.tech/app/?via=player&from=${hash}#like=`) && /Made with Krate/.test(made.text) && /Make your own/.test(made.text),
    `[${label}] Made with Krate, Make your own, linking to Studio with the app`, made);
  const frame = await page.evaluate(() => { const f = document.getElementById('frame').getBoundingClientRect(); const m = document.getElementById('made').getBoundingClientRect(); return { frameBottom: f.bottom, madeTop: m.top, scroll: document.documentElement.scrollWidth, width: innerWidth }; });
  if (label === 'phone') check(frame.scroll <= frame.width, '[phone] the Krate button brings the line over the app, and nothing scrolls sideways', frame);
  else check(frame.frameBottom <= frame.madeTop + 0.5 && frame.scroll <= frame.width, `[${label}] the line never covers the app, and nothing scrolls sideways`, frame);
  const [popup] = await Promise.all([context.waitForEvent('page', { timeout: 5000 }).catch(() => null), page.click('#makeOwn')]);
  await page.waitForTimeout(300);
  check(points.some((p) => p.blobs[0] === 'badge' && p.blobs[7] === hash), `[${label}] pressing Make your own is counted`, points.map((p) => p.blobs[0]));
  if (popup) await popup.close();
  await page.click('#reportOpen');
  await page.click('input[value="scam"]');
  await page.fill('#reportNote', 'proof');
  await page.click('#reportSend');
  await page.waitForFunction(() => window.__krate.reported, null, { timeout: 5000 }).catch(() => {});
  const record = JSON.parse(env._kv.get(`app-report:${hash}`) || 'null');
  check(record && record.reports.some((r) => r.why === 'scam' && r.note === 'proof'), `[${label}] Report sends with no account and reaches the hub's record`, record);
  if (shots) await page.screenshot({ path: join(shots, `receive-proof-${label}.png`) });
  if (label === 'phone') {
    const all = consent + (await page.evaluate(() => document.body.innerText));
    check(!/your computer/i.test(all), '[phone] nothing on the page says "your computer"', all.match(/.{0,40}your computer.{0,20}/i));
    check(/It runs in this tab and stops when you close it\./.test(consent), '[phone] the card says it runs in this tab and stops when it is closed', consent.slice(0, 300));
  }
  env._kv.delete(`app-report:${hash}`);
  await context.close();
}
// Keep it: a phone, after use (shortened by ?keep_after), sees one card with
// its own steps; saying not now is remembered; a computer never sees it.
for (const [label, viewport, ua] of [['phone', { width: 375, height: 812 }, IPHONE], ['desktop', { width: 1280, height: 800 }, undefined]]) {
  const context = await browser.newContext({ viewport, userAgent: ua, isMobile: Boolean(ua), hasTouch: Boolean(ua) });
  const page = await context.newPage();
  const open = async () => {
    await page.goto(`${base}/run/${hash}?keep_after=400`);
    await page.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 30000 }).catch(() => {});
    // A yes is remembered for the app in this browser (K-1316): the second
    // open goes straight in.
    if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
    await page.waitForFunction(() => window.__krate.frames > 0 && window.__krate.keep, null, { timeout: 30000 }).catch(() => {});
    await page.waitForTimeout(1200);
    return page.evaluate(() => {
      const k = document.getElementById('keep'), r = k.getBoundingClientRect(), m = document.getElementById('made').getBoundingClientRect();
      return { shown: !k.hidden, text: k.innerText, keep: window.__krate.keep, persisted: window.__krate.persisted, top: r.top, bottom: r.bottom, madeTop: m.top, left: r.left, right: r.right, width: innerWidth, height: innerHeight, immersive: document.body.classList.contains('immersive') };
    });
  };
  const first = await open();
  if (label === 'phone') {
    check(first.shown && first.keep.kind === 'ios' && /Keep Budget Splitter/.test(first.text) && /Share, then Add to Home Screen/.test(first.text),
      '[phone] after use, one card says how to keep the app on this phone', first);
    check(first.immersive && first.top >= 0 && first.bottom <= first.height * 0.5 && first.left >= 0 && first.right <= first.width, '[phone] the card sits high on the full-screen app, clear of the thumbs, inside the screen', first);
    check(typeof first.persisted === 'boolean', "[phone] the app's data is asked to stay", first.persisted);
    if (shots) await page.screenshot({ path: join(shots, 'receive-proof-keep.png') });
    await page.click('#keepClose');
    const second = await open();
    check(!second.shown && second.keep.already, '[phone] Not now is remembered: the card does not come back', second);
  } else {
    check(!first.shown && !first.keep.offered, '[desktop] a computer is not offered a home screen', first);
  }
  await context.close();
}
// The home screen keeps the app's own link: the manifest a phone adds is
// /run/v<line>, and that address opens the app as it is now.
{
  const context = await browser.newContext({ viewport: { width: 375, height: 812 }, userAgent: IPHONE, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  await page.goto(`${base}/run/${hash}`);
  await page.waitForFunction(() => window.__krate && window.__krate.install, null, { timeout: 30000 }).catch(() => {});
  const kept = await page.evaluate(() => ({ install: window.__krate.install, manifest: (document.querySelector('link[rel="manifest"]') || {}).href || '' }));
  check(line && kept.install && kept.install.base === `/run/${line}` && kept.manifest.startsWith(`${base}/run/${line}/app.webmanifest`),
    "[phone] the home screen keeps the app's own link, not this one build", { line, kept });
  const manifest = await (await fetch(kept.manifest)).json().catch(() => ({}));
  check(manifest.start_url === `/run/${line}`, '[phone] and the app it adds starts there', manifest);
  await page.goto(`${base}/run/${line}`);
  await page.waitForFunction(() => window.__krate && window.__krate.state === 'consent', null, { timeout: 30000 }).catch(() => {});
  await page.click('#consentAllow').catch(() => {});
  await page.waitForFunction(() => window.__krate && window.__krate.frames > 0, null, { timeout: 30000 }).catch(() => {});
  const there = await page.evaluate(() => (window.__krate ? { frames: window.__krate.frames, app: window.__krate.app && window.__krate.app.name, base: window.__krate.install && window.__krate.install.base } : { page: document.body.innerText.slice(0, 120) }));
  check(there.frames > 0 && there.app === 'Budget Splitter' && there.base === `/run/${line}`, "[phone] the app's own link opens the app as it is now", there);
  await page.goto(`${base}/run/v00000000000`);
  await page.waitForFunction(() => window.__krate && window.__krate.state === 'refused', null, { timeout: 30000 }).catch(() => {});
  const madeUp = await page.evaluate(() => (window.__krate ? window.__krate.refused : document.body.innerText.slice(0, 120)));
  check(madeUp && madeUp.title === 'This app is not on Krate', '[phone] a made-up app link says it is not on Krate', madeUp);
  await context.close();
}
// A phone held sideways and a tablet: the tall card starts at its top, and
// Krate for a computer is not offered in the bar.
const IPAD = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15';
for (const [label, viewport, ua, touch] of [['phone sideways', { width: 844, height: 390 }, IPHONE, 0], ['iPad', { width: 820, height: 1180 }, IPAD, 5], ['desktop', { width: 1280, height: 800 }, undefined, 0]]) {
  const context = await browser.newContext({ viewport, userAgent: ua, isMobile: label === 'phone sideways', hasTouch: Boolean(ua) });
  // An iPad's Safari says Macintosh and has five touch points.
  if (touch) await context.addInitScript((n) => Object.defineProperty(Navigator.prototype, 'maxTouchPoints', { get: () => n }), touch);
  const page = await context.newPage();
  await page.goto(`${base}/run/${tall.body.id}`);
  await page.waitForFunction(() => window.__krate && window.__krate.state === 'consent', null, { timeout: 30000 }).catch(() => {});
  const look = await page.evaluate(() => {
    const t = document.getElementById('consentTitle').getBoundingClientRect(), st = document.getElementById('stage').getBoundingClientRect();
    const k = document.getElementById('getKrate'), kr = k.getBoundingClientRect();
    return { titleTop: t.top, stageTop: st.top, shown: kr.width > 0 && getComputedStyle(k).display !== 'none', href: k.getAttribute('href'), words: k.textContent };
  });
  check(look.titleTop >= look.stageTop - 0.5, `[${label}] the permission card starts at its top, where it can be read`, look);
  // Get Krate (IC-1016): a computer downloads Krate for itself with this
  // app inside; a phone or a tablet is never handed a computer's download.
  const forComputer = /^\/get\/[0-9a-f]{64}\/(mac|mac-intel|windows|windows-arm|linux|linux-arm)$/.test(look.href || '');
  check(label === 'desktop' ? look.shown && forComputer && look.words === 'Get Krate' : !forComputer,
    `[${label}] ${label === 'desktop' ? 'a computer is offered Krate for itself, with this app, in the bar' : 'Krate for a computer is not offered in the bar'}`, look);
  if (shots && label === 'phone sideways') await page.screenshot({ path: join(shots, 'receive-proof-sideways.png') });
  await context.close();
}
// An in-app browser that does not give a tab shared memory (the hub's
// isolation headers taken off on the way in): the way out is the phone's
// own browser, never a computer.
const INSTAGRAM_ANDROID = 'Mozilla/5.0 (Linux; Android 14; Pixel 8 Build/AP2A.240805.005; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/130.0.0.0 Mobile Safari/537.36 Instagram 352.0.0.38.100 Android';
const INSTAGRAM_IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Instagram 352.0.0.20.104 (iPhone15,2; iOS 18_0)';
for (const [label, ua] of [['Instagram on Android', INSTAGRAM_ANDROID], ['Instagram on an iPhone', INSTAGRAM_IPHONE]]) {
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, userAgent: ua, isMobile: true, hasTouch: true, permissions: ['clipboard-read', 'clipboard-write'] });
  await context.route(`${base}/**`, async (route) => {
    const r = await route.fetch();
    const h = { ...r.headers() };
    delete h['cross-origin-opener-policy'];
    delete h['cross-origin-embedder-policy'];
    return route.fulfill({ response: r, headers: h });
  });
  const page = await context.newPage();
  await page.goto(`${base}/run/${hash}?via=proof`);
  await page.waitForFunction(() => window.__krate && window.__krate.state === 'refused', null, { timeout: 30000 }).catch(() => {});
  const r = await page.evaluate(() => ({ text: document.body.innerText, act: document.getElementById('refusedAct').textContent, href: document.getElementById('refusedAct').getAttribute('href') }));
  if (/Android/.test(ua)) {
    check(r.act === 'Open in Chrome' && r.href === `intent://127.0.0.1:${port}/run/${hash}?via=proof#Intent;scheme=http;package=com.android.chrome;end` && /Instagram's browser cannot run Krate apps/.test(r.text),
      `[${label}] the way out is Chrome, by an intent link to this same address`, r);
  } else {
    await page.click('#refusedAct');
    await page.waitForFunction(() => window.__krate.copied, null, { timeout: 5000 }).catch(() => {});
    const copied = await page.evaluate(() => window.__krate.copied);
    check(r.act === 'Copy the link' && /Open in Safari/.test(r.text) && copied === `${base}/run/${hash}?via=proof`, `[${label}] the way out is Safari: the steps, and the link copied`, { ...r, copied });
  }
  check(!/computer/i.test(r.text), `[${label}] nothing tells a phone to use a computer`, r.text);
  if (shots) await page.screenshot({ path: join(shots, `receive-proof-in-app-${/Android/.test(ua) ? 'android' : 'iphone'}.png`) });
  await context.close();
}
// krate.tech/open, served from the repo, with the hub's /meta answered by
// the hub running here: an iPad gets the tab and no Mac download; a
// computer is told the app opens in the tab before anything about Krate.
for (const [label, viewport, ua, touch] of [['iPad', { width: 820, height: 1180 }, IPAD, 5], ['desktop', { width: 1280, height: 900 }, undefined, 0]]) {
  const context = await browser.newContext({ viewport, userAgent: ua, hasTouch: Boolean(ua) });
  if (touch) await context.addInitScript((n) => Object.defineProperty(Navigator.prototype, 'maxTouchPoints', { get: () => n }), touch);
  await context.route('https://krate.tech/**', async (route) => {
    let p = normalize(new URL(route.request().url()).pathname);
    if (p.startsWith('/open')) p = '/open/index.html';
    for (const root of [join(repo, 'docs'), join(repo, 'docs', 'landing')]) {
      try { return route.fulfill({ status: 200, contentType: p.endsWith('.html') ? 'text/html' : p.endsWith('.css') ? 'text/css' : p.endsWith('.js') ? 'text/javascript' : undefined, body: await readFile(join(root, p)) }); } catch {}
    }
    return route.fulfill({ status: 404, body: '' });
  });
  await context.route('https://api.github.com/**', (route) => route.fulfill({ status: 404, body: '' }));
  await context.route('https://hub.krate.tech/**', async (route) => {
    const u = new URL(route.request().url());
    if (!u.pathname.startsWith('/meta/')) return route.fulfill({ status: 204, body: '' });
    const r = await route.fetch({ url: base + u.pathname });
    return route.fulfill({ response: r, headers: { ...r.headers(), 'access-control-allow-origin': '*' } });
  });
  const page = await context.newPage();
  await page.goto(`https://krate.tech/open/?a=${hash}`);
  await page.waitForSelector('#taTab:not([hidden])', { timeout: 10000 }).catch(() => {});
  const o = await page.evaluate(() => {
    const seen = (id) => { const e = document.getElementById(id); return Boolean(e && !e.closest('[hidden]') && e.getBoundingClientRect().width > 0); };
    return { tab: seen('taTab'), href: document.getElementById('taTab').href, get: seen('taGet'), steps: seen('steps'), lede: document.querySelector('.pagesub').textContent, sub: document.getElementById('taSize').textContent, main: document.querySelector('main').innerText };
  });
  const tabFirst = o.tab && o.href === `https://hub.krate.tech/run/${hash}`;
  if (label === 'iPad') {
    check(tabFirst && !o.get && !o.steps && !/\bMacs?\b|computer|Download/.test(o.main) && /opens right here in your browser/.test(o.lede),
      '[iPad] /open leads with the tab, with no Mac download and no computer steps', o);
  } else {
    check(tabFirst && o.get && o.steps && /^It opens right here in this tab/.test(o.lede) && /opens in this tab/.test(o.sub),
      '[desktop] /open says the app opens in this tab first, and keeps Krate second', { lede: o.lede, sub: o.sub, get: o.get });
  }
  if (shots) await page.screenshot({ path: join(shots, `receive-proof-open-${label.toLowerCase()}.png`) });
  await context.close();
}
await browser.close();
server.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
