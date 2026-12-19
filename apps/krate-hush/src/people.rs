// The other people in the house, as real modelled people: two rigged
// bodies, hair, eyes and brows from Quaternius's Universal Base Characters,
// moved by clips from his Universal Animation Library (both CC0, see
// assets/people/LICENSE.txt), built into assets/people/people.bin by
// tools/people.py.
//
// Each person drawn this frame is posed here, on the CPU (65 joints, a
// handful of clips blended), and queued; people_gpu.rs skins and draws
// them on the GPU in the house's own light. What hangs off a person (the
// torch, a hat, glasses, a hood, a coat's skirt) is built into the frame's
// moving mesh from the posed joints, like everything else that moves.
//
// people.bin, little-endian, every block padded to four bytes:
//   "HSHP" u32 version
//   u16 joints, i8 parent each, the animation rig's pelvis rest (3 f32)
//   u8 bodies; each: rest (t xyz, r xyzw) a joint, inverse bind (3x4 rows)
//     a joint, the skin's mean colour, two head fits (3x4, for hair made on
//     each body's rig), u8 anchors, each (u8 joint, x y z)
//   the two hair textures' mean colours
//   u8 meshes; each: name, u8 body (255 any), u8 rigid (255 skinned, else
//     the rig its head-space vertices were made on), u32 vertices, u32
//     indices, position min and step, uv min and step, then 26 bytes a
//     vertex (u16 xyz, i8 normal, u8 kind, u16 uv, u8 edge, u8 flags,
//     u8 shade, pad, u8 joints, u8 weights) and u16 indices
//   u8 clips; each: name, u16 frames, u8 loops, f32 fps, f32 where the left
//     foot leads, the pelvis a frame, then a joint: u8 constant and its
//     quaternions (i16 xyzw, one or one a frame)
//   u8 textures; each: u16 w, h, a 256-colour palette, an index a pixel
use crate::math::*;
use crate::mesh::*;
use crate::person::{self, Look, Pose};
use crate::tex;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::f32::consts::{PI, TAU};
use krate::prelude::*;

static DATA: &[u8] = include_bytes!("../assets/people/people.bin");

pub const JOINTS: usize = 65;
/// The joints, then the head carrying hair made on the male rig, then on
/// the female rig.
pub const BONES: usize = JOINTS + 2;
/// The most people drawn at once (three others, the character screen, the
/// figures a proof stands in the hall).
pub const SLOTS: usize = 8;

// What each vertex is, as the converter wrote it: 0 skin, 1 top,
// 2 trousers, 3 shoes, 4 hair, 5 eyes, 6 brows (people.wgsl reads them).
const K_LEGS: u8 = 2;

// Anchors, in the converter's order.
const A_EYE_L: usize = 0;
const A_EYE_R: usize = 1;
const A_EAR_L: usize = 4;
const A_EAR_R: usize = 5;
const A_NAPE: usize = 8;
const A_CHEST: usize = 9;
const A_GRIP_R: usize = 11;
const A_BAND: usize = 13;
/// Directions in head space, not places.
const A_UP: usize = 14;
const A_FWD: usize = 15;
/// The band's half width, half depth and the crown's height above it.
const A_BAND_SIZE: usize = 16;

/// An affine transform: three rows of (rotation-and-scale | translation).
#[derive(Clone, Copy, Debug)]
pub struct M34(pub [[f32; 4]; 3]);

impl M34 {
    pub const ID: M34 = M34([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    pub fn mul(&self, o: &M34) -> M34 {
        let a = &self.0;
        let b = &o.0;
        let mut r = [[0.0f32; 4]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            }
            row[3] += a[i][3];
        }
        M34(r)
    }

    pub fn trs(t: [f32; 3], q: [f32; 4]) -> M34 {
        let [x, y, z, w] = q;
        M34([
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - z * w),
                2.0 * (x * z + y * w),
                t[0],
            ],
            [
                2.0 * (x * y + z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - x * w),
                t[1],
            ],
            [
                2.0 * (x * z - y * w),
                2.0 * (y * z + x * w),
                1.0 - 2.0 * (x * x + y * y),
                t[2],
            ],
        ])
    }

    pub fn point(&self, p: V3) -> V3 {
        let m = &self.0;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3],
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3],
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3],
        )
    }

    pub fn dir(&self, p: V3) -> V3 {
        let m = &self.0;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z,
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z,
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z,
        )
    }
}

pub struct Body {
    rest_t: [[f32; 3]; JOINTS],
    ibm: [M34; JOINTS],
    skin_mean: [f32; 3],
    /// Hair made on rig 0 or 1, fitted onto this head.
    fit: [M34; 2],
    anchors: Vec<(u8, V3)>,
    /// A few points on the trousers, for a coat to hang clear of.
    legs: Vec<(V3, [u8; 4], [u8; 4])>,
}

pub struct Part {
    pub name: String,
    pub first_index: u32,
    pub indices: u32,
    pub base_vertex: i32,
}

struct Clip {
    name: String,
    frames: usize,
    fps: f32,
    lead: f32,
    /// Metres over the ground in one loop (0 for one that stands).
    stride: f32,
    looped: bool,
    pelvis: Vec<[f32; 3]>,
    /// For each joint: where its quaternions start, and whether it has one
    /// a frame (or one for the whole clip).
    tracks: Vec<(u32, bool)>,
    quats: Vec<[f32; 4]>,
}

impl Clip {
    fn duration(&self) -> f32 {
        self.frames as f32 / self.fps
    }

