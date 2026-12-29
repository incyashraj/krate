#!/usr/bin/env node
// docs/landing/kit/measure.js: Google Analytics loads only after a yes, and
// only on the pages it lists. Runs the real file against a small stand-in for
// the browser and watches for any request it would make.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const code = readFileSync(new URL('../docs/landing/kit/measure.js', import.meta.url), 'utf8');

function open(address, { said = null, gpc = false, cookies = '', broken = false, tall = 800 } = {}) {
  const url = new URL(address, 'https://krate.tech');
  const store = new Map(said ? [['krate-measure', said]] : []);
  const seen = { loads: [], box: null, cleared: [], reloaded: 0, store };
  const element = tag => {
    const el = { tag, children: [], dataset: {}, listeners: {}, setAttribute() {}, appendChild(c) { this.children.push(c); },
      addEventListener(n, f) { this.listeners[n] = f; }, remove() { if (seen.box === el) seen.box = null; } };
    return el;
  };
  const document = {
    createElement: element, getElementById: () => null, querySelectorAll: () => [],
    head: { appendChild(e) { if (e.tag === 'script') seen.loads.push(e.src); } },
    body: { appendChild(e) { seen.box = e; } },
    get cookie() { return cookies; }, set cookie(v) { seen.cleared.push(v.split('=')[0]); },
  };
  const localStorage = {
    getItem(k) { if (broken) throw new Error('blocked'); return store.get(k) ?? null; },
    setItem(k, v) { if (broken) throw new Error('blocked'); store.set(k, v); },
  };
  const window = {};
  runInNewContext(code, { innerHeight: tall, addEventListener(n, f) { seen.scroll = f; }, window, document, localStorage, URLSearchParams, navigator: { globalPrivacyControl: gpc },
    location: { pathname: url.pathname, search: url.search, hash: url.hash, hostname: url.hostname, reload() { seen.reloaded++; } } });
  seen.press = a => seen.box.listeners.click({ target: { closest: () => ({ dataset: { a } }) } });
  seen.layer = () => (window.dataLayer || []).map(x => (typeof x.length === 'number' ? Array.from(x) : x));
  return seen;
}

// Before an answer: asked, and nothing contacted.
let p = open('/');
assert.ok(p.box, 'the homepage asks');
assert.deepEqual(p.loads, [], 'nothing loads before the answer');

// Yes: the tag loads once, with ads denied first.
p.press('yes');
assert.deepEqual(p.loads, ['https://www.googletagmanager.com/gtm.js?id=GTM-PG9Q3H8C']);
assert.equal(p.box, null, 'the box goes away');
assert.equal(p.store.get('krate-measure'), 'yes');
const first = JSON.parse(JSON.stringify(p.layer()[0]));
assert.deepEqual(first.slice(0, 2), ['consent', 'default'], 'consent is set before anything else');
assert.deepEqual(first[2], { analytics_storage: 'granted', ad_storage: 'denied', ad_user_data: 'denied', ad_personalization: 'denied' });

// No: remembered, nothing loads, and what Google had set is removed.
p = open('/', { cookies: '_ga=1; _ga_ABC=2; other=3' });
p.press('no');
assert.deepEqual(p.loads, []);
assert.equal(p.store.get('krate-measure'), 'no');
assert.ok(p.cleared.includes('_ga') && p.cleared.includes('_ga_ABC') && !p.cleared.includes('other'));

// A very short screen: asked once the reader moves, so no button is covered.
p = open('/', { tall: 568 }); assert.equal(p.box, null); p.scroll(); assert.ok(p.box); assert.deepEqual(p.loads, []);

// Next visits: no question, and the answer holds.
p = open('/', { said: 'yes' }); assert.equal(p.box, null); assert.equal(p.loads.length, 1);
p = open('/', { said: 'no' }); assert.equal(p.box, null); assert.equal(p.loads.length, 0);

// A browser that already refuses, or that cannot remember an answer, is left alone.
for (const how of [{ gpc: true }, { gpc: true, said: 'yes' }, { broken: true }]) {
  p = open('/', how); assert.equal(p.box, null); assert.equal(p.loads.length, 0);
}

// Pages it reads.
for (const a of ['/', '/download/', '/cloud/', '/docs/quickstart.html', '/krate-vs-electron.html', '/?utm_source=x&via=home', '/faq/#install']) {
  assert.equal(open(a, { said: 'yes' }).loads.length, 1, `${a} is counted after a yes`);
}
// Pages it must never run on, even after a yes elsewhere.
for (const a of ['/login/', '/login/done/', '/account/', '/app/', '/org/', '/orgs/', '/join/', '/open/', '/make/', '/fundraising/', '/cofounders',
  '/cloud/app/', '/support/', '/contact/', '/?token=abc', '/#krate_tok=abc', '/docs/?email=a']) {
  const q = open(a, { said: 'yes' }); assert.equal(q.loads.length, 0, `${a} never loads Google`);
  assert.equal(open(a).box, null, `${a} never asks`);
}
console.log('ok  Google Analytics loads only after a yes, and only on public pages');
