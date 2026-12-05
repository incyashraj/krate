// node quality.mjs MODEL_DIR : how often the app's sampling gets known facts
// right, per temperature (each question asked with several seeds).
import { readFileSync } from 'node:fs';
const dir = process.argv[2];
const { instance } = await WebAssembly.instantiate(readFileSync(new URL('./target/wasm32-unknown-unknown/release/private_ai_tab_bench.wasm', import.meta.url)), {});
const w = instance.exports;
const parts = Number(readFileSync(`${dir}/model.index`, 'utf8').trim());
const bufs = []; let total = 0;
for (let i = 0; i < parts; i++) { const b = readFileSync(`${dir}/model.${String(i).padStart(3, '0')}`); bufs.push(b); total += b.length; }
const p = w.buf(total); let at = p;
for (const b of bufs) { new Uint8Array(w.memory.buffer, at, b.length).set(b); at += b.length; }
w.load(p, total, 1);
const qs = [
  ['What is the capital of Australia? Answer in one sentence.', /Canberra/],
  ['What is the capital of Canada? Answer in one sentence.', /Ottawa/],
  ['How many legs does a spider have? Answer in one sentence.', /eight|8/i],
  ['Who wrote Romeo and Juliet? Answer in one sentence.', /Shakespeare/],
  ['What is 12 times 12? Answer in one sentence.', /144/],
];
const dec = new TextDecoder();
function answer(q) {
  const qb = new TextEncoder().encode(q); const qp = w.buf(qb.length);
  new Uint8Array(w.memory.buffer, qp, qb.length).set(qb);
  w.ask(qp, qb.length); w.prefill();
  const bytes = [];
  for (let i = 0; i < 40; i++) { const t = w.next(); if (t === 0xffffffff) break; bytes.push(...new Uint8Array(w.memory.buffer, w.token_ptr(t), w.token_len(t))); }
  return dec.decode(new Uint8Array(bytes));
}
for (const [temp, topP] of (process.argv[3] ? JSON.parse(process.argv[3]) : [[0.7, 0.8], [0.3, 0.8], [0.01, 0.01]])) {
  let right = 0, n = 0; const wrong = [];
  for (const [q, re] of qs) for (let seed = 1; seed <= 6; seed++) {
    w.set_sampling(temp, topP, seed); const a = answer(q); n++;
    if (re.test(a)) right++; else wrong.push(a.slice(0, 60).replace(/\n/g, ' '));
  }
  console.log(`temperature ${temp} top_p ${topP}: ${right}/${n} right`, wrong.slice(0, 3));
}
