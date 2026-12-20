// "Get Krate" from an app open in a tab (IC-1016), in real browsers: the
// hub Worker runs here in Node over the worker tests' stand-ins, the Player
// is the one in cloud/worker/player-dist (or PLAYER_DIST), and Chromium and
// WebKit open a shared link the way a person does.
//
//   node --experimental-wasm-modules get-krate-proof.mjs <shot-dir> <app.krate> [<centred-title-app.krate>]
//
// ONLY=bar|devices|mac|cube runs one part. REAL_RELEASE=1 builds the
// downloads from the real latest release on GitHub (otherwise stand-ins,
// with this Mac's own Krate Player.app as the Mac file). PROOF_APK=<url>
// switches the Android Player on. PLAYER_DIST=<dir> proves another build
// of the page (the "before" of a change).
//
// It checks, by what the page and the hub actually did:
//   - the bar's right button is Get Krate (Close is gone), and at 320-430
//     wide and on a desktop nothing in the bar overlaps, clips or scrolls,
//     measured in same-origin iframes at real phone sizes;
//   - each device's button goes where it should: a Mac to the Mac download
//     with this app, Windows and Linux to theirs, Android to the Player when
//     there is one (and never a computer's download), an iPhone to the Home
//     Screen steps until the App Store has Krate;
//   - on this Mac: the download the button starts is one zip; opened the
//     way the Mac opens it (ditto), it is Krate Player.app with its
//     signature and Apple's ticket intact, and the app beside it; the
//     Player inside opens that app (a headless frame, scratch home,
//     KRATE_PLAYER_NO_REGISTER=1, so nothing on this Mac changes);
//   - on a phone, the Krate button never covers the running app.
//
// PLAYER_KIT_APP is the Krate Player.app the Mac download is built on (the
// release ships it zipped the same way); default /Applications/Krate Player.app.
// PLAYWRIGHT_MODULE may point at a playwright-core already on the machine.
import http from 'node:http';
import { readFile, mkdtemp, writeFile, mkdir } from 'node:fs/promises';
import { readFileSync, existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';

const { chromium, webkit } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = process.env.PLAYER_DIST || join(repo, 'cloud', 'worker', 'player-dist');
const [shots, appPath, titleAppPath] = process.argv.slice(2);
if (!shots || !appPath) throw new Error('usage: get-krate-proof.mjs <shot-dir> <app.krate> [<centred-title-app.krate>]');
const ONLY = process.env.ONLY || '';
const port = 8941;
const base = `http://127.0.0.1:${port}`;
const V = '0.6.2';

let failed = 0;
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail)}`}`);
};

// ---- a release, as GitHub would answer it, made of files on this Mac
const work = await mkdtemp(join(tmpdir(), 'krate-get-proof-'));
const kitApp = process.env.PLAYER_KIT_APP || '/Applications/Krate Player.app';
const files = {};
if (existsSync(kitApp)) {
  // Zipped as release.yml zips it: `zip -qry ... "Krate Player.app"`.
  const parent = join(kitApp, '..');
  const zipPath = join(work, 'player.zip');
  execFileSync('zip', ['-qry', zipPath, 'Krate Player.app'], { cwd: parent });
  files[`krate-app-${V}-aarch64-apple-darwin.zip`] = new Uint8Array(readFileSync(zipPath));
  // The Intel Mac's file, made of the same Player: Playwright reports an
  // overridden Mac user agent as x86 ("Intel Mac OS X"), so the button
  // asks for this one; a real Chrome on Apple Silicon says arm.
  files[`krate-app-${V}-x86_64-apple-darwin.zip`] = files[`krate-app-${V}-aarch64-apple-darwin.zip`];
}
files[`krate-player-${V}-x86_64-pc-windows-msvc-setup.exe`] = new TextEncoder().encode('MZ stand-in for the Windows Player installer');
files[`krate-${V}-x86_64-unknown-linux-gnu.tar.gz`] = new TextEncoder().encode('stand-in for the Linux archive');
const sums = Object.entries(files).map(([n, b]) => `${createHash('sha256').update(b).digest('hex')}  ${n}`).join('\n') + '\n';
const DL = (n) => `https://github.com/incyashraj/krate/releases/download/v${V}/${n}`;
const release = { tag_name: `v${V}`, assets: [...Object.keys(files), 'SHA256SUMS'].map((name) => ({ name, browser_download_url: DL(name), size: 1 })) };
const realFetch = globalThis.fetch;
globalThis.caches = { default: { match: async () => undefined, put: async () => {} } };
// REAL_RELEASE=1: the hub reads the real latest release from GitHub, as
// it does in production, and builds the download from its real files.
if (!process.env.REAL_RELEASE) globalThis.fetch = async (input, init) => {
  const url = String((input && input.url) || input);
  if (url === 'https://api.github.com/repos/incyashraj/krate/releases/latest') return new Response(JSON.stringify(release));
  if (url.startsWith(DL(''))) {
    const n = url.slice(DL('').length);
    if (n === 'SHA256SUMS') return new Response(sums);
    return files[n] ? new Response(files[n]) : new Response('no', { status: 404 });
  }
  return realFetch(input, init);
};

