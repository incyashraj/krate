// The people in the house: how each one chose to look, and their body,
// built again each frame from where they stand and how fast they move.
//
// A body is a handful of smooth shells (lathe rings round a bone), posed
// by two-bone reach for the legs and arms, so feet land where the walk
// puts them and knees bend the right way when crouching.
use crate::game::PlayerPub;
use crate::math::*;
use crate::mesh::*;
use crate::tex;
use alloc::string::String;
use core::f32::consts::{PI, TAU};
use krate::prelude::*;

/// How someone looks. Each field indexes one of the lists below; the
/// whole thing travels as nine digits after an `L` (eight from a copy
/// older than the body row, which still reads).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Look {
    pub skin: u8,
    pub hair: u8,
    pub hair_col: u8,
    pub top: u8,
    pub top_col: u8,
    pub legs: u8,
    pub hat: u8,
    pub glasses: u8,
    /// 0 a man's body, 1 a woman's.
    pub body: u8,
}

pub const SKINS: [(&str, [f32; 3]); 6] = [
    ("FAIR", [0.93, 0.76, 0.66]),
    ("LIGHT", [0.86, 0.66, 0.53]),
    ("OLIVE", [0.74, 0.56, 0.41]),
    ("TAN", [0.62, 0.43, 0.3]),
    ("BROWN", [0.45, 0.3, 0.2]),
    ("DEEP", [0.29, 0.19, 0.13]),
];

pub const HAIR_SHORT: u8 = 0;
pub const HAIR_CROP: u8 = 1;
pub const HAIR_LONG: u8 = 2;
pub const HAIR_TIED: u8 = 3;
pub const HAIR_CURLS: u8 = 4;
pub const HAIR_NONE: u8 = 5;
pub const HAIRS: [&str; 6] = ["SHORT", "CROPPED", "LONG", "BUNS", "BEARD", "SHAVED"];

pub const HAIR_COLS: [(&str, [f32; 3]); 7] = [
    ("BLACK", [0.035, 0.03, 0.028]),
    ("DARK BROWN", [0.1, 0.065, 0.04]),
    ("BROWN", [0.22, 0.13, 0.07]),
    ("RED", [0.42, 0.15, 0.06]),
    ("BLONDE", [0.66, 0.5, 0.27]),
    ("GREY", [0.42, 0.41, 0.4]),
    ("WHITE", [0.78, 0.76, 0.72]),
];

pub const TOP_HOODIE: u8 = 0;
pub const TOP_RAINCOAT: u8 = 1;
pub const TOP_JUMPER: u8 = 2;
pub const TOP_JACKET: u8 = 3;
pub const TOPS: [&str; 4] = ["HOODIE", "RAINCOAT", "JUMPER", "JACKET"];

pub const COLOURS: [(&str, [f32; 3]); 8] = [
    ("RED", [0.46, 0.08, 0.07]),
    ("NAVY", [0.08, 0.12, 0.27]),
    ("GREEN", [0.13, 0.27, 0.13]),
    ("MUSTARD", [0.58, 0.42, 0.1]),
    ("GREY", [0.33, 0.33, 0.34]),
    ("BLACK", [0.05, 0.05, 0.055]),
    ("CREAM", [0.74, 0.69, 0.58]),
    ("PLUM", [0.3, 0.1, 0.26]),
];

pub const LEGS: [(&str, [f32; 3]); 6] = [
    ("JEANS", [0.15, 0.2, 0.33]),
    ("BLACK", [0.05, 0.05, 0.06]),
    ("KHAKI", [0.44, 0.39, 0.26]),
    ("GREY", [0.28, 0.28, 0.3]),
    ("CORDS", [0.3, 0.18, 0.1]),
    ("OLIVE", [0.2, 0.23, 0.12]),
];

pub const HAT_NONE: u8 = 0;
pub const HAT_BEANIE: u8 = 1;
pub const HAT_CAP: u8 = 2;
pub const HAT_FLAT: u8 = 3;
pub const HATS: [&str; 4] = ["NONE", "BEANIE", "CAP", "FLAT CAP"];

pub const GLASSES: [&str; 3] = ["NONE", "ROUND", "SQUARE"];

pub const BODIES: [&str; 2] = ["MAN", "WOMAN"];

/// The rows of the character screen: name, how many choices. BODY came
/// last, so the first eight digits of a look mean what they always did.
pub const ROWS: [(&str, u8); 9] = [
    ("SKIN", SKINS.len() as u8),
    ("HAIR", HAIRS.len() as u8),
    ("HAIR COLOUR", HAIR_COLS.len() as u8),
    ("TOP", TOPS.len() as u8),
    ("TOP COLOUR", COLOURS.len() as u8),
    ("TROUSERS", LEGS.len() as u8),
    ("HAT", HATS.len() as u8),
    ("GLASSES", GLASSES.len() as u8),
    ("BODY", BODIES.len() as u8),
];

impl Look {
    pub const DEFAULT: Look = Look {
        skin: 1,
        hair: HAIR_SHORT,
        hair_col: 1,
        top: TOP_JUMPER,
        top_col: 1,
        legs: 0,
        hat: HAT_NONE,
        glasses: 0,
        body: 0,
    };

    /// Someone whose machine sent no look (an older copy): told apart by
    /// their seat.
    pub fn for_seat(q: usize) -> Look {
        let mut l = Look::DEFAULT;
        l.top_col = [0u8, 1, 2, 3][q % 4];
        l.top = [TOP_RAINCOAT, TOP_HOODIE, TOP_JUMPER, TOP_JACKET][q % 4];
        l.skin = [1u8, 3, 4, 0][q % 4];
        l.hair_col = [1u8, 0, 2, 4][q % 4];
        l.body = [0u8, 1, 0, 1][q % 4];
        l.hair = [HAIR_SHORT, HAIR_LONG, HAIR_CROP, HAIR_TIED][q % 4];
        l
    }

