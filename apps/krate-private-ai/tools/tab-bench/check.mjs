// node check.mjs MODEL_PARTS_DIR "text" : the app's tokens for the text, and
// the engine's top five next tokens after them (compare with a reference).
import { readFileSync } from 'node:fs';
const [dir, text] = process.argv.slice(2);
const { instance } = await WebAssembly.instantiate(readFileSync(new URL('./target/wasm32-unknown-unknown/release/private_ai_tab_bench.wasm', import.meta.url)), {});
const w = instance.exports;
const parts = Number(readFileSync(`${dir}/model.index`, 'utf8').trim());
const bufs = []; let total = 0;
for (let i = 0; i < parts; i++) { const b = readFileSync(`${dir}/model.${String(i).padStart(3, '0')}`); bufs.push(b); total += b.length; }
const p = w.buf(total); let at = p;
for (const b of bufs) { new Uint8Array(w.memory.buffer, at, b.length).set(b); at += b.length; }
if (w.load(p, total, 1) !== 0) throw new Error('load failed');
const tb = new TextEncoder().encode(text); const tp = w.buf(tb.length); new Uint8Array(w.memory.buffer, tp, tb.length).set(tb);
const out = w.buf(4 * 4096); const n = w.encode(tp, tb.length, out, 4096);
const ids = Array.from(new Uint32Array(w.memory.buffer, out, n));
console.log('ids', ids.join(' '));
const t0 = performance.now(); w.feed(out, n); const dt = performance.now() - t0;
const lg = new Float32Array(w.memory.buffer, w.logits(), 151936);
const top = Array.from(lg.keys()).sort((a, b) => lg[b] - lg[a]).slice(0, 5);
console.log('top5', top.map((t) => [t, +lg[t].toFixed(3)]));
console.log(`fed ${n} tokens in ${(dt / 1000).toFixed(2)} s (${(n / (dt / 1000)).toFixed(1)} tok/s, node, one thread)`);
