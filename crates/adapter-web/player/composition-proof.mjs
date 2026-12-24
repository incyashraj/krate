// Words typed through an input method in the tab (IC-1020): opened the way a
// person opens a shared link, against the hub Worker itself running here in
// Node, and the Player in cloud/worker/player-dist
// (scripts/build-web-player.sh).
//
//   node --experimental-wasm-modules composition-proof.mjs [shot-dir]
//
// The app is the desktop's probe, apps/krate-composition-probe: a title in
// Krate's own text field, and a note the app draws. Chromium composes on
// command (DevTools' Input.imeSetComposition), which goes through the same
// composition events a Japanese keyboard sends. It checks:
//   (a) the title: the word is on screen while composed, the chosen word is
//       typed once, and the letters before it as before;
//   (b) the note: the app reads the word and the part being chosen, in
//       bytes, and hears the chosen word once;
//   (c) the page's hidden field, where the browser opens its list of
//       choices, sits at the note's caret and moves with it;
//   (d) a click elsewhere in the note takes the word as it stands, once, and
//       the next word composes there; a click on the title composes there;
//   (e) plain typing, a key held down, Backspace and a Cmd shortcut arrive
//       in the note as they did;
//   (f) no console errors.
// A real keyboard's own list of choices is for a person to look at.
// PLAYWRIGHT_MODULE and CHROMIUM may point at a playwright and a browser
// already on the machine.
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, worker } from '../../../cloud/worker/test/org-tools.mjs';
import { consoleError } from './engine-abilities.mjs';
import { packKrate } from './pack.mjs';

const engines = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = join(repo, 'cloud', 'worker', 'player-dist');
const shots = process.argv[2] || null;
const port = 8973;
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