    /// A first look for someone new, from any number.
    pub fn random(seed: u64) -> Look {
        let mut s = seed ^ 0x9e37_79b9_7f4a_7c15;
        let mut next = |n: u8| -> u8 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n as u64) as u8
        };
        let body = next(2);
        let hair = if body == 1 {
            [HAIR_LONG, HAIR_TIED, HAIR_CROP, HAIR_LONG][next(4) as usize]
        } else {
            [HAIR_SHORT, HAIR_CROP, HAIR_CURLS, HAIR_SHORT, HAIR_NONE][next(5) as usize]
        };
        let mut l = Look {
            skin: next(6),
            hair,
            hair_col: next(5),
            top: next(4),
            top_col: next(8),
            legs: next(6),
            hat: 0,
            glasses: 0,
            body,
        };
        if next(4) == 0 {
            l.hat = 1 + next(3);
        }
        if next(3) == 0 {
            l.glasses = 1 + next(2);
        }
        l
    }

    pub fn get(&self, row: usize) -> u8 {
        [
            self.skin,
            self.hair,
            self.hair_col,
            self.top,
            self.top_col,
            self.legs,
            self.hat,
            self.glasses,
            self.body,
        ][row]
    }

    pub fn set(&mut self, row: usize, v: u8) {
        let n = ROWS[row].1;
        let v = v % n;
        match row {
            0 => self.skin = v,
            1 => self.hair = v,
            2 => self.hair_col = v,
            3 => self.top = v,
            4 => self.top_col = v,
            5 => self.legs = v,
            6 => self.hat = v,
            7 => self.glasses = v,
            _ => self.body = v,
        }
    }

    /// Step one row forward (or back) through its choices.
    pub fn step(&mut self, row: usize, back: bool) {
        let n = ROWS[row].1;
        let v = self.get(row);
        self.set(row, if back { (v + n - 1) % n } else { (v + 1) % n });
    }

    pub fn value_name(&self, row: usize) -> &'static str {
        let v = self.get(row) as usize;
        match row {
            0 => SKINS[v].0,
            1 => HAIRS[v],
            2 => HAIR_COLS[v].0,
            3 => TOPS[v],
            4 => COLOURS[v].0,
            5 => LEGS[v].0,
            6 => HATS[v],
            7 => GLASSES[v],
            _ => BODIES[v],
        }
    }

    /// The longest name a row can show, so every row is laid out for it.
    pub fn longest_value(row: usize) -> &'static str {
        let names: &[&'static str] = match row {
            0 => &["LIGHT", "BROWN"],
            1 => &HAIRS,
            2 => &["DARK BROWN"],
            3 => &TOPS,
            4 => &["MUSTARD"],
            5 => &["KHAKI", "OLIVE"],
            6 => &HATS,
            7 => &GLASSES,
            _ => &BODIES,
        };
        names.iter().copied().max_by_key(|n| n.len()).unwrap_or("")
    }

    /// `L` and nine digits.
    pub fn token(&self) -> String {
        let mut s = String::from("L");
        for r in 0..ROWS.len() {
            s.push((b'0' + self.get(r)) as char);
        }
        s
    }

    pub fn parse(t: &str) -> Option<Look> {
        let d = t.strip_prefix('L')?.as_bytes();
        if d.len() != ROWS.len() && d.len() != ROWS.len() - 1 {
            return None;
        }
        let mut l = Look::DEFAULT;
        // From a copy before the body row: long hair or buns, a woman.
        if d.len() == ROWS.len() - 1 {
            l.body = matches!(d.get(1), Some(b'2') | Some(b'3')) as u8;
        }
        for (r, b) in d.iter().enumerate() {
            if !b.is_ascii_digit() || b - b'0' >= ROWS[r].1 {
                return None;
            }
            l.set(r, b - b'0');
        }
        Some(l)
    }
}

// ---- building the body ------------------------------------------------------------

/// Two vectors square to `axis`, the second `axis × first`, the way lathe
/// wants them (so its faces point out).
pub(crate) fn frame(axis: V3, hint: V3) -> (V3, V3) {
    let mut r = hint.sub(axis.scale(hint.dot(axis)));
    if r.len() < 1e-3 {
        r = if axis.y.abs() > 0.9 {
            v3(1.0, 0.0, 0.0)
        } else {
            v3(0.0, 1.0, 0.0)
        };
        r = r.sub(axis.scale(r.dot(axis)));
    }
    let r = r.norm();
    (r, axis.cross(r).norm())
}

/// Where the middle joint sits when a two-bone limb reaches from `a` to
/// `c`: knees bend toward `bend`, elbows too.
pub(crate) fn reach(a: V3, c: V3, l1: f32, l2: f32, bend: V3) -> V3 {
    let d = c.sub(a);
    let dl = d.len().clamp(0.02, (l1 + l2) * 0.999);
    let dn = d.norm();
    let along = (l1 * l1 - l2 * l2 + dl * dl) / (2.0 * dl);
    let up = (l1 * l1 - along * along).max(0.0).sqrt();
    let side = bend.sub(dn.scale(bend.dot(dn)));
    let side = if side.len() < 1e-4 {
        v3(0.0, 0.0, 1.0)
    } else {
        side.norm()
    };
    a.add(dn.scale(along)).add(side.scale(up))
}

/// A smooth shell round the bone a..b. Each ring is (t along the bone 0..1,
/// width, depth, push toward `hint × bone`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn shell(
    m: &mut Mesh,
    a: V3,
    b: V3,
    hint: V3,
    rings: &[(f32, f32, f32, f32)],
    sides: u32,
    wob: &dyn Fn(usize, f32) -> f32,
    mt: Mtl,
) {
    let d = b.sub(a);
    let len = d.len().max(1e-4);
    let axis = d.scale(1.0 / len);
    let (r, f) = frame(axis, hint);
    let mut rs: [(f32, f32, f32, f32); 16] = [(0.0, 0.0, 0.0, 0.0); 16];
    let n = rings.len().min(16);
    for i in 0..n {
        let (t, w, dp, o) = rings[i];
        rs[i] = (t * len, w, dp, o);
    }
    m.lathe(a, r, axis, f, &rs[..n], sides, wob, mt);
}

