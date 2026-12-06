// The islands, the trees, the cloud noise, the rings and the glider. All of
// it is generated from one seed at start: the app carries no asset files.
use crate::math::*;
use alloc::vec::Vec;
use krate::prelude::*;

/// Side of the island square in metres. Outside it is open sea.
pub const WORLD: f32 = 6144.0;
pub const SEA_FLOOR: f32 = -45.0;
pub const RING_RADIUS: f32 = 15.0;
pub const RINGS_AHEAD: usize = 6;
/// Where the wind blows FROM, flattened: slopes facing it lift the glider.
pub const WIND: V3 = v3(0.8, 0.0, 0.6);

// ---- noise ------------------------------------------------------------------

fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x1656_67b1);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    h
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Value noise in [-1, 1], repeating every `period` lattice cells (0: never).
pub fn vnoise(x: f32, y: f32, seed: u32, period: i32) -> f32 {
    let xi = x.floor();
    let yi = y.floor();
    let fx = fade(x - xi);
    let fy = fade(y - yi);
    let (mut x0, mut y0) = (xi as i32, yi as i32);
    let (mut x1, mut y1) = (x0 + 1, y0 + 1);
    if period > 0 {
        x0 = x0.rem_euclid(period);
        y0 = y0.rem_euclid(period);
        x1 = x1.rem_euclid(period);
        y1 = y1.rem_euclid(period);
    }
    let a = hash2(x0, y0, seed);
    let b = hash2(x1, y0, seed);
    let c = hash2(x0, y1, seed);
    let d = hash2(x1, y1, seed);
    let v = a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
    v * 2.0 - 1.0
}

pub fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += vnoise(x * freq, y * freq, seed + o * 17, 0) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}

fn ridged(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    let mut weight = 1.0;
    for o in 0..octaves {
        let n = 1.0 - vnoise(x * freq, y * freq, seed + o * 31, 0).abs();
        let n = n * n * weight;
        weight = clamp(n * 1.5, 0.0, 1.0);
        sum += n * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.1;
    }
    sum / norm
}

// ---- terrain ----------------------------------------------------------------

struct Island {
    x: f32,
    z: f32,
    radius: f32,
    peak: f32,
}

pub struct Terrain {
    pub n: usize,
    pub heights: Vec<f32>,
    /// rgba8: normal xyz in 0..1, alpha = how green the ground is.
    pub normals: Vec<u8>,
}

fn islands(seed: u32) -> Vec<Island> {
    // A main island with a long ridge, and smaller ones around it, placed
    // by hand-tuned rules (not by hand): the start looks at a coast.
    let mut list = Vec::new();
    list.push(Island {
        x: 300.0,
        z: -200.0,
        radius: 1500.0,
        peak: 430.0,
    });
    list.push(Island {
        x: -900.0,
        z: 700.0,
        radius: 1100.0,
        peak: 300.0,
    });
    let mut k = 0u32;
    while list.len() < 9 && k < 200 {
        let a = hash2(k as i32, 3, seed) * core::f32::consts::TAU;
        let d = 1100.0 + hash2(k as i32, 5, seed) * 1500.0;
        let x = a.cos() * d;
        let z = a.sin() * d;
        let r = 380.0 + hash2(k as i32, 7, seed) * 520.0;
        let p = 90.0 + hash2(k as i32, 11, seed) * 220.0;
        k += 1;
        if x.abs() + r > WORLD * 0.47 || z.abs() + r > WORLD * 0.47 {
            continue;
        }
        list.push(Island {
            x,
            z,
            radius: r,
            peak: p,
        });
    }
    list
}

fn height_at_raw(x: f32, z: f32, isl: &[Island], seed: u32) -> f32 {
    let mut shape = 0.0f32;
    let mut peak = 0.0f32;
    for i in isl {
        let dx = x - i.x;
        let dz = z - i.z;
        // Coasts wander: the radius breathes with noise.
        let wobble = 1.0 + 0.35 * fbm(x / 700.0 + i.x, z / 700.0, 3, seed + 99);
        let d = (dx * dx + dz * dz).sqrt() / (i.radius * wobble);
        let s = 1.0 - sstep(0.0, 1.0, d);
        if s > shape {
            shape = s;
            peak = i.peak;
        }
    }
    let r = ridged(x / 1100.0, z / 1100.0, 5, seed + 7);
    let n = fbm(x / 500.0, z / 500.0, 5, seed + 13);
    let mut h = shape * shape * peak * (0.35 + 0.95 * r) + n * 18.0 * shape + shape * 30.0 - 26.0;
    // Beaches: flatten the band just above the water.
    if h > 0.0 && h < 10.0 {
        let t = h / 10.0;
        h = 10.0 * t * t * (1.6 - 0.6 * t);
    }
    // The square's edge sinks to open sea.
    let e = (x.abs().max(z.abs()) / (WORLD * 0.5)).min(1.0);
    let edge = sstep(0.86, 0.99, e);
    h + (SEA_FLOOR - h) * edge
}

