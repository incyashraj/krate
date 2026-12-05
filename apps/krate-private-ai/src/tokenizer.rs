//! Byte-level BPE, the tokenizer Qwen3 ships, read from the model file.
//!
//! Text is split into pieces the way the model's own pre-tokenizer splits it
//! (one hand-written matcher for its regex), each piece becomes the tokens of
//! its bytes, and pairs are merged lowest rank first until none is left.

use alloc::vec::Vec;

pub struct Tokenizer {
    /// Every token's bytes, by id.
    tokens: Vec<&'static [u8]>,
    /// The token of each single byte.
    byte_token: [u32; 256],
    /// (left << 32 | right, rank, merged), sorted by the pair.
    merges: Vec<(u64, u32, u32)>,
}

impl Tokenizer {
    pub fn new(tokens: Vec<&'static [u8]>, merge_triples: &[u32]) -> Tokenizer {
        let mut byte_token = [0u32; 256];
        for (id, t) in tokens.iter().enumerate() {
            // The first single-byte token for a byte is its base token; added
            // tokens come after the base vocabulary, so they never win here.
            if t.len() == 1 && byte_token[t[0] as usize] == 0 {
                byte_token[t[0] as usize] = id as u32;
            }
        }
        let mut merges: Vec<(u64, u32, u32)> = merge_triples
            .chunks_exact(3)
            .enumerate()
            .map(|(rank, m)| (((m[0] as u64) << 32) | m[1] as u64, rank as u32, m[2]))
            .collect();
        merges.sort_unstable_by_key(|m| m.0);
        Tokenizer {
            tokens,
            byte_token,
            merges,
        }
    }

    pub fn token_bytes(&self, id: u32) -> &[u8] {
        self.tokens.get(id as usize).copied().unwrap_or(&[])
    }

    fn merge_of(&self, a: u32, b: u32) -> Option<(u32, u32)> {
        let key = ((a as u64) << 32) | b as u64;
        self.merges
            .binary_search_by_key(&key, |m| m.0)
            .ok()
            .map(|i| (self.merges[i].1, self.merges[i].2))
    }

    /// The tokens of `text` (no special tokens are recognised in it).
    pub fn encode(&self, text: &str, out: &mut Vec<u32>) {
        for piece in pieces(text) {
            self.encode_piece(piece.as_bytes(), out);
        }
    }

    fn encode_piece(&self, bytes: &[u8], out: &mut Vec<u32>) {
        let mut parts: Vec<u32> = bytes.iter().map(|b| self.byte_token[*b as usize]).collect();
        loop {
            let mut best: Option<(u32, usize, u32)> = None;
            for i in 0..parts.len().saturating_sub(1) {
                if let Some((rank, merged)) = self.merge_of(parts[i], parts[i + 1]) {
                    if best.is_none_or(|b| rank < b.0) {
                        best = Some((rank, i, merged));
                    }
                }
            }
            let Some((_, i, merged)) = best else { break };
            parts[i] = merged;
            parts.remove(i + 1);
        }
        out.extend_from_slice(&parts);
    }
}

fn is_l(c: char) -> bool {
    crate::letters::is_letter(c)
}
fn is_n(c: char) -> bool {
    c.is_numeric()
}
fn is_s(c: char) -> bool {
    c.is_whitespace()
}
fn is_nl(c: char) -> bool {
    c == '\r' || c == '\n'
}

/// Split text the way Qwen's pre-tokenizer regex does:
/// `(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}|
///  ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+`
pub fn pieces(text: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let at = |i: usize| chars[i].1;
    let byte = |i: usize| if i < n { chars[i].0 } else { text.len() };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let end = match_at(&chars, i, &at);
        let end = end.max(i + 1).min(n);
        out.push(&text[byte(i)..byte(end)]);
        i = end;
    }
    out
}

fn match_at(chars: &[(usize, char)], i: usize, at: &dyn Fn(usize) -> char) -> usize {
    let n = chars.len();
    let c = at(i);
    // 1. contractions
    if c == '\'' && i + 1 < n {
        let lower = |k: usize| {
            if k < n {
                at(k).to_ascii_lowercase()
            } else {
                '\0'
            }
        };
        let a = lower(i + 1);
        if matches!(a, 's' | 't' | 'm' | 'd') {
            return i + 2;
        }
        let b = lower(i + 2);
        if ((a == 'r' || a == 'v') && b == 'e') || (a == 'l' && b == 'l') {
            return i + 3;
        }
    }
    // 2. [^\r\n\p{L}\p{N}]?\p{L}+
    let letters_from = |mut k: usize| {
        while k < n && is_l(at(k)) {
            k += 1;
        }
        k
    };
    if is_l(c) {
        return letters_from(i);
    }
    if !is_nl(c) && !is_n(c) && i + 1 < n && is_l(at(i + 1)) {
        return letters_from(i + 1);
    }
    // 3. \p{N}
    if is_n(c) {
        return i + 1;
    }
    // 4.  ?[^\s\p{L}\p{N}]+[\r\n]*
    let other = |k: usize| k < n && !is_s(at(k)) && !is_l(at(k)) && !is_n(at(k));
    let start = if c == ' ' && other(i + 1) { i + 1 } else { i };
    if other(start) {
        let mut k = start;
        while other(k) {
            k += 1;
        }
        while k < n && is_nl(at(k)) {
            k += 1;
        }
        return k;
    }
    // 5-7. whitespace
    let mut run = i;
    while run < n && is_s(at(run)) {
        run += 1;
    }
    if run > i {
        // \s*[\r\n]+ : up to the last newline in the run
        if let Some(last) = (i..run).rev().find(|k| is_nl(at(*k))) {
            return last + 1;
        }
        // \s+(?!\S)
        if run == n {
            return run;
        }
        if run - i >= 2 {
            return run - 1;
        }
        // \s+
        return run;
    }
    i + 1
}

/// Bytes into text as they arrive, holding back a character cut in half.
#[derive(Default)]
pub struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    pub fn push(&mut self, bytes: &[u8], out: &mut alloc::string::String) {
        self.pending.extend_from_slice(bytes);
        loop {
            match core::str::from_utf8(&self.pending) {
                Ok(s) => {
                    out.push_str(s);
                    self.pending.clear();
                    return;
                }
                Err(e) => {
                    let good = e.valid_up_to();
                    out.push_str(core::str::from_utf8(&self.pending[..good]).unwrap_or(""));
                    match e.error_len() {
                        // Incomplete at the end: keep it for the next token.
                        None => {
                            self.pending.drain(..good);
                            return;
                        }
                        Some(bad) => {
                            out.push('\u{FFFD}');
                            self.pending.drain(..good + bad);
                        }
                    }
                }
            }
        }
    }
}