/// An egg: centre, three half-sizes along (right, up, fwd).
#[allow(clippy::too_many_arguments)]
pub(crate) fn egg(
    m: &mut Mesh,
    c: V3,
    right: V3,
    up: V3,
    fwd: V3,
    size: (f32, f32, f32),
    bands: usize,
    sides: u32,
    mt: Mtl,
) {
    let mut rs: [(f32, f32, f32, f32); 12] = [(0.0, 0.0, 0.0, 0.0); 12];
    let n = bands.clamp(2, 11) + 1;
    for (i, r) in rs.iter_mut().enumerate().take(n) {
        let a = PI * i as f32 / (n - 1) as f32;
        let k = a.sin().max(0.03);
        *r = (-size.1 * a.cos(), size.0 * k, size.2 * k, 0.0);
    }
    m.lathe(c, right, up, fwd, &rs[..n], sides, &|_, _| 0.0, mt);
}

fn cloth(c: [f32; 3], room: u8) -> Mtl {
    mtl(tex::CLOTH, c).density(3.0).room(room)
}

/// Everything that decides the pose, from what the game knows.
pub struct Pose {
    pub pos: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub phase: f32,
    pub stride: f32,
    pub run: bool,
    pub crouch: bool,
    /// Holding the torch out in front.
    pub light: bool,
    pub t: f32,
    /// How fast they are drawn moving, m/s.
    pub speed: f32,
    /// Seconds still down after the Keeper took them.
    pub down: f32,
}

impl Pose {
    pub fn of(p: &PlayerPub, t: f32) -> Pose {
        Pose {
            pos: p.shown,
            yaw: p.shown_yaw,
            pitch: p.pitch,
            phase: p.phase,
            stride: p.stride,
            run: p.run,
            crouch: p.crouch,
            light: p.light,
            t,
            speed: p.speed,
            down: p.down,
        }
    }
}

