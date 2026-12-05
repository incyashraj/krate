//! Qwen3, one token at a time, from the bytes `tools/convert.py` writes.

use alloc::vec;
use alloc::vec::Vec;

use crate::kernels::*;
use crate::tokenizer::Tokenizer;

pub struct Config {
    pub bits: u32,
    pub vocab: usize,
    pub hidden: usize,
    pub inter: usize,
    pub layers: usize,
    pub heads: usize,
    pub kv_heads: usize,
    pub head_dim: usize,
    pub rope_theta: f32,
    pub eps: f32,
    pub end_of_text: u32,
    pub im_start: u32,
    pub im_end: u32,
    pub think: u32,
    pub think_end: u32,
}

struct Layer {
    attn_norm: Vec<f32>,
    q: QMat,
    k: QMat,
    v: QMat,
    o: QMat,
    q_norm: Vec<f32>,
    k_norm: Vec<f32>,
    ffn_norm: Vec<f32>,
    gate: QMat,
    up: QMat,
    down: QMat,
}

pub struct Model {
    pub cfg: Config,
    pub tok: Tokenizer,
    layers: Vec<Layer>,
    norm: Vec<f32>,
    /// The embedding table, also the output head (Qwen3-0.6B ties them).
    emb: QMat,
}

struct Reader {
    buf: &'static [u8],
    at: usize,
}

impl Reader {
    fn bytes(&mut self, n: usize) -> Result<&'static [u8], &'static str> {
        let s = self
            .buf
            .get(self.at..self.at + n)
            .ok_or("the model file is cut short")?;
        self.at += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, &'static str> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Result<f32, &'static str> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn align(&mut self) {
        self.at = (self.at + 15) & !15;
    }
    fn norm(&mut self) -> Result<Vec<f32>, &'static str> {
        let n = self.u32()? as usize;
        self.align();
        let b = self.bytes(n * 4)?;
        self.align();
        Ok(b.chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect())
    }
    fn mat(&mut self, bits: u32) -> Result<QMat, &'static str> {
        let rows = self.u32()? as usize;
        let cols = self.u32()? as usize;
        self.align();
        let data = self.bytes(rows * cols * bits as usize / 8)?;
        self.align();
        let s = self.bytes(rows * cols / QK * 2)?;
        self.align();
        let scales = s
            .chunks_exact(2)
            .map(|c| f16_to_f32(u16::from_le_bytes([c[0], c[1]])))
            .collect();
        Ok(QMat {
            rows,
            cols,
            bits,
            data,
            scales,
        })
    }
}

