// The story before the first night: nine stills drawn in the house itself,
// each held a few seconds while the camera drifts in, a fade to black
// between them, and two or three lines typed in underneath. No video: the
// same engine, the same rooms, a few things put back the way they were.
//
// 1974, Larch Lane: Elias Wren, a piano tuner, builds the house. His girl
// is afraid of the dark; he blows her candle out every night and she
// cries, and the lane hears it. He stands at her door until she stops.
// One winter she stops for good. Nobody sees the family again, the house
// is sold and sold again, and every few years someone from the lane wakes
// in one of its beds and is never seen again. Tonight it is you.

use crate::draw;
use crate::font;
use crate::house::*;
use crate::math::*;
use crate::mesh::*;
use crate::person;
use crate::render::{Light, SpotLight};
use crate::sound::*;
use crate::tex;
use alloc::vec::Vec;
use core::f32::consts::PI;
use krate::prelude::*;

pub struct Shot {
    /// Seconds on screen, the fades included.
    pub hold: f32,
    /// Where the camera starts and ends: x, y (eye height), z, yaw and
    /// pitch in degrees.
    pub from: [f32; 5],
    pub to: [f32; 5],
    /// Vertical field of view, radians.
    pub fov: f32,
    pub ambient: f32,
    pub fog: f32,
    pub lines: &'static [&'static str],
}

pub const FADE: f32 = 0.7;
/// Letters a second as the words are typed in.
pub const TYPE_RATE: f32 = 44.0;
pub const TYPE_START: f32 = 0.75;

pub const SHOTS: [Shot; 9] = [
    Shot {
        hold: 6.0,
        from: [3.4, 1.6, 24.5, -17.0, 7.0],
        to: [4.4, 1.6, 21.0, -17.0, 8.0],
        fov: 0.95,
        ambient: 0.055,
        fog: 0.022,
        lines: &[
            "1974. LARCH LANE, AT THE EDGE OF TOWN.",
            "ELIAS WREN, A PIANO TUNER, BUILDS A HOUSE FOR HIS FAMILY.",
            "THICK WALLS. HE LIKES IT QUIET.",
        ],
    },
    Shot {
        hold: 6.0,
        from: [5.55, 1.5, 11.4, 30.0, -6.0],
        to: [5.25, 1.45, 10.4, 26.0, -6.0],
        fov: 1.0,
        ambient: 0.05,
        fog: 0.06,
        lines: &[
            "HE TUNES EVERY PIANO IN TOWN.",
            "AT HOME HE WANTS ONE SOUND ONLY: THE RIGHT NOTE.",
        ],
    },
    Shot {
        hold: 6.0,
        from: [3.0, 4.35, 2.95, -36.0, -17.0],
        to: [3.25, 4.3, 2.55, -38.0, -19.0],
        fov: 1.0,
        ambient: 0.03,
        fog: 0.08,
        lines: &[
            "HIS LITTLE GIRL IS AFRAID OF THE DARK.",
            "EVERY NIGHT HE BLOWS OUT HER CANDLE. EVERY NIGHT SHE CRIES.",
            "THE WHOLE LANE CAN HEAR HER.",
        ],
    },
    Shot {
        hold: 5.0,
        from: [2.3, 4.05, 4.5, -90.0, 7.0],
        to: [3.0, 4.05, 4.5, -90.0, 8.0],
        fov: 0.95,
        ambient: 0.015,
        fog: 0.08,
        lines: &[
            "HE STANDS AT HER DOOR UNTIL SHE STOPS.",
            "HUSH, HE SAYS. HUSH NOW.",
        ],
    },
    Shot {
        hold: 5.5,
        from: [24.5, 1.6, 20.5, 31.0, 2.0],
        to: [23.4, 1.55, 17.8, 31.0, 2.0],
        fov: 1.0,
        ambient: 0.03,
        fog: 0.035,
        lines: &[
            "ONE WINTER, THE CRYING STOPS.",
            "NOBODY SEES THE WRENS AGAIN.",
            "THE SNOW ON THE DRIVE STAYS UNBROKEN.",
        ],
    },
    Shot {
        hold: 5.0,
        from: [8.0, 1.5, 7.6, 180.0, -6.0],
        to: [8.0, 1.5, 8.9, 180.0, -8.0],
        fov: 1.0,
        ambient: 0.03,
        fog: 0.07,
        lines: &[
            "THE HOUSE IS SOLD. THEN SOLD AGAIN.",
            "NOBODY STAYS. THEY SAY THE WALLS HUM AT NIGHT.",
        ],
    },
    Shot {
        hold: 6.0,
        from: [11.3, 4.25, 7.3, -140.0, -26.0],
        to: [11.6, 4.15, 7.6, -128.0, -28.0],
        fov: 1.0,
        ambient: 0.04,
        fog: 0.08,
        lines: &[
            "EVERY FEW YEARS, SOMEONE FROM THE LANE",
            "WAKES UP IN ONE OF ITS BEDS.",
            "THEY ARE NEVER SEEN AGAIN. THEIR THINGS ARE STILL HERE.",
        ],
    },
    Shot {
        hold: 6.0,
        from: [1.05, 3.88, 8.45, 38.0, -16.0],
        to: [0.85, 3.8, 8.1, 38.0, -18.0],
        fov: 0.9,
        ambient: 0.018,
        fog: 0.1,
        lines: &[
            "TONIGHT IT IS YOU. YOU WAKE IN A BED THAT IS NOT YOURS.",
            "IT IS TWO MINUTES TO MIDNIGHT.",
            "BELOW YOU, SOMEONE PRESSES ONE PIANO KEY.",
        ],
    },
    Shot {
        hold: 5.0,
        from: [8.0, 1.5, 11.4, 0.0, -2.0],
        to: [8.0, 1.5, 10.7, 0.0, -2.0],
        fov: 1.1,
        ambient: 0.02,
        fog: 0.11,
        lines: &["STAY QUIET."],
    },
];

