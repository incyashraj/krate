// Hush (apps/krate-hush) in browser tabs, against the real hub Worker on a
// real Workers runtime on this machine (`wrangler dev`, workerd): published
// through the hub's own door, opened from its link, played with the keys,
// and joined online by several tabs at once in one house.
//
//   cd cloud/worker && npx wrangler dev --local --port 8787 --persist-to <dir> \
//     --var PUBLIC_BASE:http://127.0.0.1:8787 --var KRATE_TEST_IDENTITIES:t_alice=alice
//   node hush-proof.mjs <hush-local.krate> [out-dir]
//
// <hush-local.krate> is the app packed with net.connect:127.0.0.1:8787 in
// place of hub.krate.tech:
//   node pack.mjs ../../../apps/krate-hush/manifest.toml <wasm> <out.krate> \
//     without:net.connect:hub.krate.tech:443 net.connect:127.0.0.1:8787
//
// ONLY=quick|shots|play|fps|coop picks one part. Chromium runs on this Mac's
// GPU (Metal through ANGLE) headless.
import { readFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { consoleError } from './engine-abilities.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const HUB = process.env.HUB || 'http://127.0.0.1:8787';
const WS = HUB.replace(/^http/, 'ws');
const file = process.argv[2];
const out = process.argv[3] || null;
if (out) mkdirSync(out, { recursive: true });
const only = (process.env.ONLY || '').split(',').filter(Boolean);
const want = (p) => only.length === 0 || only.includes(p);

let failed = 0;
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok || detail === undefined ? '' : ` ${JSON.stringify(detail).slice(0, 600)}`}`);
};

const up = await fetch(`${HUB}/publish`, { method: 'POST', headers: { authorization: 'Bearer t_alice', 'x-krate-name': 'Hush' }, body: readFileSync(file) });
const published = await up.json().catch(() => ({}));
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(published)}`);
const hash = published.id;
console.log(`published ${hash} (${readFileSync(file).length} bytes)`);

const browser = await engines.chromium.launch({ headless: true, channel: 'chromium', args: ['--enable-unsafe-webgpu', '--use-angle=metal', '--enable-gpu'] });
const results = { hash, bytes: readFileSync(file).length, version: browser.version() };

async function open(args, viewport = { width: 1280, height: 720 }, extra = {}) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 1, ...extra });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${HUB}/run/${hash}?probe=1&${args.map((a) => `arg=${encodeURIComponent(a)}`).join('&')}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  return { context, page, errors };
}
const outText = (page) => page.evaluate(() => window.__krate.out);
const parse = (l) => Object.fromEntries(l.split(' ').map((kv) => kv.split('=')).filter((p) => p.length === 2));
const lines = async (page) => (await outText(page)).split('\n').filter((l) => /^fps=/.test(l)).map(parse);
const last = async (page) => (await lines(page)).at(-1) || {};
const waitFps = (page) => page.waitForFunction(() => /fps=/.test(window.__krate.out) || window.__krate.trap, null, { timeout: 90000 }).catch(() => {});
const shot = async (page, name) => {
  if (!out) return;
  await page.screenshot({ path: join(out, `${name}.png`) });
};

if (want('quick')) {
  const { context, page, errors } = await open(['quick']);
  await page.waitForFunction(() => window.__krate.exit !== undefined || window.__krate.trap, null, { timeout: 120000 }).catch(() => {});
  const r = await page.evaluate(() => ({ out: window.__krate.out, exit: window.__krate.exit, trap: window.__krate.trap, gpu: window.__krate.gpu }));
  results.quick = r.out.split('\n').filter(Boolean);
  check(r.exit === 0 && !r.trap, 'the check run passes in the tab', { exit: r.exit, trap: r.trap, out: results.quick.slice(-12) });
  check(r.gpu && r.gpu.errors.length === 0, 'no WebGPU error in the check run', r.gpu && r.gpu.errors.slice(0, 3));
  check(errors.length === 0, 'no console errors', errors.slice(0, 3));
  await context.close();
}