impl Terrain {
    pub fn generate(n: usize, seed: u32) -> Terrain {
        let isl = islands(seed);
        let mut heights = Vec::with_capacity(n * n);
        let cell = WORLD / (n - 1) as f32;
        for j in 0..n {
            for i in 0..n {
                let x = -WORLD * 0.5 + i as f32 * cell;
                let z = -WORLD * 0.5 + j as f32 * cell;
                heights.push(height_at_raw(x, z, &isl, seed).max(SEA_FLOOR));
            }
        }
        let mut normals = Vec::with_capacity(n * n * 4);
        for j in 0..n {
            for i in 0..n {
                let h = |a: isize, b: isize| -> f32 {
                    let ii = (i as isize + a).clamp(0, n as isize - 1) as usize;
                    let jj = (j as isize + b).clamp(0, n as isize - 1) as usize;
                    heights[jj * n + ii]
                };
                let dx = (h(1, 0) - h(-1, 0)) / (2.0 * cell);
                let dz = (h(0, 1) - h(0, -1)) / (2.0 * cell);
                let nn = v3(-dx, 1.0, -dz).norm();
                let x = -WORLD * 0.5 + i as f32 * cell;
                let z = -WORLD * 0.5 + j as f32 * cell;
                let green = clamp(0.5 + 0.6 * fbm(x / 260.0, z / 260.0, 3, seed + 5), 0.0, 1.0);
                normals.push((nn.x * 127.5 + 127.5) as u8);
                normals.push((nn.y * 127.5 + 127.5) as u8);
                normals.push((nn.z * 127.5 + 127.5) as u8);
                normals.push((green * 255.0) as u8);
            }
        }
        Terrain {
            n,
            heights,
            normals,
        }
    }

    /// The same surface the GPU draws: two triangles per cell, so the glider
    /// touches exactly what the person sees.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let cell = WORLD / (self.n - 1) as f32;
        let gx = (x + WORLD * 0.5) / cell;
        let gz = (z + WORLD * 0.5) / cell;
        if gx < 0.0 || gz < 0.0 || gx >= (self.n - 1) as f32 || gz >= (self.n - 1) as f32 {
            return SEA_FLOOR;
        }
        let i = gx.floor() as usize;
        let j = gz.floor() as usize;
        let fx = gx - i as f32;
        let fz = gz - j as f32;
        let at = |a: usize, b: usize| self.heights[(j + b) * self.n + i + a];
        // Matches the shader's split along the (0,0)-(1,1) diagonal.
        if fx > fz {
            at(0, 0) + (at(1, 0) - at(0, 0)) * fx + (at(1, 1) - at(1, 0)) * fz
        } else {
            at(0, 0) + (at(1, 1) - at(0, 1)) * fx + (at(0, 1) - at(0, 0)) * fz
        }
    }

    /// Trees: on gentle green ground between the beach and the high rock.
    pub fn trees(&self, seed: u32, max: usize) -> Vec<f32> {
        let mut out = Vec::new();
        let step = 15.0;
        let cells = (WORLD / step) as i32;
        let mut count = 0;
        for j in 0..cells {
            for i in 0..cells {
                if count >= max {
                    return out;
                }
                let x = -WORLD * 0.5 + (i as f32 + hash2(i, j, seed + 41)) * step;
                let z = -WORLD * 0.5 + (j as f32 + hash2(i, j, seed + 43)) * step;
                let h = self.height(x, z);
                if !(9.0..260.0).contains(&h) {
                    continue;
                }
                let slope = (self.height(x + 6.0, z) - self.height(x - 6.0, z)).abs()
                    + (self.height(x, z + 6.0) - self.height(x, z - 6.0)).abs();
                if slope > 7.0 {
                    continue;
                }
                let forest = fbm(x / 420.0, z / 420.0, 3, seed + 77);
                let thin = sstep(150.0, 260.0, h);
                if forest + hash2(i, j, seed + 47) * 0.35 - thin * 0.6 < 0.18 {
                    continue;
                }
                let s = 1.0 + hash2(i, j, seed + 53) * 0.9;
                out.extend_from_slice(&[x, h - 0.6, z, s]);
                count += 1;
            }
        }
        out
    }
}

