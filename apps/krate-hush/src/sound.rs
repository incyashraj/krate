// Every sound in the house, made from numbers at start, and a small mixer
// that places each one: left or right of you, nearer or further, muffled
// through a floor. The mixer writes one stereo stream a little ahead of the
// speaker, under a drone that never quite stops and a heartbeat that comes
// when he does.
use crate::math::*;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::TAU;
use krate::audio::{playback, playback_queue, types};
use krate::prelude::*;

pub const RATE: f32 = 32_000.0;
/// Frames kept waiting at the speaker: enough that a slow frame never runs
/// it dry, little enough that a door creaks when it moves.
const AHEAD: u32 = 3_400;

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn n(s: f32) -> usize {
    (s * RATE) as usize
}

fn lowpass(x: &mut [f32], cutoff: f32) {
    let a = 1.0 - (-TAU * cutoff / RATE).exp();
    let mut y = 0.0;
    for s in x.iter_mut() {
        y += (*s - y) * a;
        *s = y;
    }
}

fn env(t: f32, attack: f32, decay: f32) -> f32 {
    (t / attack.max(1e-4)).min(1.0) * (-t * decay).exp()
}

/// A footstep on old boards: a thump and a little knock of wood.
fn step(seed: u32, heavy: f32) -> Vec<f32> {
    let len = 0.22 + heavy * 0.1;
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(len)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let thump = (TAU * (55.0 + heavy * -15.0) * t).sin() * env(t, 0.002, 28.0 - heavy * 8.0);
        *s = thump * (0.7 + heavy * 0.5) + r.next() * env(t, 0.001, 60.0) * 0.4;
    }
    lowpass(&mut out, 900.0 - heavy * 300.0);
    out
}

/// A slow creak: a stick-slip squeal wandering in pitch.
fn creak(seed: u32, len: f32, pitch: f32, gain: f32) -> Vec<f32> {
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(len)];
    let mut phase = 0.0f32;
    let mut wob = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let k = i as f32 / out_len(len);
        wob += (r.next() * 0.5 - wob) * 0.002;
        let f = pitch * (1.0 + 0.35 * (k * 9.0).sin() + wob);
        phase += TAU * f / RATE;
        // Bursts of friction: the squeal comes in grains.
        let grain = (0.5 + 0.5 * (phase * 0.031).sin()).powi(3);
        let saw = (phase / TAU).fract() * 2.0 - 1.0;
        let e = (k / 0.08).min(1.0) * (1.0 - k).powf(0.7);
        *s = (saw * 0.6 + r.next() * 0.15) * grain * e * gain;
    }
    lowpass(&mut out, 2400.0);
    out
}

fn out_len(len: f32) -> f32 {
    n(len) as f32
}

fn thud(seed: u32, len: f32, freq: f32, gain: f32) -> Vec<f32> {
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(len)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        *s = ((TAU * freq * t).sin() * env(t, 0.002, 12.0) + r.next() * env(t, 0.001, 40.0) * 0.5)
            * gain;
    }
    lowpass(&mut out, 700.0);
    out
}

fn shatter(seed: u32, gain: f32) -> Vec<f32> {
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(0.9)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        // Many small bright pieces falling over each other.
        let tinkle = (TAU * (2400.0 + 1800.0 * r.next().abs()) * t).sin()
            * if r.next() > 0.9 { 1.0 } else { 0.0 };
        *s = (r.next() * env(t, 0.001, 9.0) + tinkle * env(t, 0.01, 5.0) * 0.6) * gain;
    }
    out
}

fn tone(freq: f32, len: f32, gain: f32, square: bool) -> Vec<f32> {
    let mut out = vec![0.0; n(len)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let ph = (freq * t).fract();
        let w = if square {
            if ph < 0.5 {
                0.6
            } else {
                -0.6
            }
        } else {
            (TAU * ph).sin()
        };
        *s = w * gain * (t / 0.005).min(1.0) * (1.0 - t / len).max(0.0);
    }
    out
}

/// A heartbeat: lub, then dub.
fn heartbeat() -> Vec<f32> {
    let mut out = vec![0.0; n(0.55)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let lub = (TAU * 48.0 * t).sin() * env(t, 0.008, 22.0);
        let t2 = (t - 0.19).max(0.0);
        let dub = if t > 0.19 {
            (TAU * 42.0 * t2).sin() * env(t2, 0.008, 26.0) * 0.75
        } else {
            0.0
        };
        *s = (lub + dub) * 0.9;
    }
    out
}