pub const TITLE: usize = 8;

pub fn length() -> f32 {
    SHOTS.iter().map(|s| s.hold).sum()
}

/// Which shot plays at `t` seconds into the film, and how far into it.
pub fn find(t: f32) -> Option<(usize, f32)> {
    if t < 0.0 {
        return None;
    }
    let mut at = 0.0;
    for (i, s) in SHOTS.iter().enumerate() {
        if t < at + s.hold {
            return Some((i, t - at));
        }
        at += s.hold;
    }
    None
}

/// Where shot `i` begins, in seconds into the film.
pub fn start_of(i: usize) -> f32 {
    SHOTS.iter().take(i).map(|s| s.hold).sum()
}

fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The camera for shot `i`, `local` seconds in: (eye, yaw, pitch, fov).
pub fn camera(i: usize, local: f32) -> (V3, f32, f32, f32) {
    let s = &SHOTS[i];
    // A slow, steady drift: eased only at the very ends.
    let k = 0.15 * ease(local / s.hold) + 0.85 * (local / s.hold).clamp(0.0, 1.0);
    let p = |j: usize| lerp(s.from[j], s.to[j], k);
    (
        v3(p(0), p(1), p(2)),
        p(3).to_radians(),
        p(4).to_radians(),
        s.fov,
    )
}

/// How black the picture is: 1 at the cut, 0 while it holds.
pub fn fade(i: usize, local: f32) -> f32 {
    let s = &SHOTS[i];
    let a = 1.0 - (local / FADE).clamp(0.0, 1.0);
    let b = 1.0 - ((s.hold - local) / FADE).clamp(0.0, 1.0);
    a.max(b)
}

/// How many letters of the shot's words are showing.
pub fn typed(local: f32) -> usize {
    ((local - TYPE_START) * TYPE_RATE).max(0.0) as usize
}

/// Sounds that fall between `a` and `b` seconds into shot `i`: (sound,
/// gain). Piano notes are `S_PIANO + n`, lowest first.
pub fn cues(i: usize, a: f32, b: f32) -> Vec<(usize, f32)> {
    let mut out = Vec::new();
    let mut at = |t: f32, s: usize, g: f32| {
        if a <= t && t < b {
            out.push((s, g));
        }
    };
    // One low note under every cut, the tune walking down.
    let walk = [0usize, 3, 2, 1, 4, 2, 1, 0, 0];
    at(0.05, S_PIANO + walk[i], 0.5);
    match i {
        0 => {
            at(1.6, S_KNOCK, 0.18);
            at(4.2, S_KNOCK, 0.12);
        }
        1 => {
            // Tuning: one key struck again and again, coming true.
            at(1.2, S_PIANO + 5, 0.35);
            at(2.2, S_PIANO + 5, 0.32);
            at(3.0, S_PIANO + 6, 0.32);
            at(4.1, S_PIANO + 6, 0.3);
        }
        2 => {
            at(0.8, S_BREATH, 0.25);
            at(2.0, S_CRY, 0.3);
            at(4.2, S_CRY, 0.22);
        }
        3 => {
            at(1.6, S_CREAK_DOOR, 0.25);
            at(3.0, S_WHISPER, 0.5);
        }
        4 => {}
        5 => {
            at(1.2, S_CREAK_DOOR, 0.15);
        }
        6 => {
            at(1.0, S_FLOOR, 0.2);
            at(3.5, S_TICK, 0.12);
        }
        7 => {
            for k in 0..6 {
                at(0.6 + k as f32, S_TICK, 0.22);
            }
            at(3.9, S_PIANO + 1, 0.45);
            at(5.2, S_PIANO + 3, 0.4);
        }
        8 => {
            at(0.9, S_KSTEP, 0.35);
            at(1.8, S_KSTEP + 1, 0.3);
            at(2.9, S_PIANO, 0.6);
        }
        _ => {}
    }
    out
}

/// Doors standing open for a shot.
pub fn doors(i: usize) -> Vec<(usize, f32)> {
    match i {
        // The nursery door, wide, him in it.
        3 => alloc::vec![(9, 1.0)],
        // The way out of the spare room, ajar.
        7 => alloc::vec![(10, 0.25)],
        _ => Vec::new(),
    }
}

const ALL: u32 = u32::MAX >> 1;

fn bit(r: u8) -> u32 {
    1 << r
}

fn mt(layer: u8, c: [f32; 3], room: u8) -> Mtl {
    mtl(layer, c).room(room)
}

/// What a shot needs that the house does not have now: the people, the
/// things they left, the light of the time.
#[allow(clippy::too_many_arguments)]
pub fn stage(
    i: usize,
    local: f32,
    t: f32,
    eye: V3,
    m: &mut Mesh,
    lights: &mut Vec<Light>,
    spots: &mut Vec<SpotLight>,
) {
    match i {
        0 => lane_1974(m, lights, t),
        1 => tuning(m, lights, t),
        2 => candle_out(m, lights, t, local),
        3 => at_her_door(m, lights, t),
        4 => winter(m, lights, t, eye),
        5 => for_sale(m, lights),
        6 => left_behind(m, lights, spots),
        7 => waking(m, lights, t),
        _ => title(m, lights, spots, eye, t),
    }
}

fn moon(lights: &mut Vec<Light>, pos: V3, radius: f32, k: f32, mask: u32) {
    lights.insert(
        0,
        Light {
            pos,
            radius,
            color: [0.42 * k, 0.48 * k, 0.7 * k],
            mask,
        },
    );
}

fn warm(lights: &mut Vec<Light>, pos: V3, radius: f32, k: f32, mask: u32) {
    lights.insert(
        0,
        Light {
            pos,
            radius,
            color: [1.5 * k, 1.05 * k, 0.62 * k],
            mask,
        },
    );
}

// ---- 1: the lane, the house going up --------------------------------------------