// ---- cloud noise ------------------------------------------------------------

fn worley3(x: f32, y: f32, z: f32, cells: i32, seed: u32) -> f32 {
    let px = x * cells as f32;
    let py = y * cells as f32;
    let pz = z * cells as f32;
    let (cx, cy, cz) = (px.floor() as i32, py.floor() as i32, pz.floor() as i32);
    let mut best = 9.0f32;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (gx, gy, gz) = (cx + dx, cy + dy, cz + dz);
                let h = hash3(
                    gx.rem_euclid(cells),
                    gy.rem_euclid(cells),
                    gz.rem_euclid(cells),
                    seed,
                );
                let fx = gx as f32 + (h & 0x3ff) as f32 / 1023.0;
                let fy = gy as f32 + ((h >> 10) & 0x3ff) as f32 / 1023.0;
                let fz = gz as f32 + ((h >> 20) & 0x3ff) as f32 / 1023.0;
                let d = (fx - px) * (fx - px) + (fy - py) * (fy - py) + (fz - pz) * (fz - pz);
                if d < best {
                    best = d;
                }
            }
        }
    }
    1.0 - clamp(best.sqrt(), 0.0, 1.0)
}

fn vnoise3(x: f32, y: f32, z: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let (fx, fy, fz) = (fade(x - xi), fade(y - yi), fade(z - zi));
    let c = |a: i32, b: i32, d: i32| -> f32 {
        let h = hash3(
            (xi as i32 + a).rem_euclid(period),
            (yi as i32 + b).rem_euclid(period),
            (zi as i32 + d).rem_euclid(period),
            seed,
        );
        (h & 0xffff) as f32 / 65535.0
    };
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = l(c(0, 0, 0), c(1, 0, 0), fx);
    let x10 = l(c(0, 1, 0), c(1, 1, 0), fx);
    let x01 = l(c(0, 0, 1), c(1, 0, 1), fx);
    let x11 = l(c(0, 1, 1), c(1, 1, 1), fx);
    l(l(x00, x10, fy), l(x01, x11, fy), fz)
}

/// A tiling 3D texture, rgba8: r = billowy base (value fbm carved by
/// worley), g/b/a = worley at rising frequencies for eroding edges.
pub fn cloud_noise(size: usize, seed: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * size * 4);
    let s = size as f32;
    for z in 0..size {
        for y in 0..size {
            for x in 0..size {
                let (u, v, w) = (x as f32 / s, y as f32 / s, z as f32 / s);
                let mut f = 0.0;
                let mut amp = 0.5;
                let mut p = 4;
                for o in 0..3 {
                    f += vnoise3(u * p as f32, v * p as f32, w * p as f32, p, seed + o) * amp;
                    amp *= 0.5;
                    p *= 2;
                }
                let w1 = worley3(u, v, w, 4, seed + 10);
                let w2 = worley3(u, v, w, 8, seed + 11);
                let w3 = worley3(u, v, w, 16, seed + 12);
                let wf = w1 * 0.625 + w2 * 0.25 + w3 * 0.125;
                // Perlin-worley: remap the smooth noise by the cells.
                let base = clamp((f / 0.875 - (1.0 - wf) * 0.6) / 0.4 * 0.5 + 0.25, 0.0, 1.0);
                out.push((base * 255.0) as u8);
                out.push((w2 * 255.0) as u8);
                out.push((w3 * 255.0) as u8);
                out.push((worley3(u, v, w, 24, seed + 13) * 255.0) as u8);
            }
        }
    }
    out
}