/// A person, as they chose to look. `fine` is near enough to see fingers
/// and faces; far away the same body is drawn with fewer sides.
pub fn person(m: &mut Mesh, ps: &Pose, look: &Look, room: u8, fine: bool) {
    // The modelled people, when the model and the GPU side are there.
    if crate::people::draw(m, ps, look, room) {
        return;
    }
    let lk = Look {
        skin: look.skin.min(5),
        hair: look.hair.min(5),
        hair_col: look.hair_col.min(6),
        top: look.top.min(3),
        top_col: look.top_col.min(7),
        legs: look.legs.min(5),
        hat: look.hat.min(3),
        glasses: look.glasses.min(2),
        body: look.body.min(1),
    };
    let fwd = look_dir(ps.yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    let ground = ps.pos;
    let at = |x: f32, y: f32, z: f32| {
        ground
            .add(right.scale(x))
            .add(up.scale(y))
            .add(fwd.scale(z))
    };
    let (sb, sl, ss) = if fine { (10u32, 7u32, 5u32) } else { (7, 5, 4) };

    let skin_c = SKINS[lk.skin as usize].1;
    let skin = mtl(tex::SKIN, skin_c).density(2.0).room(room);
    let lip = mtl(
        tex::SKIN,
        [skin_c[0] * 0.78, skin_c[1] * 0.55, skin_c[2] * 0.55],
    )
    .density(4.0)
    .room(room);
    let hair_c = HAIR_COLS[lk.hair_col as usize].1;
    let hair = mtl(tex::HAIR, hair_c).density(6.0).room(room);
    let top_c = COLOURS[lk.top_col as usize].1;
    let top = cloth(top_c, room).density(1.5);
    let top_dark = cloth([top_c[0] * 0.7, top_c[1] * 0.7, top_c[2] * 0.7], room);
    let legs_c = LEGS[lk.legs as usize].1;
    let legs = cloth(legs_c, room).density(2.0);
    let shoe = mtl(tex::CLOTH, [0.07, 0.06, 0.055]).density(5.0).room(room);
    let sole = mtl(tex::FLAT, [0.1, 0.095, 0.09]).room(room);
    let dark = mtl(tex::FLAT, [0.02, 0.018, 0.016]).room(room);

    // ---- the pose
    let s = ps.stride.clamp(0.0, 1.0);
    let crouch = ps.crouch;
    let run = ps.run && !crouch;
    let step = s * if crouch {
        0.16
    } else if run {
        0.4
    } else {
        0.27
    };
    let lift_h = s * if run { 0.17 } else { 0.09 };
    let ph = ps.phase;
    // Lowest as the weight passes over the planted foot, twice a cycle.
    let bob = s * if run { 0.035 } else { 0.02 } * (0.5 + 0.5 * (2.0 * ph).cos());
    let breathe = (ps.t * 1.7).sin() * (1.0 - s);
    let hip_y = if crouch { 0.56 } else { 0.925 } - bob;
    let lean = if crouch {
        0.42
    } else {
        0.04 + s * if run { 0.14 } else { 0.04 }
    };
    let axis = up.scale(lean.cos()).add(fwd.scale(lean.sin()));
    let tfwd = axis.cross(right).norm();
    let sway = right.scale((ph).sin() * 0.012 * s);
    // The pelvis: crotch level, the bottom of the trunk.
    let base = at(0.0, hip_y - 0.09, if crouch { -0.06 } else { 0.0 }).add(sway);

    // ---- legs
    let (thigh, shin) = (0.43, 0.43);
    let mut feet = [V3::default(); 2];
    for (i, side) in [-1.0f32, 1.0].iter().enumerate() {
        let side = *side;
        let lp = ph + if side > 0.0 { 0.0 } else { PI };
        let z = step * lp.sin();
        let lift = lift_h * lp.cos().max(0.0).powf(1.5);
        let stance = if crouch { side * 0.07 + 0.05 } else { 0.0 };
        let hip = base.add(right.scale(side * 0.095)).add(up.scale(0.07));
        let ankle = at(side * 0.105, 0.075 + lift, z + stance);
        let knee = reach(hip, ankle, thigh, shin, fwd.add(right.scale(side * 0.08)));
        feet[i] = ankle;
        // Thigh: full at the top, narrowing to the knee; creases behind it.
        shell(
            m,
            hip.sub(knee.sub(hip).norm().scale(0.04)),
            knee,
            right,
            &[
                (0.0, 0.09, 0.085, 0.0),
                (0.3, 0.083, 0.08, 0.005),
                (0.7, 0.07, 0.068, 0.0),
                (1.0, 0.06, 0.06, 0.0),
                (1.08, 0.058, 0.058, 0.0),
            ],
            sl + 2,
            &|ri, a| if ri >= 3 { 0.05 * (a * 5.0).sin() } else { 0.0 },
            legs,
        );
        // Shin: a calf behind, wider again at the hem over the shoe.
        let hem = ankle.add(up.scale(0.01));
        shell(
            m,
            knee.sub(hem.sub(knee).norm().scale(0.03)),
            hem,
            right,
            &[
                (0.0, 0.06, 0.06, 0.0),
                (0.3, 0.058, 0.064, -0.006),
                (0.75, 0.05, 0.052, 0.0),
                (0.95, 0.056, 0.058, 0.0),
                (1.0, 0.054, 0.056, 0.0),
            ],
            sl + 2,
            &|ri, a| {
                if ri >= 3 {
                    0.08 * (a * 4.0 + 1.0).sin()
                } else {
                    0.0
                }
            },
            legs,
        );
        // The shoe: heel under the ankle, toe ahead, the sole beneath.
        let toe_up = lift * 0.6;
        let sf = fwd.add(up.scale(toe_up)).norm();
        let su = sf.cross(right).scale(-1.0).norm();
        let mid = ankle.add(sf.scale(0.055)).sub(up.scale(0.03));
        egg(
            m,
            mid,
            right,
            sf,
            su.scale(-1.0),
            (0.048, 0.13, 0.05),
            6,
            ss + 2,
            shoe,
        );
        m.obox(
            mid.sub(su.scale(0.035)),
            right.scale(0.043),
            su.scale(0.01),
            sf.scale(0.124),
            sole,
        );
    }

    // ---- the trunk
    let fold = |ri: usize, a: f32, from: usize, k: f32| -> f32 {
        if ri >= from {
            k * ((a * 6.0 + ri as f32 * 1.7).sin() * 0.6 + (a * 11.0).sin() * 0.4)
        } else {
            0.0
        }
    };
    // Trousers up to the waist.
    shell(
        m,
        base.sub(axis.scale(0.02)),
        base.add(axis.scale(0.22)),
        right,
        &[
            (0.0, 0.13, 0.09, 0.0),
            (0.3, 0.158, 0.105, -0.004),
            (0.7, 0.165, 0.11, 0.0),
            (1.0, 0.158, 0.105, 0.005),
        ],
        sb,
        &|_, _| 0.0,
        legs,
    );
    let chest = 1.0 + breathe * 0.012;
    let long = lk.top == TOP_RAINCOAT;
    let hem_t = match lk.top {
        TOP_RAINCOAT => -0.3,
        TOP_JACKET => 0.15,
        _ => 0.12,
    };
    let bulk = match lk.top {
        TOP_RAINCOAT => 1.08,
        TOP_HOODIE => 1.06,
        TOP_JACKET => 1.05,
        _ => 1.0,
    };
    let trunk_len = 0.66;
    let mut rings: [(f32, f32, f32, f32); 12] = [(0.0, 0.0, 0.0, 0.0); 12];
    let mut n = 0;
    let mut push = |h: f32, w: f32, d: f32, o: f32| {
        rings[n] = (h, w, d, o);
        n += 1;
    };
    if long {
        // A coat skirt, flaring a little, swung open by the stride.
        let open = 1.0 + step * 1.4;
        push(-0.3, 0.2 * open.min(1.3), 0.15 * open, 0.0);
        push(-0.12, 0.19, 0.135 * open.min(1.2), 0.0);
        push(0.05, 0.18, 0.125, 0.0);
    } else {
        push(hem_t, 0.172 * bulk, 0.118 * bulk, 0.0);
        push(hem_t + 0.03, 0.168 * bulk, 0.115 * bulk, 0.0);
    }
    push(0.26, 0.163 * bulk, 0.11 * bulk, 0.006);
    push(0.38, 0.178 * bulk, 0.12 * bulk * chest, 0.014);
    push(0.48, 0.19 * bulk, 0.125 * bulk * chest, 0.016);
    push(0.55, 0.188 * bulk, 0.112 * bulk, 0.006);
    // Shoulders slope down to the neck.
    push(0.6, 0.15 * bulk, 0.09 * bulk, -0.004);
    push(0.635, 0.085, 0.07, -0.004);
    push(trunk_len, 0.06, 0.056, -0.002);
    let n_rings = n;
    let t0 = base;
    let mut trs = rings;
    for r in trs.iter_mut().take(n_rings) {
        r.0 /= trunk_len;
    }
    let folds = if long { 0.025 } else { 0.03 };
    shell(
        m,
        t0,
        t0.add(axis.scale(trunk_len)),
        right,
        &trs[..n_rings],
        sb + 4,
        &|ri, a| fold(ri, a, 0, if ri <= 2 { folds } else { 0.008 }),
        top,
    );
    let on = |h: f32, x: f32, z: f32| t0.add(axis.scale(h)).add(right.scale(x)).add(tfwd.scale(z));
    match lk.top {
        TOP_HOODIE => {
            // The hood bunched behind the neck, a front pocket, cords.
            egg(
                m,
                on(0.6, 0.0, -0.085),
                right,
                axis,
                tfwd,
                (0.12, 0.07, 0.06),
                5,
                sl + 2,
                top_dark,
            );
            m.obox(
                on(0.24, 0.0, 0.112 * bulk),
                right.scale(0.11),
                axis.scale(0.06),
                tfwd.scale(0.012),
                top_dark,
            );
            for x in [-0.03f32, 0.03] {
                m.tube(
                    on(0.63, x, 0.07),
                    on(0.5, x * 1.2, 0.128),
                    0.005,
                    0.006,
                    4,
                    right,
                    mtl(tex::FLAT, [0.8, 0.78, 0.74]).room(room),
                );
            }
        }
        TOP_RAINCOAT => {
            // A wide collar up round the neck, a row of buttons, a belt.
            shell(
                m,
                on(0.6, 0.0, 0.0),
                on(0.71, 0.0, -0.01),
                right,
                &[
                    (0.0, 0.11, 0.09, 0.0),
                    (0.6, 0.095, 0.08, -0.005),
                    (1.0, 0.1, 0.085, -0.01),
                ],
                sl + 2,
                &|_, a| 0.15 * a.sin().max(0.0).powf(6.0) * -1.0,
                top_dark,
            );
            for i in 0..4 {
                let h = 0.5 - i as f32 * 0.14;
                m.tube(
                    on(h, 0.0, 0.128 * bulk + 0.004),
                    on(h, 0.0, 0.128 * bulk + 0.012),
                    0.011,
                    0.011,
                    6,
                    right,
                    mtl(tex::METAL, [0.3, 0.25, 0.2]).room(room),
                );
            }
            shell(
                m,
                on(0.2, 0.0, 0.0),
                on(0.25, 0.0, 0.0),
                right,
                &[(0.0, 0.172, 0.12, 0.004), (1.0, 0.172, 0.12, 0.004)],
                sb,
                &|_, _| 0.0,
                top_dark,
            );
        }
        TOP_JACKET => {
            // The collar turned down; the front is the jacket's own cloth.
            for side in [-1.0f32, 1.0] {
                m.obox(
                    on(0.6, side * 0.075, 0.07),
                    right.scale(0.05),
                    axis.scale(0.03),
                    tfwd.scale(0.035),
                    top_dark,
                );
                m.obox(
                    on(0.4, side * 0.1, 0.128 * bulk),
                    right.scale(0.04),
                    axis.scale(0.035),
                    tfwd.scale(0.006),
                    top_dark,
                );
            }
        }
        _ => {
            // A ribbed hem and a round neck.
            shell(
                m,
                on(hem_t, 0.0, 0.0),
                on(hem_t + 0.05, 0.0, 0.0),
                right,
                &[(0.0, 0.176, 0.121, 0.0), (1.0, 0.17, 0.117, 0.0)],
                sb + 4,
                &|_, a| 0.012 * (a * 24.0).sin(),
                top_dark,
            );
        }
    }

    // ---- arms
    let sleeve_k = if long { 1.12 } else { bulk };
    let (upper, fore) = (0.3, 0.26);
    let mut hands = [(V3::default(), V3::default()); 2];
    for (i, side) in [-1.0f32, 1.0].iter().enumerate() {
        let side = *side;
        let sh = on(0.55, side * 0.172, -0.01);
        // Arms swing against the leg on the same side.
        let lp = ph + if side > 0.0 { 0.0 } else { PI };
        let swing = -lp.sin() * s * if run { 0.32 } else { 0.18 };
        let torch = side > 0.0 && ps.light;
        let hand = if torch {
            sh.add(fwd.scale(0.36))
                .sub(up.scale(0.2))
                .sub(right.scale(0.06))
        } else if run {
            sh.sub(up.scale(0.4))
                .add(fwd.scale(0.14 + swing))
                .add(right.scale(side * 0.03))
        } else if crouch {
            sh.sub(axis.scale(0.42))
                .add(fwd.scale(0.2 + swing * 0.5))
                .add(right.scale(side * 0.06))
        } else {
            sh.sub(up.scale(0.54 + breathe * 0.004))
                .add(fwd.scale(0.03 + swing))
                .add(right.scale(side * 0.045))
        };
        let elbow = reach(
            sh,
            hand,
            upper,
            fore,
            fwd.scale(-1.0)
                .add(right.scale(side * 0.5))
                .add(up.scale(-0.2)),
        );
        shell(
            m,
            sh,
            elbow,
            fwd,
            &[
                (0.0, 0.066 * sleeve_k, 0.062 * sleeve_k, 0.0),
                (0.5, 0.057 * sleeve_k, 0.055 * sleeve_k, 0.0),
                (1.0, 0.05 * sleeve_k, 0.05 * sleeve_k, 0.0),
                (1.1, 0.05 * sleeve_k, 0.05 * sleeve_k, 0.0),
            ],
            sl,
            &|ri, a| if ri >= 2 { 0.09 * (a * 4.0).sin() } else { 0.0 },
            top,
        );
        let wrist = elbow.add(hand.sub(elbow).norm().scale(fore));
        shell(
            m,
            elbow.sub(wrist.sub(elbow).norm().scale(0.02)),
            wrist,
            fwd,
            &[
                (0.0, 0.05 * sleeve_k, 0.05 * sleeve_k, 0.0),
                (0.6, 0.045 * sleeve_k, 0.043 * sleeve_k, 0.0),
                (0.92, 0.044 * sleeve_k, 0.042 * sleeve_k, 0.0),
                (1.0, 0.04 * sleeve_k, 0.038 * sleeve_k, 0.0),
            ],
            sl,
            &|ri, a| {
                if ri <= 1 {
                    0.07 * (a * 3.0 + 0.5).sin()
                } else {
                    0.0
                }
            },
            top,
        );
        hands[i] = (wrist, hand.sub(elbow).norm());
        // A rounded shoulder over the top of the sleeve.
        egg(
            m,
            sh.sub(axis.scale(0.004)),
            right,
            axis,
            tfwd,
            (0.066 * sleeve_k, 0.058, 0.062 * sleeve_k),
            4,
            sl,
            top,
        );
    }
    for (i, (wrist, dir)) in hands.iter().enumerate() {
        let side = if i == 0 { -1.0f32 } else { 1.0 };
        let torch = side > 0.0 && ps.light;
        hand_mesh(m, *wrist, *dir, right.scale(side), fwd, torch, fine, skin);
        if torch {
            let grip = wrist.add(dir.scale(0.07));
            let aim = fwd.add(up.scale(-0.05)).norm();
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
    }

    // ---- neck and head
    let neck0 = on(0.6, 0.0, -0.005);
    let look_k = (ps.pitch * 0.55).clamp(-0.5, 0.5) - if crouch { 0.2 } else { 0.0 };
    // The head stays near upright as the trunk leans: they look ahead.
    let hu = up.scale(look_k.cos()).sub(fwd.scale(look_k.sin())).norm();
    let hf = hu.cross(right).norm();
    let neck1 = neck0.add(up.scale(0.085)).add(fwd.scale(0.012));
    m.tube(neck0, neck1, 0.05, 0.046, sl, right, skin);
    let hb = neck1.sub(hu.scale(0.035));
    head(
        m,
        hb,
        right,
        hu,
        hf,
        &lk,
        fine,
        (sb + 4, sl, ss),
        skin,
        lip,
        hair,
        dark,
        room,
    );
    let _ = feet;
    let _ = TAU;
}

/// A hand at the end of the arm: a palm, four fingers curled a little, a
/// thumb. Far away, only the palm.
#[allow(clippy::too_many_arguments)]
fn hand_mesh(
    m: &mut Mesh,
    wrist: V3,
    dir: V3,
    out: V3,
    fwd: V3,
    grip: bool,
    fine: bool,
    skin: Mtl,
) {
    let (side, palm_n) = frame(dir, out);
    let c = wrist.add(dir.scale(0.045));
    egg(
        m,
        c,
        side,
        dir,
        palm_n,
        (0.04, 0.05, 0.018),
        4,
        if fine { 8 } else { 5 },
        skin,
    );
    if !fine {
        return;
    }
    // Which way the palm faces: in toward the body, fingers curling that way.
    let curl = if grip { 0.9 } else { 0.35 };
    let inward = palm_n.scale(-1.0);
    let _ = fwd;
    for f in 0..4 {
        let x = (f as f32 - 1.5) * 0.019;
        let len = [0.07, 0.078, 0.074, 0.06][f];
        let k0 = c.add(dir.scale(0.045)).add(side.scale(x));
        let d1 = dir
            .scale(1.0 - curl * 0.4)
            .add(inward.scale(curl * 0.6))
            .norm();
        let k1 = k0.add(d1.scale(len * 0.55));
        let d2 = dir.scale(1.0 - curl).add(inward.scale(curl)).norm();
        let k2 = k1.add(d2.scale(len * 0.45));
        m.tube(k0, k1, 0.0095, 0.0085, 4, inward, skin);
        m.tube(k1, k2, 0.0085, 0.0072, 4, inward, skin);
    }
    let t0 = c
        .sub(dir.scale(0.01))
        .add(side.scale(0.035))
        .add(inward.scale(0.01));
    let t1 = t0
        .add(dir.scale(0.035))
        .add(side.scale(0.018))
        .add(inward.scale(0.02));
    let t2 = t1.add(dir.scale(0.03)).add(inward.scale(0.012));
    m.tube(t0, t1, 0.012, 0.01, 4, inward, skin);
    m.tube(t1, t2, 0.01, 0.008, 4, inward, skin);
}

/// The head: a skull shaped ring by ring, a face on the front of it (eyes,
/// brows, nose, lips, ears), hair, hat, glasses.
#[allow(clippy::too_many_arguments)]
fn head(
    m: &mut Mesh,
    hb: V3,
    right: V3,
    hu: V3,
    hf: V3,
    lk: &Look,
    fine: bool,
    sides: (u32, u32, u32),
    skin: Mtl,
    lip: Mtl,
    hair: Mtl,
    dark: Mtl,
    room: u8,
) {
    let (sh, _sl, ss) = sides;
    // (height from the chin, half width, half depth, forward offset).
    const SKULL: [(f32, f32, f32, f32); 11] = [
        (0.0, 0.034, 0.026, 0.062),
        (0.018, 0.056, 0.05, 0.047),
        (0.045, 0.07, 0.076, 0.03),
        (0.075, 0.075, 0.089, 0.021),
        (0.105, 0.078, 0.096, 0.014),
        (0.135, 0.08, 0.1, 0.009),
        (0.162, 0.081, 0.102, 0.005),
        (0.19, 0.077, 0.097, 0.002),
        (0.213, 0.064, 0.082, 0.0),
        (0.23, 0.038, 0.05, -0.002),
        (0.238, 0.0, 0.0, -0.002),
    ];
    // The face is flatter than the back of the head, and the eyes sit in
    // shallow sockets under the brow.
    let flat = |ri: usize, a: f32| -> f32 {
        let face = if (2..=7).contains(&ri) {
            -0.12 * a.sin().max(0.0).powf(4.0)
        } else {
            0.0
        };
        let socket = if ri == 5 || ri == 4 {
            let w = if ri == 5 { 0.075 } else { 0.035 };
            let e = |c: f32| (-(a - c) * (a - c) / 0.06).exp();
            -w * (e(1.137) + e(2.004))
        } else {
            0.0
        };
        face + socket
    };
    let skull_sides = if fine { 16 } else { sh };
    let s0 = m.verts();
    m.lathe(hb, right, hu, hf, &SKULL, skull_sides, &flat, skin);
    // A point on the skin: height ring, side (-1..1 of the width).
    let surf = |h: f32, x: f32| -> V3 {
        let mut i = 0;
        while i + 2 < SKULL.len() && SKULL[i + 1].0 < h {
            i += 1;
        }
        let (a, b) = (SKULL[i], SKULL[i + 1]);
        let k = ((h - a.0) / (b.0 - a.0).max(1e-4)).clamp(0.0, 1.0);
        let (w, d, o) = (lerp(a.1, b.1, k), lerp(a.2, b.2, k), lerp(a.3, b.3, k));
        let ang = x.clamp(-1.0, 1.0).acos();
        let s = ang.sin();
        let f = 1.0 - 0.12 * s.powf(4.0);
        hb.add(hu.scale(h))
            .add(right.scale(x * w * f))
            .add(hf.scale(o + s * d * f))
    };
    // Soft shade where a face goes in: round the eyes, under the brow,
    // beside and under the nose, under the jaw. Without it a face under a
    // torch reads as a mannequin.
    {
        let eyes = [surf(0.13, -0.42), surf(0.13, 0.42)];
        let under_nose = surf(0.082, 0.0);
        let lips = surf(0.062, 0.0);
        shade_from(m, s0, &|p: V3| {
            let mut k = 1.0;
            for e in eyes {
                let d = p.sub(e);
                let dy = d.dot(hu);
                let dx = d.sub(hu.scale(dy)).len();
                k -= 0.5 * (-(dx * dx) / 0.0014 - (dy * dy) / 0.0008).exp();
            }
            let n = p.sub(under_nose);
            k -= 0.3 * (-(n.dot(n)) / 0.0011).exp();
            let l = p.sub(lips);
            k -= 0.1 * (-(l.dot(l)) / 0.0006).exp();
            let h = p.sub(hb).dot(hu);
            k -= 0.3 * ((0.035 - h) / 0.035).clamp(0.0, 1.0);
            // The sides of the face, toward the ears, a little darker.
            let side = p.sub(hb).dot(right).abs() / 0.08;
            k -= 0.12 * (side - 0.6).clamp(0.0, 0.4) / 0.4;
            k.max(0.42)
        });
    }
    // Eyes: a white, an iris, sitting a little into the face, lids above.
    if fine {
        for side in [-1.0f32, 1.0] {
            let e = surf(0.132, side * 0.42).sub(hf.scale(0.006));
            egg(
                m,
                e,
                right,
                hu,
                hf,
                (0.013, 0.008, 0.008),
                3,
                ss,
                mtl(tex::FLAT, [0.78, 0.75, 0.7]).room(room),
            );
            egg(
                m,
                e.add(hf.scale(0.006)).sub(right.scale(side * 0.001)),
                right,
                hu,
                hf,
                (0.0058, 0.0058, 0.004),
                3,
                ss,
                mtl(tex::FLAT, [0.09, 0.06, 0.04]).room(room),
            );
            // Upper lid.
            m.tube(
                e.add(hu.scale(0.007))
                    .sub(right.scale(0.014))
                    .add(hf.scale(0.002)),
                e.add(hu.scale(0.008))
                    .add(right.scale(0.014))
                    .add(hf.scale(0.002)),
                0.004,
                0.004,
                4,
                hu,
                skin.tint(scale3(skin.tint, 0.78)),
            );
            // Brow.
            let b0 = surf(0.154, side * 0.2).add(hf.scale(0.002));
            let b1 = surf(0.157, side * 0.62).add(hf.scale(0.0));
            m.tube(
                b0,
                b1,
                0.0045,
                0.0035,
                4,
                hu,
                hair.tint(scale3(hair.tint, 0.8)),
            );
        }
        // Nose: a ridge from between the eyes to its tip, nostrils beneath.
        let bridge = surf(0.13, 0.0);
        let tip = surf(0.093, 0.0).add(hf.scale(0.022));
        m.tube(bridge, tip, 0.008, 0.014, ss, right, skin);
        egg(
            m,
            tip.sub(hf.scale(0.006)).sub(hu.scale(0.004)),
            right,
            hu,
            hf,
            (0.017, 0.01, 0.01),
            3,
            ss,
            skin,
        );
        // Lips.
        let mouth = surf(0.062, 0.0).add(hf.scale(0.002));
        egg(
            m,
            mouth.add(hu.scale(0.004)),
            right,
            hu,
            hf,
            (0.022, 0.0045, 0.006),
            3,
            ss,
            lip,
        );
        egg(
            m,
            mouth.sub(hu.scale(0.005)),
            right,
            hu,
            hf,
            (0.02, 0.005, 0.0065),
            3,
            ss,
            lip,
        );
        m.tube(
            mouth.sub(right.scale(0.02)).add(hf.scale(0.003)),
            mouth.add(right.scale(0.02)).add(hf.scale(0.003)),
            0.0015,
            0.0015,
            3,
            hu,
            dark,
        );
    }
    // Ears.
    for side in [-1.0f32, 1.0] {
        let e = surf(0.116, side)
            .sub(hf.scale(0.012))
            .add(right.scale(side * 0.006));
        egg(
            m,
            e,
            hf,
            hu,
            right.scale(side),
            (0.014, 0.03, 0.009),
            3,
            ss,
            skin,
        );
    }
    // Hair: shells a little outside the skull, sunk inside it below the
    // hairline at the front so the face shows.
    let shell_rings = |grow: f32, add: f32| -> [(f32, f32, f32, f32); 7] {
        let mut r = [(0.0, 0.0, 0.0, 0.0); 7];
        for (i, k) in [3usize, 4, 5, 6, 7, 8, 9].iter().enumerate() {
            let s = SKULL[*k];
            r[i] = (s.0 + add * 0.5, s.1 * grow + add, s.2 * grow + add, s.3);
        }
        r[6].1 *= 0.7;
        r[6].2 *= 0.7;
        r
    };
    // Below the line, the front sinks in (hidden under the skin).
    let hairline = |ri: usize, a: f32, top_ring: usize| -> f32 {
        let s = a.sin();
        if ri < top_ring && s > -0.1 {
            -0.35 * (s + 0.1).min(1.0)
        } else if ri == top_ring && s > 0.5 {
            -0.04 * (s - 0.5)
        } else {
            0.0
        }
    };
    let hat_on = lk.hat != HAT_NONE;
    match lk.hair {
        HAIR_NONE => {}
        HAIR_CURLS => {
            // Under a hat only a band of curls shows below the brim, close
            // to the head, and none of it in front of the face.
            let (grow, amp, off) = if hat_on {
                (1.04, 0.03, 1)
            } else {
                (1.12, 0.06, 0)
            };
            let r = shell_rings(grow, 0.012);
            let rr = if hat_on { &r[1..4] } else { &r[..] };
            m.lathe(
                hb,
                right,
                hu,
                hf,
                rr,
                sh,
                &|ri, a| {
                    let ri = ri + off;
                    let front = if hat_on && a.sin() > -0.7 { -0.4 } else { 0.0 };
                    hairline(ri, a, 3).min(front)
                        + amp * ((a * 7.0).sin() * (ri as f32 * 2.3).cos())
                },
                hair,
            );
        }
        _ => {
            let (grow, add) = if lk.hair == HAIR_CROP {
                (1.02, 0.003)
            } else {
                (1.05, 0.008)
            };
            let r = shell_rings(grow, add);
            m.lathe(hb, right, hu, hf, &r, sh, &|ri, a| hairline(ri, a, 4), hair);
            if lk.hair == HAIR_SHORT && !hat_on {
                // A fringe swept to one side.
                let f0 = surf(0.186, -0.5).add(hf.scale(0.012)).add(hu.scale(0.01));
                let f1 = surf(0.175, 0.45).add(hf.scale(0.012));
                m.tube(f0, f1, 0.014, 0.008, ss, hu, hair);
            }
        }
    }
    if lk.hair == HAIR_LONG {
        // Down the back and sides to the shoulders.
        let r = [
            (-0.09, 0.085, 0.07, -0.035),
            (0.0, 0.088, 0.085, -0.02),
            (0.075, 0.087, 0.1, -0.006),
            (0.14, 0.088, 0.108, 0.004),
        ];
        m.lathe(
            hb,
            right,
            hu,
            hf,
            &r,
            sh,
            &|_, a| {
                let s = a.sin();
                if s > 0.15 {
                    -0.4
                } else {
                    0.03 * (a * 9.0).sin()
                }
            },
            hair,
        );
    }
    if lk.hair == HAIR_TIED {
        // Gathered at the back into a tail.
        let knot = surf(0.14, 0.0).sub(hf.scale(0.2));
        let back = hb.add(hu.scale(0.14)).sub(hf.scale(0.098));
        egg(m, back, right, hu, hf, (0.03, 0.03, 0.025), 4, ss + 2, hair);
        let _ = knot;
        m.tube(
            back.sub(hf.scale(0.01)),
            back.sub(hf.scale(0.04)).sub(hu.scale(0.14)),
            0.024,
            0.012,
            ss + 2,
            right,
            hair,
        );
    }
    // Hats.
    let hat_c = scale3(COLOURS[lk.top_col as usize].1, 0.85);
    match lk.hat {
        HAT_BEANIE => {
            let r = shell_rings(if lk.hair == HAIR_CURLS { 1.2 } else { 1.13 }, 0.012);
            m.lathe(
                hb,
                right,
                hu,
                hf,
                &r[2..],
                sh,
                &|_, a| 0.01 * (a * 20.0).sin(),
                cloth(hat_c, room),
            );
            // The turned-up band.
            m.lathe(
                hb,
                right,
                hu,
                hf,
                &[
                    (0.15, 0.089, 0.115, 0.006),
                    (0.172, 0.09, 0.116, 0.006),
                    (0.186, 0.087, 0.112, 0.004),
                ],
                sh,
                &|_, a| 0.012 * (a * 24.0).sin(),
                cloth(scale3(hat_c, 0.8), room),
            );
        }
        HAT_CAP | HAT_FLAT => {
            let flat_cap = lk.hat == HAT_FLAT;
            let big = if lk.hair == HAIR_CURLS { 1.07 } else { 1.0 };
            let c = if flat_cap { [0.3, 0.25, 0.18] } else { hat_c };
            let r = [
                (0.163, 0.086, 0.11, 0.006),
                (0.19, 0.087, 0.113, if flat_cap { 0.02 } else { 0.003 }),
                (0.218, 0.07, 0.095, if flat_cap { 0.03 } else { 0.0 }),
                (0.242, 0.035, 0.05, if flat_cap { 0.03 } else { -0.002 }),
                (0.25, 0.0, 0.0, 0.0),
            ];
            let r2: [(f32, f32, f32, f32); 5] = if flat_cap {
                [
                    r[0],
                    r[1],
                    (0.205, 0.083, 0.115, 0.03),
                    (0.216, 0.05, 0.08, 0.035),
                    (0.22, 0.0, 0.0, 0.03),
                ]
            } else {
                r
            };
            let mut r3 = r2;
            for r in r3.iter_mut() {
                r.1 *= big;
                r.2 *= big;
            }
            m.lathe(hb, right, hu, hf, &r3, sh, &|_, _| 0.0, cloth(c, room));
            // The peak.
            let pk = hb
                .add(hu.scale(0.168))
                .add(hf.scale(0.11 * big + if flat_cap { 0.02 } else { 0.04 }));
            let tilt = hf.scale(1.0).sub(hu.scale(0.12)).norm();
            let pu = tilt.cross(right).scale(-1.0);
            egg(
                m,
                pk,
                right,
                pu.scale(-1.0),
                tilt,
                (0.075, 0.006, if flat_cap { 0.03 } else { 0.055 }),
                3,
                sh,
                cloth(scale3(c, 0.85), room),
            );
        }
        _ => {}
    }
    // Glasses: two frames before the eyes, a bridge, arms to the ears.
    if lk.glasses > 0 {
        let rim = mtl(tex::FLAT, [0.04, 0.035, 0.03]).room(room);
        let round = lk.glasses == 1;
        let mut ends = [V3::default(); 2];
        for (i, side) in [-1.0f32, 1.0].iter().enumerate() {
            let c = surf(0.132, side * 0.42).add(hf.scale(0.014));
            let (w, h) = if round {
                (0.018, 0.018)
            } else {
                (0.022, 0.015)
            };
            let k = if round { 8 } else { 4 };
            let mut prev = V3::default();
            for j in 0..=k {
                let a = TAU * j as f32 / k as f32 + if round { 0.0 } else { PI * 0.25 };
                let (x, y) = if round {
                    (a.cos() * w, a.sin() * h)
                } else {
                    (a.cos().signum() * w, a.sin().signum() * h)
                };
                let p = c.add(right.scale(x)).add(hu.scale(y));
                if j > 0 {
                    m.tube(prev, p, 0.0022, 0.0022, 3, hf, rim);
                }
                prev = p;
            }
            ends[i] = c.add(right.scale(*side * w));
            let ear = surf(0.126, *side)
                .sub(hf.scale(0.01))
                .add(right.scale(*side * 0.006));
            m.tube(ends[i], ear, 0.002, 0.002, 3, hu, rim);
        }
        let mid = surf(0.132, 0.0).add(hf.scale(0.014));
        m.tube(
            mid.sub(right.scale(0.015)),
            mid.add(right.scale(0.015)).add(hu.scale(0.002)),
            0.002,
            0.002,
            3,
            hu,
            rim,
        );
    }
}

/// Darken every vertex from `from` on by `f` of where it is (a baked
/// shade, in the tint).
fn shade_from(m: &mut Mesh, from: usize, f: &dyn Fn(V3) -> f32) {
    let mut i = from * FLOATS;
    while i + FLOATS <= m.v.len() {
        let k = f(v3(m.v[i], m.v[i + 1], m.v[i + 2]));
        m.v[i + 12] *= k;
        m.v[i + 13] *= k;
        m.v[i + 14] *= k;
        i += FLOATS;
    }
}

fn scale3(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}