fn lane_1974(m: &mut Mesh, lights: &mut Vec<Light>, t: f32) {
    let out = OUTSIDE;
    let pole = mt(tex::METAL, [0.35, 0.35, 0.36], out);
    let plank = mt(tex::BOARDS, [0.62, 0.52, 0.4], out).density(2.0);
    // Scaffolding up the left of the front, the upper floor still going up.
    for x in [0.3f32, 2.6, 4.9] {
        for z in [12.35f32, 13.35] {
            m.prism(v3(x, 0.0, z), v3(x, 6.6, z), 0.035, 0.035, 6, pole);
        }
        m.prism(v3(x, 2.85, 12.35), v3(x, 2.85, 13.35), 0.03, 0.03, 6, pole);
        m.prism(v3(x, 5.85, 12.35), v3(x, 5.85, 13.35), 0.03, 0.03, 6, pole);
    }
    for (y, z) in [(2.9f32, 12.85f32), (5.9, 12.85)] {
        m.cuboid(v3(0.1, y, z - 0.45), v3(5.1, y + 0.05, z + 0.45), plank);
        m.prism(
            v3(0.3, y + 1.0, 13.35),
            v3(4.9, y + 1.0, 13.35),
            0.025,
            0.025,
            6,
            pole,
        );
    }
    // Cross bracing.
    m.prism(
        v3(0.3, 0.2, 13.35),
        v3(2.6, 2.8, 13.35),
        0.022,
        0.022,
        5,
        pole,
    );
    m.prism(
        v3(2.6, 3.1, 13.35),
        v3(4.9, 5.7, 13.35),
        0.022,
        0.022,
        5,
        pole,
    );
    // A ladder up to the first boards.
    for x in [5.35f32, 5.75] {
        m.obox(
            v3(x, 1.5, 13.75),
            v3(0.025, 0.0, 0.0),
            v3(0.0, 1.55, -0.3),
            v3(0.0, 0.03, 0.0),
            plank,
        );
    }
    for k in 0..9 {
        let y = 0.25 + k as f32 * 0.32;
        let z = 13.75 + 0.3 - (y / 3.1) * 0.6;
        m.cuboid(v3(5.35, y, z - 0.02), v3(5.75, y + 0.03, z + 0.02), plank);
    }
    // Bricks stacked on a pallet, and a wheelbarrow.
    let brick = mt(tex::BRICK, [0.8, 0.55, 0.45], out).density(1.5);
    m.cuboid(v3(1.0, 0.0, 15.0), v3(2.2, 0.12, 15.8), plank);
    m.cuboid(v3(1.05, 0.12, 15.05), v3(2.15, 0.75, 15.75), brick);
    m.cuboid(v3(1.3, 0.75, 15.2), v3(1.9, 0.95, 15.6), brick);
    let barrow = mt(tex::METAL, [0.25, 0.32, 0.28], out);
    m.obox(
        v3(3.2, 0.55, 16.2),
        v3(0.32, 0.0, 0.0),
        v3(0.0, 0.18, 0.0),
        v3(0.0, -0.05, 0.42),
        barrow,
    );
    m.prism(v3(3.2, 0.2, 15.7), v3(3.2, 0.2, 15.72), 0.2, 0.2, 10, pole);
    for x in [2.95f32, 3.45] {
        m.prism(v3(x, 0.5, 16.5), v3(x, 0.75, 17.3), 0.02, 0.02, 5, plank);
    }
    // The lane: a street lamp, a low wall, the house's own lit windows.
    let lamp = v3(-1.2, 0.0, 19.5);
    m.prism(lamp, lamp.add(v3(0.0, 3.6, 0.0)), 0.05, 0.04, 8, pole);
    m.prism(
        lamp.add(v3(0.0, 3.6, 0.0)),
        lamp.add(v3(0.5, 3.6, 0.0)),
        0.03,
        0.03,
        6,
        pole,
    );
    m.prism(
        lamp.add(v3(0.5, 3.45, 0.0)),
        lamp.add(v3(0.5, 3.6, 0.0)),
        0.16,
        0.06,
        8,
        mt(tex::FLAT, [1.0, 0.8, 0.5], out).glow(2.5),
    );
    let stone = mt(tex::BRICK, [0.5, 0.48, 0.45], out).density(1.0);
    m.cuboid(v3(-6.0, 0.0, 18.0), v3(6.6, 0.7, 18.35), stone);
    m.cuboid(v3(9.4, 0.0, 18.0), v3(22.0, 0.7, 18.35), stone);
    let flick = 0.95 + 0.05 * (t * 9.0).sin();
    warm(lights, lamp.add(v3(0.5, 3.3, 0.0)), 14.0, 1.1 * flick, ALL);
    // The family is in: warm light at the windows.
    for (x, y, z) in [
        (3.0f32, 1.5f32, 11.0f32),
        (13.0, 1.5, 11.0),
        (8.0, 4.5, 11.0),
    ] {
        warm(lights, v3(x, y, z), 5.5, 1.2, ALL);
    }
    for (x, y) in [(3.0f32, 1.5f32), (13.0, 1.5), (8.0, 4.5)] {
        m.cuboid(
            v3(x - 0.5, y - 0.6, 12.11),
            v3(x + 0.5, y + 0.6, 12.115),
            mt(tex::FLAT, [1.0, 0.72, 0.42], out).glow(0.9),
        );
    }
    moon(lights, v3(-6.0, 26.0, 40.0), 95.0, 3.4, ALL);
    warm(lights, v3(8.0, 2.4, 13.4), 5.0, 0.8, ALL);
}

// ---- 2: the piano --------------------------------------------------------------

