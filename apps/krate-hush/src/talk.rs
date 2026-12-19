// Voices in the house: the microphone, a small codec, and the packets that
// carry 100 ms of speech through the game room.
//
// 16 kHz mono, IMA-ADPCM at 4 bits a sample: 800 bytes of sound per 100 ms
// packet, about 8 KB a second while someone talks, far under the room's
// 8 KB per message. Push to talk by default, so a silent player sends
// nothing at all.

use alloc::string::String;
use alloc::vec::Vec;

use crate::math::*;
use krate::audio::capture;
use krate::audio::types::{SampleFormat, StreamConfig};
use krate::prelude::*;

pub const RATE: u32 = 16_000;
/// Samples in one packet: 100 ms.
pub const FRAME: usize = 1600;
const HEAD: usize = 24;

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const INDEX: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

/// One end of an ADPCM stream.
#[derive(Clone, Copy, Default)]
pub struct Adpcm {
    pub pred: i32,
    pub index: i32,
}

impl Adpcm {
    fn nibble(&mut self, code: u8) -> i16 {
        let step = STEPS[self.index as usize];
        let mut diff = step >> 3;
        if code & 1 != 0 {
            diff += step >> 2;
        }
        if code & 2 != 0 {
            diff += step >> 1;
        }
        if code & 4 != 0 {
            diff += step;
        }
        if code & 8 != 0 {
            diff = -diff;
        }
        self.pred = (self.pred + diff).clamp(-32768, 32767);
        self.index = (self.index + INDEX[code as usize & 15]).clamp(0, 88);
        self.pred as i16
    }

    pub fn encode(&mut self, pcm: &[i16]) -> Vec<u8> {
        let mut out = Vec::with_capacity(pcm.len().div_ceil(2));
        let mut low = None;
        for &s in pcm {
            let step = STEPS[self.index as usize];
            let mut diff = s as i32 - self.pred;
            let mut code = 0u8;
            if diff < 0 {
                code = 8;
                diff = -diff;
            }
            let mut st = step;
            for bit in [4u8, 2, 1] {
                if diff >= st {
                    code |= bit;
                    diff -= st;
                }
                st >>= 1;
            }
            // Track exactly what the decoder will reconstruct.
            self.nibble(code);
            match low.take() {
                None => low = Some(code),
                Some(l) => out.push(l | (code << 4)),
            }
        }
        if let Some(l) = low {
            out.push(l);
        }
        out
    }

    pub fn decode(&mut self, data: &[u8], samples: usize) -> Vec<i16> {
        let mut out = Vec::with_capacity(samples);
        for &b in data {
            for code in [b & 15, b >> 4] {
                if out.len() < samples {
                    out.push(self.nibble(code));
                }
            }
        }
        out
    }
}

/// A voice packet: who, where they stand, and 100 ms of speech.
pub struct Packet {
    pub from: u8,
    pub seq: u16,
    pub pos: V3,
    pub pcm: Vec<i16>,
}

pub fn pack(from: u8, seq: u16, pos: V3, start: Adpcm, pcm: &[i16]) -> Vec<u8> {
    let mut enc = start;
    let body = enc.encode(pcm);
    let mut out = Vec::with_capacity(HEAD + body.len());
    out.push(b'V');
    out.push(from);
    out.extend_from_slice(&seq.to_le_bytes());
    for v in [pos.x, pos.y, pos.z] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(start.pred as i16).to_le_bytes());
    out.push(start.index as u8);
    out.push(0);
    out.extend_from_slice(&(pcm.len() as u16).to_le_bytes());
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

pub fn unpack(b: &[u8]) -> Option<Packet> {
    if b.len() < HEAD || b[0] != b'V' {
        return None;
    }
    let from = b[1];
    if !(1..=4).contains(&from) {
        return None;
    }
    let seq = u16::from_le_bytes([b[2], b[3]]);
    let f = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let pos = v3(f(4), f(8), f(12));
    if !(pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite()) {
        return None;
    }
    let pred = i16::from_le_bytes([b[16], b[17]]) as i32;
    let index = (b[18] as i32).clamp(0, 88);
    let samples = (u16::from_le_bytes([b[20], b[21]]) as usize).min(FRAME * 2);
    let len = u16::from_le_bytes([b[22], b[23]]) as usize;
    let body = b.get(HEAD..HEAD + len)?;
    let mut dec = Adpcm { pred, index };
    Some(Packet {
        from,
        seq,
        pos,
        pcm: dec.decode(body, samples),
    })
}

#[derive(Clone, PartialEq)]
pub enum MicState {
    /// Never asked for: nothing is recording.
    Off,
    Live,
    /// The person said no, or there is no microphone: say why, keep playing.
    Refused(String),
}

/// The microphone, opened the first time someone talks.
pub struct Mic {
    stream: Option<u64>,
    pub state: MicState,
    buf: Vec<i16>,
    enc: Adpcm,
    seq: u16,
    /// Loudness of the last 100 ms, 0..1, for the meter and for his ears.
    pub level: f32,
    /// Sending now.
    pub talking: bool,
    pub sent: u32,
}