impl Model {
    pub fn load(buf: &'static [u8]) -> Result<Model, &'static str> {
        let mut r = Reader { buf, at: 0 };
        if r.bytes(4)? != b"KRLM" {
            return Err("this is not a model file");
        }
        if r.u32()? != 1 {
            return Err("the model file is a newer version");
        }
        let bits = r.u32()?;
        let cfg = Config {
            bits,
            vocab: r.u32()? as usize,
            hidden: r.u32()? as usize,
            inter: r.u32()? as usize,
            layers: r.u32()? as usize,
            heads: r.u32()? as usize,
            kv_heads: r.u32()? as usize,
            head_dim: r.u32()? as usize,
            rope_theta: r.f32()?,
            eps: r.f32()?,
            end_of_text: r.u32()?,
            im_start: r.u32()?,
            im_end: r.u32()?,
            think: r.u32()?,
            think_end: r.u32()?,
        };
        let n_tokens = r.u32()? as usize;
        let mut tokens = Vec::with_capacity(n_tokens);
        for _ in 0..n_tokens {
            let len = r.bytes(2)?;
            let len = u16::from_le_bytes([len[0], len[1]]) as usize;
            tokens.push(r.bytes(len)?);
        }
        let n_merges = r.u32()? as usize;
        let m = r.bytes(n_merges * 12)?;
        let triples: Vec<u32> = m
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let tok = Tokenizer::new(tokens, &triples);
        r.align();
        let mut layers = Vec::with_capacity(cfg.layers);
        for _ in 0..cfg.layers {
            layers.push(Layer {
                attn_norm: r.norm()?,
                q: r.mat(bits)?,
                k: r.mat(bits)?,
                v: r.mat(bits)?,
                o: r.mat(bits)?,
                q_norm: r.norm()?,
                k_norm: r.norm()?,
                ffn_norm: r.norm()?,
                gate: r.mat(bits)?,
                up: r.mat(bits)?,
                down: r.mat(bits)?,
            });
        }
        let norm = r.norm()?;
        let emb = r.mat(bits)?;
        if r.bytes(4)? != b"KEND" {
            return Err("the model file does not end where it should");
        }
        Ok(Model {
            cfg,
            tok,
            layers,
            norm,
            emb,
        })
    }
}

/// One conversation's working memory: the attention cache and scratch.
pub struct Session {
    pub pos: usize,
    pub ctx: usize,
    k_cache: Vec<Vec<u16>>,
    v_cache: Vec<Vec<u16>>,
    x: Vec<f32>,
    xn: Vec<f32>,
    xq: QVec,
    q: Vec<f32>,
    k: Vec<f32>,
    v: Vec<f32>,
    att: Vec<f32>,
    att_out: Vec<f32>,
    aq: QVec,
    proj: Vec<f32>,
    gate: Vec<f32>,
    up: Vec<f32>,
    hq: QVec,
    pub logits: Vec<f32>,
    inv_freq: Vec<f32>,
}

impl Session {
    pub fn new(m: &Model, ctx: usize) -> Session {
        let c = &m.cfg;
        let kv = c.kv_heads * c.head_dim;
        let qd = c.heads * c.head_dim;
        let half = c.head_dim / 2;
        Session {
            pos: 0,
            ctx,
            k_cache: (0..c.layers).map(|_| vec![0u16; ctx * kv]).collect(),
            v_cache: (0..c.layers).map(|_| vec![0u16; ctx * kv]).collect(),
            x: vec![0.0; c.hidden],
            xn: vec![0.0; c.hidden],
            xq: QVec::new(c.hidden),
            q: vec![0.0; qd],
            k: vec![0.0; kv],
            v: vec![0.0; kv],
            att: vec![0.0; ctx],
            att_out: vec![0.0; qd],
            aq: QVec::new(qd),
            proj: vec![0.0; c.hidden],
            gate: vec![0.0; c.inter],
            up: vec![0.0; c.inter],
            hq: QVec::new(c.inter),
            logits: vec![0.0; c.vocab],
            inv_freq: (0..half)
                .map(|i| 1.0 / libm::powf(c.rope_theta, (2 * i) as f32 / c.head_dim as f32))
                .collect(),
        }
    }

    pub fn reset(&mut self) {
        self.pos = 0;
    }