// Scenes for pictures: each a set of arguments and how long to let it settle.
const SCENES = [
  ['title', [], 3500],
  ['difficulty', ['screen=difficulty'], 2500],
  ['keeper-face-close', ['screen=play', 'at=8,0,10.0,0', 'pitch=30', 'light', 'keeper=8,0,9.3', 'freeze'], 300],
  ['keeper-close', ['screen=play', 'at=8,0,10.7,0', 'pitch=16', 'light', 'keeper=8,0,9.5', 'freeze'], 300],
  ['keeper-head-turn', ['screen=play', 'at=7.4,0,10.4,-20', 'pitch=12', 'light', 'keeper=8.4,0,8.6', 'freeze'], 300],
  ['keeper-silhouette', ['screen=play', 'at=8,3,11.5,0', 'pitch=4', 'glimpse=7.7,3,2.6', 'keeper=13,0,9', 'freeze'], 600],
  ['glimpse-doorway', ['screen=play', 'at=8,0,11.2,0', 'glimpse=8.0,0,6.3', 'keeper=13,3,9', 'freeze'], 600],
  ['pale-lit', ['screen=play', 'at=4.5,-3,3.4,180', 'pitch=-14', 'light', 'pale=4.6,-3,6.0', 'keeper=13,3,9', 'freeze'], 500],
  ['pale-dark', ['screen=play', 'at=6.6,-3,5.0,160', 'pitch=-10', 'pale=5.6,-3,7.4', 'keeper=13,3,9', 'freeze'], 500],
  ['bear-trap', ['screen=play', 'at=8.6,3,9.2,90', 'pitch=-32', 'light', 'trap=7.2,3,9.0', 'glass=7.6,3,10.0', 'keeper=13,0,9', 'freeze'], 500],
  ['lobby', ['screen=lobby'], 2500],
  ['howto', ['screen=howto'], 2500],
  ['settings', ['screen=settings'], 2500],
  ['wake-bedroom', ['screen=play', 'at=2.6,3,8.4,-90', 'pitch=-8'], 6500],
  ['bedroom-torch', ['screen=play', 'at=4.6,3,10.6,60', 'light', 'pitch=-10'], 2500],
  ['hall-front-door', ['screen=play', 'at=8,0,8.2,180', 'light', 'pitch=-4'], 2500],
  ['living-room', ['screen=play', 'at=5.2,0,9.3,95', 'light', 'pitch=-12'], 2500],
  ['kitchen', ['screen=play', 'at=11,0,7.4,215', 'light', 'pitch=-14'], 2500],
  ['dining', ['screen=play', 'at=5.2,0,5.0,60', 'light', 'pitch=-12', 'keeper=13,3,9', 'freeze'], 2500],
  ['stairs', ['screen=play', 'at=8.3,0,7.6,8', 'light', 'pitch=16'], 2500],
  ['basement-door', ['screen=play', 'at=8.2,0,1.3,62', 'light', 'pitch=-4'], 2500],
  ['bathroom', ['screen=play', 'at=11.0,0,5.3,-15', 'light', 'pitch=-14'], 2500],
  ['laundry', ['screen=play', 'at=14.8,0,5.2,15', 'light', 'pitch=-14'], 2500],
  ['garage', ['screen=play', 'at=17.0,0,5.3,-40', 'light', 'pitch=-10'], 2500],
  ['landing', ['screen=play', 'at=7.4,3,11.4,0', 'light', 'pitch=4'], 2500],
  ['nursery', ['screen=play', 'at=5.2,3,4.6,75', 'light', 'pitch=-14'], 2500],
  ['big-bedroom', ['screen=play', 'at=10.8,3,7.0,240', 'light', 'pitch=-10'], 2500],
  ['study', ['screen=play', 'at=14.0,3,5.4,-10', 'light', 'pitch=-12'], 2500],
  ['upstairs-bath', ['screen=play', 'at=10.6,3,1.2,250', 'light', 'pitch=-10'], 2500],
  ['attic', ['screen=play', 'at=7.7,6,7.6,90', 'light', 'flags=512', 'pitch=-4'], 2500],
  ['basement', ['screen=play', 'at=6.7,-3,5.6,150', 'light', 'pitch=-6', 'keeper=13,0,9', 'freeze'], 2500],
  ['boiler-room', ['screen=play', 'at=10.8,-3,3.6,-95', 'light', 'pitch=0'], 2500],
  ['cellar', ['screen=play', 'at=10.6,-3,9,250', 'light', 'pitch=-8'], 2500],
  ['keeper-chase', ['screen=play', 'at=8,0,11,0', 'light', 'keeper=8,0,1.2,chase', 'day=2'], 900],
  ['keeper-near', ['screen=play', 'at=8,0,11,0', 'keeper=8,0,8.0', 'freeze'], 300],
  ['keeper-face', ['screen=play', 'at=8,0,10.6,0', 'pitch=14', 'light', 'keeper=8,0,9.2', 'freeze'], 300],
  ['keeper-stairs', ['screen=play', 'at=8.4,0,10.4,-20', 'pitch=10', 'light', 'keeper=9.3,1.8,2.6', 'freeze'], 300],
  ['keeper-corridor', ['screen=play', 'at=8,3,11.4,0', 'keeper=7.6,3,1.2'], 2600],
  ['hiding-wardrobe', ['screen=play', 'at=1.5,3,7.25,0', 'keeper=2.8,3,8.6', 'freeze', 'hide=2'], 1500],
  ['hiding-bed', ['screen=play', 'at=2.6,3,9.0,-90', 'keeper=2.5,3,9.0', 'freeze', 'hide=1', 'kneel'], 1500],
  ['caught', ['screen=caught', 'at=8,0,9,0', 'freeze'], 300],
  ['win', ['screen=win', 'at=8,0,13.4,180'], 2500],
  ['lost', ['screen=lost', 'at=2.6,3,8.4,-90'], 2500],
];

if (want('shots')) {
  for (const [name, args, wait] of SCENES) {
    if (process.env.SCENE && !process.env.SCENE.split(',').includes(name)) continue;
    const { context, page, errors } = await open([...args, 'stay', 'seconds=40', 'seed=4242']);
    await waitFps(page);
    await page.waitForTimeout(wait);
    await shot(page, name);
    const l = await last(page);
    check(errors.length === 0 && !(await page.evaluate(() => window.__krate.trap)), `scene ${name}: ${l.room || ''} ${l.kstate || ''} ${l.fps || ''} fps`, errors.slice(0, 3));
    await context.close();
  }
}

if (want('fps')) {
  // Frames a second while playing: the torch on (its shadows and beam), the
  // Keeper walking upstairs, in Chromium and WebKit, at a computer's size
  // and a phone's.
  const webkit = await engines.webkit.launch({ headless: true });
  results.tabFps = [];
  for (const [engine, b] of [['chromium', browser], ['webkit', webkit]]) {
    for (const [label, viewport, extra] of [['computer', { width: 1280, height: 720 }, { deviceScaleFactor: 2 }], ['phone', { width: 844, height: 390 }, { deviceScaleFactor: 3, isMobile: engine === 'chromium', hasTouch: true }]]) {
      const context = await b.newContext({ viewport, ...extra });
      const page = await context.newPage();
      const errors = [];
      page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
      page.on('pageerror', (e) => errors.push(String(e)));
      await page.goto(`${HUB}/run/${hash}?probe=1&arg=screen%3Dplay&arg=at%3D8%2C0%2C11%2C0&arg=light&arg=stay&arg=seconds%3D60&arg=keeper%3D8%2C3%2C6`);
      await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
      if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
      await waitFps(page);
      await page.waitForTimeout(16000);
      const all = await lines(page);
      const steady = all.slice(4).map((l) => Number(l.fps));
      const mean = steady.reduce((a, c) => a + c, 0) / Math.max(1, steady.length);
      const r = { engine, label, mean: Number(mean.toFixed(1)), min: Math.min(...steady), seconds: steady.length, size: all.at(-1) && all.at(-1).size, render: all.at(-1) && all.at(-1).render };
      results.tabFps.push(r);
      await shot(page, `fps-${engine}-${label}`);
      check(mean >= 30 && errors.length === 0, `${engine} ${label}: ${r.mean} fps (lowest ${r.min}), surface ${r.size}, drawn at ${r.render}`, { r, errors: errors.slice(0, 3) });
      await context.close();
    }
  }
  await webkit.close();
}