// ---- the hub
const apk = process.env.PROOF_APK || '';
const env = orgEnv({
  PUBLIC_BASE: base,
  VISITOR_SALT: 'proof',
  ...(apk ? { ANDROID_PLAYER_APK_URL: apk } : {}),
  ASSETS: {
    async fetch(request) {
      const name = normalize(new URL(request.url).pathname).replace(/^\/+/, '');
      if (name.includes('..')) return new Response('no', { status: 404 });
      try { return new Response(await readFile(join(dist, name))); } catch { return new Response('not found', { status: 404 }); }
    },
  },
});
env.USAGE = { writeDataPoint() {} };
async function publish(path) {
  // Named as a person names it on the publish form (the hub names the
  // download after it), from the manifest's own name.
  const manifest = execFileSync('unzip', ['-p', path, 'manifest.toml']).toString();
  const name = (/^name\s*=\s*"([^"]*)"/m.exec(manifest) || [])[1] || '';
  const up = await call(env, 'alice', 'POST', '/publish', { bytes: new Uint8Array(readFileSync(path)), headers: { 'x-krate-name': name } });
  if (up.status !== 200) throw new Error(`publish ${path}: ${up.status} ${JSON.stringify(up.body)}`);
  return up.body.id;
}
const hash = await publish(appPath);
const titleHash = titleAppPath ? await publish(titleAppPath) : hash;
const appBytes = new Uint8Array(readFileSync(appPath));

// Same-origin frames, for measuring the page at phone sizes: the proof's
// own page, isolated like the Player so the frames load.
const FRAMES = [[320, 568], [360, 740], [375, 667], [390, 844], [414, 896], [430, 932], [1280, 800]];
const framesPage = (h) => `<!doctype html><meta charset=utf-8><body style="margin:0;padding:12px;background:#ddd;display:flex;flex-wrap:wrap;gap:12px;align-items:flex-start;font:12px system-ui">${FRAMES.map(([w, hh]) => `<figure style="margin:0"><figcaption>${w} x ${hh}</figcaption><iframe id="f${w}" src="/run/${h}" style="width:${w}px;height:${Math.min(hh, 640)}px;border:0;background:#fff"></iframe></figure>`).join('')}</body>`;

