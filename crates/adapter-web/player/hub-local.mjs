// The real hub Worker, on this machine, for the Player proofs (IC-956).
//
// cloud/worker/src/index.js itself -- the publish door, /a/<hash>/web, the
// Player page and its headers, the organisation checks -- run in Node over
// in-memory KV and R2 and the real Org Durable Object (the worker tests'
// own stand-ins, cloud/worker/test/org-tools.mjs), with the Player's files
// from cloud/worker/player-dist as its ASSETS. Nothing reaches GitHub: a
// token gho_<login> stands for that GitHub user, as in the worker tests.
//
//   node --experimental-wasm-modules hub-local.mjs <port> <seed.json>
//
// <seed.json> lists bundles to publish ({ who, file }) and is answered on
// stdout with each one's hash once the hub is listening.
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, normalize } from 'node:path';
import { orgEnv, call, acme, worker } from '../../../cloud/worker/test/org-tools.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const repo = join(here, '..', '..', '..');
const dist = join(repo, 'cloud', 'worker', 'player-dist');
const port = Number(process.argv[2] || 8911);
const seed = process.argv[3] ? JSON.parse(readFileSync(process.argv[3], 'utf8')) : { publish: [] };
const base = `http://127.0.0.1:${port}`;

// LOCAL_MAIL=<file>: the hub's mail is caught here, never sent. Each
// message's first link is appended to <file>, so a proof can follow an
// emailed sign-in link the way a person would.
const mailFile = process.env.LOCAL_MAIL || '';
if (mailFile) {
  const { appendFileSync } = await import('node:fs');
  const realFetch = globalThis.fetch;
  globalThis.fetch = async (input, init = {}) => {
    const url = String((input && input.url) || input);
    if (url !== 'https://api.resend.com/emails') return realFetch(input, init);
    const sent = JSON.parse(init.body || '{}');
    const link = (String(sent.text || '').match(/https?:\/\/\S+/) || [''])[0];
    appendFileSync(mailFile, `${link}\n`);
    // A phone sign-in's mail also carries a six-digit code (IC-1015).
    const code = (String(sent.subject || '').match(/^(\d{6}) is your Krate sign-in code$/) || [])[1];
    if (code) appendFileSync(mailFile, `code ${code}\n`);
    console.log(`mail: caught "${sent.subject}"`);
    return new Response(JSON.stringify({ id: 'caught' }), { headers: { 'content-type': 'application/json' } });
  };
}

const env = orgEnv({
  PUBLIC_BASE: base,
  SITE_BASE: 'https://krate.tech',
  ...(mailFile ? { RESEND_API_KEY: 'caught-locally' } : {}),
  // LOCAL_WAYS=1: say GitHub and Apple are on, as the live hub does, so a
  // sign-in screen shows every button. Neither finishes locally.
  ...(process.env.LOCAL_WAYS ? { GITHUB_CLIENT_SECRET: 'local', APPLE_CLIENT_ID: 'tech.krate.signin' } : {}),
  ASSETS: {
    async fetch(request) {
      const name = normalize(new URL(request.url).pathname).replace(/^\/+/, '');
      if (name.includes('..')) return new Response('no', { status: 404 });
      try { return new Response(await readFile(join(dist, name))); } catch { return new Response('not found', { status: 404 }); }
    },
  },
});

const answers = {};
async function seedHub() {
  for (const p of seed.publish || []) {
    const bytes = new Uint8Array(readFileSync(p.file));
    // `listing` is the declaration a publish screen sends (IC-1015), so a
    // seeded app can be on the phones' index.
    const headers = { 'x-krate-name': p.name || '', 'x-krate-encoding': 'uri' };
    if (p.listing) headers['x-krate-listing'] = encodeURIComponent(JSON.stringify(p.listing));
    const res = await call(env, p.who || 'alice', 'POST', '/publish', { bytes, headers });
    answers[p.label] = { status: res.status, id: res.body && res.body.id, body: res.status === 200 ? undefined : res.body };
    // `shot` / `icon`: a PNG for the app's picture and icon, put the way
    // the publisher's own Studio puts them.
    for (const kind of ['shot', 'icon']) {
      if (!p[kind] || res.status !== 200) continue;
      const put = await call(env, p.who || 'alice', 'POST', `/${kind}/${res.body.id}`, { bytes: new Uint8Array(readFileSync(p[kind])) });
      answers[p.label][kind] = put.status;
    }
  }
  // Bytes placed in the store directly, as a compromised store would hold
  // them: the door never saw them, so only the tab's own checks stand.
  for (const p of seed.inject || []) {
    const bytes = new Uint8Array(readFileSync(p.file));
    const sha = async (b) => [...new Uint8Array(await crypto.subtle.digest('SHA-256', b))].map((x) => x.toString(16).padStart(2, '0')).join('');
    const key = p.underFile ? await sha(new Uint8Array(readFileSync(p.underFile))) : await sha(bytes);
    await env.BUNDLES.put(key, bytes);
    answers[p.label] = { status: 200, id: key };
  }
  if (seed.org) {
    await acme(env);
    const up = await call(env, 'carol', 'POST', '/orgs/acme/candidates', { bytes: new Uint8Array(readFileSync(seed.org.file)) });
    const ok = await call(env, 'bob', 'POST', `/orgs/acme/candidates/${up.body.digest}/approve`);
    answers.org = { status: ok.status, id: up.body.digest };
  }
}

http.createServer(async (req, res) => {
  const chunks = [];
  // A request the browser abandons as the proof closes it ends "aborted";
  // uncaught, that ended the whole proof after every check had passed.
  try { for await (const c of req) chunks.push(c); } catch { return; }
  const body = chunks.length ? Buffer.concat(chunks) : undefined;
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) headers.set(k, Array.isArray(v) ? v.join(', ') : v);
  const request = new Request(base + req.url, { method: req.method, headers, body: req.method === 'GET' || req.method === 'HEAD' ? undefined : body });
  // GALLERY_PICKS=<file>: the store's "Start here" (id prefixes, comma
  // separated), read on every request so picks can follow what was published.
  if (process.env.GALLERY_PICKS) {
    try { env.GALLERY_PICKS = readFileSync(process.env.GALLERY_PICKS, 'utf8').trim(); } catch { env.GALLERY_PICKS = ''; }
  }
  let answer;
  try { answer = await worker.fetch(request, env, { waitUntil() {} }); } catch (e) { answer = new Response(String(e && e.stack), { status: 500 }); }
  const out = {};
  answer.headers.forEach((v, k) => { out[k] = v; });
  // No caching between proof runs: each cold start is cold.
  if (!/^\/player\//.test(req.url)) out['cache-control'] = out['cache-control'] || 'no-store';
  if (process.env.NO_CACHE) out['cache-control'] = 'no-store';
  res.writeHead(answer.status, out);
  res.end(Buffer.from(await answer.arrayBuffer()));
}).listen(port, '127.0.0.1', async () => {
  await seedHub();
  console.log(JSON.stringify({ base, answers }));
});