/// An upright piano, its front off and the strings bare, the way a tuner
/// leaves it: built facing +z, `at` the middle of its back on the floor.
pub fn piano(m: &mut Mesh, at: V3, yaw: f32, room: u8, open: bool) {
    let mut p = Mesh::new();
    let case = mt(tex::WOOD, [0.16, 0.08, 0.05], room).density(2.0);
    let black = mt(tex::FLAT, [0.02, 0.02, 0.02], room);
    let ivory = mt(tex::FLAT, [0.78, 0.74, 0.62], room);
    let brass = mt(tex::METAL, [0.8, 0.6, 0.3], room).density(3.0);
    let (hw, d, h) = (0.74f32, 0.62f32, 1.3f32);
    // Sides, back, top, the base.
    p.cuboid(v3(-hw, 0.0, 0.0), v3(-hw + 0.05, h, d), case);
    p.cuboid(v3(hw - 0.05, 0.0, 0.0), v3(hw, h, d), case);
    p.cuboid(v3(-hw, 0.0, 0.0), v3(hw, h, 0.06), case);
    p.cuboid(
        v3(-hw - 0.02, h, -0.01),
        v3(hw + 0.02, h + 0.04, d * 0.62),
        case,
    );
    p.cuboid(v3(-hw, 0.0, d - 0.3), v3(hw, 0.12, d), case);
    // The keyboard shelf and the keys.
    p.cuboid(v3(-hw, 0.62, d * 0.62), v3(hw, 0.7, d), case);
    p.cuboid(
        v3(-hw + 0.07, 0.7, d * 0.66),
        v3(hw - 0.07, 0.725, d - 0.01),
        ivory,
    );
    for k in 0..36 {
        let x = -hw + 0.08 + k as f32 * ((hw * 2.0 - 0.16) / 36.0);
        p.cuboid(
            v3(x - 0.002, 0.724, d * 0.66),
            v3(x + 0.002, 0.727, d - 0.01),
            black,
        );
        if !matches!(k % 7, 2 | 6) {
            p.cuboid(
                v3(x + 0.012, 0.725, d * 0.66),
                v3(x + 0.03, 0.75, d * 0.66 + 0.09),
                black,
            );
        }
    }
    // Legs under the keyboard, the pedals.
    for x in [-hw + 0.08, hw - 0.08] {
        p.cuboid(v3(x - 0.04, 0.0, d - 0.08), v3(x + 0.04, 0.62, d), case);
    }
    for x in [-0.08f32, 0.0, 0.08] {
        p.cuboid(
            v3(x - 0.015, 0.04, d - 0.02),
            v3(x + 0.015, 0.06, d + 0.09),
            brass,
        );
    }
    // Below the keys, a panel; above them, either the panel or the
    // strings behind a bare iron frame.
    p.cuboid(
        v3(-hw + 0.05, 0.12, d * 0.62),
        v3(hw - 0.05, 0.62, d * 0.64),
        case,
    );
    if open {
        let iron = mt(tex::METAL, [0.55, 0.45, 0.25], room).density(1.5);
        p.cuboid(
            v3(-hw + 0.06, 0.78, 0.08),
            v3(hw - 0.06, h - 0.04, 0.1),
            iron,
        );
        let wire = mt(tex::METAL, [0.85, 0.82, 0.75], room).density(4.0);
        for k in 0..30 {
            let x = -hw + 0.12 + k as f32 * 0.042;
            p.cuboid(
                v3(x - 0.002, 0.8, 0.11),
                v3(x + 0.002, h - 0.08, 0.115),
                wire,
            );
        }
        for k in 0..30 {
            let x = -hw + 0.12 + k as f32 * 0.042;
            p.cuboid(
                v3(x - 0.008, h - 0.12, 0.11),
                v3(x + 0.008, h - 0.1, 0.13),
                brass,
            );
        }
        // The front lifted off, leaning on the side.
        p.obox(
            v3(hw + 0.12, 0.6, d * 0.55),
            v3(0.02, 0.0, 0.0),
            v3(0.06, 0.58, 0.0),
            v3(0.0, 0.0, 0.3),
            case,
        );
    } else {
        p.cuboid(
            v3(-hw + 0.05, 0.74, d * 0.6),
            v3(hw - 0.05, h - 0.02, d * 0.62),
            case,
        );
    }
    // Two brass candle arms.
    for x in [-hw + 0.15, hw - 0.15] {
        p.prism(
            v3(x, 1.0, d * 0.62),
            v3(x, 1.0, d * 0.62 + 0.12),
            0.012,
            0.01,
            6,
            brass,
        );
    }
    m.place(&p, at, yaw);
}

fn shrink(m: &mut Mesh, from: usize, about: V3, k: f32) {
    let mut i = from * FLOATS;
    while i + FLOATS <= m.v.len() {
        m.v[i] = about.x + (m.v[i] - about.x) * k;
        m.v[i + 1] = about.y + (m.v[i + 1] - about.y) * k;
        m.v[i + 2] = about.z + (m.v[i + 2] - about.z) * k;
        i += FLOATS;
    }
}

fn figure(m: &mut Mesh, at: V3, yaw: f32, look: &str, t: f32, room: u8, child: bool) {
    let Some(l) = person::Look::parse(look) else {
        return;
    };
    let pose = person::Pose {
        pos: at,
        yaw,
        pitch: 0.0,
        phase: 0.0,
        stride: 0.0,
        run: false,
        crouch: false,
        light: false,
        t,
        speed: 0.0,
        down: 0.0,
    };
    let s = m.verts();
    person::person(m, &pose, &l, room, true);
    if child {
        shrink(m, s, at, 0.62);
        crate::people::scale_last(at, 0.62);
    }
}

