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
        FLARE_GUN => {
            // A fat orange signal pistol: a wide barrel, a grip, a hammer.
            let orange = mtl(tex::METAL, [0.95, 0.35, 0.06]).density(3.0);
            let dark = mtl(tex::FLAT, [0.06, 0.05, 0.05]);
            m.prism(
                v3(0.0, 0.07, -0.05),
                v3(0.0, 0.07, 0.17),
                0.027,
                0.025,
                12,
                orange,
            );
            m.prism(
                v3(0.0, 0.07, 0.165),
                v3(0.0, 0.07, 0.175),
                0.019,
                0.019,
                12,
                dark,
            );
            m.cuboid(v3(-0.016, 0.04, -0.07), v3(0.016, 0.1, -0.02), orange);
            let grip_a = v3(0.0, 0.05, -0.05);
            let grip_b = v3(0.0, -0.06, -0.1);
            m.tube(grip_a, grip_b, 0.019, 0.022, 8, v3(1.0, 0.0, 0.0), orange);
            m.tube(
                v3(0.0, 0.035, -0.01),
                v3(0.0, 0.005, -0.03),
                0.004,
                0.004,
                5,
                v3(1.0, 0.0, 0.0),
                dark,
            );
            m.cuboid(v3(-0.004, 0.1, -0.08), v3(0.004, 0.125, -0.06), dark);
        }
        FLARE => {
            m.prism(
                v3(0.0, 0.0, 0.0),
                v3(0.0, 0.09, 0.0),
                0.019,
                0.019,
                10,
                mtl(tex::FLAT, [0.75, 0.08, 0.05]),
            );
            m.prism(
                v3(0.0, 0.0, 0.0),
                v3(0.0, 0.014, 0.0),
                0.023,
                0.023,
                10,
                BRASS,
            );
        }
        SPRAY => {
            // A yellow wasp-killer can, a black cap and nozzle.
            let can = mtl(tex::METAL, [0.95, 0.75, 0.1]).density(4.0);
            m.prism(v3(0.0, 0.0, 0.0), v3(0.0, 0.17, 0.0), 0.032, 0.032, 12, can);
            m.prism(
                v3(0.0, 0.17, 0.0),
                v3(0.0, 0.19, 0.0),
                0.032,
                0.02,
                12,
                METAL,
            );
            m.prism(
                v3(0.0, 0.19, 0.0),
                v3(0.0, 0.215, 0.0),
                0.012,
                0.012,
                8,
                BLACK,
            );
            m.cuboid(v3(-0.004, 0.2, 0.01), v3(0.004, 0.208, 0.022), BLACK);
            m.cuboid(
                v3(-0.0325, 0.06, -0.02),
                v3(0.0325, 0.11, 0.02),
                mtl(tex::FLAT, [0.08, 0.06, 0.05]),
            );
        }
        MUSIC_BOX => {
            // A little walnut box, a brass crank, a dancer on the lid.
            let wood = mtl(tex::WOOD, [0.5, 0.3, 0.2]).density(6.0);
            m.cuboid(v3(-0.07, 0.0, -0.05), v3(0.07, 0.07, 0.05), wood);
            m.cuboid(v3(-0.072, 0.07, -0.052), v3(0.072, 0.078, 0.052), wood);
            m.prism(
                v3(0.07, 0.035, 0.0),
                v3(0.09, 0.035, 0.0),
                0.004,
                0.004,
                5,
                BRASS,
            );
            m.prism(
                v3(0.09, 0.035, 0.0),
                v3(0.09, 0.06, 0.0),
                0.004,
                0.004,
                5,
                BRASS,
            );
            let pale = mtl(tex::FLAT, [0.85, 0.8, 0.75]);
            m.prism(
                v3(0.0, 0.078, 0.0),
                v3(0.0, 0.09, 0.0),
                0.012,
                0.002,
                8,
                pale,
            );
            m.prism(
                v3(0.0, 0.09, 0.0),
                v3(0.0, 0.115, 0.0),
                0.004,
                0.003,
                6,
                pale,
            );
            m.prism(
                v3(0.0, 0.115, 0.0),
                v3(0.0, 0.125, 0.0),
                0.005,
                0.004,
                6,
                pale,
            );
        }
        DOLL => doll_model(m),
        MAP_PIECE => {
            // A torn square of slate-grey card, chalk lines across it.
            let card = mtl(tex::PAPER, [0.32, 0.33, 0.35]);
            let chalk = mtl(tex::FLAT, [0.85, 0.85, 0.8]).glow(0.05);
            m.tri(
                v3(-0.12, 0.004, -0.09),
                v3(0.13, 0.004, -0.1),
                v3(0.1, 0.004, 0.11),
                (0.0, 0.0),
                (1.0, 0.0),
                (1.0, 1.0),
                &card,
            );
            m.tri(
                v3(-0.12, 0.004, -0.09),
                v3(0.1, 0.004, 0.11),
                v3(-0.09, 0.004, 0.08),
                (0.0, 0.0),
                (1.0, 1.0),
                (0.0, 1.0),
                &card,
            );
            for (a, b) in [
                ((-0.08f32, -0.05f32), (0.08f32, -0.05f32)),
                ((0.08, -0.05), (0.08, 0.06)),
                ((-0.03, -0.05), (-0.03, 0.05)),
                ((-0.08, 0.02), (0.04, 0.02)),
            ] {
                m.cuboid(
                    v3(a.0.min(b.0) - 0.003, 0.004, a.1.min(b.1) - 0.003),
                    v3(a.0.max(b.0) + 0.003, 0.007, a.1.max(b.1) + 0.003),
                    chalk,
                );
            }
        }
        _ => {}
    }
}