    /// Every joint's rotation at `t` seconds (looped or held at the end).
    fn sample(&self, t: f32, out: &mut [[f32; 4]; JOINTS], pelvis: &mut [f32; 3]) {
        let n = self.frames;
        let f = (t * self.fps).max(0.0);
        let (i0, i1, k) = if self.looped {
            let f = f % n as f32;
            let i0 = f as usize % n;
            (i0, (i0 + 1) % n, f - f.floor())
        } else {
            let f = f.min((n - 1) as f32);
            let i0 = (f as usize).min(n - 1);
            ((i0), (i0 + 1).min(n - 1), f - f.floor())
        };
        for (j, o) in out.iter_mut().enumerate() {
            let (s, anim) = self.tracks[j];
            *o = if anim {
                nlerp(self.quats[s as usize + i0], self.quats[s as usize + i1], k)
            } else {
                self.quats[s as usize]
            };
        }
        let (a, b) = (self.pelvis[i0], self.pelvis[i1]);
        *pelvis = [
            a[0] + (b[0] - a[0]) * k,
            a[1] + (b[1] - a[1]) * k,
            a[2] + (b[2] - a[2]) * k,
        ];
    }
}

fn nlerp(a: [f32; 4], b: [f32; 4], k: f32) -> [f32; 4] {
    let d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let s = if d < 0.0 { -1.0 } else { 1.0 };
    let q = [
        a[0] + (b[0] * s - a[0]) * k,
        a[1] + (b[1] * s - a[1]) * k,
        a[2] + (b[2] * s - a[2]) * k,
        a[3] + (b[3] * s - a[3]) * k,
    ];
    qnorm(q)
}

fn qnorm(q: [f32; 4]) -> [f32; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3])
        .sqrt()
        .max(1e-9);
    [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
}

fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

pub struct Rig {
    parents: [i8; JOINTS],
    anim_pelvis: [f32; 3],
    bodies: Vec<Body>,
    hair_mean: [[f32; 3]; 2],
    pub parts: Vec<Part>,
    /// Ready for the GPU: 36 bytes a vertex (see people_gpu.rs).
    pub vertices: Vec<u8>,
    pub indices: Vec<u16>,
    clips: Vec<Clip>,
    /// RGBA, each layer its own size.
    pub textures: Vec<(u32, u32, Vec<u8>)>,
    /// How many textures it came with (they are freed once on the GPU).
    layers: usize,
    names: [usize; 10],
}

pub const GPU_STRIDE: usize = 36;

struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at + n)?;
        self.at += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i8(&mut self) -> Option<i8> {
        Some(self.take(1)?[0] as i8)
    }
    fn u16(&mut self) -> Option<u16> {
        let s = self.take(2)?;
        Some(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        let s = self.take(4)?;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }
    fn v3(&mut self) -> Option<[f32; 3]> {
        Some([self.f32()?, self.f32()?, self.f32()?])
    }
    fn m34(&mut self) -> Option<M34> {
        let mut m = [[0.0f32; 4]; 3];
        for row in m.iter_mut() {
            for v in row.iter_mut() {
                *v = self.f32()?;
            }
        }
        Some(M34(m))
    }
    fn name(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        Some(String::from(core::str::from_utf8(self.take(n)?).ok()?))
    }
    fn pad4(&mut self) {
        self.at = self.at.div_ceil(4) * 4;
    }
}

