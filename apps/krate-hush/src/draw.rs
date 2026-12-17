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
            v3(7.7, 5.88, 8.0),
            v3(7.7, 5.75, 8.0),
            0.01,
            0.01,
            4,
            BLACK.room(CORRIDOR),
        );
        m.prism(
            v3(7.7, 5.75, 8.0),
            v3(7.7, 5.7, 8.0),
            0.03,
            0.03,
            6,
            BRASS.room(CORRIDOR),
        );
    }
    if ho > 0.6 {
        let wood = mtl(tex::WOOD, [0.7, 0.6, 0.45]).density(2.0).room(CORRIDOR);
        for x in [7.15f32, 8.25] {
            m.prism(v3(x, 3.0, 6.05), v3(x, 6.0, 9.0), 0.03, 0.03, 4, wood);
        }
        for k in 0..10 {
            let a = (k as f32 + 0.5) / 10.0;
            m.prism(
                v3(7.15, 3.0 + a * 3.0, 6.05 + a * 2.95),
                v3(8.25, 3.0 + a * 3.0, 6.05 + a * 2.95),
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

/// The Keeper: tall, thin, his coat to his shins, his arms too long.
pub fn keeper(
    m: &mut Mesh,
    pos: V3,
    yaw: f32,
    stride: f32,
    reach: f32,
    kneel: f32,
    t: f32,
    room: u8,
) {
    let fwd = look_dir(yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    // Kneeling folds him down: everything above the knees sinks and leans in,
    // so his face comes down to the height of a bed's underside.
    let at = |x: f32, y: f32, z: f32| {
        let sink = if y > 0.55 {
            (y - 0.55) * 0.85 * kneel + 0.5 * kneel
        } else {
            y * 0.2 * kneel
        };
        let lean = if y > 0.55 {
            (y - 0.55) * 0.5 * kneel
        } else {
            0.0
        };
        pos.add(right.scale(x))
            .add(up.scale(y - sink))
            .add(fwd.scale(z + lean))
    };
    let coat = mtl(tex::COAT, [0.32, 0.3, 0.3]).density(2.0).room(room);
    let skin = mtl(tex::FLAT, [0.2, 0.19, 0.18]).room(room);
    let swing = stride.sin();
    let lift = stride.cos().abs();
    // Legs.
    for (side, ph) in [(-1.0f32, 1.0f32), (1.0, -1.0)] {
        let hip = at(side * 0.13, 1.0, 0.0);
        let foot = at(
            side * 0.14,
            0.05 + if ph * swing > 0.0 { lift * 0.08 } else { 0.0 },
            swing * ph * 0.35,
        );
        let knee = hip.lerp(foot, 0.5).add(fwd.scale(0.08));
        limb(m, hip, knee, 0.06, 0.06, right, coat);
        limb(
            m,
            knee,
            foot,
            0.05,
            0.05,
            right,
            mtl(tex::FLAT, [0.08, 0.07, 0.07]).room(room),
        );
        m.obox(
            foot.add(fwd.scale(0.07)),
            right.scale(0.05),
            up.scale(0.04),
            fwd.scale(0.13),
            mtl(tex::FLAT, [0.05, 0.04, 0.04]).room(room),
        );
    }
    // A stoop: the body leans forward, more when he hunts.
    let lean = 0.1 + reach * 0.18;
    let hips = at(0.0, 1.0, 0.0);
    let chest = at(0.0, 1.72, lean * 0.6);
    // The coat: skirt and body.
    m.obox(
        at(0.0, 0.75, 0.0),
        right.scale(0.24),
        up.scale(0.42),
        fwd.scale(0.16),
        coat,
    );
    limb(m, hips, chest, 0.21, 0.13, right, coat);
    // Shoulders, high and sharp.
    let sh_y = 1.78;
    m.obox(
        at(0.0, sh_y, lean * 0.7),
        right.scale(0.29),
        up.scale(0.05),
        fwd.scale(0.12),
        coat,
    );
    // Arms: hanging and swinging, or reaching out when he runs.
    for side in [-1.0f32, 1.0] {
        let shoulder = at(side * 0.28, sh_y, lean * 0.7);
        let hang = at(side * 0.33, 0.85, lean * 0.5 - swing * side * 0.25);
        let grab = at(side * 0.22, 1.55, 0.95);
        let hand = hang.lerp(grab, reach);
        let elbow = shoulder.lerp(hand, 0.5).add(right.scale(side * 0.06));
        limb(m, shoulder, elbow, 0.05, 0.05, fwd, coat);
        limb(m, elbow, hand, 0.04, 0.04, fwd, skin);
        // Long fingers.
        let dir = hand.sub(elbow).norm();
        for k in 0..4 {
            let off = right.scale((k as f32 - 1.5) * 0.018);
            limb(
                m,
                hand.add(off),
                hand.add(off).add(dir.scale(0.17)),
                0.008,
                0.008,
                fwd,
                skin,
            );
        }
    }
    // Neck and head, tilted a little, as if listening.
    let tilt = (t * 0.7).sin() * 0.08 + 0.12;
    let neck0 = at(0.0, sh_y + 0.02, lean * 0.7);
    let head = at(tilt * 0.3, 2.02, lean + 0.08);
    limb(m, neck0, head.sub(up.scale(0.1)), 0.045, 0.045, right, skin);
    let hr = right.scale((1.0 - tilt * tilt).sqrt()).add(up.scale(tilt));
    let hu = up.scale((1.0 - tilt * tilt).sqrt()).sub(right.scale(tilt));
    // The face is the -z face of the box in mesh terms; put the face texture
    // toward where he looks.
    // A long skull, narrower at the chin.
    m.prism(
        head.sub(hu.scale(0.17)).sub(fwd.scale(0.01)),
        head.add(hu.scale(0.16)).sub(fwd.scale(0.03)),
        0.075,
        0.115,
        8,
        skin,
    );
    // Thin hair hanging from the back of the skull.
    let hair = mtl(tex::FLAT, [0.05, 0.045, 0.04]).room(room);
    for k in 0..7 {
        let a = (k as f32 / 6.0 - 0.5) * 2.4;
        let root = head
            .add(hu.scale(0.15))
            .add(hr.scale(a.sin() * 0.1))
            .sub(fwd.scale(0.05 + a.cos() * 0.06));
        let sway = (t * 1.3 + k as f32).sin() * 0.03;
        let tip = root
            .sub(hu.scale(0.42 + (k % 3) as f32 * 0.08))
            .sub(fwd.scale(0.06))
            .add(hr.scale(sway));
        limb(m, root, tip, 0.012, 0.004, hr, hair);
    }
    let face = mtl(tex::FACE, [0.42, 0.4, 0.38]).room(room);
    let fc = head.add(fwd.scale(0.1)).sub(hu.scale(0.01));
    let (a, b) = (hr.scale(0.09), hu.scale(0.15));
    m.quad(
        [
            fc.add(a).add(b),
            fc.sub(a).add(b),
            fc.sub(a).sub(b),
            fc.add(a).sub(b),
        ],
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        &face,
    );
    // Eyes that catch the light.
    for side in [-1.0f32, 1.0] {
        let e = head
            .add(hr.scale(side * 0.036))
            .add(hu.scale(0.03))
            .add(fwd.scale(0.103));
        m.obox(
            e,
            hr.scale(0.007),
            hu.scale(0.006),
            fwd.scale(0.002),
            mtl(tex::FLAT, [0.95, 0.9, 0.7]).glow(3.0).room(room),
        );
    }
}

/// Another person in the house: a plain body, their colour, their torch.
pub fn person(m: &mut Mesh, p: &PlayerPub, colour: [f32; 3], t: f32, room: u8) {
    let fwd = look_dir(p.yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    let h = if p.crouch { 0.62 } else { 1.0 };
    let at = |x: f32, y: f32, z: f32| {
        p.pos
            .add(right.scale(x))
            .add(up.scale(y * h))
            .add(fwd.scale(z))
    };
    let body = mtl(tex::FABRIC, colour).density(3.0).room(room);
    let skin = mtl(tex::FLAT, [0.75, 0.6, 0.5]).room(room);
    let swing = (t * 8.0).sin() * if p.run { 0.45 } else { 0.25 };
    for side in [-1.0f32, 1.0] {
        let hip = at(side * 0.1, 0.85, 0.0);
        let foot = at(side * 0.1, 0.05, swing * side * 0.4);
        limb(
            m,
            hip,
            foot,
            0.06,
            0.07,
            right,
            mtl(tex::FABRIC, [0.2, 0.22, 0.3]).density(3.0).room(room),
        );
    }
    m.obox(
        at(0.0, 1.15, 0.0),
        right.scale(0.2),
        up.scale(0.3 * h),
        fwd.scale(0.12),
        body,
    );
    m.obox(
        at(0.0, 1.6, 0.0),
        right.scale(0.1),
        up.scale(0.12 * h),
        fwd.scale(0.1),
        skin,
    );
    for side in [-1.0f32, 1.0] {
        let sh = at(side * 0.24, 1.4, 0.0);
        let hand = if side > 0.0 && p.light {
            at(0.22, 1.25, 0.35)
        } else {
            at(side * 0.26, 0.9, -swing * side * 0.3)
        };
        limb(m, sh, hand, 0.045, 0.045, fwd, body);
    }
    if p.light {
        let lamp = at(0.22, 1.25, 0.4);
        m.obox(
            lamp,
            right.scale(0.03),
            up.scale(0.03),
            fwd.scale(0.08),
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
        mtl(tex::METAL, [0.08, 0.08, 0.09]).density(4.0).room(room),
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
    let dist = 1.5 - k * 1.05;
    let head = eye.add(fwd.scale(dist));
    // Stand him so that his head is where it needs to be: he leans in, so
    // his feet are further off than his face.
    let pos = head
        .sub(v3(0.0, 1.95, 0.0))
        .add(look_dir(yaw, 0.0).scale(0.36));
    keeper(m, pos, yaw + PI, 0.0, 1.0, 0.0, t * 6.0, room);
    let _ = FRAC_PI_2;
}
