// The rest of the manor, built after the old house into the same mesh:
// the servants' wing east of the garage and the gallery over it, the chapel
// and the family crypt under it, the old passage from the crypt to the
// basement, the greenhouse, the lodge by the gate, and the grounds inside
// the wall. Then the rot that is in every room: stains, cracks, peeling
// paper, cobwebs, dust sheets, writing on the walls.
use crate::house::*;
use crate::math::*;
use crate::mesh::*;
use crate::tex;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::{FRAC_PI_2, PI};
use krate::prelude::*;

/// Geometry drawn straight in world space, all of it in the current room.
pub(crate) fn here(b: &mut Build, f: impl FnOnce(&mut Mesh)) {
    let start = b.mesh.verts();
    f(&mut b.mesh);
    b.mesh.set_room(start, b.room);
}

const STONE: Mtl = mtl(tex::CONCRETE, [0.68, 0.67, 0.64]).density(0.7);
const SLATE: Mtl = mtl(tex::TILE, [0.2, 0.21, 0.24]).density(1.5);
const IRON: Mtl = mtl(tex::METAL, [0.16, 0.16, 0.17]).density(2.0);
const CANDLE: Mtl = mtl(tex::FLAT, [0.78, 0.74, 0.62]);
const BONE: Mtl = mtl(tex::FLAT, [0.62, 0.58, 0.5]);
const DEAD_LEAF: Mtl = mtl(tex::FABRIC, [0.22, 0.2, 0.12]).density(3.0);
const BARK: Mtl = mtl(tex::WOOD, [0.22, 0.2, 0.18]).density(1.5);

/// A pitched roof over x0..x1, z0..z1: eaves at `eave`, the ridge `rise`
/// higher, running along x (or along z), gables closed at the ends.
fn roof(m: &mut Mesh, lo: (f32, f32), hi: (f32, f32), eave: f32, rise: f32, along_x: bool) {
    let (x0, z0) = lo;
    let (x1, z1) = hi;
    let o = 0.35;
    let wall = mtl(tex::BOARDS, [0.4, 0.38, 0.36]);
    if along_x {
        let zm = (z0 + z1) * 0.5;
        let top = eave + rise;
        for (za, zb) in [(z0 - o, zm), (z1 + o, zm)] {
            let ya = eave - rise * o / (zm - z0);
            m.quad(
                [
                    v3(x0 - o, ya, za),
                    v3(x1 + o, ya, za),
                    v3(x1 + o, top, zb),
                    v3(x0 - o, top, zb),
                ],
                [
                    (0.0, 0.0),
                    (x1 - x0, 0.0),
                    (x1 - x0, (zb - za).abs()),
                    (0.0, (zb - za).abs()),
                ],
                &SLATE,
            );
        }
        for x in [x0, x1] {
            m.tri(
                v3(x, eave, z0),
                v3(x, eave, z1),
                v3(x, top, zm),
                (0.0, 0.0),
                (z1 - z0, 0.0),
                ((z1 - z0) * 0.5, rise),
                &wall,
            );
        }
        m.cuboid(
            v3(x0 - o, top - 0.05, zm - 0.08),
            v3(x1 + o, top + 0.08, zm + 0.08),
            SLATE.tint([0.15, 0.15, 0.17]),
        );
        let ya = eave - rise * o / (zm - z0);
        for (ze, wall_z, s) in [(z0 - o, z0, -1.0f32), (z1 + o, z1, 1.0)] {
            gutter(
                m,
                v3(x0 - o, ya, ze),
                v3(x1 + o, ya, ze),
                v3(0.0, 0.0, s),
                wall_z,
                true,
            );
        }
    } else {
        let xm = (x0 + x1) * 0.5;
        let top = eave + rise;
        for (xa, xb) in [(x0 - o, xm), (x1 + o, xm)] {
            let ya = eave - rise * o / (xm - x0);
            m.quad(
                [
                    v3(xa, ya, z0 - o),
                    v3(xa, ya, z1 + o),
                    v3(xb, top, z1 + o),
                    v3(xb, top, z0 - o),
                ],
                [
                    (0.0, 0.0),
                    (z1 - z0, 0.0),
                    (z1 - z0, (xb - xa).abs()),
                    (0.0, (xb - xa).abs()),
                ],
                &SLATE,
            );
        }
        for z in [z0, z1] {
            m.tri(
                v3(x0, eave, z),
                v3(x1, eave, z),
                v3(xm, top, z),
                (0.0, 0.0),
                (x1 - x0, 0.0),
                ((x1 - x0) * 0.5, rise),
                &wall,
            );
        }
        let ya = eave - rise * o / (xm - x0);
        for (xe, wall_x, s) in [(x0 - o, x0, -1.0f32), (x1 + o, x1, 1.0)] {
            gutter(
                m,
                v3(xe, ya, z0 - o),
                v3(xe, ya, z1 + o),
                v3(s, 0.0, 0.0),
                wall_x,
                false,
            );
        }
    }
}

/// A gutter under an eave from `a` to `b`, `out` away from the wall, with
/// a fascia board behind it and a downpipe at each end to the ground,
/// one of them broken off and hanging.
fn gutter(m: &mut Mesh, a: V3, b: V3, out: V3, wall: f32, along_x: bool) {
    let iron = mtl(tex::RUST, [0.26, 0.25, 0.24]).density(3.0);
    let fascia = mtl(tex::WEATHERED, [0.42, 0.4, 0.36]).density(3.0);
    let up = v3(0.0, 1.0, 0.0);
    m.cuboid(
        v3(a.x.min(b.x) - out.x.abs() * 0.0, a.y - 0.16, a.z.min(b.z)).add(out.scale(-0.03)),
        v3(a.x.max(b.x), a.y, a.z.max(b.z)).add(out.scale(0.0)),
        fascia,
    );
    let ga = a.add(out.scale(0.06)).add(v3(0.0, -0.1, 0.0));
    let gb = b.add(out.scale(0.06)).add(v3(0.0, -0.1, 0.0));
    m.prism(ga, gb, 0.06, 0.06, 6, iron);
    let len = if along_x {
        (b.x - a.x).abs()
    } else {
        (b.z - a.z).abs()
    };
    let dir = b.sub(a).scale(1.0 / len.max(0.01));
    for (k, t) in [0.35f32, len - 0.35].iter().enumerate() {
        let top = ga.add(dir.scale(*t));
        let at_wall = if along_x {
            v3(top.x, top.y - 0.35, wall + out.z * 0.09)
        } else {
            v3(wall + out.x * 0.09, top.y - 0.35, top.z)
        };
        m.tube(top, at_wall, 0.035, 0.035, 6, up, iron);
        let foot = if k == 1 { 1.2 } else { -0.05 };
        m.prism(
            at_wall,
            v3(at_wall.x, foot, at_wall.z),
            0.035,
            0.035,
            6,
            iron,
        );
        if k == 1 {
            // The rest of it lying in the grass.
            m.tube(
                v3(at_wall.x + out.x * 0.3, -0.02, at_wall.z + out.z * 0.3),
                v3(
                    at_wall.x + out.x * 0.4 + dir.x * 1.0,
                    -0.02,
                    at_wall.z + out.z * 0.4 + dir.z * 1.0,
                ),
                0.035,
                0.035,
                6,
                up,
                iron,
            );
        } else {
            m.prism(
                v3(at_wall.x, 0.15, at_wall.z),
                v3(at_wall.x, -0.05, at_wall.z).add(out.scale(0.12)),
                0.04,
                0.05,
                6,
                iron,
            );
        }
        let _ = up;
    }
}

