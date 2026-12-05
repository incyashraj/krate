# Private AI

A chat with a language model that runs on the device, inside one Krate app
that has no network access (IC-1007). Its consent card asks for one thing,
"use up to 1 GB of memory"; the component imports no `krate:net` interface
at all, so there is no code path that could send a word anywhere. It answers
in airplane mode.

## The model

Qwen3-0.6B by the Qwen team, Alibaba Cloud, Apache-2.0 (checked on the model
card and its LICENSE file, revision
`c1899de289a04d12100db370d81485cdf75e47ca`, `model.safetensors` SHA-256
`f47f71177f32bcd101b7573ec9171e6a57f4f4d31148d38e382306f42996874b`). The
licence text and a notice of the conversion ship inside the bundle
(`assets/QWEN3-LICENSE.txt`, `assets/NOTICE.txt`).

`tools/convert.py` turns the checkpoint into the app's own format: weights
in 8-bit blocks of 32 with one f16 scale each, the tokenizer's bytes and
merges, split into 48 MiB parts (`assets/model.000` ... and `model.index`),
636,596,884 bytes in all. The parts are not in git; make them with
`tools/pack.sh`.

## The engine

Written for this app, `no_std`, about 900 lines: `model.rs` (Qwen3 one token
at a time, bf16 attention cache of 2048 tokens), `kernels.rs` (8-bit matrix
times vector on WebAssembly SIMD, `i32x4.dot_i16x8_s`), `tokenizer.rs`
(byte-level BPE with a hand-written matcher for Qwen's pre-tokenizer regex)
and `letters.rs` (the Unicode letter table that regex means by `\p{L}`).

Checked against independent maths: for "The capital of France is" the
tokens equal Qwen's (785 6722 315 9625 374) and the top next token is
" Paris" at logit 17.61, against 17.50 from a float32 NumPy forward pass of
the original weights, with the same runners-up.

Sampling is temperature 0.7, top 20, top-p 0.5 (see `Sampler` for why not
Qwen's 0.8). Questions run in Qwen3's non-thinking mode.

## Measured (2026-12-05, Apple M4, 16 GB, one thread)

- Native in Krate: 28-32 tokens/s (median 30.4) with the machine quiet;
  first word after 0.51-0.64 s for a 21-25 token question; model loaded in
  0.25 s; 911 MB of memory in use.
- In a browser tab, the same engine (`tools/tab-bench`): Chromium 156
  23.3 tokens/s when quiet, 13.7 under load; WebKit (Safari 26.6 engine,
  headless, background priority) 11-17 tokens/s; 912 MB of tab memory.
- 4-bit was tried and dropped: 339 MB but no faster (27 tokens/s, the kernel
  is compute-bound) and visibly worse ("The capital of Australia is Sydney").
- Sizes: code 175 KB; bundle 599,487,722 bytes.

Other sessions were building on the same machine; every figure moved with
the load, and the quiet-machine ones are the fair ones.

## Running it

```
tools/pack.sh ~/path/to/Qwen3-0.6B private-ai.krate /path/to/krate
krate run private-ai.krate
```

`krate run ... -- "ask=<question>"` answers one question and prints
`answer: tokens=... first_token_s=... tokens_per_s=...`; add `final-frame`
with `--shoot` to picture the finished conversation. `krate-check.toml`
asks a question and a follow-up that only makes sense if the first answer
was remembered.

Known limits, in BUGS.md: a tab cannot open it yet (K-1391, files over
16 MB), its bundle is packed without source until K-1394 is fixed, and it
takes ~6 s to unzip on open (K-1395).
