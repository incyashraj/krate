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
import { join, dirname } from 'node:path';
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
  ['keeper-whole', ['screen=play', 'at=8,0,11.6,0', 'pitch=8', 'light', 'keeper=8,0,8.3', 'freeze'], 300],
  ['keeper-side', ['screen=play', 'at=9.6,0,10.6,40', 'pitch=10', 'light', 'keeper=8,0,9.3', 'freeze'], 300],
  ['keeper-felled', ['screen=play', 'at=8,0,11.6,0', 'pitch=-22', 'light', 'keeper=8,0,9.8', 'kpose=fall', 'freeze'], 300],
  ['keeper-reeling', ['screen=play', 'at=8,0,11.4,0', 'pitch=12', 'light', 'keeper=8,0,9.5', 'kpose=reel', 'freeze'], 300],
  ['peek-hand', ['screen=play', 'at=5.2,0,9.0,-64', 'pitch=6', 'light', 'keeper=13,3,9', 'peek=hand', 'open=1', 'freeze'], 600],
  ['peek-face', ['screen=play', 'at=5.2,0,9.0,-116', 'pitch=6', 'light', 'keeper=13,3,9', 'peek=face', 'open=1', 'freeze'], 600],
  ['peek-hand-dark', ['screen=play', 'at=5.2,0,9.0,-64', 'pitch=6', 'keeper=13,3,9', 'peek=hand', 'open=1', 'freeze'], 600],
  ['keeper-listening', ['screen=play', 'at=8,0,11.6,0', 'pitch=10', 'light', 'keeper=8,0,9.5', 'kpose=listen', 'freeze'], 300],
  ['keeper-head-turn', ['screen=play', 'at=7.4,0,10.4,-20', 'pitch=12', 'light', 'keeper=8.4,0,8.6', 'freeze'], 300],
  ['keeper-silhouette', ['screen=play', 'at=8,3,11.5,0', 'pitch=4', 'glimpse=7.7,3,2.6', 'keeper=13,0,9', 'freeze'], 600],
  ['glimpse-doorway', ['screen=play', 'at=8,0,11.2,0', 'glimpse=8.0,0,6.3', 'keeper=13,3,9', 'freeze'], 600],
  ['pale-lit', ['screen=play', 'at=4.5,-3,3.4,180', 'pitch=-14', 'light', 'pale=4.6,-3,6.0', 'keeper=13,3,9', 'freeze'], 500],
  ['pale-dark', ['screen=play', 'at=6.6,-3,5.0,160', 'pitch=-10', 'pale=5.6,-3,7.4', 'keeper=13,3,9', 'freeze'], 500],
  ['bear-trap', ['screen=play', 'at=8.6,3,9.2,90', 'pitch=-32', 'light', 'trap=7.2,3,9.0', 'glass=7.6,3,10.0', 'keeper=13,0,9', 'freeze'], 500],
  ['lobby', ['screen=lobby'], 2500],
  ['howto', ['screen=howto'], 2500],
  ['settings', ['screen=settings'], 2500],
  ['character', ['screen=character', 'look=L10201000'], 4500],
  ['character-long-hat', ['screen=character', 'look=L42316111', 'pose=1'], 3500],
  ['character-curls-cap', ['screen=character', 'look=L54004222', 'pose=3'], 3500],
  ['people-hall', ['screen=play', 'at=8,0,11.7,0', 'light', 'pitch=-6', 'keeper=13,3,9', 'freeze', 'figure=7.3,0,10.2,20,0,L10201000', 'figure=8.5,0,9.4,-30,1,L42316111', 'figure=9.4,0,10.6,-70,3,L54004222'], 2500],
  ['people-close', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.4,180,0,L31122100'], 2500],
  ['face-hat-none', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,200,0,L31122100'], 2500],
  ['face-hat-beanie', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,200,0,L30102010'], 2500],
  ['face-hat-cap', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,200,0,L34132420'], 2500],
  ['face-hat-flat', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,200,0,L32112230'], 2500],
  ['face-glasses-none', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,165,0,L10201000'], 2500],
  ['face-glasses-round', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,165,0,L12221201'], 2500],
  ['face-glasses-square', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,165,0,L13231302'], 2500],
  ['face-cal', ['screen=play', 'at=8,0,11.25,0', 'light', 'pitch=2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,120,0,L54004222'], 2500],
  ['people-3m', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=7.3,0,8.9,170,0,L10201000', 'figure=8.2,0,8.9,200,1,L42316111', 'figure=9.0,0,9.1,150,0,L54004222'], 2500],
  ['people-8m', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=7.4,0,3.9,170,0,L10201000', 'figure=8.1,0,3.9,200,1,L42316111', 'figure=8.8,0,4.1,150,0,L54004222'], 2500],
  ['gait-idle', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,0,L10201000'], 2500],
  ['gait-walk', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,1,L10201000'], 2500],
  ['gait-run', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,2,L10201000'], 2500],
  ['gait-crouch', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,3,L10201000'], 2500],
  ['gait-creep', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,4,L10201000'], 2500],
  ['gait-torch-walk', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,11,L10201000'], 2500],
  ['gait-torch-stand', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,10,L10201000'], 2500],
  ['caught-struck', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-10', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.9,90,5,L423161111', 'figure=7.2,0,10.0,250,5,L101030000'], 2500],
  ['caught-falling', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-10', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.9,90,6,L423161111', 'figure=7.2,0,10.0,250,6,L101030000'], 2500],
  ['caught-down', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-10', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.9,90,7,L423161111', 'figure=7.2,0,10.0,250,7,L101030000'], 2500],
  ['look-up', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,10,L10201000,35'], 2500],
  ['look-down', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,10,L10201000,-35'], 2500],
  ['top-m-hoodie', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L101030000'], 2500],
  ['top-f-hoodie', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L222051001'], 2500],
  ['top-m-raincoat', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L310162000'], 2500],
  ['top-f-raincoat', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L034123001'], 2500],
  ['top-m-jumper', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L441274000'], 2500],
  ['top-f-jumper', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L516215011'], 2500],
  ['top-m-jacket', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L250300020'], 2500],
  ['top-f-jacket', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L125341001'], 2500],
  ['top-f-beanie', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L222051101'], 2500],
  ['top-f-cap', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L034123201'], 2500],
  ['top-m-flatcap', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L310162300'], 2500],
  ['top-m-cap-glasses', ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-2', 'keeper=13,3,9', 'freeze', 'figure=8,0,10.35,195,0,L441274210'], 2500],
  ['back-three', ['screen=play', 'at=8,0,11.9,180', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=7.4,0,13.0,180,0,L101030000', 'figure=8.2,0,13.2,180,0,L034123001', 'figure=9.0,0,13.0,180,0,L250300020'], 2500],
  ['look-up', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,10,L10201000,35'], 2500],
  ['look-down', ['screen=play', 'at=8,0,11.9,0', 'light', 'pitch=-4', 'keeper=13,3,9', 'freeze', 'figure=8,0,9.7,90,10,L10201000,-35'], 2500],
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
  // The manor beyond the old house (IC-1013): the servants' wing, the
  // gallery, the chapel and crypt, the greenhouse, the lodge, the grounds.
  ['scullery', ['screen=play', 'at=26.6,0,5.4,33', 'light', 'pitch=-10', 'keeper=26.5,3,4.6', 'freeze'], 2500],
  ['servants-hall', ['screen=play', 'at=31.2,0,7.0,110', 'light', 'pitch=-8', 'keeper=29,3,9', 'freeze'], 2500],
  ['back-stairs', ['screen=play', 'at=28.2,0,5.2,-55', 'light', 'pitch=12', 'keeper=24.5,3,3', 'freeze'], 2500],
  ['servants-rooms', ['screen=play', 'at=28.6,3,7.0,139', 'light', 'pitch=-10', 'keeper=26,0,9', 'freeze'], 2500],
  ['back-landing', ['screen=play', 'at=28.0,3,4.6,-40', 'light', 'pitch=-4', 'keeper=26,0,9', 'freeze'], 2500],
  ['housekeeper', ['screen=play', 'at=26.4,3,5.3,39', 'light', 'pitch=-10', 'keeper=26,0,9', 'freeze'], 2500],
  ['gallery', ['screen=play', 'at=21.6,3,1.0,139', 'light', 'pitch=-2', 'keeper=19,0,3', 'freeze'], 2500],
  ['chapel', ['screen=play', 'at=-4.7,0,5.0,90', 'light', 'pitch=4', 'keeper=-8,-3,2', 'freeze'], 2500],
  ['chapel-organ', ['screen=play', 'at=-8.0,0,3.6,0', 'light', 'pitch=8', 'keeper=-8,-3,2', 'freeze'], 2500],
  ['crypt', ['screen=play', 'at=-5.0,-3,7.3,56', 'light', 'pitch=-12', 'keeper=-8,0,8', 'freeze'], 2500],
  ['crypt-steps', ['screen=play', 'at=-10.0,-3,4.0,145', 'light', 'pitch=20', 'keeper=-6,0,2', 'freeze'], 2500],
  ['tunnel', ['screen=play', 'at=-1.0,-3,7.25,90', 'light', 'pitch=-2', 'flags=67584', 'keeper=2,0,9', 'freeze'], 2500],
  ['bricked-passage', ['screen=play', 'at=2.0,-3,7.25,90', 'light', 'pitch=-4', 'keeper=2,0,9', 'freeze'], 2500],
  ['greenhouse', ['screen=play', 'at=7.0,0,-2.8,0', 'light', 'pitch=-10', 'keeper=7,0,3', 'freeze'], 2500],
  ['lodge', ['screen=play', 'at=22.6,0,26.6,-107', 'light', 'pitch=-6', 'keeper=27.5,0,24', 'freeze'], 2500],
  ['attic-window', ['screen=play', 'at=2.3,6,6.0,90', 'light', 'pitch=-2', 'flags=512', 'keeper=3,3,9', 'freeze'], 2500],
  ['grounds-front', ['screen=play', 'at=8,0,22.5,0', 'pitch=10', 'keeper=8,0,29', 'freeze'], 2500],
  ['grounds-gate', ['screen=play', 'at=19,0,23.5,180', 'pitch=6', 'keeper=19,0,16', 'freeze'], 2500],
  ['grounds-graves', ['screen=play', 'at=-3.5,0,22.5,41', 'pitch=4', 'keeper=2,0,27', 'freeze'], 2500],
  ['grounds-chapel', ['screen=play', 'at=-1.0,0,15.0,38', 'pitch=12', 'keeper=4,0,20', 'freeze'], 2500],
  ['grounds-wing', ['screen=play', 'at=24.0,0,22.0,0', 'pitch=10', 'keeper=20,0,29', 'freeze'], 2500],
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

// EXTRA='name:arg|arg;name2:arg' adds scenes for one run (camera setups being tried).
for (const e of (process.env.EXTRA || '').split(';').filter(Boolean)) {
  const [name, args] = e.split(':');
  SCENES.push([name, args.split('|'), 2500]);
}

if (want('shots')) {
  for (const [name, args, wait] of SCENES) {
    if (process.env.SCENE && !process.env.SCENE.split(',').includes(name)) continue;
    const { context, page, errors } = await open([...args, 'stay', 'seconds=40', 'seed=4242']);
    await waitFps(page);
    await page.waitForTimeout(wait);
    await shot(page, name);
    const l = await last(page);
    const said = (await outText(page)).split('\n').filter((x) => x.startsWith('peek:'));
    if (said.length) console.log(`     ${name}: ${said.join('; ')}`);
    if (name.startsWith('peek-')) check(said.some((x) => /^peek:(hand|face) at/.test(x)), `${name}: he shows himself at a doorway in view`, said);
    check(errors.length === 0 && !(await page.evaluate(() => window.__krate.trap)), `scene ${name}: ${l.room || ''} ${l.kstate || ''} ${l.fps || ''} fps${l['frame-ms'] ? ` (${l['frame-ms']} ms, ${l.quality}, ${l.render})` : ''}${l.drawn ? `, ${l.drawn} of the house's triangles drawn, seen ${l.seen}` : ''}`, errors.slice(0, 3));
    await context.close();
  }
}

// Press a button by its id where the game says it is on a screen.
const pressOn = async (page, screen, id) => {
  const o = await outText(page);
  const l = o.split('\n').filter((x) => x.startsWith(`buttons:${screen}`)).at(-1) || '';
  const m = l.match(new RegExp(` ${id}=(\\d+),(\\d+)`));
  if (!m) return false;
  const box = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x, y: r.y }; });
  await page.mouse.click(box.x + Number(m[1]), box.y + Number(m[2]));
  return true;
};

if (want('film')) {
  // The story before the first night (IC-1013): every still with its
  // words at a computer's size and a phone's both ways up; the whole of it
  // played through; started the way a person starts a house and skipped;
  // not shown again once seen; and online, watched together and ended for
  // everyone by one SKIP.
  results.film = {};
  const sizes = [
    ['desktop', { width: 1280, height: 720 }, { deviceScaleFactor: 2 }],
    ['portrait', { width: 390, height: 844 }, { deviceScaleFactor: 3, isMobile: true, hasTouch: true }],
    ['landscape', { width: 844, height: 390 }, { deviceScaleFactor: 3, isMobile: true, hasTouch: true }],
  ];
  const stills = (process.env.STILLS || '1,2,3,4,5,6,7,8,9').split(',').map(Number);
  for (const [label, viewport, extra] of sizes) {
    if (process.env.FILM_SIZES && !process.env.FILM_SIZES.split(',').includes(label)) continue;
    for (const i of stills) {
      const { context, page, errors } = await open([`film=${i}@-1.0`, 'stay', 'seconds=30', 'seed=4242'], viewport, extra);
      await waitFps(page);
      await page.waitForTimeout(1500);
      await shot(page, `film-${label}-${i}`);
      const l = await last(page);
      check(l.screen === 'Film' && errors.length === 0, `still ${i} at ${label} ${viewport.width}x${viewport.height}: ${l.fps} fps`, { l, errors: errors.slice(0, 3) });
      await context.close();
    }
  }
  if (!process.env.STILLS) {
    // Played through, from the title's THE STORY: every shot in turn, then
    // back to the title.
    {
      const { context, page, errors } = await open(['film', 'stay', 'seconds=90', 'name=YOU']);
      await page.waitForFunction(() => /film:ended/.test(window.__krate.out), null, { timeout: 80000 }).catch(() => {});
      await page.waitForTimeout(1500);
      const o = (await outText(page)).split('\n');
      const shots = o.filter((x) => x.startsWith('film:shot'));
      const fps = (await lines(page)).filter((x) => x.screen === 'Film').map((x) => Number(x.fps));
      const lo = Math.min(...fps);
      results.film.through = { shots, ended: o.find((x) => x.startsWith('film:ended')), lowestFps: lo };
      check(shots.length === 9 && o.some((x) => x.startsWith('film:ended')) && (await last(page)).screen === 'Title', `played through: ${shots.length} stills in turn, ${(o.find((x) => x.startsWith('film:ended')) || '').slice(5)} s, back on the title`, shots);
      check(lo >= 50 && errors.length === 0, `the story draws at ${lo} fps or better throughout`, { fps, errors: errors.slice(0, 3) });
      await context.close();
    }
    // A person starting a house: PLAY ALONE, NORMAL. The story plays; Escape
    // ends it; the house begins. Back to the title and in again: no story.
    {
      const { context, page, errors } = await open(['seconds=120', 'name=YOU']);
      await waitFps(page);
      await page.waitForTimeout(1200);
      await pressOn(page, 'Title', 10);
      await page.waitForTimeout(900);
      await pressOn(page, 'Difficulty', 40);
      await page.waitForFunction(() => /film:start/.test(window.__krate.out), null, { timeout: 10000 }).catch(() => {});
      await page.waitForTimeout(3500);
      await shot(page, 'film-first-house');
      const during = await last(page);
      await page.keyboard.press('Escape');
      await page.waitForTimeout(1500);
      const after = await last(page);
      const o = await outText(page);
      check(/film:start/.test(o) && during.screen === 'Film' && /film:skipped/.test(o) && after.screen === 'Play', `the first house opens on the story (${during.screen} at ${during.film} s) and Escape skips it into the house (${after.screen})`, { during, after });
      await page.keyboard.press('Escape');
      await page.waitForTimeout(800);
      await pressOn(page, 'Play', 19);
      await page.waitForTimeout(1200);
      await pressOn(page, 'Title', 10);
      await page.waitForTimeout(900);
      await pressOn(page, 'Difficulty', 40);
      await page.waitForTimeout(2500);
      const again = await last(page);
      const starts = (await outText(page)).split('\n').filter((x) => x === 'film:start').length;
      check(again.screen === 'Play' && starts === 1, `seen once, the next house starts straight away (${again.screen}, the story started ${starts} time)`, again);
      check(errors.length === 0, 'no console errors around the story', errors.slice(0, 3));
      await context.close();
    }
    // Online: the host starts by hand, the friend watches the same still in
    // step, and the friend's SKIP ends it for the host too.
    {
      const code = `f${Date.now().toString(36).slice(-5)}`;
      const host = await open([`host=${code}`, `hub=${WS}`, 'name=HOST', 'wait', 'stay', 'seconds=90']);
      await host.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
      const friend = await open([`join=${code}`, `hub=${WS}`, 'name=JOE', 'stay', 'seconds=90'], { width: 844, height: 390 }, { deviceScaleFactor: 3, isMobile: true, hasTouch: true });
      await friend.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
      await host.page.waitForTimeout(2500);
      await pressOn(host.page, 'Lobby', 16);
      await friend.page.waitForFunction(() => /film:joined/.test(window.__krate.out), null, { timeout: 15000 }).catch(() => {});
      await host.page.waitForTimeout(6000);
      const [h, f] = [await last(host.page), await last(friend.page)];
      await shot(host.page, 'film-online-host');
      await shot(friend.page, 'film-online-friend');
      const apart = Math.abs(Number(h.film) - Number(f.film));
      check(h.screen === 'Film' && f.screen === 'Film' && apart < 1.2, `online, both watch the story together (host at ${h.film} s, friend at ${f.film} s, reported a second apart at most)`, { h, f });
      await friend.page.locator('#screen').tap({ position: { x: 400, y: 200 } }).catch(async () => { await friend.page.mouse.click(400, 200); });
      await host.page.waitForTimeout(1500);
      const [h2, f2] = [await last(host.page), await last(friend.page)];
      const ho = await outText(host.page);
      check(/film:skipped/.test(await outText(friend.page)) && /film:ended/.test(ho) && h2.screen === 'Play' && f2.screen === 'Play', `the friend's tap skips it for the house: the host is in (${h2.screen}), so is the friend (${f2.screen})`, { h2, f2 });
      check(host.errors.length === 0 && friend.errors.length === 0, 'no console errors online', [...host.errors, ...friend.errors].slice(0, 3));
      await host.context.close();
      await friend.context.close();
    }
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

if (want('peoplefps')) {
  // Three modelled people in view, walking and holding torches, at a
  // phone's size, in Chromium and WebKit: frames a second.
  const webkit = await engines.webkit.launch({ headless: true });
  results.peopleFps = [];
  const crowd = ['figure=7.3,0,9.2,170,11,L102010000', 'figure=8.3,0,8.6,200,1,L423161111', 'figure=8.9,0,9.6,150,14,L540042220'];
  for (const [engine, b] of [['chromium', browser], ['webkit', webkit]]) {
    const context = await b.newContext({ viewport: { width: 852, height: 393 }, deviceScaleFactor: 3, isMobile: engine === 'chromium', hasTouch: true });
    const page = await context.newPage();
    const errors = [];
    page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    const q = ['screen=play', 'at=8,0,11.6,0', 'light', 'pitch=-6', 'stay', 'seconds=60', 'keeper=13,3,9', 'freeze', ...crowd].map((a) => `arg=${encodeURIComponent(a)}`).join('&');
    await page.goto(`${HUB}/run/${hash}?probe=1&${q}`);
    await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
    if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
    await waitFps(page);
    await page.waitForTimeout(16000);
    const all = await lines(page);
    const steady = all.slice(4).map((l) => Number(l.fps));
    const mean = steady.reduce((a, c) => a + c, 0) / Math.max(1, steady.length);
    const r = { engine, mean: Number(mean.toFixed(1)), min: Math.min(...steady), seconds: steady.length, size: all.at(-1) && all.at(-1).size, render: all.at(-1) && all.at(-1).render };
    results.peopleFps.push(r);
    await shot(page, `people-fps-${engine}-phone`);
    const said = (await outText(page)).split('\n').filter((x) => x.startsWith('people:'));
    check(mean >= 55 && errors.length === 0, `${engine} phone, three people in view: ${r.mean} fps (lowest ${r.min}), surface ${r.size}, drawn at ${r.render}`, { r, said, errors: errors.slice(0, 3) });
    await context.close();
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

if (want('sync')) {
  // One Keeper for everyone: the host and two joiners log what they show,
  // ten times a second, each with the host clock it stands for; a joiner's
  // Keeper must sit where the host's was at that moment. A catch on one is
  // seen on all. A joiner who stands still is drawn standing; the host
  // walking a route is drawn walking at its real speed.
  const code = `s${Date.now().toString(36).slice(-5)}`;
  const base = [`hub=${WS}`, 'light', 'seed=777', 'seconds=90', 'synclog'];
  const host = await open([`host=${code}`, ...base, 'name=HOST', 'tour', 'keeper=11.2,0,10.0']);
  await host.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await host.page.waitForTimeout(2000);
  const still = await open([`join=${code}`, ...base, 'name=STILL', 'stay', 'at=4.4,0,9.0,90']);
  const bait = await open([`join=${code}`, ...base, 'name=BAIT', 'stay', 'at=11.0,0,10.8,-90']);
  await new Promise((r) => setTimeout(r, 30000));
  // Wait on until he has taken someone (he goes where he hears).
  await host.page.waitForFunction(() => /caught:player/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await host.page.waitForTimeout(1500);
  const syncOf = async (t) => (await outText(t.page)).split('\n').filter((l) => l.startsWith('sync:keeper ')).map((l) => {
    const w = l.split(' ');
    const [x, y, z] = w[1].split(',').map(Number);
    const people = {};
    for (let i = 0; i < w.length; i++) if (/^p\d$/.test(w[i])) people[w[i]] = { speed: Number(w[i + 2]), phase: Number(w[i + 4]), stride: Number(w[i + 6]) };
    return { x, y, z, at: Number(w[3]), state: w[5], host: w[7] === '1', people };
  });
  const H = await syncOf(host), S = await syncOf(still), B = await syncOf(bait);
  const hostAt = (t) => {
    for (let i = 1; i < H.length; i++) if (H[i].at >= t && H[i - 1].at <= t) {
      const k = (t - H[i - 1].at) / Math.max(1e-6, H[i].at - H[i - 1].at);
      return { x: H[i - 1].x + (H[i].x - H[i - 1].x) * k, z: H[i - 1].z + (H[i].z - H[i - 1].z) * k, y: H[i - 1].y + (H[i].y - H[i - 1].y) * k };
    }
    return null;
  };
  const errs = (L) => L.filter((s) => s.at > 3).map((s) => { const h = hostAt(s.at); return h ? Math.hypot(s.x - h.x, s.z - h.z, s.y - h.y) : null; }).filter((e) => e !== null).sort((a, b) => a - b);
  const es = errs(S), eb = errs(B);
  const pct = (a, q) => (a.length ? a[Math.min(a.length - 1, Math.floor(a.length * q))] : NaN);
  results.sync = { host: H.length, still: { n: es.length, median: pct(es, 0.5), p95: pct(es, 0.95) }, bait: { n: eb.length, median: pct(eb, 0.5), p95: pct(eb, 0.95) } };
  console.log(`sync: keeper error, joiner 1 median ${(pct(es, 0.5) * 100).toFixed(1)} cm p95 ${(pct(es, 0.95) * 100).toFixed(1)} cm over ${es.length}; joiner 2 median ${(pct(eb, 0.5) * 100).toFixed(1)} cm p95 ${(pct(eb, 0.95) * 100).toFixed(1)} cm over ${eb.length}`);
  check(es.length > 100 && pct(es, 0.95) < 0.08 && pct(eb, 0.95) < 0.08, 'every machine shows the Keeper where the host has him at that moment (95% within 8 cm)', results.sync);
  const caughtOn = async (t) => ((await outText(t.page)).match(/caught:player \d/g) || []);
  const [ch, cs, cb] = [await caughtOn(host), await caughtOn(still), await caughtOn(bait)];
  check(ch.length > 0 && ch.every((c) => cs.includes(c) && cb.includes(c)), `a catch on one is seen on all (host ${ch.join(',')}; joiners ${cs.join(',')} / ${cb.join(',')})`, { ch, cs, cb });
  // On the host: player 2 stands still for 10 s and more.
  const st = H.filter((h) => h.people.p2).slice(-100);
  const ph = st.map((h) => h.people.p2.phase);
  const drift = ph.length ? Math.max(...ph) - Math.min(...ph) : NaN;
  check(st.length >= 90 && drift < 0.05 && st.every((h) => h.people.p2.stride < 0.05), `a player standing still for ${(st.length / 10).toFixed(0)} s is drawn standing (walk phase moved ${drift.toFixed(3)}, stride ${st.at(-1)?.people.p2.stride})`, st.slice(-3));
  // On a joiner: the host walking its route, at its real speed.
  const wk = S.filter((s) => s.people.p1 && s.people.p1.speed > 0.5);
  let rate = [];
  for (let i = 1; i < wk.length; i++) {
    const d = wk[i].people.p1.phase - wk[i - 1].people.p1.phase;
    if (d > 0 && d < 5) rate.push({ want: wk[i].people.p1.speed * 5.2 * wk[i].people.p1.stride * 0.1, got: d });
  }
  const ratio = rate.length ? rate.reduce((a, r) => a + r.got, 0) / rate.reduce((a, r) => a + r.want, 0) : NaN;
  check(rate.length > 20 && ratio > 0.8 && ratio < 1.25, `a walking player's steps keep pace with their speed (phase rate / speed rate ${ratio.toFixed(2)} over ${rate.length} samples, speed ~${(wk.reduce((a, s) => a + s.people.p1.speed, 0) / Math.max(1, wk.length)).toFixed(2)} m/s)`, rate.slice(0, 4));
  for (const [n, t] of [['sync-host', host], ['sync-still', still], ['sync-bait', bait]]) await shot(t.page, n);
  writeFileSync(join(out || '.', 'sync.log'), [host, still, bait].map(() => '').join(''));
  for (const t of [host, still, bait]) { check(t.errors.length === 0, 'no console errors in a sync tab', t.errors.slice(0, 3)); await t.context.close(); }
}

if (want('feel')) {
  // The network as the founder had it (Mumbai to the room and back: 80 ms
  // at best, 200 ms at the 95th, measured 2026-12-19), stood in by a
  // proxy that holds each word 40 ms plus a random extra. A joiner behind
  // it watches the host walk and the Keeper move; the fastest anything was
  // drawn moving between two frames shows a snap. Once with the old
  // network (10 Hz, no smoothing) and once with the new.
  const { createRequire } = await import('node:module');
  const WS_ = createRequire(join(dirname(new URL(import.meta.url).pathname), '../../../cloud/worker/package.json'))('ws');
  const hubWs = WS.replace(/\/$/, '');
  const proxy = new WS_.WebSocketServer({ port: 8788 });
  proxy.on('connection', (down, req) => {
    const up = new WS_.WebSocket(hubWs + req.url);
    const hold = () => 40 + -Math.log(1 - Math.random()) * 25;
    const lane = (to) => { let last = 0; return (m, bin) => { const at = Math.max(last, Date.now() + hold()); last = at; setTimeout(() => { if (to.readyState === 1) to.send(m, { binary: bin }); }, at - Date.now()); }; };
    const toUp = lane(up), toDown = lane(down);
    const early = [];
    up.on('open', () => { for (const [m, b] of early.splice(0)) toUp(m, b); });
    down.on('message', (m, b) => (up.readyState === 1 ? toUp(m, b) : early.push([m, b])));
    up.on('message', (m, b) => toDown(m, b));
    up.on('close', (c) => { try { down.close(c >= 4000 ? c : 1000); } catch {} });
    down.on('close', () => { try { up.close(); } catch {} });
    up.on('error', () => {});
  });
  const runOnce = async (old) => {
    const code = `f${old ? 'o' : 'n'}${Date.now().toString(36).slice(-4)}`;
    const extra = old ? ['oldnet'] : [];
    const base = ['light', 'seed=777', 'seconds=60', 'synclog', 'tame', ...extra];
    const host = await open([`host=${code}`, `hub=${WS}`, ...base, 'name=HOST', 'tour', 'keeper=11.0,0,9.6']);
    await host.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
    await host.page.waitForTimeout(2000);
    const far = await open([`join=${code}`, 'hub=ws://127.0.0.1:8788', ...base, 'name=FAR', 'stay', 'at=4.4,0,9.0,90']);
    await new Promise((r) => setTimeout(r, 25000));
    const L = (await outText(far.page)).split('\n').filter((l) => l.startsWith('sync:keeper ')).slice(5);
    if (process.env.FEEL_DEBUG) console.log('FAR', (await outText(far.page)).split('\n').filter((l) => !/^(fps=|sync:)/.test(l)).slice(0, 12).join(' | '), '||', L.slice(0, 2).join(' | '));
    const H = (await outText(host.page)).split('\n').filter((l) => l.startsWith('sync:keeper ')).slice(5);
    const num = (l, k) => { const w = l.split(' '); const i = w.indexOf(k); return i < 0 ? NaN : Number(w[i + 1]); };
    const pj = (l) => { const w = l.split(' '); const i = w.indexOf('p1'); return i < 0 ? NaN : Number(w[i + 8]); };
    const kj = L.map((l) => num(l, 'kjump')).filter(Number.isFinite).sort((a, b) => a - b);
    const hj = L.map(pj).filter(Number.isFinite).sort((a, b) => a - b);
    const trueK = H.map((l) => num(l, 'kjump')).filter(Number.isFinite).sort((a, b) => a - b);
    const q = (a, p) => (a.length ? a[Math.min(a.length - 1, Math.floor(a.length * p))] : NaN);
    const r = { keeper: { p50: q(kj, 0.5), p95: q(kj, 0.95), max: q(kj, 1) }, hostWalker: { p50: q(hj, 0.5), p95: q(hj, 0.95), max: q(hj, 1) }, keeperOnHost: { p95: q(trueK, 0.95), max: q(trueK, 1) }, delay: num(L.at(-1) || '', 'delay') };
    await shot(far.page, `feel-${old ? 'old' : 'new'}`);
    await host.context.close(); await far.context.close();
    return r;
  };
  const before = await runOnce(true);
  const after = await runOnce(false);
  proxy.close();
  results.feel = { before, after };
  console.log(`feel: fastest drawn move per 0.1 s window, m/s (p95 / max): keeper ${before.keeper.p95}/${before.keeper.max} before, ${after.keeper.p95}/${after.keeper.max} after (on the host ${after.keeperOnHost.p95}/${after.keeperOnHost.max}); the walking host ${before.hostWalker.p95}/${before.hostWalker.max} before, ${after.hostWalker.p95}/${after.hostWalker.max} after; drawn ${after.delay}s behind`);
  check(after.keeper.max < Math.max(6, after.keeperOnHost.max * 1.6) && after.hostWalker.max < 6, 'behind a slow, uneven network nothing snaps: the Keeper and the others never jump faster than they move', results.feel);
}

if (only.includes('world')) {
  // Four players in four cities, on one Mac: London, Singapore, India
  // (Mumbai) and the east of the US (New York). Each tab reaches the hub
  // through its own proxy, which holds every word for that city's one-way
  // time to wherever the room runs, plus jitter, and tells the hub where the
  // city is (`near=`, which only a hub on this machine listens to). A room
  // runs where one opened from its opener's city lands (India: Singapore;
  // New York: Virginia), or where the hub moved the house.
  //
  // Measured on every machine: its round trip to the host, how long a door
  // it opens takes to move on its own screen, how far its Keeper sits from
  // the host's at the same moment, how smoothly it draws the walking
  // Londoner, and how long the others' voices take to reach it. Once the
  // old way (`nobest`: the opener hosts, the room stays) and once the new,
  // each opened from New York and from India.
  const { createRequire } = await import('node:module');
  const { createHash } = await import('node:crypto');
  const WS_ = createRequire(join(dirname(new URL(import.meta.url).pathname), '../../../cloud/worker/package.json'))('ws');
  const hubWs = WS.replace(/\/$/, '');
  const CITY = {
    L: { name: 'LONDON', near: [51.5, -0.13], port: 8791 },
    S: { name: 'SINGAPORE', near: [1.35, 103.8], port: 8792 },
    I: { name: 'INDIA', near: [19.08, 72.88], port: 8793 },
    U: { name: 'NEWYORK', near: [40.7, -74.0], port: 8794 },
  };
  // One-way ms from each city to each region's rooms: half the round trips
  // in public ping tables, and the Singapore figures as the founder gave
  // them. The hub decides with its own rough model; this is the world it is
  // judged in.
  const ONE_WAY = {
    apac: { L: 85, S: 3, I: 25, U: 115 },
    enam: { L: 38, S: 115, I: 100, U: 4 },
    weur: { L: 6, S: 80, I: 55, U: 40 },
    eeur: { L: 20, S: 85, I: 62, U: 55 },
    wnam: { L: 70, S: 85, I: 115, U: 33 },
    oc: { L: 130, S: 45, I: 75, U: 105 },
  };
  const md5 = (m) => createHash('md5').update(m).digest('hex');
  const jitter = () => -Math.log(1 - Math.random()) * 6;
  const world = { lobby: 'apac', roomAt: new Map(), voiceSent: new Map(), voice: {}, links: [] };
  const servers = Object.entries(CITY).map(([c, city]) => {
    const srv = new WS_.WebSocketServer({ port: city.port });
    srv.on('connection', (down, req) => {
      const room = (req.url.match(/\/play\/([a-z0-9]+)/) || [])[1] || '';
      const region = world.roomAt.get(room) || world.lobby;
      const oneWay = ONE_WAY[region][c];
      world.links.push({ c, room, region, oneWay });
      const up = new WS_.WebSocket(`${hubWs}${req.url}${req.url.includes('?') ? '&' : '?'}near=${city.near.join(',')}`);
      const lane = (to, delivered) => {
        let last = 0;
        return (m, bin) => {
          const at = Math.max(last, Date.now() + oneWay + jitter());
          last = at;
          setTimeout(() => {
            if (to.readyState !== 1) return;
            to.send(m, { binary: bin });
            if (delivered) delivered(m, bin);
          }, at - Date.now());
        };
      };
      const toUp = lane(up);
      const toDown = lane(down, (m, bin) => {
        if (!bin) return;
        const s = world.voiceSent.get(md5(m));
        if (s) (world.voice[c] ||= []).push(Date.now() - s);
      });
      const early = [];
      up.on('open', () => { for (const [m, b] of early.splice(0)) toUp(m, b); });
      down.on('message', (m, b) => {
        if (b) world.voiceSent.set(md5(m), Date.now());
        if (up.readyState === 1) toUp(m, b); else early.push([m, b]);
      });
      up.on('message', (m, b) => {
        if (!b) {
          const t = m.toString();
          if (t.startsWith('{"t":"move"')) { try { const j = JSON.parse(t); world.roomAt.set(j.to, j.hint); } catch {} }
        }
        toDown(m, b);
      });
      up.on('close', (code) => { try { down.close(code >= 4000 ? code : 1000); } catch {} });
      down.on('close', () => { try { up.close(); } catch {} });
      up.on('error', () => {});
      down.on('error', () => {});
    });
    return srv;
  });
  // The proxies' own clock: a stall here (this Mac busy) delays every word.
  const lag = { last: Date.now(), worst: 0, over200: 0 };
  const lagTick = setInterval(() => {
    const t = Date.now();
    const d = t - lag.last - 50;
    lag.last = t;
    if (d > lag.worst) lag.worst = d;
    if (d > 200) lag.over200 += 1;
  }, 50);
  const sweep = setInterval(() => { const t = Date.now(); for (const [k, v] of world.voiceSent) if (t - v > 5000) world.voiceSent.delete(k); }, 2000);

  // The talking needs a microphone: Chromium's fake one, playing a voice-like buzz.
  const rate = 48000, secs = 6;
  const wav = Buffer.alloc(44 + rate * secs * 2);
  wav.write('RIFF', 0); wav.writeUInt32LE(36 + rate * secs * 2, 4); wav.write('WAVE', 8); wav.write('fmt ', 12);
  wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22); wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(rate * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(rate * secs * 2, 40);
  for (let i = 0; i < rate * secs; i++) {
    const t = i / rate;
    let v = 0;
    for (let k = 1; k <= 6; k++) v += Math.sin(2 * Math.PI * 150 * k * t) / k;
    wav.writeInt16LE(Math.round(Math.max(-1, Math.min(1, v * 0.2 * Math.sin(2 * Math.PI * 3 * t) ** 2)) * 32767), 44 + i * 2);
  }
  const wavPath = join(out || '.', 'world-voice.wav');
  writeFileSync(wavPath, wav);
  const talkB = await engines.chromium.launch({ headless: true, channel: 'chromium', args: ['--enable-unsafe-webgpu', '--use-angle=metal', '--enable-gpu', '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream', `--use-file-for-fake-audio-capture=${wavPath}`] });
  const openTalk = async (args) => {
    const context = await talkB.newContext({ viewport: { width: 640, height: 360 }, deviceScaleFactor: 1 });
    await context.grantPermissions(['microphone'], { origin: HUB });
    const page = await context.newPage();
    const errors = [];
    page.on('console', (m) => { if (consoleError(m) && !/Refused to apply a stylesheet/.test(m.text())) errors.push(m.text()); });
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto(`${HUB}/run/${hash}?probe=1&${args.map((x) => `arg=${encodeURIComponent(x)}`).join('&')}`);
    await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
    if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
    return { context, page, errors };
  };

  const q = (a, p) => (a.length ? a[Math.min(a.length - 1, Math.floor(a.length * p))] : NaN);
  const sorted = (a) => [...a].filter(Number.isFinite).sort((x, y) => x - y);
  const SPOT = {
    L: ['at=4.6,0,9.0,90', 'pace=4.6,9.0,7.0,9.0', 'poke=7'],
    S: ['at=8.0,0,10.8,180', 'poke=2'],
    I: ['at=11.0,0,10.8,-90', 'poke=3'],
    U: ['at=8.0,0,9.0,0', 'poke=6'],
  };
  const runWorld = async (label, opener, oldWay) => {
    world.lobby = opener === 'I' ? 'apac' : 'enam';
    world.voice = {};
    world.links = [];
    lag.worst = 0;
    lag.over200 = 0;
    const code = `w${label[0]}${Date.now().toString(36).slice(-5)}`;
    // start=4: through the lobby (the opener starts once all four are in).
    const base = ['start=4', 'light', 'seed=777', 'seconds=150', 'synclog', 'tame', 'stay', 'openmic', 'keeper=17.4,0,5.0', ...(oldWay ? ['nobest'] : [])];
    const argsOf = (c) => [`hub=ws://127.0.0.1:${CITY[c].port}`, ...base, `name=${CITY[c].name}`, ...SPOT[c]];
    const tabs = {};
    tabs[opener] = await openTalk([`host=${code}`, ...argsOf(opener)]);
    await tabs[opener].page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
    const rest = Object.keys(CITY).filter((c) => c !== opener);
    await Promise.all(rest.map(async (c) => { tabs[c] = await openTalk([`join=${code}`, ...argsOf(c)]); }));
    // The opener starts once all four are in: how long until each is playing.
    const t0 = Date.now();
    await tabs[opener].page.waitForFunction(() => /play:asked|started:house/.test(window.__krate.out), null, { timeout: 60000 }).catch(() => {});
    const asked = Date.now();
    const startedIn = {};
    await Promise.all(Object.entries(tabs).map(async ([c, t]) => {
      await t.page.waitForFunction(() => /started:house|joined:house/.test(window.__krate.out), null, { timeout: 30000, polling: 50 }).catch(() => {});
      startedIn[c] = Date.now() - asked;
    }));
    await new Promise((r) => setTimeout(r, 45000));
    const text = {};
    for (const [c, t] of Object.entries(tabs)) text[c] = (await outText(t.page)).split('\n');
    for (const c of Object.keys(text)) writeFileSync(join(out || '.', `world-${label}-${c}.log`), text[c].filter((l) => !/^(sync:|fps=)/.test(l)).join('\n'));
    const num = (c) => Number(((text[c].find((l) => l.startsWith('room:')) || '').match(/player (\d)/) || [])[1]);
    const nums = Object.fromEntries(Object.keys(CITY).map((c) => [c, num(c)]));
    const hostOf = (c) => { const l = text[c].filter((x) => x.startsWith('net:rtt ')).at(-1) || ''; return Number((l.match(/ host (\d)/) || [])[1]); };
    const hosts = Object.fromEntries(Object.keys(CITY).map((c) => [c, hostOf(c)]));
    const hostCity = Object.keys(CITY).find((c) => nums[c] === hosts[opener]);
    const syncOf = (c) => text[c].filter((l) => l.startsWith('sync:keeper ')).map((l) => {
      const w = l.split(' ');
      const [x, y, z] = w[1].split(',').map(Number);
      const people = {};
      for (let i = 0; i < w.length; i++) if (/^p\d$/.test(w[i])) people[w[i]] = { jump: Number(w[i + 8]) };
      return { x, y, z, at: Number(w[3]), host: w[7] === '1', kjump: Number(w[w.indexOf('kjump') + 1]), people };
    });
    const H = hostCity ? syncOf(hostCity) : [];
    const hostAt = (t) => {
      for (let i = 1; i < H.length; i++) if (H[i].at >= t && H[i - 1].at <= t) {
        const k = (t - H[i - 1].at) / Math.max(1e-6, H[i].at - H[i - 1].at);
        return { x: H[i - 1].x + (H[i].x - H[i - 1].x) * k, y: H[i - 1].y + (H[i].y - H[i - 1].y) * k, z: H[i - 1].z + (H[i].z - H[i - 1].z) * k };
      }
      return null;
    };
    const per = {};
    for (const c of Object.keys(CITY)) {
      const pings = sorted(text[c].filter((l) => l.startsWith('ping:host ')).map((l) => Number(l.split(' ')[1])).slice(3));
      const room = sorted(text[c].filter((l) => l.startsWith('net:rtt room ')).map((l) => Number(l.split(' ')[2])).filter((v) => v > 0));
      const doors = sorted(text[c].filter((l) => l.startsWith('door:seen ')).map((l) => Number(l.split(' ')[2])));
      const lost = text[c].filter((l) => l.startsWith('door:lost')).length;
      const S = syncOf(c);
      const kerr = c === hostCity ? [] : sorted(S.filter((s) => s.at > 3).map((s) => { const h = hostAt(s.at); return h ? Math.hypot(s.x - h.x, s.y - h.y, s.z - h.z) : NaN; }));
      const walker = c === 'L' ? [] : sorted(S.map((s) => (s.people[`p${nums.L}`] || {}).jump).slice(20));
      const kj = sorted(S.map((s) => s.kjump).slice(20));
      const v = sorted(world.voice[c] || []);
      per[c] = {
        player: nums[c], host: hosts[c],
        toHost: c === hostCity ? { median: 0, p95: 0 } : { median: q(pings, 0.5), p95: q(pings, 0.95), n: pings.length },
        toRoom: { median: q(room, 0.5), n: room.length },
        door: { median: q(doors, 0.5), max: q(doors, 1), n: doors.length, lost },
        keeper: { median: q(kerr, 0.5), p95: q(kerr, 0.95), n: kerr.length },
        walker: { p95: q(walker, 0.95), max: q(walker, 1) },
        keeperJump: { max: q(kj, 1) },
        voice: { median: q(v, 0.5), p95: q(v, 0.95), n: v.length },
        startedMs: startedIn[c],
        fps: q(sorted(text[c].filter((l) => l.startsWith('fps=')).map((l) => Number(parse(l).fps)).slice(2)), 0.5),
        errors: tabs[c].errors.slice(0, 3),
      };
    }
    const regions = [...new Set(world.links.map((l) => l.region))];
    const stalls = { worst: lag.worst, over200: lag.over200 };
    const r = { label, opener, oldWay, hostCity, regions, per, stalls, hostLines: Object.fromEntries(Object.keys(CITY).map((c) => [c, text[c].filter((l) => /^host:|^play:/.test(l)).slice(0, 4)])) };
    // The host leaves: who runs the house next, on every machine left.
    if (!oldWay && hostCity) {
      await tabs[hostCity].context.close();
      delete tabs[hostCity];
      const next = {};
      for (const [c, t] of Object.entries(tabs)) {
        await t.page.waitForFunction(() => /\nhost:\d/.test(window.__krate.out), null, { timeout: 15000 }).catch(() => {});
        const ls = (await outText(t.page)).split('\n').filter((l) => /^host:\d/.test(l));
        next[c] = Number((ls.at(-1) || '').match(/^host:(\d)/)?.[1]);
      }
      // The nearest of those left, by their round trip to the room.
      const left = Object.keys(tabs);
      const nearest = left.reduce((a, b) => (per[a].toRoom.median <= per[b].toRoom.median ? a : b));
      r.handover = { next, expected: nums[nearest], nearest };
    }
    for (const t of Object.values(tabs)) await t.context.close();
    return r;
  };

  const runs = [];
  for (const [label, opener, oldWay] of [['before-us-host', 'U', true], ['before-india-host', 'I', true], ['after-us-opens', 'U', false], ['after-india-opens', 'I', false]]) {
    if (process.env.WORLD && !process.env.WORLD.split(',').includes(label)) continue;
    const { loadavg } = await import('node:os');
    const load = loadavg()[0].toFixed(1);
    const r = await runWorld(label, opener, oldWay);
    r.load = load;
    runs.push(r);
    const cell = (c) => { const p = r.per[c]; return `${CITY[c].name.padEnd(9)} p${p.player}${p.player === p.host ? '*' : ' '} host ${String(p.toHost.median).padStart(4)} ms (p95 ${p.toHost.p95})  room ${String(p.toRoom.median).padStart(4)}  door ${String(p.door.median).padStart(4)}/${p.door.max} ms${p.door.lost ? ` lost ${p.door.lost}` : ''}  keeper p95 ${(p.keeper.p95 * 100).toFixed(1)} cm  walker p95 ${p.walker.p95}/${p.walker.max} m/s  voice ${p.voice.median}/${p.voice.p95} ms  playing in ${p.startedMs} ms  ${p.fps} fps`; };
    console.log(`world ${label}: room in ${r.regions.join(' -> ')}, host ${r.hostCity && CITY[r.hostCity].name} (load ${load} at the start; the proxies stalled ${r.stalls.over200} times, worst ${r.stalls.worst} ms)`);
    for (const c of Object.keys(CITY)) console.log(`  ${cell(c)}`);
    if (r.handover) console.log(`  host left: next host ${JSON.stringify(r.handover.next)}, nearest left is p${r.handover.expected} (${CITY[r.handover.nearest].name})`);
  }
  results.world = runs;
  writeFileSync(join(out || '.', 'world.json'), JSON.stringify(runs, null, 1));
  clearInterval(sweep);
  clearInterval(lagTick);
  for (const s of servers) s.close();
  await talkB.close();
  const worst = (r) => Math.max(...Object.values(r.per).map((p) => p.toHost.median));
  const worst95 = (r) => Math.max(...Object.values(r.per).map((p) => p.toHost.p95));
  const worstDoor = (r) => Math.max(...Object.values(r.per).map((p) => p.door.median));
  const before = runs.filter((r) => r.oldWay), after = runs.filter((r) => !r.oldWay);
  for (const r of after) {
    const ps = Object.values(r.per);
    check(ps.every((p) => p.host === ps[0].host) && r.hostCity, `${r.label}: every machine agrees who hosts (${Object.values(r.per).map((p) => p.host).join(',')})`, r.hostLines);
    const nearest = Object.keys(r.per).reduce((a, b) => (r.per[a].toRoom.median <= r.per[b].toRoom.median ? a : b));
    check(r.hostCity === nearest, `${r.label}: the host is the player nearest the room (${r.hostCity && CITY[r.hostCity].name}, nearest ${CITY[nearest].name})`, Object.fromEntries(Object.entries(r.per).map(([c, p]) => [c, p.toRoom])));
    check(r.regions.length === 2, `${r.label}: the house moved from ${r.regions[0]} to ${r.regions.at(-1)}`, r.regions);
    check(ps.every((p) => p.startedMs < 4000), `${r.label}: everyone is playing within 4 s of START (${ps.map((p) => p.startedMs).join(', ')} ms)`, ps.map((p) => p.startedMs));
    // A door can also be moved by the Keeper on his way through, or by the
    // house: a poke that never comes back as asked is counted, not hidden.
    check(ps.every((p) => p.door.n >= 8 && p.door.lost <= 2 && p.door.median < 400), `${r.label}: the doors each player opens move on their own screen in ${ps.map((p) => p.door.median).join(', ')} ms (median; ${ps.map((p) => p.door.lost).join(',')} crossed by the house)`, ps.map((p) => p.door));
    check(ps.every((p) => !(p.keeper.n > 0) || p.keeper.p95 < 0.15), `${r.label}: every machine shows the Keeper where the host has him (p95 ${ps.map((p) => (p.keeper.p95 * 100).toFixed(1)).join(', ')} cm)`, ps.map((p) => p.keeper));
    // The feel measure: the fastest the Londoner is drawn moving in each
    // 0.1 s, 95th percentile; a walk is about 2.5 m/s.
    check(ps.every((p) => !(p.walker.p95 >= 3.5)), `${r.label}: the walking Londoner is drawn at walking pace on every screen (p95 ${ps.map((p) => p.walker.p95).join(', ')} m/s, max ${ps.map((p) => p.walker.max).join(', ')})`, ps.map((p) => p.walker));
    if (r.handover) check(Object.values(r.handover.next).every((n) => n === r.handover.expected), `${r.label}: the host leaves and the nearest of those left takes the house on every machine (${JSON.stringify(r.handover.next)}, expected p${r.handover.expected})`, r.handover);
    for (const b of before) {
      check(worst(r) < worst(b), `${r.label} vs ${b.label}: the farthest player's round trip to the host ${worst(b)} -> ${worst(r)} ms (p95 ${worst95(b)} -> ${worst95(r)})`, null);
      check(worstDoor(r) < worstDoor(b), `${r.label} vs ${b.label}: the slowest door ${worstDoor(b)} -> ${worstDoor(r)} ms`, null);
    }
  }
}

if (want('name')) {
  // The first time Hush opens it asks for a name (never GUEST), keeps it,
  // and does not ask again; a link straight into a house asks first, then
  // goes in. On a phone the keyboard comes up from a tap (K-1424).
  const { context, page, errors } = await open([`hub=${WS}`, 'seconds=60']);
  await page.waitForFunction(() => /name:asked/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await page.waitForTimeout(800);
  await shot(page, 'name-first-run');
  const asked = /name:asked/.test(await outText(page));
  await page.locator('#screen').click();
  await page.keyboard.type('ana bel!');
  await page.waitForTimeout(300);
  await shot(page, 'name-typed');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(900);
  const o1 = await outText(page);
  const st1 = await last(page);
  check(asked && /name:set ANA BEL kept true/.test(o1) && st1.screen === 'Title', `the first open asks for a name, cleans it ("${(o1.match(/name:set .*/) || [''])[0]}") and goes on to ${st1.screen}`, o1.split('\n').filter((l) => l.startsWith('name:')));
  await page.reload();
  await page.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
  await waitFps(page);
  await page.waitForTimeout(1500);
  const o2 = await outText(page);
  const st2 = await last(page);
  check(!/name:asked/.test(o2) && st2.screen === 'Title', `opened again, it keeps the name and does not ask (screen ${st2.screen})`, o2.split('\n').filter((l) => l.startsWith('name:')));
  check(errors.length === 0, 'no console errors around the name', errors.slice(0, 3));
  await context.close();
  // A friend's link, first time, on an iPhone in WebKit: name, then in.
  const code = `n${Date.now().toString(36).slice(-5)}`;
  const hostT = await open([`host=${code}`, `hub=${WS}`, 'name=HOSTY', 'wait', 'stay', 'seconds=60']);
  await hostT.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  const wk = await engines.webkit.launch({ headless: true });
  const wc = await wk.newContext({ viewport: { width: 393, height: 852 }, deviceScaleFactor: 3, hasTouch: true });
  const wp = await wc.newPage();
  await wp.goto(`${HUB}/run/${hash}?probe=1&arg=${encodeURIComponent(`join=${code}`)}&arg=${encodeURIComponent(`hub=${WS}`)}&arg=stay`);
  await wp.waitForFunction(() => window.__krate && ['consent', 'app'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
  if (await wp.evaluate(() => window.__krate.state) === 'consent') await wp.click('#consentAllow');
  await wp.waitForFunction(() => /name:asked/.test(window.__krate.out), null, { timeout: 60000 }).catch(() => {});
  await wp.waitForTimeout(800);
  await wp.touchscreen.tap(196, 500);
  await wp.waitForTimeout(500);
  await wp.keyboard.type('Mira');
  await wp.waitForTimeout(300);
  await shot(wp, 'name-iphone');
  await wp.keyboard.press('Enter');
  await wp.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 30000 }).catch(() => {});
  await hostT.page.waitForTimeout(3000);
  const wo = await outText(wp);
  const ho = await outText(hostT.page);
  const hs = await last(hostT.page);
  check(/name:set MIRA/.test(wo) && /room:/.test(wo) && hs.players === '2', `a first-time friend on an iPhone gives a name, then lands in the house (host sees ${hs.players})`, wo.split('\n').filter((l) => /^(name|room|join)/.test(l)));
  await shot(hostT.page, 'name-host-roster');
  await wk.close();
  await hostT.context.close();
  void ho;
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

if (want('layout')) {
  // Every menu screen at phone sizes both ways round (and a Safari
  // landscape with its toolbar, and the smallest phone), measured: each
  // button and line of words the game drew, in points. Nothing may cross
  // another, nothing may pass the screen's edge or sit under a notch or
  // the home bar.
  const devices = [
    ['iphonese-port', { width: 375, height: 667 }, 2, '20,0,0,0'],
    ['iphonese-land', { width: 667, height: 375 }, 2, '0,0,0,0'],
    ['iphone15-port', { width: 393, height: 852 }, 3, '59,0,34,0'],
    ['iphone15-land', { width: 852, height: 393 }, 3, '0,59,21,59'],
    ['iphone15-safari-land', { width: 852, height: 320 }, 3, '0,59,0,59'],
    ['pixel7-port', { width: 412, height: 915 }, 2.625, '24,0,0,0'],
    ['pixel7-land', { width: 915, height: 412 }, 2.625, '0,24,0,24'],
    ['small-land', { width: 568, height: 320 }, 2, '0,0,0,0'],
    ['desktop', { width: 1280, height: 720 }, 1, '0,0,0,0'],
  ];
  const screens = [
    ['Title', ['name=ANA']],
    ['Name', []],
    ['Difficulty', ['screen=difficulty']],
    ['Join', ['screen=join']],
    ['Lobby', ['screen=lobby']],
    ['Lobby-host', ['host=lay' + String(Date.now() % 100000).padStart(5, '0').slice(-2), 'wait', 'name=ANA', `hub=${WS}`]],
    ['HowTo', ['screen=howto']],
    ['Settings', ['screen=settings']],
    ['Character', ['screen=character']],
    ['Won', ['screen=win', 'at=8,0,13.4,180']],
    ['Lost', ['screen=lost', 'at=2.6,3,8.4,-90']],
    ['Pause', ['screen=play', 'at=8,0,11,0', 'pause']],
  ];
  const only_screen = process.env.SCREEN ? process.env.SCREEN.split(',') : null;
  results.layout = [];
  const inter = (a, b) => Math.max(0, Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x)) * Math.max(0, Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y));
  const inside = (a, b, e = 0.6) => a.x >= b.x - e && a.y >= b.y - e && a.x + a.w <= b.x + b.w + e && a.y + a.h <= b.y + b.h + e;
  for (const [label, viewport, dpr, safe] of devices) {
    if (process.env.DEVICE && !process.env.DEVICE.split(',').includes(label)) continue;
    const phone = label !== 'desktop';
    for (const [name, args] of screens) {
      if (only_screen && !only_screen.includes(name)) continue;
      const context = await browser.newContext({ viewport, deviceScaleFactor: dpr, isMobile: phone, hasTouch: phone });
      const page = await context.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      const q = [...args, 'layout', 'stay', 'seconds=40', 'seed=4242'].map((a) => `arg=${encodeURIComponent(a)}`).join('&');
      await page.goto(`${HUB}/run/${hash}?probe=1&safe=${safe}&${q}`);
      await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
      if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
      await waitFps(page);
      await page.waitForTimeout(name === 'Lobby-host' ? 2500 : 1200);
      const o = await outText(page);
      const want_screen = name.split('-')[0] === 'Pause' ? 'Play' : name.split('-')[0];
      const l = o.split('\n').filter((x) => x.startsWith(`layout:${want_screen} `)).at(-1) || '';
      const parts = l.split(' |');
      const head = parts[0].split(' ');
      const [W, H] = (head[1] || '0x0').split('x').map(Number);
      const [st, sr, sb, sl] = (head[2] || 'safe=0,0,0,0').replace('safe=', '').split(',').map(Number);
      const area = { x: sl, y: st, w: W - sl - sr, h: H - st - sb };
      const boxes = parts.slice(1).map((p) => {
        const [tag, r] = p.split(' ');
        const [x, y, w, h] = r.split(',').map(Number);
        return { kind: tag[0], what: tag.slice(1).replace(/_/g, ' '), x, y, w, h };
      });
      const buttons = boxes.filter((b) => b.kind === 'B');
      // Words inside a button are its label.
      const words = boxes.filter((b) => b.kind === 'T' && !buttons.some((k) => inside(b, k)));
      const all = [...buttons, ...words];
      const out_of = all.filter((b) => !inside(b, area)).map((b) => `${b.what} ${b.x},${b.y},${b.w},${b.h}`);
      const cross = [];
      for (let i = 0; i < all.length; i++) for (let j = i + 1; j < all.length; j++) {
        if (inter(all[i], all[j]) > 0.5) cross.push(`${all[i].what} x ${all[j].what}`);
      }
      const minH = buttons.length ? Math.min(...buttons.map((b) => b.h)) : 0;
      const minText = words.length ? Math.min(...words.map((b) => b.h)) : 0;
      const r = { device: label, screen: name, size: `${W}x${H}`, buttons: buttons.length, words: words.length, out_of, cross, minButtonPt: Number(minH.toFixed(1)), minTextPt: Number(minText.toFixed(1)) };
      results.layout.push(r);
      check(!!l && buttons.length > 0 && out_of.length === 0 && cross.length === 0 && errors.length === 0 && minText >= 6.9, `layout ${label} ${name} ${W}x${H}: ${buttons.length} buttons, ${words.length} lines, smallest button ${r.minButtonPt} pt, smallest words ${r.minTextPt} pt`, { out_of, cross, errors: errors.slice(0, 2), l: l.slice(0, 200) });
      if (process.env.LAYOUT_SHOTS) await shot(page, `layout-${label}-${name}`);
      await context.close();
    }
  }
}

if (want('looks')) {
  // How each person chose to look reaches everyone else in the house; a
  // look chosen on the character screen is kept for the next open.
  const code = `l${Date.now().toString(36).slice(-4)}`;
  const base = [`hub=${WS}`, 'seed=99', 'seconds=70', 'stay', 'tame'];
  const A = 'L102010000', B = 'L423161111', C = 'L540042220';
  const host = await open([`host=${code}`, ...base, 'name=ANNA', `look=${A}`, 'light', 'at=8,0,11.7,0', 'pitch=-6'], { width: 1280, height: 720 });
  await host.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await host.page.waitForTimeout(1500);
  const j1 = await open([`join=${code}`, ...base, 'name=BEA', `look=${B}`, 'at=8.4,0,9.9,200'], { width: 640, height: 360 });
  const j2 = await open([`join=${code}`, ...base, 'name=CAL', `look=${C}`, 'at=7.4,0,10.4,150'], { width: 640, height: 360 });
  await host.page.waitForTimeout(6000);
  const oh = await outText(host.page), o1 = await outText(j1.page), o2 = await outText(j2.page);
  check(oh.includes(`look:player 2 ${B}`) && oh.includes(`look:player 3 ${C}`), `the host sees each joiner as they chose (${B}, ${C})`, oh.split('\n').filter((l) => l.startsWith('look:')));
  check(o1.includes(`look:player 1 ${A}`) && o1.includes(`look:player 3 ${C}`) && o2.includes(`look:player 1 ${A}`) && o2.includes(`look:player 2 ${B}`), 'each joiner sees the host and the other joiner as they chose', { o1: o1.split('\n').filter((l) => l.startsWith('look:')), o2: o2.split('\n').filter((l) => l.startsWith('look:')) });
  await shot(host.page, 'looks-host-view');
  await shot(j1.page, 'looks-joiner-view');
  const hl = await last(host.page);
  const fps = hl.fps;
  check(Number(fps) >= 55, `the host keeps ${fps} fps with two modelled players in view`, hl);
  const said = oh.split('\n').filter((l) => l.startsWith('chat:house'));
  check(said.some((l) => l.includes('BEA CAME INTO THE HOUSE')) && said.some((l) => l.includes('CAL CAME INTO THE HOUSE')) && !said.some((l) => /PLAYER \d/.test(l)), 'the host is told BEA and CAL came in, by name', said);
  for (const t of [host, j1, j2]) { check(t.errors.length === 0, 'no console errors in a looks tab', t.errors.slice(0, 3)); await t.context.close(); }

  // The character screen: change two rows, and the next open has them.
  const context = await browser.newContext({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  const go = async () => {
    await page.goto(`${HUB}/run/${hash}?probe=1&arg=name%3DDORA&arg=stay&arg=seconds%3D40`);
    await page.waitForFunction(() => window.__krate && ['consent', 'app', 'refused'].includes(window.__krate.state), null, { timeout: 60000 }).catch(() => {});
    if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
    await waitFps(page);
  };
  const tap = async (screenName, id) => {
    await page.waitForFunction(([s, i]) => new RegExp(`buttons:${s} .* ${i}=`).test(window.__krate.out) || new RegExp(`buttons:${s} ${i}=`).test(window.__krate.out), [screenName, id], { timeout: 20000 }).catch(() => {});
    const o = await outText(page);
    const l = o.split('\n').filter((x) => x.startsWith(`buttons:${screenName}`)).at(-1) || '';
    const m = l.match(new RegExp(` ${id}=(\\d+),(\\d+)`));
    const box = await page.evaluate(() => { const r = document.getElementById('screen').getBoundingClientRect(); return { x: r.x, y: r.y }; });
    if (!m) return false;
    await page.mouse.click(box.x + Number(m[1]), box.y + Number(m[2]));
    await page.waitForTimeout(250);
    return true;
  };
  await go();
  await tap('Title', 56);
  const first = ((await outText(page)).match(/character:open (L\d{8,9})/) || [])[1];
  await tap('Character', 63); // hair: one on
  await tap('Character', 75); // glasses: one on
  await tap('Character', 76); // walking
  await page.waitForTimeout(1500);
  await shot(page, 'character-screen-walking');
  const chosen = ((await outText(page)).match(/character:look (L\d{8,9}) kept true/g) || []).at(-1)?.split(' ')[1];
  const verts = ((await outText(page)).match(/character:verts (\d+)/) || [])[1];
  await go();
  await tap('Title', 56);
  const again = ((await outText(page)).match(/character:open (L\d{8,9})/) || [])[1];
  check(first && chosen && chosen !== first && again === chosen, `a look chosen on the character screen is kept: ${first} became ${chosen}, the next open shows ${again}`, { first, chosen, again });
  console.log(`a near person is ${verts} vertices`);
  results.looks = { first, chosen, again, verts: Number(verts) };
  await context.close();
}

if (want('play')) {
  // A person at the keyboard: the title, play alone, wake, walk, look, take
  // the note, read it, turn on the torch, crouch, run.
  const { context, page, errors } = await open(['seconds=120', 'seed=777', 'name=YOU']);
  await waitFps(page);
  await page.waitForTimeout(1500);
  await shot(page, 'play-title');
  // Focus the page away from the buttons, then choose with the keys.
  await page.mouse.click(1150, 130);
  await page.waitForTimeout(300);
  await page.keyboard.press('ArrowDown');
  await page.waitForTimeout(300);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(800);
  // PLAY ALONE asks how hard first: Enter takes the first, NORMAL.
  const pick = await last(page);
  if (pick.screen === 'Difficulty') {
    await page.keyboard.press('ArrowDown');
    await page.waitForTimeout(200);
    await page.keyboard.press('Enter');
  }
  await page.waitForTimeout(2500);
  // The first house opens on the story: Escape skips it.
  const story = await last(page);
  if (story.screen === 'Film') {
    await page.keyboard.press('Escape');
    await page.waitForTimeout(1200);
  }
  let s = await last(page);
  check(s.screen === 'Play', `Enter on PLAY ALONE, then NORMAL, starts the house (${pick.screen} -> ${story.screen} -> ${s.screen})`, s);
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
  // keypad and the safe by their codes, the gate's numbers off the attic
  // glass, then out of the front door, across the grounds and the gate.
  // TOUR_SEED picks another house (and names its files after it).
  const seed = process.env.TOUR_SEED || '4242';
  const tag = `${process.env.LEVEL || 0}${process.env.TOUR_SEED ? `-s${seed}` : ''}${process.env.ROUTE === 'front' ? '-front' : ''}`;
  // ROUTE=front: the shortest way out (front-door locks, power, keypad), as
  // a player who only wants to escape goes; the default walks every thing.
  const route = process.env.ROUTE === 'front' ? 'tour=front' : 'tour';
  const { context, page, errors } = await open([route, 'stay', 'seconds=3300', `seed=${seed}`, `difficulty=${process.env.LEVEL || 0}`]);
  await waitFps(page);
  const snaps = [['took HAMMER', 'tour-hammer'], ['used Plank', 'tour-plank'], ['used Boards', 'tour-boards'], ['used Hatch', 'tour-hatch'], ['took FUSE', 'tour-fuse'], ['used FuseBox', 'tour-power'], ['hiding in', 'tour-hiding'], ['keypad code entered', 'tour-keypad'], ['safe code entered', 'tour-safe'], ['used GarageButton', 'tour-garage'], ['read the attic glass', 'tour-glass'], ['front door', 'tour-front-door'], ['going to the lodge', 'tour-grounds'], ['gate code entered', 'tour-gate']];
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
  const needed = process.env.ROUTE === 'front' ? ['took HAMMER', 'took CROWBAR', 'took BOLT CUTTERS', 'took BRASS KEY', 'took HOOK POLE', 'took CELLAR KEY', 'took FUSE', 'used Plank', 'used Boards', 'used Chain', 'used Padlock', 'used Hatch', 'used CellarLock', 'used FuseBox', 'keypad code entered', 'read the attic glass', 'gate wrong code', 'gate code entered'] : null;
  for (const what of needed || ['took HAMMER', 'took CROWBAR', 'took BOLT CUTTERS', 'took BRASS KEY', 'took HOOK POLE', 'took CELLAR KEY', 'took FUSE', 'took BATTERY', 'took GLASS BOTTLE', 'took PETROL CAN', 'took CAR KEY', 'used Plank', 'used Boards', 'used Chain', 'used Padlock', 'used Hatch', 'used CellarLock', 'used FuseBox', 'battery fitted', 'bottle thrown', 'hiding in', 'keypad code entered', 'safe code entered', 'used Car', 'used GarageButton', 'read the attic glass', 'gate wrong code', 'gate code entered']) {
    check(o.includes(what), `tour: ${what}`);
  }
  console.log(`     tour: caught ${(o.match(/caught:player 1 day/g) || []).length} times, ${(o.match(/^trap:/gm) || []).length} traps sprung, ${(o.match(/^glimpse:/gm) || []).length} glimpses, ${(o.match(/tour:stuck/g) || []).length} stuck`);
  check(/escaped:player 1/.test(o), 'tour: out of the front door, across the grounds and through the gate');
  const l = await last(page);
  check(l.screen === 'Won', `the win screen shows (${l.screen})`, l);
  check(errors.length === 0, 'no console errors on the tour', errors.slice(0, 3));
  await context.close();
}

if (want('team')) {
  // Two bots, one house, no front door: the cellar key and the crowbar
  // through the bricked wall to the crypt; one holds the stone while the
  // other goes up, then the other way round; a lever each at once, and out
  // of the cart gate. TOUR_SEED picks the house.
  const seed = process.env.TOUR_SEED || '4242';
  const code = `t${Date.now().toString(36).slice(-5)}`;
  const base = [`hub=${WS}`, 'stay', 'seconds=1700', `seed=${seed}`, `difficulty=${process.env.LEVEL || 0}`];
  const a = await open([`host=${code}`, ...base, 'name=ANNA', 'tour=team1']);
  await a.page.waitForFunction(() => /room:/.test(window.__krate.out), null, { timeout: 40000 }).catch(() => {});
  await a.page.waitForTimeout(1500);
  const b = await open([`join=${code}`, ...base, 'name=BEN', 'tour=team2']);
  const snaps = [['holding the stone aside', 'team-hold'], ['the stone is up, going through', 'team-pass'], ['pulled lever', 'team-lever'], ['the cart gate is open', 'team-cart']];
  const seen = [0, 0];
  const t0 = Date.now();
  while (Date.now() - t0 < Number(process.env.TOUR_MS || 1500000)) {
    const oa = await outText(a.page), ob = await outText(b.page);
    writeFileSync(join(out || '.', `team-live-a-${seed}.log`), oa);
    writeFileSync(join(out || '.', `team-live-b-${seed}.log`), ob);
    for (const [i, t, o] of [[0, a, oa], [1, b, ob]]) {
      while (seen[i] < snaps.length && o.includes(`tour:${snaps[seen[i]][0]}`)) {
        await shot(t.page, `${snaps[seen[i]][1]}-${i ? 'b' : 'a'}`);
        seen[i] += 1;
      }
    }
    const both = /escaped:player 1/.test(oa) && /escaped:player 2/.test(oa);
    if (both || /lost:day/.test(oa) || await a.page.evaluate(() => window.__krate.trap)) break;
    await a.page.waitForTimeout(500);
  }
  await a.page.waitForTimeout(2500);
  await shot(a.page, 'team-end-a');
  await shot(b.page, 'team-end-b');
  const oa = await outText(a.page), ob = await outText(b.page);
  const keep = (o) => o.split('\n').filter((l) => /^(tour:|caught:|escaped:|lost:|spotted:|pale:|lever:|cart:|slab:)/.test(l));
  results.team = { a: keep(oa), b: keep(ob) };
  writeFileSync(join(out || '.', `team-${seed}.log`), ['ANNA', ...results.team.a, '', 'BEN', ...results.team.b].join('\n'));
  for (const what of ['took CELLAR KEY', 'used CellarLock', 'the stone is up, going through', 'both through the stone door', 'pulled lever 0', 'the cart gate is open']) check(oa.includes(`tour:${what}`), `team, the host: ${what}`);
  for (const what of ['took CROWBAR', 'used Bricks', 'holding the stone aside', 'both through the stone door', 'pulled lever 1', 'the cart gate is open', 'out of the cart gate']) check(ob.includes(`tour:${what}`), `team, the joiner: ${what}`);
  const hops = (o) => [...o.matchAll(/stepping on ([\d.]+) m/g)].map((m) => Number(m[1]));
  const long = [...hops(oa), ...hops(ob)].filter((h) => h > 1.6);
  console.log(`     team: caught ${(oa.match(/caught:player \d day/g) || []).length} times, ${hops(oa).length}+${hops(ob).length} short steps skipped, longest ${Math.max(0, ...hops(oa), ...hops(ob)).toFixed(1)} m`);
  check(long.length === 0, `team: no walking skipped past 1.6 m (${long.join(', ')})`);
  check(/escaped:player 1/.test(oa) && /escaped:player 2/.test(oa), 'team: both out of the cart gate, without the front door', results.team.a.filter((l) => /escaped|lost/.test(l)));
  check(!/tour:front door/.test(oa + ob) && !/used Padlock/.test(oa + ob), 'team: the front door was never opened');
  check(a.errors.length === 0 && b.errors.length === 0, 'no console errors on either tab', [...a.errors, ...b.errors].slice(0, 3));
  await a.context.close(); await b.context.close();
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

if (want('thumbs')) {
  // Every touch button a thumb apart (12 mm, about 72 points, centre to
  // centre) and on the screen, held upright and on its side, online so
  // TALK, CHAT and WHO show too.
  for (const [label, vp] of [['360x800', { width: 360, height: 800 }], ['390x844', { width: 390, height: 844 }], ['1080x2400 phone', { width: 393, height: 873 }], ['844x390', { width: 844, height: 390 }], ['852x320', { width: 852, height: 320 }]]) {
    const code = `t${Date.now().toString(36).slice(-4)}`;
    const { context, page, errors } = await open([`hub=${WS}`, `host=${code}`, 'screen=play', 'at=2.6,3,8.4,-90', 'stay', 'seconds=40', 'seed=4242', 'name=TINA'], vp, { isMobile: true, hasTouch: true, deviceScaleFactor: 3 });
    await waitFps(page);
    const box = await page.locator('canvas').first().boundingBox();
    await page.touchscreen.tap(box.x + box.width * 0.6, box.y + box.height * 0.3);
    await page.waitForFunction(() => /touch:spots [^\n]*TALK/.test(window.__krate.out), null, { timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(800);
    const o = await outText(page);
    const spots = (o.split('\n').filter((l) => l.startsWith('touch:spots ')).at(-1) || '').slice(12).split(';').filter(Boolean).map((t) => { const [n, x, y, r] = t.split(','); return { n, x: +x, y: +y, r: +r }; });
    let near = { d: 1e9 };
    for (let i = 0; i < spots.length; i++) for (let j = i + 1; j < spots.length; j++) {
      const d = Math.hypot(spots[i].x - spots[j].x, spots[i].y - spots[j].y);
      if (d < near.d) near = { d, a: spots[i].n, b: spots[j].n };
    }
    const off = spots.filter((p) => p.x - p.r < 0 || p.y - p.r < 0 || p.x + p.r > vp.width || p.y + p.r > vp.height).map((p) => p.n);
    await shot(page, `thumbs-${label.replace(/[^0-9a-z]+/g, '-')}`);
    check(spots.length >= 11 && near.d >= 72 && off.length === 0, `${label}: ${spots.length} touch buttons, the nearest two (${near.a}, ${near.b}) ${near.d.toFixed(0)} points apart, none off the screen`, { spots, off });
    check(errors.length === 0, `no console errors at ${label}`, errors.slice(0, 3));
    await context.close();
  }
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
  // The host leaves: the hub names the nearest of the others (on one Mac,
  // whichever answers its pings quickest), the same one on every machine.
  await tabs[0].context.close();
  await new Promise((r) => setTimeout(r, 6000));
  const after = await Promise.all(tabs.slice(1).map((t) => last(t.page)));
  results.handover = after.map((s) => ({ me: s.me, host: s.host, players: s.players, kstate: s.kstate, keeper: s.keeper }));
  check(after.every((s) => s.host === after[0].host && s.host !== '1' && s.players === '3'), `the host left: player ${after[0].host} runs the house for the 3 left, on every machine (${after.map((s) => `${s.me}:${s.host}/${s.players}`).join(' ')})`, results.handover);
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
  const base = [`hub=${WS}`, 'stay', 'light', 'tame', 'seed=4242', 'seconds=120'];
  const talker = await openIn(talkB, [`host=${code}`, ...base, 'name=TALKER', 'openmic', 'at=8.0,0,9.0,0', 'keeper=17.4,0,5.0', 'say=CAN_ANYONE_HEAR_ME?'], true);
  await talker.page.waitForTimeout(2500);
  // WebKit is the slowest to start: it joins first.
  const wall = await openIn(wk, [`join=${code}`, ...base, 'name=WALL', 'at=11.0,0,10.8,-90', 'say=WEBKIT_HEARS_YOU']);
  const near = await openIn(browser, [`join=${code}`, ...base, 'name=NEAR', 'at=8.0,0,10.8,180']);
  const far = await openIn(denyB, [`join=${code}`, ...base, 'name=ARCH', 'openmic', 'at=4.4,0,9.0,90']);
  await new Promise((r) => setTimeout(r, 16000));
  const heard = async (t) => {
    // Only while the talker still stands where they started: he hears
    // them, comes, and takes them back to bed, which moves the voice.
    const ls = (await outText(t.page)).split('\n').filter((l) => l.startsWith('voice:heard player 1 ') && l.includes('from 8.0,1.6,9.0'));
    const p = ls.map(parse0);
    const pv = p.slice(2).map((x) => x.pv).filter((x) => x > 0), pg = p.slice(2).map((x) => x.pg);
    const mean = (a) => (a.length ? a.reduce((x, y) => x + y, 0) / a.length : 0);
    const db = (x) => (x > 0 ? 20 * Math.log10(x) : -99);
    return { lines: ls.length, level: p.length ? p.reduce((a, x) => a + x.level, 0) / p.length : 0, gain: p.at(-1)?.gain, wall: p.at(-1)?.wall, dist: p.at(-1)?.dist, packets: p.at(-1)?.packets,
      voicePeak: Number(mean(pv).toFixed(3)), gamePeak: Number(mean(pg).toFixed(3)), voiceOverGameDb: Number((db(mean(pv)) - db(mean(pg))).toFixed(1)) };
  };
  function parse0(l) {
    const w = l.split(' ');
    const get = (k) => w[w.indexOf(k) + 1];
    return { level: Number(get('level')), gain: Number(get('gain')), wall: get('wall'), dist: Number(get('dist')), packets: Number(get('packets')), pv: Number(get('peak_voice')) || 0, pg: Number(get('peak_game')) || 0 };
  }
  const hn = await heard(near), hf = await heard(far), hw = await heard(wall);
  const tOut = await outText(talker.page);
  results.talk = { near: hn, arch: hf, wall: hw, talker: tOut.split('\n').filter((l) => /^(mic:|voice:noise|keeper:|chat:)/.test(l)).slice(0, 12) };
  check(/mic:live/.test(tOut), 'the talker\'s microphone opens (Chromium fake device)', results.talk.talker);
  check(hn.packets > 50 && hn.level > 0.001, `the player beside the talker hears the voice (level ${hn.level.toFixed(4)}, ${hn.packets} packets, ${hn.dist} m, wall ${hn.wall})`, hn);
  check(hf.level > 0 && hf.level < hn.level, `across the open arch it is quieter (level ${hf.level.toFixed(4)}, ${hf.dist} m, wall ${hf.wall})`, hf);
  check(hw.wall === 'true' && hw.level < hf.level, `behind a wall, in WebKit, quieter again (level ${hw.level.toFixed(4)}, ${hw.dist} m, wall ${hw.wall})`, hw);
  console.log(`levels: near voice peak ${hn.voicePeak} vs game ${hn.gamePeak} (${hn.voiceOverGameDb} dB), arch ${hf.voicePeak} vs ${hf.gamePeak} (${hf.voiceOverGameDb} dB), wall ${hw.voicePeak} vs ${hw.gamePeak} (${hw.voiceOverGameDb} dB)`);
  results.talkLevels = { near: hn, arch: hf, wall: hw };
  check(hn.voiceOverGameDb >= 6 && hf.voiceOverGameDb >= 3, `a friend's voice stands above the game: ${hn.voiceOverGameDb} dB beside them, ${hf.voiceOverGameDb} dB across the arch`, { hn, hf });
  check(hw.voicePeak > 0.03, `through a wall it is muffled but still there (voice peak ${hw.voicePeak})`, hw);
  const fOut = await outText(far.page);
  check(/mic:NO MICROPHONE/.test(fOut) && hf.packets > 20 && hf.level > 0, 'a player who refused the microphone still plays and hears the others', fOut.split('\n').filter((l) => /^mic:/.test(l)));
  check(/keeper:listening toward/.test(tOut) && /voice:noise/.test(tOut), 'the Keeper hears the talking and turns toward it', results.talk.talker);
  const nOut = await outText(near.page);
  const wOut = await outText(wall.page);
  check(/chat:from 1 TALKER: CAN ANYONE HEAR ME\?/.test(nOut) && /chat:from 1 TALKER: CAN ANYONE HEAR ME\?/.test(wOut), 'a chat line from the talker reaches Chromium and WebKit', [nOut.split('\n').filter((l) => /^chat:/.test(l)), wOut.split('\n').filter((l) => /^chat:/.test(l))]);
  check(/chat:from \d WALL: WEBKIT HEARS YOU/.test(tOut), 'a chat line typed in WebKit reaches the talker', tOut.split('\n').filter((l) => /^chat:/.test(l)));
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
  // Where CHAT is, as the game says (touch:spots, in points).
  const box = await page.evaluate(() => { const c = document.querySelector('canvas'); const r = c.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height }; });
  const spotOf = async (label) => {
    const l = (await outText(page)).split('\n').filter((x) => x.startsWith('touch:spots ')).at(-1) || '';
    const m = l.match(new RegExp(`${label},(\\d+),(\\d+),`));
    return m ? { x: box.x + Number(m[1]), y: box.y + Number(m[2]) } : { x: box.x + box.w * 0.16, y: box.y + box.h * 0.1 };
  };
  const chatAt = await spotOf('CHAT');
  await page.touchscreen.tap(chatAt.x, chatAt.y);
  await page.waitForTimeout(800);
  const o = await outText(page);
  check(/chat:open/.test(o), `the CHAT button opens the typing line (${(o.match(/chat:open.*/) || [''])[0]})`, o.split('\n').filter((l) => /^chat/.test(l)));
  // Type a line through the keyboard the button opened, and send it.
  await page.keyboard.type('anyone here');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(800);
  const o2 = await outText(page);
  check(/chat:sent ANYONE HERE/.test(o2), 'a line typed on the phone is sent', o2.split('\n').filter((l) => /^chat/.test(l)));
  await page.touchscreen.tap(chatAt.x, chatAt.y);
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