/// Words cut into a surface, a pixel font: `at` is the top left, `right`
/// and `down` one pixel each. Runs of lit pixels are single quads.
pub(crate) fn letters(m: &mut Mesh, text: &str, at: V3, right: V3, down: V3, col: &Mtl) {
    let n = right.cross(down).norm().scale(-1.0);
    for (ci, ch) in text.bytes().enumerate() {
        let rows = crate::font::rows(ch);
        for (ry, row) in rows.iter().enumerate() {
            let mut rx = 0;
            while rx < 5 {
                if row & (0x10 >> rx) == 0 {
                    rx += 1;
                    continue;
                }
                let start = rx;
                while rx < 5 && row & (0x10 >> rx) != 0 {
                    rx += 1;
                }
                let x0 = (ci * 6 + start) as f32;
                let x1 = (ci * 6 + rx) as f32;
                let p = |x: f32, y: f32| {
                    at.add(right.scale(x))
                        .add(down.scale(y))
                        .add(n.scale(0.004))
                };
                let y0 = ry as f32;
                m.quad(
                    [p(x0, y0 + 1.0), p(x1, y0 + 1.0), p(x1, y0), p(x0, y0)],
                    [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                    col,
                );
            }
        }
    }
}

/// A dead tree: a leaning trunk forking into bare branches.
fn tree(m: &mut Mesh, base: V3, seed: u32, h: f32) {
    let mut rng = Rng::new(seed);
    let lean = v3(rng.s() * 0.25, 1.0, rng.s() * 0.25).norm();
    let top = base.add(lean.scale(h * 0.55));
    m.tube(base, top, 0.28, 0.17, 7, v3(1.0, 0.0, 0.0), BARK);
    // Roots into the ground.
    for k in 0..4 {
        let a = k as f32 * 1.6 + rng.f();
        let end = base.add(v3(a.cos() * 0.8, -0.15, a.sin() * 0.8));
        m.tube(
            base.add(v3(0.0, 0.3, 0.0)),
            end,
            0.14,
            0.03,
            5,
            v3(0.0, 1.0, 0.0),
            BARK,
        );
    }
    let mut stack: Vec<(V3, V3, f32, u32)> = vec![(top, lean, 0.17, 0)];
    while let Some((p, d, r, depth)) = stack.pop() {
        if depth > 3 {
            continue;
        }
        let n = if depth == 0 { 3 } else { 2 };
        for _ in 0..n {
            let nd = v3(d.x + rng.s() * 0.9, d.y + 0.15, d.z + rng.s() * 0.9).norm();
            let len = h * (0.32 - depth as f32 * 0.06) * (0.7 + rng.f() * 0.5);
            let q = p.add(nd.scale(len));
            let r2 = r * 0.6;
            m.tube(p, q, r, r2, 5, v3(0.0, 1.0, 0.0), BARK);
            stack.push((q, nd, r2, depth + 1));
        }
    }
}

/// A headstone, a little sunk and leaning, with a name worn into it.
fn grave(m: &mut Mesh, at: V3, seed: u32, name: &str) {
    let mut rng = Rng::new(seed);
    let tilt = rng.s() * 0.12;
    let stone = STONE.tint([0.45 + rng.f() * 0.1, 0.44, 0.42]);
    let up = v3(tilt, 1.0, 0.0).norm();
    let right = v3(1.0, -tilt, 0.0).norm();
    let h = 0.7 + rng.f() * 0.35;
    let c = at.add(up.scale(h * 0.5 - 0.1));
    m.obox(
        c,
        right.scale(0.3),
        up.scale(h * 0.5),
        v3(0.0, 0.0, 0.07),
        stone,
    );
    m.tube(
        c.add(up.scale(h * 0.5)).sub(right.scale(0.3)),
        c.add(up.scale(h * 0.5)).add(right.scale(0.3)),
        0.07,
        0.07,
        6,
        v3(0.0, 1.0, 0.0),
        stone,
    );
    // The mound in front, sunk.
    m.cuboid(
        at.add(v3(-0.32, -0.04, 0.12)),
        at.add(v3(0.32, 0.06, 1.7)),
        mtl(tex::DIRT, [0.3, 0.28, 0.24]).density(1.5),
    );
    let cut = mtl(tex::FLAT, [0.16, 0.15, 0.14]);
    let px = 0.018;
    let w = name.len() as f32 * 6.0 * px;
    letters(
        m,
        name,
        c.add(up.scale(h * 0.22))
            .sub(right.scale(w * 0.5))
            .add(v3(0.0, 0.0, 0.072)),
        right.scale(px),
        up.scale(-px),
        &cut,
    );
}

/// A pot with something long dead in it.
fn dead_plant(m: &mut Mesh, at: V3, seed: u32) {
    let mut rng = Rng::new(seed);
    let clay = mtl(tex::DIRT, [0.55, 0.32, 0.22]).density(3.0);
    m.prism(at, at.add(v3(0.0, 0.2, 0.0)), 0.09, 0.12, 8, clay);
    m.prism(
        at.add(v3(0.0, 0.18, 0.0)),
        at.add(v3(0.0, 0.19, 0.0)),
        0.11,
        0.11,
        8,
        mtl(tex::DIRT, [0.18, 0.15, 0.12]),
    );
    for _ in 0..4 {
        let d = v3(rng.s() * 0.6, 1.0, rng.s() * 0.6).norm();
        let tip = at
            .add(v3(0.0, 0.19, 0.0))
            .add(d.scale(0.25 + rng.f() * 0.3));
        m.tube(
            at.add(v3(0.0, 0.19, 0.0)),
            tip,
            0.008,
            0.002,
            3,
            v3(1.0, 0.0, 0.0),
            DEAD_LEAF,
        );
        // A drooped leaf, black at the edge.
        let leaf = tip.add(v3(rng.s() * 0.08, -0.1, rng.s() * 0.08));
        m.tube(tip, leaf, 0.02, 0.003, 3, v3(0.0, 1.0, 0.0), DEAD_LEAF);
    }
}

/// A candle stub on a dish, with a drip down one side.
fn candle(m: &mut Mesh, at: V3, h: f32, lit: bool) {
    m.prism(
        at,
        at.add(v3(0.0, 0.012, 0.0)),
        0.05,
        0.05,
        8,
        mtl(tex::METAL, [0.5, 0.42, 0.28]),
    );
    m.prism(
        at.add(v3(0.0, 0.012, 0.0)),
        at.add(v3(0.0, 0.012 + h, 0.0)),
        0.018,
        0.017,
        8,
        CANDLE,
    );
    m.prism(
        at.add(v3(0.012, 0.012, 0.01)),
        at.add(v3(0.016, 0.012 + h * 0.8, 0.014)),
        0.006,
        0.004,
        4,
        CANDLE,
    );
    if lit {
        let f = at.add(v3(0.0, 0.012 + h + 0.012, 0.0));
        m.prism(
            f.sub(v3(0.0, 0.008, 0.0)),
            f.add(v3(0.0, 0.03, 0.0)),
            0.007,
            0.0,
            5,
            mtl(tex::FLAT, [1.0, 0.75, 0.35]).glow(3.0),
        );
    }
}

/// A dust sheet thrown over something box-shaped, hanging to the floor in
/// folds.
/// An armchair under a dust sheet, its shape showing through.
pub(crate) fn sheeted_chair(m: &mut Mesh) {
    m.cuboid(v3(-0.36, 0.0, -0.36), v3(0.36, 0.42, 0.36), WOOD_M);
    m.cuboid(v3(-0.36, 0.42, 0.18), v3(0.36, 0.95, 0.36), WOOD_M);
    dust_sheet(m, 0.42, 0.42, 0.98, 77);
}

fn dust_sheet(m: &mut Mesh, hw: f32, hd: f32, h: f32, seed: u32) {
    let cloth = mtl(tex::FABRIC, [0.7, 0.68, 0.62]).density(2.5);
    let mut rng = Rng::new(seed);
    m.cuboid(v3(-hw, h - 0.02, -hd), v3(hw, h + 0.02, hd), cloth);
    // Each side: a skirt in folds, dragging on the floor.
    let sides = [
        (v3(-hw, 0.0, -hd), v3(hw, 0.0, -hd), v3(0.0, 0.0, -1.0)),
        (v3(hw, 0.0, -hd), v3(hw, 0.0, hd), v3(1.0, 0.0, 0.0)),
        (v3(hw, 0.0, hd), v3(-hw, 0.0, hd), v3(0.0, 0.0, 1.0)),
        (v3(-hw, 0.0, hd), v3(-hw, 0.0, -hd), v3(-1.0, 0.0, 0.0)),
    ];
    for (a, c, out) in sides {
        let folds = ((c.sub(a).len() / 0.12) as u32).max(3);
        for k in 0..folds {
            let (u0, u1) = (k as f32 / folds as f32, (k + 1) as f32 / folds as f32);
            let flare = |u: f32| 0.03 + 0.03 * (u * folds as f32 * PI).sin().abs();
            let p0 = a.lerp(c, u0);
            let p1 = a.lerp(c, u1);
            let drop = 0.02 + rng.f() * 0.03;
            m.quad(
                [
                    p0.add(out.scale(flare(u0) + 0.06)).add(v3(0.0, drop, 0.0)),
                    p1.add(out.scale(flare(u1) + 0.06)).add(v3(0.0, drop, 0.0)),
                    p1.add(v3(0.0, h, 0.0)),
                    p0.add(v3(0.0, h, 0.0)),
                ],
                [(u0, h), (u1, h), (u1, 0.0), (u0, 0.0)],
                &cloth,
            );
        }
    }
}

/// An iron bedstead for a servant: black rails, a thin mattress.
fn iron_bed(m: &mut Mesh, blanket: [f32; 3]) {
    for (sz, top) in [(-1.0f32, 0.95f32), (1.0, 0.8)] {
        let z = sz * 0.95;
        for sx in [-1.0f32, 1.0] {
            m.prism(
                v3(sx * 0.42, 0.0, z),
                v3(sx * 0.42, top, z),
                0.018,
                0.018,
                6,
                IRON,
            );
        }
        for y in [0.35f32, top - 0.05] {
            m.tube(
                v3(-0.42, y, z),
                v3(0.42, y, z),
                0.012,
                0.012,
                5,
                v3(0.0, 1.0, 0.0),
                IRON,
            );
        }
        for i in 0..6 {
            let x = -0.3 + i as f32 * 0.12;
            m.prism(v3(x, 0.35, z), v3(x, top - 0.05, z), 0.006, 0.006, 4, IRON);
        }
    }
    for sx in [-1.0f32, 1.0] {
        m.tube(
            v3(sx * 0.42, 0.32, -0.95),
            v3(sx * 0.42, 0.32, 0.95),
            0.014,
            0.014,
            5,
            v3(0.0, 1.0, 0.0),
            IRON,
        );
    }
    m.cuboid(
        v3(-0.4, 0.33, -0.92),
        v3(0.4, 0.45, 0.92),
        mtl(tex::FABRIC, [0.6, 0.56, 0.48]).density(2.0),
    );
    m.cuboid(
        v3(-0.41, 0.42, -0.4),
        v3(0.41, 0.5, 0.9),
        mtl(tex::FABRIC, blanket).density(2.0),
    );
    m.cuboid(
        v3(-0.25, 0.45, -0.88),
        v3(0.25, 0.55, -0.6),
        mtl(tex::FABRIC, [0.7, 0.68, 0.6]).density(3.0),
    );
}

/// A long bench with no back.
fn bench(m: &mut Mesh, w: f32) {
    table(m, w, 0.32, 0.45, WOOD_M);
}

/// A church pew, facing -z: seat, back, ends.
fn pew(m: &mut Mesh, w: f32) {
    let wood = mtl(tex::WOOD, [0.42, 0.3, 0.22]).density(2.0);
    let hw = w * 0.5;
    m.cuboid(v3(-hw, 0.42, -0.22), v3(hw, 0.47, 0.2), wood);
    m.cuboid(v3(-hw, 0.47, 0.17), v3(hw, 1.0, 0.22), wood);
    m.cuboid(v3(-hw, 0.0, 0.25), v3(hw, 0.8, 0.29), wood);
    m.cuboid(v3(-hw, 0.1, 0.29), v3(hw, 0.14, 0.45), wood);
    for sx in [-1.0f32, 1.0] {
        m.cuboid(
            v3(sx * hw - 0.03, 0.0, -0.25),
            v3(sx * hw + 0.03, 1.05, 0.3),
            wood.tint([0.38, 0.27, 0.2]),
        );
    }
}

/// A stone coffin; `lid` shoved aside by this much (0 shut).
/// The dumbwaiter's shaft on one floor: a panelled box against the east
/// wall, a hatch in its west face, a brass plate, the bell-pull beside it.
fn dumb_shaft(b: &mut Build, y0: f32, plate: &str) {
    let (x0, x1) = (26.42f32, 26.92f32);
    let (z0, z1) = (2.25f32, 3.05f32);
    let (h0, h1) = (y0 + 0.8, y0 + 1.48);
    let panel = mtl(tex::PANEL, [0.5, 0.4, 0.3]).density(2.0);
    let trim = DARK_WOOD;
    here(b, |m| {
        // The west face, round the hatch.
        m.cuboid(v3(x0, y0, z0), v3(x0 + 0.05, h0, z1), panel);
        m.cuboid(v3(x0, h1, z0), v3(x0 + 0.05, y0 + 2.9, z1), panel);
        m.cuboid(v3(x0, h0, z0), v3(x0 + 0.05, h1, z0 + 0.08), panel);
        m.cuboid(v3(x0, h0, z1 - 0.08), v3(x0 + 0.05, h1, z1), panel);
        // The sides, back to the wall.
        m.cuboid(v3(x0, y0, z0 - 0.04), v3(x1, y0 + 2.9, z0), panel);
        m.cuboid(v3(x0, y0, z1), v3(x1, y0 + 2.9, z1 + 0.04), panel);
        // The dark inside, and the guide rails the car runs in.
        m.cuboid(
            v3(x1 - 0.02, y0, z0),
            v3(x1, y0 + 2.9, z1),
            mtl(tex::FLAT, [0.03, 0.025, 0.02]),
        );
        for z in [z0 + 0.03, z1 - 0.03] {
            m.cuboid(
                v3(x1 - 0.06, y0, z - 0.015),
                v3(x1 - 0.02, y0 + 2.9, z + 0.015),
                IRON,
            );
        }
        // A moulded frame round the hatch and a sill.
        m.cuboid(
            v3(x0 - 0.03, h0 - 0.05, z0 + 0.02),
            v3(x0 + 0.02, h0, z1 - 0.02),
            trim,
        );
        m.cuboid(
            v3(x0 - 0.03, h1, z0 + 0.02),
            v3(x0 + 0.02, h1 + 0.05, z1 - 0.02),
            trim,
        );
        for z in [z0 + 0.02, z1 - 0.07] {
            m.cuboid(v3(x0 - 0.03, h0, z), v3(x0 + 0.02, h1, z + 0.05), trim);
        }
        // Skirting and a cornice so it reads as built in.
        m.cuboid(
            v3(x0 - 0.02, y0, z0 - 0.06),
            v3(x0 + 0.02, y0 + 0.16, z1 + 0.06),
            trim,
        );
        m.cuboid(
            v3(x0 - 0.04, y0 + 2.75, z0 - 0.06),
            v3(x0 + 0.02, y0 + 2.82, z1 + 0.06),
            trim,
        );
        // The brass plate over the hatch.
        let brass = mtl(tex::METAL, [0.62, 0.48, 0.24]).density(3.0);
        m.cuboid(
            v3(x0 - 0.035, h1 + 0.1, z0 + 0.1),
            v3(x0 - 0.03, h1 + 0.22, z1 - 0.1),
            brass,
        );
        let px = 0.0085;
        let w = (plate.len() * 6 - 1) as f32 * px;
        letters(
            m,
            plate,
            v3(x0 - 0.036, h1 + 0.19, (z0 + z1) * 0.5 + w * 0.5),
            v3(0.0, 0.0, -px),
            v3(0.0, -px, 0.0),
            &mtl(tex::FLAT, [0.1, 0.08, 0.05]),
        );
        // The bell-pull: a cord down the wall to a wooden toggle.
        let rope = mtl(tex::FABRIC, [0.5, 0.44, 0.34]);
        m.tube(
            v3(x0 - 0.04, y0 + 2.6, z1 + 0.15),
            v3(x0 - 0.04, y0 + 1.2, z1 + 0.15),
            0.008,
            0.008,
            4,
            v3(1.0, 0.0, 0.0),
            rope,
        );
        m.prism(
            v3(x0 - 0.04, y0 + 1.2, z1 + 0.15),
            v3(x0 - 0.04, y0 + 1.06, z1 + 0.15),
            0.02,
            0.016,
            8,
            WOOD_M,
        );
    });
    b.solid(v3(x0, y0, z0 - 0.04), v3(x1, y0 + 2.9, z1 + 0.04));
}

fn stone_coffin(m: &mut Mesh, len: f32, w: f32, lid: f32) {
    // A carved tomb chest: a moulded plinth, corner pilasters, sunk panels
    // with a cross or a rosette in each, a rim, and a heavy chamfered lid.
    let hl = len * 0.5;
    let hw = w * 0.5;
    let s = mtl(tex::WEATHERED, [0.62, 0.6, 0.57]).density(0.8);
    let deep = mtl(tex::WEATHERED, [0.4, 0.39, 0.37]).density(0.8);
    let hollow = mtl(tex::FLAT, [0.03, 0.025, 0.025]);
    m.cuboid(
        v3(-hw - 0.06, 0.0, -hl - 0.06),
        v3(hw + 0.06, 0.08, hl + 0.06),
        s,
    );
    m.bevel(
        v3(-hw - 0.035, 0.08, -hl - 0.035),
        v3(hw + 0.035, 0.14, hl + 0.035),
        0.02,
        &s,
    );
    // The chest walls, a little inside the pilasters and rim.
    let (y0, y1) = (0.14f32, 0.56f32);
    m.cuboid(v3(-hw, y0, -hl), v3(-hw + 0.07, y1, hl), deep);
    m.cuboid(v3(hw - 0.07, y0, -hl), v3(hw, y1, hl), deep);
    m.cuboid(v3(-hw, y0, -hl), v3(hw, y1, -hl + 0.07), deep);
    m.cuboid(v3(-hw, y0, hl - 0.07), v3(hw, y1, hl), deep);
    m.cuboid(
        v3(-hw + 0.07, y0, -hl + 0.07),
        v3(hw - 0.07, y0 + 0.02, hl - 0.07),
        hollow,
    );
    m.bevel(
        v3(-hw - 0.025, y1, -hl - 0.025),
        v3(hw + 0.025, 0.6, hl + 0.025),
        0.012,
        &s,
    );
    for (x, z) in [(-hw, -hl), (hw, -hl), (-hw, hl), (hw, hl)] {
        m.cuboid(
            v3(x - 0.045, y0, z - 0.045),
            v3(x + 0.045, y1, z + 0.045),
            s,
        );
    }
    // Panels along the long sides (x = +-hw), and one at each end.
    let n = ((len / 0.55) as i32).max(2);
    let pw = len / n as f32;
    for side in [-1.0f32, 1.0] {
        let x = side * (hw + 0.012);
        for i in 0..n {
            let zc = -hl + pw * (i as f32 + 0.5);
            if i > 0 {
                let zs = -hl + pw * i as f32;
                m.cuboid(
                    v3(x - 0.012, y0, zs - 0.025),
                    v3(x + 0.012, y1, zs + 0.025),
                    s,
                );
            }
            // The panel's frame.
            let (a, b) = (zc - pw * 0.5 + 0.07, zc + pw * 0.5 - 0.07);
            for (za, zb, ya, yb) in [
                (a, b, y0 + 0.05, y0 + 0.075),
                (a, b, y1 - 0.075, y1 - 0.05),
                (a, a + 0.025, y0 + 0.05, y1 - 0.05),
                (b - 0.025, b, y0 + 0.05, y1 - 0.05),
            ] {
                m.cuboid(v3(x - 0.008, ya, za), v3(x + 0.008, yb, zb), s);
            }
            let yc = (y0 + y1) * 0.5;
            if i % 2 == 0 {
                m.cuboid(
                    v3(x - 0.01, yc - 0.1, zc - 0.018),
                    v3(x + 0.01, yc + 0.11, zc + 0.018),
                    s,
                );
                m.cuboid(
                    v3(x - 0.01, yc + 0.02, zc - 0.07),
                    v3(x + 0.01, yc + 0.055, zc + 0.07),
                    s,
                );
            } else {
                for k in 0..4 {
                    let a = k as f32 * FRAC_PI_2;
                    let c = v3(x, yc + a.sin() * 0.045, zc + a.cos() * 0.045);
                    m.prism(
                        c.sub(v3(side * 0.01, 0.0, 0.0)),
                        c.add(v3(side * 0.01, 0.0, 0.0)),
                        0.04,
                        0.04,
                        8,
                        s,
                    );
                }
                let c = v3(x, yc, zc);
                m.prism(c, c.add(v3(side * 0.018, 0.0, 0.0)), 0.025, 0.02, 8, deep);
            }
        }
    }
    for side in [-1.0f32, 1.0] {
        let z = side * (hl + 0.012);
        m.cuboid(
            v3(-hw * 0.55, y0 + 0.05, z - 0.008),
            v3(hw * 0.55, y1 - 0.05, z + 0.008),
            s,
        );
        m.cuboid(
            v3(-0.018, y0 + 0.09, z - 0.02),
            v3(0.018, y1 - 0.08, z + 0.02),
            deep,
        );
        m.cuboid(
            v3(-hw * 0.3, y1 - 0.17, z - 0.02),
            v3(hw * 0.3, y1 - 0.135, z + 0.02),
            deep,
        );
    }
    // The lid: a slab with chamfered edges, its top flat for the names,
    // a raised border round it.
    let (lx0, lx1) = (-hw - 0.04 + lid, hw + 0.04 + lid);
    m.bevel(v3(lx0, 0.6, -hl - 0.04), v3(lx1, 0.7, hl + 0.04), 0.03, &s);
    for (xa, xb, za, zb) in [
        (lx0 + 0.04, lx1 - 0.04, -hl, -hl + 0.035),
        (lx0 + 0.04, lx1 - 0.04, hl - 0.035, hl),
        (lx0 + 0.04, lx0 + 0.075, -hl, hl),
        (lx1 - 0.075, lx1 - 0.04, -hl, hl),
    ] {
        m.cuboid(v3(xa, 0.7, za), v3(xb, 0.712, zb), s);
    }
}

/// A weeping angel on a stepped plinth, facing -z: a robe in deep folds,
/// her head bowed into her hands, great feathered wings half folded.
fn weeping_angel(m: &mut Mesh, p: V3) {
    let s = mtl(tex::WEATHERED, [0.66, 0.65, 0.62]).density(1.6);
    let deep = mtl(tex::WEATHERED, [0.42, 0.42, 0.4]).density(1.6);
    // The plinth: a step, a die with a sunk panel, a cornice.
    m.bevel(
        p.add(v3(-0.5, 0.0, -0.5)),
        p.add(v3(0.5, 0.18, 0.5)),
        0.03,
        &s,
    );
    m.cuboid(
        p.add(v3(-0.38, 0.18, -0.38)),
        p.add(v3(0.38, 0.78, 0.38)),
        s,
    );
    m.cuboid(
        p.add(v3(-0.28, 0.28, -0.39)),
        p.add(v3(0.28, 0.68, -0.38)),
        deep,
    );
    m.bevel(
        p.add(v3(-0.45, 0.78, -0.45)),
        p.add(v3(0.45, 0.9, 0.45)),
        0.03,
        &s,
    );
    letters(
        m,
        "AT REST",
        p.add(v3(0.2, 0.52, -0.392)),
        v3(-0.016, 0.0, 0.0),
        v3(0.0, -0.016, 0.0),
        &mtl(tex::FLAT, [0.06, 0.06, 0.055]),
    );
    let base = p.add(v3(0.0, 0.9, 0.0));
    // The robe: wide at the hem, gathered at the waist, folds all down it.
    m.lathe(
        base,
        v3(1.0, 0.0, 0.0),
        v3(0.0, 1.0, 0.0),
        v3(0.0, 0.0, 1.0),
        &[
            (0.0, 0.3, 0.27, 0.0),
            (0.08, 0.29, 0.26, 0.0),
            (0.5, 0.23, 0.2, 0.0),
            (0.85, 0.17, 0.14, 0.0),
            (1.0, 0.16, 0.12, 0.0),
            (1.2, 0.19, 0.13, -0.01),
            (1.32, 0.18, 0.12, -0.02),
            (1.4, 0.07, 0.06, -0.04),
        ],
        20,
        &|ri, a| {
            if ri < 4 {
                0.07 * (a * 7.0).sin() * (1.0 - ri as f32 * 0.2)
            } else {
                0.02 * (a * 5.0).sin()
            }
        },
        s,
    );
    // The head, bowed forward, a veil over it.
    let head = base.add(v3(0.0, 1.46, -0.1));
    m.lathe(
        head.sub(v3(0.0, 0.08, 0.0)),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 0.94, -0.34),
        v3(0.0, 0.34, 0.94),
        &[
            (0.0, 0.05, 0.05, 0.0),
            (0.05, 0.095, 0.1, 0.01),
            (0.14, 0.105, 0.115, 0.01),
            (0.22, 0.08, 0.09, 0.0),
            (0.27, 0.0, 0.0, 0.0),
        ],
        12,
        &|_, _| 0.0,
        s,
    );
    m.lathe(
        head.sub(v3(0.0, 0.1, -0.04)),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 0.94, -0.34),
        v3(0.0, 0.34, 0.94),
        &[
            (0.0, 0.17, 0.16, 0.02),
            (0.12, 0.13, 0.13, 0.02),
            (0.24, 0.115, 0.12, 0.02),
            (0.31, 0.0, 0.0, 0.02),
        ],
        12,
        &|_, a| 0.03 * (a * 6.0).sin(),
        deep,
    );
    for sx in [-1.0f32, 1.0] {
        // Arms: shoulder down to the elbow, then up, the hands over her face.
        let sh = base.add(v3(sx * 0.17, 1.3, -0.02));
        let el = base.add(v3(sx * 0.15, 1.12, -0.2));
        let hd = base.add(v3(sx * 0.045, 1.43, -0.22));
        m.tube(sh, el, 0.055, 0.05, 8, v3(1.0, 0.0, 0.0), s);
        m.tube(el, hd, 0.05, 0.035, 8, v3(1.0, 0.0, 0.0), s);
        m.obox(
            hd.add(v3(0.0, 0.03, -0.01)),
            v3(0.04, 0.0, 0.0),
            v3(0.0, 0.07, 0.0),
            v3(0.0, 0.0, 0.018),
            s,
        );
        // Sleeves hang from the forearms.
        m.tube(
            el.add(v3(0.0, -0.02, 0.0)),
            el.add(v3(sx * 0.03, -0.25, 0.04)),
            0.07,
            0.02,
            8,
            v3(1.0, 0.0, 0.0),
            s,
        );
        // The wing, raised and half folded behind her: a solid outline
        // swept back from the shoulder blade, a second skin behind it for
        // its thickness, and rows of long feathers along its lower edge.
        let outline: [(f32, f32); 13] = [
            (0.05, 1.32),
            (0.16, 1.5),
            (0.27, 1.72),
            (0.34, 1.93),
            (0.33, 2.06),
            (0.27, 2.0),
            (0.3, 1.78),
            (0.33, 1.5),
            (0.32, 1.15),
            (0.27, 0.78),
            (0.2, 0.42),
            (0.12, 0.62),
            (0.06, 1.0),
        ];
        let at = |u: f32, v: f32, back: f32| base.add(v3(sx * u, v, 0.1 + u * 0.32 + back));
        let (cu, cv) = (0.2f32, 1.25f32);
        for layer in [0.0f32, 0.035] {
            let c = at(cu, cv, layer);
            let mt = if layer == 0.0 { s } else { deep };
            for i in 0..outline.len() {
                let (a, bq) = (outline[i], outline[(i + 1) % outline.len()]);
                let pa = at(a.0, a.1, layer);
                let pb = at(bq.0, bq.1, layer);
                crate::house::quad_out(
                    m,
                    [c, pa, pb, c.add(pb.sub(c).scale(0.001))],
                    base.add(v3(0.0, cv, if layer == 0.0 { 3.0 } else { -3.0 })),
                    &mt,
                );
            }
        }
        // The rim between the two skins.
        for i in 0..outline.len() {
            let (a, bq) = (outline[i], outline[(i + 1) % outline.len()]);
            crate::house::quad_out(
                m,
                [
                    at(a.0, a.1, 0.0),
                    at(bq.0, bq.1, 0.0),
                    at(bq.0, bq.1, 0.035),
                    at(a.0, a.1, 0.035),
                ],
                at(cu, cv, 0.017),
                &deep,
            );
        }
        // Feathers: three overlapping rows hanging along the outer edge.
        for row in 0..3 {
            let n = 7 - row;
            for k in 0..n {
                let t = (k as f32 + 0.5) / n as f32;
                let v = 1.75 - t * (1.2 - row as f32 * 0.25);
                let u = 0.33 - (1.75 - v) * 0.08 - row as f32 * 0.05;
                let top = at(u, v, -0.012 - row as f32 * 0.008);
                let len = 0.28 - row as f32 * 0.06;
                let dir = v3(sx * 0.12, -1.0, 0.12).norm();
                m.obox(
                    top.add(dir.scale(len * 0.5)),
                    dir.scale(len * 0.5),
                    v3(sx * 0.03, 0.0, -0.025),
                    v3(0.0, 0.0, 0.008),
                    if (k + row) % 2 == 0 { s } else { deep },
                );
            }
        }
    }
}

/// A skull, low and yellow, for a niche.
fn skull(m: &mut Mesh, at: V3, yaw: f32) {
    let f = v3(-yaw.sin(), 0.0, -yaw.cos());
    m.lathe(
        at,
        v3(f.z, 0.0, -f.x),
        v3(0.0, 1.0, 0.0),
        f,
        &[
            (0.0, 0.04, 0.05, 0.0),
            (0.04, 0.07, 0.08, 0.0),
            (0.1, 0.075, 0.09, -0.01),
            (0.16, 0.06, 0.07, -0.01),
            (0.19, 0.0, 0.0, -0.01),
        ],
        7,
        &|_, _| 0.0,
        BONE,
    );
    for s in [-1.0f32, 1.0] {
        let eye = at
            .add(v3(0.0, 0.09, 0.0))
            .add(f.scale(0.075))
            .add(v3(f.z, 0.0, -f.x).scale(0.03 * s));
        m.prism(
            eye,
            eye.add(f.scale(0.01)),
            0.018,
            0.018,
            5,
            mtl(tex::FLAT, [0.02, 0.02, 0.02]),
        );
    }
}

// ---- the shell: roofs, stairs, glass, the wall, the ground ---------------------------