impl Rig {
    pub fn parse(b: &[u8]) -> Option<Rig> {
        let mut r = Rd { b, at: 0 };
        if r.take(4)? != b"HSHP" || r.u32()? != 1 {
            return None;
        }
        if r.u16()? as usize != JOINTS {
            return None;
        }
        let mut parents = [0i8; JOINTS];
        for p in parents.iter_mut() {
            *p = r.i8()?;
        }
        r.pad4();
        let anim_pelvis = r.v3()?;
        let nb = r.u8()?;
        r.pad4();
        let mut bodies = Vec::new();
        for _ in 0..nb {
            let mut rest_t = [[0.0f32; 3]; JOINTS];
            for t in rest_t.iter_mut() {
                *t = r.v3()?;
                // The rest rotation: the clips carry their own.
                for _ in 0..4 {
                    r.f32()?;
                }
            }
            let mut ibm = [M34::ID; JOINTS];
            for m in ibm.iter_mut() {
                *m = r.m34()?;
            }
            let skin_mean = r.v3()?;
            let fit = [r.m34()?, r.m34()?];
            let na = r.u8()?;
            r.pad4();
            let mut anchors = Vec::new();
            for _ in 0..na {
                let j = r.u8()?;
                r.pad4();
                let p = r.v3()?;
                anchors.push((j, v3(p[0], p[1], p[2])));
            }
            bodies.push(Body {
                rest_t,
                ibm,
                skin_mean,
                fit,
                anchors,
                legs: Vec::new(),
            });
        }
        let hair_mean = [r.v3()?, r.v3()?];
        let nm = r.u8()?;
        r.pad4();
        let mut parts = Vec::new();
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for _ in 0..nm {
            let name = r.name()?;
            let body = r.u8()?;
            let rigid = r.u8()?;
            let nv = r.u32()? as usize;
            let ni = r.u32()? as usize;
            let lo = r.v3()?;
            let st = r.v3()?;
            let ulo = [r.f32()?, r.f32()?];
            let ust = [r.f32()?, r.f32()?];
            let base = vertices.len() / GPU_STRIDE;
            let recs = r.take(nv * 26)?;
            vertices.reserve(nv * GPU_STRIDE);
            let sample = rigid == 255 && name.starts_with("body_");
            for (vi, v) in recs.chunks_exact(26).enumerate() {
                let q = |i: usize| u16::from_le_bytes([v[i], v[i + 1]]) as f32;
                let pos = [
                    lo[0] + q(0) * st[0],
                    lo[1] + q(2) * st[1],
                    lo[2] + q(4) * st[2],
                ];
                if sample && v[9] == K_LEGS && vi % 3 == 0 && pos[1] > 0.4 {
                    if let Some(bd) = bodies.get_mut(body as usize) {
                        bd.legs.push((
                            v3(pos[0], pos[1], pos[2]),
                            [v[18], v[19], v[20], v[21]],
                            [v[22], v[23], v[24], v[25]],
                        ));
                    }
                }
                let uv = [ulo[0] + q(10) * ust[0], ulo[1] + q(12) * ust[1]];
                for f in pos.iter().chain(uv.iter()) {
                    vertices.extend_from_slice(&f.to_le_bytes());
                }
                // normal (snorm8x4), kind/flags/edge/shade (uint8x4),
                // joints (uint8x4), weights (unorm8x4)
                // The fourth part: how much further a coat stands off.
                vertices.extend_from_slice(&[v[6], v[7], v[8], v[17]]);
                vertices.extend_from_slice(&[v[9], v[15], v[14], v[16]]);
                if rigid == 255 {
                    vertices.extend_from_slice(&v[18..26]);
                } else {
                    vertices.extend_from_slice(&[
                        JOINTS as u8 + rigid.min(1),
                        0,
                        0,
                        0,
                        255,
                        0,
                        0,
                        0,
                    ]);
                }
            }
            let first_index = indices.len() as u32;
            let ib = r.take(ni * 2)?;
            for c in ib.chunks_exact(2) {
                indices.push(u16::from_le_bytes([c[0], c[1]]));
            }
            r.pad4();
            parts.push(Part {
                name,
                first_index,
                indices: ni as u32,
                base_vertex: base as i32,
            });
        }
        let nc = r.u8()?;
        r.pad4();
        let mut clips = Vec::new();
        for _ in 0..nc {
            let name = r.name()?;
            let frames = r.u16()? as usize;
            let looped = r.u8()? == 1;
            r.pad4();
            let fps = r.f32()?;
            let lead = r.f32()?;
            let stride = r.f32()?;
            let mut pelvis = Vec::with_capacity(frames);
            for _ in 0..frames {
                pelvis.push(r.v3()?);
            }
            let mut tracks = Vec::with_capacity(JOINTS);
            let mut quats = Vec::new();
            for _ in 0..JOINTS {
                let constant = r.u8()? == 1;
                r.pad4();
                let n = if constant { 1 } else { frames };
                tracks.push((quats.len() as u32, !constant));
                for _ in 0..n {
                    let s = r.take(8)?;
                    let c = |i: usize| i16::from_le_bytes([s[i], s[i + 1]]) as f32 / 32767.0;
                    quats.push(qnorm([c(0), c(2), c(4), c(6)]));
                }
                r.pad4();
            }
            clips.push(Clip {
                name,
                frames,
                fps,
                lead,
                stride,
                looped,
                pelvis,
                tracks,
                quats,
            });
        }
        let nt = r.u8()?;
        r.pad4();
        let mut textures = Vec::new();
        for _ in 0..nt {
            let w = r.u16()? as u32;
            let h = r.u16()? as u32;
            let pal = r.take(768)?;
            let ix = r.take((w * h) as usize)?;
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for &i in ix {
                let c = &pal[i as usize * 3..i as usize * 3 + 3];
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            r.pad4();
            textures.push((w, h, rgba));
        }
        let find = |n: &str| clips.iter().position(|c| c.name == n);
        let names = [
            find("idle")?,
            find("torch")?,
            find("walk")?,
            find("jog")?,
            find("sprint")?,
            find("crouch")?,
            find("crouch_walk")?,
            find("hit")?,
            find("death")?,
            find("hands")?,
        ];
        if bodies.len() != 2 {
            return None;
        }
        Some(Rig {
            parents,
            anim_pelvis,
            bodies,
            hair_mean,
            parts,
            vertices,
            indices,
            clips,
            layers: textures.len(),
            textures,
            names,
        })
    }

    pub fn part(&self, name: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.name == name)
    }
}

// ---- the one rig, and the people queued this frame --------------------------------

/// One posed person, ready for the GPU.
pub struct Inst {
    pub bones: [M34; BONES],
    /// By kind: skin, top, trousers, shoes, hair, eyes, brows, and a trim.
    pub colours: [[f32; 4]; 8],
    /// Top kind, body, top thickness, trouser thickness.
    pub look: [f32; 4],
    /// Room, hair layer, unused, unused.
    pub extra: [f32; 4],
    pub parts: [u16; 6],
}

struct State {
    rig: Option<Rig>,
    tried: bool,
    /// The GPU side came up: people are drawn this way.
    ready: bool,
    queue: Vec<Inst>,
    told: bool,
}

struct Global(UnsafeCell<State>);
// One thread: the app runs on the host's one call at a time.
unsafe impl Sync for Global {}

static STATE: Global = Global(UnsafeCell::new(State {
    rig: None,
    tried: false,
    ready: false,
    queue: Vec::new(),
    told: false,
}));

fn state() -> &'static mut State {
    // SAFETY: Hush runs on one thread and never holds two of these at once
    // across a call that could take another.
    unsafe { &mut *STATE.0.get() }
}

/// The rig, read on first use; None if the file is missing or damaged.
pub fn rig() -> Option<&'static mut Rig> {
    let s = state();
    if !s.tried {
        s.tried = true;
        s.rig = Rig::parse(DATA);
    }
    s.rig.as_mut()
}

/// Called once the GPU side is built (or failed): only then are people
/// drawn the modelled way.
pub fn set_ready(ok: bool) {
    state().ready = ok;
}

pub fn ready() -> bool {
    state().ready
}

/// Shrink the person queued last about a point (the film's child): every
/// bone scaled by `k` toward `about`. False if nobody was queued.
pub fn scale_last(about: V3, k: f32) -> bool {
    let Some(p) = state().queue.last_mut() else {
        return false;
    };
    let s = M34([
        [k, 0.0, 0.0, about.x * (1.0 - k)],
        [0.0, k, 0.0, about.y * (1.0 - k)],
        [0.0, 0.0, k, about.z * (1.0 - k)],
    ]);
    for b in p.bones.iter_mut() {
        *b = s.mul(b);
    }
    true
}