/// Breathing through teeth: a slow hiss in, a longer one out.
fn breath(seed: u32) -> Vec<f32> {
    let mut r = Noise(seed);
    let len = 2.2;
    let mut out = vec![0.0; n(len)];
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let shape = if t < 0.8 {
            (t / 0.8 * core::f32::consts::PI).sin() * 0.7
        } else {
            ((t - 0.8) / 1.4 * core::f32::consts::PI).sin()
        };
        let x = r.next();
        a += (x - a) * 0.25;
        b += (a - b) * 0.25;
        // A rattle in the out-breath.
        let rattle = if t > 0.8 {
            1.0 + 0.6 * (TAU * 31.0 * t).sin()
        } else {
            1.0
        };
        *s = (a - b) * 4.0 * shape * rattle * 0.5;
    }
    out
}

/// A dissonant swell and a hit: being seen.
fn sting() -> Vec<f32> {
    let len = 2.6;
    let mut out = vec![0.0; n(len)];
    let mut r = Noise(91);
    let freqs = [110.0f32, 116.5, 155.6, 233.1, 246.9, 329.6];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let mut v = 0.0;
        for (k, f) in freqs.iter().enumerate() {
            let vib = 1.0 + 0.004 * (TAU * (5.0 + k as f32) * t).sin();
            let ph = (f * vib * t).fract();
            v += (ph * 2.0 - 1.0) * 0.16;
        }
        let e = (t / 0.04).min(1.0) * (-t * 1.3).exp();
        let hit =
            r.next() * env(t, 0.001, 14.0) * 0.8 + (TAU * 40.0 * t).sin() * env(t, 0.002, 6.0);
        *s = v * e + hit * 0.7;
    }
    lowpass(&mut out, 3200.0);
    out
}

/// The scream on a catch: noise and a falling howl, loud.
fn scream() -> Vec<f32> {
    let len = 1.6;
    let mut out = vec![0.0; n(len)];
    let mut r = Noise(77);
    let mut ph = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let f = 620.0 - t * 280.0 + 30.0 * (TAU * 11.0 * t).sin();
        ph += TAU * f / RATE;
        let howl = (ph.sin() + 0.5 * (ph * 2.01).sin() + 0.3 * (ph * 3.03).sin()).clamp(-1.0, 1.0);
        let e = (t / 0.01).min(1.0) * (1.0 - t / len).powf(0.6);
        *s = (howl * 0.6 + r.next() * 0.6) * e;
    }
    lowpass(&mut out, 5000.0);
    out
}

fn music_box() -> Vec<f32> {
    // A child's tune, a little out of tune, slowing down.
    let notes = [
        76.0f32, 79.0, 83.0, 81.0, 79.0, 76.0, 74.0, 76.0, 79.0, 71.0,
    ];
    let mut out = vec![0.0; n(6.0)];
    let mut at = 0.0f32;
    for (k, m) in notes.iter().enumerate() {
        let f = 440.0 * (2.0f32).powf((m - 69.0) / 12.0) * (1.0 - 0.006 * k as f32);
        let start = n(at);
        for i in 0..n(1.2) {
            let t = i as f32 / RATE;
            if let Some(s) = out.get_mut(start + i) {
                *s += ((TAU * f * t).sin() + 0.3 * (TAU * f * 3.0 * t).sin())
                    * env(t, 0.002, 4.0)
                    * 0.25;
            }
        }
        at += 0.42 + k as f32 * 0.035;
    }
    out
}

/// One piano key: a hammer on two strings a hair apart, the high partials
/// dying first, the string a little stiff so they sit slightly sharp.
fn piano_note(midi: f32, seed: u32) -> Vec<f32> {
    let f = 440.0 * (2.0f32).powf((midi - 69.0) / 12.0);
    let len = 4.5;
    let mut out = vec![0.0; n(len)];
    let mut r = Noise(seed);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let mut v = 0.0;
        for k in 1..10 {
            let kf = k as f32;
            let fk = f * kf * (1.0 + 0.0004 * kf * kf).sqrt();
            if fk > 6000.0 {
                break;
            }
            let decay = 0.7 + kf * 0.55;
            let a = env(t, 0.003, decay) / kf.powf(1.1);
            v += a * ((TAU * fk * t).sin() + (TAU * fk * 1.0012 * t + 0.3).sin()) * 0.5;
        }
        *s = v * 0.32 + r.next() * env(t, 0.001, 70.0) * 0.08;
    }
    lowpass(&mut out, 3200.0);
    out
}