pub(crate) fn shell(b: &mut Build, walks: &mut Vec<Walk>) {
    // The ground inside the wall, and the lane past the gate.
    let mut ground = vec![GROUNDS];
    for f in FOOTPRINTS {
        ground = ground.into_iter().flat_map(|p| rect_minus(p, f)).collect();
    }
    ground.push((-16.0, 30.0, 36.0, 40.0));
    // The field past the cart gate in the east wall.
    ground.push((36.0, 14.0, 46.0, 22.0));
    for (x0, z0, x1, z1) in ground {
        walks.push(Walk {
            x0,
            z0,
            x1,
            z1,
            h0: 0.0,
            h1: 0.0,
            ramp: None,
            ladder: false,
        });
    }
    b.room = OUTSIDE;
    b.y = 0.0;
    here(b, |m| {
        // The drive: gravel from the garage down to the gate, and the path
        // from the porch to it.
        let gravel = mtl(tex::CONCRETE, [0.4, 0.39, 0.37]).density(1.5);
        m.cuboid(v3(16.6, -0.05, 6.0), v3(21.4, -0.02, 31.0), gravel);
        m.cuboid(v3(6.8, -0.05, 16.0), v3(9.2, -0.02, 22.0), gravel);
        m.cuboid(v3(9.2, -0.05, 20.2), v3(16.6, -0.02, 22.0), gravel);
        m.cuboid(v3(-3.6, -0.05, 4.2), v3(0.0, -0.02, 5.8), gravel);
        m.cuboid(v3(-3.6, -0.05, 5.8), v3(-2.0, -0.02, 14.5), gravel);
        m.cuboid(v3(-2.0, -0.05, 12.9), v3(5.0, -0.02, 14.5), gravel);
        // Beyond the cart gate: a rutted track off into the dark fields,
        // rough grass either side, a leaning post and its wire.
        m.cuboid(
            v3(36.0, -0.05, 14.0),
            v3(46.0, -0.03, 22.0),
            mtl(tex::DIRT, [0.42, 0.4, 0.34]).density(0.8),
        );
        for dz in [-0.55f32, 0.55] {
            m.cuboid(
                v3(36.0, -0.03, 18.0 + dz - 0.18),
                v3(46.0, -0.02, 18.0 + dz + 0.18),
                mtl(tex::DIRT, [0.28, 0.24, 0.18]).density(1.2),
            );
        }
        let mut rng = Rng::new(4711);
        for _ in 0..70 {
            let x = 36.4 + rng.f() * 9.4;
            let z = if rng.f() < 0.5 {
                14.2 + rng.f() * 2.6
            } else {
                19.2 + rng.f() * 2.6
            };
            let h = 0.15 + rng.f() * 0.35;
            m.tube(
                v3(x, 0.0, z),
                v3(x + rng.s() * 0.12, h, z + rng.s() * 0.12),
                0.025,
                0.004,
                3,
                v3(1.0, 0.0, 0.0),
                DEAD_LEAF,
            );
        }
        for (i, x) in [38.0f32, 41.0, 44.0].iter().enumerate() {
            let lean = [0.06f32, -0.1, 0.14][i];
            m.tube(
                v3(*x, 0.0, 21.6),
                v3(*x + lean, 1.15, 21.6),
                0.05,
                0.04,
                6,
                v3(1.0, 0.0, 0.0),
                BARK,
            );
        }
        m.tube(
            v3(38.0, 0.9, 21.6),
            v3(44.1, 0.85, 21.6),
            0.006,
            0.006,
            3,
            v3(0.0, 1.0, 0.0),
            IRON,
        );
        // The lane beyond the gate.
        m.cuboid(
            v3(-16.0, -0.05, 31.5),
            v3(36.0, -0.02, 37.0),
            mtl(tex::CONCRETE, [0.25, 0.25, 0.26]).density(0.6),
        );
        // A coping along the top of the wall.
        let (gx0, gz0, gx1, gz1) = GROUNDS;
        let cap = mtl(tex::BRICK, [0.3, 0.29, 0.28]).density(1.5);
        m.cuboid(
            v3(gx0 - 0.2, 3.2, gz0 - 0.2),
            v3(gx1 + 0.2, 3.32, gz0 + 0.2),
            cap,
        );
        m.cuboid(
            v3(gx0 - 0.2, 3.2, gz1 - 0.2),
            v3(16.8, 3.32, gz1 + 0.2),
            cap,
        );
        m.cuboid(
            v3(21.2, 3.2, gz1 - 0.2),
            v3(gx1 + 0.2, 3.32, gz1 + 0.2),
            cap,
        );
        m.cuboid(v3(gx0 - 0.2, 3.2, gz0), v3(gx0 + 0.2, 3.32, gz1), cap);
        m.cuboid(v3(gx1 - 0.2, 3.2, gz0), v3(gx1 + 0.2, 3.32, gz1), cap);
        // Iron spikes along the front wall, either side of the gate.
        let mut x = gx0 + 0.3;
        while x < gx1 {
            if !(16.6..21.4).contains(&x) {
                m.prism(v3(x, 3.32, gz1), v3(x, 3.75, gz1), 0.015, 0.0, 4, IRON);
            }
            x += 0.5;
        }
        // The gate posts, square stone with a ball on each.
        for px in [16.75f32, 21.25] {
            m.cuboid(v3(px - 0.35, 0.0, 29.6), v3(px + 0.35, 3.8, 30.4), STONE);
            m.cuboid(v3(px - 0.42, 3.8, 29.53), v3(px + 0.42, 3.95, 30.47), STONE);
            m.lathe(
                v3(px, 3.95, 30.0),
                v3(1.0, 0.0, 0.0),
                v3(0.0, 1.0, 0.0),
                v3(0.0, 0.0, 1.0),
                &[
                    (0.0, 0.12, 0.12, 0.0),
                    (0.12, 0.26, 0.26, 0.0),
                    (0.3, 0.27, 0.27, 0.0),
                    (0.48, 0.2, 0.2, 0.0),
                    (0.56, 0.0, 0.0, 0.0),
                ],
                10,
                &|_, _| 0.0,
                STONE,
            );
        }
        // An arch of iron over the gate, the name of the house in it.
        let arch_y = 3.4;
        m.tube(
            v3(17.1, arch_y, 30.0),
            v3(20.9, arch_y, 30.0),
            0.03,
            0.03,
            5,
            v3(0.0, 1.0, 0.0),
            IRON,
        );
        let mut prev = v3(17.1, arch_y + 0.25, 30.0);
        for k in 1..=12 {
            let u = k as f32 / 12.0;
            let p = v3(17.1 + u * 3.8, arch_y + 0.25 + (u * PI).sin() * 0.55, 30.0);
            m.tube(prev, p, 0.025, 0.025, 5, v3(0.0, 0.0, 1.0), IRON);
            prev = p;
        }
        letters(
            m,
            "WREN HOUSE",
            v3(17.95, arch_y + 0.4, 30.04),
            v3(0.035, 0.0, 0.0),
            v3(0.0, -0.035, 0.0),
            &IRON,
        );
    });
    b.solid(v3(16.4, 0.0, 29.6), v3(17.1, 3.8, 30.4));
    b.solid(v3(20.9, 0.0, 29.6), v3(21.6, 3.8, 30.4));
    // The street lamp in the lane, the only warm light for a mile.
    here(b, |m| {
        let p = v3(23.5, 0.0, 33.5);
        m.prism(p, p.add(v3(0.0, 4.2, 0.0)), 0.06, 0.04, 8, IRON);
        m.tube(
            p.add(v3(0.0, 4.2, 0.0)),
            p.add(v3(-0.6, 4.35, 0.0)),
            0.03,
            0.03,
            5,
            v3(0.0, 0.0, 1.0),
            IRON,
        );
        m.cuboid(
            v3(p.x - 0.75, 4.0, p.z - 0.14),
            v3(p.x - 0.47, 4.3, p.z + 0.14),
            mtl(tex::GLASS, [1.0, 0.7, 0.35]).glow(2.5),
        );
    });

    // The wing's roof, the gallery's flat one, the lodge's and the chapel's.
    here(b, |m| {
        roof(m, (22.0, 0.0), (32.0, 12.0), 5.9, 2.6, true);
        m.cuboid_faces(
            v3(16.0, 5.9, 0.0),
            v3(22.0, 6.05, 6.0),
            [None, None, None, Some(SLATE), None, Some(SLATE)],
        );
        roof(m, (22.0, 26.0), (26.0, 30.0), 2.9, 1.3, false);
        roof(m, (-13.0, 0.0), (-4.0, 10.0), 4.2, 3.2, true);
        // Chimneys on the wing.
        for (x, z) in [(24.0f32, 3.0f32), (30.5, 9.0)] {
            m.cuboid(
                v3(x - 0.4, 6.5, z - 0.4),
                v3(x + 0.4, 9.6, z + 0.4),
                mtl(tex::BRICK, [0.5, 0.36, 0.3]),
            );
        }
    });
    // The chapel's bell tower, on the roof at the east end, with a spire.
    here(b, |m| {
        let (x0, x1, z0, z1) = (-6.2f32, -4.0f32, 3.9f32, 6.1f32);
        m.cuboid(v3(x0, 4.2, z0), v3(x1, 10.0, z1), STONE);
        // Open arches for the bell, on each face.
        let dark = mtl(tex::FLAT, [0.02, 0.02, 0.03]);
        let (xm, zm) = ((x0 + x1) * 0.5, (z0 + z1) * 0.5);
        m.cuboid(v3(xm - 0.45, 8.0, z0 - 0.01), v3(xm + 0.45, 9.4, z0), dark);
        m.cuboid(v3(xm - 0.45, 8.0, z1), v3(xm + 0.45, 9.4, z1 + 0.01), dark);
        m.cuboid(v3(x0 - 0.01, 8.0, zm - 0.45), v3(x0, 9.4, zm + 0.45), dark);
        m.cuboid(v3(x1, 8.0, zm - 0.45), v3(x1 + 0.01, 9.4, zm + 0.45), dark);
        // A clock face on the east side, stopped.
        let face = v3(x1 + 0.02, 6.8, zm);
        m.prism(
            face,
            face.add(v3(0.03, 0.0, 0.0)),
            0.6,
            0.6,
            16,
            mtl(tex::FLAT, [0.62, 0.6, 0.52]),
        );
        for k in 0..12 {
            let a = k as f32 / 12.0 * PI * 2.0;
            let p = face.add(v3(0.035, a.cos() * 0.5, a.sin() * 0.5));
            m.cuboid(
                p.sub(v3(0.0, 0.03, 0.03)),
                p.add(v3(0.005, 0.03, 0.03)),
                IRON,
            );
        }
        m.tube(
            face.add(v3(0.04, 0.0, 0.0)),
            face.add(v3(0.04, 0.42, 0.06)),
            0.02,
            0.01,
            4,
            v3(1.0, 0.0, 0.0),
            IRON,
        );
        m.tube(
            face.add(v3(0.04, 0.0, 0.0)),
            face.add(v3(0.04, -0.2, 0.22)),
            0.025,
            0.012,
            4,
            v3(1.0, 0.0, 0.0),
            IRON,
        );
        // The spire.
        let top = v3(xm, 13.2, zm);
        let c = [
            v3(x0, 10.0, z0),
            v3(x1, 10.0, z0),
            v3(x1, 10.0, z1),
            v3(x0, 10.0, z1),
        ];
        for i in 0..4 {
            m.tri(
                c[i],
                c[(i + 1) % 4],
                top,
                (0.0, 0.0),
                (2.0, 0.0),
                (1.0, 3.0),
                &SLATE,
            );
        }
        m.prism(top, top.add(v3(0.0, 0.8, 0.0)), 0.02, 0.02, 4, IRON);
        m.cuboid(
            top.add(v3(-0.25, 0.55, -0.015)),
            top.add(v3(0.25, 0.59, 0.015)),
            IRON,
        );
        // The bell, in the dark.
        m.lathe(
            v3(xm, 8.2, zm),
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.42, 0.42, 0.0),
                (0.12, 0.36, 0.36, 0.0),
                (0.6, 0.27, 0.27, 0.0),
                (0.85, 0.22, 0.22, 0.0),
                (0.92, 0.0, 0.0, 0.0),
            ],
            12,
            &|_, _| 0.0,
            mtl(tex::METAL, [0.32, 0.26, 0.16]),
        );
    });

    // The servants' stairs, and the rail round their top.
    b.room = BACK_STAIRS;
    stairs(b, 30.4, 31.8, 5.4, 0.9, 0.0, 3.0);
    walks.push(Walk {
        x0: 30.4,
        z0: 0.9,
        x1: 31.8,
        z1: 5.4,
        h0: 0.0,
        h1: 3.0,
        ramp: Some((5.4, 0.9)),
        ladder: false,
    });
    b.solid(v3(30.35, 0.0, 3.0), v3(30.45, 1.0, 4.9));
    b.solid(v3(30.4, 0.0, 3.0), v3(31.8, 1.55, 3.1));
    here(b, |m| {
        m.cuboid(
            v3(30.4, 0.0, 3.0),
            v3(31.8, 1.55, 3.1),
            mtl(tex::PLASTER, [0.55, 0.5, 0.45]),
        );
        m.quad(
            [
                v3(30.4, 0.0, 3.1),
                v3(30.4, 0.0, 5.4),
                v3(30.4, 0.0, 5.4),
                v3(30.4, 1.5, 3.1),
            ],
            [(0.0, 0.0), (2.0, 0.0), (2.0, 0.0), (0.0, 1.5)],
            &mtl(tex::PLASTER, [0.6, 0.56, 0.5]),
        );
    });
    b.room = WING_LANDING;
    b.y = 3.0;
    railing(b, v3(30.4, 3.0, 0.9), v3(30.4, 3.0, 5.4));
    railing(b, v3(30.4, 3.0, 5.4), v3(31.8, 3.0, 5.4));

    // The steps down to the crypt, walled under, a parapet beside them.
    b.room = CRYPT;
    b.y = 0.0;
    let (sx0, sz0, sx1, sz1) = HOLE_CRYPT_STAIRS;
    stairs(b, sx0, sx1, sz1, sz0, 0.0, -3.0);
    walks.push(Walk {
        x0: sx0,
        z0: sz0,
        x1: sx1,
        z1: sz1,
        h0: 0.0,
        h1: -3.0,
        ramp: Some((sz1, sz0)),
        ladder: false,
    });
    for k in 0..4 {
        let za = 6.0 + k as f32 * 0.8;
        let top = -3.0 + 3.0 * (za - sz0) / (sz1 - sz0) - 0.05;
        b.solid(v3(sx0, -3.0, za), v3(sx1, top, za + 0.8));
    }
    b.room = CHAPEL;
    railing(b, v3(sx1, 0.0, sz0), v3(sx1, 0.0, sz1 - 0.05));
    railing(b, v3(sx0, 0.0, sz0), v3(sx1, 0.0, sz0));

    // The greenhouse: iron ribs, glass between, some panes long gone.
    b.room = GREENHOUSE;
    let glass = mtl(tex::GLASS, [0.45, 0.55, 0.6]).glow(0.25);
    let (gx0, gz0, gx1, gz1) = FOOTPRINTS[5];
    let (eave, ridge) = (2.6f32, 3.8f32);
    let mut rng = Rng::new(4411);
    here(b, |m| {
        let side = |m: &mut Mesh, a: V3, c: V3, rng: &mut Rng, door: Option<(f32, f32)>| {
            let len = c.sub(a).len();
            let n = (len / 1.0).round() as u32;
            for k in 0..n {
                let (u0, u1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                let p0 = a.lerp(c, u0);
                let p1 = a.lerp(c, u1);
                m.prism(
                    p0.add(v3(0.0, 0.8, 0.0)),
                    p0.add(v3(0.0, eave, 0.0)),
                    0.03,
                    0.03,
                    4,
                    IRON,
                );
                let along = |p: V3| if (c.x - a.x).abs() > 0.1 { p.x } else { p.z };
                let in_door = door
                    .map(|(d0, d1)| along(p0).max(along(p1)) > d0 && along(p0).min(along(p1)) < d1)
                    .unwrap_or(false);
                let lo = if in_door { 2.15 } else { 0.8 };
                if rng.f() < 0.15 && !in_door {
                    // A broken pane: shards left in the frame.
                    m.tri(
                        p0.add(v3(0.0, lo, 0.0)),
                        p1.add(v3(0.0, lo, 0.0)),
                        p0.lerp(p1, 0.4).add(v3(0.0, lo + 0.5, 0.0)),
                        (0.0, 0.0),
                        (1.0, 0.0),
                        (0.4, 0.5),
                        &glass,
                    );
                    continue;
                }
                m.quad(
                    [
                        p0.add(v3(0.0, lo, 0.0)),
                        p1.add(v3(0.0, lo, 0.0)),
                        p1.add(v3(0.0, eave, 0.0)),
                        p0.add(v3(0.0, eave, 0.0)),
                    ],
                    [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                    &glass,
                );
                m.tube(
                    p0.add(v3(0.0, 1.7, 0.0)),
                    p1.add(v3(0.0, 1.7, 0.0)),
                    0.012,
                    0.012,
                    4,
                    v3(0.0, 1.0, 0.0),
                    IRON,
                );
            }
            m.tube(
                a.add(v3(0.0, eave, 0.0)),
                c.add(v3(0.0, eave, 0.0)),
                0.03,
                0.03,
                4,
                v3(0.0, 1.0, 0.0),
                IRON,
            );
        };
        side(m, v3(gx0, 0.0, gz0), v3(gx1, 0.0, gz0), &mut rng, None);
        side(
            m,
            v3(gx0, 0.0, gz1),
            v3(gx1, 0.0, gz1),
            &mut rng,
            Some((6.5, 7.5)),
        );
        side(m, v3(gx0, 0.0, gz0), v3(gx0, 0.0, gz1), &mut rng, None);
        side(m, v3(gx1, 0.0, gz0), v3(gx1, 0.0, gz1), &mut rng, None);
        // The glass roof, ribbed.
        let zm = (gz0 + gz1) * 0.5;
        for (za, zb) in [(gz0, zm), (gz1, zm)] {
            m.quad(
                [
                    v3(gx0, eave, za),
                    v3(gx1, eave, za),
                    v3(gx1, ridge, zb),
                    v3(gx0, ridge, zb),
                ],
                [(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (0.0, 4.0)],
                &glass,
            );
            let mut x = gx0;
            while x <= gx1 + 0.01 {
                m.tube(
                    v3(x, eave, za),
                    v3(x, ridge, zb),
                    0.02,
                    0.02,
                    4,
                    v3(0.0, 1.0, 0.0),
                    IRON,
                );
                x += 1.0;
            }
        }
        for x in [gx0, gx1] {
            m.tri(
                v3(x, eave, gz0),
                v3(x, eave, gz1),
                v3(x, ridge, zm),
                (0.0, 0.0),
                (8.0, 0.0),
                (4.0, 1.2),
                &glass,
            );
        }
        m.tube(
            v3(gx0, ridge, zm),
            v3(gx1, ridge, zm),
            0.03,
            0.03,
            4,
            v3(0.0, 1.0, 0.0),
            IRON,
        );
    });
    for (a, c) in [
        ((gx0, gz0 - 0.05), (gx1, gz0 + 0.05)),
        ((gx0, gz1 - 0.05), (6.5, gz1 + 0.05)),
        ((7.5, gz1 - 0.05), (gx1, gz1 + 0.05)),
        ((gx0 - 0.05, gz0), (gx0 + 0.05, gz1)),
        ((gx1 - 0.05, gz0), (gx1 + 0.05, gz1)),
    ] {
        b.solid(v3(a.0, 0.8, a.1), v3(c.0, eave, c.1));
    }
}

// ---- the grounds ---------------------------------------------------------------------

pub(crate) fn grounds(b: &mut Build, spots: &mut Vec<Spot>, notes: &mut Vec<Spot>) {
    b.room = OUTSIDE;
    b.y = 0.0;
    // Dead trees: along the wall, by the chapel, one over the drive.
    let trees = [
        (-14.0f32, -9.5f32, 7.5f32),
        (-6.0, -9.0, 6.0),
        (15.0, -9.5, 7.0),
        (33.5, -8.0, 8.0),
        (34.0, 18.0, 7.0),
        (28.5, 22.0, 6.5),
        (-14.0, 24.0, 8.0),
        (-6.5, 26.5, 6.0),
        (3.0, 25.0, 7.5),
        (13.0, 26.0, 6.5),
        (-14.5, 4.0, 6.0),
        (24.5, 16.5, 5.5),
    ];
    for (i, (x, z, h)) in trees.iter().enumerate() {
        here(b, |m| tree(m, v3(*x, 0.0, *z), 900 + i as u32, *h));
        b.solid(v3(x - 0.3, 0.0, z - 0.3), v3(x + 0.3, 3.0, z + 0.3));
    }
    // The family's graves, south of the chapel, and the servants' by the
    // wall with no names.
    let names = [
        "ADA WREN", "THOMAS", "MARY", "J.W.", "INFANT", "", "", "", "", "",
    ];
    let mut k = 0;
    for row in 0..3 {
        for col in 0..4 {
            let x = -14.0 + col as f32 * 2.2;
            let z = 12.5 + row as f32 * 3.0;
            let name = names.get(k).copied().unwrap_or("");
            here(b, |m| grave(m, v3(x, 0.0, z), 700 + k as u32, name));
            b.solid(v3(x - 0.32, 0.0, z - 0.1), v3(x + 0.32, 0.9, z + 0.1));
            k += 1;
        }
    }
    // A stone angel over them, weeping into her hands.
    here(b, |m| weeping_angel(m, v3(-6.0, 0.0, 16.5)));
    b.solid(v3(-6.4, 0.0, 16.1), v3(-5.6, 2.6, 16.9));
    // The dry fountain on the lawn in front: a basin, a bowl, a stain.
    here(b, |m| {
        let c = v3(8.0, 0.0, 24.5);
        m.lathe(
            c,
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 1.5, 1.5, 0.0),
                (0.5, 1.5, 1.5, 0.0),
                (0.55, 1.35, 1.35, 0.0),
                (0.12, 1.3, 1.3, 0.0),
            ],
            20,
            &|_, _| 0.0,
            STONE,
        );
        m.prism(c, c.add(v3(0.0, 1.3, 0.0)), 0.18, 0.12, 10, STONE);
        m.lathe(
            c.add(v3(0.0, 1.3, 0.0)),
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.1, 0.1, 0.0),
                (0.2, 0.7, 0.7, 0.0),
                (0.26, 0.7, 0.7, 0.0),
                (0.2, 0.6, 0.6, 0.0),
            ],
            14,
            &|_, _| 0.0,
            STONE,
        );
        m.cuboid(
            c.add(v3(-1.3, 0.12, -1.3)),
            c.add(v3(1.3, 0.14, 1.3)),
            mtl(tex::DIRT, [0.16, 0.14, 0.1]).density(1.5),
        );
    });
    b.solid(v3(6.5, 0.0, 23.0), v3(9.5, 0.6, 26.0));
    spot(spots, 8.0, 0.14, 23.6, OUTSIDE);
    // The cart gate's two levers: one in an iron box on the wall by the
    // gate, its twin on a post by the well, a chain under the lawn between.
    here(b, |m| {
        let rust = mtl(tex::RUST, [0.5, 0.42, 0.36]).density(2.0);
        let brass = mtl(tex::FLAT, [0.5, 0.38, 0.17]).glow(0.02);
        let ink = mtl(tex::FLAT, [0.04, 0.03, 0.02]);
        // By the gate: the box on the wall's inside face.
        let a = v3(35.92, 0.0, 20.4);
        m.cuboid(
            v3(a.x - 0.16, 0.55, a.z - 0.16),
            v3(a.x, 1.45, a.z + 0.16),
            rust,
        );
        m.cuboid(
            v3(a.x - 0.17, 0.95, a.z - 0.03),
            v3(a.x - 0.16, 1.4, a.z + 0.03),
            BLACK,
        );
        m.prism(
            v3(a.x - 0.04, 0.0, a.z),
            v3(a.x - 0.04, 0.55, a.z),
            0.03,
            0.03,
            6,
            IRON,
        );
        for (text, y, px) in [
            ("CART GATE", 2.05f32, 0.016f32),
            ("BOTH LEVERS", 1.82, 0.012),
            ("AT ONCE", 1.68, 0.012),
        ] {
            let w = (text.len() * 6 - 1) as f32 * px;
            letters(
                m,
                text,
                v3(35.895, y, a.z - w * 0.5 - 0.6),
                v3(0.0, 0.0, px),
                v3(0.0, -px, 0.0),
                &ink,
            );
        }
        m.cuboid(v3(35.9, 1.6, a.z - 1.5), v3(35.912, 2.14, a.z + 0.3), brass);
        // By the well: a post, the box on top, its plate.
        let p = v3(15.85, 0.0, -6.0);
        m.cuboid(
            v3(p.x - 0.06, 0.0, p.z - 0.06),
            v3(p.x + 0.06, 0.95, p.z + 0.06),
            IRON,
        );
        m.cuboid(
            v3(p.x - 0.12, 0.55, p.z - 0.16),
            v3(p.x + 0.04, 1.45, p.z + 0.16),
            rust,
        );
        m.cuboid(
            v3(p.x - 0.13, 0.95, p.z - 0.03),
            v3(p.x - 0.12, 1.4, p.z + 0.03),
            BLACK,
        );
        m.cuboid(
            v3(p.x - 0.12, 1.5, p.z + 0.17),
            v3(p.x + 0.04, 1.75, p.z + 0.175),
            brass,
        );
        let px = 0.0075;
        for (text, y) in [("TO THE", 1.72f32), ("CART GATE", 1.63)] {
            let w = (text.len() * 6 - 1) as f32 * px;
            letters(
                m,
                text,
                v3(p.x - 0.04 - w * 0.5, y, p.z + 0.176),
                v3(px, 0.0, 0.0),
                v3(0.0, -px, 0.0),
                &ink,
            );
        }
        // The chain's trench, a line of sunk turf toward the east.
        for k in 0..10 {
            let x = p.x + 0.6 + k as f32 * 0.5;
            m.cuboid(
                v3(x, 0.004, p.z - 0.05 + (k as f32 * 0.7).sin() * 0.04),
                v3(x + 0.35, 0.012, p.z + 0.05 + (k as f32 * 0.7).sin() * 0.04),
                mtl(tex::FLAT, [0.07, 0.06, 0.05]),
            );
        }
    });
    b.solid(v3(35.76, 0.0, 20.24), v3(35.92, 1.45, 20.56));
    b.solid(v3(15.73, 0.0, -6.16), v3(15.91, 1.45, -5.84));
    // The well, by the greenhouse, boarded, a bucket on the rope.
    here(b, |m| {
        let c = v3(14.5, 0.0, -6.0);
        m.lathe(
            c,
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.8, 0.8, 0.0),
                (0.8, 0.8, 0.8, 0.0),
                (0.85, 0.62, 0.62, 0.0),
                (0.6, 0.6, 0.6, 0.0),
            ],
            14,
            &|_, _| 0.0,
            STONE,
        );
        for sx in [-1.0f32, 1.0] {
            m.cuboid(
                c.add(v3(sx * 0.7 - 0.05, 0.8, -0.05)),
                c.add(v3(sx * 0.7 + 0.05, 2.0, 0.05)),
                DARK_WOOD,
            );
        }
        m.tube(
            c.add(v3(-0.75, 1.85, 0.0)),
            c.add(v3(0.75, 1.85, 0.0)),
            0.05,
            0.05,
            8,
            v3(0.0, 1.0, 0.0),
            WOOD_M,
        );
        for i in 0..4 {
            let z = -0.45 + i as f32 * 0.3;
            m.obox(
                c.add(v3(0.0, 0.82, z)),
                v3(0.7, 0.0, 0.0),
                v3(0.0, 0.02, 0.0),
                v3(0.0, 0.0, 0.12),
                mtl(tex::BOARDS, [0.5, 0.45, 0.4]).density(2.0),
            );
        }
        m.prism(
            c.add(v3(0.0, 1.85, 0.0)),
            c.add(v3(0.0, 1.1, 0.0)),
            0.008,
            0.008,
            4,
            IRON,
        );
        m.prism(
            c.add(v3(0.0, 0.88, 0.0)),
            c.add(v3(0.0, 1.1, 0.0)),
            0.12,
            0.14,
            8,
            RUST_M,
        );
    });
    b.solid(v3(13.6, 0.0, -6.9), v3(15.4, 1.0, -5.1));
    spot(spots, 14.5, 0.86, -5.5, OUTSIDE);
    // Hedges, long overgrown, along the path to the gate.
    let hedge = mtl(tex::LEAF, [0.62, 0.66, 0.55]).density(3.0);
    for (x0, z0, x1, z1) in [
        (5.0f32, 17.0f32, 6.4f32, 21.6f32),
        (9.6, 17.0, 11.0, 19.6),
        (12.0, 22.6, 16.0, 23.6),
    ] {
        here(b, |m| {
            // Clipped once, years ago: a rounded block of small leaves,
            // tufts pushing out of every face and a ragged top.
            m.bevel(v3(x0, 0.0, z0), v3(x1, 1.3, z1), 0.12, &hedge);
            let mut rng = Rng::new((x0 * 7.0 + z0) as u32);
            let area = ((x1 - x0) + (z1 - z0)) * 2.0;
            for _ in 0..(area * 9.0) as usize {
                let face = rng.below(5);
                let (u, v) = (rng.f(), rng.f());
                let r = 0.07 + rng.f() * 0.09;
                let c = match face {
                    0 => v3(x0, 0.1 + v * 1.15, z0 + u * (z1 - z0)),
                    1 => v3(x1, 0.1 + v * 1.15, z0 + u * (z1 - z0)),
                    2 => v3(x0 + u * (x1 - x0), 0.1 + v * 1.15, z0),
                    3 => v3(x0 + u * (x1 - x0), 0.1 + v * 1.15, z1),
                    _ => v3(
                        x0 + 0.1 + u * (x1 - x0 - 0.2),
                        1.3,
                        z0 + 0.1 + v * (z1 - z0 - 0.2),
                    ),
                };
                m.bevel(
                    c.sub(v3(r, r * 0.8, r)),
                    c.add(v3(r, r * (if face == 4 { 1.4 } else { 0.8 }), r)),
                    r * 0.5,
                    &hedge,
                );
            }
            let mut rng = Rng::new((x0 * 13.0) as u32);
            for _ in 0..12 {
                let p = v3(
                    x0 + rng.f() * (x1 - x0),
                    1.2 + rng.f() * 0.25,
                    z0 + rng.f() * (z1 - z0),
                );
                m.tube(
                    p,
                    p.add(v3(rng.s() * 0.3, 0.3 + rng.f() * 0.3, rng.s() * 0.3)),
                    0.015,
                    0.003,
                    3,
                    v3(1.0, 0.0, 0.0),
                    BARK,
                );
            }
        });
        b.solid(v3(x0, 0.0, z0), v3(x1, 1.3, z1));
    }
    // A bench under the tree by the drive, and a wheelbarrow tipped over.
    b.put(24.0, 18.0, 1, Some((0.7, 0.2, 0.5)), |m| bench(m, 1.4));
    spot(spots, 24.0, 0.46, 18.0, OUTSIDE);
    notes.push(Spot {
        pos: v3(-11.8, 0.06, 13.6),
        room: OUTSIDE,
    });
}