/// Where clouds may be: a tiling 2D map, r = coverage, g = how tall.
pub fn weather_map(size: usize, seed: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    let period = 8;
    for y in 0..size {
        for x in 0..size {
            let u = x as f32 / size as f32 * period as f32;
            let v = y as f32 / size as f32 * period as f32;
            let mut c = 0.0;
            let mut amp = 0.55;
            let mut p = period;
            let mut f = 1.0;
            for o in 0..4 {
                c += vnoise(u * f, v * f, seed + o * 3, p) * amp;
                amp *= 0.5;
                f *= 2.0;
                p *= 2;
            }
            let t = vnoise(u * 2.0, v * 2.0, seed + 50, period * 2);
            out.push((clamp(c * 0.5 + 0.5, 0.0, 1.0) * 255.0) as u8);
            out.push((clamp(t * 0.5 + 0.5, 0.0, 1.0) * 255.0) as u8);
            out.push(0);
            out.push(255);
        }
    }
    out
}

// ---- the glider and the rings -----------------------------------------------

#[derive(Clone, Copy)]
pub struct Ring {
    pub pos: V3,
    pub yaw: f32,
}

pub struct Glider {
    pub pos: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub speed: f32,
    pub lift: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Flying,
    /// Seconds since the crash.
    Crashed(f32),
}

/// What happened this step, for the sounds and the words on screen.
pub const HEARD_RING: u32 = 1;
pub const HEARD_MISS: u32 = 2;
pub const HEARD_CRASH: u32 = 4;
pub const HEARD_SPLASH: u32 = 8;

/// The most a single ring is worth: a streak of five and on pays five.
pub const STREAK_CAP: u32 = 5;

pub struct Game {
    pub glider: Glider,
    pub rings: Vec<Ring>,
    /// Points this run: each ring pays the streak it extends, up to five.
    pub score: u32,
    pub best: u32,
    /// Rings flown through in a row without missing one.
    pub streak: u32,
    /// The longest streak this run.
    pub longest: u32,
    /// Rings flown through this run.
    pub run_rings: u32,
    /// Metres flown this run.
    pub run_flown: f32,
    /// What the last ring paid, for the "+3" beside the score.
    pub last_gain: u32,
    /// The last crash beat the best score.
    pub new_best: bool,
    pub passed: u32,
    pub missed: u32,
    pub crashes: u32,
    pub phase: Phase,
    pub ring_flash: f32,
    /// Seconds left of the "missed" word.
    pub miss_flash: f32,
    /// After a crash, wait for the person instead of starting again by itself.
    pub hold: bool,
    /// HEARD_* bits since the app last cleared them.
    pub heard: u32,
    /// Whether this run's score can be a best: not while the autopilot flies.
    pub counts: bool,
    path_seed: u32,
    pub flown: f32,
}

pub struct Stick {
    /// -1 (bank left) .. 1 (bank right)
    pub roll: f32,
    /// -1 (dive) .. 1 (climb)
    pub pitch: f32,
}

pub fn forward(yaw: f32, pitch: f32) -> V3 {
    // yaw 0 looks down -z; positive yaw turns right (toward +x).
    v3(
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        -yaw.cos() * pitch.cos(),
    )
}

pub const START: V3 = v3(-200.0, 210.0, 2300.0);

impl Game {
    pub fn new(seed: u32, terrain: &Terrain) -> Game {
        let mut g = Game {
            glider: Glider {
                pos: START,
                yaw: 0.0,
                pitch: -0.05,
                roll: 0.0,
                speed: 30.0,
                lift: 0.0,
            },
            rings: Vec::new(),
            score: 0,
            best: 0,
            streak: 0,
            longest: 0,
            run_rings: 0,
            run_flown: 0.0,
            last_gain: 0,
            new_best: false,
            passed: 0,
            missed: 0,
            crashes: 0,
            phase: Phase::Flying,
            ring_flash: 0.0,
            miss_flash: 0.0,
            hold: false,
            heard: 0,
            counts: true,
            path_seed: seed,
            flown: 0.0,
        };
        g.respawn(terrain);
        g
    }

    /// A fresh run from the start: the score goes into the best first.
    pub fn new_run(&mut self, terrain: &Terrain) {
        if self.counts {
            self.best = self.best.max(self.score);
        }
        self.score = 0;
        self.streak = 0;
        self.longest = 0;
        self.run_rings = 0;
        self.run_flown = 0.0;
        self.last_gain = 0;
        self.new_best = false;
        self.miss_flash = 0.0;
        self.respawn(terrain);
    }

    /// The run so far stops counting (the autopilot flew it): keep where the
    /// glider is, start the score from nothing.
    pub fn reset_score(&mut self) {
        self.score = 0;
        self.streak = 0;
        self.longest = 0;
        self.run_rings = 0;
        self.run_flown = 0.0;
        self.last_gain = 0;
    }