const server = http.createServer(async (req, res) => {
  const chunks = [];
  try { for await (const c of req) chunks.push(c); } catch { return; }
  if (req.url.startsWith('/proof-frames/')) {
    res.writeHead(200, { 'content-type': 'text/html', 'cross-origin-embedder-policy': 'require-corp', 'cross-origin-opener-policy': 'same-origin' });
    res.end(framesPage(req.url.slice('/proof-frames/'.length)));
    return;
  }
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) headers.set(k, Array.isArray(v) ? v.join(', ') : v);
  const request = new Request(base + req.url, { method: req.method, headers, body: req.method === 'GET' || req.method === 'HEAD' ? undefined : Buffer.concat(chunks) });
  const answer = await worker.fetch(request, env, { waitUntil() {} }).catch((e) => new Response(String(e && e.stack), { status: 500 }));
  const out = {};
  answer.headers.forEach((v, k) => { out[k] = v; });
  // The Player refuses to be framed (frame-ancestors 'none'); the proof's
  // own measuring page, and only it, may hold it in a frame.
  if (req.headers['sec-fetch-dest'] === 'iframe' && out['content-security-policy']) {
    out['content-security-policy'] = out['content-security-policy'].replace("frame-ancestors 'none'", "frame-ancestors 'self'");
  }
  res.writeHead(answer.status, out);
  res.end(Buffer.from(await answer.arrayBuffer()));
}).listen(port, '127.0.0.1');

const UA = {
  'Mac Safari': 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15',
  'Mac Chrome': 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  'Windows Edge': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0',
  'Linux Firefox': 'Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0',
  'Android Chrome': 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36',
  'iPhone Safari': 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1',
};