fn spot(spots: &mut Vec<Spot>, x: f32, y: f32, z: f32, room: u8) {
    spots.push(Spot {
        pos: v3(x, y, z),
        room,
    });
}

// ---- the rooms -----------------------------------------------------------------------

pub(crate) struct Fix {
    pub gate_dial: V3,
    pub attic_scratch: V3,
}

pub(crate) fn rooms(
    b: &mut Build,
    hides: &mut Vec<Hide>,
    spots: &mut Vec<Spot>,
    notes: &mut Vec<Spot>,
    vases: &mut Vec<V3>,
) -> Fix {
    // ---- the scullery: deep sinks, the copper, pots, a mangle.
    b.room = SCULLERY;
    b.y = 0.0;
    for x in [23.0f32, 24.4] {
        b.put(x, 0.4, 2, Some((0.55, 0.32, 0.9)), |m| {
            m.cuboid(
                v3(-0.55, 0.0, -0.3),
                v3(-0.45, 0.62, 0.3),
                mtl(tex::BRICK, W),
            );
            m.cuboid(v3(0.45, 0.0, -0.3), v3(0.55, 0.62, 0.3), mtl(tex::BRICK, W));
            m.cuboid(v3(-0.55, 0.62, -0.32), v3(0.55, 0.9, 0.32), CERAMIC);
            m.cuboid(
                v3(-0.47, 0.66, -0.25),
                v3(0.47, 0.905, 0.25),
                mtl(tex::FLAT, [0.12, 0.13, 0.11]),
            );
            m.prism(
                v3(0.0, 0.9, 0.28),
                v3(0.0, 1.25, 0.28),
                0.015,
                0.015,
                6,
                METAL_M,
            );
            m.tube(
                v3(0.0, 1.25, 0.28),
                v3(0.0, 1.22, 0.12),
                0.015,
                0.012,
                6,
                v3(1.0, 0.0, 0.0),
                METAL_M,
            );
        });
    }
    b.put(26.2, 0.6, 2, Some((0.5, 0.5, 1.1)), |m| {
        // The copper for boiling the wash, on its brick stand.
        m.cuboid(
            v3(-0.5, 0.0, -0.5),
            v3(0.5, 0.7, 0.5),
            mtl(tex::BRICK, [0.6, 0.45, 0.38]),
        );
        m.lathe(
            v3(0.0, 0.7, 0.0),
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.3, 0.3, 0.0),
                (0.25, 0.4, 0.4, 0.0),
                (0.4, 0.42, 0.42, 0.0),
                (0.42, 0.44, 0.44, 0.0),
            ],
            14,
            &|_, _| 0.0,
            mtl(tex::METAL, [0.62, 0.36, 0.22]),
        );
        m.prism(
            v3(0.0, 1.12, 0.0),
            v3(0.0, 1.16, 0.0),
            0.46,
            0.46,
            14,
            mtl(tex::METAL, [0.5, 0.3, 0.2]),
        );
    });
    b.put(22.4, 3.2, 1, Some((0.8, 0.3, 1.8)), |m| {
        shelf(m, 1.6, 1.8, 0.35, false, 31)
    });
    b.put(25.8, 4.2, 0, Some((0.3, 0.4, 1.2)), |m| {
        // A mangle: two rollers and a wheel.
        m.cuboid(v3(-0.3, 0.0, -0.4), v3(-0.25, 1.1, 0.4), IRON);
        m.cuboid(v3(0.25, 0.0, -0.4), v3(0.3, 1.1, 0.4), IRON);
        for y in [0.85f32, 0.98] {
            m.tube(
                v3(-0.25, y, 0.0),
                v3(0.25, y, 0.0),
                0.06,
                0.06,
                10,
                v3(0.0, 1.0, 0.0),
                WOOD_M,
            );
        }
        m.prism(v3(0.32, 0.9, 0.0), v3(0.35, 0.9, 0.0), 0.35, 0.35, 12, IRON);
    });
    here(b, |m| {
        // A rack of pans over the sinks, a bucket, a washboard.
        m.tube(
            v3(22.5, 2.3, 0.6),
            v3(25.0, 2.3, 0.6),
            0.02,
            0.02,
            5,
            v3(0.0, 1.0, 0.0),
            IRON,
        );
        for i in 0..5 {
            let x = 22.8 + i as f32 * 0.5;
            m.prism(v3(x, 2.3, 0.6), v3(x, 2.05, 0.6), 0.005, 0.005, 3, IRON);
            m.prism(
                v3(x, 1.9 - i as f32 * 0.03, 0.6),
                v3(x, 2.05, 0.6),
                0.16 - i as f32 * 0.015,
                0.16 - i as f32 * 0.015,
                10,
                mtl(tex::METAL, [0.5, 0.32, 0.2]),
            );
        }
        m.prism(
            v3(26.4, 0.0, 5.4),
            v3(26.4, 0.32, 5.4),
            0.16,
            0.19,
            10,
            RUST_M,
        );
    });
    dumb_shaft(b, 0.0, "HOUSEKEEPER");
    spot(spots, 22.4, 1.21, 3.0, SCULLERY);
    spot(spots, 26.2, 1.16, 0.6, SCULLERY);
    spot(spots, 26.4, 0.0, 4.6, SCULLERY);
    notes.push(Spot {
        pos: v3(24.4, 0.91, 0.5),
        room: SCULLERY,
    });

    // ---- the servants' hall: the long table laid for ten, the bells.
    b.room = SERVANTS_HALL;
    b.put(26.5, 9.2, 0, Some((2.4, 0.5, 0.78)), |m| {
        table(
            m,
            4.8,
            1.0,
            0.78,
            mtl(tex::WOOD, [0.62, 0.5, 0.38]).density(2.0),
        )
    });
    for z in [8.4f32, 10.0] {
        b.put(26.5, z, 0, Some((2.2, 0.16, 0.45)), |m| bench(m, 4.4));
    }
    here(b, |m| {
        // Tin plates and mugs, laid and never cleared.
        let tin = mtl(tex::METAL, [0.5, 0.5, 0.48]);
        for i in 0..5 {
            let x = 24.6 + i as f32 * 0.95;
            for z in [8.85f32, 9.55] {
                m.prism(v3(x, 0.785, z), v3(x, 0.8, z), 0.12, 0.12, 10, tin);
                m.prism(
                    v3(x + 0.22, 0.785, z),
                    v3(x + 0.22, 0.89, z),
                    0.04,
                    0.04,
                    8,
                    tin,
                );
                m.prism(
                    v3(x, 0.8, z),
                    v3(x, 0.815, z),
                    0.08,
                    0.07,
                    7,
                    mtl(tex::DIRT, [0.2, 0.17, 0.1]),
                );
            }
        }
        // The bell board: a bell for every room of the house, on springs.
        let board = v3(26.5, 2.1, 6.1);
        m.cuboid(
            board.add(v3(-1.6, -0.35, 0.0)),
            board.add(v3(1.6, 0.4, 0.05)),
            mtl(tex::WOOD, [0.45, 0.32, 0.22]).density(2.0),
        );
        let labels = [
            "HALL", "LIBY", "DRAW", "DINE", "BED1", "BED2", "NURS", "CHPL",
        ];
        for (i, l) in labels.iter().enumerate() {
            let x = board.x - 1.4 + i as f32 * 0.4;
            m.tube(
                v3(x, board.y + 0.3, 6.16),
                v3(x, board.y + 0.05, 6.22),
                0.004,
                0.004,
                3,
                v3(1.0, 0.0, 0.0),
                METAL_M,
            );
            m.lathe(
                v3(x, board.y - 0.1, 6.22),
                v3(1.0, 0.0, 0.0),
                v3(0.0, 1.0, 0.0),
                v3(0.0, 0.0, 1.0),
                &[
                    (0.0, 0.07, 0.07, 0.0),
                    (0.1, 0.05, 0.05, 0.0),
                    (0.15, 0.0, 0.0, 0.0),
                ],
                8,
                &|_, _| 0.0,
                mtl(tex::METAL, [0.62, 0.48, 0.26]),
            );
            letters(
                m,
                l,
                v3(x - 0.11, board.y - 0.2, 6.055),
                v3(0.009, 0.0, 0.0),
                v3(0.0, -0.009, 0.0),
                &mtl(tex::FLAT, [0.75, 0.7, 0.55]),
            );
        }
    });
    b.put(31.6, 9.2, 1, Some((1.0, 0.3, 1.3)), fireplace);
    b.put(22.35, 7.0, 3, Some((0.6, 0.22, 2.0)), |m| {
        // A dresser, its plates on the rack.
        table(m, 1.2, 0.45, 0.9, DARK_WOOD);
        m.cuboid(v3(-0.6, 0.1, -0.2), v3(0.6, 0.85, 0.2), DARK_WOOD);
        m.cuboid(v3(-0.6, 0.9, 0.15), v3(0.6, 2.0, 0.22), DARK_WOOD);
        for (y, n) in [(1.25f32, 5), (1.65, 5)] {
            m.cuboid(v3(-0.6, y - 0.02, 0.05), v3(0.6, y, 0.22), DARK_WOOD);
            for i in 0..n {
                let x = -0.45 + i as f32 * 0.22;
                m.prism(
                    v3(x, y + 0.11, 0.14),
                    v3(x, y + 0.11, 0.12),
                    0.1,
                    0.1,
                    12,
                    CERAMIC,
                );
            }
        }
    });
    b.put(29.8, 11.68, 0, Some((0.55, 0.3, 2.1)), wardrobe);
    hides.push(Hide {
        room: SERVANTS_HALL,
        at: v3(29.8, 1.0, 11.1),
        eye: v3(29.8, 1.55, 11.68),
        yaw: 0.0,
        exit: v3(29.8, 0.0, 10.8),
        kind: 1,
    });
    spot(spots, 24.0, 0.79, 9.2, SERVANTS_HALL);
    spot(spots, 22.35, 0.91, 7.5, SERVANTS_HALL);
    spot(spots, 31.5, 0.0, 11.5, SERVANTS_HALL);
    notes.push(Spot {
        pos: v3(28.4, 0.79, 9.0),
        room: SERVANTS_HALL,
    });
    vases.push(v3(22.35, 0.91, 6.7));

    // ---- the back stairs: a broom cupboard, coats nobody came back for.
    b.room = BACK_STAIRS;
    here(b, |m| {
        for i in 0..4 {
            let z = 1.0 + i as f32 * 0.5;
            m.prism(v3(27.1, 1.7, z), v3(27.25, 1.7, z), 0.012, 0.012, 4, IRON);
            let coat = mtl(tex::COAT, [0.3 + i as f32 * 0.05, 0.28, 0.25]).density(2.0);
            m.obox(
                v3(27.22, 1.15, z),
                v3(0.06, 0.0, 0.0),
                v3(0.0, 0.52, 0.0),
                v3(0.0, 0.0, 0.19),
                coat,
            );
        }
        m.prism(
            v3(28.6, 0.0, 0.5),
            v3(28.6, 0.3, 0.5),
            0.14,
            0.16,
            10,
            RUST_M,
        );
        m.tube(
            v3(28.9, 0.0, 0.3),
            v3(28.4, 1.35, 0.25),
            0.012,
            0.012,
            5,
            v3(1.0, 0.0, 0.0),
            WOOD_M,
        );
    });
    b.solid(v3(27.05, 0.0, 0.7), v3(27.4, 1.8, 2.8));
    spot(spots, 28.2, 0.0, 1.0, BACK_STAIRS);

    // ---- upstairs: the servants' rooms, four iron beds in a row.
    b.room = SERVANTS_ROOMS;
    b.y = 3.0;
    for (i, x) in [23.2f32, 25.4, 27.6, 29.8].iter().enumerate() {
        let blanket = [
            [0.35f32, 0.3, 0.25],
            [0.3, 0.32, 0.36],
            [0.4, 0.28, 0.25],
            [0.32, 0.3, 0.28],
        ][i];
        b.put(*x, 10.95, 2, Some((0.45, 0.97, 0.5)), |m| {
            iron_bed(m, blanket)
        });
        b.put(*x + 0.85, 11.6, 0, Some((0.22, 0.22, 0.6)), |m| {
            table(m, 0.4, 0.4, 0.6, WOOD_M)
        });
    }
    hides.push(Hide {
        room: SERVANTS_ROOMS,
        at: v3(25.4, 3.3, 9.7),
        eye: v3(25.4, 3.2, 10.9),
        yaw: 0.0,
        exit: v3(25.4, 3.0, 9.4),
        kind: 0,
    });
    b.put(31.4, 7.0, 1, Some((0.55, 0.32, 0.55)), trunk);
    hides.push(Hide {
        room: SERVANTS_ROOMS,
        at: v3(31.0, 3.6, 7.0),
        eye: v3(31.35, 3.69, 7.0),
        yaw: FRAC_PI_2,
        exit: v3(30.6, 3.0, 7.0),
        kind: 2,
    });
    b.put(22.4, 8.0, 3, Some((0.5, 0.25, 0.9)), |m| {
        // A washstand: jug and bowl, a cracked mirror over.
        table(m, 1.0, 0.5, 0.8, WOOD_M);
        m.prism(
            v3(0.0, 0.8, 0.0),
            v3(0.0, 0.92, 0.0),
            0.2,
            0.16,
            12,
            CERAMIC,
        );
        m.prism(
            v3(0.3, 0.8, 0.0),
            v3(0.3, 1.05, 0.0),
            0.06,
            0.08,
            10,
            CERAMIC,
        );
        let mut p = Mesh::new();
        mirror(&mut p, true);
        m.place(&p, v3(0.0, 1.2, 0.24), PI);
    });
    spot(spots, 24.05, 3.61, 11.6, SERVANTS_ROOMS);
    spot(spots, 30.65, 3.61, 11.6, SERVANTS_ROOMS);
    spot(spots, 22.4, 3.81, 7.6, SERVANTS_ROOMS);
    notes.push(Spot {
        pos: v3(28.45, 3.61, 11.6),
        room: SERVANTS_ROOMS,
    });

    // ---- the back landing.
    b.room = WING_LANDING;
    b.put(28.0, 0.5, 2, Some((0.2, 0.2, 0.5)), chair);
    here(b, |m| {
        m.prism(
            v3(31.5, 3.0, 5.75),
            v3(31.5, 3.45, 5.75),
            0.22,
            0.25,
            10,
            mtl(tex::FABRIC, [0.55, 0.48, 0.36]).density(4.0),
        );
    });
    spot(spots, 28.0, 3.46, 0.5, WING_LANDING);

    // ---- the housekeeper's room: her bed, her ledger, her keys.
    b.room = HOUSEKEEPER;
    dumb_shaft(b, 3.0, "SCULLERY");
    b.put(23.1, 1.1, 3, Some((0.5, 1.0, 0.65)), |m| {
        bed(m, 1.0, 2.0, [0.25, 0.28, 0.35])
    });
    hides.push(Hide {
        room: HOUSEKEEPER,
        at: v3(24.4, 3.3, 1.1),
        eye: v3(23.3, 3.2, 1.1),
        yaw: -FRAC_PI_2,
        exit: v3(24.6, 3.0, 1.1),
        kind: 0,
    });
    b.put(26.3, 1.0, 1, Some((0.7, 0.4, 0.78)), |m| {
        table(m, 1.4, 0.8, 0.78, DARK_WOOD);
        m.cuboid(
            v3(-0.3, 0.78, -0.2),
            v3(0.3, 0.82, 0.2),
            mtl(tex::PAPER, [0.8, 0.75, 0.6]),
        );
        m.cuboid(
            v3(-0.3, 0.82, -0.2),
            v3(0.3, 0.84, -0.18),
            mtl(tex::FLAT, [0.25, 0.08, 0.06]),
        );
    });
    b.put(25.6, 1.0, 3, Some((0.2, 0.2, 0.5)), chair);
    b.put(25.2, 2.0, 0, Some((0.25, 0.25, 1.6)), dress_form);
    here(b, |m| {
        // Her board of keys, every hook empty but one.
        let c = v3(26.92, 4.6, 3.2);
        m.cuboid(
            c.add(v3(-0.03, -0.3, -0.5)),
            c.add(v3(0.0, 0.3, 0.5)),
            DARK_WOOD,
        );
        for i in 0..8 {
            let z = c.z - 0.4 + i as f32 * 0.115;
            m.prism(
                v3(c.x - 0.03, c.y + 0.1, z),
                v3(c.x - 0.08, c.y + 0.1, z),
                0.006,
                0.006,
                3,
                METAL_M,
            );
        }
        m.prism(
            v3(c.x - 0.07, c.y + 0.05, c.z - 0.06),
            v3(c.x - 0.07, c.y - 0.08, c.z - 0.06),
            0.008,
            0.008,
            4,
            mtl(tex::METAL, [0.7, 0.55, 0.25]),
        );
    });
    b.put(22.5, 4.6, 3, Some((0.9, 0.5, 1.0)), |m| {
        dust_sheet(m, 0.9, 0.45, 1.0, 51)
    });
    spot(spots, 26.3, 3.79, 0.6, HOUSEKEEPER);
    spot(spots, 22.5, 4.02, 4.6, HOUSEKEEPER);
    notes.push(Spot {
        pos: v3(26.3, 3.85, 1.3),
        room: HOUSEKEEPER,
    });

    // ---- the gallery over the garage: the family on the walls, faces gone.
    b.room = GALLERY;
    for (i, x) in [16.9f32, 20.9].iter().enumerate() {
        b.put(*x, 0.06, 2, None, |m| {
            let mut p = Mesh::new();
            scratched_portrait(&mut p, 0.8, 1.05, 60 + i as u32);
            m.place(&p, v3(0.0, 1.35, 0.0), 0.0);
        });
    }
    for (i, x) in [17.4f32, 20.6].iter().enumerate() {
        b.put(*x, 5.94, 0, None, |m| {
            let mut p = Mesh::new();
            scratched_portrait(&mut p, 0.9, 1.1, 70 + i as u32);
            m.place(&p, v3(0.0, 1.3, 0.0), 0.0);
        });
    }
    b.put(19.0, 3.0, 1, Some((1.0, 0.16, 0.45)), |m| bench(m, 2.0));
    b.put(21.3, 4.4, 1, Some((0.7, 0.45, 1.1)), |m| {
        dust_sheet(m, 0.7, 0.45, 1.1, 52)
    });
    here(b, |m| {
        m.cuboid(
            v3(16.6, 3.0, 2.3),
            v3(21.4, 3.008, 3.7),
            mtl(tex::CARPET, [0.5, 0.3, 0.3]).density(1.0),
        );
    });
    spot(spots, 19.0, 3.46, 2.8, GALLERY);
    spot(spots, 21.3, 4.12, 4.4, GALLERY);
    notes.push(Spot {
        pos: v3(19.4, 3.46, 3.1),
        room: GALLERY,
    });

    // ---- the chapel: pews, the altar, the organ he built, the candles.
    b.room = CHAPEL;
    b.y = 0.0;
    for row in 0..6 {
        let x = -9.9 + row as f32 * 0.95;
        for (z, w) in [(2.5f32, 2.6f32), (7.5, 2.6)] {
            b.put(x, z, 1, Some((w * 0.5, 0.3, 1.0)), |m| pew(m, w));
        }
    }
    b.put(-12.2, 4.1, 1, Some((1.0, 0.45, 1.0)), |m| {
        // The altar: stone, a cloth gone grey, candles burnt down.
        m.cuboid(
            v3(-1.0, 0.0, -0.4),
            v3(1.0, 1.0, 0.4),
            STONE.tint([0.6, 0.58, 0.55]),
        );
        m.cuboid(
            v3(-1.05, 1.0, -0.44),
            v3(1.05, 1.03, 0.44),
            mtl(tex::FABRIC, [0.62, 0.6, 0.55]).density(3.0),
        );
        m.cuboid(
            v3(-0.9, 0.3, -0.46),
            v3(0.9, 1.0, -0.44),
            mtl(tex::FABRIC, [0.4, 0.12, 0.12]).density(3.0),
        );
    });
    here(b, |m| {
        for (i, z) in [3.25f32, 3.55, 4.65, 4.95].iter().enumerate() {
            candle(m, v3(-12.25, 1.03, *z), 0.06 + i as f32 * 0.03, i == 1);
        }
        // A plain wooden cross standing on it, black against the window.
        m.cuboid(v3(-12.5, 1.03, 4.02), v3(-12.42, 1.95, 4.18), DARK_WOOD);
        m.cuboid(v3(-12.5, 1.6, 3.82), v3(-12.42, 1.68, 4.38), DARK_WOOD);
        // The organ against the north wall: a pump organ, pipes painted
        // gold, a bench before it. His; every pipe tuned by hand.
        let o = v3(-8.0, 0.0, 0.5);
        m.cuboid(
            o.add(v3(-0.7, 0.0, -0.3)),
            o.add(v3(0.7, 1.0, 0.3)),
            DARK_WOOD,
        );
        m.cuboid(
            o.add(v3(-0.6, 0.85, 0.3)),
            o.add(v3(0.6, 0.9, 0.42)),
            mtl(tex::FLAT, [0.75, 0.72, 0.62]),
        );
        for i in 0..11 {
            let x = o.x - 0.6 + i as f32 * 0.12;
            let h = 1.6 + (1.0 - ((i as f32 - 5.0) / 5.0).abs()) * 0.9;
            m.prism(
                v3(x, 1.0, o.z - 0.15),
                v3(x, 1.0 + h, o.z - 0.15),
                0.04,
                0.04,
                8,
                mtl(tex::METAL, [0.55, 0.45, 0.26]),
            );
        }
        // A lectern, a book open on it.
        let l = v3(-11.4, 0.0, 2.4);
        m.prism(l, l.add(v3(0.0, 1.05, 0.0)), 0.05, 0.04, 6, DARK_WOOD);
        m.obox(
            l.add(v3(0.0, 1.12, 0.0)),
            v3(0.0, 0.0, 0.25),
            v3(0.07, 0.08, 0.0),
            v3(0.18, -0.12, 0.0),
            DARK_WOOD,
        );
        m.obox(
            l.add(v3(0.02, 1.2, 0.0)),
            v3(0.0, 0.0, 0.2),
            v3(0.05, 0.06, 0.0),
            v3(0.13, -0.09, 0.0),
            PAPER_M,
        );
        // Hymn boards either side of the altar: the numbers of the last
        // service, still up.
        for (z, nums) in [(2.55f32, ["1", "4", "7"]), (6.2, ["9", "7", "9"])] {
            m.cuboid(
                v3(-12.92, 1.6, z - 0.3),
                v3(-12.88, 2.6, z + 0.3),
                DARK_WOOD,
            );
            for (k, n) in nums.iter().enumerate() {
                letters(
                    m,
                    n,
                    v3(-12.87, 2.5 - k as f32 * 0.3, z + 0.07),
                    v3(0.0, 0.0, -0.028),
                    v3(0.0, -0.028, 0.0),
                    &mtl(tex::FLAT, [0.75, 0.72, 0.6]),
                );
            }
        }
        // A memorial stone set in the south wall.
        m.cuboid(
            v3(-8.4, 1.3, 9.9),
            v3(-6.6, 2.2, 9.92),
            STONE.tint([0.62, 0.6, 0.57]),
        );
        letters(
            m,
            "BUILT BY ELIAS WREN",
            v3(-6.75, 2.05, 9.895),
            v3(-0.012, 0.0, 0.0),
            v3(0.0, -0.016, 0.0),
            &mtl(tex::FLAT, [0.2, 0.19, 0.18]),
        );
        letters(
            m,
            "1974. FOR QUIET",
            v3(-6.95, 1.75, 9.895),
            v3(-0.012, 0.0, 0.0),
            v3(0.0, -0.016, 0.0),
            &mtl(tex::FLAT, [0.2, 0.19, 0.18]),
        );
    });
    b.solid(v3(-8.7, 0.0, 0.2), v3(-7.3, 2.6, 0.8));
    b.solid(v3(-11.5, 0.0, 2.3), v3(-11.3, 1.2, 2.5));
    b.put(-12.55, 1.2, 3, Some((0.55, 0.3, 2.1)), wardrobe);
    hides.push(Hide {
        room: CHAPEL,
        at: v3(-11.95, 1.0, 1.2),
        eye: v3(-12.55, 1.55, 1.2),
        yaw: -FRAC_PI_2,
        exit: v3(-11.6, 0.0, 1.2),
        kind: 1,
    });
    spot(spots, -12.2, 1.04, 5.0, CHAPEL);
    spot(spots, -5.15, 0.47, 7.5, CHAPEL);
    spot(spots, -8.0, 1.0, 0.85, CHAPEL);
    notes.push(Spot {
        pos: v3(-11.35, 1.27, 2.4),
        room: CHAPEL,
    });

    // ---- the crypt: the family, and the passage he used.
    b.room = CRYPT;
    b.y = -3.0;
    b.solid(v3(-11.47, -3.0, 5.15), v3(-11.33, -0.1, 9.1));
    for (i, (z, len, w, lid)) in [
        (2.5f32, 2.1f32, 0.8f32, 0.0f32),
        (4.3, 2.1, 0.8, 0.0),
        (6.3, 1.1, 0.5, 0.0),
        (8.3, 2.1, 0.8, 0.35),
    ]
    .iter()
    .enumerate()
    {
        b.put(-8.2, *z, 1, Some((w * 0.5, len * 0.5, 0.7)), |m| {
            stone_coffin(m, *len, *w, *lid)
        });
        let _ = i;
    }
    // His own coffin, the lid pushed off, empty: a hiding place.
    hides.push(Hide {
        room: CRYPT,
        at: v3(-8.2, -2.4, 7.7),
        eye: v3(-8.2, -2.45, 8.3),
        yaw: 0.0,
        exit: v3(-8.2, -3.0, 7.4),
        kind: 2,
    });
    here(b, |m| {
        // Names cut in the lids.
        let cut = mtl(tex::FLAT, [0.03, 0.03, 0.03]);
        for (z, name) in [
            (2.5f32, "ADA"),
            (4.3, "MARGARET"),
            (6.3, "ROSE"),
            (8.3, "ELIAS"),
        ] {
            let w = name.len() as f32 * 6.0 * 0.022;
            letters(
                m,
                name,
                v3(-8.05 - w * 0.5, -2.293, z - 0.1),
                v3(0.022, 0.0, 0.0),
                v3(0.0, 0.0, 0.022),
                &cut,
            );
        }
        // Niches in the north and west walls, each with what is left.
        for i in 0..6 {
            let x = -12.2 + i as f32 * 1.4;
            for y in [-2.4f32, -1.4] {
                m.cuboid(
                    v3(x - 0.45, y, 0.08),
                    v3(x + 0.45, y + 0.55, 0.1),
                    mtl(tex::FLAT, [0.03, 0.03, 0.03]),
                );
                if (i + (y as i32) as usize) % 2 == 0 {
                    skull(m, v3(x - 0.1, y, 0.3), PI);
                    m.tube(
                        v3(x + 0.05, y + 0.02, 0.25),
                        v3(x + 0.35, y + 0.03, 0.35),
                        0.015,
                        0.012,
                        4,
                        v3(0.0, 1.0, 0.0),
                        BONE,
                    );
                }
            }
        }
        // Candles on the coffins, long dead, and wax down the stone.
        for (z, n) in [(2.5f32, 2), (4.3, 3), (6.3, 4)] {
            for k in 0..n {
                candle(
                    m,
                    v3(-7.9 + k as f32 * 0.1, -2.3, z - 0.3 + k as f32 * 0.15),
                    0.05 + k as f32 * 0.02,
                    false,
                );
            }
        }
        // The stairwell walled on its east side, so the foot of the
        // stairs is the only way in or out; a lintel over the stone door
        // and the groove it slides in.
        m.cuboid(
            v3(-11.47, -3.0, 5.15),
            v3(-11.33, -0.1, 9.1),
            STONE.tint([0.5, 0.49, 0.47]),
        );
        m.cuboid(
            v3(-12.85, -0.45, 4.9),
            v3(-11.33, -0.1, 5.2),
            STONE.tint([0.42, 0.41, 0.4]),
        );
        m.cuboid(
            v3(-12.85, -3.0, 4.96),
            v3(-10.0, -2.995, 5.14),
            mtl(tex::FLAT, [0.05, 0.05, 0.05]),
        );
        letters(
            m,
            "REST",
            v3(-12.1 + 0.115, -0.2, 4.895),
            v3(-0.01, 0.0, 0.0),
            v3(0.0, -0.01, 0.0),
            &mtl(tex::FLAT, [0.12, 0.11, 0.1]),
        );
        // The passage east: old brick, a rope along the wall to hold.
        m.tube(
            v3(-3.9, -1.9, 6.75),
            v3(-0.15, -1.85, 6.75),
            0.012,
            0.012,
            4,
            v3(0.0, 1.0, 0.0),
            mtl(tex::FABRIC, [0.45, 0.4, 0.3]),
        );
        m.cuboid(
            v3(-4.0, -0.75, 6.6),
            v3(0.0, -0.1, 7.9),
            mtl(tex::BRICK, [0.32, 0.31, 0.3]),
        );
    });
    spot(spots, -12.6, -3.0, 9.4, CRYPT);
    spot(spots, -8.2, -2.3, 2.2, CRYPT);
    notes.push(Spot {
        pos: v3(-8.5, -2.3, 4.5),
        room: CRYPT,
    });

    // ---- the greenhouse: benches of dead plants, vines, a water butt.
    b.room = GREENHOUSE;
    b.y = 0.0;
    for (z, rot) in [(-9.4f32, 0u8), (-2.6, 2)] {
        for x in [3.5f32, 6.0, 9.0, 11.0] {
            if rot == 2 && (5.0..10.0).contains(&x) {
                continue;
            }
            b.put(x, z, rot, Some((0.95, 0.35, 0.85)), |m| {
                table(
                    m,
                    1.9,
                    0.7,
                    0.85,
                    mtl(tex::WOOD, [0.5, 0.42, 0.32]).density(2.0),
                );
                m.cuboid(v3(-0.92, 0.2, -0.33), v3(0.92, 0.23, 0.33), WOOD_M);
            });
            here(b, |m| {
                for k in 0..4 {
                    let px = x - 0.7 + k as f32 * 0.45;
                    dead_plant(
                        m,
                        v3(px, 0.85, z + if rot == 0 { 0.1 } else { -0.1 }),
                        (x * 10.0) as u32 + k,
                    );
                }
            });
        }
    }
    hides.push(Hide {
        room: GREENHOUSE,
        at: v3(11.0, 0.3, -8.8),
        eye: v3(11.0, 0.35, -9.5),
        yaw: 0.0,
        exit: v3(11.0, 0.0, -8.4),
        kind: 0,
    });
    here(b, |m| {
        // Vines from the ribs, dead and hanging.
        let mut rng = Rng::new(5150);
        for i in 0..14 {
            let x = 2.5 + i as f32 * 0.7;
            let z = -6.0 + rng.s() * 3.0;
            let top = v3(x, 3.4, z);
            let mut p = top;
            for _ in 0..5 {
                let q = p.add(v3(rng.s() * 0.15, -0.25 - rng.f() * 0.2, rng.s() * 0.15));
                m.tube(p, q, 0.01, 0.008, 3, v3(1.0, 0.0, 0.0), DEAD_LEAF);
                p = q;
            }
        }
        // A water butt, green-black, and a rusted can.
        m.prism(
            v3(2.6, 0.0, -5.0),
            v3(2.6, 1.0, -5.0),
            0.35,
            0.38,
            12,
            mtl(tex::WOOD, [0.3, 0.28, 0.2]).density(2.0),
        );
        m.prism(
            v3(2.6, 1.0, -5.0),
            v3(2.6, 1.02, -5.0),
            0.32,
            0.32,
            12,
            mtl(tex::FLAT, [0.04, 0.06, 0.03]),
        );
        m.prism(
            v3(5.0, 0.0, -6.6),
            v3(5.0, 0.25, -6.6),
            0.11,
            0.1,
            10,
            RUST_M,
        );
        // Panes fallen out of the roof, broken on the flags, and the
        // black soil spilled from a split sack.
        let mut rng = Rng::new(7272);
        for _ in 0..9 {
            let c = v3(3.0 + rng.f() * 8.5, 0.004, -8.5 + rng.f() * 5.0);
            let (w, d) = (0.08 + rng.f() * 0.25, 0.06 + rng.f() * 0.2);
            m.cuboid(
                c.add(v3(-w, 0.0, -d)),
                c.add(v3(w, 0.008, d)),
                mtl(tex::FLAT, [0.42, 0.48, 0.52]).glow(0.04),
            );
        }
        for i in 0..6 {
            let c = v3(
                9.6 + i as f32 * 0.18,
                0.01,
                -5.6 + (i as f32 * 1.7).sin() * 0.2,
            );
            m.cuboid(
                c.add(v3(-0.25, 0.0, -0.2)),
                c.add(v3(0.25, 0.03, 0.2)),
                mtl(tex::DIRT, [0.12, 0.1, 0.08]),
            );
        }
        m.tube(
            v3(5.08, 0.18, -6.6),
            v3(5.3, 0.3, -6.6),
            0.012,
            0.01,
            5,
            v3(0.0, 1.0, 0.0),
            RUST_M,
        );
    });
    b.solid(v3(2.25, 0.0, -5.4), v3(2.95, 1.0, -4.6));
    // The middle bed: a brick kerb, black soil, the stalks of whatever she
    // grew, and a fig that died standing; baskets hang over it on chains.
    here(b, |m| {
        let kerb = mtl(tex::BRICK, [0.45, 0.33, 0.28]).density(1.6);
        let (x0, x1, z0, z1) = (5.2f32, 8.8f32, -7.4f32, -6.4f32);
        m.cuboid(v3(x0, 0.0, z0), v3(x1, 0.32, z0 + 0.12), kerb);
        m.cuboid(v3(x0, 0.0, z1 - 0.12), v3(x1, 0.32, z1), kerb);
        m.cuboid(v3(x0, 0.0, z0), v3(x0 + 0.12, 0.32, z1), kerb);
        m.cuboid(v3(x1 - 0.12, 0.0, z0), v3(x1, 0.32, z1), kerb);
        m.cuboid(
            v3(x0 + 0.12, 0.0, z0 + 0.12),
            v3(x1 - 0.12, 0.27, z1 - 0.12),
            mtl(tex::DIRT, [0.16, 0.13, 0.1]).density(1.5),
        );
        let mut rng = Rng::new(6161);
        for _ in 0..40 {
            let p = v3(
                x0 + 0.25 + rng.f() * (x1 - x0 - 0.5),
                0.27,
                z0 + 0.2 + rng.f() * 0.6,
            );
            let h = 0.25 + rng.f() * 0.6;
            let top = p.add(v3(rng.s() * 0.2, h, rng.s() * 0.2));
            m.tube(p, top, 0.012, 0.004, 3, v3(1.0, 0.0, 0.0), DEAD_LEAF);
            if rng.f() < 0.35 {
                // A seed head bowed over.
                m.tube(
                    top,
                    top.add(v3(rng.s() * 0.12, -0.08, rng.s() * 0.12)),
                    0.02,
                    0.005,
                    4,
                    v3(1.0, 0.0, 0.0),
                    DEAD_LEAF,
                );
            }
        }
        // The fig: a trunk splitting into bare limbs up under the glass.
        let branch = |m: &mut Mesh,
                      from: V3,
                      dir: V3,
                      len: f32,
                      r: f32,
                      depth: u32,
                      rng: &mut Rng| {
            fn grow(m: &mut Mesh, from: V3, dir: V3, len: f32, r: f32, depth: u32, rng: &mut Rng) {
                let to = from.add(dir.scale(len));
                m.tube(from, to, r, r * 0.7, 6, v3(1.0, 0.0, 0.0), BARK);
                if depth == 0 {
                    return;
                }
                for _ in 0..2 {
                    let d = dir
                        .add(v3(rng.s() * 0.7, 0.15 + rng.f() * 0.3, rng.s() * 0.7))
                        .norm();
                    grow(m, to, d, len * 0.68, r * 0.62, depth - 1, rng);
                }
            }
            grow(m, from, dir, len, r, depth, rng);
        };
        branch(
            m,
            v3(7.0, 0.27, -6.9),
            v3(0.05, 1.0, 0.02).norm(),
            1.0,
            0.07,
            4,
            &mut rng,
        );
        // Hanging baskets, rusted chains, dead trailing stems.
        for (x, z) in [(4.4f32, -6.2f32), (7.0, -5.2), (9.6, -6.2)] {
            let c = v3(x, 2.15, z);
            for k in 0..3 {
                let a = k as f32 / 3.0 * core::f32::consts::TAU;
                m.tube(
                    c.add(v3(a.cos() * 0.17, 0.12, a.sin() * 0.17)),
                    v3(x, 3.3, z),
                    0.004,
                    0.004,
                    3,
                    v3(0.0, 1.0, 0.0),
                    IRON,
                );
            }
            m.lathe(
                c,
                v3(1.0, 0.0, 0.0),
                v3(0.0, 1.0, 0.0),
                v3(0.0, 0.0, 1.0),
                &[
                    (-0.1, 0.0, 0.0, 0.0),
                    (-0.08, 0.1, 0.1, 0.0),
                    (0.04, 0.17, 0.17, 0.0),
                    (0.12, 0.18, 0.18, 0.0),
                ],
                10,
                &|_, _| 0.0,
                RUST_M,
            );
            for k in 0..6 {
                let a = k as f32 * 1.1;
                let p = c.add(v3(a.cos() * 0.16, 0.1, a.sin() * 0.16));
                m.tube(
                    p,
                    p.add(v3(
                        a.cos() * 0.08,
                        -0.5 - (k % 3) as f32 * 0.2,
                        a.sin() * 0.08,
                    )),
                    0.006,
                    0.003,
                    3,
                    v3(1.0, 0.0, 0.0),
                    DEAD_LEAF,
                );
            }
        }
    });
    b.solid(v3(5.2, 0.0, -7.4), v3(8.8, 0.32, -6.4));
    spot(spots, 6.0, 0.86, -9.4, GREENHOUSE);
    spot(spots, 11.0, 0.86, -2.6, GREENHOUSE);
    notes.push(Spot {
        pos: v3(3.5, 0.86, -2.6),
        room: GREENHOUSE,
    });

    // ---- the lodge by the gate: a desk, a stove, the gate's lock.
    b.room = LODGE;
    b.put(24.2, 26.45, 2, Some((0.6, 0.35, 0.78)), |m| {
        table(m, 1.2, 0.7, 0.78, DARK_WOOD)
    });
    b.put(24.2, 27.2, 0, Some((0.2, 0.2, 0.5)), chair);
    b.put(25.3, 29.3, 0, Some((0.55, 0.3, 2.1)), wardrobe);
    hides.push(Hide {
        room: LODGE,
        at: v3(25.3, 1.0, 28.7),
        eye: v3(25.3, 1.55, 29.3),
        yaw: 0.0,
        exit: v3(25.3, 0.0, 28.4),
        kind: 1,
    });
    here(b, |m| {
        // A pot-bellied stove, cold.
        let s = v3(23.0, 0.0, 29.4);
        m.prism(s, s.add(v3(0.0, 0.85, 0.0)), 0.25, 0.28, 10, IRON);
        m.prism(
            s.add(v3(0.0, 0.85, 0.0)),
            s.add(v3(0.0, 2.9, 0.0)),
            0.06,
            0.06,
            8,
            IRON,
        );
    });
    b.solid(v3(22.7, 0.0, 29.1), v3(23.3, 0.9, 29.7));
    // The gate's lock: a brass dial of four wheels, set in the wall that
    // faces the gate.
    let gate_dial = v3(25.9, 1.3, 27.6);
    here(b, |m| {
        let c = gate_dial;
        m.cuboid(
            c.add(v3(0.0, -0.22, -0.22)),
            c.add(v3(0.06, 0.22, 0.22)),
            mtl(tex::METAL, [0.55, 0.45, 0.25]),
        );
        for k in 0..4 {
            let z = c.z - 0.15 + k as f32 * 0.1;
            m.prism(
                v3(c.x - 0.01, c.y, z),
                v3(c.x - 0.05, c.y, z),
                0.04,
                0.04,
                10,
                mtl(tex::METAL, [0.35, 0.28, 0.16]),
            );
        }
        letters(
            m,
            "GATE",
            c.add(v3(-0.005, 0.17, -0.08)),
            v3(0.0, 0.0, 0.012),
            v3(0.0, -0.012, 0.0),
            &mtl(tex::FLAT, [0.15, 0.1, 0.05]),
        );
    });
    spot(spots, 24.2, 0.79, 26.3, LODGE);
    notes.push(Spot {
        pos: v3(24.5, 0.79, 26.5),
        room: LODGE,
    });

    // The attic's round window in the west gable, looking out at the
    // chapel; the gate's numbers are scratched on its glass.
    b.room = ATTIC;
    let attic_scratch = v3(0.04, 7.55, 6.0);
    here(b, |m| {
        let c = v3(0.0, 7.55, 6.0);
        m.prism(
            c.add(v3(0.03, 0.0, 0.0)),
            c.add(v3(-0.03, 0.0, 0.0)),
            0.42,
            0.42,
            16,
            // Night through old glass: dark, so the scratches read.
            mtl(tex::FLAT, [0.05, 0.07, 0.12]).glow(0.1),
        );
        for k in 0..16 {
            let a0 = k as f32 / 16.0 * PI * 2.0;
            let a1 = (k + 1) as f32 / 16.0 * PI * 2.0;
            m.tube(
                c.add(v3(0.06, a0.sin() * 0.44, a0.cos() * 0.44)),
                c.add(v3(0.06, a1.sin() * 0.44, a1.cos() * 0.44)),
                0.03,
                0.03,
                4,
                v3(1.0, 0.0, 0.0),
                DARK_WOOD,
            );
        }
        m.tube(
            c.add(v3(0.05, -0.42, 0.0)),
            c.add(v3(0.05, 0.42, 0.0)),
            0.012,
            0.012,
            4,
            v3(1.0, 0.0, 0.0),
            DARK_WOOD,
        );
        m.tube(
            c.add(v3(0.05, 0.0, -0.42)),
            c.add(v3(0.05, 0.0, 0.42)),
            0.012,
            0.012,
            4,
            v3(0.0, 1.0, 0.0),
            DARK_WOOD,
        );
    });
    Fix {
        gate_dial,
        attic_scratch,
    }
}