    pub fn respawn(&mut self, terrain: &Terrain) {
        self.glider = Glider {
            pos: START,
            yaw: -0.15,
            pitch: -0.05,
            roll: 0.0,
            speed: 30.0,
            lift: 0.0,
        };
        self.rings.clear();
        self.path_seed = self.path_seed.wrapping_add(1);
        self.fill_rings(terrain);
        self.phase = Phase::Flying;
    }

    /// The next ring on the path: a gentle turn, never a climb a glider
    /// cannot make. A ring that would need one turns the path instead.
    fn next_ring_after(&self, from: V3, yaw: f32, k: u32, terrain: &Terrain) -> Ring {
        let turn = (hash2(k as i32, 1, self.path_seed) - 0.5) * 1.1;
        let mut base = yaw + turn;
        // Lean back toward the islands near the edge.
        let to_centre = v3(-from.x, 0.0, -from.z);
        if to_centre.len() > WORLD * 0.3 {
            let want = to_centre.x.atan2(-to_centre.z);
            base += wrap_angle(want - base) * 0.6;
        }
        let step = 230.0 + hash2(k as i32, 2, self.path_seed) * 150.0;
        let drift = (hash2(k as i32, 3, self.path_seed) - 0.6) * 70.0;
        let mut best: Option<(f32, Ring)> = None;
        for (i, off) in [0.0f32, 0.55, -0.55, 1.1, -1.1, 1.7, -1.7]
            .iter()
            .enumerate()
        {
            let yaw = base + off;
            let dir = v3(yaw.sin(), 0.0, -yaw.cos());
            // The highest ground under the whole leg, not just at its end.
            let mut high = 0.0f32;
            for s in 1..=8 {
                let p = from.add(dir.scale(step * s as f32 / 8.0));
                high = high.max(terrain.height(p.x, p.z));
            }
            let floor = high + 55.0;
            let y = (from.y + drift).max(floor).min(720.0).max(60.0);
            let climb = y - from.y;
            let p = from.add(dir.scale(step));
            let ring = Ring {
                pos: v3(p.x, y, p.z),
                yaw,
            };
            let cost = climb.max(0.0) + i as f32 * 4.0;
            if climb <= 25.0 {
                return ring;
            }
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, ring));
            }
        }
        best.map(|(_, r)| r).unwrap_or(Ring { pos: from, yaw })
    }

    fn fill_rings(&mut self, terrain: &Terrain) {
        let mut k = self.passed + self.missed + self.rings.len() as u32;
        while self.rings.len() < RINGS_AHEAD {
            let (from, yaw) = match self.rings.last() {
                Some(r) => (r.pos, r.yaw),
                None => {
                    let g = &self.glider;
                    (
                        g.pos.add(v3(g.yaw.sin() * 60.0, 0.0, -g.yaw.cos() * 60.0)),
                        g.yaw,
                    )
                }
            };
            let r = self.next_ring_after(from, yaw, k, terrain);
            self.rings.push(r);
            k += 1;
        }
    }

    /// One step of flight. Returns true when a ring was passed this step.
    pub fn step(&mut self, dt: f32, stick: &Stick, terrain: &Terrain) -> bool {
        self.ring_flash = (self.ring_flash - dt * 1.5).max(0.0);
        self.miss_flash = (self.miss_flash - dt).max(0.0);
        if let Phase::Crashed(t) = self.phase {
            let t = t + dt;
            self.phase = Phase::Crashed(t);
            if t > 2.2 && !self.hold {
                self.new_run(terrain);
            }
            return false;
        }
        let g = &mut self.glider;
        let roll_target = stick.roll * 0.95;
        g.roll += (roll_target - g.roll) * (3.0 * dt).min(1.0);
        let mut pitch_target = stick.pitch * 0.42 - 0.05;
        if g.speed < 15.0 {
            // Too slow: the nose drops by itself, as a real wing's would.
            pitch_target = pitch_target.min(-0.25);
        }
        g.pitch += (pitch_target - g.pitch) * (2.2 * dt).min(1.0);
        g.yaw = wrap_angle(g.yaw + 9.81 * g.roll.tan() / g.speed.max(10.0) * dt);
        // Energy: gravity along the path, drag against it.
        let drag = 0.00072 * g.speed * g.speed * (1.0 + 0.35 * g.roll.abs());
        g.speed = clamp(g.speed + (-9.81 * g.pitch.sin() - drag) * dt, 11.0, 75.0);
        // Ridge lift: air pushed up a slope that faces the wind.
        let ground = terrain.height(g.pos.x, g.pos.z);
        let gx = (terrain.height(g.pos.x + 8.0, g.pos.z) - terrain.height(g.pos.x - 8.0, g.pos.z))
            / 16.0;
        let gz = (terrain.height(g.pos.x, g.pos.z + 8.0) - terrain.height(g.pos.x, g.pos.z - 8.0))
            / 16.0;
        let facing = -(gx * WIND.x + gz * WIND.z);
        let agl = g.pos.y - ground.max(0.0);
        let ridge = clamp(facing * 9.0, 0.0, 4.5) * (1.0 - sstep(30.0, 220.0, agl));
        g.lift += (ridge - g.lift) * (1.5 * dt).min(1.0);
        let v = forward(g.yaw, g.pitch)
            .scale(g.speed)
            .add(v3(0.0, g.lift, 0.0));
        let before = g.pos;
        g.pos = g.pos.add(v.scale(dt));
        g.pos.y = g.pos.y.min(1500.0);
        self.flown += v.len() * dt;
        self.run_flown += v.len() * dt;
        let ground = terrain.height(g.pos.x, g.pos.z);
        if g.pos.y < ground + 1.2 || g.pos.y < 0.4 {
            let splash = g.pos.y < 2.0 && ground < 0.5;
            self.phase = Phase::Crashed(0.0);
            self.crashes += 1;
            self.new_best = self.counts && self.score > self.best;
            if self.counts {
                self.best = self.best.max(self.score);
            }
            self.heard |= if splash { HEARD_SPLASH } else { HEARD_CRASH };
            return false;
        }
        // Rings: crossing the plane of the next one, inside its radius.
        let mut hit = false;
        if let Some(r) = self.rings.first().copied() {
            let n = v3(r.yaw.sin(), 0.0, -r.yaw.cos());
            let a = before.sub(r.pos).dot(n);
            let b = self.glider.pos.sub(r.pos).dot(n);
            if a < 0.0 && b >= 0.0 {
                let t = a / (a - b);
                let cross = before.lerp(self.glider.pos, t);
                if cross.sub(r.pos).len() < RING_RADIUS + 1.5 {
                    hit = true;
                    self.streak += 1;
                    self.longest = self.longest.max(self.streak);
                    self.last_gain = self.streak.min(STREAK_CAP);
                    self.score += self.last_gain;
                    self.run_rings += 1;
                    self.heard |= HEARD_RING;
                    self.passed += 1;
                    self.ring_flash = 1.0;
                    self.glider.speed = (self.glider.speed + 7.0).min(75.0);
                    self.glider.lift += 3.0;
                } else {
                    self.missed();
                }
                self.rings.remove(0);
            } else if self.glider.pos.sub(r.pos).len() > 1400.0 {
                // Flown off somewhere else: lay a fresh path from here.
                self.missed();
                self.rings.clear();
            }
        }
        self.fill_rings(terrain);
        hit
    }

    fn missed(&mut self) {
        self.missed += 1;
        if self.streak > 0 || self.score > 0 {
            self.miss_flash = 1.6;
            self.heard |= HEARD_MISS;
        }
        self.streak = 0;
    }

    /// The autopilot: what a person would do to fly the rings.
    pub fn autopilot(&self, terrain: &Terrain) -> Stick {
        let g = &self.glider;
        let Some(r) = self.rings.first() else {
            return Stick {
                roll: 0.0,
                pitch: 0.0,
            };
        };
        let to = r.pos.sub(g.pos);
        let want = to.x.atan2(-to.z);
        let err = wrap_angle(want - g.yaw);
        let flat = (to.x * to.x + to.z * to.z).sqrt().max(1.0);
        let want_pitch = (to.y / flat).atan();
        let mut pitch = clamp((want_pitch - g.pitch) * 3.0 + 0.12, -1.0, 1.0);
        let ahead = g.pos.add(forward(g.yaw, 0.0).scale(90.0));
        if g.pos.y - terrain.height(ahead.x, ahead.z).max(0.0) < 40.0 {
            pitch = 1.0;
        }
        Stick {
            roll: clamp(err * 2.2, -1.0, 1.0),
            pitch,
        }
    }
}