const chrome = await chromium.launch({ headless: true });
async function openApp(b, h, { viewport, ua, mobile, query = '', gpu = '' } = {}) {
  const context = await b.newContext({ viewport, userAgent: ua, isMobile: Boolean(mobile) && b === chrome, hasTouch: Boolean(mobile), acceptDownloads: true });
  // A graphics name as an Intel Mac's Chrome reports it (WEBGL_debug_renderer_info).
  if (gpu) await context.addInitScript((name) => {
    const real = WebGLRenderingContext.prototype.getParameter;
    WebGLRenderingContext.prototype.getParameter = function (p) { return p === 0x9246 ? name : real.call(this, p); };
  }, gpu);
  await context.route('https://krate.tech/**', (route) => route.fulfill({ status: 204, body: '' }));
  const page = await context.newPage();
  await page.goto(`${base}/run/${h}${query}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  await page.waitForFunction(() => window.__krate.state === 'app' && window.__krate.frames > 0, null, { timeout: 60000 }).catch(() => {});
  return { context, page };
}
const bar = (page) => page.evaluate(() => {
  const g = document.getElementById('getKrate');
  return { state: window.__krate.state, shown: !g.hidden && g.getBoundingClientRect().width > 0, href: g.getAttribute('href'), words: g.textContent, close: !!document.getElementById('closeApp'), report: window.__krate.getKrate || null };
});

// ---- 1. the bar at every width, measured in frames
if (!ONLY || ONLY === 'bar') {
  const context = await chrome.newContext({ viewport: { width: 1360, height: 1500 }, userAgent: UA['Mac Chrome'] });
  await context.route('https://krate.tech/**', (route) => route.fulfill({ status: 204, body: '' }));
  const page = await context.newPage();
  await page.goto(`${base}/proof-frames/${hash}`);
  for (const [w] of FRAMES) {
    const frame = (await (await page.$(`#f${w}`)).contentFrame());
    await frame.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 60000 })
      .catch(async (e) => { throw new Error(`frame ${w}: ${JSON.stringify(await frame.evaluate(() => ({ url: location.href, state: window.__krate && window.__krate.state, text: document.body.innerText.slice(0, 300) })))}`); });
    if (await frame.evaluate(() => window.__krate.state) === 'consent') await frame.click('#consentAllow');
    await frame.waitForFunction(() => window.__krate.state === 'app' && window.__krate.frames > 0 && !document.getElementById('getKrate').hidden, null, { timeout: 60000 }).catch(() => {});
    const m = await frame.evaluate(() => {
      const box = (el) => { const r = el.getBoundingClientRect(); return { l: r.left, r: r.right, t: r.top, b: r.bottom, w: r.width }; };
      const seen = (el) => el && !el.hidden && getComputedStyle(el).display !== 'none' && el.getBoundingClientRect().width > 0;
      const items = [...document.querySelectorAll('.bar .brand, .bar #who, .bar .acts > *')].filter(seen).map((el) => ({ id: el.id || el.className, ...box(el) }));
      const g = document.getElementById('getKrate');
      const name = document.getElementById('whoName');
      let overlap = null;
      for (let i = 0; i < items.length; i++) for (let j = i + 1; j < items.length; j++) {
        const a = items[i], b = items[j];
        if (a.l < b.r - 0.5 && b.l < a.r - 0.5) overlap = [a.id, b.id];
      }
      return {
        vw: innerWidth, items, overlap,
        inside: items.every((it) => it.l >= -0.5 && it.r <= innerWidth + 0.5),
        buttonWhole: g.scrollWidth <= g.clientWidth + 1 && g.getBoundingClientRect().height <= 40,
        nameFits: name.scrollWidth <= name.clientWidth + 1 || getComputedStyle(name).textOverflow === 'ellipsis',
        scroll: document.documentElement.scrollWidth,
        words: g.textContent, href: g.getAttribute('href'),
      };
    });
    check(m.words === 'Get Krate' && /\/get\/[0-9a-f]{64}\/mac$/.test(m.href), `[bar ${w}] the right button is Get Krate, for this Mac with this app`, m);
    check(!m.overlap && m.inside && m.buttonWhole && m.nameFits && m.scroll <= m.vw, `[bar ${w}] nothing in the bar overlaps, clips or scrolls sideways`, m);
  }
  await page.waitForTimeout(500);
  await page.screenshot({ path: join(shots, 'bar-widths.png'), fullPage: true });
  await context.close();
  // The desktop bar, full size, and the card after the press.
  const { context: dc, page: dp } = await openApp(chrome, hash, { viewport: { width: 1280, height: 800 }, ua: UA['Mac Chrome'] });
  await dp.screenshot({ path: join(shots, 'bar-desktop.png') });
  await dp.evaluate(() => { const g = document.getElementById('getKrate'); g.onclick && g.onclick(new Event('click')); });
  await dp.waitForTimeout(600);
  await dp.screenshot({ path: join(shots, 'got-mac-desktop.png') });
  const got = await dp.evaluate(() => ({ ...window.__krate.got, alt: document.getElementById('gotAlt').textContent, altHref: document.getElementById('gotAlt').getAttribute('href') }));
  check(got && /double-click/.test(got.how) && /click Open/.test(got.how), '[desktop] after the press, the card says what to do with the download', got);
  check(got.target === 'mac' && got.alt === 'Intel Mac? Get this one' && /\/mac-intel$/.test(got.altHref), '[desktop] a Mac gets the Apple Silicon file, and the card offers the Intel one', got);
  await dc.close();
  for (const [w, h] of [[320, 568], [390, 844]]) {
    const { context: pc, page: pp } = await openApp(chrome, hash, { viewport: { width: w, height: h }, ua: UA['Mac Chrome'] });
    await pp.evaluate(() => { const g = document.getElementById('getKrate'); g.onclick && g.onclick(new Event('click')); });
    await pp.waitForTimeout(600);
    const card = await pp.evaluate(() => { const r = document.getElementById('got').getBoundingClientRect(); return { l: r.left, r: r.right, t: r.top, b: r.bottom, vw: innerWidth, vh: innerHeight }; });
    check(card.l >= 0 && card.r <= card.vw && card.b <= card.vh && card.t >= 0, `[got ${w}] the card fits a ${w} wide window`, card);
    await pp.screenshot({ path: join(shots, `got-${w}.png`) });
    await pc.close();
  }
}