/// The puzzles' moving parts: the dumbwaiter's car and the boards over its
/// top hatch, the crypt's stone door, the cart gate's levers, the clock's
/// glass door, the brass plates in the gallery, the hour on her coffin and
/// her doll in her bed.
fn puzzles(m: &mut Mesh, house: &House, g: &Game, _t: f32) {
    // The dumbwaiter's car.
    let car = g.car_floor(house);
    let room = if g.dumb > 0.5 { HOUSEKEEPER } else { SCULLERY };
    let wood = mtl(tex::WOOD, [0.5, 0.4, 0.3]).density(2.0).room(room);
    let (x0, x1, z0, z1) = (car.x - 0.2, car.x + 0.17, car.z - 0.31, car.z + 0.31);
    m.cuboid(v3(x0, car.y - 0.03, z0), v3(x1, car.y, z1), wood);
    m.cuboid(v3(x1 - 0.02, car.y, z0), v3(x1, car.y + 0.6, z1), wood);
    m.cuboid(v3(x0, car.y, z0), v3(x1, car.y + 0.6, z0 + 0.02), wood);
    m.cuboid(v3(x0, car.y, z1 - 0.02), v3(x1, car.y + 0.6, z1), wood);
    m.cuboid(v3(x0, car.y + 0.6, z0), v3(x1, car.y + 0.63, z1), wood);
    m.cuboid(
        v3(x0 + 0.02, car.y + 0.28, z0 + 0.02),
        v3(x1 - 0.02, car.y + 0.3, z1 - 0.02),
        wood,
    );
    let rope = mtl(tex::FABRIC, [0.45, 0.4, 0.3]).room(room);
    for z in [car.z - 0.08, car.z + 0.08] {
        m.cuboid(
            v3(car.x - 0.006, car.y + 0.63, z - 0.006),
            v3(car.x + 0.006, 5.85, z + 0.006),
            rope,
        );
    }
    // Upstairs, the hatch nailed shut: boards with gaps between.
    if !g.has(F_DUMB) {
        let bd = mtl(tex::BOARDS, [0.42, 0.36, 0.3])
            .density(2.0)
            .room(HOUSEKEEPER);
        for (k, (ya, yb)) in [(3.8f32, 3.94f32), (4.04, 4.2), (4.3, 4.46)]
            .iter()
            .enumerate()
        {
            let tilt = (k as f32 - 1.0) * 0.02;
            m.obox(
                v3(26.39, (ya + yb) * 0.5, 2.65),
                v3(0.012, 0.0, 0.0),
                v3(0.0, (yb - ya) * 0.5, tilt),
                v3(0.0, -tilt, 0.38),
                bd,
            );
            for z in [2.33f32, 2.97] {
                m.cuboid(
                    v3(26.37, (ya + yb) * 0.5 - 0.008, z - 0.008),
                    v3(26.38, (ya + yb) * 0.5 + 0.008, z + 0.008),
                    METAL.room(HOUSEKEEPER),
                );
            }
        }
    }
    // The crypt's stone door, where it has slid to.
    {
        let sl = house.fix.slab;
        let x = sl.x + g.door_open.get(D_SLAB as usize).copied().unwrap_or(0.0) * SLAB_SLIDE;
        let stone = mtl(tex::CONCRETE, [0.5, 0.49, 0.46])
            .density(0.8)
            .room(CRYPT);
        let dark = mtl(tex::FLAT, [0.12, 0.11, 0.1]).room(CRYPT);
        m.cuboid(
            v3(x - 0.7, -3.0, sl.z - 0.09),
            v3(x + 0.7, -0.48, sl.z + 0.09),
            stone,
        );
        for side in [-1.0f32, 1.0] {
            let fz = sl.z + side * 0.092;
            // A cross cut in each face, and an iron ring to pull by.
            m.cuboid(
                v3(x - 0.04, -2.2, fz - 0.004),
                v3(x + 0.04, -0.9, fz + 0.004),
                dark,
            );
            m.cuboid(
                v3(x - 0.3, -1.3, fz - 0.004),
                v3(x + 0.3, -1.22, fz + 0.004),
                dark,
            );
            let ring = v3(x + 0.48, -1.75, sl.z + side * 0.13);
            m.tube(
                ring.add(v3(-0.06, 0.0, 0.0)),
                ring.add(v3(0.06, 0.0, 0.0)),
                0.012,
                0.012,
                5,
                v3(0.0, 1.0, 0.0),
                METAL.room(CRYPT),
            );
            m.tube(
                ring.add(v3(-0.06, 0.0, 0.0)),
                ring.add(v3(0.0, -0.1, 0.0)),
                0.012,
                0.012,
                5,
                v3(0.0, 0.0, 1.0),
                METAL.room(CRYPT),
            );
            m.tube(
                ring.add(v3(0.0, -0.1, 0.0)),
                ring.add(v3(0.06, 0.0, 0.0)),
                0.012,
                0.012,
                5,
                v3(0.0, 0.0, 1.0),
                METAL.room(CRYPT),
            );
        }
    }
    // The cart gate's levers: up, or pulled down.
    for (i, p) in house.fix.levers.iter().enumerate() {
        let down = g.has(F_LEVERS) || g.levers[i] > 0.0;
        let a: f32 = if down { -0.9 } else { 0.9 };
        let tip = p.add(v3(-a.cos() * 0.45, a.sin() * 0.45, 0.0));
        let iron = mtl(tex::METAL, [0.3, 0.28, 0.26])
            .density(2.0)
            .room(OUTSIDE);
        m.tube(*p, tip, 0.02, 0.018, 6, v3(0.0, 0.0, 1.0), iron);
        m.prism(
            tip.add(v3(0.0, 0.0, -0.06)),
            tip.add(v3(0.0, 0.0, 0.06)),
            0.03,
            0.03,
            8,
            mtl(tex::WOOD, [0.4, 0.3, 0.2]).density(2.0).room(OUTSIDE),
        );
    }
    // The hall clock's glass door, shut on what is inside, or swung open.
    {
        let ck = house.fix.clock;
        let open: f32 = if g.has(F_CLOCK) { 1.7 } else { 0.0 };
        let hinge = v3(ck.x + 0.18, 0.42, ck.z + 0.165);
        let dir = v3(open.sin(), 0.0, -open.cos());
        let nrm = v3(-dir.z, 0.0, dir.x);
        let frame = mtl(tex::WOOD, [0.5, 0.42, 0.36]).density(2.0).room(HALL);
        let w = 0.33;
        for (u0, u1, y0, y1) in [
            (0.0, 0.03, 0.0, 1.02),
            (w - 0.03, w, 0.0, 1.02),
            (0.0, w, 0.0, 0.04),
            (0.0, w, 0.98, 1.02),
        ] {
            m.obox(
                hinge
                    .add(dir.scale((u0 + u1) * 0.5))
                    .add(v3(0.0, (y0 + y1) * 0.5, 0.0)),
                dir.scale((u1 - u0) * 0.5),
                v3(0.0, (y1 - y0) * 0.5, 0.0),
                nrm.scale(0.012),
                frame,
            );
        }
        // A plain wooden door with a round window where the bob swings.
        let panel = mtl(tex::WOOD, [0.36, 0.2, 0.12]).density(2.5).room(HALL);
        let mid = hinge.add(dir.scale(w * 0.5));
        let (ly, lr) = (0.6f32, 0.075f32);
        for (y0, y1) in [(0.04f32, ly - lr), (ly + lr, 0.98)] {
            m.obox(
                mid.add(v3(0.0, (y0 + y1) * 0.5, 0.0)),
                dir.scale(w * 0.5 - 0.03),
                v3(0.0, (y1 - y0) * 0.5, 0.0),
                nrm.scale(0.006),
                panel,
            );
        }
        for s in [-1.0f32, 1.0] {
            m.obox(
                mid.add(dir.scale(s * (lr + (w * 0.5 - 0.03 - lr) * 0.5)))
                    .add(v3(0.0, ly, 0.0)),
                dir.scale((w * 0.5 - 0.03 - lr) * 0.5),
                v3(0.0, lr, 0.0),
                nrm.scale(0.006),
                panel,
            );
        }
        let lc = mid.add(v3(0.0, ly, 0.0));
        m.prism(
            lc.sub(nrm.scale(0.008)),
            lc.add(nrm.scale(0.008)),
            lr + 0.012,
            lr + 0.012,
            16,
            BRASS.room(HALL),
        );
        m.prism(
            lc.sub(nrm.scale(0.01)),
            lc.add(nrm.scale(0.01)),
            lr,
            lr,
            16,
            mtl(tex::GLASS, [0.3, 0.32, 0.3]).room(HALL),
        );
    }
    // The family in the gallery, a brass plate under each.
    {
        let sc = g.safe_code;
        let decoy = (sc[0] + sc[1] + sc[2]) % 9 + 1;
        let plates: [(f32, f32, f32, &str, &str, u8); 4] = [
            (16.9, 4.04, 1.0, "ROSE WREN", "HIS GIRL", sc[2]),
            (20.9, 4.04, 1.0, "ELIAS WREN", "THE MASTER", decoy),
            (17.4, 3.99, -1.0, "ADA WREN", "HIS MOTHER", sc[0]),
            (20.6, 3.99, -1.0, "MARGARET WREN", "HIS WIFE", sc[1]),
        ];
        let brass = mtl(tex::FLAT, [0.5, 0.38, 0.17]).glow(0.02).room(GALLERY);
        let rim = mtl(tex::FLAT, [0.3, 0.22, 0.1]).room(GALLERY);
        let ink = mtl(tex::FLAT, [0.04, 0.03, 0.02]).room(GALLERY);
        for (x, y, side, name, role, n) in plates {
            let face = if side > 0.0 { 0.08 } else { 5.92 };
            let fz = face + side * 0.012;
            m.cuboid(
                v3(x - 0.38, y - 0.01, (fz - side * 0.004).min(face)),
                v3(x + 0.38, y + 0.29, (fz - side * 0.004).max(face)),
                rim,
            );
            m.cuboid(
                v3(x - 0.36, y, fz.min(face)),
                v3(x + 0.36, y + 0.28, fz.max(face)),
                brass,
            );
            let px = 0.009;
            let number = alloc::format!("NO. {}", n);
            for (k, text) in [name, role, number.as_str()].iter().enumerate() {
                let w = (text.len() * 6 - 1) as f32 * px;
                crate::manor::letters(
                    m,
                    text,
                    v3(x - side * w * 0.5, y + 0.25 - k as f32 * 0.085, fz),
                    v3(side * px, 0.0, 0.0),
                    v3(0.0, -px, 0.0),
                    &ink,
                );
            }
        }
    }
    // The hour cut in her coffin's lid.
    {
        let text = alloc::format!("AT {} O'CLOCK", g.death_hour);
        let px = 0.011;
        let w = (text.len() * 6 - 1) as f32 * px;
        crate::manor::letters(
            m,
            &text,
            v3(-8.05 - w * 0.5, -2.293, 6.38),
            v3(px, 0.0, 0.0),
            v3(0.0, 0.0, px),
            &mtl(tex::FLAT, [0.03, 0.03, 0.03]).room(CRYPT),
        );
    }
    // Her doll, back in her bed.
    if g.has(F_DOLLBED) {
        let s = m.verts();
        let mut d = Mesh::new();
        doll_model(&mut d);
        m.place(&d, house.fix.cot.add(v3(0.0, -0.12, 0.0)), 0.0);
        m.set_room(s, NURSERY);
    }
}