fn tuning(m: &mut Mesh, lights: &mut Vec<Light>, t: f32) {
    let room = LIVING;
    // Elias, young, at his piano (the house's own, against the wall).
    figure(m, v3(3.45, 0.0, 7.05), 0.08, "L10134401", t, room, false);
    // His wife and his girl at the window, looking out at the lane.
    figure(m, v3(0.5, 0.0, 6.85), 1.75, "L12326400", t, room, false);
    figure(m, v3(0.7, 0.0, 7.45), 1.4, "L13427000", t, room, true);
    warm(
        lights,
        v3(3.4, 2.5, 9.4),
        7.5,
        1.05,
        bit(LIVING) | bit(HALL),
    );
    warm(lights, v3(4.6, 1.6, 7.9), 2.6, 0.55, bit(LIVING));
    moon(lights, v3(-2.5, 2.2, 7.0), 5.0, 1.2, bit(LIVING));
}

// ---- 3: the candle out ----------------------------------------------------------

fn candle_out(m: &mut Mesh, lights: &mut Vec<Light>, t: f32, local: f32) {
    let room = NURSERY;
    let wood = mt(tex::WOOD, [0.45, 0.3, 0.22], room).density(2.0);
    let brass = mt(tex::METAL, [0.8, 0.6, 0.3], room).density(3.0);
    // A stool by the cot, a candle on a dish, just blown out.
    let base = v3(3.65, 3.0, 1.05);
    m.cuboid(
        base.add(v3(-0.2, 0.42, -0.2)),
        base.add(v3(0.2, 0.46, 0.2)),
        wood,
    );
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        m.cuboid(
            base.add(v3(sx * 0.16 - 0.02, 0.0, sz * 0.16 - 0.02)),
            base.add(v3(sx * 0.16 + 0.02, 0.42, sz * 0.16 + 0.02)),
            wood,
        );
    }
    let top = base.add(v3(0.0, 0.46, 0.0));
    m.prism(top, top.add(v3(0.0, 0.015, 0.0)), 0.07, 0.07, 12, brass);
    m.prism(
        top.add(v3(0.0, 0.015, 0.0)),
        top.add(v3(0.0, 0.13, 0.0)),
        0.018,
        0.017,
        10,
        mt(tex::FLAT, [0.75, 0.72, 0.62], room),
    );
    m.prism(
        top.add(v3(0.0, 0.13, 0.0)),
        top.add(v3(0.0, 0.145, 0.0)),
        0.002,
        0.002,
        4,
        mt(tex::FLAT, [0.02, 0.02, 0.02], room),
    );
    // A thread of smoke, curling as it climbs and thinning out.
    let smoke = mt(tex::FLAT, [0.32, 0.32, 0.34], room).glow(0.06);
    let mut prev = top.add(v3(0.0, 0.145, 0.0));
    for k in 1..18 {
        let h = k as f32 * 0.035;
        let sway = (h * 9.0 - t * 1.7).sin() * h * 0.18;
        let p = top.add(v3(sway, 0.145 + h, (h * 6.0 - t).cos() * h * 0.08));
        let w = 0.004 * (1.0 - k as f32 / 18.0) + 0.001;
        if local > 0.0 {
            m.tube(prev, p, w, w, 4, v3(1.0, 0.0, 0.0), smoke);
        }
        prev = p;
    }
    // Her, under the blanket in the cot: a small shape, still.
    let blanket = mt(tex::FABRIC, [1.0, 0.72, 0.82], room).density(2.0);
    person::egg(
        m,
        v3(4.6, 3.42, 0.62),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 1.0, 0.0),
        v3(0.0, 0.0, 1.0),
        (0.21, 0.11, 0.4),
        6,
        10,
        blanket,
    );
    person::egg(
        m,
        v3(4.6, 3.42, 0.2),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 1.0, 0.0),
        v3(0.0, 0.0, 1.0),
        (0.14, 0.07, 0.1),
        5,
        8,
        mt(tex::FABRIC, [0.8, 0.78, 0.72], room).density(3.0),
    );
    // A mobile over the cot, turning slowly.
    let thread = mt(tex::FLAT, [0.6, 0.6, 0.6], room);
    let hub = v3(4.6, 4.75, 0.75);
    m.prism(hub, hub.add(v3(0.0, 1.2, 0.0)), 0.004, 0.004, 4, thread);
    for k in 0..5 {
        let a = k as f32 / 5.0 * PI * 2.0 + t * 0.2;
        let end = hub.add(v3(a.cos() * 0.26, 0.0, a.sin() * 0.26));
        m.prism(hub, end, 0.004, 0.004, 4, thread);
        let hang = end.sub(v3(0.0, 0.14 + 0.04 * k as f32, 0.0));
        m.prism(end, hang, 0.003, 0.003, 4, thread);
        m.cuboid(
            hang.sub(v3(0.05, 0.08, 0.012)),
            hang.add(v3(0.05, 0.0, 0.012)),
            mt(
                tex::FLAT,
                [0.7, 0.55 - k as f32 * 0.06, 0.3 + k as f32 * 0.08],
                room,
            ),
        );
    }
    // Only the moon now, cold through the window.
    moon(lights, v3(3.4, 5.4, -1.6), 7.5, 2.4, bit(NURSERY));
    moon(lights, v3(-2.0, 4.8, 3.0), 6.0, 0.8, bit(NURSERY));
    // A square of moonlight on the cot: her shape and the mobile over it.
    moon(lights, v3(4.3, 4.9, 1.2), 2.4, 2.2, bit(NURSERY));
}

// ---- 4: at her door ---------------------------------------------------------------