// ---- 2. where the button goes, per device
if (!ONLY || ONLY === 'devices') {
  const want = {
    // A Mac is Apple Silicon unless WebGL names an Intel Mac's graphics.
    'Mac Safari': /\/get\/[0-9a-f]{64}\/mac$/,
    'Mac Safari in WebKit': /\/get\/[0-9a-f]{64}\/mac$/,
    'Mac Chrome': /\/get\/[0-9a-f]{64}\/mac$/,
    'Intel Mac Chrome': /\/get\/[0-9a-f]{64}\/mac-intel$/,
    'Windows Edge': /\/get\/[0-9a-f]{64}\/(windows|windows-arm)$/,
    'Linux Firefox': /\/get\/[0-9a-f]{64}\/(linux|linux-arm)$/,
  };
  const wkSafari = await webkit.launch({ headless: true });
  const INTEL_GPU = 'ANGLE (Intel, Intel(R) Iris(TM) Plus Graphics OpenGL Engine, OpenGL 4.1)';
  for (const [label, ua] of [...Object.entries(UA), ['Mac Safari in WebKit', UA['Mac Safari']], ['Intel Mac Chrome', UA['Mac Chrome']]]) {
    const phone = /Android|iPhone/.test(label);
    const engine = label.endsWith('in WebKit') ? wkSafari : chrome;
    const { context, page } = await openApp(engine, hash, { viewport: phone ? { width: 390, height: 844 } : { width: 1280, height: 800 }, ua, mobile: phone, gpu: label.startsWith('Intel Mac') ? INTEL_GPU : '' });
    // A phone runs the app full screen: its bar is behind the Krate button.
    if (phone) { await page.click('#immersiveMenu').catch(() => {}); await page.waitForTimeout(400); }
    const b = await bar(page);
    let hub = null;
    if (b.shown && b.href.startsWith('/get/')) {
      const r = await realFetch(`${base}${b.href}`, { redirect: 'manual' });
      const got = new Uint8Array(await r.arrayBuffer());
      hub = { status: r.status, location: r.headers.get('location'), file: r.headers.get('content-disposition'), type: r.headers.get('content-type'), bytes: got.byteLength };
      // Kept for a look by hand: <shots>/downloads/<device>-<file>.
      const named = /filename="([^"]+)"/.exec(hub.file || '');
      if (named) {
        await mkdir(join(shots, 'downloads'), { recursive: true });
        await writeFile(join(shots, 'downloads', `${label.replace(/\W+/g, '-')}-${named[1]}`), got);
      }
    }
    console.log(`     ${label}: button "${b.words}" -> ${b.shown ? b.href : '(hidden)'}${hub ? ` -> ${hub.status} ${hub.location || hub.file}` : ''}`);
    check(!b.close, `[${label}] there is no Close button in the bar`, b);
    if (want[label]) {
      check(b.shown && b.words === 'Get Krate' && want[label].test(b.href) && hub && hub.status === 200 && /attachment; filename=".* - Krate\.(zip)"|-Krate\.sh"/.test(hub.file || ''),
        `[${label}] Get Krate downloads Krate for this computer with the app inside`, { b, hub });
    } else if (label === 'Android Chrome') {
      if (apk) check(b.shown && b.href === `/get/${hash}/android` && hub && hub.status === 302 && hub.location === apk, '[Android] Get Krate is the Player APK', { b, hub });
      else check(!b.shown, '[Android] with no APK and no Play page yet, there is no button that leads nowhere', b);
    } else if (label === 'iPhone Safari') {
      check(b.shown && b.words === 'Keep it' && b.href === '#', '[iPhone] until the App Store has Krate, the button keeps the app on the Home Screen', b);
      if (b.shown) {
        await page.screenshot({ path: join(shots, 'iphone-bar.png') });
        await page.click('#getKrate');
        await page.waitForTimeout(500);
        const keep = await page.evaluate(() => ({ shown: !document.getElementById('keep').hidden, how: document.getElementById('keepHow').innerText }));
        check(keep.shown && /Add to Home Screen/.test(keep.how), '[iPhone] Keep it shows the Home Screen steps', keep);
        await page.screenshot({ path: join(shots, 'iphone-keep-it.png') });
      }
    }
    if (label === 'Android Chrome' && apk && b.shown) {
      await page.screenshot({ path: join(shots, 'android-bar.png') });
      await page.evaluate(() => { const g = document.getElementById('getKrate'); g.onclick && g.onclick(new Event('click')); });
      await page.waitForTimeout(500);
      const act = await page.evaluate(() => ({ href: document.getElementById('gotAct').getAttribute('href'), words: document.getElementById('gotAct').textContent }));
      check(act.href === `intent://127.0.0.1:${port}/run/${hash}#Intent;scheme=http;package=tech.krate.player;end`, '[Android] once installed, Open in Krate hands this link to the Player by name', act);
      await page.screenshot({ path: join(shots, 'android-got.png') });
    }
    await context.close();
  }
  await wkSafari.close();
}

