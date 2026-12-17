// Building triangles. Every vertex is sixteen floats:
//   position xyz, room          (the room decides which lamps reach it)
//   normal xyz, texture layer
//   u, v, glow, unused
//   tint rgb, unused
// The house is built once into one buffer; doors, items, the Keeper and the
// other players are built again each frame into a second one.
use crate::math::*;
use alloc::vec::Vec;
use krate::prelude::*;

pub const FLOATS: usize = 16;

/// How a surface looks: which texture, tinted how, glowing how much, and
/// how many texture repeats a metre.
#[derive(Clone, Copy)]
pub struct Mtl {
    pub layer: u8,
    pub tint: [f32; 3],
    pub glow: f32,
    pub density: f32,
    pub room: u8,
}

pub const fn mtl(layer: u8, tint: [f32; 3]) -> Mtl {
    Mtl {
        layer,
        tint,
        glow: 0.0,
        density: 1.0,
        room: 0,
    }
}

impl Mtl {
    pub const fn room(mut self, r: u8) -> Mtl {
        self.room = r;
        self
    }
    pub const fn glow(mut self, g: f32) -> Mtl {
        self.glow = g;
        self
    }
    pub const fn density(mut self, d: f32) -> Mtl {
        self.density = d;
        self
    }
    pub const fn tint(mut self, t: [f32; 3]) -> Mtl {
        self.tint = t;
        self
    }
}

#[derive(Default)]
pub struct Mesh {
    pub v: Vec<f32>,
}

impl Mesh {
    pub fn new() -> Mesh {
        Mesh { v: Vec::new() }
    }

    pub fn verts(&self) -> usize {
        self.v.len() / FLOATS
    }

    fn vert(&mut self, p: V3, n: V3, uv: (f32, f32), m: &Mtl) {
        self.v.extend_from_slice(&[
            p.x,
            p.y,
            p.z,
            m.room as f32,
            n.x,
            n.y,
            n.z,
            m.layer as f32,
            uv.0,
            uv.1,
            m.glow,
            0.0,
            m.tint[0],
            m.tint[1],
            m.tint[2],
            0.0,
        ]);
    }

    pub fn tri(
        &mut self,
        a: V3,
        b: V3,
        c: V3,
        ua: (f32, f32),
        ub: (f32, f32),
        uc: (f32, f32),
        m: &Mtl,
    ) {
        let n = b.sub(a).cross(c.sub(a)).norm();
        self.vert(a, n, ua, m);
        self.vert(b, n, ub, m);
        self.vert(c, n, uc, m);
    }

    /// A four-cornered face, corners in order around it.
    pub fn quad(&mut self, p: [V3; 4], uv: [(f32, f32); 4], m: &Mtl) {
        self.tri(p[0], p[1], p[2], uv[0], uv[1], uv[2], m);
        self.tri(p[0], p[2], p[3], uv[0], uv[2], uv[3], m);
    }

    /// One face of an axis-aligned box with world-space texture coordinates,
    /// so the pattern runs on across neighbouring boxes.
    fn aa_face(&mut self, axis: usize, at: f32, lo: (f32, f32), hi: (f32, f32), m: &Mtl) {
        // axis 0: the face lies in y-z, 1: in x-z, 2: in x-y.
        let d = m.density;
        let (p, uv): ([V3; 4], [(f32, f32); 4]) = match axis {
            0 => (
                [
                    v3(at, lo.1, lo.0),
                    v3(at, lo.1, hi.0),
                    v3(at, hi.1, hi.0),
                    v3(at, hi.1, lo.0),
                ],
                [
                    (lo.0 * d, -lo.1 * d),
                    (hi.0 * d, -lo.1 * d),
                    (hi.0 * d, -hi.1 * d),
                    (lo.0 * d, -hi.1 * d),
                ],
            ),
            1 => (
                [
                    v3(lo.0, at, lo.1),
                    v3(hi.0, at, lo.1),
                    v3(hi.0, at, hi.1),
                    v3(lo.0, at, hi.1),
                ],
                [
                    (lo.0 * d, lo.1 * d),
                    (hi.0 * d, lo.1 * d),
                    (hi.0 * d, hi.1 * d),
                    (lo.0 * d, hi.1 * d),
                ],
            ),
            _ => (
                [
                    v3(lo.0, lo.1, at),
                    v3(hi.0, lo.1, at),
                    v3(hi.0, hi.1, at),
                    v3(lo.0, hi.1, at),
                ],
                [
                    (lo.0 * d, -lo.1 * d),
                    (hi.0 * d, -lo.1 * d),
                    (hi.0 * d, -hi.1 * d),
                    (lo.0 * d, -hi.1 * d),
                ],
            ),
        };
        self.quad(p, uv, m);
    }

    /// An axis-aligned box; `faces` picks a material per face
    /// (-x, +x, -y, +y, -z, +z). Faces with `None` are left out.
    pub fn cuboid_faces(&mut self, a: V3, b: V3, faces: [Option<Mtl>; 6]) {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        let (z0, z1) = (a.z.min(b.z), a.z.max(b.z));
        if let Some(m) = faces[0] {
            self.aa_face(0, x0, (z0, y0), (z1, y1), &m);
        }
        if let Some(m) = faces[1] {
            self.aa_face(0, x1, (z0, y0), (z1, y1), &m);
        }
        if let Some(m) = faces[2] {
            self.aa_face(1, y0, (x0, z0), (x1, z1), &m);
        }
        if let Some(m) = faces[3] {
            self.aa_face(1, y1, (x0, z0), (x1, z1), &m);
        }
        if let Some(m) = faces[4] {
            self.aa_face(2, z0, (x0, y0), (x1, y1), &m);
        }
        if let Some(m) = faces[5] {
            self.aa_face(2, z1, (x0, y0), (x1, y1), &m);
        }
    }