/// A small child crying in another room: sobs that fall in pitch, a
/// catch of breath between, all of it through a wall.
fn cry(seed: u32) -> Vec<f32> {
    let mut r = Noise(seed);
    let len = 2.6;
    let mut out = vec![0.0; n(len)];
    let sobs = [
        (0.0f32, 0.42f32, 560.0f32),
        (0.55, 0.36, 520.0),
        (1.05, 0.5, 600.0),
        (1.8, 0.6, 500.0),
    ];
    let mut ph = 0.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let mut v = 0.0;
        for (at, dur, p) in sobs {
            let u = t - at;
            if u < 0.0 || u > dur {
                continue;
            }
            let k = u / dur;
            let f = p * (1.0 - 0.3 * k) * (1.0 + 0.025 * (TAU * 6.0 * u).sin());
            ph += TAU * f / RATE;
            let e = (k / 0.12).min(1.0) * (1.0 - k).powf(0.7);
            let voice = ph.sin() + 0.5 * (ph * 2.0).sin() + 0.25 * (ph * 3.0).sin();
            v += (voice * 0.7 + r.next() * 0.3) * e;
        }
        // The catch of breath before each sob.
        for (at, _, _) in sobs {
            let u = at - t;
            if (0.0..0.09).contains(&u) {
                v += r.next() * 0.35 * (1.0 - u / 0.09);
            }
        }
        *s = v * 0.5;
    }
    lowpass(&mut out, 750.0);
    lowpass(&mut out, 900.0);
    out
}

fn whisper(seed: u32) -> Vec<f32> {
    let mut r = Noise(seed);
    let len = 1.6;
    let mut out = vec![0.0; n(len)];
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        // Syllables: the hiss swells four or five times.
        let syl = (0.5 + 0.5 * (TAU * 3.3 * t).sin()).powi(2);
        let x = r.next();
        a += (x - a) * 0.6;
        b += (a - b) * 0.3;
        let e = (t / 0.1).min(1.0) * (1.0 - t / len);
        *s = (a - b) * syl * e * 1.2;
    }
    out
}

fn knock(seed: u32) -> Vec<f32> {
    let mut out = vec![0.0; n(1.2)];
    for k in 0..3 {
        let one = thud(seed + k, 0.25, 110.0, 0.9);
        let at = n(0.33 * k as f32);
        for (i, s) in one.iter().enumerate() {
            if let Some(o) = out.get_mut(at + i) {
                *o += s;
            }
        }
    }
    out
}

fn chime() -> Vec<f32> {
    let mut out = vec![0.0; n(4.0)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let f = 196.0;
        *s = ((TAU * f * t).sin()
            + 0.5 * (TAU * f * 2.76 * t).sin() * (-t * 2.0).exp()
            + 0.3 * (TAU * f * 5.4 * t).sin() * (-t * 4.0).exp())
            * (-t * 0.9).exp()
            * 0.5
            * (t / 0.003).min(1.0);
    }
    out
}

fn motor(len: f32, freq: f32, gain: f32) -> Vec<f32> {
    let mut r = Noise(5);
    let mut out = vec![0.0; n(len)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let e = (t / 0.3).min(1.0) * (1.0 - t / len).max(0.0).powf(0.3);
        let ph = (freq * t).fract();
        *s = ((ph * 2.0 - 1.0) * 0.5 + r.next() * 0.3) * e * gain;
    }
    lowpass(&mut out, 600.0);
    out
}

/// A man humming through his nose, the nursery's tune, too slow.
fn hum() -> Vec<f32> {
    let notes = [
        (52.0f32, 0.9f32),
        (55.0, 0.7),
        (59.0, 1.1),
        (57.0, 0.6),
        (55.0, 1.4),
    ];
    let total: f32 = notes.iter().map(|n| n.1).sum();
    let mut out = vec![0.0; n(total + 0.4)];
    let mut at = 0usize;
    let mut ph = 0.0f32;
    for (m, len) in notes {
        let f0 = 440.0 * (2.0f32).powf((m - 69.0) / 12.0) * 0.5;
        let count = n(len);
        for i in 0..count {
            let k = i as f32 / count as f32;
            let vib = 1.0 + 0.012 * (TAU * 5.2 * i as f32 / RATE).sin();
            ph += TAU * f0 * vib / RATE;
            // A nasal buzz: a few harmonics, the third and fourth loudest.
            let s = ph.sin() * 0.5
                + (ph * 2.0).sin() * 0.35
                + (ph * 3.0).sin() * 0.6
                + (ph * 4.0).sin() * 0.45
                + (ph * 6.0).sin() * 0.15;
            let e = (k / 0.12).min(1.0) * (1.0 - k).powf(0.4);
            if let Some(o) = out.get_mut(at + i) {
                *o += s * e * 0.22;
            }
        }
        at += count;
    }
    lowpass(&mut out, 900.0);
    out
}