/// Rose's rag doll: a soft body, a stitched face, button eyes, a dress.
pub fn doll_model(m: &mut Mesh) {
    let cloth = mtl(tex::FABRIC, [0.7, 0.62, 0.6]).density(4.0);
    let dress = mtl(tex::FABRIC, [0.42, 0.5, 0.62]).density(4.0);
    let face = mtl(tex::FABRIC, [0.86, 0.8, 0.72]).density(4.0);
    let hair = mtl(tex::FABRIC, [0.3, 0.18, 0.1]).density(6.0);
    // Laid on her back, head toward -z.
    m.lathe(
        v3(0.0, 0.03, 0.02),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 0.0, -1.0),
        v3(0.0, 1.0, 0.0),
        &[
            (0.0, 0.0, 0.0, 0.0),
            (0.01, 0.06, 0.03, 0.0),
            (0.08, 0.055, 0.03, 0.0),
            (0.12, 0.04, 0.025, 0.0),
            (0.13, 0.0, 0.0, 0.0),
        ],
        10,
        &|_, _| 0.0,
        dress,
    );
    let head = v3(0.0, 0.035, -0.15);
    m.lathe(
        head.add(v3(0.0, 0.0, 0.045)),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 0.0, -1.0),
        v3(0.0, 1.0, 0.0),
        &[
            (0.0, 0.0, 0.0, 0.0),
            (0.015, 0.035, 0.032, 0.0),
            (0.045, 0.045, 0.04, 0.0),
            (0.075, 0.035, 0.032, 0.0),
            (0.09, 0.0, 0.0, 0.0),
        ],
        10,
        &|_, _| 0.0,
        face,
    );
    m.cuboid(
        head.add(v3(-0.045, 0.0, -0.05)),
        head.add(v3(0.045, 0.03, 0.0)),
        hair,
    );
    for s in [-1.0f32, 1.0] {
        // Button eyes, one hanging by a thread.
        let e = head.add(v3(s * 0.016, 0.042, 0.0));
        m.prism(e, e.add(v3(0.0, 0.006, 0.0)), 0.008, 0.008, 6, BLACK);
        // Arms and legs, limp.
        m.tube(
            v3(s * 0.05, 0.03, -0.06),
            v3(s * 0.09, 0.02, 0.02),
            0.014,
            0.012,
            6,
            v3(0.0, 1.0, 0.0),
            cloth,
        );
        m.tube(
            v3(s * 0.025, 0.025, 0.0),
            v3(s * 0.035, 0.02, 0.12),
            0.016,
            0.013,
            6,
            v3(0.0, 1.0, 0.0),
            cloth,
        );
    }
    // A stitched mouth.
    m.cuboid(
        head.add(v3(-0.012, 0.043, 0.022)),
        head.add(v3(0.012, 0.046, 0.025)),
        mtl(tex::FLAT, [0.4, 0.1, 0.1]),
    );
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

