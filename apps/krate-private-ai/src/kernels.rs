//! The arithmetic: quantised matrix times vector, in WebAssembly SIMD.
//!
//! Weights are blocks of 32 with one scale each, 8-bit (one signed byte per
//! weight) or 4-bit (two weights per byte, stored around 8). The vector is
//! quantised to 8 bits per block the same way, kept widened to 16 bits so the
//! inner loop is `i32x4.dot_i16x8_s`: eight multiplies and four adds in one
//! instruction. A scalar version beside it runs anywhere else.

pub const QK: usize = 32;

/// A quantised matrix, rows x cols, weights row-major in `data`.
pub struct QMat {
    pub rows: usize,
    pub cols: usize,
    pub bits: u32,
    pub data: &'static [u8],
    pub scales: alloc::vec::Vec<f32>,
}

/// A vector quantised for `matvec`: 16-bit copies of 8-bit values and one
/// scale per block.
pub struct QVec {
    pub q: alloc::vec::Vec<i16>,
    pub s: alloc::vec::Vec<f32>,
}

impl QVec {
    pub fn new(len: usize) -> QVec {
        QVec {
            q: alloc::vec![0; len],
            s: alloc::vec![0.0; len / QK],
        }
    }

    pub fn set(&mut self, x: &[f32]) {
        for (b, block) in x.chunks_exact(QK).enumerate() {
            let amax = block.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let d = amax / 127.0;
            let inv = if d > 0.0 { 1.0 / d } else { 0.0 };
            self.s[b] = d;
            for (j, v) in block.iter().enumerate() {
                self.q[b * QK + j] = libm::roundf(v * inv) as i16;
            }
        }
    }
}

impl QMat {
    /// out[r] = row r . x, for rows in `rows`.
    pub fn matvec(&self, x: &QVec, out: &mut [f32]) {
        debug_assert_eq!(x.q.len(), self.cols);
        let nb = self.cols / QK;
        for (r, o) in out.iter_mut().enumerate().take(self.rows) {
            let scales = &self.scales[r * nb..(r + 1) * nb];
            *o = if self.bits == 8 {
                let row = &self.data[r * self.cols..(r + 1) * self.cols];
                dot_q8(row, scales, x)
            } else {
                let row = &self.data[r * self.cols / 2..(r + 1) * self.cols / 2];
                dot_q4(row, scales, x)
            };
        }
    }

    /// Row `r` as floats (the embedding lookup).
    pub fn row(&self, r: usize, out: &mut [f32]) {
        let nb = self.cols / QK;
        for b in 0..nb {
            let d = self.scales[r * nb + b];
            for j in 0..QK {
                let i = b * QK + j;
                let q = if self.bits == 8 {
                    self.data[r * self.cols + i] as i8 as f32
                } else {
                    let byte = self.data[(r * self.cols + b * QK) / 2 + (j % 16)];
                    let nib = if j < 16 { byte & 15 } else { byte >> 4 };
                    nib as f32 - 8.0
                };
                out[i] = q * d;
            }
        }
    }
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[allow(clippy::needless_range_loop)]
mod simd {
    use super::*;
    use core::arch::wasm32::*;

    #[inline(always)]
    pub fn hsum(v: v128) -> f32 {
        f32x4_extract_lane::<0>(v)
            + f32x4_extract_lane::<1>(v)
            + f32x4_extract_lane::<2>(v)
            + f32x4_extract_lane::<3>(v)
    }

    #[inline(always)]
    unsafe fn block_dot(w0: v128, w1: v128, x: *const v128) -> v128 {
        let d0 = i32x4_dot_i16x8(i16x8_extend_low_i8x16(w0), v128_load(x));
        let d1 = i32x4_dot_i16x8(i16x8_extend_high_i8x16(w0), v128_load(x.add(1)));
        let d2 = i32x4_dot_i16x8(i16x8_extend_low_i8x16(w1), v128_load(x.add(2)));
        let d3 = i32x4_dot_i16x8(i16x8_extend_high_i8x16(w1), v128_load(x.add(3)));
        i32x4_add(i32x4_add(d0, d1), i32x4_add(d2, d3))
    }

    pub fn dot_q8(row: &[u8], scales: &[f32], x: &QVec) -> f32 {
        let mut acc = f32x4_splat(0.0);
        let w = row.as_ptr() as *const v128;
        let xp = x.q.as_ptr() as *const v128;
        for b in 0..scales.len() {
            unsafe {
                let w0 = v128_load(w.add(b * 2));
                let w1 = v128_load(w.add(b * 2 + 1));
                let d = block_dot(w0, w1, xp.add(b * 4));
                let s = f32x4_splat(scales[b] * x.s[b]);
                acc = f32x4_add(acc, f32x4_mul(f32x4_convert_i32x4(d), s));
            }
        }
        hsum(acc)
    }

    pub fn dot_q4(row: &[u8], scales: &[f32], x: &QVec) -> f32 {
        let mut acc = f32x4_splat(0.0);
        let w = row.as_ptr() as *const v128;
        let xp = x.q.as_ptr() as *const v128;
        let low = u8x16_splat(15);
        let eight = i8x16_splat(8);
        for b in 0..scales.len() {
            unsafe {
                let v = v128_load(w.add(b));
                let lo = i8x16_sub(v128_and(v, low), eight);
                let hi = i8x16_sub(u8x16_shr(v, 4), eight);
                let d = block_dot(lo, hi, xp.add(b * 4));
                let s = f32x4_splat(scales[b] * x.s[b]);
                acc = f32x4_add(acc, f32x4_mul(f32x4_convert_i32x4(d), s));
            }
        }
        hsum(acc)
    }

    pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
        let mut acc = f32x4_splat(0.0);
        let n = a.len() / 4;
        let ap = a.as_ptr() as *const v128;
        let bp = b.as_ptr() as *const v128;
        for i in 0..n {
            unsafe {
                acc = f32x4_add(acc, f32x4_mul(v128_load(ap.add(i)), v128_load(bp.add(i))));
            }
        }
        hsum(acc)
    }

    /// a . widen(b) where b is bf16.
    pub fn dot_bf16(a: &[f32], b: &[u16]) -> f32 {
        let mut acc = f32x4_splat(0.0);
        let n = a.len() / 8;
        let ap = a.as_ptr() as *const v128;
        let bp = b.as_ptr() as *const v128;
        for i in 0..n {
            unsafe {
                let h = v128_load(bp.add(i));
                let lo = i32x4_shl(u32x4_extend_low_u16x8(h), 16);
                let hi = i32x4_shl(u32x4_extend_high_u16x8(h), 16);
                acc = f32x4_add(acc, f32x4_mul(v128_load(ap.add(2 * i)), lo));
                acc = f32x4_add(acc, f32x4_mul(v128_load(ap.add(2 * i + 1)), hi));
            }
        }
        hsum(acc)
    }

    /// out += p * widen(b)
    pub fn axpy_bf16(out: &mut [f32], p: f32, b: &[u16]) {
        let n = out.len() / 8;
        let op = out.as_mut_ptr() as *mut v128;
        let bp = b.as_ptr() as *const v128;
        let pv = f32x4_splat(p);
        for i in 0..n {
            unsafe {
                let h = v128_load(bp.add(i));
                let lo = i32x4_shl(u32x4_extend_low_u16x8(h), 16);
                let hi = i32x4_shl(u32x4_extend_high_u16x8(h), 16);
                let o0 = op.add(2 * i);
                let o1 = op.add(2 * i + 1);
                v128_store(o0, f32x4_add(v128_load(o0), f32x4_mul(pv, lo)));
                v128_store(o1, f32x4_add(v128_load(o1), f32x4_mul(pv, hi)));
            }
        }
    }
}

#[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
mod simd {
    use super::*;

    pub fn dot_q8(row: &[u8], scales: &[f32], x: &QVec) -> f32 {
        let mut acc = 0.0;
        for (b, s) in scales.iter().enumerate() {
            let mut d = 0i32;
            for j in 0..QK {
                d += row[b * QK + j] as i8 as i32 * x.q[b * QK + j] as i32;
            }
            acc += d as f32 * s * x.s[b];
        }
        acc
    }

    pub fn dot_q4(row: &[u8], scales: &[f32], x: &QVec) -> f32 {
        let mut acc = 0.0;
        for (b, s) in scales.iter().enumerate() {
            let mut d = 0i32;
            for j in 0..16 {
                let byte = row[b * 16 + j];
                d += ((byte & 15) as i32 - 8) * x.q[b * QK + j] as i32;
                d += ((byte >> 4) as i32 - 8) * x.q[b * QK + 16 + j] as i32;
            }
            acc += d as f32 * s * x.s[b];
        }
        acc
    }

    pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    pub fn dot_bf16(a: &[f32], b: &[u16]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(x, y)| x * f32::from_bits((*y as u32) << 16))
            .sum()
    }

    pub fn axpy_bf16(out: &mut [f32], p: f32, b: &[u16]) {
        for (o, y) in out.iter_mut().zip(b) {
            *o += p * f32::from_bits((*y as u32) << 16);
        }
    }
}

pub use simd::{axpy_bf16, dot_bf16, dot_f32};
use simd::{dot_q4, dot_q8};

pub fn to_bf16(x: f32) -> u16 {
    let bits = x.to_bits();
    ((bits + 0x7FFF + ((bits >> 16) & 1)) >> 16) as u16
}

pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h >> 15) as u32) << 31;
    let exp = ((h >> 10) & 0x1F) as u32;
    let man = (h & 0x3FF) as u32;
    let bits = if exp == 0 {
        if man == 0 {
            sign
        } else {
            // subnormal
            let mut e = 127 - 15 + 1;
            let mut m = man;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (e << 23) | ((m & 0x3FF) << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (man << 13)
    } else {
        sign | ((exp + 127 - 15) << 23) | (man << 13)
    };
    f32::from_bits(bits)
}

pub fn rmsnorm(out: &mut [f32], x: &[f32], w: &[f32], eps: f32) {
    let ss = dot_f32(x, x) / x.len() as f32;
    let k = 1.0 / libm::sqrtf(ss + eps);
    for i in 0..x.len() {
        out[i] = x[i] * k * w[i];
    }
}

pub fn rmsnorm_in_place(x: &mut [f32], w: &[f32], eps: f32) {
    let ss = dot_f32(x, x) / x.len() as f32;
    let k = 1.0 / libm::sqrtf(ss + eps);
    for i in 0..x.len() {
        x[i] = x[i] * k * w[i];
    }
}

pub fn softmax(x: &mut [f32]) {
    let max = x.iter().fold(f32::NEG_INFINITY, |m, v| m.max(*v));
    let mut sum = 0.0;
    for v in x.iter_mut() {
        *v = libm::expf(*v - max);
        sum += *v;
    }
    let inv = 1.0 / sum;
    for v in x.iter_mut() {
        *v *= inv;
    }
}