fn at_her_door(m: &mut Mesh, lights: &mut Vec<Light>, t: f32) {
    // In the doorway, against the landing light, a finger to his lips.
    let pos = v3(6.5, 3.0, 4.5);
    let yaw = FRAC_PI_2_POS;
    let fwd = look_dir(yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x);
    let up = v3(0.0, 1.0, 0.0);
    let mouth = pos.add(up.scale(1.74)).add(fwd.scale(0.3));
    let wrist = mouth
        .add(fwd.scale(0.1))
        .sub(up.scale(0.04))
        .add(right.scale(0.02));
    let elbow = pos
        .add(up.scale(1.3))
        .add(fwd.scale(0.2))
        .sub(right.scale(0.22));
    draw::keeper(
        m,
        pos,
        yaw,
        draw::Pose {
            stride: 0.0,
            reach: 0.0,
            kneel: 0.3,
            head: 0.0,
            still: true,
            t,
            shade: 1.1,
            fall: 0.0,
            reel: 0.0,
            listen: 0.0,
            peek: 0.0,
            grip: Some((wrist, elbow, up, fwd.scale(-1.0))),
        },
        CORRIDOR,
    );
    // The landing lamp behind him; a little of it reaches the room.
    warm(
        lights,
        v3(7.6, 5.2, 4.6),
        6.0,
        0.9,
        bit(CORRIDOR) | bit(NURSERY),
    );
    warm(lights, v3(5.0, 4.6, 4.2), 3.0, 0.22, bit(CORRIDOR));
    // The moon from her window catching his face.
    moon(lights, v3(4.6, 4.9, 3.6), 2.8, 1.6, bit(CORRIDOR));
    moon(lights, v3(3.0, 5.2, -2.2), 8.5, 0.9, bit(NURSERY));
}

/// His yaw facing -x (into the nursery).
const FRAC_PI_2_POS: f32 = core::f32::consts::FRAC_PI_2;

// ---- 5: winter ----------------------------------------------------------------------

fn winter(m: &mut Mesh, lights: &mut Vec<Light>, t: f32, eye: V3) {
    let snow = mt(tex::FLAT, [0.82, 0.84, 0.9], OUTSIDE).glow(0.04);
    // A white lawn and drive, snow on the garage roof and the porch.
    m.cuboid(v3(-12.0, -0.05, 6.0), v3(40.0, -0.02, 40.0), snow);
    m.cuboid(v3(16.0, 3.1, 0.0), v3(22.0, 3.18, 6.08), snow.room(GARAGE));
    m.cuboid(v3(5.0, 2.85, 12.0), v3(11.0, 2.92, 14.55), snow.room(PORCH));
    // Drifts against the garage door.
    for k in 0..8 {
        let x = 16.6 + k as f32 * 0.7;
        person::egg(
            m,
            v3(x, -0.02, 6.25),
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            (0.55, 0.12 + 0.05 * ((k * 7) % 3) as f32, 0.35),
            4,
            8,
            snow,
        );
    }
    // Falling snow around the camera.
    let flake = mt(tex::FLAT, [0.9, 0.92, 0.98], OUTSIDE).glow(0.6);
    for k in 0..340 {
        let fx = hash2(k, 1, 7) * 14.0 - 7.0;
        let fz = hash2(k, 2, 7) * 14.0 - 9.0;
        let speed = 0.35 + hash2(k, 3, 7) * 0.3;
        let y = 6.0 - ((t * speed + hash2(k, 4, 7) * 6.0) % 6.0);
        let drift = (t * 0.7 + k as f32).sin() * 0.25;
        let p = eye.add(v3(fx + drift, y - 1.5, fz));
        let s = 0.012 + hash2(k, 5, 7) * 0.012;
        m.cuboid(p.sub(v3(s, s, s)), p.add(v3(s, s, s)), flake);
    }
    moon(lights, v3(30.0, 22.0, 30.0), 70.0, 1.8, ALL);
    moon(
        lights,
        v3(19.0, 3.0, 12.0),
        9.0,
        0.5,
        bit(OUTSIDE) | bit(GARAGE),
    );
}

// ---- 6: for sale ----------------------------------------------------------------------

/// Words in raised blocks on a board, from the game's own 5x7 letters:
/// `at` is the top left, `right` and `down` one letter pixel along.
fn board_words(m: &mut Mesh, text: &str, at: V3, right: V3, down: V3, out: V3, col: Mtl) {
    for (ci, ch) in text.bytes().enumerate() {
        let rows = font::rows(ch);
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5 {
                if row & (0x10 >> rx) == 0 {
                    continue;
                }
                let c = at
                    .add(right.scale((ci * 6 + rx) as f32 + 0.5))
                    .add(down.scale(ry as f32 + 0.5))
                    .add(out.scale(0.5));
                m.obox(c, right.scale(0.5), down.scale(0.5), out.scale(0.5), col);
            }
        }
    }
}

