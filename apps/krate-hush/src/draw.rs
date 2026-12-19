// What is built again every frame: everything that moves or changes. Doors,
// the things lying about, the locks on the front door, the hatch, the
// Keeper, the other people in the house, what is in your hand.
use crate::game::*;
use crate::house::*;
use crate::math::*;
use crate::mesh::*;
use crate::tex;
use core::f32::consts::{FRAC_PI_2, PI};
use krate::prelude::*;

const W: [f32; 3] = [1.0, 1.0, 1.0];
const DARK_WOOD: Mtl = mtl(tex::WOOD, [0.55, 0.5, 0.45]).density(2.0);
const METAL: Mtl = mtl(tex::METAL, W).density(3.0);
const BRASS: Mtl = mtl(tex::METAL, [1.0, 0.8, 0.35]).density(3.0);
const BLACK: Mtl = mtl(tex::FLAT, [0.03, 0.03, 0.03]);

/// Local-space builder: a box between two joints, for limbs.
fn limb(m: &mut Mesh, a: V3, b: V3, w: f32, d: f32, side: V3, mt: Mtl) {
    let dir = b.sub(a);
    let len = dir.len().max(0.001);
    let dn = dir.scale(1.0 / len);
    let s = side.sub(dn.scale(side.dot(dn))).norm();
    let t = dn.cross(s).norm();
    m.obox(
        a.add(b).scale(0.5),
        s.scale(w),
        dn.scale(len * 0.5),
        t.scale(d),
        mt,
    );
}

pub fn item_model(m: &mut Mesh, kind: u8) {
    match kind {
        PADLOCK_KEY | CELLAR_KEY => {
            let (mt, s) = if kind == PADLOCK_KEY {
                (BRASS, 1.0)
            } else {
                (mtl(tex::RUST, [0.8, 0.7, 0.6]).density(4.0), 1.6)
            };
            m.prism(
                v3(0.0, 0.0, 0.0),
                v3(0.0, 0.01 * s, 0.0),
                0.03 * s,
                0.03 * s,
                8,
                mt,
            );
            m.cuboid(
                v3(-0.006 * s, 0.0, 0.025 * s),
                v3(0.006 * s, 0.01 * s, 0.11 * s),
                mt,
            );
            m.cuboid(
                v3(0.0, 0.0, 0.08 * s),
                v3(0.022 * s, 0.01 * s, 0.09 * s),
                mt,
            );
            m.cuboid(v3(0.0, 0.0, 0.1 * s), v3(0.018 * s, 0.01 * s, 0.11 * s), mt);
        }
        CUTTERS => {
            let red = mtl(tex::FLAT, [0.6, 0.08, 0.05]);
            m.cuboid(v3(-0.04, 0.0, -0.25), v3(-0.015, 0.025, 0.1), red);
            m.cuboid(v3(0.015, 0.0, -0.25), v3(0.04, 0.025, 0.1), red);
            m.cuboid(v3(-0.03, 0.0, 0.1), v3(0.03, 0.03, 0.22), METAL);
        }
        HAMMER => {
            m.cuboid(
                v3(-0.015, 0.0, -0.15),
                v3(0.015, 0.03, 0.14),
                mtl(tex::WOOD, [0.9, 0.75, 0.55]).density(4.0),
            );
            m.cuboid(v3(-0.07, 0.0, 0.12), v3(0.07, 0.04, 0.17), METAL);
        }
        FUSE => {
            m.prism(
                v3(-0.05, 0.02, 0.0),
                v3(0.05, 0.02, 0.0),
                0.018,
                0.018,
                8,
                mtl(tex::GLASS, [0.9, 0.9, 0.9]).glow(0.2),
            );
            m.prism(
                v3(-0.065, 0.02, 0.0),
                v3(-0.05, 0.02, 0.0),
                0.02,
                0.02,
                8,
                BRASS,
            );
            m.prism(
                v3(0.05, 0.02, 0.0),
                v3(0.065, 0.02, 0.0),
                0.02,
                0.02,
                8,
                BRASS,
            );
        }
        HOOK => {
            m.prism(
                v3(0.0, 0.02, -0.8),
                v3(0.0, 0.02, 0.75),
                0.015,
                0.015,
                5,
                mtl(tex::WOOD, W).density(2.0),
            );
            m.prism(
                v3(0.0, 0.02, 0.75),
                v3(0.0, 0.1, 0.85),
                0.01,
                0.01,
                4,
                METAL,
            );
            m.prism(
                v3(0.0, 0.1, 0.85),
                v3(0.0, 0.06, 0.92),
                0.01,
                0.01,
                4,
                METAL,
            );
        }
        CAR_KEY => {
            m.cuboid(v3(-0.02, 0.0, -0.03), v3(0.02, 0.015, 0.02), BLACK);
            m.cuboid(v3(-0.007, 0.002, 0.02), v3(0.007, 0.012, 0.08), METAL);
        }
        FUEL => {
            let red = mtl(tex::METAL, [0.8, 0.15, 0.1]).density(2.0);
            m.cuboid(v3(-0.1, 0.0, -0.14), v3(0.1, 0.32, 0.14), red);
            m.cuboid(v3(-0.02, 0.32, -0.1), v3(0.02, 0.38, 0.06), red);
            m.prism(
                v3(0.0, 0.32, 0.1),
                v3(0.0, 0.38, 0.13),
                0.02,
                0.02,
                6,
                BLACK,
            );
        }
        BOTTLE => {
            let glass = mtl(tex::GLASS, [0.4, 0.8, 0.45]).glow(0.08);
            m.prism(
                v3(0.0, 0.0, 0.0),
                v3(0.0, 0.18, 0.0),
                0.035,
                0.035,
                8,
                glass,
            );
            m.prism(
                v3(0.0, 0.18, 0.0),
                v3(0.0, 0.26, 0.0),
                0.035,
                0.012,
                8,
                glass,
            );
        }
        BATTERY => {
            m.prism(
                v3(0.0, 0.0, 0.0),
                v3(0.0, 0.07, 0.0),
                0.016,
                0.016,
                8,
                mtl(tex::FLAT, [0.1, 0.1, 0.12]),
            );
            m.prism(
                v3(0.0, 0.07, 0.0),
                v3(0.0, 0.085, 0.0),
                0.016,
                0.016,
                8,
                mtl(tex::FLAT, [0.75, 0.45, 0.15]).glow(0.15),
            );
        }
        CROWBAR => {
            let r = mtl(tex::METAL, [0.55, 0.15, 0.1]).density(3.0);
            m.cuboid(v3(-0.012, 0.0, -0.4), v3(0.012, 0.024, 0.32), r);
            m.cuboid(v3(-0.012, 0.0, 0.32), v3(0.012, 0.09, 0.35), r);
        }
        _ => {}
    }
}

/// Where a door's slab is, as a centre and three half-axes.
fn door_box(d: &DoorDef, open: f32) -> (V3, V3, V3, V3) {
    let ang = open * 1.65 * d.swing;
    let (s, c) = ang.sin_cos();
    let along = v3(
        d.along.x * c + d.along.z * s,
        0.0,
        -d.along.x * s + d.along.z * c,
    );
    let thick = v3(along.z, 0.0, -along.x);
    let w = d.w - 0.04;
    let centre = d
        .hinge
        .add(along.scale(w * 0.5 + 0.02))
        .add(v3(0.0, d.h * 0.5, 0.0));
    (
        centre,
        along.scale(w * 0.5),
        v3(0.0, d.h * 0.5 - 0.01, 0.0),
        thick.scale(0.025),
    )
}