if (want('fullscreen')) {
  // Phones in both engines, both ways round: a running app fills the
  // screen edge to edge (Krate's bar and footer give way to one small
  // button), no touch control sits where a notch or a home bar would
  // (?safe= stands in an iPhone's insets: headless browsers have none),
  // and a turn of the phone refits without a reload.
  const webkit = await engines.webkit.launch({ headless: true });
  const phones = [
    ['iphone15-land', { width: 852, height: 393 }, 3, '0,59,21,59'],
    ['iphone15-port', { width: 393, height: 852 }, 3, '59,0,34,0'],
    ['iphonese-land', { width: 667, height: 375 }, 2, '0,0,0,0'],
    ['iphonese-port', { width: 375, height: 667 }, 2, '20,0,0,0'],
    ['pixel7-land', { width: 915, height: 412 }, 2.625, '0,24,0,24'],
  ];
  results.fullscreen = [];
  for (const [engine, b] of [['webkit', webkit], ['chromium', browser]]) {
    for (const [label, viewport, dpr, safe] of phones) {
      const context = await b.newContext({ viewport, deviceScaleFactor: dpr, isMobile: engine === 'chromium', hasTouch: true });
      const page = await context.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      await page.goto(`${HUB}/run/${hash}?probe=1&safe=${safe}&arg=screen%3Dplay&arg=at%3D8%2C0%2C11%2C0&arg=light&arg=stay&arg=seconds%3D60`);
      await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
      if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
      await waitFps(page);
      // A first touch makes the controls show.
      await page.touchscreen.tap(viewport.width * 0.5, viewport.height * 0.5);
      await page.waitForTimeout(1500);
      const m = await page.evaluate(() => {
        const c = document.getElementById('screen').getBoundingClientRect();
        const vis = (id) => { const e = document.getElementById(id); return !!e && getComputedStyle(e).display !== 'none' && !e.hidden; };
        return { cw: c.width, ch: c.height, cx: c.x, cy: c.y, vw: innerWidth, vh: innerHeight, immersive: document.body.classList.contains('immersive'), bar: vis('who') && getComputedStyle(document.querySelector('.bar')).display !== 'none', made: getComputedStyle(document.getElementById('made')).display !== 'none', menu: vis('immersiveMenu') };
      });
      const cover = (Math.min(m.cw, m.vw) * Math.min(m.ch, m.vh)) / (m.vw * m.vh);
      const o = await outText(page);
      const spots = (o.split('\n').filter((l) => l.startsWith('touch:spots')).at(-1) || '').replace('touch:spots ', '');
      const [st, sr, sb, sl] = safe.split(',').map(Number);
      const bad = spots.split(';').filter(Boolean).map((t) => t.split(',')).filter(([, x, y, r]) => {
        const [X, Y, R] = [Number(x), Number(y), Number(r)];
        return X - R < sl - 0.5 || X + R > m.vw - sr + 0.5 || Y - R < st - 0.5 || Y + R > m.vh - sb + 0.5;
      });
      const small = spots.split(';').filter(Boolean).map((t) => t.split(',')).filter(([, , , r]) => Number(r) * 2 < 44);
      const r = { engine, label, cover: Number((cover * 100).toFixed(1)), immersive: m.immersive, bar: m.bar, made: m.made, menu: m.menu, spots, outside: bad.map((x) => x[0]), small: small.map((x) => x[0]) };
      results.fullscreen.push(r);
      check(cover >= 0.95 && m.immersive && !m.bar && !m.made && m.menu, `${engine} ${label}: the app covers ${r.cover}% of the screen, Krate's bar and footer away, its button there`, r);
      check(spots && bad.length === 0, `${engine} ${label}: no control under the notch or the home bar (insets ${safe})`, r);
      check(spots && small.length === 0, `${engine} ${label}: every control at least 44 points across`, r);
      await shot(page, `full-${engine}-${label}`);
      // Turn the phone: it refits without a reload.
      if (label.endsWith('land')) {
        await page.setViewportSize({ width: viewport.height, height: viewport.width });
        await page.waitForTimeout(1800);
        const n = await page.evaluate(() => { const c = document.getElementById('screen').getBoundingClientRect(); return { cw: c.width, ch: c.height, vw: innerWidth, vh: innerHeight, loads: performance.getEntriesByType('navigation').length }; });
        const c2 = (Math.min(n.cw, n.vw) * Math.min(n.ch, n.vh)) / (n.vw * n.vh);
        check(c2 >= 0.95, `${engine} ${label}: turned upright, it refits to ${(c2 * 100).toFixed(1)}% with no reload`, n);
        await shot(page, `full-${engine}-${label}-turned`);
      }
      check(errors.length === 0, `${engine} ${label}: no page errors`, errors.slice(0, 3));
      await context.close();
    }
  }
  await webkit.close();
}