fn for_sale(m: &mut Mesh, lights: &mut Vec<Light>) {
    let room = HALL;
    let wood = mt(tex::WOOD, [0.5, 0.42, 0.34], room).density(2.0);
    // The agent's board, taken in off the post and leant by the door.
    let lean = 0.22f32;
    let up = v3(0.0, lean.cos(), lean.sin());
    let right = v3(-1.0, 0.0, 0.0);
    let out = v3(0.0, -lean.sin(), lean.cos()).scale(-1.0);
    let foot = v3(6.8, 0.0, 11.62);
    let (bw, bh) = (1.0f32, 0.7f32);
    let centre = foot.add(up.scale(0.25 + bh * 0.5));
    m.obox(
        centre,
        right.scale(bw * 0.5),
        up.scale(bh * 0.5),
        out.scale(0.012),
        mt(tex::FLAT, [0.72, 0.7, 0.64], room),
    );
    m.obox(
        foot.add(up.scale(0.5)).sub(out.scale(0.045)),
        right.scale(0.03),
        up.scale(0.5),
        out.scale(0.03),
        wood,
    );
    let red = mt(tex::FLAT, [0.5, 0.05, 0.04], room);
    let px = 0.02f32;
    let top_left = centre
        .sub(right.scale(bw * 0.5 - 0.08))
        .add(up.scale(bh * 0.5 - 0.1))
        .add(out.scale(0.012));
    board_words(
        m,
        "FOR SALE",
        top_left,
        right.scale(px * 0.85),
        up.scale(-px),
        out.scale(0.006),
        red,
    );
    // A SOLD strip pasted across it, peeling at one end.
    let strip = centre.sub(up.scale(0.12)).add(out.scale(0.016));
    let sr = right.scale(0.42).add(up.scale(0.08));
    m.obox(
        strip,
        sr,
        up.scale(0.07),
        out.scale(0.003),
        mt(tex::FLAT, [0.75, 0.62, 0.2], room),
    );
    let sl = strip
        .sub(sr.scale(0.6))
        .add(up.scale(0.04))
        .add(out.scale(0.004));
    board_words(
        m,
        "SOLD",
        sl,
        sr.norm().scale(0.02),
        up.scale(-0.02).sub(sr.norm().scale(0.004)),
        out.scale(0.004),
        red,
    );
    // Years of post on the mat, never picked up.
    let paper = |k: i32| mt(tex::PAPER, [0.8 - hash2(k, 9, 3) * 0.2, 0.76, 0.66], room);
    for k in 0..26 {
        let x = 7.4 + hash2(k, 1, 3) * 1.3;
        let z = 11.0 + hash2(k, 2, 3) * 0.85;
        let a = hash2(k, 3, 3) * PI;
        let y = 0.012 + k as f32 * 0.0035;
        m.ybox(v3(x, y, z), v3(0.11, 0.002, 0.075), a, paper(k));
    }
    // A dust sheet over the hall table.
    let sheet = mt(tex::FABRIC, [0.7, 0.68, 0.62], room).density(1.5);
    m.cuboid(v3(6.08, 0.0, 10.45), v3(6.55, 0.84, 11.15), sheet);
    m.obox(
        v3(6.62, 0.42, 10.8),
        v3(0.01, 0.0, 0.0),
        v3(0.06, 0.42, 0.0),
        v3(0.0, 0.0, 0.36),
        sheet,
    );
    // Grey daylight from the fanlight.
    lights.insert(
        0,
        Light {
            pos: v3(8.0, 2.6, 11.6),
            radius: 7.5,
            color: [0.7, 0.75, 0.8],
            mask: bit(HALL) | bit(LIVING) | bit(STAIRS),
        },
    );
}

// ---- 7: what they left ------------------------------------------------------------

fn left_behind(m: &mut Mesh, lights: &mut Vec<Light>, spots: &mut Vec<SpotLight>) {
    let room = MASTER;
    let y = 3.0;
    let leather = |c: [f32; 3]| mt(tex::FLAT, c, room);
    // A pair of shoes, one on its side.
    m.ybox(
        v3(12.9, y + 0.045, 8.5),
        v3(0.05, 0.045, 0.13),
        0.3,
        leather([0.12, 0.06, 0.03]),
    );
    m.obox(
        v3(13.1, y + 0.05, 8.7),
        v3(0.0, 0.05, 0.0),
        v3(0.045, 0.0, 0.0),
        v3(0.03, 0.0, 0.125),
        leather([0.12, 0.06, 0.03]),
    );
    // Red heels further off: someone else.
    m.ybox(
        v3(13.9, y + 0.04, 7.6),
        v3(0.04, 0.04, 0.11),
        -0.6,
        leather([0.4, 0.03, 0.03]),
    );
    // A handbag spilled open: a purse, a lipstick, keys.
    m.ybox(
        v3(13.4, y + 0.11, 10.0),
        v3(0.16, 0.11, 0.07),
        0.9,
        leather([0.2, 0.15, 0.1]),
    );
    m.ybox(
        v3(13.15, y + 0.01, 9.75),
        v3(0.06, 0.01, 0.04),
        0.4,
        leather([0.4, 0.1, 0.12]),
    );
    m.prism(
        v3(13.3, y + 0.012, 9.6),
        v3(13.37, y + 0.012, 9.63),
        0.01,
        0.01,
        6,
        mt(tex::METAL, [0.8, 0.6, 0.3], room),
    );
    // Glasses, folded, one lens cracked white.
    let wire = mt(tex::METAL, [0.5, 0.5, 0.5], room).density(4.0);
    for dx in [-0.035f32, 0.035] {
        m.prism(
            v3(12.6 + dx, y + 0.008, 9.3),
            v3(12.6 + dx, y + 0.012, 9.3),
            0.024,
            0.024,
            10,
            mt(tex::GLASS, [0.5, 0.55, 0.55], room),
        );
    }
    m.cuboid(
        v3(12.555, y + 0.01, 9.296),
        v3(12.645, y + 0.014, 9.304),
        wire,
    );
    // A coat dropped by the bed, an open suitcase, a child's shoe.
    let coat = mt(tex::CLOTH, [0.18, 0.2, 0.26], room).density(2.0);
    person::egg(
        m,
        v3(13.75, y + 0.05, 8.7),
        v3(0.9, 0.0, 0.4),
        v3(0.0, 1.0, 0.0),
        v3(-0.4, 0.0, 0.9),
        (0.35, 0.06, 0.22),
        5,
        10,
        coat,
    );
    let case = leather([0.25, 0.2, 0.14]);
    m.cuboid(v3(11.6, y, 10.4), v3(12.4, y + 0.18, 10.9), case);
    m.cuboid(
        v3(11.66, y + 0.15, 10.45),
        v3(12.34, y + 0.17, 10.85),
        mt(tex::CLOTH, [0.55, 0.5, 0.45], room),
    );
    m.obox(
        v3(12.0, y + 0.42, 10.93),
        v3(0.4, 0.0, 0.0),
        v3(0.0, 0.25, 0.0),
        v3(0.0, 0.0, 0.015),
        case,
    );
    m.ybox(
        v3(12.2, y + 0.03, 8.0),
        v3(0.03, 0.03, 0.07),
        1.2,
        leather([0.6, 0.3, 0.45]),
    );
    // A wristwatch, stopped.
    m.prism(
        v3(12.75, y + 0.004, 8.95),
        v3(12.75, y + 0.012, 8.95),
        0.018,
        0.018,
        10,
        mt(tex::METAL, [0.8, 0.7, 0.4], room),
    );
    m.cuboid(
        v3(12.73, y + 0.002, 8.9),
        v3(12.77, y + 0.006, 9.0),
        leather([0.1, 0.06, 0.04]),
    );
    // A torch dropped on the floor, still on, its beam across it all.
    let tp = v3(11.95, y + 0.05, 7.85);
    let td = v3(1.2, -0.32, 1.25).norm();
    m.tube(
        tp.sub(td.scale(0.12)),
        tp,
        0.022,
        0.026,
        10,
        v3(0.0, 1.0, 0.0),
        mt(tex::METAL, [0.2, 0.2, 0.22], room),
    );
    m.prism(
        tp,
        tp.add(td.scale(0.005)),
        0.024,
        0.024,
        10,
        mt(tex::FLAT, [1.0, 0.95, 0.8], room).glow(3.0),
    );
    spots.push(SpotLight {
        pos: tp.add(td.scale(0.02)),
        dir: td,
        power: 1.8,
        cos: 0.9,
        mask: ALL,
    });
    // Moonlight through the window over the bed.
    moon(lights, v3(17.5, 5.4, 9.0), 9.5, 3.4, bit(MASTER));
    moon(lights, v3(12.5, 5.6, 9.5), 4.5, 1.0, bit(MASTER));
    warm(lights, v3(11.0, 5.2, 6.8), 4.0, 0.15, bit(MASTER));
}

