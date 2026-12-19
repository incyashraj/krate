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

/// A run of the house's triangles that sit together on the ground, and
/// the box round them: the renderer leaves out the runs it cannot see.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub lo: V3,
    pub hi: V3,
    pub first: u32,
    pub count: u32,
    /// Which part of the manor it belongs to (see house::part_of).
    pub part: u8,
}

impl Mesh {
    pub fn new() -> Mesh {
        Mesh { v: Vec::new() }
    }

    /// Reorder the triangles so each `size` metre square of the ground is
    /// one run, and say where the runs are. The picture does not change.
    /// `part` sorts a room into its part of the manor, so a whole part
    /// can be left out when it cannot be seen.
    pub fn into_cells(self, size: f32, part: &dyn Fn(u8) -> u8) -> (Mesh, Vec<Cell>) {
        let tri = FLOATS * 3;
        let n = self.v.len() / tri;
        let key = |t: usize| -> (u8, i32, i32) {
            let b = t * tri;
            let cx = (self.v[b] + self.v[b + FLOATS] + self.v[b + 2 * FLOATS]) / 3.0;
            let cz = (self.v[b + 2] + self.v[b + FLOATS + 2] + self.v[b + 2 * FLOATS + 2]) / 3.0;
            (
                part(self.v[b + 3] as u8),
                (cx / size).floor() as i32,
                (cz / size).floor() as i32,
            )
        };
        let mut order: Vec<(u8, i32, i32, usize)> = (0..n)
            .map(|t| {
                let (p, x, z) = key(t);
                (p, x, z, t)
            })
            .collect();
        order.sort_by(|a, b| (a.0, a.1, a.2, a.3).cmp(&(b.0, b.1, b.2, b.3)));
        let mut out = Vec::with_capacity(self.v.len());
        let mut cells: Vec<Cell> = Vec::new();
        let mut last: Option<(u8, i32, i32)> = None;
        for (p, x, z, t) in order {
            if last != Some((p, x, z)) {
                cells.push(Cell {
                    lo: v3(f32::MAX, f32::MAX, f32::MAX),
                    hi: v3(f32::MIN, f32::MIN, f32::MIN),
                    first: (out.len() / FLOATS) as u32,
                    count: 0,
                    part: p,
                });
                last = Some((p, x, z));
            }
            let c = cells.last_mut().unwrap();
            let b = t * tri;
            for k in 0..3 {
                let p = &self.v[b + k * FLOATS..b + k * FLOATS + 3];
                c.lo = v3(c.lo.x.min(p[0]), c.lo.y.min(p[1]), c.lo.z.min(p[2]));
                c.hi = v3(c.hi.x.max(p[0]), c.hi.y.max(p[1]), c.hi.z.max(p[2]));
            }
            out.extend_from_slice(&self.v[b..b + tri]);
            c.count += 3;
        }
        (Mesh { v: out }, cells)
    }

    pub fn verts(&self) -> usize {
        self.v.len() / FLOATS
    }