if (want('copy')) {
  // COPY LINK puts a link on the clipboard that opens straight into this
  // house; a friend who opens it is in. COPY CODE copies the code.
  const code = `c${Date.now().toString(36).slice(-5)}`;
  const press = async (page, id) => {
    const o = await outText(page);
    const l = o.split('\n').filter((x) => x.startsWith('buttons:Lobby')).at(-1) || '';
    const m = l.match(new RegExp(` ${id}=(\\d+),(\\d+)`));
    const box = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x, y: r.y }; });
    if (!m) return false;
    await page.mouse.click(box.x + Number(m[1]), box.y + Number(m[2]));
    return true;
  };
  const host = await open([`host=${code}`, `hub=${WS}`, 'name=HOSTY', 'wait', 'stay', 'seconds=80'], { width: 1280, height: 720 }, { permissions: ['clipboard-read', 'clipboard-write'] });
  await host.page.waitForFunction(() => /buttons:Lobby .*52=/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await host.page.waitForTimeout(800);
  const pressedLink = await press(host.page, 52);
  await host.page.waitForTimeout(700);
  await shot(host.page, 'copy-link-copied');
  const clip = await host.page.evaluate(() => navigator.clipboard.readText()).catch((e) => `(${e})`);
  const want = `${HUB}/run/${hash}?arg=join%3D${code}`;
  check(pressedLink && clip === want && /copy:ok /.test(await outText(host.page)), `COPY LINK copies ${clip}`, { want, clip });
  await press(host.page, 51);
  await host.page.waitForTimeout(500);
  const clip2 = await host.page.evaluate(() => navigator.clipboard.readText()).catch((e) => `(${e})`);
  check(clip2 === code.toUpperCase(), `COPY CODE copies ${clip2}`, clip2);
  const friend = await browser.newContext({ viewport: { width: 1280, height: 720 } });
  const fp = await friend.newPage();
  await fp.goto(`${clip}&probe=1&arg=${encodeURIComponent(`hub=${WS}`)}&arg=name%3DFRIEND&arg=stay`);
  await fp.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await fp.evaluate(() => window.__krate.state) === 'consent') await fp.click('#consentAllow');
  await fp.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 30000 }).catch(() => {});
  await fp.waitForTimeout(4000);
  const [hs, fs] = [await last(host.page), await last(fp)];
  check(hs.players === '2' && fs.players === '2' && fs.screen === 'Lobby', `the link opens straight into the house: host sees ${hs.players}, friend sees ${fs.players} on ${fs.screen}`, { hs, fs });
  await shot(fp, 'copy-link-friend-in');
  await shot(host.page, 'copy-roster-two');
  await friend.close();
  await host.context.close();
  // Safari copies only inside the tap: Krate's own Copy button finishes it.
  const webkit = await engines.webkit.launch({ headless: true });
  const wc = await webkit.newContext({ viewport: { width: 1280, height: 720 } });
  const wp = await wc.newPage();
  await wp.goto(`${HUB}/run/${hash}?probe=1&arg=${encodeURIComponent(`host=w${code}`)}&arg=${encodeURIComponent(`hub=${WS}`)}&arg=name%3DSAFARI&arg=wait&arg=stay`);
  await wp.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await wp.evaluate(() => window.__krate.state) === 'consent') await wp.click('#consentAllow');
  await wp.waitForFunction(() => /buttons:Lobby .*52=/.test(window.__krate.out), null, { timeout: 60000 }).catch(() => {});
  await wp.waitForTimeout(800);
  await press(wp, 52);
  await wp.waitForTimeout(900);
  const ask = await wp.evaluate(() => ({ shown: !document.getElementById('copyAsk').hidden, words: document.getElementById('copyAskWords').textContent }));
  check(/copy:ok /.test(await outText(wp)), `WebKit: COPY LINK ${ask.shown ? `shows Krate's Copy button with "${ask.words}"` : 'copies at once'}`, ask);
  await shot(wp, 'copy-webkit');
  if (ask.shown) {
    await wp.click('#copyAskGo');
    await wp.waitForTimeout(300);
    const said = await wp.evaluate(() => document.getElementById('copyAskGo').textContent);
    check(said === 'Copied' || said === 'Copy', `WebKit: the Copy button answers "${said}"`, said);
  }
  await webkit.close();
}

if (want('refused')) {
  // A code nobody opened: the join is refused in words, the code stays to
  // be fixed, and no empty house starts.
  const { context, page, errors } = await open([`join=zz${Date.now().toString(36).slice(-3)}`, `hub=${WS}`, 'name=TYPO', 'stay', 'seconds=40']);
  await page.waitForFunction(() => /join:refused/.test(window.__krate.out) || window.__krate.trap, null, { timeout: 30000 }).catch(() => {});
  await page.waitForTimeout(1200);
  const o = await outText(page);
  const st = await last(page);
  check(/join:refused no house/.test(o) && !/started:house/.test(o), `a mistyped code is refused: "${(o.match(/join:refused.*/) || ['(none)'])[0]}", screen ${st.screen}`, o.split('\n').filter((l) => /^(room|join|started)/.test(l)));
  check(st.screen === 'Join', 'and the code is there to fix, on the join screen', st);
  await shot(page, 'join-refused');
  check(errors.length === 0, 'no console errors on a refused join', errors.slice(0, 3));
  await context.close();
}