/// A wet click: the joint of a neck, turning too far.
fn wet_click(seed: u32) -> Vec<f32> {
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(0.22)];
    for k in 0..3 {
        let at = n(0.045 * k as f32);
        for i in 0..n(0.05) {
            let t = i as f32 / RATE;
            if let Some(o) = out.get_mut(at + i) {
                *o += (r.next() * 0.5 + (TAU * (900.0 - k as f32 * 200.0) * t).sin())
                    * (-t * 160.0).exp()
                    * 0.8;
            }
        }
    }
    lowpass(&mut out, 3000.0);
    out
}

/// Breath through the mouth, quick and wet: he has heard you.
fn pant(seed: u32) -> Vec<f32> {
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(1.2)];
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let shape = (TAU * 2.4 * t).sin().abs().powf(1.5);
        let x = r.next();
        a += (x - a) * 0.35;
        b += (a - b) * 0.2;
        let gurgle = 1.0 + 0.5 * (TAU * 23.0 * t).sin();
        *s = (a - b) * 5.0 * shape * gurgle * 0.55 * (1.0 - t / 1.2);
    }
    out
}

/// Fingers and knees on boards, too many and too fast.
fn scuttle(seed: u32) -> Vec<f32> {
    let mut r = Noise(seed);
    let mut out = vec![0.0; n(0.4)];
    for k in 0..6 {
        let at = n(0.06 * k as f32 + 0.01 * r.next().abs());
        for i in 0..n(0.03) {
            let t = i as f32 / RATE;
            if let Some(o) = out.get_mut(at + i) {
                *o += r.next() * (-t * 200.0).exp() * 0.7;
            }
        }
    }
    lowpass(&mut out, 2500.0);
    out
}

/// Your own cry, when the trap shuts on your leg.
fn yell() -> Vec<f32> {
    let len = 0.9;
    let mut out = vec![0.0; n(len)];
    let mut ph = 0.0f32;
    let mut r = Noise(67);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        ph += TAU * (330.0 - t * 120.0) / RATE;
        let v = (ph.sin() + 0.5 * (ph * 2.0).sin() + 0.25 * (ph * 3.0).sin() + r.next() * 0.3)
            * (t / 0.02).min(1.0)
            * (1.0 - t / len);
        *s = v * 0.5;
    }
    lowpass(&mut out, 2600.0);
    out
}

fn static_hiss(len: f32) -> Vec<f32> {
    let mut r = Noise(33);
    let mut out = vec![0.0; n(len)];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        *s = r.next() * 0.35 * (t / 0.05).min(1.0) * (1.0 - t / len).max(0.0);
    }
    out
}

// The sounds, by number.
pub const S_STEP: usize = 0; // 0..3 the player's own steps
pub const S_KSTEP: usize = 4; // 4..7 the Keeper's
pub const S_CREAK_DOOR: usize = 8;
pub const S_DOOR_SHUT: usize = 9;
pub const S_SLAM: usize = 10;
pub const S_FLOOR: usize = 11;
pub const S_PICKUP: usize = 12;
pub const S_DROP: usize = 13;
pub const S_SHATTER: usize = 14;
pub const S_HEART: usize = 15;
pub const S_BREATH: usize = 16;
pub const S_STING: usize = 17;
pub const S_SCREAM: usize = 18;
pub const S_MUSIC: usize = 19;
pub const S_WHISPER: usize = 20;
pub const S_KNOCK: usize = 21;
pub const S_CHIME: usize = 22;
pub const S_UNLOCK: usize = 23;
pub const S_CHAIN: usize = 24;
pub const S_PRY: usize = 25;
pub const S_BEEP: usize = 26;
pub const S_BUZZ: usize = 27;
pub const S_POWER: usize = 28;
pub const S_GARAGE: usize = 29;
pub const S_CAR: usize = 30;
pub const S_CLICK: usize = 31;
pub const S_SPARK: usize = 32;
pub const S_STATIC: usize = 33;
pub const S_TICK: usize = 34;
pub const S_SAFE: usize = 35;
pub const S_POUR: usize = 36;
pub const S_HUM: usize = 37;
pub const S_WETCLICK: usize = 38;
pub const S_PANT: usize = 39;
pub const S_SCUTTLE: usize = 40;
pub const S_CRUNCH: usize = 41;
pub const S_BELL: usize = 42;
pub const S_SNAP: usize = 43;
pub const S_YELL: usize = 44;
pub const S_FLARE: usize = 45;
pub const S_SPRAY: usize = 46;
/// Seven piano notes for the story, 47..53 (low first; 5 is 6 played flat).
pub const S_PIANO: usize = 47;
/// A child crying behind a wall.
pub const S_CRY: usize = 54;
/// The living-room piano's keys, C to B: 55..61.
pub const S_KEYS: usize = 55;
/// A stone door grinding over the floor.
pub const S_STONE: usize = 62;