// ---- 8: waking ----------------------------------------------------------------------

/// A wind-up clock with two bells, its hands at `hours` (0..12).
fn alarm_clock(m: &mut Mesh, at: V3, yaw: f32, hours: f32, room: u8) {
    let mut c = Mesh::new();
    let brass = mt(tex::METAL, [0.75, 0.55, 0.28], room).density(3.0);
    let face = mt(tex::FLAT, [0.82, 0.78, 0.66], room).glow(0.05);
    let ink = mt(tex::FLAT, [0.04, 0.04, 0.04], room);
    let r = 0.07f32;
    let cy = r + 0.025;
    c.prism(v3(0.0, cy, -0.025), v3(0.0, cy, 0.025), r, r, 18, brass);
    c.prism(
        v3(0.0, cy, 0.025),
        v3(0.0, cy, 0.028),
        r * 0.88,
        r * 0.88,
        18,
        face,
    );
    for k in 0..12 {
        let a = k as f32 / 12.0 * PI * 2.0;
        let (s, co) = a.sin_cos();
        let p = v3(s * r * 0.74, cy + co * r * 0.74, 0.029);
        let l = if k % 3 == 0 { 0.012 } else { 0.006 };
        c.obox(
            p,
            v3(co * 0.002, -s * 0.002, 0.0),
            v3(s * l, co * l, 0.0),
            v3(0.0, 0.0, 0.001),
            ink,
        );
    }
    let hand = |c: &mut Mesh, a: f32, len: f32, w: f32, z: f32| {
        let (s, co) = a.sin_cos();
        let mid = v3(s * len * 0.5, cy + co * len * 0.5, z);
        c.obox(
            mid,
            v3(co * w, -s * w, 0.0),
            v3(s * len * 0.5, co * len * 0.5, 0.0),
            v3(0.0, 0.0, 0.001),
            ink,
        );
    };
    let h = hours.rem_euclid(12.0);
    hand(&mut c, h / 12.0 * PI * 2.0, r * 0.5, 0.004, 0.031);
    hand(&mut c, h.fract() * PI * 2.0, r * 0.75, 0.0025, 0.033);
    for sx in [-1.0f32, 1.0] {
        let b = v3(sx * r * 0.62, cy + r * 0.95, 0.0);
        person::egg(
            &mut c,
            b,
            v3(1.0, 0.0, 0.0),
            v3(sx * 0.4, 0.9, 0.0).norm(),
            v3(0.0, 0.0, 1.0),
            (0.03, 0.022, 0.03),
            4,
            10,
            brass,
        );
    }
    for sx in [-1.0f32, 1.0] {
        c.prism(
            v3(sx * r * 0.6, 0.0, 0.0),
            v3(sx * r * 0.5, cy - r * 0.8, 0.0),
            0.006,
            0.006,
            6,
            brass,
        );
    }
    m.place(&c, at, yaw);
}

fn waking(m: &mut Mesh, lights: &mut Vec<Light>, t: f32) {
    // 11:58, the second hand of the world ticking.
    let _ = t;
    alarm_clock(m, v3(0.42, 3.55, 7.55), 0.54, 11.0 + 58.0 / 60.0, BEDROOM);
    moon(lights, v3(-2.0, 4.8, 9.0), 7.5, 1.0, bit(BEDROOM));
    // A line of landing light under the door.
    warm(lights, v3(6.4, 3.1, 9.0), 1.6, 0.6, bit(BEDROOM));
}

// ---- 9: the title -----------------------------------------------------------------

fn title(m: &mut Mesh, lights: &mut Vec<Light>, spots: &mut Vec<SpotLight>, eye: V3, t: f32) {
    // Him, far down the hall, waiting.
    draw::keeper(
        m,
        v3(8.0, 0.0, 6.4),
        0.0,
        draw::Pose {
            stride: 0.0,
            reach: 0.0,
            kneel: 0.0,
            head: 0.25 * (t * 0.4).sin(),
            still: true,
            t,
            shade: 0.9,
            fall: 0.0,
            reel: 0.0,
            listen: 0.0,
            peek: 0.0,
            grip: None,
        },
        HALL,
    );
    spots.push(SpotLight {
        pos: eye,
        dir: look_dir(0.0, -0.03),
        power: 0.8,
        cos: 0.86,
        mask: ALL,
    });
    lights.insert(
        0,
        Light {
            pos: v3(8.0, 2.3, 5.4),
            radius: 3.8,
            color: [0.28, 0.32, 0.46],
            mask: bit(HALL) | bit(STAIRS),
        },
    );
}