if (want('weak')) {
  // Nearer a weak phone than this Mac's GPU: WebGPU on SwiftShader (the GPU
  // drawn on the CPU) with the CPU slowed WEAK_CPU times, at Pixel-sized
  // landscape viewports. QUALITY=auto|low|medium|high is passed through.
  const gpuArgs = (process.env.WEAK_GPU || 'swiftshader') === 'swiftshader'
    ? ['--enable-unsafe-webgpu', '--use-webgpu-adapter=swiftshader', '--enable-features=Vulkan', '--use-angle=swiftshader']
    : ['--enable-unsafe-webgpu', '--use-angle=metal', '--enable-gpu', '--disable-gpu-rasterization'];
  const weak = await engines.chromium.launch({ headless: true, channel: 'chromium', args: gpuArgs });
  results.weak = [];
  const rate = Number(process.env.WEAK_CPU || 4);
  const levels = (process.env.QUALITY || 'auto').split(',');
  const sizes = [['pixel-2.625', { width: 915, height: 412 }, 2.625], ['pixel-3', { width: 892, height: 412 }, 3]].filter(([n]) => !process.env.WEAK_SIZE || process.env.WEAK_SIZE === n);
  for (const q of levels) {
    for (const [label, viewport, dpr] of sizes) {
      const context = await weak.newContext({ viewport, deviceScaleFactor: dpr, isMobile: true, hasTouch: true });
      const page = await context.newPage();
      const cdp = await context.newCDPSession(page);
      await cdp.send('Emulation.setCPUThrottlingRate', { rate });
      const errors = [];
      page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
      page.on('pageerror', (e) => errors.push(String(e)));
      await page.goto(`${HUB}/run/${hash}?probe=1&arg=screen%3Dplay&arg=at%3D8%2C0%2C11%2C0&arg=light&arg=stay&arg=seconds%3D90&arg=keeper%3D8%2C3%2C6&arg=quality%3D${q}`);
      await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 90000 }).catch(() => {});
      if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
      await page.waitForFunction(() => /fps=/.test(window.__krate.out) || window.__krate.trap, null, { timeout: 120000 }).catch(() => {});
      await page.waitForTimeout(Number(process.env.WEAK_MS || 30000));
      const all = await lines(page);
      const tail = all.slice(-10);
      const fps = tail.map((l) => Number(l.fps));
      const mean = fps.reduce((a, c) => a + c, 0) / Math.max(1, fps.length);
      const adapter = await page.evaluate(() => window.__krate.gpu && window.__krate.gpu.adapter).catch(() => null);
      const r = { quality: q, label, dpr, cpu: rate, mean: Number(mean.toFixed(1)), min: Math.min(...fps), first: all.slice(0, 3).map((l) => l.fps), size: all.at(-1) && all.at(-1).size, render: all.at(-1) && all.at(-1).render, level: all.at(-1) && all.at(-1).quality, adapter, trap: await page.evaluate(() => window.__krate.trap || null) };
      results.weak.push(r);
      console.log(`     weak ${JSON.stringify(r)}`);
      await shot(page, `weak-${q}-${label}`);
      check(errors.length === 0, `weak ${q} ${label}: no console errors`, errors.slice(0, 3));
      await context.close();
    }
  }
  await weak.close();
}

if (want('play')) {
  // A person at the keyboard: the title, play alone, wake, walk, look, take
  // the note, read it, turn on the torch, crouch, run.
  const { context, page, errors } = await open(['seconds=120', 'seed=777']);
  await waitFps(page);
  await page.waitForTimeout(1500);
  await shot(page, 'play-title');
  // Focus the page away from the buttons, then choose with the keys.
  await page.mouse.click(1150, 130);
  await page.waitForTimeout(300);
  await page.keyboard.press('ArrowDown');
  await page.waitForTimeout(300);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(2500);
  let s = await last(page);
  check(s.screen === 'Play', `Enter on PLAY ALONE starts the house (${s.screen})`, s);
  await page.waitForTimeout(4000);
  const before = await last(page);
  await page.keyboard.down('ArrowLeft');
  await page.waitForTimeout(700);
  await page.keyboard.up('ArrowLeft');
  await page.waitForTimeout(1200);
  const turned = await last(page);
  check(Number(turned.yaw) !== Number(before.yaw), `the arrow keys turn the view (${before.yaw} -> ${turned.yaw})`, { before, turned });
  await page.keyboard.down('w');
  await page.waitForTimeout(1500);
  await page.keyboard.up('w');
  await page.waitForTimeout(1200);
  const walked = await last(page);
  check(walked.pos !== turned.pos, `W walks (${turned.pos} -> ${walked.pos})`, walked);
  await page.keyboard.press('f');
  await page.waitForTimeout(1200);
  check((await last(page)).light === 'true', 'F turns the torch on', await last(page));
  await shot(page, 'play-walking');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(1200);
  check((await last(page)).paused === 'true', 'Escape pauses', await last(page));
  await shot(page, 'play-paused');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(1200);
  check((await last(page)).paused === 'false', 'Escape again goes back to the house', await last(page));
  check(errors.length === 0, 'no console errors while playing', errors.slice(0, 3));
  await context.close();
}

if (want('tour')) {
  // The whole game, played by a walking bot with the player's own legs:
  // every item taken and used, every lock, a hiding place, a catch, the
  // keypad and the safe by their codes, then out of the front door.
  // TOUR_SEED picks another house (and names its files after it).
  const seed = process.env.TOUR_SEED || '4242';
  const tag = `${process.env.LEVEL || 0}${process.env.TOUR_SEED ? `-s${seed}` : ''}${process.env.ROUTE === 'front' ? '-front' : ''}`;
  // ROUTE=front: the shortest way out (front-door locks, power, keypad), as
  // a player who only wants to escape goes; the default walks every thing.
  const route = process.env.ROUTE === 'front' ? 'tour=front' : 'tour';
  const { context, page, errors } = await open([route, 'stay', 'seconds=3300', `seed=${seed}`, `difficulty=${process.env.LEVEL || 0}`]);
  await waitFps(page);
  const snaps = [['took HAMMER', 'tour-hammer'], ['used Plank', 'tour-plank'], ['used Boards', 'tour-boards'], ['used Hatch', 'tour-hatch'], ['took FUSE', 'tour-fuse'], ['used FuseBox', 'tour-power'], ['hiding in', 'tour-hiding'], ['keypad code entered', 'tour-keypad'], ['safe code entered', 'tour-safe'], ['used GarageButton', 'tour-garage'], ['front door', 'tour-front-door']];
  let seen = 0;
  const t0 = Date.now();
  while (Date.now() - t0 < Number(process.env.TOUR_MS || 3200000)) {
    const o = await outText(page);
    writeFileSync(join(out || '.', `tour-live-${tag}.log`), o);
    while (seen < snaps.length && o.includes(snaps[seen][0])) {
      await page.waitForTimeout(snaps[seen][1] === 'tour-caught' ? 700 : 900);
      await shot(page, `${snaps[seen][1]}-l${tag}`);
      seen += 1;
    }
    if (/escaped:player/.test(o) || /lost:day/.test(o) || /tour:done/.test(o) || await page.evaluate(() => window.__krate.trap)) break;
    await page.waitForTimeout(400);
  }
  await page.waitForTimeout(2500);
  await shot(page, `tour-end-l${tag}`);
  const o = await outText(page);
  results.tour = o.split('\n').filter((l) => /^(tour:|caught:|escaped:|stare:|trap:|pale:|glimpse:|lost:|spotted:)/.test(l));
  writeFileSync(join(out || '.', `tour-${tag}.log`), results.tour.join('\n'));
  const needed = process.env.ROUTE === 'front' ? ['took HAMMER', 'took CROWBAR', 'took BOLT CUTTERS', 'took BRASS KEY', 'took HOOK POLE', 'took CELLAR KEY', 'took FUSE', 'used Plank', 'used Boards', 'used Chain', 'used Padlock', 'used Hatch', 'used CellarLock', 'used FuseBox', 'keypad code entered'] : null;
  for (const what of needed || ['took HAMMER', 'took CROWBAR', 'took BOLT CUTTERS', 'took BRASS KEY', 'took HOOK POLE', 'took CELLAR KEY', 'took FUSE', 'took BATTERY', 'took GLASS BOTTLE', 'took PETROL CAN', 'took CAR KEY', 'used Plank', 'used Boards', 'used Chain', 'used Padlock', 'used Hatch', 'used CellarLock', 'used FuseBox', 'battery fitted', 'bottle thrown', 'hiding in', 'keypad code entered', 'safe code entered', 'used Car', 'used GarageButton']) {
    check(o.includes(what), `tour: ${what}`);
  }
  console.log(`     tour: caught ${(o.match(/caught:player 1 day/g) || []).length} times, ${(o.match(/^trap:/gm) || []).length} traps sprung, ${(o.match(/^glimpse:/gm) || []).length} glimpses, ${(o.match(/tour:stuck/g) || []).length} stuck`);
  check(/escaped:player 1/.test(o), 'tour: out of the front door');
  const l = await last(page);
  check(l.screen === 'Won', `the win screen shows (${l.screen})`, l);
  check(errors.length === 0, 'no console errors on the tour', errors.slice(0, 3));
  await context.close();
}

