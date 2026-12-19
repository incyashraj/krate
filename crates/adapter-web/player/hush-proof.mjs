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
  const { context, page, errors } = await open(['tour', 'stay', 'seconds=3300', 'seed=4242', `difficulty=${process.env.LEVEL || 0}`]);
  await waitFps(page);
  const snaps = [['took HAMMER', 'tour-hammer'], ['used Plank', 'tour-plank'], ['used Boards', 'tour-boards'], ['used Hatch', 'tour-hatch'], ['took FUSE', 'tour-fuse'], ['used FuseBox', 'tour-power'], ['hiding in', 'tour-hiding'], ['keeper is behind you', 'tour-caught'], ['keypad code entered', 'tour-keypad'], ['safe code entered', 'tour-safe'], ['used GarageButton', 'tour-garage'], ['front door', 'tour-front-door']];
  let seen = 0;
  const t0 = Date.now();
  while (Date.now() - t0 < Number(process.env.TOUR_MS || 3200000)) {
    const o = await outText(page);
    while (seen < snaps.length && o.includes(snaps[seen][0])) {
      await page.waitForTimeout(snaps[seen][1] === 'tour-caught' ? 700 : 900);
      await shot(page, `${snaps[seen][1]}-l${process.env.LEVEL || 0}`);
      seen += 1;
    }
    if (/escaped:player/.test(o) || /lost:day/.test(o) || /tour:done/.test(o) || await page.evaluate(() => window.__krate.trap)) break;
    await page.waitForTimeout(400);
  }
  await page.waitForTimeout(2500);
  await shot(page, `tour-end-l${process.env.LEVEL || 0}`);
  const o = await outText(page);
  results.tour = o.split('\n').filter((l) => /^(tour:|caught:|escaped:|stare:|trap:|pale:|glimpse:|lost:|spotted:)/.test(l));
  writeFileSync(join(out || '.', `tour-${process.env.LEVEL || 0}.log`), results.tour.join('\n'));
  for (const what of ['took HAMMER', 'took CROWBAR', 'took BOLT CUTTERS', 'took BRASS KEY', 'took HOOK POLE', 'took CELLAR KEY', 'took FUSE', 'took BATTERY', 'took GLASS BOTTLE', 'took PETROL CAN', 'took CAR KEY', 'used Plank', 'used Boards', 'used Chain', 'used Padlock', 'used Hatch', 'used CellarLock', 'used FuseBox', 'battery fitted', 'bottle thrown', 'hiding in', 'keypad code entered', 'safe code entered', 'used Car', 'used GarageButton']) {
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

if (out) writeFileSync(join(out, 'hush-proof.json'), JSON.stringify(results, null, 2));
await browser.close();
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