struct Voice {
    sound: usize,
    at: usize,
    gl: f32,
    gr: f32,
    muffle: f32,
    lp: (f32, f32),
}

/// A player's voice arriving through the room: 32 kHz samples waiting to
/// be heard, and how it sounds from here.
#[derive(Default)]
struct Talk {
    q: alloc::collections::VecDeque<f32>,
    primed: bool,
    gl: f32,
    gr: f32,
    muffle: f32,
    lp: (f32, f32),
    last: f32,
    /// How loud this talker's speech runs (an RMS that follows it), and
    /// the gain that brings a quiet microphone up to a clear voice.
    rms: f32,
    agc: f32,
}

pub struct Sound {
    talks: [Talk; 5],
    /// How loud each player's voice is, as you hear it (for the proof and the icon).
    pub heard: [f32; 5],
    /// Loudest sample of the game and of the voices since the last read,
    /// as they leave the mixer (for the proof: voices must stand out).
    pub peak_game: f32,
    pub peak_voice: f32,
    stream: u64,
    clips: Vec<Vec<f32>>,
    voices: Vec<Voice>,
    rng: Noise,
    /// The game's own sound (music, the house, him) and the voices, 0..1.
    pub volume: f32,
    pub voices_volume: f32,
    /// How far the game is turned down under someone talking (1 is not).
    duck: f32,
    /// Ambient drone state.
    drone_ph: [f32; 3],
    wind: (f32, f32),
    pub fear: f32,
    pub silence: f32,
    /// 0..1: he is after you. A pounding low pulse and a high scrape.
    pub chase: f32,
    chase_ph: f32,
    chase_amt: f32,
}

/// A gentle limiter: straight up to 0.7, then rounding off toward 1, so a
/// loud moment squashes instead of crackling.
fn soft(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.7 {
        x
    } else {
        x.signum() * (0.7 + 0.3 * (1.0 - (-(a - 0.7) / 0.3).exp()))
    }
}

pub struct Ear {
    pub pos: V3,
    pub right: V3,
    pub level: usize,
}