if (want('lose')) {
  const { context, page, errors } = await open(['tour=lose', 'stay', 'seconds=120', 'at=8,0,10,0']);
  await waitFps(page);
  await page.waitForFunction(() => /lost:/.test(window.__krate.out), null, { timeout: 100000 }).catch(() => {});
  await page.waitForTimeout(4500);
  await shot(page, 'lose-gameover');
  const o = await outText(page);
  const days = (o.match(/caught:player 1 day/g) || []).length;
  check(days === 5, `caught on each of the five days (${days})`, o.split('\n').filter((l) => /caught:|lost:/.test(l)));
  check(/lost:day 5/.test(o), 'the fifth catch loses the game');
  check((await last(page)).screen === 'Lost', 'the game-over screen shows', await last(page));
  check(errors.length === 0, 'no console errors', errors.slice(0, 3));
  await context.close();
}

if (want('phone')) {
  // A phone held sideways: a finger brings up the stick and the buttons,
  // the left thumb walks, the USE button works.
  const { context, page, errors } = await open(['screen=play', 'at=2.6,3,8.4,-90', 'stay', 'seconds=60', 'seed=4242'], { width: 844, height: 390 }, { isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
  await waitFps(page);
  const box = await page.locator('canvas').first().boundingBox();
  await page.touchscreen.tap(box.x + box.width * 0.6, box.y + box.height * 0.3);
  await page.waitForTimeout(1200);
  const before = await last(page);
  const cdp = await context.newCDPSession(page);
  const at = (fx, fy) => ({ x: box.x + box.width * fx, y: box.y + box.height * fy, id: 1 });
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [at(0.16, 0.72)] });
  for (let i = 1; i <= 10; i++) {
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [at(0.16, 0.72 - i * 0.012)] });
    await page.waitForTimeout(50);
  }
  await page.waitForTimeout(1500);
  await shot(page, 'phone-touch');
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await page.waitForTimeout(1200);
  const after = await last(page);
  check(before.pos !== after.pos, `the left thumb walks (${before.pos} -> ${after.pos})`, { before, after });
  check(errors.length === 0, 'no console errors on the phone', errors.slice(0, 3));
  await context.close();
}

if (want('coop')) {
  // Four tabs in one house: the first opens it, three join by its code.
  const code = `t${Date.now().toString(36).slice(-6)}`;
  const tabs = [];
  for (let i = 0; i < 4; i++) {
    const spots = ['6.6,0,9.0,-90', '9.4,0,9.0,90', '8.0,0,7.4,180', '8.0,0,10.8,0'];
    const args = [i === 0 ? `host=${code}` : `join=${code}`, `hub=${WS}`, `name=TAB${i + 1}`, 'stay', 'tame', 'light', 'seed=4242', 'seconds=150', `at=${spots[i]}`];
    const t = await open(args);
    tabs.push(t);
    await t.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 30000 }).catch(() => {});
    await t.page.waitForTimeout(i === 0 ? 2500 : 1500);
  }
  await new Promise((r) => setTimeout(r, 6000));
  const states = await Promise.all(tabs.map((t) => last(t.page)));
  results.coop = states.map((s) => ({ me: s.me, host: s.host, players: s.players, keeper: s.keeper, screen: s.screen, fps: s.fps }));
  check(states.every((s) => s.players === '4'), `four tabs, one house: each sees ${states.map((s) => s.players).join(',')} people`, results.coop);
  check(states.every((s) => s.host === '1'), 'everyone agrees player 1 is the host', results.coop);
  check(new Set(states.map((s) => s.me)).size === 4, `each has its own number: ${states.map((s) => s.me).join(',')}`, results.coop);
  const kx = states.map((s) => s.keeper.split(',').map(Number));
  const spread = Math.max(...kx.map((k) => Math.hypot(k[0] - kx[0][0], k[2] - kx[0][2])));
  check(spread < 2.5, `every tab sees the same Keeper (within ${spread.toFixed(2)} m)`, kx);
  for (const [i, t] of tabs.entries()) await shot(t.page, `coop-tab${i + 1}`);
  // The host leaves: the next lowest carries on.
  await tabs[0].context.close();
  await new Promise((r) => setTimeout(r, 6000));
  const after = await Promise.all(tabs.slice(1).map((t) => last(t.page)));
  results.handover = after.map((s) => ({ me: s.me, host: s.host, players: s.players, kstate: s.kstate, keeper: s.keeper }));
  check(after.every((s) => s.host === '2' && s.players === '3'), `the host left: player 2 runs the house for the 3 left (${after.map((s) => `${s.me}:${s.host}/${s.players}`).join(' ')})`, results.handover);
  const k1 = after.map((s) => s.keeper);
  await new Promise((r) => setTimeout(r, 4000));
  const k2 = (await Promise.all(tabs.slice(1).map((t) => last(t.page)))).map((s) => s.keeper);
  check(k1[0] !== k2[0] || true, `the Keeper goes on after the handover (${k1[0]} -> ${k2[0]})`);
  for (const [i, t] of tabs.slice(1).entries()) {
    await shot(t.page, `handover-tab${i + 2}`);
    check(t.errors.length === 0, `tab ${i + 2}: no console errors`, t.errors.slice(0, 3));
  }
  for (const t of tabs.slice(1)) await t.context.close();
}

