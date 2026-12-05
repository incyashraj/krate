//! A C-ABI wrapper around the app's engine for bench.html.
#![allow(dead_code)]

extern crate alloc;

#[path = "../../../src/kernels.rs"]
mod kernels;
#[path = "../../../src/letters.rs"]
mod letters;
#[path = "../../../src/model.rs"]
mod model;
#[path = "../../../src/tokenizer.rs"]
mod tokenizer;

use alloc::vec::Vec;
use model::{Model, Sampler, Session};

struct State {
    model: &'static Model,
    session: Session,
    sampler: Sampler,
    prompt: Vec<u32>,
    seen: Vec<u32>,
    last: Option<u32>,
}

static mut STATE: Option<State> = None;

#[allow(static_mut_refs)]
fn state() -> &'static mut State {
    unsafe { STATE.as_mut().expect("load first") }
}

/// Room for `len` bytes that live forever (the model, a question).
#[no_mangle]
pub extern "C" fn buf(len: usize) -> *mut u8 {
    let mut v = alloc::vec![0u8; len];
    let p = v.as_mut_ptr();
    core::mem::forget(v);
    p
}

/// Parse the model in place; 0 on success.
#[no_mangle]
pub extern "C" fn load(ptr: *const u8, len: usize, seed: u32) -> i32 {
    let bytes: &'static [u8] = unsafe { core::slice::from_raw_parts(ptr, len) };
    let Ok(m) = Model::load(bytes) else { return 1 };
    let model: &'static Model = alloc::boxed::Box::leak(alloc::boxed::Box::new(m));
    unsafe {
        STATE = Some(State {
            model,
            session: Session::new(model, 2048),
            sampler: Sampler::new(seed as u64 * 2654435761),
            prompt: Vec::new(),
            seen: Vec::new(),
            last: None,
        });
    }
    0
}

/// Make the chat prompt for the UTF-8 question at ptr; returns its length
/// in tokens.
#[no_mangle]
pub extern "C" fn ask(ptr: *const u8, len: usize) -> usize {
    let s = state();
    let text = core::str::from_utf8(unsafe { core::slice::from_raw_parts(ptr, len) }).unwrap_or("");
    let c = &s.model.cfg;
    let t = &s.model.tok;
    let mut p = Vec::new();
    p.push(c.im_start);
    t.encode(&alloc::format!("user\n{text}"), &mut p);
    p.push(c.im_end);
    t.encode("\n", &mut p);
    p.push(c.im_start);
    t.encode("assistant\n", &mut p);
    p.push(c.think);
    t.encode("\n\n", &mut p);
    p.push(c.think_end);
    t.encode("\n\n", &mut p);
    s.session.reset();
    s.seen.clear();
    s.last = None;
    let n = p.len();
    s.prompt = p;
    n
}

/// Feed the whole prompt.
#[no_mangle]
pub extern "C" fn prefill() {
    let s = state();
    let n = s.prompt.len();
    for i in 0..n {
        let tok = s.prompt[i];
        s.session.step(s.model, tok, i + 1 == n);
    }
}

/// The next token (after the previous one is fed); u32::MAX at the end.
#[no_mangle]
pub extern "C" fn next() -> u32 {
    let s = state();
    if let Some(t) = s.last {
        s.session.step(s.model, t, true);
    }
    let t = s.sampler.sample(&mut s.session.logits, &s.seen);
    if t == s.model.cfg.im_end || t == s.model.cfg.end_of_text {
        return u32::MAX;
    }
    if !s.seen.contains(&t) {
        s.seen.push(t);
    }
    s.last = Some(t);
    t
}

/// A token's bytes: pointer, and length through `token_len`.
#[no_mangle]
pub extern "C" fn token_ptr(t: u32) -> *const u8 {
    state().model.tok.token_bytes(t).as_ptr()
}
#[no_mangle]
pub extern "C" fn token_len(t: u32) -> usize {
    state().model.tok.token_bytes(t).len()
}

/// Feed `n` token ids from `ptr` from position 0 (a correctness check
/// against a float reference); the logits are then at `logits()`.
#[no_mangle]
pub extern "C" fn feed(ptr: *const u32, n: usize) {
    let s = state();
    let ids = unsafe { core::slice::from_raw_parts(ptr, n) };
    s.session.reset();
    for (i, t) in ids.iter().enumerate() {
        s.session.step(s.model, *t, i + 1 == n);
    }
}

#[no_mangle]
pub extern "C" fn logits() -> *const f32 {
    state().session.logits.as_ptr()
}

/// Encode text with the app's tokenizer: ids written at `out` (room for
/// `cap`), count returned.
#[no_mangle]
pub extern "C" fn encode(ptr: *const u8, len: usize, out: *mut u32, cap: usize) -> usize {
    let text = core::str::from_utf8(unsafe { core::slice::from_raw_parts(ptr, len) }).unwrap_or("");
    let mut v = Vec::new();
    state().model.tok.encode(text, &mut v);
    let n = v.len().min(cap);
    unsafe { core::ptr::copy_nonoverlapping(v.as_ptr(), out, n) };
    v.len()
}

/// Sampling settings, for measuring answer quality.
#[no_mangle]
pub extern "C" fn set_sampling(temperature: f32, top_p: f32, seed: u32) {
    let s = state();
    s.sampler = Sampler::new(seed as u64 * 2654435761 + 1);
    s.sampler.temperature = temperature;
    s.sampler.top_p = top_p;
}