impl Sound {
    pub fn open() -> Option<Sound> {
        let stream = playback::open(types::StreamConfig {
            sample_rate: RATE as u32,
            channels: 2,
            format: types::SampleFormat::PcmS16,
            buffer_frames: 1024,
        })
        .ok()?;
        playback::start(stream).ok()?;
        let mut clips = Vec::new();
        for i in 0..4 {
            clips.push(step(10 + i, 0.0));
        }
        for i in 0..4 {
            clips.push(step(20 + i, 1.0));
        }
        clips.push(creak(31, 1.3, 180.0, 0.5));
        clips.push(thud(32, 0.4, 70.0, 0.8));
        clips.push(thud(33, 0.7, 50.0, 1.2));
        clips.push(creak(34, 0.6, 320.0, 0.55));
        clips.push(tone(1800.0, 0.05, 0.15, true));
        clips.push(thud(35, 0.3, 140.0, 0.6));
        clips.push(shatter(36, 0.8));
        clips.push(heartbeat());
        clips.push(breath(37));
        clips.push(sting());
        clips.push(scream());
        clips.push(music_box());
        clips.push(whisper(38));
        clips.push(knock(39));
        clips.push(chime());
        clips.push({
            let mut c = thud(40, 0.15, 400.0, 0.4);
            c.extend(tone(900.0, 0.08, 0.2, false));
            c
        });
        clips.push(shatter(41, 0.4));
        clips.push({
            let mut c = creak(42, 0.9, 520.0, 0.7);
            c.extend(thud(43, 0.3, 90.0, 0.9));
            c
        });
        clips.push({
            let mut c = tone(1200.0, 0.08, 0.15, true);
            c.extend(vec![0.0; n(0.05)]);
            c.extend(tone(1600.0, 0.12, 0.15, true));
            c
        });
        clips.push(tone(140.0, 0.5, 0.25, true));
        clips.push({
            let mut c = thud(44, 0.2, 60.0, 1.0);
            c.extend(motor(1.0, 60.0, 0.3));
            c
        });
        clips.push(motor(5.0, 45.0, 0.8));
        clips.push({
            let mut c = motor(1.2, 30.0, 0.7);
            c.extend(motor(3.0, 38.0, 0.9));
            c
        });
        clips.push(tone(2200.0, 0.02, 0.2, true));
        clips.push({
            let mut c = shatter(45, 0.3);
            c.truncate(n(0.2));
            c.extend(thud(46, 0.2, 200.0, 0.5));
            c
        });
        clips.push(static_hiss(6.0));
        clips.push({
            let mut c = thud(47, 0.05, 1800.0, 0.25);
            lowpass(&mut c, 3000.0);
            c
        });
        clips.push({
            let mut c = Vec::new();
            for k in 0..3 {
                c.extend(tone(300.0 + k as f32 * 40.0, 0.05, 0.15, true));
                c.extend(vec![0.0; n(0.08)]);
            }
            c.extend(thud(48, 0.4, 80.0, 0.9));
            c
        });
        clips.push({
            let mut r = Noise(49);
            let mut c: Vec<f32> = (0..n(1.6))
                .map(|i| r.next() * 0.25 * (1.0 + (i as f32 / RATE * 30.0).sin() * 0.5))
                .collect();
            lowpass(&mut c, 1200.0);
            c
        });
        clips.push(hum());
        clips.push(wet_click(61));
        clips.push(pant(62));
        clips.push(scuttle(63));
        clips.push({
            let mut c = shatter(64, 0.35);
            c.truncate(n(0.25));
            c
        });
        clips.push({
            // A small brass bell, shaken.
            let mut out = vec![0.0; n(1.6)];
            for k in 0..5 {
                let at = n(0.11 * k as f32);
                for i in 0..n(1.2) {
                    let t = i as f32 / RATE;
                    if let Some(o) = out.get_mut(at + i) {
                        *o += ((TAU * 1760.0 * t).sin()
                            + 0.6 * (TAU * 2490.0 * t).sin()
                            + 0.3 * (TAU * 4100.0 * t).sin())
                            * (-t * 5.0).exp()
                            * 0.18;
                    }
                }
            }
            out
        });
        clips.push({
            // Iron jaws slamming shut.
            let mut c = thud(65, 0.25, 180.0, 1.2);
            c.extend(shatter(66, 0.3).into_iter().take(n(0.12)));
            c
        });
        clips.push(yell());
        clips.push({
            // A flare gun: a hard crack, then the fizz of it burning.
            let mut r = Noise(71);
            let mut c = vec![0.0; n(2.2)];
            for (i, s) in c.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let crack = r.next() * env(t, 0.0005, 30.0) * 1.3
                    + (TAU * 70.0 * t).sin() * env(t, 0.001, 9.0) * 0.9;
                let fizz = r.next() * 0.22 * (t / 0.15).min(1.0) * (1.0 - t / 2.2).max(0.0);
                *s = crack + fizz;
            }
            c
        });
        clips.push({
            // A burst from an aerosol can.
            let mut r = Noise(72);
            let mut c = vec![0.0; n(0.7)];
            let mut hp = 0.0f32;
            for (i, s) in c.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let x = r.next();
                let hi = x - hp;
                hp += (x - hp) * 0.25;
                *s = hi * 0.7 * (t / 0.02).min(1.0) * (1.0 - t / 0.7).max(0.0).sqrt();
            }
            c
        });
        for (k, midi) in [45.0f32, 48.0, 50.0, 52.0, 40.0, 56.7, 57.0]
            .iter()
            .enumerate()
        {
            clips.push(piano_note(*midi, 80 + k as u32));
        }
        clips.push(cry(90));
        // The living-room piano's white keys, C5 to B5, a little out of
        // tune after forty years.
        for (k, midi) in [72.0f32, 74.1, 76.0, 76.9, 79.0, 81.1, 82.9]
            .iter()
            .enumerate()
        {
            clips.push(piano_note(*midi, 120 + k as u32));
        }
        // Stone dragged over stone.
        clips.push(creak(140, 1.4, 60.0, 0.9));
        Some(Sound {
            talks: Default::default(),
            heard: [0.0; 5],
            peak_game: 0.0,
            peak_voice: 0.0,
            stream,
            clips,
            voices: Vec::new(),
            rng: Noise(0x1234_5678),
            volume: 0.8,
            voices_volume: 1.0,
            duck: 1.0,
            drone_ph: [0.0; 3],
            wind: (0.0, 0.0),
            fear: 0.0,
            silence: 0.0,
            chase: 0.0,
            chase_ph: 0.0,
            chase_amt: 0.0,
        })
    }

    /// A sound with no place: in both ears.
    /// 16 kHz speech from player `p`, doubled to the mixer's 32 kHz.
    pub fn talk_push(&mut self, p: usize, pcm: &[i16]) {
        let Some(t) = self.talks.get_mut(p) else {
            return;
        };
        for &s in pcm {
            let v = s as f32 / 32768.0;
            t.q.push_back((t.last + v) * 0.5);
            t.q.push_back(v);
            t.last = v;
        }
        // Never more than 0.6 s behind: drop the oldest.
        while t.q.len() > 19_200 {
            t.q.pop_front();
        }
    }

    /// Where player `p`'s voice comes from this frame.
    pub fn talk_place(&mut self, p: usize, gl: f32, gr: f32, muffle: f32) {
        if let Some(t) = self.talks.get_mut(p) {
            t.gl = gl;
            t.gr = gr;
            t.muffle = muffle;
        }
    }

    pub fn play(&mut self, sound: usize, gain: f32) {
        self.voices.push(Voice {
            sound,
            at: 0,
            gl: gain,
            gr: gain,
            muffle: 0.0,
            lp: (0.0, 0.0),
        });
    }

    /// A sound somewhere in the house, heard from `ear`.
    pub fn at(&mut self, sound: usize, pos: V3, gain: f32, reach: f32, ear: &Ear) {
        let to = pos.sub(ear.pos);
        let d = to.len();
        if d > reach {
            return;
        }
        let floors =
            (crate::house::level_of(pos.y + 0.2) as i32 - ear.level as i32).unsigned_abs() as f32;
        let fall = (1.0 - d / reach).max(0.0);
        let g = gain * fall * fall * (1.0 / (1.0 + floors * 1.2));
        if g < 0.004 {
            return;
        }
        let side = if d > 0.01 {
            to.scale(1.0 / d).dot(ear.right)
        } else {
            0.0
        };
        let pan = clamp(side, -1.0, 1.0) * 0.8;
        let a = (pan + 1.0) * core::f32::consts::FRAC_PI_4;
        let muffle = clamp(floors * 0.6 + d / reach * 0.3, 0.0, 0.95);
        self.voices.push(Voice {
            sound,
            at: 0,
            gl: g * a.cos() * 1.41,
            gr: g * a.sin() * 1.41,
            muffle,
            lp: (0.0, 0.0),
        });
        if self.voices.len() > 24 {
            self.voices.remove(0);
        }
    }

    /// Keep the stream fed. `fear` 0..1 raises the drone and the heartbeat.
    pub fn pump(&mut self, dt: f32) {
        let queued = playback_queue::queued(self.stream).unwrap_or(AHEAD);
        if queued >= AHEAD {
            return;
        }
        let frames = (AHEAD - queued).min(4096) as usize;
        let _ = dt;
        let mut out = Vec::with_capacity(frames * 4);
        let vol = self.volume;
        let quiet = 1.0 - self.silence;
        for f in 0..frames {
            // The drone: three low tones beating against each other, and wind
            // in the walls. It thins out when the house goes quiet.
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            let fr = [43.65f32, 44.1, 65.4 + self.fear * 4.0];
            let mut drone = 0.0;
            for (k, ph) in self.drone_ph.iter_mut().enumerate() {
                *ph += fr[k] / RATE;
                if *ph > 1.0 {
                    *ph -= 1.0;
                }
                drone += (*ph * TAU).sin() * [0.05, 0.05, 0.025][k];
            }
            let x = self.rng.next();
            self.wind.0 += (x - self.wind.0) * 0.01;
            self.wind.1 += (self.wind.0 - self.wind.1) * 0.01;
            let wind = self.wind.1 * 1.6;
            let amb = (drone * (0.6 + self.fear * 0.8) + wind * 0.5) * quiet;
            l += amb;
            r += amb * 0.95;
            // The chase: a heavy pulse twice a second and a high scraping.
            self.chase_amt += (self.chase - self.chase_amt) * (1.0 / RATE) * 3.0;
            if self.chase_amt > 0.01 {
                self.chase_ph += 2.3 / RATE;
                if self.chase_ph > 1.0 {
                    self.chase_ph -= 1.0;
                }
                let tt = self.chase_ph / 2.3;
                let pulse = (TAU * 48.0 * tt).sin() * (-self.chase_ph * 9.0).exp() * 0.9;
                let scrape = ((self.drone_ph[0] * 37.0).fract() * 2.0 - 1.0)
                    * 0.05
                    * (0.6 + 0.4 * (self.chase_ph * TAU * 2.0).sin());
                let c = (pulse + scrape) * self.chase_amt;
                l += c;
                r += c;
            }
            let (mut vl, mut vr) = (0.0f32, 0.0f32);
            for (ti, t) in self.talks.iter_mut().enumerate() {
                // Wait for 150 ms in hand before starting, so the network's
                // jitter does not chop the words.
                if !t.primed && t.q.len() >= 4800 {
                    t.primed = true;
                }
                if !t.primed {
                    self.heard[ti] *= 1.0 - 1.0 / 8000.0;
                    continue;
                }
                match t.q.pop_front() {
                    Some(mut s) => {
                        // A quiet microphone is brought up to a clear voice
                        // (up to 4x), measured only while there is speech.
                        let a = s.abs();
                        if a > 0.004 {
                            t.rms += (a * a - t.rms) * (1.0 / 6400.0);
                            let want = clamp(0.09 / t.rms.sqrt().max(1e-4), 1.0, 4.0);
                            t.agc += (want - t.agc) * (1.0 / 16000.0);
                        }
                        s *= t.agc.max(1.0);
                        if t.muffle > 0.0 {
                            let a = 1.0 - t.muffle;
                            t.lp.0 += (s - t.lp.0) * a * 0.5;
                            t.lp.1 += (t.lp.0 - t.lp.1) * a * 0.5;
                            s = t.lp.1;
                        }
                        vl += s * t.gl;
                        vr += s * t.gr;
                        let e = (s * (t.gl + t.gr) * 0.5).abs();
                        self.heard[ti] += (e - self.heard[ti]) * (1.0 / 8000.0);
                    }
                    None => t.primed = false,
                }
            }
            for v in self.voices.iter_mut() {
                if let Some(s) = self.clips[v.sound].get(v.at) {
                    let mut s = *s;
                    if v.muffle > 0.0 {
                        let a = 1.0 - v.muffle;
                        v.lp.0 += (s - v.lp.0) * a * 0.5;
                        v.lp.1 += (v.lp.0 - v.lp.1) * a * 0.5;
                        s = v.lp.1;
                    }
                    l += s * v.gl;
                    r += s * v.gr;
                }
                v.at += 1;
            }
            // Someone talking turns the game down 8 dB, quickly in and
            // slowly out, so words are never lost under the house.
            let talking = self.heard.iter().any(|h| *h > 0.004);
            let want = if talking { 0.4 } else { 1.0 };
            let rate = if want < self.duck {
                1.0 / 2600.0
            } else {
                1.0 / 19200.0
            };
            self.duck += (want - self.duck) * rate;
            let gv = vol * self.duck;
            let vv = self.voices_volume;
            self.peak_game = self.peak_game.max((l * gv).abs().max((r * gv).abs()));
            self.peak_voice = self.peak_voice.max((vl * vv).abs().max((vr * vv).abs()));
            let lv = soft((l * gv) + vl * vv);
            let rv = soft((r * gv) + vr * vv);
            out.extend_from_slice(&((lv * 30_000.0) as i16).to_le_bytes());
            out.extend_from_slice(&((rv * 30_000.0) as i16).to_le_bytes());
        }
        let clips = &self.clips;
        self.voices.retain(|v| v.at < clips[v.sound].len());
        let _ = playback::write(self.stream, &out);
    }
}