// ---- 3. this Mac: the download, opened, lands in the app
if ((!ONLY || ONLY === 'mac') && process.platform === 'darwin') {
  // The browser's own user agent, so it says this Mac's chip (an
  // overridden one reads as Intel).
  const { context, page } = await openApp(chrome, hash, { viewport: { width: 1280, height: 800 } });
  const target = await page.evaluate(() => window.__krate.getKrate && window.__krate.getKrate.target);
  console.log(`     this Mac's button asks for: ${target}`);
  // The first download of a release copies its Player into the hub's
  // store (checked against SHA256SUMS), which takes a while.
  const [dl] = await Promise.all([page.waitForEvent('download', { timeout: 300000 }), page.click('#getKrate', { noWaitAfter: true })]);
  const zip = join(work, dl.suggestedFilename());
  await dl.saveAs(zip);
  await context.close();
  check(/ - Krate\.zip$/.test(zip), `[this Mac] the button downloads one file: ${dl.suggestedFilename()}`, zip);
  // Opened the way a Mac opens a zip (Archive Utility is ditto).
  const out = join(work, 'opened');
  execFileSync('ditto', ['-x', '-k', zip, out]);
  const listing = execFileSync('ls', ['-1', out]).toString().trim().split('\n');
  const krate = listing.find((n) => n.endsWith('.krate'));
  console.log(`     opened: ${listing.join(' | ')}`);
  check(listing.includes('Krate Player.app') && krate && listing.includes('Read me first.txt'), '[this Mac] opened, it is Krate Player.app with the app and a read-me beside it', listing);
  check(krate && Buffer.compare(readFileSync(join(out, krate)), Buffer.from(appBytes)) === 0, '[this Mac] the app inside is the exact app from the link', krate);
  const player = join(out, 'Krate Player.app');
  let sealed = '';
  try { execFileSync('codesign', ['--verify', '--deep', '--strict', player], { stdio: 'pipe' }); sealed = 'valid'; } catch (e) { sealed = String(e.stderr || e); }
  check(sealed === 'valid', '[this Mac] Krate Player.app inside still carries its signature, untouched', sealed);
  const stapled = (() => { try { execFileSync('xcrun', ['stapler', 'validate', '-q', player]); return true; } catch { return false; } })();
  check(stapled, '[this Mac] Apple\'s notarization ticket is still stapled to it', { stapled });
  // The Player inside, in a scratch home, opens the app: one frame, no window.
  const home = await mkdtemp(join(tmpdir(), 'krate-scratch-home-'));
  const shot = join(shots, 'mac-download-opens-app.png');
  const ran = execFileSync(join(player, 'Contents/MacOS/krate-cli'), ['run', join(out, krate), '--for-screenshot', '--shoot', shot], {
    env: { ...process.env, HOME: home, KRATE_PLAYER_NO_REGISTER: '1' }, stdio: 'pipe', timeout: 120000,
  }).toString();
  check(existsSync(shot), '[this Mac] the Player in the download opens the app in it (frame saved)', ran.slice(-400));
  await writeFile(join(shots, 'mac-download-listing.txt'), `${dl.suggestedFilename()}\n${listing.join('\n')}\ncodesign: ${sealed}\nstapled: ${stapled}\n`);
}