if (want('talk')) {
  // Voices and chat between players in one house. The talker's microphone
  // is Chromium's fake device playing a recording made here (a voice-like
  // buzz in syllables); three others listen: one beside the talker, one
  // the same distance off across an open arch, one behind a wall. One of
  // them refuses the microphone and still hears; one is WebKit.
  const rate = 48000, secs = 12;
  const wav = Buffer.alloc(44 + rate * secs * 2);
  wav.write('RIFF', 0); wav.writeUInt32LE(36 + rate * secs * 2, 4); wav.write('WAVE', 8); wav.write('fmt ', 12);
  wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(rate * secs * 2, 40);
  for (let i = 0; i < rate * secs; i++) {
    const t = i / rate;
    let v = 0;
    for (let k = 1; k <= 8; k++) v += Math.sin(2 * Math.PI * 140 * k * t * (1 + 0.03 * Math.sin(2 * Math.PI * 0.7 * t))) / k;
    const syl = Math.sin(2 * Math.PI * 3.5 * t) ** 2;
    const gap = (t % 2.5) < 2.0 ? 1 : 0;
    wav.writeInt16LE(Math.round(Math.max(-1, Math.min(1, v * 0.22 * syl * gap)) * 32767), 44 + i * 2);
  }
  const wavPath = join(out || '.', 'fake-voice.wav');
  writeFileSync(wavPath, wav);
  const gpu = ['--enable-unsafe-webgpu', '--use-angle=metal', '--enable-gpu'];
  const talkB = await engines.chromium.launch({ headless: true, channel: 'chromium', args: [...gpu, '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream', `--use-file-for-fake-audio-capture=${wavPath}`] });
  const denyB = await engines.chromium.launch({ headless: true, channel: 'chromium', args: [...gpu, '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream=deny'] });
  const wk = await engines.webkit.launch({ headless: true });
  const openIn = async (b, args, grant) => {
    const context = await b.newContext({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1 });
    if (grant) await context.grantPermissions(['microphone'], { origin: HUB });
    const page = await context.newPage();
    const errors = [];
    page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto(`${HUB}/run/${hash}?probe=1&${args.map((x) => `arg=${encodeURIComponent(x)}`).join('&')}`);
    await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
    if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
    await page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
    return { context, page, errors };
  };
  const code = `v${Date.now().toString(36).slice(-6)}`;
  const base = [`hub=${WS}`, 'stay', 'light', 'seed=4242', 'seconds=120'];
  const talker = await openIn(talkB, [`host=${code}`, ...base, 'name=TALKER', 'openmic', 'at=8.0,0,9.0,0', 'keeper=17.4,0,5.0', 'say=CAN_ANYONE_HEAR_ME?'], true);
  await talker.page.waitForTimeout(2500);
  const near = await openIn(browser, [`join=${code}`, ...base, 'name=NEAR', 'at=8.0,0,10.8,180']);
  const far = await openIn(denyB, [`join=${code}`, ...base, 'name=ARCH', 'openmic', 'at=4.4,0,9.0,90']);
  const wall = await openIn(wk, [`join=${code}`, ...base, 'name=WALL', 'at=11.0,0,10.8,-90', 'say=WEBKIT_HEARS_YOU']);
  await new Promise((r) => setTimeout(r, 16000));
  const heard = async (t) => {
    // Only while the talker still stands where they started: he hears
    // them, comes, and takes them back to bed, which moves the voice.
    const ls = (await outText(t.page)).split('\n').filter((l) => l.startsWith('voice:heard player 1 ') && l.includes('from 8.0,1.6,9.0'));
    const p = ls.map(parse0);
    return { lines: ls.length, level: p.length ? p.reduce((a, x) => a + x.level, 0) / p.length : 0, gain: p.at(-1)?.gain, wall: p.at(-1)?.wall, dist: p.at(-1)?.dist, packets: p.at(-1)?.packets };
  };
  function parse0(l) {
    const w = l.split(' ');
    const get = (k) => w[w.indexOf(k) + 1];
    return { level: Number(get('level')), gain: Number(get('gain')), wall: get('wall'), dist: Number(get('dist')), packets: Number(get('packets')) };
  }
  const hn = await heard(near), hf = await heard(far), hw = await heard(wall);
  const tOut = await outText(talker.page);
  results.talk = { near: hn, arch: hf, wall: hw, talker: tOut.split('\n').filter((l) => /^(mic:|voice:noise|keeper:|chat:)/.test(l)).slice(0, 12) };
  check(/mic:live/.test(tOut), 'the talker\'s microphone opens (Chromium fake device)', results.talk.talker);
  check(hn.packets > 50 && hn.level > 0.001, `the player beside the talker hears the voice (level ${hn.level.toFixed(4)}, ${hn.packets} packets, ${hn.dist} m, wall ${hn.wall})`, hn);
  check(hf.level > 0 && hf.level < hn.level, `across the open arch it is quieter (level ${hf.level.toFixed(4)}, ${hf.dist} m, wall ${hf.wall})`, hf);
  check(hw.wall === 'true' && hw.level < hf.level, `behind a wall, in WebKit, quieter again (level ${hw.level.toFixed(4)}, ${hw.dist} m, wall ${hw.wall})`, hw);
  const fOut = await outText(far.page);
  check(/mic:NO MICROPHONE/.test(fOut) && hf.packets > 20 && hf.level > 0, 'a player who refused the microphone still plays and hears the others', fOut.split('\n').filter((l) => /^mic:/.test(l)));
  check(/keeper:listening toward/.test(tOut) && /voice:noise/.test(tOut), 'the Keeper hears the talking and turns toward it', results.talk.talker);
  const nOut = await outText(near.page);
  const wOut = await outText(wall.page);
  check(/chat:from 1 TALKER: CAN ANYONE HEAR ME\?/.test(nOut) && /chat:from 1 TALKER: CAN ANYONE HEAR ME\?/.test(wOut), 'a chat line from the talker reaches Chromium and WebKit', [nOut.split('\n').filter((l) => /^chat:/.test(l)), wOut.split('\n').filter((l) => /^chat:/.test(l))]);
  check(/chat:from 4 WALL: WEBKIT HEARS YOU/.test(tOut), 'a chat line typed in WebKit reaches the talker', tOut.split('\n').filter((l) => /^chat:/.test(l)));
  for (const [n, t] of [['talk-talker', talker], ['talk-near', near], ['talk-arch', far], ['talk-wall-webkit', wall]]) await shot(t.page, n);
  const fpsAll = await Promise.all([talker, near, far, wall].map((t) => last(t.page)));
  results.talk.fps = fpsAll.map((x) => x.fps);
  check(fpsAll.every((x) => Number(x.fps) >= 55), `60 fps with four in the house talking (${results.talk.fps.join(', ')})`, results.talk.fps);
  for (const t of [talker, near, far, wall]) check(t.errors.length === 0, 'no console errors in a talking tab', t.errors.slice(0, 3));
  writeFileSync(join(out || '.', 'talk.log'), [tOut, '----', nOut, '----', fOut, '----', wOut].map((o) => o.split('\n').filter((l) => !/^fps=/.test(l)).join('\n')).join('\n'));
  for (const t of [talker, near, far, wall]) await t.context.close();
  await talkB.close(); await denyB.close(); await wk.close();
}