    pub fn vert(&mut self, p: V3, n: V3, uv: (f32, f32), m: &Mtl) {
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

    /// A box with its edges and corners bevelled: the edges catch the light
    /// the way real furniture does. Thin or tiny boxes stay sharp.
    pub fn cuboid(&mut self, a: V3, b: V3, m: Mtl) {
        let lo = v3(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z));
        let hi = v3(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z));
        let ext = hi.sub(lo);
        let r = (ext.x.min(ext.y).min(ext.z) * 0.2).min(0.018);
        if r < 0.003 {
            self.cuboid_faces(a, b, [Some(m); 6]);
            return;
        }
        self.bevel(lo, hi, r, &m);
    }

    /// The vertex of a bevelled box at a corner: each axis either at the
    /// box's face (`out`) or pulled in by the bevel.
    fn bev_pt(lo: V3, hi: V3, r: f32, s: [f32; 3], out: [bool; 3]) -> V3 {
        let c = |sg: f32, o: bool, l: f32, h: f32| {
            let e = if sg > 0.0 { h } else { l };
            if o {
                e
            } else {
                e - sg * r
            }
        };
        v3(
            c(s[0], out[0], lo.x, hi.x),
            c(s[1], out[1], lo.y, hi.y),
            c(s[2], out[2], lo.z, hi.z),
        )
    }

    fn uv_of(p: V3, n: V3, d: f32) -> (f32, f32) {
        let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
        if ax >= ay && ax >= az {
            (p.z * d, -p.y * d)
        } else if ay >= az {
            (p.x * d, p.z * d)
        } else {
            (p.x * d, -p.y * d)
        }
    }

    fn poly(&mut self, pts: &[V3], n: V3, m: &Mtl) {
        let d = m.density;
        for i in 1..pts.len() - 1 {
            let (a, b, c) = (pts[0], pts[i], pts[i + 1]);
            self.vert(a, n, Self::uv_of(a, n, d), m);
            self.vert(b, n, Self::uv_of(b, n, d), m);
            self.vert(c, n, Self::uv_of(c, n, d), m);
        }
    }

    pub fn bevel(&mut self, lo: V3, hi: V3, r: f32, m: &Mtl) {
        let p = |s: [f32; 3], o: [bool; 3]| Self::bev_pt(lo, hi, r, s, o);
        let sg = [-1.0f32, 1.0];
        // Faces.
        for axis in 0..3 {
            for s in sg {
                let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
                let mut corners = [v3(0.0, 0.0, 0.0); 4];
                for (k, (su, sw)) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .iter()
                    .enumerate()
                {
                    let mut sv = [0.0f32; 3];
                    let mut o = [false; 3];
                    sv[axis] = s;
                    o[axis] = true;
                    sv[u] = *su;
                    sv[w] = *sw;
                    corners[k] = p(sv, o);
                }
                let mut n = [0.0f32; 3];
                n[axis] = s;
                self.poly(&corners, v3(n[0], n[1], n[2]), m);
            }
        }
        // Edges: between face a (sign sa) and face b (sign sb), along axis c.
        for c in 0..3 {
            let (a, b) = ((c + 1) % 3, (c + 2) % 3);
            for sa in sg {
                for sb in sg {
                    let mk = |sc: f32, a_out: bool| {
                        let mut sv = [0.0f32; 3];
                        let mut o = [false; 3];
                        sv[a] = sa;
                        sv[b] = sb;
                        sv[c] = sc;
                        o[a] = a_out;
                        o[b] = !a_out;
                        p(sv, o)
                    };
                    let mut n = [0.0f32; 3];
                    n[a] = sa * 0.7071;
                    n[b] = sb * 0.7071;
                    self.poly(
                        &[
                            mk(-1.0, true),
                            mk(1.0, true),
                            mk(1.0, false),
                            mk(-1.0, false),
                        ],
                        v3(n[0], n[1], n[2]),
                        m,
                    );
                }
            }
        }
        // Corners.
        for sx in sg {
            for sy in sg {
                for sz in sg {
                    let s = [sx, sy, sz];
                    let pts = [
                        p(s, [true, false, false]),
                        p(s, [false, true, false]),
                        p(s, [false, false, true]),
                    ];
                    self.poly(&pts, v3(sx, sy, sz).scale(0.577), m);
                }
            }
        }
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

    /// A smooth tube between two points: round in cross-section, shaded
    /// round (each vertex has its own normal), capped at both ends.
    #[allow(clippy::too_many_arguments)]
    pub fn tube(&mut self, a: V3, b: V3, ra: f32, rb: f32, sides: u32, side_hint: V3, m: Mtl) {
        let d = b.sub(a);
        let len = d.len().max(1e-5);
        let dn = d.scale(1.0 / len);
        let mut u = side_hint.sub(dn.scale(side_hint.dot(dn)));
        if u.len() < 1e-3 {
            u = if dn.y.abs() > 0.9 {
                v3(1.0, 0.0, 0.0)
            } else {
                v3(0.0, 1.0, 0.0)
            }
            .cross(dn);
        }
        let u = u.norm();
        let w = dn.cross(u).norm();
        let tau = core::f32::consts::TAU;
        let slope = (ra - rb) / len;
        for i in 0..sides {
            let t0 = i as f32 / sides as f32 * tau;
            let t1 = (i + 1) as f32 / sides as f32 * tau;
            let o0 = u.scale(t0.cos()).add(w.scale(t0.sin()));
            let o1 = u.scale(t1.cos()).add(w.scale(t1.sin()));
            let n0 = o0.add(dn.scale(slope)).norm();
            let n1 = o1.add(dn.scale(slope)).norm();
            let (u0, u1) = (i as f32 / sides as f32, (i + 1) as f32 / sides as f32);
            let (p00, p01, p11, p10) = (
                a.add(o0.scale(ra)),
                a.add(o1.scale(ra)),
                b.add(o1.scale(rb)),
                b.add(o0.scale(rb)),
            );
            let vl = len * m.density;
            self.vert(p00, n0, (u0, vl), &m);
            self.vert(p01, n1, (u1, vl), &m);
            self.vert(p11, n1, (u1, 0.0), &m);
            self.vert(p00, n0, (u0, vl), &m);
            self.vert(p11, n1, (u1, 0.0), &m);
            self.vert(p10, n0, (u0, 0.0), &m);
            if ra > 0.0 {
                let n = dn.scale(-1.0);
                self.vert(a, n, (0.5, 0.5), &m);
                self.vert(p01, n, (u1, 0.0), &m);
                self.vert(p00, n, (u0, 0.0), &m);
            }
            if rb > 0.0 {
                self.vert(b, dn, (0.5, 0.5), &m);
                self.vert(p10, dn, (u0, 0.0), &m);
                self.vert(p11, dn, (u1, 0.0), &m);
            }
        }
    }

    /// A ring-by-ring surface of revolution around `axis` through `base`:
    /// each ring is (height, radius x, radius z, centre offset), shaded
    /// smooth. `wobble` bends the outline per angle (folds in cloth).
    pub fn lathe(
        &mut self,
        base: V3,
        right: V3,
        up: V3,
        fwd: V3,
        rings: &[(f32, f32, f32, f32)],
        sides: u32,
        wobble: &dyn Fn(usize, f32) -> f32,
        m: Mtl,
    ) {
        let tau = core::f32::consts::TAU;
        let point = |ri: usize, a: f32| -> V3 {
            let (h, rx, rz, off) = rings[ri];
            let k = 1.0 + wobble(ri, a);
            base.add(up.scale(h))
                .add(fwd.scale(off))
                .add(right.scale(a.cos() * rx * k))
                .add(fwd.scale(a.sin() * rz * k))
        };
        let normal = |ri: usize, a: f32| -> V3 {
            let r0 = ri.saturating_sub(1);
            let r1 = (ri + 1).min(rings.len() - 1);
            let along = point(r1, a).sub(point(r0, a));
            let round = point(ri, a + 0.05).sub(point(ri, a - 0.05));
            round.cross(along).norm()
        };
        for ri in 0..rings.len() - 1 {
            for i in 0..sides {
                let a0 = i as f32 / sides as f32 * tau;
                let a1 = (i + 1) as f32 / sides as f32 * tau;
                let (p00, p01, p10, p11) = (
                    point(ri, a0),
                    point(ri, a1),
                    point(ri + 1, a0),
                    point(ri + 1, a1),
                );
                let (n00, n01, n10, n11) = (
                    normal(ri, a0),
                    normal(ri, a1),
                    normal(ri + 1, a0),
                    normal(ri + 1, a1),
                );
                let d = m.density;
                let (u0, u1) = (a0 / tau * 2.0 * d, a1 / tau * 2.0 * d);
                let (v0, v1) = (-rings[ri].0 * d, -rings[ri + 1].0 * d);
                self.vert(p00, n00, (u0, v0), &m);
                self.vert(p10, n10, (u0, v1), &m);
                self.vert(p11, n11, (u1, v1), &m);
                self.vert(p00, n00, (u0, v0), &m);
                self.vert(p11, n11, (u1, v1), &m);
                self.vert(p01, n01, (u1, v0), &m);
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