// ---- 4. on a phone, the Krate button never covers the app
if (!ONLY || ONLY === 'cube') {
  const wk = await webkit.launch({ headless: true });
  for (const [label, safe, viewport] of [
    ['safari-or-chat-browser 390x844', '0,0,0,0', { width: 390, height: 844 }],
    ['home-screen 390x844', '59,0,34,0', { width: 390, height: 844 }],
    ['sideways 844x390', '0,59,21,59', { width: 844, height: 390 }],
    ['small 320x568', '20,0,0,0', { width: 320, height: 568 }],
  ].filter(([l]) => !process.env.CUBE_ONLY || l.includes(process.env.CUBE_ONLY))) {
    const { context, page } = await openApp(wk, titleHash, { viewport, ua: UA['iPhone Safari'], mobile: true, query: `?probe=1&safe=${safe}&keep_after=120000` });
    await page.waitForTimeout(2500);
    const m = await page.evaluate(() => {
      const c = document.getElementById('screen').getBoundingClientRect();
      const b = document.getElementById('immersiveMenu').getBoundingClientRect();
      // The app's own part of its window: inside what it was told the
      // notch and the home bar cover. A strip is not in the window at all.
      const s = (window.__krate.cube && window.__krate.cube.safe) || { top: 0, right: 0, bottom: 0, left: 0 };
      const a = { left: c.left + s.left, top: c.top + s.top, right: c.right - s.right, bottom: c.bottom - s.bottom };
      const meets = b.left < a.right && a.left < b.right && b.top < a.bottom && a.top < b.bottom;
      return { immersive: document.body.classList.contains('immersive'), canvas: [c.left, c.top, c.right, c.bottom], appArea: [a.left, a.top, a.right, a.bottom], button: [b.left, b.top, b.right, b.bottom], meets, cover: (c.width * c.height) / (innerWidth * innerHeight), room: window.__krate.cube || null };
    });
    console.log(`     cube ${label}: button ${m.button.map(Math.round)} app ${m.canvas.map(Math.round)} cover ${(m.cover * 100).toFixed(1)}% ${m.room ? JSON.stringify(m.room) : ''}`);
    check(m.immersive && !m.meets, `[phone ${label}] the Krate button is clear of the app (its window, inside its insets)`, m);
    check(m.cover >= 0.95, `[phone ${label}] the app still has ${(m.cover * 100).toFixed(1)}% of the screen`, m);
    await page.screenshot({ path: join(shots, `cube-${label.replace(/[^a-z0-9]+/gi, '-')}.png`) });
    // Pressed, the bar comes over the app and the button moves into it.
    await page.click('#immersiveMenu');
    await page.waitForTimeout(400);
    const p = await page.evaluate(() => {
      const r = (el) => { const x = el.getBoundingClientRect(); return [x.left, x.top, x.right, x.bottom]; };
      const bar = r(document.querySelector('.bar')), b = r(document.getElementById('immersiveMenu'));
      const k = r(document.getElementById('getKrate'));
      return { bar, button: b, getKrate: k, inBar: b[0] >= bar[0] && b[2] <= bar[2] && b[1] >= bar[1] && b[3] <= bar[3], clearOfGet: b[2] <= k[0] || b[0] >= k[2] };
    });
    check(p.inBar && p.clearOfGet, `[phone ${label}] with the bar out, the Krate button sits in the bar, clear of Get Krate`, p);
    await page.screenshot({ path: join(shots, `cube-${label.replace(/[^a-z0-9]+/gi, '-')}-bar-out.png`) });
    await context.close();
  }
  await wk.close();
}

await chrome.close();
server.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