const manifest = readFileSync(join(repo, 'apps', 'krate-composition-probe', 'manifest.toml'), 'utf8');
const wasm = readFileSync(join(repo, 'crates', 'cli', 'tests', 'fixtures', 'composition-probe.wasm'));
const up = await call(env, 'alice', 'POST', '/publish', { bytes: new Uint8Array(packKrate(manifest, wasm, [])) });
if (up.status !== 200) throw new Error(`publish: ${up.status} ${JSON.stringify(up.body)}`);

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
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` ${JSON.stringify(detail)}`}`);
};

const browser = await engines.chromium.launch({
  headless: true,
  ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}),
});
const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, extraHTTPHeaders: { 'cf-connecting-ip': '10.9.0.1' } });
const page = await context.newPage();
const errors = [];
page.on('console', (m) => { if (consoleError(m)) errors.push(`${m.text()} @${JSON.stringify(m.location())}`); });
page.on('pageerror', (e) => errors.push(String(e)));
await page.goto(`${base}/run/${up.body.id}?probe=1`);
await page.waitForFunction(() => window.__krate && (window.__krate.state === 'consent' || window.__krate.state === 'app'), null, { timeout: 30000 });
if (await page.evaluate(() => window.__krate.state) === 'consent') await page.click('#consentAllow');
await page.waitForFunction(() => window.__krate.state === 'app', null, { timeout: 30000 });
await page.waitForTimeout(500);

const cdp = await context.newCDPSession(page);
const compose = (text, start = text.length, end = start) => cdp.send('Input.imeSetComposition', { text, selectionStart: start, selectionEnd: end });
const commit = (text) => cdp.send('Input.insertText', { text });
// The app's window, 480 by 300 in its own pixels, as the page shows it.
const at = async (x, y) => {
  const box = await page.locator('canvas').first().boundingBox();
  return [box.x + (x / 480) * box.width, box.y + (y / 300) * box.height];
};
const press = async (x, y) => { await page.mouse.click(...await at(x, y)); await page.waitForTimeout(250); };
let read = 0;
const heard = async () => {
  await page.waitForTimeout(350);
  const lines = await page.evaluate(() => window.__krate.out.split('\n').filter(Boolean));
  const fresh = lines.slice(read);
  read = lines.length;
  return fresh;
};
const picture = () => page.locator('canvas').first().screenshot();
const shot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `composition-${name}.png`) }); };
const field = () => page.evaluate(() => { const r = document.getElementById('ime').getBoundingClientRect(); return { x: r.left, y: r.top, focused: document.activeElement === document.getElementById('ime') }; });
const same = (got, want, what) => check(JSON.stringify(got) === JSON.stringify(want), what, got);

// ---------------------------------------------------------- (a) the title
await press(240, 34);
await page.keyboard.type('ab');
await heard();
const before = await picture();
await compose('にほ');
await page.waitForTimeout(300);
await shot('title');
check(!before.equals(await picture()), 'title: the word is on screen while it is composed');
await commit('日本');
const title = await heard();
const kept = title.reduce((text, line) => (line === 'key:Backspace' ? Array.from(text).slice(0, -1).join('') : line.startsWith('typed title:') ? text + line.slice(12) : text), 'ab');
check(kept === 'ab日本', 'title: the chosen word is in the field once, after the letters', { kept, title });

// ----------------------------------------------------------- (b) the note
await press(240, 180);
await heard();
await page.keyboard.type('a');
same(await heard(), ['typed note:a'], 'note: a letter is typed as before');
const caret = await field();
check(caret.focused, 'note: the page types into its hidden field', caret);
await compose('にほ', 1, 2);
await shot('note');
same(await heard(), ['composing:にほ [3-6]'], 'note: the app reads the word and the part being chosen, in bytes');
await compose('日本', 0, 2);
same(await heard(), ['composing:日本 [0-6]'], 'note: and the word as it changes');
await commit('日本');
{
  const lines = await heard();
  same(lines.filter((l) => l.startsWith('typed')), ['typed note:日本'], 'note: the chosen word is typed once');
  check(lines.includes('composing:') && !lines.some((l) => l.startsWith('key:')), 'note: the word is gone, and no key came with it', lines);
}

// ------------------------------------------- (c) where the list opens
{
  const after = await field();
  const [x0, y0] = await at(34, 80);
  check(Math.abs(caret.y - y0) < 24 && caret.x >= x0 - 4 && caret.x < x0 + 40, "the hidden field sits at the note's caret", { caret, x0, y0 });
  check(after.x > caret.x + 20 && Math.abs(after.y - caret.y) < 1, 'and moves along the line with it', { caret, after });
}

// ------------------------------------------------- (d) a click elsewhere
await compose('ご');
await heard();
await press(300, 220);
{
  // The browser ends the word as the press takes the focus, so it comes as
  // typed text just before the press; `finish` then has nothing left.
  const lines = await heard();
  check(lines.includes('note:a日本ご') && lines.filter((l) => l.startsWith('typed')).length <= 1, 'a click takes the word as it stands, once, before the click', lines);
}
await page.keyboard.type('b');
same(await heard(), ['typed note:b'], 'and typing goes on after it');
check((await field()).focused, 'the page still types into its hidden field', await field());
await compose('ほ');
same(await heard(), ['composing:ほ [3-3]'], 'and so does composing');
await commit('保');
same((await heard()).filter((l) => l.startsWith('typed')), ['typed note:保'], 'and choosing');

// ------------------------------------------------------- (e) plain typing
await page.keyboard.down('w');
await page.keyboard.down('w');
await page.keyboard.down('w');
await page.keyboard.up('w');
same(await heard(), ['typed note:w', 'typed note:w', 'typed note:w'], 'a key held down repeats');
await page.keyboard.press('Backspace');
same(await heard(), ['key:Backspace'], 'Backspace is a key');
await page.keyboard.press('Enter');
same(await heard(), ['key:Enter'], 'Enter is a key');
await page.keyboard.press('Control+a');
same((await heard()).filter((l) => l !== 'key:Control'), ['key:a'], 'a shortcut is a key and types nothing');

// --------------------------------------------- from the note to the title
// A quick click: down and up before the app can answer, so its `stop` for
// the note comes after the click has already chosen the title.
{
  const [x, y] = await at(240, 34);
  await page.evaluate(([clientX, clientY]) => {
    const canvas = document.elementFromPoint(clientX, clientY);
    const how = { clientX, clientY, pointerId: 1, pointerType: 'mouse', isPrimary: true, bubbles: true, cancelable: true };
    canvas.dispatchEvent(new PointerEvent('pointerdown', { ...how, buttons: 1 }));
    canvas.dispatchEvent(new PointerEvent('pointerup', how));
  }, [x, y]);
}
await heard();
// Looked at before composing: DevTools' composing focuses a field itself.
check((await field()).focused, 'a click on the title leaves the hidden field the keyboard', await field());
await compose('え');
await commit('絵');
same((await heard()).filter((l) => l.startsWith('typed')).slice(-1), ['typed title:絵'], 'and a word composes there');

check(errors.length === 0, 'no console errors', errors);
await browser.close();
server.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