pub struct Looks {
    /// Each lamp's brightness now, 0..1.
    pub lamps: alloc::vec::Vec<f32>,
    pub time: f32,
}

pub fn world(m: &mut Mesh, house: &House, g: &Game, looks: &Looks) {
    let t = looks.time;
    let room_of = |p: V3| house.room_at(p.add(v3(0.0, 0.3, 0.0)));
    // Doors.
    for (i, d) in house.doors.iter().enumerate() {
        if d.centre.y < -50.0 {
            continue;
        }
        let room = d.rooms.0.max(d.rooms.1);
        if i == D_GARAGE as usize {
            let lift = g.garage_lift * 2.5;
            let mt = mtl(tex::METAL, [0.5, 0.52, 0.5]).density(1.0).room(GARAGE);
            for k in 0..5 {
                let y = k as f32 * 0.52 + lift;
                m.cuboid(v3(17.02, y + 0.01, 5.96), v3(20.98, y + 0.51, 6.02), mt);
            }
            continue;
        }
        let open = g.door_open.get(i).copied().unwrap_or(0.0);
        let (c, ax, ay, az) = door_box(d, open);
        let front = i == D_FRONT as usize;
        let mt = if front {
            mtl(tex::PANEL, [0.45, 0.35, 0.3]).density(1.5)
        } else {
            mtl(tex::PANEL, [0.6, 0.5, 0.45]).density(1.5)
        };
        m.obox(
            c,
            ax,
            ay,
            if front { az.scale(2.0) } else { az },
            mt.room(room),
        );
        // Four raised panels on each face, the way an old door is made.
        let deep = if front { az.scale(2.0) } else { az };
        for (px, py, hy) in [
            (-0.5f32, 0.5f32, 0.36f32),
            (0.5, 0.5, 0.36),
            (-0.5, -0.45, 0.42),
            (0.5, -0.45, 0.42),
        ] {
            let pc = c.add(ax.scale(px * 0.92)).add(ay.scale(py));
            m.obox(
                pc,
                ax.scale(0.36),
                ay.scale(hy),
                deep.scale(1.35),
                mt.tint([0.5, 0.42, 0.37]).room(room),
            );
        }
        // The handle.
        let knob = c.add(ax.scale(0.82)).add(v3(0.0, -ay.y + 1.0, 0.0));
        let n = az.norm();
        for sgn in [1.0f32, -1.0] {
            m.obox(
                knob.add(n.scale(0.06 * sgn)),
                v3(0.02, 0.0, 0.0),
                v3(0.0, 0.02, 0.0),
                n.scale(0.025),
                BRASS.room(room),
            );
        }
        if i == D_CUPBOARD as usize && !g.has(F_BOARDS) {
            let plank = mtl(tex::BOARDS, [0.7, 0.6, 0.5]).density(2.0).room(STAIRS);
            for (k, y) in [0.35f32, 0.75, 1.15].iter().enumerate() {
                let tilt = if k == 1 { 0.15 } else { -0.08 };
                m.obox(
                    v3(d.hinge.x - 0.1, *y, d.hinge.z + d.w * 0.5),
                    v3(0.02, 0.0, 0.0),
                    v3(0.0, 0.09, 0.0),
                    v3(0.0, tilt, d.w * 0.6),
                    plank,
                );
            }
        }
        if i == D_BASEMENT as usize && !g.has(F_CELLAR) {
            m.cuboid(
                v3(7.55, 0.95, 0.7),
                v3(7.6, 1.15, 0.78),
                mtl(tex::RUST, W).density(4.0).room(STAIRS),
            );
        }
        if front {
            let fz = d.centre.z - 0.08;
            let x = d.centre.x;
            let r = HALL;
            if !g.has(F_PADLOCK) {
                m.cuboid(
                    v3(x + 0.38, 0.95, fz - 0.03),
                    v3(x + 0.52, 1.1, fz),
                    BRASS.room(r),
                );
                m.prism(
                    v3(x + 0.41, 1.1, fz - 0.015),
                    v3(x + 0.41, 1.17, fz - 0.015),
                    0.012,
                    0.012,
                    4,
                    METAL.room(r),
                );
                m.prism(
                    v3(x + 0.49, 1.1, fz - 0.015),
                    v3(x + 0.49, 1.17, fz - 0.015),
                    0.012,
                    0.012,
                    4,
                    METAL.room(r),
                );
            }
            if !g.has(F_CHAIN) {
                for k in 0..9 {
                    let a = k as f32 / 8.0;
                    let px = x - 0.1 + a * 0.85;
                    let py = 1.5 - (a * PI).sin() * 0.12;
                    m.cuboid(
                        v3(px - 0.04, py - 0.015, fz - 0.03),
                        v3(px + 0.04, py + 0.015, fz - 0.01),
                        METAL.room(r),
                    );
                }
            }
            if !g.has(F_PLANK) {
                m.obox(
                    v3(x, 1.25, fz - 0.05),
                    v3(0.8, 0.05, 0.0),
                    v3(0.0, 0.1, 0.0),
                    v3(0.0, 0.0, 0.025),
                    mtl(tex::BOARDS, [0.7, 0.62, 0.5]).density(2.0).room(r),
                );
            }
        }
    }
    // The keypad's light.
    let kp = house.fix.keypad;
    let led = if g.has(F_KEYPAD) {
        [0.1, 1.0, 0.2]
    } else if g.has(F_POWER) {
        [1.0, 0.1, 0.05]
    } else {
        [0.08, 0.02, 0.02]
    };
    let glow = if g.has(F_POWER) { 1.5 } else { 0.0 };
    m.cuboid(
        v3(kp.x - 0.03, kp.y + 0.12, kp.z - 0.035),
        v3(kp.x + 0.03, kp.y + 0.16, kp.z - 0.02),
        mtl(tex::FLAT, led).glow(glow).room(HALL),
    );
    for row in 0..4 {
        for col in 0..3 {
            let (x, y) = (
                kp.x - 0.08 + col as f32 * 0.08,
                kp.y + 0.03 - row as f32 * 0.06,
            );
            m.cuboid(
                v3(x - 0.025, y - 0.02, kp.z - 0.03),
                v3(x + 0.025, y + 0.02, kp.z - 0.02),
                mtl(tex::FLAT, [0.25, 0.25, 0.25])
                    .glow(if g.has(F_POWER) { 0.15 } else { 0.0 })
                    .room(HALL),
            );
        }
    }
    // The fuse box: a fuse in it once fitted, and its lamp.
    let fb = house.fix.fuse_box;
    let fl = if g.has(F_POWER) {
        [0.2, 1.0, 0.2]
    } else {
        [0.6, 0.05, 0.02]
    };
    m.cuboid(
        v3(fb.x + 0.2, fb.y + 0.2, fb.z + 0.12),
        v3(fb.x + 0.25, fb.y + 0.25, fb.z + 0.15),
        mtl(tex::FLAT, fl).glow(1.2).room(BOILER),
    );
    if g.has(F_POWER) {
        let mut f = Mesh::new();
        item_model(&mut f, FUSE);
        m.place(&f, fb.add(v3(0.0, 0.0, 0.14)), 0.0);
    }
    // The safe's door.
    let sf = house.fix.safe;
    let open: f32 = if g.has(F_SAFE) { 1.4 } else { 0.0 };
    let hinge = v3(sf.x - 0.32, sf.y, sf.z + 0.3);
    let along = v3(0.0, 0.0, -0.6);
    let (s, c) = (-open).sin_cos();
    let a2 = v3(along.x * c + along.z * s, 0.0, -along.x * s + along.z * c);
    let n2 = v3(a2.z, 0.0, -a2.x).norm();
    m.obox(
        hinge.add(a2.scale(0.5)).add(v3(0.0, 0.33, 0.0)),
        a2.scale(0.5),
        v3(0.0, 0.3, 0.0),
        n2.scale(0.03),
        mtl(tex::METAL, [0.35, 0.37, 0.35])
            .density(1.0)
            .room(MASTER),
    );
    // The attic hatch, and its ladder when down.
    let (hx0, hz0, hx1, hz1) = house.fix.hatch;
    let ho = g.hatch_open;
    let ang = ho * 1.75;
    let len = hz1 - hz0;
    let (sa, ca) = ang.sin_cos();
    let mid = v3(
        (hx0 + hx1) * 0.5,
        5.9 - sa * len * 0.5,
        hz0 + ca * len * 0.5,
    );
    m.obox(
        mid,
        v3((hx1 - hx0) * 0.5, 0.0, 0.0),
        v3(0.0, ca * 0.04, -sa * 0.04).add(v3(0.0, 0.0, 0.0)),
        v3(0.0, -sa * len * 0.5, ca * len * 0.5),
        mtl(tex::BOARDS, [0.6, 0.55, 0.5])
            .density(2.0)
            .room(CORRIDOR),
    );
    if ho < 0.3 {
        m.prism(
            v3(7.7, 5.88, 7.4),
            v3(7.7, 5.75, 7.4),
            0.01,
            0.01,
            4,
            BLACK.room(CORRIDOR),
        );
        m.prism(
            v3(7.7, 5.75, 7.4),
            v3(7.7, 5.7, 7.4),
            0.03,
            0.03,
            6,
            BRASS.room(CORRIDOR),
        );
    }
    if ho > 0.6 {
        let wood = mtl(tex::WOOD, [0.7, 0.6, 0.45]).density(2.0).room(CORRIDOR);
        for x in [7.15f32, 8.25] {
            m.prism(v3(x, 3.0, 5.45), v3(x, 6.0, 8.4), 0.03, 0.03, 4, wood);
        }
        for k in 0..10 {
            let a = (k as f32 + 0.5) / 10.0;
            m.prism(
                v3(7.15, 3.0 + a * 3.0, 5.45 + a * 2.95),
                v3(8.25, 3.0 + a * 3.0, 5.45 + a * 2.95),
                0.02,
                0.02,
                4,
                wood,
            );
        }
    }
    // Things lying about.
    for it in &g.items {
        if it.holder != 0 || it.gone {
            continue;
        }
        let mut f = Mesh::new();
        item_model(&mut f, it.kind);
        let start = m.verts();
        let spin = (it.pos.x * 7.3 + it.pos.z * 3.1).sin() * PI;
        let yaw = if it.flying { t * 9.0 } else { spin };
        m.place(&f, it.pos, yaw);
        m.set_room(start, room_of(it.pos));
    }
    // Notes, on the surfaces they were left on.
    for (i, s) in house.notes.iter().enumerate() {
        let id = g.notes.get(i).copied().unwrap_or(0);
        let layer = if id == 2 { tex::DRAWING } else { tex::PAPER };
        let yaw = (i as f32 * 1.7).sin() * 0.6;
        let mut f = Mesh::new();
        f.cuboid(
            v3(-0.1, 0.0, -0.14),
            v3(0.1, 0.004, 0.14),
            mtl(layer, [0.95, 0.92, 0.85]).density(5.0).glow(0.03),
        );
        let start = m.verts();
        m.place(&f, s.pos, yaw);
        m.set_room(start, s.room);
    }
    // Vases, or what is left of them.
    for (i, (p, broken)) in g.vases.iter().enumerate() {
        let room = room_of(*p);
        let ceramic = mtl(tex::FLAT, [0.55, 0.6, 0.75]).room(room);
        if !broken {
            m.prism(*p, p.add(v3(0.0, 0.12, 0.0)), 0.05, 0.08, 8, ceramic);
            m.prism(
                p.add(v3(0.0, 0.12, 0.0)),
                p.add(v3(0.0, 0.24, 0.0)),
                0.08,
                0.035,
                8,
                ceramic,
            );
        } else {
            let floor = house
                .floor_at(p.x, p.z, p.y - 0.3, false)
                .unwrap_or(p.y - 0.8);
            for k in 0..6 {
                let a = k as f32 * 1.1 + i as f32;
                let q = v3(p.x + a.cos() * 0.25, floor, p.z + a.sin() * 0.25);
                m.cuboid(q, q.add(v3(0.05, 0.01, 0.04)), ceramic);
            }
        }
    }
    // The doll, which faces whoever it likes.
    {
        let d = g.haunt.doll_pos;
        let mut f = Mesh::new();
        let dress = mtl(tex::FABRIC, [0.6, 0.35, 0.4]).density(4.0);
        let skin = mtl(tex::FLAT, [0.8, 0.75, 0.7]);
        f.prism(v3(0.0, 0.0, 0.0), v3(0.0, 0.2, 0.0), 0.09, 0.05, 6, dress);
        f.cuboid(v3(-0.05, 0.2, -0.05), v3(0.05, 0.3, 0.05), skin);
        f.cuboid(v3(-0.035, 0.24, -0.052), v3(-0.015, 0.26, -0.05), BLACK);
        f.cuboid(v3(0.015, 0.24, -0.052), v3(0.035, 0.26, -0.05), BLACK);
        f.cuboid(
            v3(-0.06, 0.26, -0.055),
            v3(0.06, 0.33, 0.06),
            mtl(tex::FLAT, [0.2, 0.12, 0.08]),
        );
        let start = m.verts();
        m.place(&f, d, g.haunt.doll_yaw);
        m.set_room(start, NURSERY);
    }
    // The rocking chair in the spare room.
    {
        let rc = house.fix.rocking;
        let rock = g.haunt.rock * (g.haunt.rock_t * 2.4).sin() * 0.22;
        let mut f = Mesh::new();
        let w = DARK_WOOD;
        let (s, c) = rock.sin_cos();
        let tilt = |p: V3| v3(p.x, p.y * c - p.z * s, p.y * s + p.z * c);
        let pieces: [(V3, V3); 5] = [
            (v3(-0.25, 0.4, -0.25), v3(0.25, 0.45, 0.2)),
            (v3(-0.25, 0.45, 0.18), v3(0.25, 1.1, 0.22)),
            (v3(-0.27, 0.0, -0.3), v3(-0.23, 0.08, 0.35)),
            (v3(0.23, 0.0, -0.3), v3(0.27, 0.08, 0.35)),
            (v3(-0.27, 0.08, -0.2), v3(0.27, 0.4, 0.15)),
        ];
        for (k, (a, b)) in pieces.iter().enumerate() {
            if k == 4 {
                for x in [-0.24f32, 0.24] {
                    for z in [-0.18f32, 0.12] {
                        let ctr = tilt(v3(x, 0.24, z));
                        f.obox(
                            ctr,
                            v3(0.02, 0.0, 0.0),
                            tilt(v3(0.0, 0.16, 0.0)),
                            tilt(v3(0.0, 0.0, 0.02)),
                            w,
                        );
                    }
                }
                continue;
            }
            let ctr = tilt(a.add(*b).scale(0.5));
            let h = b.sub(*a).scale(0.5);
            f.obox(
                ctr,
                v3(h.x, 0.0, 0.0),
                tilt(v3(0.0, h.y, 0.0)),
                tilt(v3(0.0, 0.0, h.z)),
                w,
            );
        }
        let start = m.verts();
        m.place(&f, rc, PI * 0.8);
        m.set_room(start, BEDROOM);
    }
    // The clock's pendulum.
    {
        let ck = house.fix.clock;
        let sw = (t * PI).sin() * 0.25;
        let top = ck.add(v3(0.215, 1.4, 0.0));
        let bob = top.add(v3(0.0, -0.9 * sw.cos(), 0.9 * sw.sin()));
        limb(
            m,
            top,
            bob,
            0.005,
            0.005,
            v3(1.0, 0.0, 0.0),
            BRASS.room(HALL),
        );
        m.prism(
            bob.add(v3(-0.01, 0.0, 0.0)),
            bob.add(v3(0.01, 0.0, 0.0)),
            0.06,
            0.06,
            8,
            BRASS.room(HALL),
        );
    }
    // The sheet in the attic, over something the shape of a person.
    {
        let sp = g.haunt.sheet_pos;
        let cloth = mtl(tex::FABRIC, [0.75, 0.73, 0.68])
            .density(2.0)
            .room(ATTIC);
        m.prism(sp, sp.add(v3(0.0, 1.35, 0.0)), 0.42, 0.2, 7, cloth);
        m.prism(
            sp.add(v3(0.0, 1.35, 0.0)),
            sp.add(v3(0.0, 1.7, 0.0)),
            0.2,
            0.05,
            7,
            cloth,
        );
    }
    // The television, when it has turned itself on.
    if g.has(F_TV) {
        let tv = house.fix.tv;
        let fl = 0.6 + 0.4 * ((t * 37.0).sin() * (t * 11.0).cos()).abs();
        m.cuboid(
            v3(tv.x - 0.005, tv.y - 0.12, tv.z - 0.2),
            v3(tv.x, tv.y + 0.18, tv.z + 0.22),
            mtl(tex::CONCRETE, [0.8, 0.85, 0.9])
                .density(9.0)
                .glow(fl * 2.0)
                .room(LIVING),
        );
    }
    // Lamps, as bright as they are now.
    for (i, l) in house.lamps.iter().enumerate() {
        if matches!(l.kind, LampKind::Moon | LampKind::Fire) {
            continue;
        }
        let b = looks.lamps.get(i).copied().unwrap_or(0.0);
        let bulb = mtl(tex::FLAT, [1.0, 0.85, 0.6])
            .glow(0.2 + b * 2.5)
            .room(l.room);
        m.prism(
            l.pos.add(v3(0.0, -0.04, 0.0)),
            l.pos.add(v3(0.0, 0.05, 0.0)),
            0.035,
            0.03,
            6,
            bulb,
        );
        if matches!(
            l.kind,
            LampKind::Steady
                | LampKind::Flicker
                | LampKind::Dying
                | LampKind::Power
                | LampKind::Porch
        ) && l.room != BEDROOM
            && l.room != STUDY
            && l.room != NURSERY
        {
            let ceiling = LEVEL_Y[crate::house::level_of(l.pos.y)] + WALL_H;
            m.prism(
                l.pos.add(v3(0.0, 0.05, 0.0)),
                v3(l.pos.x, ceiling, l.pos.z),
                0.006,
                0.006,
                4,
                BLACK.room(l.room),
            );
            m.prism(
                l.pos.add(v3(0.0, -0.02, 0.0)),
                l.pos.add(v3(0.0, 0.1, 0.0)),
                0.16,
                0.05,
                8,
                mtl(tex::METAL, [0.3, 0.3, 0.25]).density(3.0).room(l.room),
            );
        }
    }
    // The car's lights once the key is in.
    if g.has(F_IGNITION) {
        let c = house.fix.car;
        for x in [-0.58f32, 0.58] {
            m.cuboid(
                v3(c.x + x - 0.12, 0.55, c.z + 2.0),
                v3(c.x + x + 0.12, 0.7, c.z + 2.04),
                mtl(tex::FLAT, [1.0, 0.95, 0.8]).glow(3.0).room(GARAGE),
            );
        }
    }
}