/// The people queued since the last call.
pub fn take() -> Vec<Inst> {
    core::mem::take(&mut state().queue)
}

/// A line for the check run, once.
pub fn report() -> Option<String> {
    let s = state();
    if s.told {
        return None;
    }
    s.told = true;
    let r = s.rig.as_ref()?;
    let verts = r.vertices.len() / GPU_STRIDE;
    let tris: u32 = r.parts.iter().map(|p| p.indices / 3).sum();
    Some(alloc::format!(
        "people:model {} bytes {} parts {} vertices {} triangles {} clips {} textures gpu {}",
        DATA.len(),
        r.parts.len(),
        verts,
        tris,
        r.clips.len(),
        r.layers,
        s.ready
    ))
}

// ---- posing -----------------------------------------------------------------------

const PELVIS: usize = 1;

/// The arm and hand joints on the right side (the converter's order: the
/// right clavicle is joint 31 and the right hand's last finger joint 54).
const RIGHT_ARM: core::ops::Range<usize> = 31..55;
const LEFT_FINGERS: core::ops::Range<usize> = 11..31;
const RIGHT_FINGERS: core::ops::Range<usize> = 35..55;

/// The rules the quick check holds the model to: someone standing stands
/// (their feet do not move however the step cycle turns, K-1428), someone
/// walking steps, and with the model off a person is drawn the old way.
pub fn self_check() -> Option<String> {
    let rig = rig()?;
    let feet = |ps: &Pose| {
        let g = evaluate(rig, 0, ps);
        [
            g[57].point(v3(0.0, 0.0, 0.0)),
            g[62].point(v3(0.0, 0.0, 0.0)),
        ]
    };
    let base = Pose {
        pos: v3(0.0, 0.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        phase: 0.0,
        stride: 0.0,
        run: false,
        crouch: false,
        light: true,
        t: 1.0,
        speed: 0.0,
        down: 0.0,
    };
    let moved = |a: &Pose, b: &Pose| {
        let (fa, fb) = (feet(a), feet(b));
        fa[0].sub(fb[0]).len().max(fa[1].sub(fb[1]).len())
    };
    let turned = Pose { phase: 2.5, ..base };
    let standing = moved(&base, &turned);
    let walk = Pose {
        stride: 1.0,
        speed: 2.3,
        ..base
    };
    let walked = Pose { phase: 2.5, ..walk };
    let walking = moved(&walk, &walked);
    // The old way, with the model switched off for one person.
    let was = state().ready;
    state().ready = false;
    let mut m = Mesh::new();
    person::person(&mut m, &base, &Look::DEFAULT, 0, true);
    state().ready = was;
    let old = m.verts();
    Some(format!(
        "people:check standing {} ({:.4} m) walking {} ({:.2} m) old_way {} ({} vertices)",
        standing < 1e-4,
        standing,
        walking > 0.05,
        walking,
        old > 500,
        old
    ))
}

/// How much of a jog and of a sprint, at `v` m/s: a walk up to 1.5, all
/// jog by 3.1 (Hush's walk, 2.3, is half and half), a sprint by 4.2.
fn gait(v: f32) -> (f32, f32) {
    (sstep(1.5, 3.1, v), sstep(3.3, 4.2, v))
}

/// How fast the step cycle turns, in radians a metre, so the feet keep to
/// the floor at this speed. The old figures' 5.2 when there is no model.
pub fn step_rate(speed: f32, crouch: bool) -> f32 {
    let Some(rig) = rig() else {
        return 5.2;
    };
    let n = &rig.names;
    let b = &rig.bodies[0];
    // The clips were made on a rig of another height.
    let scale = (b.rest_t[PELVIS][2] / rig.anim_pelvis[2].max(0.1)).clamp(0.5, 2.0);
    let len = |c: usize| rig.clips[c].stride.max(0.3) * scale;
    let d = if crouch {
        len(n[6])
    } else {
        let (jog, sprint) = gait(speed);
        len(n[2]) * (1.0 - jog) + (len(n[3]) * (1.0 - sprint) + len(n[4]) * sprint) * jog
    };
    TAU / d
}

/// World transforms of every joint, for this body in this pose.
fn evaluate(rig: &Rig, body: usize, ps: &Pose) -> [M34; JOINTS] {
    let b = &rig.bodies[body];
    let mut acc = [[0.0f32; 4]; JOINTS];
    let mut pel = [0.0f32; 3];
    let mut tmp = [[0.0f32; 4]; JOINTS];
    let mut tp = [0.0f32; 3];
    let mut total = 0.0f32;
    let mut first = true;
    let mut add = |c: usize, t: f32, w: f32, acc: &mut [[f32; 4]; JOINTS], pel: &mut [f32; 3]| {
        if w <= 1e-4 {
            return;
        }
        rig.clips[c].sample(t, &mut tmp, &mut tp);
        for j in 0..JOINTS {
            let q = tmp[j];
            let a = acc[j];
            let s = if !first && a[0] * q[0] + a[1] * q[1] + a[2] * q[2] + a[3] * q[3] < 0.0 {
                -w
            } else {
                w
            };
            acc[j] = [
                a[0] + q[0] * s,
                a[1] + q[1] * s,
                a[2] + q[2] * s,
                a[3] + q[3] * s,
            ];
        }
        for k in 0..3 {
            pel[k] += tp[k] * w;
        }
        total += w;
        first = false;
    };
    let n = &rig.names;
    // Where in the step cycle: the game's left foot leads at 3/4 of a turn.
    let cycle = ((ps.phase - 1.5 * PI) / TAU).rem_euclid(1.0);
    let at = |c: usize| {
        let cl = &rig.clips[c];
        ((cycle + cl.lead) % 1.0) * cl.duration()
    };
    let s = ps.stride.clamp(0.0, 1.0);
    let caught = ps.down > 4.0;
    if caught {
        // Taken: struck, then down on the floor.
        let t = 8.0 - ps.down;
        let hit = rig.clips[n[7]].duration();
        let k = (t / hit).clamp(0.0, 1.0);
        add(n[7], t, 1.0 - k, &mut acc, &mut pel);
        add(n[8], t, k.max(1e-3), &mut acc, &mut pel);
    } else if ps.crouch {
        add(n[5], ps.t, 1.0 - s, &mut acc, &mut pel);
        add(n[6], at(n[6]), s, &mut acc, &mut pel);
    } else {
        add(n[0], ps.t, 1.0 - s, &mut acc, &mut pel);
        let v = if ps.speed > 0.01 {
            ps.speed
        } else if ps.run {
            3.6
        } else {
            1.3
        };
        let (jog, sprint) = gait(v);
        add(n[2], at(n[2]), s * (1.0 - jog), &mut acc, &mut pel);
        add(n[3], at(n[3]), s * jog * (1.0 - sprint), &mut acc, &mut pel);
        add(n[4], at(n[4]), s * jog * sprint, &mut acc, &mut pel);
    }
    let mut rots = acc;
    for q in rots.iter_mut() {
        *q = qnorm(*q);
    }
    let inv = 1.0 / total.max(1e-4);
    let mut pelvis = [pel[0] * inv, pel[1] * inv, pel[2] * inv];
    // The torch held out, over whatever the legs are doing.
    if ps.light && !caught {
        let mut tq = [[0.0f32; 4]; JOINTS];
        let mut tpp = [0.0f32; 3];
        rig.clips[n[1]].sample(ps.t, &mut tq, &mut tpp);
        for j in RIGHT_ARM {
            rots[j] = tq[j];
        }
    }
    // Loose hands, not the clips' fists; the torch hand keeps its grip.
    {
        let mut hq = [[0.0f32; 4]; JOINTS];
        let mut hp = [0.0f32; 3];
        rig.clips[n[9]].sample(0.0, &mut hq, &mut hp);
        let grips = ps.light && !caught;
        for j in LEFT_FINGERS.chain(if grips { 0..0 } else { RIGHT_FINGERS }) {
            rots[j] = hq[j];
        }
    }
    // The clips were made on a body of another height.
    let k = b.rest_t[PELVIS][2] / rig.anim_pelvis[2].max(0.1);
    for p in pelvis.iter_mut() {
        *p *= k;
    }
    // Looking up or down: the neck and head take it between them.
    let look = (ps.pitch * 0.5).clamp(-0.45, 0.45);
    let half = |a: f32| [(-a * 0.5).sin(), 0.0, 0.0, (-a * 0.5).cos()];
    rots[5] = qmul(rots[5], half(look * 0.4));
    rots[6] = qmul(rots[6], half(look * 0.6));
    let mut g = [M34::ID; JOINTS];
    for j in 0..JOINTS {
        let t = if j == PELVIS { pelvis } else { b.rest_t[j] };
        let local = M34::trs(t, rots[j]);
        let p = rig.parents[j];
        g[j] = if p < 0 {
            local
        } else {
            g[p as usize].mul(&local)
        };
    }
    g
}

/// The model faces +z; a player at `yaw` faces look_dir(yaw).
fn placement(pos: V3, yaw: f32) -> M34 {
    let a = yaw + PI;
    let (s, c) = a.sin_cos();
    M34([
        [c, 0.0, s, pos.x],
        [0.0, 1.0, 0.0, pos.y],
        [-s, 0.0, c, pos.z],
    ])
}

fn rgb(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

fn scale3(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// Draw a person the modelled way: pose them, queue them for the GPU and
/// add what they carry and wear on top to `m`. False when people are drawn
/// the old way (no model, no GPU side, or too many at once).
pub fn draw(m: &mut Mesh, ps: &Pose, look: &Look, room: u8) -> bool {
    if !state().ready || state().queue.len() >= SLOTS {
        return false;
    }
    let Some(rig) = rig() else {
        return false;
    };
    let body = (look.body as usize).min(1);
    let g = evaluate(rig, body, ps);
    let w = placement(ps.pos, ps.yaw);
    let b = &rig.bodies[body];
    let mut bones = [M34::ID; BONES];
    for j in 0..JOINTS {
        bones[j] = w.mul(&g[j]).mul(&b.ibm[j]);
    }
    let head = w.mul(&g[6]);
    bones[JOINTS] = head.mul(&b.fit[0]);
    bones[JOINTS + 1] = head.mul(&b.fit[1]);
    let anchor = |a: usize| -> V3 {
        let (j, p) = b.anchors[a];
        w.mul(&g[j as usize]).point(p)
    };

    // Which meshes.
    let tag = if body == 0 { "m" } else { "f" };
    let mut parts = [u16::MAX; 6];
    let mut n = 0;
    let mut add = |name: &str| {
        if let Some(i) = rig.part(name) {
            parts[n] = i as u16;
            n += 1;
        }
    };
    add(&alloc::format!("body_{tag}"));
    add(&alloc::format!("eyes_{tag}"));
    add(&alloc::format!("brows_{tag}"));
    let hat_on = look.hat != person::HAT_NONE;
    let (hair, hair_layer) = match look.hair.min(5) {
        person::HAIR_SHORT => ("hair_parted", 0),
        person::HAIR_CROP => (
            if body == 0 {
                "hair_buzzed"
            } else {
                "hair_buzzed_f"
            },
            0,
        ),
        person::HAIR_LONG => ("hair_long", 1),
        person::HAIR_TIED => ("hair_buns", 1),
        person::HAIR_CURLS => ("hair_parted", 0),
        _ => ("", 0),
    };
    if !hair.is_empty() {
        // Under a hat, buns would stand through it: tie them under.
        if !(hat_on && hair == "hair_buns") {
            add(hair);
        } else {
            add(if body == 0 {
                "hair_buzzed"
            } else {
                "hair_buzzed_f"
            });
        }
    }
    if look.hair == person::HAIR_CURLS {
        add("hair_beard");
    }

    // Colours.
    let sk = person::SKINS[look.skin.min(5) as usize].1;
    let skin = [
        sk[0] / b.skin_mean[0].max(0.05),
        sk[1] / b.skin_mean[1].max(0.05),
        sk[2] / b.skin_mean[2].max(0.05),
    ];
    let hc = person::HAIR_COLS[look.hair_col.min(6) as usize].1;
    let hm = rig.hair_mean[hair_layer];
    // The hair cards' highlights lift fair hair to white: hold it down.
    let fair = 1.0 - 0.25 * ((hc[0] + hc[1] + hc[2]) / 3.0 / 0.75).clamp(0.0, 1.0);
    let hair_t = [
        hc[0] / hm[0].max(0.05) * fair,
        hc[1] / hm[1].max(0.05) * fair,
        hc[2] / hm[2].max(0.05) * fair,
    ];
    // Brows in the hair's colour, darker for fair hair (white brows on a
    // face read as smudges), dark brown on a shaved head.
    let brow_t = if look.hair == person::HAIR_NONE {
        [0.07, 0.05, 0.035]
    } else {
        let lum = 0.3 * hc[0] + 0.59 * hc[1] + 0.11 * hc[2];
        let k = ((lum - 0.12) / 0.3).clamp(0.0, 1.0) * 0.8;
        let dark = [0.13, 0.1, 0.08];
        [
            hc[0] + (dark[0] - hc[0]) * k,
            hc[1] + (dark[1] - hc[1]) * k,
            hc[2] + (dark[2] - hc[2]) * k,
        ]
    };
    let top_c = person::COLOURS[look.top_col.min(7) as usize].1;
    let legs_c = person::LEGS[look.legs.min(5) as usize].1;
    let shoe_c = [0.07, 0.055, 0.045];
    let trim = match look.top.min(3) {
        person::TOP_RAINCOAT => scale3(top_c, 0.55),
        person::TOP_JACKET => [0.08, 0.075, 0.07],
        _ => scale3(top_c, 0.75),
    };
    let colours = [
        rgb(skin, 0.0),
        rgb(top_c, 0.0),
        rgb(legs_c, 0.0),
        rgb(shoe_c, 0.0),
        rgb(hair_t, 0.0),
        [1.0, 1.0, 1.0, 0.0],
        rgb(brow_t, 0.0),
        rgb(trim, 0.0),
    ];
    let thick = match look.top.min(3) {
        person::TOP_HOODIE => 0.016,
        person::TOP_RAINCOAT => 0.019,
        person::TOP_JACKET => 0.014,
        _ => 0.009,
    };
    state().queue.push(Inst {
        bones,
        colours,
        look: [look.top.min(3) as f32, body as f32, thick, 0.006],
        extra: [room as f32, hair_layer as f32, 0.0, 0.0],
        parts,
    });

    // ---- what goes on top, built from the posed joints
    let top_m = mtl(tex::CLOTH, top_c).density(3.0).room(room);
    let top_dark = mtl(tex::CLOTH, scale3(top_c, 0.86)).density(3.0).room(room);
    let fwd = look_dir(ps.yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    match look.top.min(3) {
        person::TOP_HOODIE => {
            // The hood, bunched behind the neck.
            let nape = anchor(A_NAPE);
            let chest = anchor(A_CHEST);
            let spine = w.mul(&g[4]);
            let su = spine.dir(v3(0.0, 1.0, 0.0)).norm();
            let back = fwd.scale(-1.0);
            let c = nape.add(back.scale(0.035)).sub(su.scale(0.01));
            person::egg(m, c, right, su, back, (0.125, 0.085, 0.065), 5, 9, top_dark);
            // The cords, down the front.
            for x in [-0.03f32, 0.03] {
                let a = chest
                    .add(su.scale(0.1))
                    .add(right.scale(x))
                    .add(fwd.scale(0.01));
                m.tube(
                    a,
                    a.sub(su.scale(0.12)).add(fwd.scale(0.012)),
                    0.0022,
                    0.0025,
                    4,
                    right,
                    mtl(tex::CLOTH, scale3(top_c, 0.55)).density(3.0).room(room),
                );
            }
        }
        person::TOP_RAINCOAT => {
            // The skirt of the coat: nearly straight from the waist to just
            // below the knee, a little flare, open at the front, swaying
            // with the legs, never much wider than the hips.
            let at = |j: usize| w.mul(&g[j]).point(v3(0.0, 0.0, 0.0));
            let (hip_l, hip_r, knee_l, knee_r) = (at(55), at(60), at(56), at(61));
            let mid = hip_l.add(hip_r).scale(0.5);
            // Forward, from the hips (the model faces +z, its left hip on +x).
            let side = hip_l.sub(hip_r);
            let side = v3(side.x, 0.0, side.z).norm();
            let fw = side.cross(up).norm();
            let rt = fw.cross(up).norm();
            let waist = mid.add(up.scale(0.1));
            let knees_y = (knee_l.y + knee_r.y) * 0.5;
            let drop = (waist.y - knees_y + 0.05).max(0.2);
            // The trousers where they are this frame (a few dozen skinned
            // points): the hips' size, and where the legs are at each height.
            const NR: usize = 6;
            let mut hx = 0.0f32;
            let mut hz = 0.0f32;
            let mut sum = [(0.0f32, 0.0f32, 0u32); NR];
            let mut near: [Vec<(f32, f32)>; NR] = Default::default();
            let gap = drop / (NR - 1) as f32;
            for (p0, jn, wt) in &b.legs {
                let mut p = v3(0.0, 0.0, 0.0);
                for k in 0..4 {
                    if wt[k] > 0 {
                        let q = bones[jn[k] as usize].point(*p0);
                        p = p.add(q.scale(wt[k] as f32 / 255.0));
                    }
                }
                let rel = p.sub(v3(mid.x, p.y, mid.z));
                let (x, z) = (rel.dot(rt), rel.dot(fw));
                let below = waist.y - p.y;
                if (0.0..0.16).contains(&below) {
                    hx = hx.max(x.abs());
                    hz = hz.max(z.abs());
                }
                for i in 0..NR {
                    let h = drop * i as f32 / (NR - 1) as f32;
                    if (below - h).abs() < gap * 0.75 {
                        sum[i] = (sum[i].0 + x, sum[i].1 + z, sum[i].2 + 1);
                        near[i].push((x, z));
                    }
                }
            }
            let hx = hx.clamp(0.12, 0.2);
            let hz = hz.clamp(0.08, 0.16);
            // Ring i, from the waist (0) down: its centre and its radii.
            let ring = |i: usize| {
                let k = i as f32 / (NR - 1) as f32;
                let (sx, sz, n) = sum[i];
                let (ox, oz) = if n > 0 {
                    (sx / n as f32 * 0.8 * k, sz / n as f32 * 0.8 * k)
                } else {
                    (0.0, 0.0)
                };
                let c = v3(mid.x, waist.y - drop * k, mid.z)
                    .add(rt.scale(ox))
                    .add(fw.scale(oz));
                // The most it may be: the hips and a few centimetres.
                (c, (ox, oz), hx + 0.05 + 0.05 * k, hz + 0.045 + 0.04 * k, k)
            };
            const SIDES: usize = 18;
            let mut pts = [[(v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 0.0)); SIDES + 1]; NR];
            for (i, row) in pts.iter_mut().enumerate() {
                let (c, (ox, oz), rx, rz, k) = ring(i);
                // Open at the front (angle a quarter turn), wider at the hem.
                let open = 0.12 + 0.48 * k;
                for (s_, cell) in row.iter_mut().enumerate() {
                    let a = core::f32::consts::FRAC_PI_2
                        + open
                        + (TAU - 2.0 * open) * s_ as f32 / SIDES as f32;
                    let (dx, dz) = (a.cos() * rx, a.sin() * rz);
                    let most = (dx * dx + dz * dz).sqrt().max(1e-3);
                    let (ux, uz) = (dx / most, dz / most);
                    // Just clear of the trousers, never past the most.
                    let mut need = most * 0.55;
                    for (lx, lz) in &near[i] {
                        need = need.max((lx - ox) * ux + (lz - oz) * uz + 0.028);
                    }
                    let r = need.min(most);
                    let d = rt.scale(ux).add(fw.scale(uz));
                    *cell = (c.add(d.scale(r)), d);
                }
            }
            let coat = mtl(tex::CLOTH, top_c).density(3.0).room(room);
            let lining = mtl(tex::CLOTH, scale3(top_c, 0.45)).density(3.0).room(room);
            for i in 0..NR - 1 {
                for s_ in 0..SIDES {
                    let corner = |di: usize, ds: usize| pts[i + di][s_ + ds];
                    let uv = |di: usize, ds: usize| {
                        ((s_ + ds) as f32 / SIDES as f32 * 3.0, (i + di) as f32 * 0.4)
                    };
                    let q = [corner(0, 0), corner(0, 1), corner(1, 1), corner(1, 0)];
                    let u = [uv(0, 0), uv(0, 1), uv(1, 1), uv(1, 0)];
                    // Outside, then the lining just inside it.
                    for (k, mt, sign) in [(0usize, &coat, 1.0f32), (1, &lining, -1.0)] {
                        let off = if k == 1 { -0.004 } else { 0.0 };
                        let p = |c: (V3, V3)| c.0.add(c.1.scale(off));
                        let order: [usize; 6] = if k == 0 {
                            [0, 1, 2, 0, 2, 3]
                        } else {
                            [0, 2, 1, 0, 3, 2]
                        };
                        for &o in &order {
                            m.vert(p(q[o]), q[o].1.scale(sign), u[o], mt);
                        }
                    }
                }
            }
            // A belt round the top of it.
            let belt = mtl(tex::CLOTH, scale3(top_c, 0.6)).density(3.0).room(room);
            for s_ in 0..SIDES {
                let (a0, n0) = pts[0][s_];
                let (a1, n1) = pts[0][s_ + 1];
                let q = [
                    a0.add(n0.scale(0.006)).sub(up.scale(0.005)),
                    a1.add(n1.scale(0.006)).sub(up.scale(0.005)),
                    a1.add(n1.scale(0.006)).add(up.scale(0.03)),
                    a0.add(n0.scale(0.006)).add(up.scale(0.03)),
                ];
                for (o, nn) in [(0, n0), (1, n1), (2, n1), (0, n0), (2, n1), (3, n0)] {
                    m.vert(q[o], nn, (o as f32 * 0.1, 0.0), &belt);
                }
            }
            let _ = top_m;
        }
        // A jacket's collar is the band round its neckline (people.wgsl).
        _ => {}
    }

    // The torch, in the right hand, pointing where they look.
    if ps.light && ps.down <= 4.0 {
        let grip = anchor(A_GRIP_R);
        let aim = look_dir(ps.yaw, ps.pitch * 0.6 - 0.05);
        m.tube(
            grip.sub(aim.scale(0.08)),
            grip.add(aim.scale(0.08)),
            0.019,
            0.026,
            8,
            up,
            mtl(tex::METAL, [0.25, 0.25, 0.27]).density(3.0).room(room),
        );
        m.tube(
            grip.add(aim.scale(0.08)),
            grip.add(aim.scale(0.086)),
            0.024,
            0.024,
            8,
            up,
            mtl(tex::FLAT, [1.0, 0.95, 0.8]).glow(3.0).room(room),
        );
    }

    // The head's own frame, and the band a hat sits on, both measured on
    // the model's head by the converter.
    let head_m = w.mul(&g[6]);
    let hu = head_m.dir(b.anchors[A_UP].1).norm();
    let hf0 = head_m.dir(b.anchors[A_FWD].1);
    let hf = hf0.sub(hu.scale(hf0.dot(hu))).norm();
    let hr = hf.cross(hu).norm();
    let band = anchor(A_BAND);
    let size = b.anchors[A_BAND_SIZE].1;
    let ear_l = anchor(A_EAR_L);
    let ear_r = anchor(A_EAR_R);
    // Over the hair: how much it adds.
    let pad = match look.hair {
        person::HAIR_LONG | person::HAIR_TIED => 0.022,
        person::HAIR_SHORT | person::HAIR_CURLS => 0.02,
        person::HAIR_NONE => 0.006,
        _ => 0.01,
    };
    let (w0, d0, top_h) = (size.x + pad, size.y + pad, size.z + pad * 0.8);
    let hat_c = scale3(person::COLOURS[look.top_col.min(7) as usize].1, 0.85);
    let cloth = |c: [f32; 3]| mtl(tex::CLOTH, c).density(3.0).room(room);
    // Rings: (height above the band, half width, half depth, forward).
    let dome = |k: f32| (1.0 - k * k).max(0.0).sqrt();
    match look.hat {
        person::HAT_BEANIE => {
            let mut rings = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 8];
            rings[0] = (-0.012, w0 + 0.008, d0 + 0.008, 0.0);
            rings[1] = (0.026, w0 + 0.01, d0 + 0.01, 0.0);
            for (i, r) in rings.iter_mut().enumerate().skip(2) {
                // An ellipse from the fold to a crown a little above the
                // head's, slouching back.
                let th = (i - 1) as f32 / 6.0 * core::f32::consts::FRAC_PI_2 * 0.97;
                let h = 0.026 + (top_h + 0.03 - 0.026) * th.sin();
                let s = th.cos();
                *r = (h, (w0 + 0.006) * s, (d0 + 0.006) * s, -0.012 * th.sin());
            }
            m.lathe(
                band,
                hr,
                hu,
                hf,
                &rings,
                18,
                &|ri, a| {
                    if ri <= 1 {
                        0.012 * (a * 24.0).sin()
                    } else {
                        0.006 * (a * 20.0).sin()
                    }
                },
                cloth(hat_c),
            );
        }
        person::HAT_CAP | person::HAT_FLAT => {
            let flat_cap = look.hat == person::HAT_FLAT;
            let c = if flat_cap { [0.3, 0.25, 0.18] } else { hat_c };
            let rise = if flat_cap { 0.6 } else { 1.0 };
            let mut rings = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 7];
            rings[0] = (-0.004, w0 + 0.002, d0 + 0.002, 0.0);
            for (i, r) in rings.iter_mut().enumerate().skip(1) {
                let k = i as f32 / 6.0;
                let h = (top_h + 0.008) * rise * (1.0 - (1.0 - k) * (1.0 - k));
                let s = dome(k * 0.98);
                let fw = if flat_cap { 0.03 * k } else { 0.0 };
                *r = (
                    h,
                    w0 * s * if flat_cap { 1.0 + 0.06 * k } else { 1.0 },
                    d0 * s,
                    fw,
                );
            }
            m.lathe(band, hr, hu, hf, &rings, 18, &|_, _| 0.0, cloth(c));
            // The peak.
            let pk = band
                .add(hu.scale(0.004))
                .add(hf.scale(d0 + if flat_cap { 0.012 } else { 0.03 }));
            let tilt = hf.sub(hu.scale(0.12)).norm();
            let pu = tilt.cross(hr).scale(-1.0);
            person::egg(
                m,
                pk,
                hr,
                pu.scale(-1.0),
                tilt,
                (w0 * 0.85, 0.006, if flat_cap { 0.03 } else { 0.055 }),
                3,
                12,
                cloth(scale3(c, 0.85)),
            );
        }
        _ => {}
    }
    if look.glasses > 0 {
        let rim = mtl(tex::FLAT, [0.04, 0.035, 0.03]).room(room);
        let round = look.glasses == 1;
        let eyes = [anchor(A_EYE_L), anchor(A_EYE_R)];
        let mut ends = [V3::default(); 2];
        for (i, e) in eyes.iter().enumerate() {
            let side = e.sub(band).dot(hr).signum();
            let c = e.add(hf.scale(0.016));
            let (wd, ht) = if round {
                (0.019, 0.018)
            } else {
                (0.023, 0.016)
            };
            let k = if round { 10 } else { 4 };
            let mut prev = V3::default();
            for j in 0..=k {
                let a = TAU * j as f32 / k as f32 + if round { 0.0 } else { PI * 0.25 };
                let (x, y) = if round {
                    (a.cos() * wd, a.sin() * ht)
                } else {
                    (a.cos().signum() * wd, a.sin().signum() * ht)
                };
                let p = c.add(hr.scale(x)).add(hu.scale(y));
                if j > 0 {
                    m.tube(prev, p, 0.0022, 0.0022, 3, hf, rim);
                }
                prev = p;
            }
            ends[i] = c.add(hr.scale(side * wd));
            let ear = if side > 0.0 { ear_l } else { ear_r };
            let ear = if ear.sub(band).dot(hr).signum() == side {
                ear
            } else if side > 0.0 {
                ear_r
            } else {
                ear_l
            };
            m.tube(
                ends[i],
                ear.sub(hf.scale(0.005)).add(hu.scale(0.01)),
                0.002,
                0.002,
                3,
                hu,
                rim,
            );
        }
        let mid = eyes[0].add(eyes[1]).scale(0.5).add(hf.scale(0.018));
        m.tube(
            mid.sub(hr.scale(0.012)),
            mid.add(hr.scale(0.012)),
            0.002,
            0.002,
            3,
            hu,
            rim,
        );
    }
    true
}