    pub fn cuboid(&mut self, a: V3, b: V3, m: Mtl) {
        self.cuboid_faces(a, b, [Some(m); 6]);
    }

    /// A box turned and placed freely: centre, three half-axes.
    pub fn obox(&mut self, c: V3, ax: V3, ay: V3, az: V3, m: Mtl) {
        let corner =
            |sx: f32, sy: f32, sz: f32| c.add(ax.scale(sx)).add(ay.scale(sy)).add(az.scale(sz));
        let (lx, ly, lz) = (
            ax.len() * 2.0 * m.density,
            ay.len() * 2.0 * m.density,
            az.len() * 2.0 * m.density,
        );
        let faces: [([f32; 3], [f32; 3], [f32; 3], (f32, f32)); 6] = [
            (
                [1.0, -1.0, -1.0],
                [1.0, -1.0, 1.0],
                [1.0, 1.0, 1.0],
                (lz, ly),
            ),
            (
                [-1.0, -1.0, 1.0],
                [-1.0, -1.0, -1.0],
                [-1.0, 1.0, -1.0],
                (lz, ly),
            ),
            (
                [-1.0, 1.0, -1.0],
                [-1.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                (lz, lx),
            ),
            (
                [-1.0, -1.0, 1.0],
                [-1.0, -1.0, -1.0],
                [1.0, -1.0, -1.0],
                (lz, lx),
            ),
            (
                [-1.0, -1.0, 1.0],
                [1.0, -1.0, 1.0],
                [1.0, 1.0, 1.0],
                (lx, ly),
            ),
            (
                [1.0, -1.0, -1.0],
                [-1.0, -1.0, -1.0],
                [-1.0, 1.0, -1.0],
                (lx, ly),
            ),
        ];
        for (p0, p1, p2, (su, sv)) in faces {
            let a = corner(p0[0], p0[1], p0[2]);
            let b = corner(p1[0], p1[1], p1[2]);
            let cc = corner(p2[0], p2[1], p2[2]);
            let d = a.add(cc.sub(b));
            self.quad(
                [a, b, cc, d],
                [(0.0, sv), (su, sv), (su, 0.0), (0.0, 0.0)],
                &m,
            );
        }
    }

    /// A box turned about the vertical axis only, from its footprint.
    pub fn ybox(&mut self, c: V3, half: V3, yaw: f32, m: Mtl) {
        let (s, co) = yaw.sin_cos();
        let ax = v3(co, 0.0, -s).scale(half.x);
        let az = v3(s, 0.0, co).scale(half.z);
        self.obox(c, ax, v3(0.0, half.y, 0.0), az, m);
    }

    /// A many-sided prism between two points (a bottle, a leg, a pipe).
    pub fn prism(&mut self, a: V3, b: V3, ra: f32, rb: f32, sides: u32, m: Mtl) {
        let d = b.sub(a).norm();
        let helper = if d.y.abs() > 0.9 {
            v3(1.0, 0.0, 0.0)
        } else {
            v3(0.0, 1.0, 0.0)
        };
        let u = d.cross(helper).norm();
        let w = d.cross(u).norm();
        let tau = core::f32::consts::TAU;
        for i in 0..sides {
            let t0 = i as f32 / sides as f32 * tau;
            let t1 = (i + 1) as f32 / sides as f32 * tau;
            let o0 = u.scale(t0.cos()).add(w.scale(t0.sin()));
            let o1 = u.scale(t1.cos()).add(w.scale(t1.sin()));
            let (u0, u1) = (i as f32 / sides as f32, (i + 1) as f32 / sides as f32);
            self.quad(
                [
                    a.add(o0.scale(ra)),
                    a.add(o1.scale(ra)),
                    b.add(o1.scale(rb)),
                    b.add(o0.scale(rb)),
                ],
                [(u0, 1.0), (u1, 1.0), (u1, 0.0), (u0, 0.0)],
                &m,
            );
            if ra > 0.0 {
                self.tri(
                    a,
                    a.add(o1.scale(ra)),
                    a.add(o0.scale(ra)),
                    (0.5, 0.5),
                    (u1, 0.0),
                    (u0, 0.0),
                    &m,
                );
            }
            if rb > 0.0 {
                self.tri(
                    b,
                    b.add(o0.scale(rb)),
                    b.add(o1.scale(rb)),
                    (0.5, 0.5),
                    (u0, 0.0),
                    (u1, 0.0),
                    &m,
                );
            }
        }
    }

    /// Append another mesh moved by `at` and turned by `yaw` about y.
    pub fn place(&mut self, other: &Mesh, at: V3, yaw: f32) {
        let (s, c) = yaw.sin_cos();
        let mut i = 0;
        while i + FLOATS <= other.v.len() {
            let src = &other.v[i..i + FLOATS];
            let (x, z) = (src[0], src[2]);
            let (nx, nz) = (src[4], src[6]);
            self.v.extend_from_slice(&[
                at.x + x * c + z * s,
                at.y + src[1],
                at.z - x * s + z * c,
                src[3],
                nx * c + nz * s,
                src[5],
                -nx * s + nz * c,
            ]);
            self.v.extend_from_slice(&src[7..FLOATS]);
            i += FLOATS;
        }
    }

    /// Set the room of every vertex from `from` on.
    pub fn set_room(&mut self, from_vertex: usize, room: u8) {
        let mut i = from_vertex * FLOATS;
        while i + FLOATS <= self.v.len() {
            self.v[i + 3] = room as f32;
            i += FLOATS;
        }
    }
}