impl Mic {
    pub fn new() -> Mic {
        Mic {
            stream: None,
            state: MicState::Off,
            buf: Vec::new(),
            enc: Adpcm::default(),
            seq: 0,
            level: 0.0,
            talking: false,
            sent: 0,
        }
    }

    /// Ask for the microphone (the system shows its own question).
    pub fn open(&mut self) {
        if self.stream.is_some() || matches!(self.state, MicState::Refused(_)) {
            return;
        }
        let config = StreamConfig {
            sample_rate: RATE,
            channels: 1,
            format: SampleFormat::PcmS16,
            buffer_frames: FRAME as u32,
        };
        match capture::open(config).and_then(|id| capture::start(id).map(|()| id)) {
            Ok(id) => {
                self.stream = Some(id);
                self.state = MicState::Live;
            }
            Err(e) => {
                let why = alloc::format!("{:?}", e).to_ascii_uppercase();
                let words = if why.contains("PERMISSION") || why.contains("DENIED") {
                    "NO MICROPHONE: NOT ALLOWED. YOU CAN STILL HEAR THE OTHERS"
                } else {
                    "NO MICROPHONE HERE. YOU CAN STILL HEAR THE OTHERS"
                };
                self.state = MicState::Refused(String::from(words));
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(id) = self.stream.take() {
            let _ = capture::stop(id);
        }
        if self.state == MicState::Live {
            self.state = MicState::Off;
        }
        self.buf.clear();
    }

    /// Everything heard since last time, cut into packets while `talking`.
    pub fn pump(&mut self, me: u8, pos: V3) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let Some(id) = self.stream else {
            return out;
        };
        match capture::read(id, 32_768) {
            Ok(bytes) => {
                for c in bytes.chunks_exact(2) {
                    self.buf.push(i16::from_le_bytes([c[0], c[1]]));
                }
            }
            Err(e) => {
                let why = alloc::format!("{:?}", e).to_ascii_uppercase();
                self.stream = None;
                self.state = MicState::Refused(String::from(
                    if why.contains("PERMISSION") || why.contains("DENIED") {
                        "NO MICROPHONE: NOT ALLOWED. YOU CAN STILL HEAR THE OTHERS"
                    } else {
                        "NO MICROPHONE HERE. YOU CAN STILL HEAR THE OTHERS"
                    },
                ));
                return out;
            }
        }
        // Never fall more than half a second behind.
        if self.buf.len() > FRAME * 5 {
            let drop = self.buf.len() - FRAME * 5;
            self.buf.drain(..drop);
        }
        while self.buf.len() >= FRAME {
            let frame: Vec<i16> = self.buf.drain(..FRAME).collect();
            let mut sum = 0.0f32;
            for s in &frame {
                let v = *s as f32 / 32768.0;
                sum += v * v;
            }
            self.level = (sum / FRAME as f32).sqrt().min(1.0);
            if self.talking {
                let start = self.enc;
                out.push(pack(me, self.seq, pos, start, &frame));
                // Carry the encoder state on, as the decoder will.
                let _ = self.enc.encode(&frame);
                self.seq = self.seq.wrapping_add(1);
                self.sent += 1;
            } else {
                self.enc = Adpcm::default();
            }
        }
        out
    }
}

/// What a voice sounds like from where you stand: gain each side and how
/// muffled. Quieter with distance, through walls and down floors.
pub fn place(from: V3, ear: V3, right: V3, through_wall: bool) -> (f32, f32, f32) {
    let to = from.sub(ear);
    let d = to.len();
    let reach = 26.0;
    if d > reach {
        return (0.0, 0.0, 0.0);
    }
    let floors = (crate::house::level_of(from.y + 0.2) as i32
        - crate::house::level_of(ear.y + 0.2) as i32)
        .unsigned_abs() as f32;
    // Full and clear within a few steps, then a gentle fall: a friend in
    // the same room is always plain to hear, one across the house faint.
    let near = 1.0 / (1.0 + (d - 2.5).max(0.0) / 6.0);
    let edge = (1.0 - d / reach).max(0.0).sqrt();
    let mut g = 1.25 * near * edge / (1.0 + floors * 0.9);
    if through_wall {
        g *= 0.5;
    }
    let side = if d > 0.01 {
        to.scale(1.0 / d).dot(right)
    } else {
        0.0
    };
    let pan = clamp(side, -1.0, 1.0) * 0.6;
    let a = (pan + 1.0) * core::f32::consts::FRAC_PI_4;
    let muffle = clamp(
        floors * 0.4 + if through_wall { 0.45 } else { 0.0 } + d / reach * 0.15,
        0.0,
        0.8,
    );
    (g * a.cos() * 1.41, g * a.sin() * 1.41, muffle)
}