/// How the Keeper stands this frame.
#[derive(Clone, Copy)]
pub struct Pose {
    pub stride: f32,
    /// 0 walking, 1 arms out and lurching after someone.
    pub reach: f32,
    pub kneel: f32,
    /// His head turned from his body, radians.
    pub head: f32,
    /// Standing dead still, listening.
    pub still: bool,
    pub t: f32,
    /// How dark to draw him: 1 himself, lower a shape half seen.
    pub shade: f32,
}

/// The Keeper: far too tall and starved thin, ribs and collarbones under
/// tight wet skin, rags of a shirt, arms that hang past his knees, a head
/// that tilts further than a neck should let it. He drags his right leg.
pub fn keeper(m: &mut Mesh, pos: V3, yaw: f32, pose: Pose, room: u8) {
    let fwd = look_dir(yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    let (stride, reach, kneel, t) = (pose.stride, pose.reach, pose.kneel, pose.t);
    let k = pose.shade;
    let at = |x: f32, y: f32, z: f32| {
        let sink = if y > 0.6 {
            (y - 0.6) * 0.86 * kneel + 0.55 * kneel
        } else {
            y * 0.2 * kneel
        };
        let lean = if y > 0.6 {
            (y - 0.6) * 0.5 * kneel
        } else {
            0.0
        };
        pos.add(right.scale(x))
            .add(up.scale(y - sink))
            .add(fwd.scale(z + lean))
    };
    let cloth = mtl(tex::FABRIC, [0.09 * k, 0.085 * k, 0.08 * k])
        .density(3.0)
        .room(room);
    // Body skin: grey, blotched and creased (matte, unlike the wet face).
    let skin = mtl(tex::COAT, [0.42 * k, 0.39 * k, 0.33 * k])
        .density(2.5)
        .room(room);
    let shoe = mtl(tex::FLAT, [0.03 * k, 0.025 * k, 0.02 * k]).room(room);
    // A limp: the left leg steps, the right one drags behind.
    let swing = stride.sin();
    let lift = stride.cos().max(0.0);
    let hunch = 0.16 + reach * 0.3;
    let roll = swing * 0.04;
    for (side, ph) in [(-1.0f32, 1.0f32), (1.0, -1.0)] {
        let drag = side > 0.0;
        let hip = at(side * 0.1, 1.08 + if drag { -roll } else { roll }, 0.0);
        let step = swing * ph * if drag { 0.55 } else { 1.0 };
        let raise = if drag {
            0.015
        } else {
            lift * 0.12 + reach * lift * 0.1
        };
        let foot = at(
            side * 0.11,
            0.07 + if step > 0.0 { raise } else { 0.0 },
            step * (0.36 + reach * 0.15),
        );
        let knee = hip
            .lerp(foot, 0.5)
            .add(fwd.scale(0.07 + step.max(0.0) * 0.1 + reach * 0.08));
        m.tube(hip, knee, 0.065, 0.05, 10, right, cloth);
        m.tube(knee, foot, 0.048, 0.036, 10, right, cloth);
        let toe = foot
            .add(fwd.scale(0.22))
            .sub(up.scale(0.045))
            .add(right.scale(if drag { side * 0.06 } else { 0.0 }));
        m.tube(
            foot.sub(fwd.scale(0.06)).sub(up.scale(0.03)),
            toe,
            0.045,
            0.03,
            8,
            up,
            shoe,
        );
    }
    // A body with nothing on it but skin pulled tight over bone: a narrow
    // waist, a chest of ribs, collarbones standing out, a stoop.
    let sway = swing * 0.05;
    let torso = [
        (1.0, 0.12, 0.085, 0.0),
        (1.12, 0.1, 0.075, 0.01),
        (1.24, 0.075, 0.06, hunch * 0.18),
        (1.36, 0.085, 0.065, hunch * 0.3),
        (1.5, 0.13, 0.085, hunch * 0.45),
        (1.66, 0.155, 0.1, hunch * 0.62),
        (1.8, 0.16, 0.1, hunch * 0.78),
        (1.9, 0.15, 0.085, hunch * 0.88),
        (1.96, 0.1, 0.06, hunch * 0.93),
        (2.0, 0.05, 0.045, hunch * 0.95),
    ];
    let ring_k = |r: &(f32, f32, f32, f32)| {
        let p = at(0.0, r.0, r.3);
        (p.y - pos.y, r.1, r.2, p.sub(pos).dot(fwd))
    };
    let torso_k: alloc::vec::Vec<(f32, f32, f32, f32)> = torso.iter().map(ring_k).collect();
    // The belly falls in under the ribs; the spine shows down the back.
    let hollow = |ri: usize, a: f32| -> f32 {
        let front = a.sin().max(0.0);
        let back = (-a.sin()).max(0.0);
        let belly = if (2..=3).contains(&ri) {
            -0.18 * front
        } else {
            0.0
        };
        belly - 0.12 * back.powf(8.0)
    };
    m.lathe(pos, right, up, fwd, &torso_k, 20, &hollow, skin);
    // Ribs: thin bars wrapping the chest, just proud of the skin.
    let rib = mtl(tex::COAT, [0.55 * k, 0.51 * k, 0.43 * k])
        .density(4.0)
        .room(room);
    for r in 0..7 {
        let h = 1.48 + r as f32 * 0.055;
        let f = (h - 1.36) / (1.9 - 1.36);
        let (rx, rz) = (
            0.1 + 0.06 * (f * 3.0).min(1.0),
            0.075 + 0.025 * (f * 3.0).min(1.0),
        );
        let off = hunch * (0.42 + f * 0.48);
        for side in [-1.0f32, 1.0] {
            let mut prev: Option<V3> = None;
            for i in 0..7 {
                // From the side of the back round to just short of the breastbone,
                // sloping down toward the front as real ribs do.
                let a = -0.5 + i as f32 / 6.0 * 1.85;
                let y = h - (a + 0.5) * 0.03;
                let c = at(0.0, y, off);
                let p = c
                    .add(right.scale(side * a.cos() * rx * 1.04))
                    .add(fwd.scale(a.sin() * rz * 1.06));
                if let Some(q) = prev {
                    m.tube(q, p, 0.009, 0.009, 5, up, rib);
                }
                prev = Some(p);
            }
        }
    }
    // Collarbones and the notch between them.
    let sh_y = 1.93;
    let notch = at(0.0, 1.95, hunch * 0.93 + 0.06);
    for side in [-1.0f32, 1.0] {
        let tip = at(side * 0.21, sh_y + 0.02, hunch * 0.88 + 0.02);
        m.tube(
            notch,
            notch.lerp(tip, 0.5).add(up.scale(0.012)),
            0.012,
            0.014,
            6,
            fwd,
            rib,
        );
        m.tube(
            notch.lerp(tip, 0.5).add(up.scale(0.012)),
            tip,
            0.014,
            0.02,
            6,
            fwd,
            rib,
        );
    }
    // What is left of a shirt: a rag over one shoulder and strips hanging
    // from the waist, all moving a little as he goes.
    let rag = mtl(tex::FABRIC, [0.16 * k, 0.14 * k, 0.11 * k])
        .density(3.0)
        .room(room);
    let shirt = [
        (1.0, 0.125, 0.09, 0.0),
        (1.12, 0.105, 0.08, 0.01),
        (1.2, 0.09, 0.07, hunch * 0.12),
    ];
    let shirt_k: alloc::vec::Vec<(f32, f32, f32, f32)> = shirt
        .iter()
        .map(|r| ring_k(&(r.0, r.1 * 1.08, r.2 * 1.1, r.3)))
        .collect();
    m.lathe(pos, right, up, fwd, &shirt_k, 16, &|_, _| 0.0, rag);
    for i in 0..9 {
        let a = i as f32 / 9.0 * core::f32::consts::TAU + 0.3;
        let top = at(a.cos() * 0.13, 1.02, a.sin() * 0.095);
        let len = 0.25 + (((i * 7) % 5) as f32) * 0.09;
        let flap = (t * 1.3 + i as f32 * 1.7).sin() * 0.04 - sway;
        let out = v3(0.0, 0.0, 0.0)
            .add(right.scale(a.cos()))
            .add(fwd.scale(a.sin()))
            .norm();
        let bottom = top
            .sub(up.scale(len))
            .add(out.scale(0.03))
            .add(fwd.scale(flap));
        let w = right.scale(-a.sin()).add(fwd.scale(a.cos())).scale(0.03);
        m.obox(
            top.lerp(bottom, 0.5),
            w,
            bottom.sub(top).scale(0.5),
            out.scale(0.004),
            rag,
        );
    }
    let over = at(0.12, 1.9, hunch * 0.85);
    m.tube(
        over,
        at(-0.06, 1.45, hunch * 0.5 + 0.1),
        0.05,
        0.035,
        6,
        fwd,
        rag,
    );
    // Arms too long, all bone: the hands hang below the knees, big knuckled
    // elbows, and they come up and out when he runs.
    for side in [-1.0f32, 1.0] {
        let tilt_sh = if side > 0.0 { -0.05 } else { 0.03 };
        let shoulder = at(side * 0.23, sh_y + tilt_sh, hunch * 0.88);
        let hang = at(side * 0.3, 0.42, hunch * 0.45 - swing * side * 0.15);
        let grab = at(side * 0.22, 1.55, 1.05);
        let hand = hang.lerp(grab, reach);
        let elbow = shoulder
            .lerp(hand, 0.48)
            .add(right.scale(side * 0.06))
            .sub(fwd.scale(0.05 - reach * 0.1));
        // The ball of the shoulder, then a stick of an arm.
        m.tube(
            shoulder.sub(up.scale(0.03)),
            shoulder.add(up.scale(0.03)),
            0.045,
            0.04,
            8,
            fwd,
            skin,
        );
        m.tube(shoulder, elbow, 0.036, 0.026, 8, fwd, skin);
        m.tube(
            elbow.sub(elbow.sub(shoulder).norm().scale(0.035)),
            elbow.add(hand.sub(elbow).norm().scale(0.03)),
            0.036,
            0.034,
            8,
            fwd,
            rib,
        );
        m.tube(elbow, hand, 0.027, 0.02, 8, fwd, skin);
        // A torn sleeve on the left arm only.
        if side < 0.0 {
            m.tube(
                shoulder,
                shoulder.lerp(elbow, 0.45),
                0.05,
                0.045,
                8,
                fwd,
                rag,
            );
        }
        let dir = hand.sub(elbow).norm();
        let palm = hand.add(dir.scale(0.07));
        m.tube(hand, palm, 0.022, 0.028, 8, fwd, skin);
        // Long fingers that never quite stop moving.
        let twitch = (t * if pose.still { 7.0 } else { 3.0 } + side).sin()
            * if pose.still { 0.18 } else { 0.07 };
        for f in 0..4 {
            let spread = (f as f32 - 1.5) * 0.016;
            let base = palm.add(right.scale(spread));
            let bend = dir
                .add(fwd.scale(0.3 * reach + twitch * (f as f32 - 1.5)))
                .norm();
            let mid = base.add(dir.scale(0.11));
            m.tube(base, mid, 0.008, 0.007, 6, fwd, skin);
            m.tube(mid, mid.add(bend.scale(0.11)), 0.007, 0.002, 6, fwd, skin);
        }
    }
    // A long neck and the head, tilted too far, turning on its own.
    let tilt = 0.34 + (t * 0.5).sin() * 0.05 + if pose.still { 0.12 } else { 0.0 };
    let neck0 = at(0.0, sh_y + 0.04, hunch * 0.95);
    let (hs, hc) = pose.head.sin_cos();
    let hfwd = fwd.scale(hc).sub(right.scale(hs)).norm();
    let hright = v3(-hfwd.z, 0.0, hfwd.x).norm();
    let head = neck0
        .add(up.scale(0.24))
        .add(hfwd.scale(0.06 + reach * 0.08))
        .add(hright.scale(tilt * 0.2));
    m.tube(neck0, head.sub(up.scale(0.14)), 0.04, 0.034, 8, right, skin);
    let hr = hright.scale(tilt.cos()).add(up.scale(tilt.sin()));
    let hu = up.scale(tilt.cos()).sub(hright.scale(tilt.sin()));
    head_mesh(m, head, hr, hu, hfwd, k, t, room);
    let hair = mtl(tex::FLAT, [0.03 * k, 0.025 * k, 0.02 * k]).room(room);
    for f in 0..11 {
        let a = (f as f32 / 10.0 - 0.5) * 2.8;
        let root = head
            .add(hu.scale(0.15))
            .add(hr.scale(a.sin() * 0.09))
            .sub(hfwd.scale(0.02 + a.cos() * 0.07));
        let sw = (t * 1.1 + f as f32).sin() * 0.03;
        let tip = root
            .sub(up.scale(0.45 + (f % 3) as f32 * 0.12))
            .sub(hfwd.scale(0.06))
            .add(hr.scale(sw));
        m.tube(root, tip, 0.007, 0.002, 4, hr, hair);
    }
}

/// His head: a long skull with the eyes sunk deep into it and the jaw hung
/// open; the skin is grey and wet. Two pin-points of light far back in the
/// sockets catch a torch.
#[allow(clippy::too_many_arguments)]
fn head_mesh(m: &mut Mesh, c: V3, hr: V3, hu: V3, fwd: V3, shade: f32, t: f32, room: u8) {
    let skin = mtl(tex::FACE, [0.36 * shade, 0.34 * shade, 0.31 * shade]).room(room);
    let dark = mtl(tex::FLAT, [0.015, 0.008, 0.008]).room(room);
    let tau = core::f32::consts::TAU;
    let sides = 18;
    // The skull, from the upper lip up: (height, half width, half depth).
    let prof = [
        (-0.06f32, 0.085f32, 0.11f32),
        (-0.02, 0.1, 0.125),
        (0.03, 0.11, 0.13),
        (0.09, 0.115, 0.13),
        (0.14, 0.1, 0.115),
        (0.18, 0.07, 0.085),
        (0.2, 0.0, 0.0),
    ];
    let point = |h: f32, rx: f32, rz: f32, a: f32| -> V3 {
        // The eye sockets: two hollows pressed deep into the front.
        let mut k = 1.0;
        for ex in [-0.42f32, 0.42] {
            let da = a - ex;
            let dh = h - 0.035;
            k -= 0.32 * (-(da * da) / 0.02 - (dh * dh) / 0.0012).exp() * a.cos().max(0.0);
        }
        // Cheeks fall in under them.
        k -= 0.12 * (-((a.abs() - 0.7).powi(2)) / 0.04 - ((h + 0.02).powi(2)) / 0.002).exp();
        c.add(hu.scale(h))
            .add(hr.scale(a.sin() * rx * k))
            .add(fwd.scale(a.cos() * rz * k))
    };
    for ri in 0..prof.len() - 1 {
        for i in 0..sides {
            let a0 = (i as f32 / sides as f32 - 0.5) * tau;
            let a1 = ((i + 1) as f32 / sides as f32 - 0.5) * tau;
            let (h0, x0, z0) = prof[ri];
            let (h1, x1, z1) = prof[ri + 1];
            let ps = [
                point(h0, x0, z0, a0),
                point(h0, x0, z0, a1),
                point(h1, x1, z1, a1),
                point(h1, x1, z1, a0),
            ];
            let uv = |a: f32, h: f32| (0.5 + a.sin() * 0.6, 1.0 - (h + 0.16) / 0.36);
            let uvs = [uv(a0, h0), uv(a1, h0), uv(a1, h1), uv(a0, h1)];
            let n0 = ps[1].sub(ps[0]).cross(ps[3].sub(ps[0])).norm();
            let nrm = |p: V3| {
                let r = p.sub(c).norm();
                r.add(n0.scale(0.5)).norm()
            };
            for kk in [0usize, 1, 2, 0, 2, 3] {
                m.vert(ps[kk], nrm(ps[kk]), uvs[kk], &skin);
            }
        }
    }
    // The open mouth: a black hollow behind the lip.
    let lip = c.sub(hu.scale(0.06)).add(fwd.scale(0.095));
    m.obox(
        lip.sub(hu.scale(0.04)).sub(fwd.scale(0.06)),
        hr.scale(0.04),
        hu.scale(0.035),
        fwd.scale(0.02),
        dark,
    );
    // Upper teeth, small and uneven.
    let tooth = mtl(tex::FLAT, [0.42 * shade, 0.38 * shade, 0.28 * shade]).room(room);
    for i in 0..7 {
        let x = (i as f32 - 3.0) * 0.012;
        let len = 0.012 + (((i * 7) % 5) as f32) * 0.003;
        let p = lip
            .add(hr.scale(x))
            .sub(hu.scale(len * 0.5))
            .sub(fwd.scale(0.004 + x.abs() * 0.2));
        m.obox(
            p,
            hr.scale(0.005),
            hu.scale(len * 0.5),
            fwd.scale(0.004),
            tooth,
        );
    }
    // The jaw, hanging open, slack, moving a little as if he were chewing.
    let open = 0.55 + (t * 1.7).sin() * 0.08;
    let (so, co) = open.sin_cos();
    let jfwd = fwd.scale(co).sub(hu.scale(so));
    let jup = hu.scale(co).add(fwd.scale(so));
    let hinge = c.sub(hu.scale(0.05)).sub(fwd.scale(0.02));
    let jaw_skin = mtl(tex::COAT, [0.2 * shade, 0.18 * shade, 0.17 * shade])
        .density(3.0)
        .room(room);
    let jaw_rings: [(f32, f32, f32); 4] = [
        (0.0, 0.085, 0.1),
        (-0.04, 0.075, 0.1),
        (-0.08, 0.05, 0.085),
        (-0.1, 0.02, 0.05),
    ];
    for ri in 0..jaw_rings.len() - 1 {
        for i in 0..sides {
            let a0 = (i as f32 / sides as f32 - 0.5) * tau * 0.6;
            let a1 = ((i + 1) as f32 / sides as f32 - 0.5) * tau * 0.6;
            let pt = |r: (f32, f32, f32), a: f32| {
                hinge
                    .add(jup.scale(r.0))
                    .add(hr.scale(a.sin() * r.1))
                    .add(jfwd.scale(a.cos() * r.2))
            };
            let ps = [
                pt(jaw_rings[ri], a0),
                pt(jaw_rings[ri], a1),
                pt(jaw_rings[ri + 1], a1),
                pt(jaw_rings[ri + 1], a0),
            ];
            for kk in [0usize, 1, 2, 0, 2, 3] {
                let nn = ps[kk].sub(hinge).norm();
                m.vert(ps[kk], nn, (0.5, 0.95), &jaw_skin);
            }
        }
    }
    for i in 0..6 {
        let x = (i as f32 - 2.5) * 0.013;
        let p = hinge
            .add(jfwd.scale(0.093 - x.abs() * 0.2))
            .add(hr.scale(x))
            .add(jup.scale(0.005));
        m.obox(
            p,
            hr.scale(0.005),
            jup.scale(0.008),
            jfwd.scale(0.004),
            tooth,
        );
    }
    // Eyes, far back in the sockets.
    for side in [-1.0f32, 1.0] {
        let e = c
            .add(hr.scale(side * 0.043))
            .add(hu.scale(0.035))
            .add(fwd.scale(0.085));
        m.obox(
            e,
            hr.scale(0.005),
            hu.scale(0.004),
            fwd.scale(0.002),
            mtl(tex::FLAT, [0.9, 0.85, 0.65]).glow(5.0).room(room),
        );
    }
}

/// The pale thing from the cellar: on all fours, too thin, a smooth head
/// with nothing on it, limbs that bend the wrong way.
pub fn pale(m: &mut Mesh, pos: V3, yaw: f32, crawl: f32, moving: bool, t: f32, room: u8) {
    let fwd = look_dir(yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    let skin = mtl(tex::FACE, [0.85, 0.82, 0.76]).density(0.4).room(room);
    let at = |x: f32, y: f32, z: f32| pos.add(right.scale(x)).add(up.scale(y)).add(fwd.scale(z));
    let ph = crawl;
    // Spine, low and arched, head forward and down.
    let hips = at(0.0, 0.62, -0.35);
    let chest = at(0.0, 0.55 + (ph * 2.0).sin() * 0.02, 0.25);
    m.tube(hips, chest, 0.14, 0.17, 12, right, skin);
    m.tube(hips.sub(fwd.scale(0.12)), hips, 0.05, 0.14, 10, right, skin);
    let head = at(0.0, 0.5 + if moving { 0.0 } else { 0.06 }, 0.52);
    m.tube(chest, head, 0.05, 0.04, 8, right, skin);
    m.tube(
        head.sub(fwd.scale(0.08)),
        head.add(fwd.scale(0.18)),
        0.12,
        0.08,
        14,
        right,
        skin,
    );
    // Four limbs, the knees and elbows up above the back.
    for (side, base, z) in [
        (-1.0f32, chest, 0.55f32),
        (1.0, chest, 0.55),
        (-1.0, hips, -0.6),
        (1.0, hips, -0.6),
    ] {
        let gait =
            (ph + if side > 0.0 {
                0.0
            } else {
                core::f32::consts::PI
            } + if z < 0.0 { 1.5 } else { 0.0 })
            .sin();
        let foot = at(side * 0.3, 0.02, z + gait * 0.18);
        let joint = base
            .lerp(foot, 0.5)
            .add(up.scale(0.42))
            .add(right.scale(side * 0.18));
        m.tube(
            base.add(right.scale(side * 0.1)),
            joint,
            0.055,
            0.04,
            8,
            fwd,
            skin,
        );
        m.tube(joint, foot, 0.04, 0.022, 8, fwd, skin);
        for f in 0..3 {
            let d = fwd.scale(0.1).add(right.scale((f as f32 - 1.0) * 0.04));
            m.tube(foot, foot.add(d), 0.007, 0.003, 4, up, skin);
        }
    }
    let _ = t;
}

/// What he leaves on the floor: glass, iron traps, bells on doors.
pub fn traps(m: &mut Mesh, house: &House, g: &Game, t: f32) {
    for (i, tr) in g.traps.iter().enumerate() {
        let room = house.room_at(tr.pos.add(v3(0.0, 0.3, 0.0)));
        match tr.kind {
            0 => {
                // A scatter of broken glass that catches the light.
                let glass = mtl(tex::GLASS, [0.9, 1.0, 0.95]).glow(0.25).room(room);
                for k in 0..9 {
                    let a = k as f32 * 2.39 + i as f32;
                    let r = 0.08 + (k as f32 * 0.37).fract() * 0.3;
                    let p = tr.pos.add(v3(a.cos() * r, 0.004, a.sin() * r));
                    let s = 0.035 + (k % 3) as f32 * 0.018;
                    m.tri(
                        p,
                        p.add(v3(s, 0.002, s * 0.4)),
                        p.add(v3(-s * 0.3, 0.003, s)),
                        (0.0, 0.0),
                        (1.0, 0.0),
                        (0.0, 1.0),
                        &glass,
                    );
                }
            }
            1 => {
                // Iron jaws on a round plate, teeth up, open (or sprung shut).
                let iron = mtl(tex::METAL, [0.45, 0.4, 0.36]).density(4.0).room(room);
                let open: f32 = if tr.armed { 1.0 } else { 0.0 };
                let c = tr.pos;
                m.tube(
                    c,
                    c.add(v3(0.0, 0.025, 0.0)),
                    0.09,
                    0.09,
                    12,
                    v3(1.0, 0.0, 0.0),
                    iron,
                );
                for side in [-1.0f32, 1.0] {
                    // Each jaw: a half ring of iron with teeth along it.
                    let lean = (1.0 - open) * 1.3;
                    for k in 0..10 {
                        let a0 = k as f32 / 10.0 * core::f32::consts::PI;
                        let a1 = (k + 1) as f32 / 10.0 * core::f32::consts::PI;
                        let pt = |a: f32, r: f32| {
                            let x = a.cos() * r;
                            let out = a.sin() * r;
                            let (sl, cl) = lean.sin_cos();
                            c.add(v3(x, 0.03 + out * sl, side * out * cl))
                        };
                        m.tube(
                            pt(a0, 0.2),
                            pt(a1, 0.2),
                            0.012,
                            0.012,
                            6,
                            v3(0.0, 1.0, 0.0),
                            iron,
                        );
                        let tip = pt((a0 + a1) * 0.5, 0.2).add(v3(
                            0.0,
                            0.05 * (1.0 - lean / 1.3).max(0.0) + 0.02,
                            0.0,
                        ));
                        m.tube(
                            pt((a0 + a1) * 0.5, 0.2),
                            tip,
                            0.01,
                            0.002,
                            4,
                            v3(1.0, 0.0, 0.0),
                            iron,
                        );
                    }
                }
                m.tube(
                    c.add(v3(0.2, 0.01, 0.0)),
                    c.add(v3(0.55, 0.01, 0.15)),
                    0.008,
                    0.008,
                    4,
                    v3(0.0, 1.0, 0.0),
                    iron,
                );
            }
            _ => {
                // A brass bell on a bent nail, swinging a little.
                let brass = mtl(tex::METAL, [1.0, 0.8, 0.4]).density(4.0).room(room);
                let sw = (t * 2.0 + i as f32).sin() * 0.04;
                m.tube(
                    tr.pos.add(v3(0.0, 0.1, 0.0)),
                    tr.pos.add(v3(sw, 0.0, 0.0)),
                    0.004,
                    0.004,
                    4,
                    v3(1.0, 0.0, 0.0),
                    brass,
                );
                m.tube(
                    tr.pos.add(v3(sw, 0.0, 0.0)),
                    tr.pos.add(v3(sw, -0.07, 0.0)),
                    0.015,
                    0.035,
                    10,
                    v3(1.0, 0.0, 0.0),
                    brass,
                );
            }
        }
    }
}

/// Another person in the house: a coat in their colour, round limbs, a
/// head, their torch held out in front.
pub fn person(m: &mut Mesh, p: &PlayerPub, colour: [f32; 3], t: f32, room: u8) {
    let _ = t;
    let fwd = look_dir(p.shown_yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    let h = if p.crouch { 0.62 } else { 1.0 };
    let at = |x: f32, y: f32, z: f32| {
        p.shown
            .add(right.scale(x))
            .add(up.scale(y * h))
            .add(fwd.scale(z))
    };
    let body = mtl(tex::FABRIC, colour).density(2.0).room(room);
    let jeans = mtl(tex::FABRIC, [0.16, 0.18, 0.26]).density(3.0).room(room);
    let skin = mtl(tex::FLAT, [0.62, 0.48, 0.4]).room(room);
    let hair = mtl(tex::FABRIC, [0.12, 0.09, 0.07]).density(4.0).room(room);
    // The legs move with the real speed: still when standing.
    let swing = p.phase.sin() * p.stride * if p.run { 0.45 } else { 0.25 };
    for side in [-1.0f32, 1.0] {
        let hip = at(side * 0.1, 0.9, 0.0);
        let knee = at(side * 0.1, 0.48, swing * side * 0.18 + 0.04);
        let foot = at(side * 0.1, 0.06, swing * side * 0.36);
        m.tube(hip, knee, 0.075, 0.06, 10, right, jeans);
        m.tube(knee, foot, 0.06, 0.045, 10, right, jeans);
        m.tube(
            foot.sub(fwd.scale(0.05)),
            foot.add(fwd.scale(0.16)),
            0.045,
            0.04,
            8,
            up,
            mtl(tex::FLAT, [0.08, 0.07, 0.07]).room(room),
        );
    }
    let rings: alloc::vec::Vec<(f32, f32, f32, f32)> = [
        (0.85f32, 0.17f32, 0.12f32),
        (1.0, 0.18, 0.12),
        (1.25, 0.2, 0.13),
        (1.42, 0.22, 0.12),
        (1.5, 0.12, 0.08),
    ]
    .iter()
    .map(|(y, rx, rz)| (y * h, *rx, *rz, 0.0))
    .collect();
    m.lathe(p.shown, right, up, fwd, &rings, 14, &|_, _| 0.0, body);
    for side in [-1.0f32, 1.0] {
        let sh = at(side * 0.23, 1.42, 0.0);
        let hand = if side > 0.0 && p.light {
            at(0.2, 1.25, 0.38)
        } else {
            at(side * 0.27, 0.86, -swing * side * 0.25)
        };
        let elbow = sh.lerp(hand, 0.5).add(right.scale(side * 0.04));
        m.tube(sh, elbow, 0.055, 0.05, 8, fwd, body);
        m.tube(elbow, hand, 0.05, 0.04, 8, fwd, body);
    }
    m.tube(
        at(0.0, 1.5, 0.0),
        at(0.0, 1.58, 0.0),
        0.045,
        0.045,
        8,
        right,
        skin,
    );
    // A head: a short tube capped round, hair over the top and back.
    let hc = at(0.0, 1.68, 0.0);
    m.tube(
        hc.sub(up.scale(0.1)),
        hc.add(up.scale(0.08)),
        0.075,
        0.085,
        12,
        right,
        skin,
    );
    m.tube(
        hc.add(up.scale(0.08)),
        hc.add(up.scale(0.13)),
        0.088,
        0.04,
        12,
        right,
        hair,
    );
    m.tube(
        hc.sub(fwd.scale(0.03)).add(up.scale(0.07)),
        hc.sub(fwd.scale(0.05)).sub(up.scale(0.07)),
        0.085,
        0.07,
        10,
        right,
        hair,
    );
    if p.light {
        let lamp = at(0.2, 1.25, 0.42);
        m.tube(
            lamp.sub(fwd.scale(0.1)),
            lamp,
            0.02,
            0.028,
            8,
            up,
            mtl(tex::FLAT, [0.05, 0.05, 0.05]).room(room),
        );
        m.tube(
            lamp,
            lamp.add(fwd.scale(0.006)),
            0.026,
            0.026,
            8,
            up,
            mtl(tex::FLAT, [1.0, 0.95, 0.8]).glow(3.0).room(room),
        );
    }
}

/// What is in your own hand, in front of the eye.
pub fn held(
    m: &mut Mesh,
    kind: Option<u8>,
    light: bool,
    eye: V3,
    yaw: f32,
    pitch: f32,
    bob: f32,
    room: u8,
) {
    let fwd = look_dir(yaw, pitch);
    let flat = look_dir(yaw, 0.0);
    let right = v3(-flat.z, 0.0, flat.x).norm();
    let up = right.cross(fwd).norm();
    let sway = v3(0.0, (bob * 2.0).sin().abs() * 0.012, 0.0).add(right.scale(bob.sin() * 0.01));
    if let Some(k) = kind {
        let mut f = Mesh::new();
        item_model(&mut f, k);
        let base = eye
            .add(fwd.scale(0.42))
            .add(right.scale(0.2))
            .sub(up.scale(0.2))
            .add(sway);
        // Point the item along the view: build its own basis.
        let mut i = 0;
        let start = m.verts();
        let scale = if k == HOOK { 0.45 } else { 1.0 };
        while i + FLOATS <= f.v.len() {
            let v = &f.v[i..i + FLOATS];
            let p = right
                .scale(v[0] * scale)
                .add(up.scale(v[1] * scale))
                .add(fwd.scale(v[2] * scale - 0.05));
            let n = right.scale(v[4]).add(up.scale(v[5])).add(fwd.scale(v[6]));
            let w = base.add(p);
            m.v.extend_from_slice(&[w.x, w.y, w.z, room as f32, n.x, n.y, n.z]);
            m.v.extend_from_slice(&v[7..FLOATS]);
            i += FLOATS;
        }
        m.set_room(start, room);
    }
    // The torch in the other hand: a dark tube, its glass lit when on.
    let t = eye
        .add(fwd.scale(0.4))
        .sub(right.scale(0.22))
        .sub(up.scale(0.24))
        .add(sway);
    m.prism(
        t.sub(fwd.scale(0.12)),
        t.add(fwd.scale(0.08)),
        0.022,
        0.03,
        8,
        mtl(tex::FLAT, [0.05, 0.05, 0.055]).room(room),
    );
    if light {
        m.prism(
            t.add(fwd.scale(0.08)),
            t.add(fwd.scale(0.085)),
            0.026,
            0.026,
            8,
            mtl(tex::FLAT, [1.0, 0.95, 0.8]).glow(0.5).room(room),
        );
    }
}

/// The face that comes at you when he catches you.
pub fn scare(m: &mut Mesh, eye: V3, yaw: f32, pitch: f32, k: f32, t: f32, room: u8) {
    let fwd = look_dir(yaw, pitch);
    let dist = 1.5 - k * 1.2;
    let head = eye.add(fwd.scale(dist));
    // Stand him so that his head is where it needs to be: he leans in, so
    // his feet are further off than his face.
    let pos = head
        .sub(v3(0.0, 1.95, 0.0))
        .add(look_dir(yaw, 0.0).scale(0.36));
    keeper(
        m,
        pos,
        yaw + PI,
        Pose {
            stride: 0.0,
            reach: 1.0,
            kneel: 0.0,
            head: 0.0,
            still: false,
            t: t * 6.0,
            shade: 1.0,
        },
        room,
    );
    let _ = FRAC_PI_2;
}