/// A portrait whose face has been scratched out, again and again.
pub(crate) fn scratched_portrait(m: &mut Mesh, w: f32, h: f32, seed: u32) {
    painting(m, w, h, tex::PORTRAIT);
    let mut rng = Rng::new(seed);
    let scratch = mtl(tex::FLAT, [0.72, 0.66, 0.56]);
    let face = v3(0.0, h * 0.68, -0.006);
    for _ in 0..9 {
        let a = face.add(v3(rng.s() * w * 0.2, rng.s() * h * 0.14, 0.0));
        let c = a.add(v3(rng.s() * w * 0.2, rng.s() * h * 0.16, 0.0));
        m.tube(a, c, 0.006, 0.003, 3, v3(0.0, 0.0, 1.0), scratch);
    }
    m.cuboid(
        face.add(v3(-w * 0.12, -h * 0.1, -0.001)),
        face.add(v3(w * 0.12, h * 0.1, 0.0)),
        mtl(tex::FLAT, [0.1, 0.08, 0.07]),
    );
}

// ---- the rot in every room ------------------------------------------------------------

/// Stains down the walls, cracks, paper peeling, cobwebs in the corners;
/// in some rooms, words on the wall. Deterministic: the same in every game.
pub(crate) fn decay(b: &mut Build, rooms: &[Room]) {
    let mut rng = Rng::new(1979);
    for (i, r) in rooms.iter().enumerate().skip(1) {
        let room = i as u8;
        if matches!(room, PORCH | GREENHOUSE) {
            continue;
        }
        let y = LEVEL_Y[r.lvl];
        let top = if room == CHAPEL { 4.2 } else { WALL_H };
        b.room = room;
        let (x0, z0, x1, z1) = (r.x0 + 0.085, r.z0 + 0.085, r.x1 - 0.085, r.z1 - 0.085);
        // A point on one of the four walls, and which way is into the room.
        let walls = [
            (v3(x0, 0.0, z0), v3(x1, 0.0, z0), v3(0.0, 0.0, 1.0)),
            (v3(x1, 0.0, z0), v3(x1, 0.0, z1), v3(-1.0, 0.0, 0.0)),
            (v3(x1, 0.0, z1), v3(x0, 0.0, z1), v3(0.0, 0.0, -1.0)),
            (v3(x0, 0.0, z1), v3(x0, 0.0, z0), v3(1.0, 0.0, 0.0)),
        ];
        let area = (r.x1 - r.x0) * (r.z1 - r.z0);
        let n = ((area / 9.0) as u32).clamp(2, 7);
        here(b, |m| {
            for _ in 0..n {
                let (a, c, inn) = walls[rng.below(4)];
                let p = a.lerp(c, 0.1 + rng.f() * 0.8);
                let along = c.sub(a).norm();
                let kind = rng.below(3);
                let face = p.add(inn.scale(0.004)).add(v3(0.0, y, 0.0));
                match kind {
                    0 => {
                        // A water stain running down from the ceiling.
                        let w = 0.25 + rng.f() * 0.6;
                        let len = 0.6 + rng.f() * 1.6;
                        let stain = mtl(tex::DIRT, [0.22, 0.18, 0.12]).density(2.0);
                        let t0 = face.add(v3(0.0, top - 0.02, 0.0));
                        m.quad(
                            [
                                t0.sub(along.scale(w * 0.5)).sub(v3(0.0, len * 0.6, 0.0)),
                                t0.add(along.scale(w * 0.5)).sub(v3(0.0, len, 0.0)),
                                t0.add(along.scale(w * 0.6)),
                                t0.sub(along.scale(w * 0.6)),
                            ],
                            [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                            &stain,
                        );
                    }
                    1 => {
                        // A crack, zigzagging.
                        let crack = mtl(tex::FLAT, [0.05, 0.045, 0.04]);
                        let mut q = face.add(v3(0.0, 0.5 + rng.f() * 1.5, 0.0));
                        for _ in 0..6 {
                            let nq = q.add(along.scale(rng.s() * 0.18)).add(v3(
                                0.0,
                                0.12 + rng.f() * 0.18,
                                0.0,
                            ));
                            if nq.y > y + top - 0.05 {
                                break;
                            }
                            m.tube(q, nq, 0.005, 0.003, 3, inn, crack);
                            q = nq;
                        }
                    }
                    _ => {
                        if r.wall.layer == tex::BRICK || r.wall.layer == tex::TILE {
                            continue;
                        }
                        // Paper peeling off in a curl, the plaster dark behind.
                        let w = 0.3 + rng.f() * 0.35;
                        let h0 = 1.2 + rng.f() * 1.0;
                        let back = mtl(tex::PLASTER, [0.3, 0.27, 0.22]);
                        let base = face.add(v3(0.0, h0, 0.0));
                        m.quad(
                            [
                                base,
                                base.add(along.scale(w)),
                                base.add(along.scale(w)).add(v3(0.0, 0.5, 0.0)),
                                base.add(v3(0.0, 0.5, 0.0)),
                            ],
                            [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                            &back,
                        );
                        let flap = r.wall.tint([
                            r.wall.tint[0] * 0.85,
                            r.wall.tint[1] * 0.85,
                            r.wall.tint[2] * 0.8,
                        ]);
                        let curl = inn.scale(0.18);
                        m.quad(
                            [
                                base.add(curl).add(v3(0.0, 0.05, 0.0)),
                                base.add(along.scale(w)).add(curl.scale(0.7)),
                                base.add(along.scale(w)).add(v3(0.0, 0.5, 0.0)),
                                base.add(v3(0.0, 0.5, 0.0)),
                            ],
                            [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                            &flap,
                        );
                        m.quad(
                            [
                                base.add(v3(0.0, 0.5, 0.0)),
                                base.add(along.scale(w)).add(v3(0.0, 0.5, 0.0)),
                                base.add(along.scale(w)).add(curl.scale(0.7)),
                                base.add(curl).add(v3(0.0, 0.05, 0.0)),
                            ],
                            [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                            &flap,
                        );
                    }
                }
            }
            // Cobwebs in two corners, up under the ceiling.
            for k in 0..2 {
                let (a, c, inn) = walls[(k * 2 + rng.below(2)) % 4];
                let corner = a.add(v3(0.0, y + top - 0.02, 0.0));
                let along = c.sub(a).norm();
                let web = mtl(tex::FLAT, [0.5, 0.5, 0.48]);
                let s = 0.35 + rng.f() * 0.3;
                let arms = [
                    along.scale(s),
                    inn.scale(s),
                    v3(0.0, -s, 0.0),
                    along.scale(s * 0.7).add(v3(0.0, -s * 0.7, 0.0)),
                    inn.scale(s * 0.7).add(v3(0.0, -s * 0.7, 0.0)),
                    along.scale(s * 0.6).add(inn.scale(s * 0.6)),
                ];
                for arm in arms.iter() {
                    m.prism(corner, corner.add(*arm), 0.0015, 0.0015, 3, web);
                }
                for ring in 1..4 {
                    let f = ring as f32 / 4.0;
                    for w in 0..arms.len() - 1 {
                        let p = corner.add(arms[w].scale(f));
                        let q = corner.add(arms[w + 1].scale(f * (0.92 + rng.f() * 0.1)));
                        m.prism(p, q, 0.001, 0.001, 3, web);
                    }
                }
            }
        });
    }
    // Words on the walls, where someone had time to write them.
    let red = mtl(tex::FLAT, [0.32, 0.03, 0.02]);
    let chalk = mtl(tex::FLAT, [0.62, 0.6, 0.55]);
    let writing: [(u8, &str, V3, V3, f32, Mtl); 9] = [
        (
            CORRIDOR,
            "HUSH",
            v3(6.085, 5.2, 7.3),
            v3(0.0, 0.0, -1.0),
            0.05,
            red,
        ),
        (
            CELLAR,
            "SHE CAN HEAR YOU",
            v3(15.915, -1.0, 7.0),
            v3(0.0, 0.0, 1.0),
            0.022,
            red,
        ),
        (
            SERVANTS_HALL,
            "WE ARE NOT ALLOWED TO SPEAK",
            v3(31.915, 2.3, 6.6),
            v3(0.0, 0.0, 1.0),
            0.016,
            chalk,
        ),
        (
            SERVANTS_ROOMS,
            "DONT CRY",
            v3(22.085, 5.0, 11.8),
            v3(0.0, 0.0, -1.0),
            0.03,
            red,
        ),
        (
            GALLERY,
            "WHERE IS ROSE",
            v3(21.6, 5.8, 5.915),
            v3(-1.0, 0.0, 0.0),
            0.025,
            red,
        ),
        (
            CRYPT,
            "HE KEPT HER IN THE DARK",
            v3(-12.915, -1.6, 9.2),
            v3(0.0, 0.0, -1.0),
            0.02,
            chalk,
        ),
        (
            BASEMENT,
            "LIGHT HURTS HER",
            v3(0.085, -1.3, 4.0),
            v3(0.0, 0.0, -1.0),
            0.025,
            red,
        ),
        (
            HOUSEKEEPER,
            "I HEARD HER UNDER THE FLOOR",
            v3(22.085, 5.6, 5.6),
            v3(0.0, 0.0, -1.0),
            0.013,
            chalk,
        ),
        (
            CHAPEL,
            "QUIET",
            v3(-4.085, 3.7, 1.0),
            v3(0.0, 0.0, 1.0),
            0.06,
            red,
        ),
    ];
    for (room, text, at, right, px, col) in writing {
        b.room = room;
        here(b, |m| {
            letters(m, text, at, right.scale(px), v3(0.0, -px, 0.0), &col);
            // A run or two of paint down from the letters.
            let mut rng = Rng::new(text.len() as u32 * 7);
            for _ in 0..3 {
                let x = rng.f() * text.len() as f32 * 6.0 * px;
                let p = at.add(right.scale(x)).add(v3(0.0, -7.0 * px, 0.0));
                let n = right.cross(v3(0.0, 1.0, 0.0)).norm();
                m.tube(
                    p.add(n.scale(0.004)),
                    p.add(n.scale(0.004))
                        .add(v3(0.0, -0.1 - rng.f() * 0.3, 0.0)),
                    px * 0.35,
                    px * 0.15,
                    3,
                    right,
                    col,
                );
            }
        });
    }
    // The nursery: a mobile over the cot, and her nails down the paper.
    b.room = NURSERY;
    here(b, |m| {
        let thread = mtl(tex::FLAT, [0.55, 0.55, 0.55]);
        let hub = v3(4.6, 4.75, 0.75);
        m.prism(hub, hub.add(v3(0.0, 1.15, 0.0)), 0.004, 0.004, 4, thread);
        for k in 0..5 {
            let a = k as f32 / 5.0 * PI * 2.0;
            let end = hub.add(v3(a.cos() * 0.26, 0.0, a.sin() * 0.26));
            m.prism(hub, end, 0.004, 0.004, 4, thread);
            let hang = end.sub(v3(0.0, 0.14 + 0.04 * k as f32, 0.0));
            m.prism(end, hang, 0.003, 0.003, 4, thread);
            m.cuboid(
                hang.sub(v3(0.05, 0.08, 0.012)),
                hang.add(v3(0.05, 0.0, 0.012)),
                mtl(
                    tex::FLAT,
                    [0.6, 0.48 - k as f32 * 0.05, 0.3 + k as f32 * 0.07],
                ),
            );
        }
        let gouge = mtl(tex::PLASTER, [0.82, 0.78, 0.7]);
        for (z, y) in [(1.2f32, 3.5f32), (2.6, 3.3), (3.8, 3.6)] {
            for f in 0..4 {
                let zz = z + f as f32 * 0.035;
                m.prism(
                    v3(0.085, y + 0.55, zz),
                    v3(0.085, y, zz + 0.05),
                    0.006,
                    0.004,
                    3,
                    gouge,
                );
            }
        }
    });
    // The dining table still laid: plates of something gone black, a roast
    // sunk to the bone, the glasses knocked over, the candles drowned.
    b.room = DINING;
    here(b, |m| {
        let top = 0.785;
        let rot = mtl(tex::DIRT, [0.16, 0.12, 0.06]).density(3.0);
        let mould = mtl(tex::DIRT, [0.32, 0.36, 0.22]).density(5.0);
        for (x, z) in [
            (2.2f32, 2.75f32),
            (3.0, 2.75),
            (3.8, 2.75),
            (2.2, 3.25),
            (3.0, 3.25),
            (3.8, 3.25),
        ] {
            m.prism(
                v3(x, top, z),
                v3(x, top + 0.015, z),
                0.13,
                0.12,
                12,
                CERAMIC,
            );
            m.prism(
                v3(x, top + 0.015, z),
                v3(x + 0.02, top + 0.04, z),
                0.07,
                0.05,
                7,
                rot,
            );
            m.prism(
                v3(x + 0.03, top + 0.03, z - 0.02),
                v3(x + 0.03, top + 0.045, z - 0.02),
                0.03,
                0.02,
                5,
                mould,
            );
            m.tube(
                v3(x + 0.17, top + 0.005, z),
                v3(
                    x + 0.17,
                    top + 0.005,
                    z + 0.18 * if z < 3.0 { -1.0 } else { 1.0 },
                ),
                0.006,
                0.006,
                3,
                v3(0.0, 1.0, 0.0),
                METAL_M,
            );
        }
        // The roast, on a platter.
        m.prism(
            v3(3.0, top, 3.0),
            v3(3.0, top + 0.02, 3.0),
            0.28,
            0.26,
            14,
            CERAMIC,
        );
        m.lathe(
            v3(3.0, top + 0.02, 3.0),
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.16, 0.1, 0.0),
                (0.06, 0.17, 0.11, 0.0),
                (0.11, 0.12, 0.08, 0.0),
                (0.13, 0.0, 0.0, 0.0),
            ],
            8,
            &|_, a| 0.12 * (a * 3.0).sin(),
            mtl(tex::DIRT, [0.24, 0.12, 0.07]).density(4.0),
        );
        for k in 0..3 {
            let x = 2.9 + k as f32 * 0.08;
            m.tube(
                v3(x, top + 0.1, 2.97),
                v3(x + 0.02, top + 0.17, 2.93),
                0.008,
                0.005,
                4,
                v3(1.0, 0.0, 0.0),
                BONE,
            );
        }
        // Fruit in a bowl, black.
        m.prism(
            v3(2.35, top, 3.0),
            v3(2.35, top + 0.07, 3.0),
            0.07,
            0.13,
            10,
            CERAMIC,
        );
        for k in 0..4 {
            let a = k as f32 * 1.7;
            let p = v3(2.35 + a.cos() * 0.05, top + 0.09, 3.0 + a.sin() * 0.05);
            m.prism(
                p.sub(v3(0.0, 0.03, 0.0)),
                p.add(v3(0.0, 0.03, 0.0)),
                0.035,
                0.035,
                6,
                rot,
            );
        }
        // Glasses, two fallen, a dark ring where the wine dried.
        for (x, z, fallen) in [
            (2.45f32, 2.6f32, false),
            (3.25, 2.6, true),
            (3.55, 3.4, true),
            (2.6, 3.4, false),
        ] {
            let glass = mtl(tex::GLASS, [0.5, 0.52, 0.5]).glow(0.1);
            if fallen {
                m.tube(
                    v3(x, top + 0.035, z),
                    v3(x + 0.14, top + 0.035, z + 0.03),
                    0.035,
                    0.012,
                    7,
                    v3(0.0, 1.0, 0.0),
                    glass,
                );
                m.prism(
                    v3(x + 0.08, top, z + 0.08),
                    v3(x + 0.08, top + 0.002, z + 0.08),
                    0.1,
                    0.1,
                    9,
                    mtl(tex::FLAT, [0.16, 0.03, 0.03]),
                );
            } else {
                m.prism(v3(x, top, z), v3(x, top + 0.09, z), 0.012, 0.012, 5, glass);
                m.prism(
                    v3(x, top + 0.09, z),
                    v3(x, top + 0.16, z),
                    0.02,
                    0.035,
                    7,
                    glass,
                );
            }
        }
        // Candlesticks, the wax run onto the cloth.
        for x in [2.6f32, 3.4] {
            m.prism(
                v3(x, top, 3.0),
                v3(x, top + 0.2, 3.0),
                0.02,
                0.015,
                7,
                mtl(tex::METAL, [0.55, 0.45, 0.25]),
            );
            m.prism(
                v3(x, top + 0.2, 3.0),
                v3(x, top + 0.24, 3.0),
                0.012,
                0.012,
                6,
                CANDLE,
            );
            m.prism(
                v3(x, top, 3.0),
                v3(x, top + 0.004, 3.0),
                0.07,
                0.06,
                7,
                CANDLE,
            );
        }
        // A cloth, gone the colour of tea.
        m.cuboid(
            v3(1.75, top - 0.004, 2.48),
            v3(4.25, top + 0.001, 3.52),
            mtl(tex::FABRIC, [0.6, 0.55, 0.42]).density(3.0),
        );
    });
    // Dust sheets over the living room's armchair and the study's spare
    // chair; a sheet over the long mirror on the landing.
    b.room = LIVING;
    b.put(0.8, 11.3, 0, Some((0.45, 0.45, 0.95)), |m| {
        dust_sheet(m, 0.45, 0.45, 0.95, 77)
    });
}

// ---- lamps ------------------------------------------------------------------------------

pub(crate) fn lamps(push: &mut dyn FnMut(V3, [f32; 3], f32, u8, LampKind)) {
    let warm = [1.0, 0.72, 0.42];
    push(
        v3(24.5, 2.5, 3.0),
        [0.7, 0.72, 0.62],
        4.5,
        SCULLERY,
        LampKind::Flicker,
    );
    push(
        v3(27.0, 2.5, 9.0),
        warm,
        6.5,
        SERVANTS_HALL,
        LampKind::Steady,
    );
    push(
        v3(31.2, 0.5, 9.2),
        [1.2, 0.4, 0.1],
        4.0,
        SERVANTS_HALL,
        LampKind::Fire,
    );
    push(
        v3(29.5, 2.5, 3.0),
        [0.8, 0.6, 0.4],
        4.5,
        BACK_STAIRS,
        LampKind::Dying,
    );
    push(
        v3(27.0, 5.5, 9.0),
        [0.75, 0.6, 0.45],
        6.0,
        SERVANTS_ROOMS,
        LampKind::Flicker,
    );
    push(
        v3(29.5, 5.5, 3.0),
        [0.7, 0.6, 0.45],
        4.5,
        WING_LANDING,
        LampKind::Steady,
    );
    push(
        v3(26.3, 4.2, 1.3),
        [1.1, 0.68, 0.36],
        4.5,
        HOUSEKEEPER,
        LampKind::Steady,
    );
    push(
        v3(19.0, 5.5, 3.0),
        [0.8, 0.55, 0.45],
        5.5,
        GALLERY,
        LampKind::Flicker,
    );
    // The chapel: one candle-coloured lamp high in the nave, and a cold one
    // by the altar.
    push(
        v3(-8.5, 3.6, 5.0),
        [0.95, 0.7, 0.45],
        9.0,
        CHAPEL,
        LampKind::Flicker,
    );
    push(
        v3(-12.0, 1.4, 3.55),
        [1.0, 0.55, 0.25],
        4.5,
        CHAPEL,
        LampKind::Fire,
    );
    push(
        v3(-11.5, 2.4, 5.0),
        [0.35, 0.4, 0.75],
        4.5,
        CHAPEL,
        LampKind::Moon,
    );
    // The crypt: candles on the coffins that someone keeps lit.
    push(
        v3(-7.9, -1.9, 4.3),
        [1.0, 0.55, 0.25],
        5.0,
        CRYPT,
        LampKind::Fire,
    );
    push(
        v3(-8.2, -1.8, 8.6),
        [0.9, 0.5, 0.25],
        4.5,
        CRYPT,
        LampKind::Fire,
    );
    push(
        v3(-2.0, -1.2, 7.25),
        [0.55, 0.4, 0.3],
        3.0,
        CRYPT,
        LampKind::Fire,
    );
    push(
        v3(7.0, 4.5, -6.0),
        [1.4, 1.6, 2.3],
        12.0,
        GREENHOUSE,
        LampKind::Moon,
    );
    push(
        v3(24.0, 2.4, 28.0),
        [0.9, 0.7, 0.45],
        4.0,
        LODGE,
        LampKind::Flicker,
    );
    // The night over the grounds, and the street lamp in the lane.
    // The moon, low in the south-west, over everything inside the wall.
    push(
        v3(-10.0, 40.0, 60.0),
        [2.5, 2.8, 4.3],
        150.0,
        OUTSIDE,
        LampKind::Moon,
    );
    push(
        v3(22.9, 4.1, 33.5),
        [1.4, 0.85, 0.4],
        11.0,
        OUTSIDE,
        LampKind::Steady,
    );
}

// ---- the Keeper's paths through the new rooms and the grounds ------------------------

/// Nodes (appended after the house's own) and the edges joining them,
/// with indices into the full list; `base` is where these nodes start.
pub(crate) fn nav(base: usize) -> (Vec<V3>, Vec<Edge>, Vec<usize>) {
    let n = |lvl: usize, x: f32, z: f32| v3(x, LEVEL_Y[lvl], z);
    let nodes = vec![
        n(1, 21.2, 3.0),  // 0 garage, by the scullery door
        n(1, 22.0, 3.0),  // 1 scullery door
        n(1, 24.5, 3.0),  // 2 scullery
        n(1, 24.5, 6.0),  // 3 scullery to the servants' hall
        n(1, 25.0, 7.6),  // 4 servants' hall west
        n(1, 30.0, 7.4),  // 5 servants' hall east
        n(1, 29.4, 6.0),  // 6 arch to the back stairs
        n(1, 31.1, 5.8),  // 7 foot of the back stairs
        n(2, 31.1, 0.45), // 8 top of the back stairs
        n(2, 29.0, 1.2),  // 9 back landing
        n(2, 28.9, 6.0),  // 10 landing to the servants' rooms
        n(2, 27.0, 8.4),  // 11 servants' rooms
        n(2, 27.0, 4.6),  // 12 landing to the housekeeper's room
        n(2, 24.5, 3.2),  // 13 housekeeper's room
        n(2, 24.5, 6.0),  // 14 housekeeper's to the servants' rooms
        n(2, 22.0, 3.0),  // 15 housekeeper's to the gallery
        n(2, 19.0, 1.5),  // 16 gallery
        n(2, 16.0, 3.0),  // 17 the bookcase door
        n(2, 15.2, 3.0),  // 18 the study, by the bookcase
        n(1, 26.5, 12.0), // 19 the back door
        n(1, 26.5, 13.2), // 20 outside the back door
        // The grounds.
        n(1, 8.0, 12.0),        // 21 the front door
        n(1, 8.0, 15.0),        // 22 the porch steps
        n(1, 8.0, 19.5),        // 23 the path
        n(1, 12.0, 21.0),       // 24 the path to the drive
        n(1, 19.0, 8.0),        // 25 the drive by the garage
        n(1, 19.0, 15.0),       // 26 the drive
        n(1, 19.0, 21.0),       // 27 the drive, half way
        n(1, 19.0, 28.6),       // 28 inside the gate
        n(1, 21.4, 27.6),       // 29 outside the lodge
        n(1, 22.0, 27.6),       // 30 lodge door
        n(1, 23.8, 28.0),       // 31 lodge
        n(1, 28.0, 14.5),       // 32 behind the wing
        n(1, 34.0, 6.0),        // 33 east of the wing
        n(1, 34.0, -1.5),       // 34 north-east corner
        n(1, 17.0, -1.5),       // 35 behind the garage
        n(1, 13.0, -1.0),       // 36 north of the kitchen
        n(1, 7.0, -1.2),        // 37 outside the greenhouse
        n(1, 7.0, -2.0),        // 38 greenhouse door
        n(1, 7.0, -4.0),        // 39 greenhouse
        n(1, 4.0, -6.0),        // 40 greenhouse west
        n(1, 10.5, -6.0),       // 41 greenhouse east
        n(1, -2.0, -1.0),       // 42 north-west of the house
        n(1, -2.0, 5.0),        // 43 west of the house
        n(1, -4.0, 5.0),        // 44 chapel door
        n(1, -6.0, 5.0),        // 45 chapel, at the back
        n(1, -11.0, 5.0),       // 46 chapel, before the altar
        n(1, -10.9, 9.5),       // 47 the top of the crypt steps
        n(1, -12.1, 9.6),       // 48 on the top step
        n(0, -12.1, 4.7),       // 49 foot of the crypt steps
        n(0, -10.3, 7.25),      // 50 crypt, west aisle
        n(0, -6.0, 7.25),       // 51 crypt, by the passage
        n(0, -4.0, 7.25),       // 52 the passage, west end
        n(0, -0.5, 7.25),       // 53 the passage, east end
        n(0, -2.2, 7.25),       // 54 the passage, half way
        n(0, 1.2, 7.25),        // 55 basement, by the bricked wall
        n(1, -2.0, 14.0),       // 56 south-west of the house
        n(1, -9.0, 11.2),       // 57 the graves
        n(1, 3.0, 14.0),        // 58 front of the living room
        n(1, 14.0, 14.0),       // 59 front of the kitchen
        n(1, 20.6, 5.3),        // 60 garage, east of the car by the door
        n(1, 8.0, 13.4),        // 61 the porch
        n(1, 34.9, 18.0),       // 62 inside the cart gate
        n(1, 37.6, 18.0),       // 63 the field beyond it
        n(1, 15.0, -4.4),       // 64 by the well
        v3(-12.1, -2.45, 6.35), // 65 on the crypt steps, just above the stone
    ];
    let b = base;
    let e = |a: usize, c: usize| Edge {
        a: a + b,
        b: c + b,
        door: None,
        ladder: false,
    };
    let d = |a: usize, c: usize, door: u8| Edge {
        a: a + b,
        b: c + b,
        door: Some(door),
        ladder: false,
    };
    // Into the house's own nodes: garage (9), study (35), basement east
    // (44), basement middle (42), hall by the front door (2).
    let x = |a: usize, house_node: usize, door: Option<u8>| Edge {
        a: a + b,
        b: house_node,
        door,
        ladder: false,
    };
    let edges = vec![
        // Round the back of the car, never through its boot.
        e(0, 60),
        d(0, 1, D_SCULLERY),
        e(1, 2),
        e(2, 3),
        d(3, 4, 17),
        e(4, 5),
        e(5, 6),
        e(6, 7),
        e(7, 8),
        e(8, 9),
        e(9, 10),
        d(10, 11, 28),
        e(9, 12),
        d(12, 13, 21),
        e(13, 14),
        d(14, 11, 22),
        e(13, 15),
        d(15, 16, 20),
        e(16, 17),
        d(17, 18, D_BOOKCASE),
        x(18, 35, None),
        e(4, 19),
        d(19, 20, D_BACKDOOR),
        x(21, 2, None),
        d(21, 61, D_FRONT),
        e(61, 22),
        e(22, 23),
        e(23, 24),
        e(24, 27),
        e(25, 26),
        e(26, 27),
        e(27, 28),
        e(28, 29),
        d(29, 30, D_LODGE),
        e(30, 31),
        d(25, 60, D_GARAGE),
        x(60, 9, None),
        e(26, 32),
        e(20, 32),
        e(32, 33),
        e(33, 34),
        e(34, 35),
        e(35, 36),
        e(36, 37),
        d(37, 38, D_GREENHOUSE),
        e(38, 39),
        e(39, 40),
        e(39, 41),
        e(37, 42),
        e(42, 43),
        d(43, 44, D_CHAPEL),
        e(44, 45),
        e(45, 46),
        e(46, 47),
        e(47, 48),
        e(48, 65),
        d(65, 49, D_SLAB),
        e(49, 50),
        e(50, 51),
        e(51, 52),
        e(52, 54),
        e(54, 53),
        d(53, 55, D_TUNNEL),
        x(55, 42, None),
        x(55, 44, None),
        e(43, 56),
        e(56, 57),
        e(56, 58),
        e(58, 22),
        e(22, 59),
        e(59, 26),
        e(32, 62),
        e(33, 62),
        d(62, 63, D_CART),
        e(36, 64),
        e(35, 64),
    ];
    let patrol = [
        2usize, 4, 5, 7, 9, 11, 13, 14, 16, 31, 39, 46, 50, 57, 27, 33,
    ]
    .iter()
    .map(|i| i + b)
    .collect();
    (nodes, edges, patrol)
}

// ---- the outside, dressed ----------------------------------------------------------

/// Is (x, z) open ground: inside the wall, off the buildings, the drive,
/// the paths, the hedges, the graves and the fountain?
fn open_ground(x: f32, z: f32, margin: f32) -> bool {
    let (gx0, gz0, gx1, gz1) = GROUNDS;
    if x < gx0 + 0.4 || x > gx1 - 0.4 || z < gz0 + 0.4 || z > gz1 - 0.4 {
        return false;
    }
    let blocked: [(f32, f32, f32, f32); 12] = [
        (16.6, 6.0, 21.4, 31.0),
        (6.8, 16.0, 9.2, 22.0),
        (9.2, 20.2, 16.6, 22.0),
        (-3.6, 4.2, 0.0, 5.8),
        (-3.6, 5.8, -2.0, 14.5),
        (-2.0, 12.9, 5.0, 14.5),
        (5.0, 17.0, 6.4, 21.6),
        (9.6, 17.0, 11.0, 19.6),
        (12.0, 22.6, 16.0, 23.6),
        (-14.6, 12.2, -6.8, 18.8),
        (6.3, 22.8, 9.7, 26.2),
        (13.4, -7.0, 16.2, -5.0),
    ];
    let hit = |r: &(f32, f32, f32, f32)| {
        x > r.0 - margin && x < r.2 + margin && z > r.1 - margin && z < r.3 + margin
    };
    !(FOOTPRINTS.iter().any(hit) || blocked.iter().any(hit))
}

/// Ivy up a wall facing -x (at `x`), from z0 to z1, kept off the windows.
fn ivy(
    m: &mut Mesh,
    x: f32,
    z0: f32,
    z1: f32,
    top: f32,
    holes: &[(f32, f32, f32, f32)],
    seed: u32,
) {
    let leaf = mtl(tex::LEAF, [0.32, 0.4, 0.26]).density(6.0);
    let stem = mtl(tex::WOOD, [0.28, 0.22, 0.16]).density(3.0);
    let mut rng = Rng::new(seed);
    let clear = |z: f32, y: f32| {
        !holes
            .iter()
            .any(|h| z > h.0 - 0.1 && z < h.1 + 0.1 && y > h.2 - 0.1 && y < h.3 + 0.1)
    };
    let roots = ((z1 - z0) * 0.9) as usize + 2;
    for r in 0..roots {
        let mut p = v3(
            x - 0.03,
            -0.05,
            z0 + (r as f32 + rng.f()) * (z1 - z0) / roots as f32,
        );
        let mut heading = rng.s() * 0.4;
        let reach = top * (0.45 + rng.f() * 0.55);
        while p.y < reach {
            heading = (heading + rng.s() * 0.35).clamp(-0.8, 0.8);
            let q = v3(x - 0.03, p.y + 0.22, (p.z + heading * 0.22).clamp(z0, z1));
            if !clear(q.z, q.y) {
                heading = -heading;
                if !clear(q.z, q.y + 0.4) {
                    break;
                }
            }
            m.tube(p, q, 0.012, 0.01, 3, v3(1.0, 0.0, 0.0), stem);
            // Leaves either side of the stem, flat to the wall, overlapping.
            for _ in 0..5 {
                let c = q.add(v3(-0.02 - rng.f() * 0.05, rng.s() * 0.16, rng.s() * 0.2));
                if !clear(c.z, c.y) || c.z < z0 || c.z > z1 {
                    continue;
                }
                let s = 0.06 + rng.f() * 0.05;
                let a = rng.f() * PI;
                let (ca, sa) = (a.cos() * s, a.sin() * s);
                m.quad(
                    [
                        c.add(v3(0.0, ca, sa)),
                        c.add(v3(-0.02, -sa * 0.6, ca * 0.6)),
                        c.add(v3(0.0, -ca, -sa)),
                        c.add(v3(-0.02, sa * 0.6, -ca * 0.6)),
                    ],
                    [(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)],
                    &leaf,
                );
            }
            p = q;
        }
    }
}

fn wheelbarrow(m: &mut Mesh, c: V3, yaw: f32) {
    let rust = mtl(tex::RUST, [0.55, 0.42, 0.34]).density(2.5);
    let wood = mtl(tex::WOOD, [0.4, 0.33, 0.26]).density(2.0);
    let tyre = mtl(tex::FLAT, [0.05, 0.05, 0.05]);
    let mut p = Mesh::new();
    // The tray: a sloped steel box, open on top, its front lip low.
    let tray = |u: f32, w: f32, y: f32| v3(u, y, w);
    let rim = [(-0.45f32, 0.32f32), (0.45, 0.36)];
    let _ = rim;
    for (a, b2) in [
        (
            [tray(-0.4, -0.3, 0.6), tray(0.35, -0.34, 0.65)],
            [tray(-0.25, -0.18, 0.32), tray(0.2, -0.2, 0.32)],
        ),
        (
            [tray(0.35, 0.34, 0.65), tray(-0.4, 0.3, 0.6)],
            [tray(0.2, 0.2, 0.32), tray(-0.25, 0.18, 0.32)],
        ),
        (
            [tray(-0.4, 0.3, 0.6), tray(-0.4, -0.3, 0.6)],
            [tray(-0.25, 0.18, 0.32), tray(-0.25, -0.18, 0.32)],
        ),
        (
            [tray(0.35, -0.34, 0.65), tray(0.35, 0.34, 0.65)],
            [tray(0.2, -0.2, 0.32), tray(0.2, 0.2, 0.32)],
        ),
        (
            [tray(-0.25, -0.18, 0.32), tray(0.2, -0.2, 0.32)],
            [tray(-0.25, 0.18, 0.32), tray(0.2, 0.2, 0.32)],
        ),
    ] {
        p.quad(
            [a[0], a[1], b2[1], b2[0]],
            [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
            &rust,
        );
    }
    // Rainwater gone black in the bottom of it.
    p.cuboid(
        v3(-0.22, 0.34, -0.16),
        v3(0.17, 0.36, 0.16),
        mtl(tex::GLASS, [0.05, 0.06, 0.07]),
    );
    // Handles back to the legs, the wheel at the front, flat.
    for s in [-1.0f32, 1.0] {
        p.tube(
            v3(0.5, 0.35, s * 0.2),
            v3(-1.05, 0.62, s * 0.3),
            0.022,
            0.022,
            6,
            v3(0.0, 1.0, 0.0),
            wood,
        );
        p.tube(
            v3(-0.3, 0.42, s * 0.22),
            v3(-0.35, 0.0, s * 0.24),
            0.018,
            0.018,
            5,
            v3(1.0, 0.0, 0.0),
            rust,
        );
    }
    let w = v3(0.55, 0.2, 0.0);
    for k in 0..12 {
        let a0 = k as f32 / 12.0 * PI * 2.0;
        let a1 = (k + 1) as f32 / 12.0 * PI * 2.0;
        let r = if k == 9 || k == 10 { 0.16 } else { 0.2 };
        p.tube(
            w.add(v3(a0.cos() * r, a0.sin() * r - (0.2 - r), 0.0)),
            w.add(v3(a1.cos() * r, a1.sin() * r - (0.2 - r), 0.0)),
            0.04,
            0.04,
            5,
            v3(0.0, 0.0, 1.0),
            tyre,
        );
    }
    p.prism(
        w.add(v3(0.0, 0.0, -0.06)),
        w.add(v3(0.0, 0.0, 0.06)),
        0.05,
        0.05,
        8,
        rust,
    );
    m.place(&p, c, yaw);
}

/// The grounds at night: grass and dead patches, leaves, the drive's
/// kerbs, puddles, a birdbath, a broken bench, the barrow, the wall's
/// coping, cracks and creepers, ivy on the old house, its roof and
/// chimney, the porch's steps and pillars.
pub(crate) fn outside(b: &mut Build) {
    b.room = OUTSIDE;
    b.y = 0.0;
    let g = -0.05;
    here(b, |m| {
        let mut rng = Rng::new(31337);
        // Grass in tufts, thin over the whole lawn, thicker by the walls.
        let blades = [
            mtl(tex::FLAT, [0.09, 0.12, 0.07]),
            mtl(tex::FLAT, [0.12, 0.13, 0.08]),
            mtl(tex::FLAT, [0.15, 0.13, 0.08]),
        ];
        let mut tufts = 0;
        let mut tries = 0;
        while tufts < 4200 && tries < 40000 {
            tries += 1;
            let x = -16.0 + rng.f() * 52.0;
            let z = -12.0 + rng.f() * 42.0;
            if !open_ground(x, z, 0.15) {
                continue;
            }
            tufts += 1;
            let col = &blades[rng.below(3)];
            let n = 4 + rng.below(4);
            for _ in 0..n {
                // One blade, one thin triangle, leaning.
                let base = v3(x + rng.s() * 0.09, g, z + rng.s() * 0.09);
                let h = 0.1 + rng.f() * 0.24;
                let a = rng.f() * PI;
                let w = v3(a.cos() * 0.018, 0.0, a.sin() * 0.018);
                let tip = base.add(v3(rng.s() * 0.1, h, rng.s() * 0.1));
                m.tri(
                    base.sub(w),
                    base.add(w),
                    tip,
                    (0.0, 1.0),
                    (1.0, 1.0),
                    (0.5, 0.0),
                    col,
                );
            }
        }
        // Dead patches where nothing grows, and the leaves of every autumn
        // since, in drifts against whatever stands.
        for _ in 0..55 {
            let x = -15.0 + rng.f() * 50.0;
            let z = -11.0 + rng.f() * 40.0;
            if !open_ground(x, z, 0.6) {
                continue;
            }
            // A ragged patch of bare earth, a fan of uneven points.
            let r = 0.4 + rng.f() * 1.1;
            let bare = mtl(tex::DIRT, [0.3, 0.26, 0.2]).density(1.2);
            let c = v3(x, g + 0.004, z);
            let k = 11;
            let rad: Vec<f32> = (0..k).map(|_| r * (0.55 + rng.f() * 0.5)).collect();
            for i in 0..k {
                let (a0, a1) = (
                    i as f32 / k as f32 * PI * 2.0,
                    (i + 1) as f32 / k as f32 * PI * 2.0,
                );
                let (r0, r1) = (rad[i], rad[(i + 1) % k]);
                m.tri(
                    c,
                    c.add(v3(a0.cos() * r0, 0.0, a0.sin() * r0)),
                    c.add(v3(a1.cos() * r1, 0.0, a1.sin() * r1)),
                    (0.5, 0.5),
                    (0.5 + a0.cos() * 0.5, 0.5 + a0.sin() * 0.5),
                    (0.5 + a1.cos() * 0.5, 0.5 + a1.sin() * 0.5),
                    &bare,
                );
            }
        }
        let leaves = [
            mtl(tex::FABRIC, [0.38, 0.24, 0.1]).density(6.0),
            mtl(tex::FABRIC, [0.3, 0.27, 0.14]).density(6.0),
            mtl(tex::FABRIC, [0.45, 0.33, 0.14]).density(6.0),
            mtl(tex::FABRIC, [0.22, 0.15, 0.08]).density(6.0),
        ];
        let mut placed = 0;
        while placed < 1800 {
            // Near the walls and the drive, where the wind leaves them.
            let (x, z) = match rng.below(4) {
                0 => (-16.0 + rng.f() * 52.0, 29.6 - rng.f() * rng.f() * 3.0),
                1 => (-15.6 + rng.f() * rng.f() * 3.0, -12.0 + rng.f() * 42.0),
                2 => (16.6 + rng.f() * 4.8, 6.0 + rng.f() * 24.0),
                _ => (-16.0 + rng.f() * 52.0, -12.0 + rng.f() * 42.0),
            };
            placed += 1;
            if !(open_ground(x, z, 0.0) || (16.6..21.4).contains(&x) && z > 6.0 && z < 29.5) {
                continue;
            }
            let c = v3(x, g + 0.03 + rng.f() * 0.006, z);
            let s = 0.04 + rng.f() * 0.04;
            let a = rng.f() * PI * 2.0;
            let (ca, sa) = (a.cos() * s, a.sin() * s);
            let lift = rng.s() * 0.015;
            m.quad(
                [
                    c.add(v3(ca, lift, sa)),
                    c.add(v3(-sa * 0.55, 0.0, ca * 0.55)),
                    c.add(v3(-ca, -lift, -sa)),
                    c.add(v3(sa * 0.55, 0.0, -ca * 0.55)),
                ],
                [(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)],
                &leaves[rng.below(4)],
            );
        }
        // Kerbs along the drive, sunk and tipped, some gone.
        let kerb = mtl(tex::WEATHERED, [0.5, 0.49, 0.46]).density(1.5);
        for x in [16.5f32, 21.5] {
            let mut z = 6.2;
            while z < 29.2 {
                let len = 0.55 + rng.f() * 0.2;
                if rng.f() > 0.08 {
                    let sink = rng.f() * 0.06;
                    let tip = rng.s() * 0.04;
                    m.obox(
                        v3(x, g + 0.05 - sink, z + len * 0.5),
                        v3(0.08, tip, 0.0),
                        v3(-tip, 0.07, 0.0),
                        v3(0.0, 0.0, len * 0.5 - 0.02),
                        kerb,
                    );
                }
                z += len;
            }
        }
        for (x0, x1, z) in [
            (9.2f32, 16.6f32, 19.95f32),
            (9.2, 16.6, 22.1),
            (-2.0, 5.0, 12.8),
            (-2.0, 5.0, 14.6),
        ] {
            let mut x = x0;
            while x < x1 {
                let len = 0.5 + rng.f() * 0.2;
                m.obox(
                    v3(x + len * 0.5, g + 0.03, z),
                    v3(len * 0.5 - 0.02, 0.0, 0.0),
                    v3(0.0, 0.05, 0.0),
                    v3(0.0, 0.0, 0.07),
                    kerb,
                );
                x += len;
            }
        }
        // Puddles in the low places, black, catching the moon.
        let water = mtl(tex::GLASS, [0.1, 0.11, 0.13]);
        for (x, z, r) in [
            (18.2f32, 12.5f32, 0.9f32),
            (20.1, 19.0, 0.6),
            (17.4, 25.5, 1.1),
            (8.0, 18.5, 0.5),
            (-2.8, 9.0, 0.45),
            (3.5, 20.0, 0.8),
            (27.0, 20.0, 1.0),
            (-10.0, 8.0, 0.7),
            (30.0, -6.0, 0.9),
            (40.0, 18.0, 0.7),
        ] {
            m.prism(
                v3(x, g + 0.031, z),
                v3(x, g + 0.034, z),
                r,
                r * 0.7,
                14,
                water,
            );
            m.prism(
                v3(x, g + 0.0305, z),
                v3(x, g + 0.031, z),
                r * 1.12,
                r * 0.8,
                14,
                mtl(tex::DIRT, [0.1, 0.08, 0.06]),
            );
        }
        // A birdbath by the graves, green water in its bowl.
        let c = v3(-10.5, g, 21.0);
        m.lathe(
            c,
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.26, 0.26, 0.0),
                (0.12, 0.24, 0.24, 0.0),
                (0.16, 0.09, 0.09, 0.0),
                (0.75, 0.07, 0.07, 0.0),
                (0.82, 0.18, 0.18, 0.0),
                (0.95, 0.42, 0.42, 0.0),
                (1.0, 0.44, 0.44, 0.0),
                (0.92, 0.38, 0.38, 0.0),
            ],
            14,
            &|_, _| 0.0,
            mtl(tex::WEATHERED, [0.58, 0.58, 0.54]).density(1.2),
        );
        m.prism(
            c.add(v3(0.0, 0.93, 0.0)),
            c.add(v3(0.0, 0.94, 0.0)),
            0.37,
            0.37,
            14,
            mtl(tex::GLASS, [0.06, 0.09, 0.06]),
        );
        // The bench by the chapel, its back broken off, one leg gone.
        let wood = mtl(tex::WOOD, [0.36, 0.3, 0.24]).density(2.0);
        let bx = v3(-9.0, g, 24.6);
        for k in 0..3 {
            let z = bx.z - 0.15 + k as f32 * 0.15;
            m.obox(
                v3(bx.x, bx.y + 0.38 - k as f32 * 0.04, z),
                v3(0.75, -0.12, 0.0),
                v3(0.0, 0.02, 0.0),
                v3(0.0, 0.0, 0.06),
                wood,
            );
        }
        for (x, z) in [(-9.65f32, 24.45f32), (-9.65, 24.75)] {
            m.cuboid(
                v3(x - 0.03, g, z - 0.03),
                v3(x + 0.03, g + 0.42, z + 0.03),
                IRON,
            );
        }
        m.obox(
            v3(-8.4, g + 0.03, 25.2),
            v3(0.7, 0.0, 0.2),
            v3(0.0, 0.02, 0.0),
            v3(-0.05, 0.0, 0.08),
            wood,
        );
        m.obox(
            v3(-8.6, g + 0.03, 25.45),
            v3(0.6, 0.0, 0.25),
            v3(0.0, 0.02, 0.0),
            v3(-0.06, 0.0, 0.08),
            wood,
        );
        // The barrow, by the greenhouse, half full of rain.
        wheelbarrow(m, v3(-1.2, g, -6.0), 0.6);
    });
    b.solid(v3(-10.95, 0.0, 20.55), v3(-10.05, 1.0, 21.45));
    b.solid(v3(-9.8, 0.0, 24.3), v3(-8.2, 0.45, 24.9));
    b.solid(v3(-1.9, 0.0, -6.5), v3(-0.5, 0.7, -5.5));

    // The old house's roof from outside, its chimney, caps on all of them.
    here(b, |m| {
        roof(m, (-0.02, 0.0), (16.02, 12.0), 6.08, 3.42, true);
        let brick = mtl(tex::BRICK, [0.5, 0.36, 0.3]);
        let cap = mtl(tex::WEATHERED, [0.5, 0.49, 0.47]).density(2.0);
        let pot = mtl(tex::PLASTER, [0.55, 0.33, 0.24]).density(2.0);
        m.cuboid(v3(12.1, 7.4, 8.6), v3(12.9, 10.6, 9.4), brick);
        for (x, z, top) in [
            (12.5f32, 9.0f32, 10.6f32),
            (24.0, 3.0, 9.6),
            (30.5, 9.0, 9.6),
        ] {
            m.cuboid(
                v3(x - 0.48, top - 0.18, z - 0.48),
                v3(x + 0.48, top - 0.06, z + 0.48),
                cap,
            );
            m.cuboid(
                v3(x - 0.44, top - 0.06, z - 0.44),
                v3(x + 0.44, top, z + 0.44),
                brick,
            );
            for dx in [-0.2f32, 0.2] {
                m.prism(
                    v3(x + dx, top, z),
                    v3(x + dx, top + 0.38, z),
                    0.1,
                    0.085,
                    10,
                    pot,
                );
                m.prism(
                    v3(x + dx, top + 0.38, z),
                    v3(x + dx, top + 0.44, z),
                    0.11,
                    0.11,
                    10,
                    pot,
                );
            }
        }
        // Ivy over the west end of the old house, up past the bedroom.
        let holes = [
            (3.0 - 0.55, 3.0 + 0.55, 0.9 - 0.2, 2.3),
            (7.0 - 0.55, 7.0 + 0.55, 0.9 - 0.2, 2.3),
            (3.0 - 0.55, 3.0 + 0.55, 3.9 - 0.2, 5.3),
            (9.0 - 0.55, 9.0 + 0.55, 3.9 - 0.2, 5.3),
        ];
        ivy(m, -0.08, 0.1, 11.9, 6.4, &holes, 2024);
        // The porch: stone steps down to the path, pillars at the front.
        let step = mtl(tex::WEATHERED, [0.58, 0.56, 0.52]).density(1.5);
        m.cuboid(v3(6.6, g, 14.4), v3(9.4, g + 0.1, 15.1), step);
        m.cuboid(v3(6.9, g, 15.1), v3(9.1, g + 0.05, 15.6), step);
        for x in [5.2f32, 10.8] {
            m.lathe(
                v3(x, g, 14.28),
                v3(1.0, 0.0, 0.0),
                v3(0.0, 1.0, 0.0),
                v3(0.0, 0.0, 1.0),
                &[
                    (0.0, 0.22, 0.22, 0.0),
                    (0.18, 0.22, 0.22, 0.0),
                    (0.22, 0.16, 0.16, 0.0),
                    (0.3, 0.13, 0.13, 0.0),
                    (2.4, 0.11, 0.11, 0.0),
                    (2.5, 0.15, 0.15, 0.0),
                    (2.6, 0.2, 0.2, 0.0),
                    (2.75, 0.2, 0.2, 0.0),
                ],
                12,
                &|_, _| 0.0,
                mtl(tex::WEATHERED, [0.7, 0.68, 0.64]).density(1.2),
            );
        }
        // The perimeter wall: stones along its top, some fallen; cracks
        // down its faces; creepers coming over from the field side.
        let (gx0, gz0, gx1, gz1) = GROUNDS;
        let mut rng = Rng::new(808);
        let mut lay = |m: &mut Mesh, a: V3, d: V3, len: f32, rng: &mut Rng| {
            let n = (len / 0.9) as usize;
            for k in 0..n {
                let t = (k as f32 + 0.5) * len / n as f32;
                let p = a.add(d.scale(t));
                if (16.4..21.6).contains(&p.x) && (p.z - gz1).abs() < 0.5 {
                    continue;
                }
                if rng.f() < 0.05 {
                    // Fallen into the grass below.
                    let q = v3(p.x - d.z * 0.6, g + 0.08, p.z + d.x * 0.6);
                    m.obox(
                        q,
                        d.scale(0.4),
                        v3(0.05, 0.08, 0.0),
                        v3(-d.z * 0.22, 0.0, d.x * 0.22),
                        STONE,
                    );
                    continue;
                }
                let tip = rng.s() * 0.02;
                m.obox(
                    p.add(v3(0.0, 3.41, 0.0)),
                    d.scale(len / n as f32 * 0.5 - 0.02),
                    v3(0.0, 0.09, tip),
                    v3(-d.z * 0.24, 0.0, d.x * 0.24),
                    STONE,
                );
            }
        };
        lay(m, v3(gx0, 0.0, gz0), v3(1.0, 0.0, 0.0), gx1 - gx0, &mut rng);
        lay(m, v3(gx0, 0.0, gz1), v3(1.0, 0.0, 0.0), gx1 - gx0, &mut rng);
        lay(m, v3(gx0, 0.0, gz0), v3(0.0, 0.0, 1.0), gz1 - gz0, &mut rng);
        lay(m, v3(gx1, 0.0, gz0), v3(0.0, 0.0, 1.0), gz1 - gz0, &mut rng);
        let crack = mtl(tex::FLAT, [0.03, 0.03, 0.03]);
        let creeper = mtl(tex::LEAF, [0.28, 0.33, 0.22]).density(6.0);
        for _ in 0..60 {
            // Which wall, where along it, which face.
            let (p, along, out) = match rng.below(4) {
                0 => (
                    v3(gx0 + rng.f() * (gx1 - gx0), 0.0, gz0 + 0.16),
                    v3(1.0, 0.0, 0.0),
                    v3(0.0, 0.0, 1.0),
                ),
                1 => (
                    v3(gx0 + rng.f() * (gx1 - gx0), 0.0, gz1 - 0.16),
                    v3(1.0, 0.0, 0.0),
                    v3(0.0, 0.0, -1.0),
                ),
                2 => (
                    v3(gx0 + 0.16, 0.0, gz0 + rng.f() * (gz1 - gz0)),
                    v3(0.0, 0.0, 1.0),
                    v3(1.0, 0.0, 0.0),
                ),
                _ => (
                    v3(gx1 - 0.16, 0.0, gz0 + rng.f() * (gz1 - gz0)),
                    v3(0.0, 0.0, 1.0),
                    v3(-1.0, 0.0, 0.0),
                ),
            };
            if (16.0..22.0).contains(&p.x) && p.z > gz1 - 1.0
                || (17.0..19.5).contains(&p.z) && p.x > gx1 - 1.0
            {
                continue;
            }
            if rng.f() < 0.5 {
                // A crack, zigzagging down from the coping.
                let mut q = p.add(v3(0.0, 3.2, 0.0)).add(out.scale(0.012));
                let steps = 4 + rng.below(5);
                for _ in 0..steps {
                    let r =
                        q.add(along.scale(rng.s() * 0.25))
                            .add(v3(0.0, -0.18 - rng.f() * 0.2, 0.0));
                    let w = along.scale(0.012);
                    m.quad(
                        [q.sub(w), q.add(w), r.add(w), r.sub(w)],
                        [(0.0, 0.0); 4],
                        &crack,
                    );
                    q = r;
                }
            } else {
                // A creeper, from the top over the inside face.
                let mut q = p.add(v3(0.0, 3.32, 0.0)).add(out.scale(0.02));
                let len = 1.0 + rng.f() * 2.0;
                let mut y = 0.0;
                while y < len {
                    let r = q.add(along.scale(rng.s() * 0.12)).add(v3(0.0, -0.2, 0.0));
                    m.tube(q, r, 0.008, 0.007, 3, v3(1.0, 0.0, 0.0), BARK);
                    for _ in 0..3 {
                        let c = r
                            .add(along.scale(rng.s() * 0.12))
                            .add(v3(0.0, rng.s() * 0.08, 0.0))
                            .add(out.scale(0.015));
                        let s = 0.05 + rng.f() * 0.04;
                        m.quad(
                            [
                                c.add(v3(0.0, s, 0.0)),
                                c.add(along.scale(s)),
                                c.add(v3(0.0, -s, 0.0)),
                                c.add(along.scale(-s)),
                            ],
                            [(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)],
                            &creeper,
                        );
                    }
                    q = r;
                    y += 0.2;
                }
            }
        }
        // The sky: a dome round everything, drawn by the sky shader.
        let skym = mtl(tex::FLAT, [1.0, 1.0, 1.0]).glow(-1.0);
        let (cx, cz, r) = (10.0f32, 9.0f32, 95.0f32);
        let seg = 16;
        let rings = 6;
        let pt = |i: usize, j: usize| {
            let a = i as f32 / seg as f32 * PI * 2.0;
            let e = -0.25 + (j as f32 / rings as f32) * (FRAC_PI_2 + 0.25);
            v3(
                cx + a.cos() * e.cos() * r,
                e.sin() * r,
                cz + a.sin() * e.cos() * r,
            )
        };
        for j in 0..rings {
            for i in 0..seg {
                let (p0, p1, p2, p3) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
                m.quad(
                    [p0, p1, p2, p3],
                    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
                    &skym,
                );
            }
        }
        // Lanterns on the gate posts, their glass lit.
        for px in [16.75f32, 21.25] {
            let base = v3(px, 4.5, 30.0);
            m.prism(base, base.add(v3(0.0, 0.06, 0.0)), 0.12, 0.12, 6, IRON);
            m.prism(
                base.add(v3(0.0, 0.06, 0.0)),
                base.add(v3(0.0, 0.36, 0.0)),
                0.1,
                0.11,
                6,
                mtl(tex::FLAT, [1.0, 0.72, 0.4]).glow(3.0),
            );
            m.prism(
                base.add(v3(0.0, 0.36, 0.0)),
                base.add(v3(0.0, 0.5, 0.0)),
                0.14,
                0.02,
                6,
                IRON,
            );
            m.prism(base.add(v3(0.0, -0.05, 0.0)), base, 0.03, 0.03, 6, IRON);
        }
    });
}