    /// Feed one token at the next position. With `logits` the output head
    /// runs too (it is a quarter of the work, so a prompt skips it until its
    /// last token).
    pub fn step(&mut self, m: &Model, token: u32, logits: bool) {
        let c = &m.cfg;
        let hd = c.head_dim;
        let half = hd / 2;
        let kv = c.kv_heads * hd;
        let group = c.heads / c.kv_heads;
        let pos = self.pos;
        let scale = 1.0 / libm::sqrtf(hd as f32);
        m.emb.row(token as usize, &mut self.x);

        // Rotation for this position, shared by every head.
        let mut cos = [0f32; 128];
        let mut sin = [0f32; 128];
        for i in 0..half {
            let a = pos as f32 * self.inv_freq[i];
            cos[i] = libm::cosf(a);
            sin[i] = libm::sinf(a);
        }
        let rope = |h: &mut [f32]| {
            for i in 0..half {
                let (a, b) = (h[i], h[i + half]);
                h[i] = a * cos[i] - b * sin[i];
                h[i + half] = b * cos[i] + a * sin[i];
            }
        };

        for (l, layer) in m.layers.iter().enumerate() {
            rmsnorm(&mut self.xn, &self.x, &layer.attn_norm, c.eps);
            self.xq.set(&self.xn);
            layer.q.matvec(&self.xq, &mut self.q);
            layer.k.matvec(&self.xq, &mut self.k);
            layer.v.matvec(&self.xq, &mut self.v);
            for h in self.q.chunks_exact_mut(hd) {
                rmsnorm_in_place(h, &layer.q_norm, c.eps);
                rope(h);
            }
            for h in self.k.chunks_exact_mut(hd) {
                rmsnorm_in_place(h, &layer.k_norm, c.eps);
                rope(h);
            }
            let kc = &mut self.k_cache[l][pos * kv..(pos + 1) * kv];
            let vc = &mut self.v_cache[l][pos * kv..(pos + 1) * kv];
            for i in 0..kv {
                kc[i] = to_bf16(self.k[i]);
                vc[i] = to_bf16(self.v[i]);
            }

            let kcache = &self.k_cache[l];
            let vcache = &self.v_cache[l];
            for h in 0..c.heads {
                let kvh = h / group;
                let q = &self.q[h * hd..(h + 1) * hd];
                let att = &mut self.att[..=pos];
                for (t, a) in att.iter_mut().enumerate() {
                    let off = t * kv + kvh * hd;
                    *a = dot_bf16(q, &kcache[off..off + hd]) * scale;
                }
                softmax(att);
                let out = &mut self.att_out[h * hd..(h + 1) * hd];
                out.fill(0.0);
                for (t, p) in att.iter().enumerate() {
                    let off = t * kv + kvh * hd;
                    axpy_bf16(out, *p, &vcache[off..off + hd]);
                }
            }
            self.aq.set(&self.att_out);
            layer.o.matvec(&self.aq, &mut self.proj);
            for i in 0..c.hidden {
                self.x[i] += self.proj[i];
            }

            rmsnorm(&mut self.xn, &self.x, &layer.ffn_norm, c.eps);
            self.xq.set(&self.xn);
            layer.gate.matvec(&self.xq, &mut self.gate);
            layer.up.matvec(&self.xq, &mut self.up);
            for i in 0..c.inter {
                let g = self.gate[i];
                self.gate[i] = g / (1.0 + libm::expf(-g)) * self.up[i];
            }
            self.hq.set(&self.gate);
            layer.down.matvec(&self.hq, &mut self.proj);
            for i in 0..c.hidden {
                self.x[i] += self.proj[i];
            }
        }
        self.pos += 1;
        if logits {
            rmsnorm(&mut self.xn, &self.x, &m.norm, c.eps);
            self.xq.set(&self.xn);
            m.emb.matvec(&self.xq, &mut self.logits);
        }
    }
}

/// Sampling: temperature 0.7 over the 20 likeliest tokens, then the smallest
/// set holding 50% of the chance. Qwen3 suggests 80% for its non-thinking
/// mode, but at 0.6B that let "Sydney" through as Australia's capital in 1
/// of 4 tries; at 50% five fact questions came back right 30 of 30 times
/// (tools/tab-bench/quality.mjs), with the wording still varied.
pub struct Sampler {
    state: u64,
    pub temperature: f32,
    pub top_k: usize,
    pub top_p: f32,
    pub presence_penalty: f32,
}

impl Sampler {
    pub fn new(seed: u64) -> Sampler {
        Sampler {
            state: seed | 1,
            temperature: 0.7,
            top_k: 20,
            top_p: 0.5,
            presence_penalty: 1.0,
        }
    }

    fn next_f32(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn sample(&mut self, logits: &mut [f32], seen: &[u32]) -> u32 {
        for t in seen {
            if let Some(l) = logits.get_mut(*t as usize) {
                *l -= self.presence_penalty;
            }
        }
        let k = self.top_k;
        let mut top: Vec<(f32, u32)> = Vec::with_capacity(k + 1);
        for (i, l) in logits.iter().enumerate() {
            if top.len() < k || *l > top[top.len() - 1].0 {
                let at = top.iter().position(|t| *l > t.0).unwrap_or(top.len());
                top.insert(at, (*l, i as u32));
                top.truncate(k);
            }
        }
        let max = top[0].0;
        let mut probs: Vec<f32> = top
            .iter()
            .map(|t| libm::expf((t.0 - max) / self.temperature))
            .collect();
        let sum: f32 = probs.iter().sum();
        let mut keep = 0;
        let mut cum = 0.0;
        for p in probs.iter_mut() {
            *p /= sum;
            cum += *p;
            keep += 1;
            if cum >= self.top_p {
                break;
            }
        }
        let r = self.next_f32() * cum;
        let mut acc = 0.0;
        for i in 0..keep {
            acc += probs[i];
            if r < acc {
                return top[i].1;
            }
        }
        top[keep - 1].1
    }
}
