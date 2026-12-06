// Every sound is made here from numbers at start: the app carries no audio
// files. The wind is written to the stream as the glider flies (its loudness
// and brightness follow the airspeed); the rest are short sounds loaded once
// and played on top of it.
use crate::math::*;
use alloc::vec::Vec;
use krate::audio::{playback, playback_queue, types};
use krate::prelude::*;

const RATE: f32 = 44_100.0;
/// Keep about this many frames waiting at the speaker: enough that a slow
/// frame never runs it dry, little enough that the wind answers the stick.
const AHEAD: u32 = 3_500;

fn pcm(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        let v = (clamp(*s, -1.0, 1.0) * 32_000.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn seconds(s: f32) -> usize {
    (s * RATE) as usize
}

/// A struck bell: three partials that ring out, brightest first.
fn bell(freq: f32, len: f32, gain: f32) -> Vec<f32> {
    let n = seconds(len);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / RATE;
        let attack = (t / 0.004).min(1.0);
        let tau = core::f32::consts::TAU;
        let s = (tau * freq * t).sin() * (-t * 3.2).exp()
            + 0.45 * (tau * freq * 2.76 * t).sin() * (-t * 6.0).exp()
            + 0.22 * (tau * freq * 5.4 * t).sin() * (-t * 11.0).exp();
        out.push(s * attack * gain);
    }
    out
}

/// A sliding tone: from `f0` to `f1` over its length, soft at both ends.
fn slide(f0: f32, f1: f32, len: f32, gain: f32) -> Vec<f32> {
    let n = seconds(len);
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let k = i as f32 / n as f32;
        let f = f0 + (f1 - f0) * k;
        phase += core::f32::consts::TAU * f / RATE;
        let env = (k / 0.05).min(1.0) * (1.0 - k).powf(1.5);
        out.push((phase.sin() + 0.25 * (phase * 2.0).sin()) * env * gain);
    }
    out
}

/// Filtered noise that dies away: a thump, a splash.
fn burst(len: f32, cutoff: f32, decay: f32, gain: f32, seed: u32) -> Vec<f32> {
    let n = seconds(len);
    let mut out = Vec::with_capacity(n);
    let mut rng = Rng(seed);
    let a = 1.0 - (-core::f32::consts::TAU * cutoff / RATE).exp();
    let (mut lp, mut lp2) = (0.0f32, 0.0f32);
    for i in 0..n {
        let t = i as f32 / RATE;
        lp += (rng.next() - lp) * a;
        lp2 += (lp - lp2) * a;
        out.push(lp2 * 3.0 * (-t * decay).exp() * (t / 0.003).min(1.0) * gain);
    }
    out
}

fn mix(into: &mut Vec<f32>, from: &[f32], at: usize) {
    if into.len() < at + from.len() {
        into.resize(at + from.len(), 0.0);
    }
    for (i, s) in from.iter().enumerate() {
        into[at + i] += s;
    }
}

pub struct Sound {
    stream: u64,
    /// One bell a streak step: the fifth and on ring highest.
    chimes: Vec<u64>,
    miss: Option<u64>,
    crash: Option<u64>,
    splash: Option<u64>,
    click: Option<u64>,
    warn: Option<u64>,
    best: Option<u64>,
    rng: Rng,
    lp: f32,
    lp2: f32,
    wind_gain: f32,
    gust: f32,
    pub muted: bool,
}

impl Sound {
    /// None when the host has no sound to give: the game plays on silent.
    pub fn open() -> Option<Sound> {
        let stream = playback::open(types::StreamConfig {
            sample_rate: 44_100,
            channels: 1,
            format: types::SampleFormat::PcmS16,
            buffer_frames: 1_024,
        })
        .ok()?;
        playback::start(stream).ok()?;
        let load = |samples: Vec<f32>| playback::load_sound(stream, &pcm(&samples)).ok();
        // A major pentatonic from E5: a streak climbs it.
        let chimes = [0.0f32, 2.0, 4.0, 7.0, 9.0]
            .iter()
            .filter_map(|st| load(bell(659.25 * (2.0f32).powf(st / 12.0), 1.4, 0.32)))
            .collect();
        let mut fanfare = Vec::new();
        for (i, f) in [523.25f32, 659.25, 783.99, 1046.5].iter().enumerate() {
            mix(&mut fanfare, &bell(*f, 1.2, 0.22), seconds(0.11) * i);
        }
        let mut splash = burst(1.6, 2_400.0, 2.4, 0.9, 7);
        mix(&mut splash, &burst(0.25, 300.0, 12.0, 0.9, 9), 0);
        Some(Sound {
            stream,
            chimes,
            miss: load(slide(392.0, 262.0, 0.45, 0.22)),
            crash: load(burst(0.9, 420.0, 5.0, 1.0, 3)),
            splash: load(splash),
            click: load(slide(1_400.0, 1_300.0, 0.04, 0.18)),
            warn: load(slide(880.0, 880.0, 0.13, 0.16)),
            best: load(fanfare),
            rng: Rng(0x5eed_1234),
            lp: 0.0,
            lp2: 0.0,
            wind_gain: 0.0,
            gust: 0.0,
            muted: false,
        })
    }

    fn play(&self, s: Option<u64>, gain: f32) {
        if self.muted {
            return;
        }
        if let Some(id) = s {
            let _ = playback::play_sound(self.stream, id, gain);
        }
    }

    pub fn ring(&self, streak: u32) {
        let i = (streak.max(1) as usize - 1).min(self.chimes.len().saturating_sub(1));
        self.play(self.chimes.get(i).copied(), 1.0);
    }
    pub fn miss(&self) {
        self.play(self.miss, 1.0);
    }
    pub fn crash(&self, splash: bool) {
        self.play(if splash { self.splash } else { self.crash }, 1.0);
    }
    pub fn click(&self) {
        self.play(self.click, 1.0);
    }
    pub fn warn(&self) {
        self.play(self.warn, 1.0);
    }
    pub fn best(&self) {
        self.play(self.best, 1.0);
    }

    /// Keep the wind written a little ahead of the speaker. `airspeed` in
    /// metres a second; 0 is silence (paused, crashed or muted).
    pub fn wind(&mut self, airspeed: f32, dt: f32) {
        let want = if self.muted {
            0.0
        } else {
            clamp((airspeed - 8.0) / 50.0, 0.0, 1.0).powf(1.6) * 0.5
        };
        let queued = playback_queue::queued(self.stream).unwrap_or(AHEAD);
        if queued >= AHEAD {
            return;
        }
        let frames = (AHEAD - queued).min(4_096) as usize;
        let cutoff = 250.0 + clamp(airspeed / 60.0, 0.0, 1.0) * 1_400.0;
        let a = 1.0 - (-core::f32::consts::TAU * cutoff / RATE).exp();
        let mut out = Vec::with_capacity(frames);
        let step = 1.0 / RATE;
        let _ = dt;
        for _ in 0..frames {
            self.wind_gain += (want - self.wind_gain) * (step * 3.0);
            // Slow gusts: the wind breathes rather than hisses.
            self.gust += (self.rng.next() * 0.5 - self.gust) * (step * 0.8);
            let n = self.rng.next();
            self.lp += (n - self.lp) * a;
            self.lp2 += (self.lp - self.lp2) * a;
            out.push(self.lp2 * 2.2 * self.wind_gain * (1.0 + self.gust));
        }
        let _ = playback::write(self.stream, &pcm(&out));
    }
}