/// The manor's doors that are not doors: the bricked arch, the iron gate,
/// the bookcase, the chapel's oak, the greenhouse glass, the barred back
/// door. Draws it and says so, or leaves it to the plain door.
fn odd_door(
    m: &mut Mesh,
    house: &House,
    g: &Game,
    i: usize,
    d: &DoorDef,
    open: f32,
    room: u8,
) -> bool {
    let iron = mtl(tex::METAL, [0.15, 0.15, 0.16]).density(2.0);
    if i == D_CART as usize {
        // Two heavy leaves of tarred planks on strap hinges, a diagonal
        // brace on each, swinging in toward the grounds.
        let th = open * 1.45;
        let (sn, cs) = th.sin_cos();
        let half = d.w * 0.5;
        let wood = mtl(tex::BOARDS, [0.34, 0.27, 0.2])
            .density(2.0)
            .room(OUTSIDE);
        let strap = iron.room(OUTSIDE);
        for (hinge, dir) in [
            (d.hinge, v3(-sn, 0.0, cs)),
            (d.hinge.add(d.along.scale(d.w)), v3(-sn, 0.0, -cs)),
        ] {
            let n = v3(dir.z, 0.0, -dir.x);
            let boards = 6;
            for k in 0..boards {
                let u0 = 0.02 + k as f32 * (half - 0.04) / boards as f32;
                let u1 = u0 + (half - 0.04) / boards as f32 - 0.012;
                let top = 2.45 - (k as f32 * 1.7).sin().abs() * 0.06;
                m.obox(
                    hinge
                        .add(dir.scale((u0 + u1) * 0.5))
                        .add(v3(0.0, 0.05 + top * 0.5, 0.0)),
                    dir.scale((u1 - u0) * 0.5),
                    v3(0.0, top * 0.5, 0.0),
                    n.scale(0.035),
                    wood,
                );
            }
            // Ledges top and bottom, a brace between, on the inner face.
            for y in [0.35f32, 2.15] {
                m.obox(
                    hinge.add(dir.scale(half * 0.5)).add(v3(0.0, y, 0.0)),
                    dir.scale(half * 0.5 - 0.03),
                    v3(0.0, 0.09, 0.0),
                    n.scale(0.03),
                    wood,
                );
            }
            let a = hinge.add(dir.scale(0.12)).add(v3(0.0, 0.45, 0.0));
            let b = hinge.add(dir.scale(half - 0.12)).add(v3(0.0, 2.05, 0.0));
            m.tube(a, b, 0.05, 0.05, 4, n, wood);
            for y in [0.5f32, 2.0] {
                m.obox(
                    hinge.add(dir.scale(0.4)).add(v3(0.0, y, 0.0)),
                    dir.scale(0.4),
                    v3(0.0, 0.03, 0.0),
                    n.scale(0.045),
                    strap,
                );
            }
        }
        // The chain the levers draw, across the leaves while it is shut.
        if !g.has(F_LEVERS) {
            let c = d.hinge.add(d.along.scale(half)).add(v3(-0.06, 1.3, 0.0));
            for k in 0..8 {
                let z = c.z - 0.5 + k as f32 * 0.13;
                m.prism(
                    v3(c.x, c.y + (k as f32 * 0.9).sin() * 0.02, z),
                    v3(c.x, c.y + (k as f32 * 0.9).sin() * 0.02, z + 0.11),
                    0.025,
                    0.025,
                    6,
                    strap,
                );
            }
            m.cuboid(
                c.add(v3(-0.06, -0.1, -0.07)),
                c.add(v3(0.0, 0.08, 0.07)),
                mtl(tex::RUST, [0.6, 0.45, 0.3]).density(4.0).room(OUTSIDE),
            );
        }
        let _ = (house, room);
        return true;
    }
    if i == D_TUNNEL as usize {
        let n = v3(d.along.z, 0.0, -d.along.x);
        if !g.has(F_TUNNEL) {
            // New bricks, redder than the old, mortar slopped between.
            let a = d.hinge.sub(n.scale(0.07));
            let b = d
                .hinge
                .add(d.along.scale(d.w))
                .add(n.scale(0.07))
                .add(v3(0.0, d.h, 0.0));
            let lo = v3(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z));
            let hi = v3(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z));
            m.cuboid(
                lo,
                hi,
                mtl(tex::BRICK, [0.7, 0.38, 0.3])
                    .density(1.6)
                    .room(BASEMENT),
            );
            for k in 0..6 {
                let y = d.hinge.y + 0.15 + k as f32 * 0.32;
                let p = d
                    .hinge
                    .add(d.along.scale(0.1 + (k % 3) as f32 * 0.3))
                    .add(v3(0.0, y - d.hinge.y, 0.0));
                m.cuboid(
                    p.sub(n.scale(0.09)).sub(v3(0.0, 0.02, 0.0)),
                    p.add(d.along.scale(0.25))
                        .sub(n.scale(0.075))
                        .add(v3(0.0, 0.02, 0.0)),
                    mtl(tex::PLASTER, [0.75, 0.72, 0.64]).room(BASEMENT),
                );
            }
        } else {
            // What is left of them, kicked to the sides.
            let mut r = Rng::new(31);
            for _ in 0..14 {
                let p = d
                    .hinge
                    .add(d.along.scale(r.f() * d.w))
                    .add(n.scale(r.s() * 0.9));
                let sz = v3(0.11, 0.035, 0.055);
                m.cuboid(
                    p.sub(sz),
                    p.add(sz).add(v3(0.0, 0.04, 0.0)),
                    mtl(tex::BRICK, [0.62, 0.34, 0.28]).density(6.0).room(room),
                );
            }
        }
        return true;
    }
    if i == D_GATE as usize {
        // Two iron leaves on the posts, swinging in toward the house.
        let th = open * 1.55;
        let (sn, cs) = th.sin_cos();
        let half = d.w * 0.5;
        for (hinge, dir) in [
            (d.hinge, v3(cs * d.along.x, 0.0, -sn)),
            (
                d.hinge.add(d.along.scale(d.w)),
                v3(-cs * d.along.x, 0.0, -sn),
            ),
        ] {
            let bars = 12;
            for k in 0..=bars {
                let u = 0.05 + k as f32 / bars as f32 * (half - 0.1);
                let p = hinge.add(dir.scale(u));
                let top = 2.55 + (k as f32 / bars as f32 * PI).sin() * 0.25;
                m.prism(
                    p,
                    p.add(v3(0.0, top, 0.0)),
                    0.016,
                    0.016,
                    5,
                    iron.room(OUTSIDE),
                );
                m.prism(
                    p.add(v3(0.0, top, 0.0)),
                    p.add(v3(0.0, top + 0.16, 0.0)),
                    0.03,
                    0.0,
                    4,
                    iron.room(OUTSIDE),
                );
            }
            for y in [0.25f32, 1.25, 2.4] {
                m.tube(
                    hinge.add(v3(0.0, y, 0.0)),
                    hinge.add(dir.scale(half - 0.03)).add(v3(0.0, y, 0.0)),
                    0.025,
                    0.025,
                    5,
                    v3(0.0, 1.0, 0.0),
                    iron.room(OUTSIDE),
                );
            }
            // Scrollwork between the lower rails.
            for k in 0..3 {
                let p = hinge
                    .add(dir.scale(0.4 + k as f32 * 0.6))
                    .add(v3(0.0, 0.75, 0.0));
                let mut prev = p;
                for j in 1..=8 {
                    let a = j as f32 / 8.0 * PI * 1.6;
                    let q =
                        p.add(dir.scale(a.sin() * 0.2))
                            .add(v3(0.0, (1.0 - a.cos()) * 0.2, 0.0));
                    m.tube(
                        prev,
                        q,
                        0.012,
                        0.012,
                        4,
                        v3(0.0, 0.0, 1.0),
                        iron.room(OUTSIDE),
                    );
                    prev = q;
                }
            }
        }
        // The chain and the lock where the leaves meet, gone once open.
        if !g.has(F_GATE) {
            let c = d.hinge.add(d.along.scale(half)).add(v3(0.0, 1.25, 0.0));
            m.cuboid(
                c.add(v3(-0.09, -0.12, -0.05)),
                c.add(v3(0.09, 0.08, 0.05)),
                mtl(tex::METAL, [0.5, 0.42, 0.24])
                    .density(3.0)
                    .room(OUTSIDE),
            );
        }
        return true;
    }
    let (c, ax, ay, az) = door_box(d, open);
    let n = az.norm();
    if i == D_BOOKCASE as usize {
        // A bookcase, books and all, that swings on a hidden pin.
        let wood = mtl(tex::WOOD, [0.36, 0.25, 0.17]).density(2.0).room(room);
        m.obox(c, ax, ay, az.scale(5.0), wood);
        let mut r = Rng::new(77);
        for shelf in 0..5 {
            let y = -ay.y + 0.12 + shelf as f32 * (ay.y * 2.0 - 0.2) / 5.0;
            for side in [-1.0f32, 1.0] {
                let face = c.add(n.scale(side * 0.125)).add(v3(0.0, y, 0.0));
                m.obox(face, ax, v3(0.0, 0.012, 0.0), n.scale(0.06), wood);
                let mut x = -0.92;
                while x < 0.9 {
                    let bw = 0.035 + r.f() * 0.04;
                    let bh = 0.18 + r.f() * 0.12;
                    let col = [
                        [0.4f32, 0.12, 0.1],
                        [0.15, 0.22, 0.3],
                        [0.3, 0.28, 0.16],
                        [0.18, 0.25, 0.15],
                    ][r.below(4)];
                    m.obox(
                        face.add(ax.scale(x + bw))
                            .add(v3(0.0, bh * 0.5 + 0.012, 0.0)),
                        ax.norm().scale(bw * 0.9),
                        v3(0.0, bh * 0.5, 0.0),
                        n.scale(0.05),
                        mtl(tex::FABRIC, col).density(3.0).room(room),
                    );
                    x += bw * 2.0 + 0.005;
                }
            }
        }
        return true;
    }
    if i == D_CHAPEL as usize {
        // Oak planks, black iron straps.
        let oak = mtl(tex::BOARDS, [0.42, 0.3, 0.2]).density(1.2).room(room);
        m.obox(c, ax, ay, az.scale(2.4), oak);
        for y in [-0.75f32, 0.0, 0.75] {
            m.obox(
                c.add(v3(0.0, y * ay.y, 0.0)),
                ax.scale(0.96),
                v3(0.0, 0.035, 0.0),
                az.scale(2.8),
                iron.room(room),
            );
        }
        m.prism(
            c.add(ax.scale(0.75)).add(n.scale(0.09)),
            c.add(ax.scale(0.75)).add(n.scale(0.12)),
            0.07,
            0.07,
            10,
            iron.room(room),
        );
        return true;
    }
    if i == D_GREENHOUSE as usize {
        // A glass door in a thin iron frame.
        let glass = mtl(tex::GLASS, [0.45, 0.55, 0.6]).glow(0.25).room(room);
        m.obox(c, ax.scale(0.9), ay.scale(0.92), az.scale(0.3), glass);
        for (u, v) in [(1.0f32, 0.0f32), (-1.0, 0.0)] {
            m.obox(
                c.add(ax.scale(u * 0.95)),
                ax.scale(0.05),
                ay,
                az.scale(1.2),
                iron.room(room),
            );
            let _ = v;
        }
        for y in [-1.0f32, 0.0, 1.0] {
            m.obox(
                c.add(ay.scale(y * 0.96)),
                ax,
                v3(0.0, 0.03, 0.0),
                az.scale(1.2),
                iron.room(room),
            );
        }
        return true;
    }
    if i == D_BACKDOOR as usize && !g.has(F_BACKBAR) {
        // The bar across it, on the yard side, in its two iron cradles.
        let out = v3(0.0, 0.0, 1.0);
        let mid = d
            .hinge
            .add(d.along.scale(d.w * 0.5))
            .add(v3(0.0, 1.05, 0.0))
            .add(out.scale(0.14));
        m.obox(
            mid,
            d.along.scale(d.w * 0.62),
            v3(0.0, 0.07, 0.0),
            out.scale(0.05),
            mtl(tex::WOOD, [0.35, 0.28, 0.2]).density(2.0).room(OUTSIDE),
        );
        for sx in [-1.0f32, 1.0] {
            let p = mid.add(d.along.scale(sx * d.w * 0.55));
            m.obox(
                p,
                d.along.scale(0.04),
                v3(0.0, 0.11, 0.0),
                out.scale(0.07),
                iron.room(OUTSIDE),
            );
        }
        let _ = house;
        return false;
    }
    false
}