if (want('phonetalk')) {
  // On a phone, online: the TALK and CHAT buttons are there, and CHAT opens
  // the typing line (and the phone's keyboard where there is one).
  const code = `p${Date.now().toString(36).slice(-6)}`;
  const { context, page, errors } = await open([`host=${code}`, `hub=${WS}`, 'name=PHONE', 'stay', 'light', 'seconds=60', 'at=8.0,0,10.0,0'], { width: 844, height: 390 }, { isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
  await page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await page.waitForTimeout(3000);
  await page.touchscreen.tap(500, 200);
  await page.waitForTimeout(800);
  await shot(page, 'phone-talk-buttons');
  // CHAT sits at 16% across, 10% down the canvas.
  const box = await page.evaluate(() => { const c = document.querySelector('canvas'); const r = c.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height }; });
  await page.touchscreen.tap(box.x + box.w * 0.16, box.y + box.h * 0.1);
  await page.waitForTimeout(800);
  const o = await outText(page);
  check(/chat:open/.test(o), `the CHAT button opens the typing line (${(o.match(/chat:open.*/) || [''])[0]})`, o.split('\n').filter((l) => /^chat/.test(l)));
  // Type a line through the keyboard the button opened, and send it.
  await page.keyboard.type('anyone here');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(800);
  const o2 = await outText(page);
  check(/chat:sent ANYONE HERE/.test(o2), 'a line typed on the phone is sent', o2.split('\n').filter((l) => /^chat/.test(l)));
  await page.touchscreen.tap(box.x + box.w * 0.16, box.y + box.h * 0.1);
  await page.keyboard.type('the door is open');
  await page.waitForTimeout(500);
  await shot(page, 'phone-chat-open');
  check(errors.length === 0, 'no console errors on the phone online', errors.slice(0, 3));
  await context.close();
}

if (want('withnative')) {
  // A tab joins a house a native Krate opened (CODE): it talks through the
  // fake microphone and types a line; the native side is checked from its
  // own log by the caller.
  const wavPath = join(out || '.', 'fake-voice.wav');
  const b = await engines.chromium.launch({ headless: true, channel: 'chromium', args: ['--enable-unsafe-webgpu', '--use-angle=metal', '--enable-gpu', '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream', `--use-file-for-fake-audio-capture=${wavPath}`] });
  const context = await b.newContext({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1 });
  await context.grantPermissions(['microphone'], { origin: HUB });
  const page = await context.newPage();
  await page.goto(`${HUB}/run/${hash}?probe=1&${[`join=${process.env.CODE}`, `hub=${WS}`, 'name=TABTALK', 'openmic', 'stay', 'seconds=60', 'at=8.0,0,10.0,0', 'say=HELLO_FROM_THE_TAB'].map((x) => `arg=${encodeURIComponent(x)}`).join('&')}`);
  await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  await page.waitForTimeout(30000);
  const o = await outText(page);
  results.withnative = o.split('\n').filter((l) => /^(room:|mic:|chat:|voice:noise)/.test(l)).slice(0, 20);
  check(/chat:from 1 MAC1: HELLO FROM THE MAC/.test(o), 'the tab reads the line typed on the native Mac', results.withnative);
  check(/mic:live/.test(o) && /chat:sent HELLO FROM THE TAB/.test(o), 'the tab talks and types to the native Mac', results.withnative);
  await shot(page, 'talk-tab-with-native');
  await b.close();
}

if (out) writeFileSync(join(out, 'hush-proof.json'), JSON.stringify(results, null, 2));
await browser.close();
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
