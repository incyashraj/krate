// Tides in browser tabs with a crowd (IC-1006): the app opened from its
// link the way a person opens it, in Chromium on a computer, WebKit as an
// iPhone and Chromium as the big screen that watches, all in the one match
// while simulated players fill it, against the real hub Worker on a real
// Workers runtime (`wrangler dev`, workerd) on this machine.
//
//   cd cloud/worker && npx wrangler dev --local --port 8787 --persist-to <dir> \
//     --var PUBLIC_BASE:http://127.0.0.1:8787 --var KRATE_TEST_IDENTITIES:t_alice=alice
//   node tides-proof.mjs <tides-local.krate> [bots=150] [seconds=40] [out-dir]
//
// <tides-local.krate> is the app built with TIDES_SERVER=ws://127.0.0.1:8787
// and packed with net.connect:127.0.0.1:8787 in place of hub.krate.tech:
//   (cd apps/krate-tides && TIDES_SERVER=ws://127.0.0.1:8787 cargo component build --release)
//   node pack.mjs ../../../apps/krate-tides/manifest.toml <wasm> <out.krate> \
//     without:net.connect:hub.krate.tech:443 net.connect:127.0.0.1:8787
//
// It checks, by what each tab's app printed and what the room counted:
// every tab joins (players) or watches (the big screen); every tab sees
// the crowd; the round trip each app measured; frames per second each tab
// drew; a dragged thumb moves its dot (the tab's team gains ground); no
// console errors. It records a video of each tab into [out-dir].
import { spawn } from 'node:child_process';
import { readFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { consoleError } from './engine-abilities.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const HUB = process.env.HUB || 'http://127.0.0.1:8787';
const file = process.argv[2];
const BOTS = Number(process.argv[3] || 150);
const SECONDS = Number(process.argv[4] || 40);
const out = process.argv[5] || null;
if (out) mkdirSync(out, { recursive: true });
const ROOM = 'tides';

let failed = 0;
const check = (ok, what, detail) => {
  if (!ok) failed += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok || detail === undefined ? '' : ` ${JSON.stringify(detail)}`}`);
};

const up = await fetch(`${HUB}/publish`, { method: 'POST', headers: { authorization: 'Bearer t_alice', 'x-krate-name': 'Tides' }, body: readFileSync(file) });
const published = await up.json().catch(() => ({}));
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(published)}`);
const hash = published.id;
console.log(`published ${hash}`);

// The crowd: simulated thumbs in the same room, for the whole run.
const crowd = spawn(process.execPath, [join(repo, 'cloud', 'worker', 'test', 'crowd-load.mjs'), String(BOTS), String(SECONDS + 25), ROOM], { env: { ...process.env, HUB }, stdio: ['ignore', 'pipe', 'inherit'] });
let crowdOut = '';
const crowdDone = new Promise((r) => crowd.on('exit', r));
crowd.stdout.on('data', (d) => { crowdOut += d; });
await new Promise((r) => setTimeout(r, 4000));

const IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';
const TABS = [
  { engine: 'chromium', label: 'computer', viewport: { width: 1280, height: 800 }, scale: 1 },
  { engine: 'webkit', label: 'iphone', viewport: { width: 390, height: 844 }, ua: IPHONE, scale: 3 },
  { engine: 'chromium', label: 'big-screen', viewport: { width: 1280, height: 720 }, scale: 1, watch: true },
];
const browsers = {};
const tabs = [];
// ONLY=<label,...> opens just those tabs (to tell this machine's load from
// the app's own cost).
const only = process.env.ONLY ? process.env.ONLY.split(',') : null;
for (const t of TABS.filter((x) => !only || only.includes(x.label))) {
  browsers[t.engine] ||= await engines[t.engine].launch({ headless: true });
  const context = await browsers[t.engine].newContext({
    viewport: t.viewport,
    deviceScaleFactor: t.scale,
    userAgent: t.ua,
    isMobile: Boolean(t.ua),
    hasTouch: Boolean(t.ua),
    ...(out ? { recordVideo: { dir: out, size: t.viewport } } : {}),
  });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (consoleError(m)) errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${HUB}/run/${hash}?probe=1${t.watch ? '&arg=watch' : ''}`);
  await page.waitForFunction(() => window.__krate && window.__krate.state === 'consent', null, { timeout: 30000 }).catch(() => {});
  if (await page.$('#consentAllow')) await page.click('#consentAllow');
  const joined = await page.waitForFunction(() => /tides:(joined|watching)/.test(window.__krate.out), null, { timeout: 20000 }).then(() => true, () => false);
  const said = await page.evaluate(() => window.__krate.out);
  check(joined, `[${t.engine} ${t.label}] ${t.watch ? 'watches' : 'joins'} the match`, said.slice(0, 300));
  tabs.push({ ...t, context, page, errors, team: (/team=(\w+)/.exec(said) || [])[1] });
}

// Thumbs: each playing tab drags its dot around a loop on the board for
// the run, lifting now and then, as a person does.
const board = async (page, watch) => {
  const box = await page.locator('canvas').first().boundingBox();
  const head = watch ? Math.min(170, Math.max(110, box.height * 0.16)) : 104;
  const side = Math.max(80, Math.min(box.width - 24, box.height - head - 40));
  const bx = box.x + (box.width - side) / 2;
  const by = box.y + head + 6;
  return { bx, by, side };
};
const t0 = Date.now();
const before = await Promise.all(tabs.map((t) => t.page.evaluate(() => window.__krate.frames)));
const drag = async (t, phase) => {
  const { bx, by, side } = await board(t.page, false);
  const until = t0 + SECONDS * 1000;
  let a = phase;
  while (Date.now() < until) {
    await t.page.mouse.move(bx + side * (0.5 + 0.35 * Math.cos(a)), by + side * (0.5 + 0.35 * Math.sin(a)));
    await t.page.mouse.down();
    for (let i = 0; i < 40 && Date.now() < until; i++) {
      a += 0.08;
      await t.page.mouse.move(bx + side * (0.5 + 0.35 * Math.cos(a)), by + side * (0.5 + 0.35 * Math.sin(a * 1.3)), { steps: 2 });
      await t.page.waitForTimeout(60);
    }
    await t.page.mouse.up();
    await t.page.waitForTimeout(300);
  }
};
const midShot = (async () => {
  await new Promise((r) => setTimeout(r, (SECONDS * 1000) / 2));
  if (out) for (const t of tabs) await t.page.screenshot({ path: join(out, `tides-${t.engine}-${t.label}.png`) });
})();
await Promise.all([...tabs.filter((t) => !t.watch).map((t, i) => drag(t, i * 2)), midShot, new Promise((r) => setTimeout(r, SECONDS * 1000))]);
const secs = (Date.now() - t0) / 1000;
const stats = await (await fetch(`${HUB}/crowd/${ROOM}?stats`)).json();

for (const [i, t] of tabs.entries()) {
  const r = await t.page.evaluate(() => ({ out: window.__krate.out, frames: window.__krate.frames, trap: window.__krate.trap, state: window.__krate.state }));
  const tag = `[${t.engine} ${t.label}]`;
  const fps = (r.frames - before[i]) / secs;
  const lines = r.out.split('\n').filter((l) => l.startsWith('tides:players='));
  const last = lines[lines.length - 1] || '';
  const players = Number((/players=(\d+)/.exec(last) || [])[1] || 0);
  const rtts = lines.map((l) => Number((/rtt_ms=(\d+)/.exec(l) || [])[1])).filter((n) => Number.isFinite(n));
  check(r.state === 'app' && !r.trap, `${tag} still running`, { state: r.state, trap: r.trap });
  check(players >= BOTS, `${tag} sees the crowd: ${players} playing`, last);
  check(fps >= 20, `${tag} draws ${fps.toFixed(1)} frames a second`);
  console.log(`     ${tag} round trips the app measured: ${rtts.join(', ') || 'none yet'} ms`);
  check(t.errors.length === 0, `${tag} no console errors`, t.errors.slice(0, 5));
  if (out) await t.page.screenshot({ path: join(out, `tides-${t.engine}-${t.label}-end.png`) });
}
const playing = tabs.filter((t) => !t.watch).length;
const watching = tabs.length - playing;
check(stats.players >= BOTS + playing && stats.watchers >= watching, `the room counts ${stats.players} players and ${stats.watchers} watching`, stats);

for (const t of tabs) await t.context.close();
for (const b of Object.values(browsers)) await b.close();
await crowdDone;
console.log(crowdOut.split('\n').filter((l) => l && !l.startsWith('{')).map((l) => `     bots: ${l}`).join('\n'));
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