pub struct Looks {
    /// Each lamp's brightness now, 0..1.
    pub lamps: alloc::vec::Vec<f32>,
    pub time: f32,
    /// Doors drawn standing open this much whatever the game says (the
    /// story's stills).
    pub doors: alloc::vec::Vec<(usize, f32)>,
    /// The things lying about and the notes (not in the story's past).
    pub things: bool,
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
        let open = looks
            .doors
            .iter()
            .find(|o| o.0 == i)
            .map(|o| o.1)
            .unwrap_or_else(|| g.door_open.get(i).copied().unwrap_or(0.0));
        if odd_door(m, house, g, i, d, open, room) {
            continue;
        }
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
    // The tin box on the garage bench, and the flare gun's bed in it.
    {
        let b = house.fix.flare_box;
        let tin = mtl(tex::METAL, [0.3, 0.38, 0.3]).density(4.0).room(GARAGE);
        m.cuboid(
            v3(b.x - 0.16, b.y, b.z - 0.11),
            v3(b.x + 0.16, b.y + 0.012, b.z + 0.11),
            tin,
        );
        for (x0, z0, x1, z1) in [
            (-0.16, -0.11, 0.16, -0.1),
            (-0.16, 0.1, 0.16, 0.11),
            (-0.16, -0.11, -0.15, 0.11),
            (0.15, -0.11, 0.16, 0.11),
        ] {
            m.cuboid(
                v3(b.x + x0, b.y, b.z + z0),
                v3(b.x + x1, b.y + 0.09, b.z + z1),
                tin,
            );
        }
        let open: f32 = if g.has(F_FLAREBOX) { 1.75 } else { 0.0 };
        let (so, co) = open.sin_cos();
        let hinge = v3(b.x, b.y + 0.09, b.z - 0.11);
        let depth = v3(0.0, so * 0.22, co * 0.22);
        m.obox(
            hinge.add(depth.scale(0.5)),
            v3(0.165, 0.0, 0.0),
            depth.scale(0.5),
            v3(0.0, co, -so).scale(0.008),
            tin,
        );
        if !g.has(F_FLAREBOX) {
            m.cuboid(
                v3(b.x - 0.02, b.y + 0.03, b.z + 0.112),
                v3(b.x + 0.02, b.y + 0.075, b.z + 0.125),
                BRASS.room(GARAGE),
            );
        }
    }
    // A spent flare, burning red where it fell.
    if let Some((p, left)) = g.flare_burn {
        let r = room_of(p);
        let k = (left / 4.0).min(1.0);
        m.prism(
            p.add(v3(-0.06, 0.0, 0.0)),
            p.add(v3(0.06, 0.02, 0.03)),
            0.018,
            0.018,
            8,
            mtl(tex::FLAT, [0.6, 0.06, 0.04]).room(r),
        );
        let fl = 0.8 + 0.2 * (t * 31.0).sin();
        m.prism(
            p.add(v3(0.06, 0.02, 0.03)),
            p.add(v3(0.075, 0.025, 0.035)),
            0.02 * fl,
            0.006,
            8,
            mtl(tex::FLAT, [1.0, 0.35, 0.2]).glow(6.0 * k).room(r),
        );
    }
    // Things lying about.
    for it in &g.items {
        if it.holder != 0 || it.gone || !looks.things {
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
        if !looks.things {
            break;
        }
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
    // The clock's pendulum: still since the night she died, swinging
    // again once its hands are set to her hour; and its hands.
    {
        let ck = house.fix.clock;
        let going = g.has(F_CLOCK);
        let sw = if going { (t * PI).sin() * 0.16 } else { 0.05 };
        let top = ck.add(v3(0.1, 1.42, 0.0));
        let bob = top.add(v3(0.0, -0.8 * sw.cos(), 0.8 * sw.sin()));
        let face = ck.add(v3(0.2075, 1.74, 0.0));
        let (hour, minute) = if going {
            (g.death_hour as f32, (t / 60.0) % 1.0)
        } else {
            (((g.death_hour as u32 + 5) % 12 + 1) as f32, 0.62)
        };
        for (turn, len, wd) in [
            ((hour + minute) / 12.0, 0.09f32, 0.009f32),
            (minute, 0.14, 0.006),
        ] {
            let a = turn * core::f32::consts::TAU;
            let tip = face.add(v3(0.0, a.cos() * len, -a.sin() * len));
            limb(
                m,
                face,
                tip,
                wd,
                wd * 0.6,
                v3(1.0, 0.0, 0.0),
                BLACK.room(HALL),
            );
        }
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
    // The gate's numbers, scratched into the attic's round window.
    {
        let c = house.fix.attic_scratch;
        let gc = g.gate_code;
        let digits = alloc::format!("{} {} {} {}", gc[0], gc[1], gc[2], gc[3]);
        let px = 0.02;
        let scratch = mtl(tex::FLAT, [0.75, 0.78, 0.85]).glow(0.25).room(ATTIC);
        for (text, y) in [("GATE", 0.3f32), (digits.as_str(), 0.14)] {
            let w = (text.len() * 6 - 1) as f32 * px;
            crate::manor::letters(
                m,
                text,
                v3(c.x + 0.04, c.y + y, c.z + w * 0.5),
                v3(0.0, 0.0, -px),
                v3(0.0, -px, 0.0),
                &scratch,
            );
        }
    }
    puzzles(m, house, g, t);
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
            && l.room != crate::house::OUTSIDE
        {
            // Up to the ceiling of the room it hangs in, not the floor above.
            let ceiling = if l.room == crate::house::CHAPEL {
                4.2
            } else {
                LEVEL_Y[crate::house::level_of(l.pos.y - 1.2)] + WALL_H
            };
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
    /// 0 standing, 1 flat on his back (a flare).
    pub fall: f32,
    /// 0 to 1: hands to his face, head back (the spray).
    pub reel: f32,
    /// 0 to 1: stood listening, head over, a hand cupped (the music box).
    pub listen: f32,
    /// Leaning out sideways round a door frame, metres at the head (his
    /// right positive).
    pub peek: f32,
    /// His left hand round a door frame: wrist, elbow, the way the
    /// fingers lie, and the way the palm faces.
    pub grip: Option<(V3, V3, V3, V3)>,
}

/// The Keeper (see keeper.rs).
pub fn keeper(m: &mut Mesh, pos: V3, yaw: f32, pose: Pose, room: u8) {
    crate::keeper::keeper(m, pos, yaw, pose, room);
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
            fall: 0.0,
            reel: 0.0,
            listen: 0.0,
            peek: 0.0,
            grip: None,
        },
        room,
    );
    let _ = FRAC_PI_2;
}
