// The house: four floors of rooms, every wall, floor, stair and piece of
// furniture, built from the plan below into one mesh, plus everything the
// game asks of the building -- where you can stand, what blocks a step or
// a line of sight, which lamp lights which room, where the Keeper can walk.
//
// x runs east, z south, y up, in metres. The basement floor is at -3, the
// ground floor at 0, the upstairs at 3 and the attic at 6.
use crate::math::*;
use crate::mesh::*;
use crate::tex;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::{FRAC_PI_2, PI};
use krate::prelude::*;

pub const LEVEL_Y: [f32; 4] = [-3.0, 0.0, 3.0, 6.0];
pub const WALL_H: f32 = 2.9;
pub(crate) const T: f32 = 0.16;

pub fn level_of(y: f32) -> usize {
    if y < -1.4 {
        0
    } else if y < 1.6 {
        1
    } else if y < 4.6 {
        2
    } else {
        3
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub min: V3,
    pub max: V3,
}

pub fn aabb(a: V3, b: V3) -> Aabb {
    Aabb {
        min: v3(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
        max: v3(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
    }
}

impl Aabb {
    /// Where along a→b the segment first enters the box, 0..1.
    pub fn hit(&self, a: V3, b: V3) -> Option<f32> {
        let d = b.sub(a);
        let mut t0 = 0.0f32;
        let mut t1 = 1.0f32;
        for (o, dv, lo, hi) in [
            (a.x, d.x, self.min.x, self.max.x),
            (a.y, d.y, self.min.y, self.max.y),
            (a.z, d.z, self.min.z, self.max.z),
        ] {
            if dv.abs() < 1e-7 {
                if o < lo || o > hi {
                    return None;
                }
            } else {
                let mut ta = (lo - o) / dv;
                let mut tb = (hi - o) / dv;
                if ta > tb {
                    core::mem::swap(&mut ta, &mut tb);
                }
                t0 = t0.max(ta);
                t1 = t1.min(tb);
                if t0 > t1 {
                    return None;
                }
            }
        }
        Some(t0)
    }
}

// ---- rooms -----------------------------------------------------------------------

pub struct Room {
    pub lvl: usize,
    pub x0: f32,
    pub z0: f32,
    pub x1: f32,
    pub z1: f32,
    pub name: &'static str,
    pub wall: Mtl,
    pub floor: Mtl,
    pub ceil: Mtl,
    /// Rooms open to this one without a door: their lamps reach here.
    pub open_to: &'static [u8],
}

pub const OUTSIDE: u8 = 0;
pub const LIVING: u8 = 1;
pub const HALL: u8 = 2;
pub const KITCHEN: u8 = 3;
pub const DINING: u8 = 4;
pub const STAIRS: u8 = 5;
pub const BATH_G: u8 = 6;
pub const LAUNDRY: u8 = 7;
pub const GARAGE: u8 = 8;
pub const CORRIDOR: u8 = 9;
pub const BEDROOM: u8 = 10;
pub const MASTER: u8 = 11;
pub const NURSERY: u8 = 12;
pub const BATH_U: u8 = 13;
pub const STUDY: u8 = 14;
pub const ATTIC: u8 = 15;
pub const BASEMENT: u8 = 16;
pub const BOILER: u8 = 17;
pub const CELLAR: u8 = 18;
pub const PORCH: u8 = 19;
// The servants' wing, east of the garage, and the gallery over the garage.
pub const SCULLERY: u8 = 20;
pub const SERVANTS_HALL: u8 = 21;
pub const BACK_STAIRS: u8 = 22;
pub const SERVANTS_ROOMS: u8 = 23;
pub const WING_LANDING: u8 = 24;
pub const HOUSEKEEPER: u8 = 25;
pub const GALLERY: u8 = 26;
// Out in the grounds.
pub const CHAPEL: u8 = 27;
/// The family crypt under the chapel, and the old passage to the basement.
pub const CRYPT: u8 = 28;
pub const GREENHOUSE: u8 = 29;
pub const LODGE: u8 = 30;
/// Room numbers are light-mask bits; 31 stays free for "every room".
pub const ROOMS: usize = 31;

/// Where one room can be seen from another: through a door (when it
/// stands open), an arch, a stairwell, or the attic hatch (when down).
#[derive(Clone, Copy, Debug)]
pub struct RoomLink {
    pub a: u8,
    pub b: u8,
    pub door: Option<u8>,
    pub hatch: bool,
}

/// Inside the grounds' wall; past it is the lane, and out.
pub const GROUNDS: (f32, f32, f32, f32) = (-16.0, -12.0, 36.0, 30.0);
/// Each building's footprint on the ground floor.
pub const FOOTPRINTS: [(f32, f32, f32, f32); 7] = [
    (0.0, 0.0, 16.0, 12.0),
    (16.0, 0.0, 22.0, 6.0),
    (5.0, 12.0, 11.0, 16.0),
    (22.0, 0.0, 32.0, 12.0),
    (-13.0, 0.0, -4.0, 10.0),
    (2.0, -10.0, 12.0, -2.0),
    (22.0, 26.0, 26.0, 30.0),
];

pub(crate) const W: [f32; 3] = [1.0, 1.0, 1.0];

fn rooms() -> Vec<Room> {
    let r =
        |lvl, x0, z0, x1, z1, name, wall: Mtl, floor: Mtl, ceil: Mtl, open_to: &'static [u8]| {
            Room {
                lvl,
                x0,
                z0,
                x1,
                z1,
                name,
                wall,
                floor,
                ceil,
                open_to,
            }
        };
    let ceil = mtl(tex::CEILING, [0.8, 0.78, 0.72]);
    let wood_floor = mtl(tex::FLOOR, W);
    vec![
        r(
            1,
            -30.0,
            -30.0,
            50.0,
            50.0,
            "OUTSIDE",
            mtl(tex::BOARDS, [0.42, 0.42, 0.45]),
            mtl(tex::DIRT, [0.5, 0.5, 0.5]),
            ceil,
            &[],
        ),
        r(
            1,
            0.0,
            6.0,
            6.0,
            12.0,
            "LIVING ROOM",
            mtl(tex::STRIPE, W),
            wood_floor,
            ceil,
            &[HALL],
        ),
        r(
            1,
            6.0,
            6.0,
            10.0,
            12.0,
            "HALL",
            mtl(tex::DAMASK, W),
            wood_floor,
            ceil,
            &[LIVING, STAIRS],
        ),
        r(
            1,
            10.0,
            6.0,
            16.0,
            12.0,
            "KITCHEN",
            mtl(tex::TILE, [0.85, 0.85, 0.8]),
            mtl(tex::CHECKER, W),
            ceil,
            &[],
        ),
        r(
            1,
            0.0,
            0.0,
            6.0,
            6.0,
            "DINING ROOM",
            mtl(tex::FLORAL, [0.85, 0.8, 0.8]),
            wood_floor,
            ceil,
            &[],
        ),
        r(
            1,
            6.0,
            0.0,
            10.0,
            6.0,
            "STAIRS",
            mtl(tex::DAMASK, [0.9, 0.9, 0.9]),
            wood_floor,
            ceil,
            &[HALL],
        ),
        r(
            1,
            10.0,
            0.0,
            13.0,
            6.0,
            "BATHROOM",
            mtl(tex::TILE, [0.7, 0.8, 0.8]),
            mtl(tex::TILE, [0.6, 0.6, 0.6]),
            ceil,
            &[],
        ),
        r(
            1,
            13.0,
            0.0,
            16.0,
            6.0,
            "LAUNDRY",
            mtl(tex::PLASTER, W),
            mtl(tex::CONCRETE, W),
            ceil,
            &[],
        ),
        r(
            1,
            16.0,
            0.0,
            22.0,
            6.0,
            "GARAGE",
            mtl(tex::BRICK, [0.7, 0.7, 0.7]),
            mtl(tex::CONCRETE, [0.8, 0.8, 0.8]),
            mtl(tex::BOARDS, [0.5, 0.5, 0.5]),
            &[],
        ),
        r(
            2,
            6.0,
            0.0,
            10.0,
            12.0,
            "LANDING",
            mtl(tex::DAMASK, [0.8, 0.8, 0.85]),
            mtl(tex::CARPET, W),
            ceil,
            &[],
        ),
        r(
            2,
            0.0,
            6.0,
            6.0,
            12.0,
            "SPARE ROOM",
            mtl(tex::SCRAWL, W),
            wood_floor,
            ceil,
            &[],
        ),
        r(
            2,
            10.0,
            6.0,
            16.0,
            12.0,
            "BIG BEDROOM",
            mtl(tex::DAMASK, [0.7, 0.75, 0.9]),
            mtl(tex::CARPET, [0.7, 0.8, 0.9]),
            ceil,
            &[],
        ),
        r(
            2,
            0.0,
            0.0,
            6.0,
            6.0,
            "NURSERY",
            mtl(tex::STRIPE, [0.9, 0.75, 0.8]),
            wood_floor,
            ceil,
            &[],
        ),
        r(
            2,
            10.0,
            0.0,
            13.0,
            6.0,
            "UPSTAIRS BATH",
            mtl(tex::TILE, [0.75, 0.75, 0.7]),
            mtl(tex::TILE, [0.5, 0.5, 0.5]),
            ceil,
            &[],
        ),
        r(
            2,
            13.0,
            0.0,
            16.0,
            6.0,
            "STUDY",
            mtl(tex::PANEL, W),
            mtl(tex::CARPET, [0.6, 0.9, 0.6]),
            ceil,
            &[],
        ),
        r(
            3,
            0.0,
            0.0,
            16.0,
            12.0,
            "ATTIC",
            mtl(tex::BOARDS, W),
            mtl(tex::BOARDS, [0.8, 0.8, 0.8]),
            mtl(tex::BOARDS, W),
            &[],
        ),
        r(
            0,
            0.0,
            0.0,
            10.0,
            12.0,
            "BASEMENT",
            mtl(tex::BRICK, W),
            mtl(tex::DIRT, W),
            mtl(tex::CONCRETE, [0.6, 0.6, 0.6]),
            &[],
        ),
        r(
            0,
            10.0,
            0.0,
            16.0,
            6.0,
            "BOILER ROOM",
            mtl(tex::BRICK, [0.8, 0.6, 0.5]),
            mtl(tex::CONCRETE, [0.6, 0.6, 0.6]),
            mtl(tex::CONCRETE, [0.6, 0.6, 0.6]),
            &[],
        ),
        r(
            0,
            10.0,
            6.0,
            16.0,
            12.0,
            "CELLAR",
            mtl(tex::BRICK, [0.6, 0.6, 0.6]),
            mtl(tex::DIRT, W),
            mtl(tex::CONCRETE, [0.6, 0.6, 0.6]),
            &[BASEMENT],
        ),
        r(
            1,
            5.0,
            12.0,
            11.0,
            16.0,
            "PORCH",
            mtl(tex::BOARDS, W),
            mtl(tex::BOARDS, [0.6, 0.6, 0.6]),
            ceil,
            &[],
        ),
        r(
            1,
            22.0,
            0.0,
            27.0,
            6.0,
            "SCULLERY",
            mtl(tex::TILE, [0.62, 0.66, 0.6]),
            mtl(tex::CONCRETE, [0.7, 0.68, 0.62]),
            ceil,
            &[],
        ),
        r(
            1,
            22.0,
            6.0,
            32.0,
            12.0,
            "SERVANTS' HALL",
            mtl(tex::PANEL, [0.62, 0.6, 0.52]),
            mtl(tex::FLOOR, [0.7, 0.62, 0.55]),
            ceil,
            &[BACK_STAIRS],
        ),
        r(
            1,
            27.0,
            0.0,
            32.0,
            6.0,
            "BACK STAIRS",
            mtl(tex::PLASTER, [0.7, 0.66, 0.58]),
            mtl(tex::BOARDS, [0.7, 0.66, 0.6]),
            ceil,
            &[SERVANTS_HALL],
        ),
        r(
            2,
            22.0,
            6.0,
            32.0,
            12.0,
            "SERVANTS' ROOMS",
            mtl(tex::STRIPE, [0.72, 0.72, 0.62]),
            mtl(tex::BOARDS, [0.75, 0.7, 0.62]),
            ceil,
            &[],
        ),
        r(
            2,
            27.0,
            0.0,
            32.0,
            6.0,
            "BACK LANDING",
            mtl(tex::PLASTER, [0.66, 0.62, 0.55]),
            mtl(tex::BOARDS, [0.7, 0.66, 0.6]),
            ceil,
            &[],
        ),
        r(
            2,
            22.0,
            0.0,
            27.0,
            6.0,
            "HOUSEKEEPER'S ROOM",
            mtl(tex::FLORAL, [0.62, 0.66, 0.7]),
            mtl(tex::CARPET, [0.55, 0.62, 0.55]),
            ceil,
            &[],
        ),
        r(
            2,
            16.0,
            0.0,
            22.0,
            6.0,
            "GALLERY",
            mtl(tex::DAMASK, [0.55, 0.42, 0.42]),
            wood_floor,
            ceil,
            &[],
        ),
        r(
            1,
            -13.0,
            0.0,
            -4.0,
            10.0,
            "CHAPEL",
            mtl(tex::PLASTER, [0.62, 0.6, 0.58]),
            mtl(tex::TILE, [0.5, 0.48, 0.46]),
            mtl(tex::BOARDS, [0.42, 0.38, 0.34]),
            &[],
        ),
        r(
            0,
            -13.0,
            0.0,
            0.0,
            10.0,
            "CRYPT",
            mtl(tex::BRICK, [0.5, 0.5, 0.5]),
            mtl(tex::CONCRETE, [0.45, 0.44, 0.42]),
            mtl(tex::BRICK, [0.42, 0.42, 0.42]),
            &[],
        ),
        r(
            1,
            2.0,
            -10.0,
            12.0,
            -2.0,
            "GREENHOUSE",
            mtl(tex::BRICK, [0.55, 0.5, 0.45]),
            mtl(tex::CONCRETE, [0.44, 0.44, 0.38]).density(0.6),
            mtl(tex::GLASS, [0.5, 0.6, 0.65]),
            &[],
        ),
        r(
            1,
            22.0,
            26.0,
            26.0,
            30.0,
            "LODGE",
            mtl(tex::PLASTER, [0.6, 0.58, 0.5]),
            wood_floor,
            ceil,
            &[],
        ),
    ]
}

// ---- the plan: walls and their openings ----------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Gap {
    /// A doorway with door number n.
    Door(u8),
    Arch,
    Window,
}

struct Opening {
    at: f32,
    w: f32,
    bottom: f32,
    top: f32,
    kind: Gap,
}

const fn door(at: f32, n: u8) -> Opening {
    Opening {
        at,
        w: 1.0,
        bottom: 0.0,
        top: 2.15,
        kind: Gap::Door(n),
    }
}
const fn door_w(at: f32, w: f32, top: f32, n: u8) -> Opening {
    Opening {
        at,
        w,
        bottom: 0.0,
        top,
        kind: Gap::Door(n),
    }
}
const fn arch(at: f32, w: f32) -> Opening {
    Opening {
        at,
        w,
        bottom: 0.0,
        top: 2.4,
        kind: Gap::Arch,
    }
}
const fn window(at: f32) -> Opening {
    Opening {
        at,
        w: 1.1,
        bottom: 0.9,
        top: 2.0,
        kind: Gap::Window,
    }
}

/// A straight wall: on `lvl`, at x = `c` running along z (`along_z`), or at
/// z = `c` running along x, from `a` to `b`, `h` high.
struct Wall {
    lvl: usize,
    along_z: bool,
    c: f32,
    a: f32,
    b: f32,
    h: f32,
    gaps: &'static [Opening],
}

const fn wz(lvl: usize, x: f32, a: f32, b: f32, gaps: &'static [Opening]) -> Wall {
    Wall {
        lvl,
        along_z: true,
        c: x,
        a,
        b,
        h: WALL_H,
        gaps,
    }
}
const fn wx(lvl: usize, z: f32, a: f32, b: f32, gaps: &'static [Opening]) -> Wall {
    Wall {
        lvl,
        along_z: false,
        c: z,
        a,
        b,
        h: WALL_H,
        gaps,
    }
}
/// The same, `h` high.
const fn tall(mut w: Wall, h: f32) -> Wall {
    w.h = h;
    w
}
/// A chapel's tall window, its glass leaded and coloured, never boarded.
const fn lancet(at: f32) -> Opening {
    Opening {
        at,
        w: 0.9,
        bottom: 1.2,
        top: 3.4,
        kind: Gap::Window,
    }
}

// Doors by number.
pub const D_FRONT: u8 = 0;
pub const D_BASEMENT: u8 = 4;
pub const D_CUPBOARD: u8 = 5;
pub const D_GARAGE: u8 = 15;
/// From the garage into the servants' wing.
pub const D_SCULLERY: u8 = 16;
/// The servants' back door, out to the grounds: barred from outside.
pub const D_BACKDOOR: u8 = 18;
/// The study's bookcase, which is a door.
pub const D_BOOKCASE: u8 = 19;
pub const D_CHAPEL: u8 = 23;
/// The basement wall where the old passage to the crypt was bricked up.
pub const D_TUNNEL: u8 = 24;
pub const D_GREENHOUSE: u8 = 25;
pub const D_LODGE: u8 = 26;
/// The iron gate in the grounds' wall: the way out to the lane.
pub const D_GATE: u8 = 27;
/// The stone door at the foot of the crypt stairs: it falls shut unless
/// someone holds it up.
pub const D_SLAB: u8 = 29;
/// The cart gate in the east wall: two levers, pulled together.
pub const D_CART: u8 = 30;

const WALLS: &[Wall] = &[
    // ground floor, outside
    wx(
        1,
        0.0,
        0.0,
        16.0,
        &[window(3.0), window(11.5), window(14.5)],
    ),
    wx(
        1,
        12.0,
        0.0,
        16.0,
        &[window(3.0), door_w(8.0, 1.2, 2.2, D_FRONT), window(13.0)],
    ),
    wz(1, 0.0, 0.0, 12.0, &[window(3.0), window(7.0)]),
    wz(1, 16.0, 6.0, 12.0, &[window(9.0)]),
    wx(1, 0.0, 16.0, 22.0, &[]),
    wz(1, 22.0, 0.0, 6.0, &[door(3.0, D_SCULLERY)]),
    wx(1, 6.0, 16.0, 22.0, &[door_w(19.0, 4.0, 2.6, D_GARAGE)]),
    // ground floor, inside
    wz(1, 6.0, 6.0, 12.0, &[arch(9.0, 2.0)]),
    wz(1, 10.0, 6.0, 12.0, &[door(9.0, 1)]),
    wx(1, 6.0, 0.0, 6.0, &[door(3.0, 2)]),
    wx(1, 6.0, 6.0, 10.0, &[arch(8.0, 2.2)]),
    wx(1, 6.0, 10.0, 16.0, &[door(11.5, 7), door(14.5, 6)]),
    wz(1, 6.0, 0.0, 6.0, &[door_w(5.4, 0.9, 2.15, 3)]),
    wz(1, 10.0, 0.0, 6.0, &[]),
    wz(1, 13.0, 0.0, 6.0, &[]),
    wz(1, 16.0, 0.0, 6.0, &[door(3.0, 8)]),
    // the stairs down, walled in, with the basement door
    wz(1, 7.4, 0.0, 4.8, &[door_w(0.45, 0.8, 2.15, D_BASEMENT)]),
    wx(1, 4.8, 6.0, 7.4, &[]),
    // the cupboard under the stairs, boarded shut
    wz(1, 8.6, 0.0, 3.0, &[door_w(1.95, 0.8, 1.5, D_CUPBOARD)]),
    // upstairs, outside
    wx(
        2,
        0.0,
        0.0,
        16.0,
        &[window(3.0), window(11.5), window(14.5)],
    ),
    wx(
        2,
        12.0,
        0.0,
        16.0,
        &[window(3.0), window(8.0), window(13.0)],
    ),
    wz(2, 0.0, 0.0, 12.0, &[window(3.0), window(9.0)]),
    wz(2, 16.0, 0.0, 12.0, &[door(3.0, D_BOOKCASE), window(9.0)]),
    // upstairs, inside
    wz(2, 6.0, 0.0, 12.0, &[door(4.5, 9), door(9.0, 10)]),
    wz(
        2,
        10.0,
        0.0,
        12.0,
        &[door_w(0.45, 0.8, 2.15, 11), door(9.0, 12)],
    ),
    wx(2, 6.0, 0.0, 6.0, &[]),
    wx(2, 6.0, 10.0, 16.0, &[door(14.5, 13)]),
    wz(2, 13.0, 0.0, 6.0, &[]),
    // basement
    wx(0, 0.0, 0.0, 16.0, &[]),
    wx(0, 12.0, 0.0, 16.0, &[]),
    wz(0, 0.0, 0.0, 12.0, &[door_w(7.25, 1.0, 2.0, D_TUNNEL)]),
    wz(0, 16.0, 0.0, 12.0, &[]),
    wz(0, 10.0, 0.0, 6.0, &[door(3.0, 14)]),
    wz(0, 10.0, 6.0, 12.0, &[arch(9.0, 1.4)]),
    wx(0, 6.0, 10.0, 16.0, &[]),
    wz(0, 7.4, 0.0, 4.8, &[]),
    wz(0, 6.0, 0.0, 4.8, &[]),
    // The servants' wing, ground floor.
    wx(1, 0.0, 22.0, 32.0, &[window(24.5), window(29.5)]),
    wz(1, 32.0, 0.0, 12.0, &[window(3.0), window(9.0)]),
    wx(
        1,
        12.0,
        22.0,
        32.0,
        &[window(23.5), door(26.5, D_BACKDOOR), window(30.0)],
    ),
    wz(1, 22.0, 6.0, 12.0, &[window(9.0)]),
    wx(1, 6.0, 22.0, 32.0, &[door(24.5, 17), arch(29.4, 1.5)]),
    wz(1, 27.0, 0.0, 6.0, &[]),
    // The wing upstairs, and the gallery over the garage.
    wx(
        2,
        0.0,
        16.0,
        32.0,
        &[window(19.0), window(24.5), window(29.0)],
    ),
    wz(2, 32.0, 0.0, 12.0, &[window(3.0), window(9.0)]),
    wx(
        2,
        12.0,
        22.0,
        32.0,
        &[window(24.0), window(27.0), window(30.0)],
    ),
    wz(2, 22.0, 6.0, 12.0, &[window(9.0)]),
    wx(2, 6.0, 16.0, 22.0, &[window(19.0)]),
    wz(2, 22.0, 0.0, 6.0, &[door(3.0, 20)]),
    wz(2, 27.0, 0.0, 6.0, &[door(4.6, 21)]),
    wx(2, 6.0, 22.0, 32.0, &[door(24.5, 22), door(28.9, 28)]),
    // The chapel: tall walls, tall windows, double doors to the east.
    tall(wx(1, 0.0, -13.0, -4.0, &[lancet(-10.5), lancet(-6.5)]), 4.2),
    tall(
        wx(1, 10.0, -13.0, -4.0, &[lancet(-10.5), lancet(-6.5)]),
        4.2,
    ),
    tall(wz(1, -13.0, 0.0, 10.0, &[lancet(4.1)]), 4.2),
    tall(
        wz(1, -4.0, 0.0, 10.0, &[door_w(5.0, 1.5, 2.5, D_CHAPEL)]),
        4.2,
    ),
    // The crypt under it, and the passage east to the basement.
    wx(0, 0.0, -13.0, -4.0, &[]),
    wx(0, 10.0, -13.0, -4.0, &[]),
    wz(0, -13.0, 0.0, 10.0, &[]),
    wz(0, -4.0, 0.0, 10.0, &[arch(7.25, 1.2)]),
    wz(0, -11.4, 5.2, 10.0, &[]),
    wx(0, 6.6, -4.0, 0.0, &[]),
    wx(0, 7.9, -4.0, 0.0, &[]),
    // The greenhouse: a brick plinth; the glass above is built apart.
    tall(wx(1, -10.0, 2.0, 12.0, &[]), 0.8),
    tall(wx(1, -2.0, 2.0, 12.0, &[door(7.0, D_GREENHOUSE)]), 0.8),
    tall(wz(1, 2.0, -10.0, -2.0, &[]), 0.8),
    tall(wz(1, 12.0, -10.0, -2.0, &[]), 0.8),
    // The lodge by the gate.
    wx(1, 26.0, 22.0, 26.0, &[window(24.0)]),
    wz(1, 22.0, 26.0, 30.0, &[door(27.6, D_LODGE)]),
    wz(1, 26.0, 26.0, 30.0, &[]),
    // The wall round the grounds, and the gate in it.
    tall(wx(1, -12.0, -16.0, 36.0, &[]), 3.2),
    tall(
        wx(1, 30.0, -16.0, 36.0, &[door_w(19.0, 4.0, 2.9, D_GATE)]),
        3.2,
    ),
    tall(wz(1, -16.0, -12.0, 30.0, &[]), 3.2),
    tall(
        wz(1, 36.0, -12.0, 30.0, &[door_w(18.0, 2.6, 2.6, D_CART)]),
        3.2,
    ),
];

// ---- doors -----------------------------------------------------------------------

pub struct DoorDef {
    /// The hinge, at floor height.
    pub hinge: V3,
    /// From the hinge to the latch when closed.
    pub along: V3,
    pub w: f32,
    pub h: f32,
    /// Which way it swings: +1 or -1 about y.
    pub swing: f32,
    pub lvl: usize,
    /// Its middle, at handle height: where a person reaches for it.
    pub centre: V3,
    pub rooms: (u8, u8),
}

// ---- lamps ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum LampKind {
    Steady,
    Flicker,
    Fire,
    /// The lamp that dies on the first day.
    Dying,
    /// Only once the fuse is in.
    Power,
    Moon,
    Porch,
}

pub struct Lamp {
    pub pos: V3,
    pub color: [f32; 3],
    pub radius: f32,
    pub room: u8,
    pub mask: u32,
    pub kind: LampKind,
}

// ---- where a person stands ---------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Walk {
    pub x0: f32,
    pub z0: f32,
    pub x1: f32,
    pub z1: f32,
    /// Flat at h0, or a ramp from h0 at z = za to h1 at z = zb.
    pub h0: f32,
    pub h1: f32,
    pub ramp: Option<(f32, f32)>,
    pub ladder: bool,
}

impl Walk {
    fn height(&self, z: f32) -> f32 {
        match self.ramp {
            None => self.h0,
            Some((za, zb)) => lerp(self.h0, self.h1, clamp((z - za) / (zb - za), 0.0, 1.0)),
        }
    }
}

// ---- hiding places ----------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Hide {
    pub room: u8,
    /// Where the person reaches to hide.
    pub at: V3,
    /// Where the eye is while hidden, and which way it looks.
    pub eye: V3,
    pub yaw: f32,
    /// Where they stand when they come out.
    pub exit: V3,
    /// 0 under a bed, 1 a wardrobe (slats to look through), 2 a chest
    /// (a crack under the lid).
    pub kind: u8,
}

// ---- the Keeper's paths ---------------------------------------------------------------

pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub door: Option<u8>,
    pub ladder: bool,
}

/// Where an item may be found: on a surface, in a room.
#[derive(Clone, Copy)]
pub struct Spot {
    pub pos: V3,
    pub room: u8,
}

/// Things fixed in the house that a person uses.
pub struct Fixtures {
    pub keypad: V3,
    pub fuse_box: V3,
    pub safe: V3,
    pub car: V3,
    pub car_fuel: V3,
    pub garage_button: V3,
    pub hatch: (f32, f32, f32, f32),
    pub hatch_pull: V3,
    pub clock: V3,
    pub doll: V3,
    pub rocking: V3,
    pub sheet: V3,
    pub tv: V3,
    /// The tin box on the garage bench the flare gun is locked in.
    pub flare_box: V3,
    /// The lodge's dial that opens the gate.
    pub gate_dial: V3,
    /// Where the gate's numbers are scratched on the attic's round window.
    pub attic_scratch: V3,
    /// The dumbwaiter car's floor when it is down in the scullery.
    pub dumb: V3,
    /// Her doll, on her coffin in the crypt.
    pub doll_tomb: V3,
    /// The upright piano in the living room (its keys' middle) and her cot.
    pub piano: V3,
    pub cot: V3,
    /// The crypt's stone door, shut: its middle at the floor.
    pub slab: V3,
    /// The cart gate's levers: by the gate, and by the well.
    pub levers: [V3; 2],
}

/// The dumbwaiter's shaft (x, z of the car's middle), scullery to the
/// housekeeper's room, its hatches facing west.
pub const DUMB_AT: (f32, f32) = (26.72, 2.65);
/// The crypt's stone door slides this far east when it is held aside.
pub const SLAB_SLIDE: f32 = 1.35;

pub struct House {
    /// The house mesh's runs of triangles, by room and where they stand.
    pub cells: Vec<Cell>,
    /// Which rooms see into which (see RoomLink).
    pub links: Vec<RoomLink>,
    /// Rooms with a window to the night, as bits: from them the grounds
    /// show through the boards.
    pub windowed: u32,
    pub rooms: Vec<Room>,
    pub lamps: Vec<Lamp>,
    pub walks: Vec<Walk>,
    pub boxes: Vec<Aabb>,
    /// Boxes before this index are walls, floors and railings; the rest
    /// is furniture (which blocks walking and sight, not reaching).
    pub walls_end: usize,
    pub mesh: Mesh,
    pub doors: Vec<DoorDef>,
    pub hides: Vec<Hide>,
    pub nodes: Vec<V3>,
    pub edges: Vec<Edge>,
    pub spots: Vec<Spot>,
    pub creaks: Vec<V3>,
    pub vases: Vec<V3>,
    pub notes: Vec<Spot>,
    pub fix: Fixtures,
    pub patrol: Vec<usize>,
    /// Nodes below this index are the old house's; the rest the manor's.
    pub old_nodes: usize,
}

pub(crate) fn rect_minus(
    r: (f32, f32, f32, f32),
    h: (f32, f32, f32, f32),
) -> Vec<(f32, f32, f32, f32)> {
    let (x0, z0, x1, z1) = r;
    let (hx0, hz0, hx1, hz1) = h;
    if hx1 <= x0 || hx0 >= x1 || hz1 <= z0 || hz0 >= z1 {
        return vec![r];
    }
    let mut out = Vec::new();
    if hz0 > z0 {
        out.push((x0, z0, x1, hz0));
    }
    if hz1 < z1 {
        out.push((x0, hz1, x1, z1));
    }
    let (mz0, mz1) = (hz0.max(z0), hz1.min(z1));
    if hx0 > x0 {
        out.push((x0, mz0, hx0, mz1));
    }
    if hx1 < x1 {
        out.push((hx1, mz0, x1, mz1));
    }
    out
}

/// Holes in each level's floor: the stairs down, the stairs up, the hatch.
const HOLE_BASEMENT_STAIRS: (f32, f32, f32, f32) = (6.0, 0.9, 7.4, 4.8);
const HOLE_UP_STAIRS: (f32, f32, f32, f32) = (8.6, 0.9, 10.0, 5.4);
pub const HATCH: (f32, f32, f32, f32) = (7.0, 6.4, 8.4, 8.4);
/// The steps down from the chapel to the crypt, by the altar.
pub const HOLE_CRYPT_STAIRS: (f32, f32, f32, f32) = (-12.8, 5.2, -11.4, 9.1);
/// The servants' stairs, in the wing.
const HOLE_BACK_STAIRS: (f32, f32, f32, f32) = (30.4, 0.9, 31.8, 5.4);

pub(crate) fn floor_holes(lvl: usize) -> &'static [(f32, f32, f32, f32)] {
    match lvl {
        1 => &[HOLE_BASEMENT_STAIRS, HOLE_CRYPT_STAIRS],
        2 => &[HOLE_UP_STAIRS, HOLE_BACK_STAIRS],
        3 => &[HATCH],
        _ => &[],
    }
}

/// Builds the static house into a mesh, adding the colliders as it goes.
pub(crate) struct Build {
    pub(crate) mesh: Mesh,
    pub(crate) boxes: Vec<Aabb>,
    pub(crate) room: u8,
    pub(crate) y: f32,
}

impl Build {
    pub(crate) fn solid(&mut self, a: V3, b: V3) {
        self.boxes.push(aabb(a, b));
    }

    /// A piece of furniture built in its own space (front toward -z), turned
    /// a quarter `rot` times and set down at (x, z) on the room's floor.
    /// `half` is its footprint and height for collisions; None walks through.
    pub(crate) fn put(
        &mut self,
        x: f32,
        z: f32,
        rot: u8,
        half: Option<(f32, f32, f32)>,
        f: impl FnOnce(&mut Mesh),
    ) {
        let mut m = Mesh::new();
        f(&mut m);
        let start = self.mesh.verts();
        self.mesh
            .place(&m, v3(x, self.y, z), rot as f32 * FRAC_PI_2);
        self.mesh.set_room(start, self.room);
        if let Some((hx, hz, hy)) = half {
            let (ex, ez) = if rot % 2 == 1 { (hz, hx) } else { (hx, hz) };
            self.solid(v3(x - ex, self.y, z - ez), v3(x + ex, self.y + hy, z + ez));
        }
    }
}

// ---- materials --------------------------------------------------------------------

pub(crate) const WOOD_M: Mtl = mtl(tex::WOOD, W).density(2.0);
pub(crate) const DARK_WOOD: Mtl = mtl(tex::WOOD, [0.6, 0.55, 0.5]).density(2.0);
pub(crate) const FAB: Mtl = mtl(tex::FABRIC, W).density(2.0);
pub(crate) const METAL_M: Mtl = mtl(tex::METAL, W).density(2.0);
pub(crate) const WHITE: Mtl = mtl(tex::FLAT, [0.7, 0.7, 0.68]);
pub(crate) const BLACK: Mtl = mtl(tex::FLAT, [0.04, 0.04, 0.04]);
pub(crate) const CERAMIC: Mtl = mtl(tex::FLAT, [0.75, 0.75, 0.72]);
pub(crate) const RUST_M: Mtl = mtl(tex::RUST, W).density(2.0);
pub(crate) const PAPER_M: Mtl = mtl(tex::PAPER, W);

// ---- furniture, built at the origin, front toward -z --------------------------------

pub(crate) fn bed(m: &mut Mesh, w: f32, l: f32, blanket: [f32; 3]) {
    let (hw, hl) = (w * 0.5, l * 0.5);
    for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        m.cuboid(
            v3(sx * hw - 0.04 * sx, 0.0, sz * hl - 0.04 * sz),
            v3(sx * hw, 0.32, sz * hl),
            DARK_WOOD,
        );
    }
    m.cuboid(v3(-hw, 0.3, -hl), v3(hw, 0.4, hl), DARK_WOOD);
    m.cuboid(
        v3(-hw + 0.03, 0.4, -hl + 0.03),
        v3(hw - 0.03, 0.56, hl - 0.03),
        mtl(tex::FABRIC, [0.75, 0.72, 0.65]).density(2.0),
    );
    m.cuboid(
        v3(-hw + 0.02, 0.5, -hl + 0.02),
        v3(hw - 0.02, 0.6, hl * 0.45),
        FAB.tint(blanket),
    );
    m.cuboid(
        v3(-hw + 0.12, 0.56, hl - 0.45),
        v3(hw - 0.12, 0.68, hl - 0.1),
        mtl(tex::FABRIC, [0.85, 0.83, 0.78]).density(3.0),
    );
    m.cuboid(v3(-hw, 0.0, hl), v3(hw, 1.15, hl + 0.06), DARK_WOOD);
    m.cuboid(v3(-hw, 0.32, -hl - 0.06), v3(hw, 0.7, -hl), DARK_WOOD);
}

pub(crate) fn wardrobe(m: &mut Mesh) {
    // Back, sides, floor and top; the front is slats with gaps, so whoever
    // hides inside can see out.
    m.cuboid(v3(-0.55, 0.0, 0.26), v3(0.55, 2.05, 0.3), DARK_WOOD);
    m.cuboid(v3(-0.55, 0.0, -0.3), v3(-0.51, 2.05, 0.3), DARK_WOOD);
    m.cuboid(v3(0.51, 0.0, -0.3), v3(0.55, 2.05, 0.3), DARK_WOOD);
    m.cuboid(v3(-0.55, 0.0, -0.3), v3(0.55, 0.45, 0.3), DARK_WOOD);
    m.cuboid(v3(-0.55, 1.93, -0.3), v3(0.55, 2.05, 0.3), DARK_WOOD);
    m.cuboid(v3(-0.6, 2.05, -0.34), v3(0.6, 2.15, 0.34), DARK_WOOD);
    // Slatted doors, a seam between them, two knobs.
    for i in 0..9 {
        let y = 0.5 + i as f32 * 0.15;
        m.cuboid(v3(-0.5, y, -0.33), v3(0.5, y + 0.06, -0.3), WOOD_M);
    }
    m.cuboid(v3(-0.01, 0.1, -0.335), v3(0.01, 1.95, -0.3), BLACK);
    m.cuboid(v3(-0.08, 1.0, -0.36), v3(-0.04, 1.05, -0.33), METAL_M);
    m.cuboid(v3(0.04, 1.0, -0.36), v3(0.08, 1.05, -0.33), METAL_M);
}

pub(crate) fn table(m: &mut Mesh, w: f32, d: f32, h: f32, top: Mtl) {
    let (hw, hd) = (w * 0.5, d * 0.5);
    m.cuboid(v3(-hw, h - 0.05, -hd), v3(hw, h, hd), top);
    for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let (x, z) = (sx * (hw - 0.06), sz * (hd - 0.06));
        m.cuboid(
            v3(x - 0.03, 0.0, z - 0.03),
            v3(x + 0.03, h - 0.05, z + 0.03),
            DARK_WOOD,
        );
    }
}

pub(crate) fn chair(m: &mut Mesh) {
    table(m, 0.42, 0.42, 0.46, WOOD_M);
    m.cuboid(v3(-0.21, 0.46, 0.17), v3(0.21, 1.0, 0.21), WOOD_M);
}

pub(crate) fn sofa(m: &mut Mesh, w: f32, tint: [f32; 3]) {
    let hw = w * 0.5;
    let f = FAB.tint(tint);
    m.cuboid(v3(-hw, 0.08, -0.42), v3(hw, 0.45, 0.42), f);
    m.cuboid(v3(-hw, 0.08, 0.22), v3(hw, 0.95, 0.42), f);
    m.cuboid(v3(-hw, 0.08, -0.42), v3(-hw + 0.18, 0.65, 0.42), f);
    m.cuboid(v3(hw - 0.18, 0.08, -0.42), v3(hw, 0.65, 0.42), f);
    m.cuboid(
        v3(-hw + 0.2, 0.45, -0.4),
        v3(hw - 0.2, 0.55, 0.2),
        f.tint([tint[0] * 1.1, tint[1] * 1.1, tint[2] * 1.1]),
    );
}

pub(crate) fn shelf(m: &mut Mesh, w: f32, h: f32, d: f32, books: bool, seed: u32) {
    let (hw, hd) = (w * 0.5, d * 0.5);
    m.cuboid(v3(-hw, 0.0, hd - 0.03), v3(hw, h, hd), DARK_WOOD);
    m.cuboid(v3(-hw, 0.0, -hd), v3(-hw + 0.03, h, hd), DARK_WOOD);
    m.cuboid(v3(hw - 0.03, 0.0, -hd), v3(hw, h, hd), DARK_WOOD);
    let rows = (h / 0.42) as u32;
    let mut rng = Rng::new(seed);
    for r in 0..=rows {
        let y = r as f32 * (h - 0.03) / rows as f32;
        m.cuboid(v3(-hw, y, -hd), v3(hw, y + 0.03, hd), DARK_WOOD);
        if r == rows {
            break;
        }
        let mut x = -hw + 0.04;
        while x < hw - 0.1 {
            let bw = 0.03 + rng.f() * 0.05;
            if rng.f() < 0.15 {
                x += bw * 2.0;
                continue;
            }
            let bh = 0.2 + rng.f() * 0.14;
            let tint = if books {
                [
                    [0.5, 0.15, 0.12],
                    [0.15, 0.25, 0.18],
                    [0.2, 0.2, 0.35],
                    [0.45, 0.38, 0.25],
                    [0.2, 0.18, 0.16],
                ][rng.below(5)]
            } else {
                [0.3 + rng.f() * 0.3, 0.3 + rng.f() * 0.2, 0.2]
            };
            if books {
                m.cuboid(
                    v3(x, y + 0.03, -hd + 0.04),
                    v3(x + bw, y + 0.03 + bh, hd - 0.06),
                    mtl(tex::FLAT, tint),
                );
            } else {
                // Jars: short, glassy, something dark inside.
                m.prism(
                    v3(x + 0.05, y + 0.03, 0.0),
                    v3(x + 0.05, y + 0.18, 0.0),
                    0.045,
                    0.04,
                    6,
                    mtl(tex::FLAT, tint),
                );
                x += 0.06;
            }
            x += bw + 0.005;
        }
    }
}

pub(crate) fn counter(m: &mut Mesh, w: f32) {
    let hw = w * 0.5;
    m.cuboid(
        v3(-hw, 0.0, -0.3),
        v3(hw, 0.86, 0.3),
        mtl(tex::WOOD, [0.75, 0.7, 0.62]).density(2.0),
    );
    m.cuboid(
        v3(-hw, 0.86, -0.32),
        v3(hw, 0.92, 0.32),
        mtl(tex::CONCRETE, [0.8, 0.78, 0.72]).density(2.0),
    );
    m.cuboid(
        v3(-hw + 0.03, 0.6, -0.31),
        v3(hw - 0.03, 0.8, -0.3),
        mtl(tex::WOOD, [0.6, 0.55, 0.5]).density(3.0),
    );
    m.cuboid(v3(-0.05, 0.68, -0.33), v3(0.05, 0.71, -0.31), METAL_M);
}

pub(crate) fn painting(m: &mut Mesh, w: f32, h: f32, layer: u8) {
    // Hung flat on a wall, facing -z; the frame is part of the picture.
    m.cuboid(v3(-w * 0.5, 0.0, 0.0), v3(w * 0.5, h, 0.04), DARK_WOOD);
    let (x, z) = (w * 0.5, -0.003);
    m.quad(
        [v3(x, h, z), v3(-x, h, z), v3(-x, 0.0, z), v3(x, 0.0, z)],
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        &mtl(layer, W),
    );
}

pub(crate) fn lamp_shade(m: &mut Mesh, glow: f32) {
    m.cuboid(v3(-0.01, 0.0, -0.01), v3(0.01, 0.35, 0.01), BLACK);
    m.prism(
        v3(0.0, -0.18, 0.0),
        v3(0.0, 0.0, 0.0),
        0.22,
        0.12,
        8,
        mtl(tex::FABRIC, [0.6, 0.5, 0.35]).glow(glow * 0.3),
    );
    m.prism(
        v3(0.0, -0.13, 0.0),
        v3(0.0, -0.05, 0.0),
        0.05,
        0.05,
        6,
        mtl(tex::FLAT, [1.0, 0.85, 0.6]).glow(glow),
    );
}

/// A face with its corners turned so it faces away from `inside`.
pub(crate) fn quad_out(m: &mut Mesh, mut p: [V3; 4], inside: V3, mt: &Mtl) {
    let n = p[1].sub(p[0]).cross(p[2].sub(p[0]));
    let c = p[0].add(p[1]).add(p[2]).add(p[3]).scale(0.25);
    if n.dot(c.sub(inside)) < 0.0 {
        p.swap(1, 3);
    }
    let uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    m.quad(p, uv, mt);
}

/// Rings of (x, y) at each z, joined into a closed skin with its ends capped.
pub(crate) fn loft(m: &mut Mesh, sections: &[(f32, Vec<(f32, f32)>)], mt: Mtl) {
    let mid = |s: &(f32, Vec<(f32, f32)>)| {
        let n = s.1.len() as f32;
        let (sx, sy) = s.1.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        v3(sx / n, sy / n, s.0)
    };
    for w in sections.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let inside = mid(a).add(mid(b)).scale(0.5);
        let n = a.1.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let q = [
                v3(a.1[i].0, a.1[i].1, a.0),
                v3(a.1[j].0, a.1[j].1, a.0),
                v3(b.1[j].0, b.1[j].1, b.0),
                v3(b.1[i].0, b.1[i].1, b.0),
            ];
            quad_out(m, q, inside, &mt);
        }
    }
    for (k, s) in [(0usize, -1.0f32), (sections.len() - 1, 1.0)] {
        let sec = &sections[k];
        let c = mid(sec);
        let inside = c.sub(v3(0.0, 0.0, s));
        let n = sec.1.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let a = v3(sec.1[i].0, sec.1[i].1, sec.0);
            let b = v3(sec.1[j].0, sec.1[j].1, sec.0);
            quad_out(m, [c, a, b, c.add(b.sub(c).scale(0.001))], inside, &mt);
        }
    }
}

fn car(m: &mut Mesh) {
    // An old estate car left to rot, its nose toward -z: a long bonnet, a
    // raked windscreen, a glass cabin to the square back, chrome bumpers,
    // round lamps, a grille, wheel arches and tyres gone soft.
    let paint = mtl(tex::PLASTER, [0.3, 0.1, 0.085]).density(0.8);
    let rust = mtl(tex::RUST, [0.45, 0.3, 0.22]).density(2.5);
    let chrome = mtl(tex::METAL, [0.62, 0.62, 0.6]).density(3.0);
    let glass = mtl(tex::GLASS, [0.13, 0.15, 0.17]);
    let rubber = mtl(tex::FLAT, [0.035, 0.035, 0.035]);
    let dark = mtl(tex::FLAT, [0.015, 0.015, 0.015]);
    let half = |z: f32| {
        if z < -1.7 {
            0.88 - (-1.7 - z) * 0.33
        } else if z > 1.75 {
            0.88 - (z - 1.75) * 0.3
        } else {
            0.88
        }
    };
    let top = |z: f32| {
        if z < -0.78 {
            let k = (z + 2.0) / 1.22;
            0.74 + k.sqrt() * 0.16
        } else if z > 1.9 {
            0.86
        } else {
            0.9
        }
    };
    let zs = [
        -2.0f32, -1.98, -1.94, -1.86, -1.72, -1.5, -1.2, -0.78, 0.0, 1.0, 1.75, 1.9, 1.97, 2.0,
    ];
    let sections: Vec<(f32, Vec<(f32, f32)>)> = zs
        .iter()
        .map(|&z| {
            let w = half(z);
            let t = top(z);
            let b = if z.abs() > 1.9 { 0.34 } else { 0.27 };
            (
                z,
                vec![
                    (-w + 0.03, b),
                    (-w - 0.01, 0.52),
                    (-w, t - 0.12),
                    (-w + 0.08, t),
                    (w - 0.08, t),
                    (w, t - 0.12),
                    (w + 0.01, 0.52),
                    (w - 0.03, b),
                ],
            )
        })
        .collect();
    loft(m, &sections, paint);
    // The cabin: windscreen, side glass, the roof and its pillars.
    let (bz0, bz1, rz0) = (-0.8f32, 1.88f32, -0.18f32);
    let (yb, yr) = (0.9f32, 1.4f32);
    let (wb, wr) = (0.84f32, 0.74f32);
    let cin = v3(0.0, 1.1, 0.5);
    quad_out(
        m,
        [
            v3(-wb, yb, bz0),
            v3(wb, yb, bz0),
            v3(wr, yr, rz0),
            v3(-wr, yr, rz0),
        ],
        cin,
        &glass,
    );
    for s in [-1.0f32, 1.0] {
        quad_out(
            m,
            [
                v3(s * wb, yb, bz0),
                v3(s * wb, yb, bz1),
                v3(s * wr, yr, bz1 - 0.04),
                v3(s * wr, yr, rz0),
            ],
            cin,
            &glass,
        );
        // Pillars, the roof's edge and the chrome along the waist.
        m.tube(
            v3(s * wb, yb, bz0),
            v3(s * wr, yr, rz0),
            0.035,
            0.03,
            6,
            v3(s, 0.0, 0.0),
            paint,
        );
        for z in [0.42f32, 1.18] {
            m.obox(
                v3(s * (wb + wr) * 0.5 + s * 0.005, (yb + yr) * 0.5, z),
                v3(0.0, 0.0, 0.05),
                v3(s * (wr - wb) * 0.5, (yr - yb) * 0.5, 0.0),
                v3(0.012, 0.0, 0.0),
                paint,
            );
        }
        m.obox(
            v3(s * (wb + wr) * 0.5 + s * 0.005, (yb + yr) * 0.5, bz1 - 0.04),
            v3(0.0, 0.0, 0.06),
            v3(s * (wr - wb) * 0.5, (yr - yb) * 0.5, 0.0),
            v3(0.012, 0.0, 0.0),
            paint,
        );
        m.tube(
            v3(s * (half(-1.6) + 0.012), 0.8, -1.6),
            v3(s * (half(1.7) + 0.012), 0.8, 1.7),
            0.012,
            0.012,
            4,
            v3(s, 0.0, 0.0),
            chrome,
        );
        // Door seams and handles.
        for z in [-0.78f32, 0.42, 1.18] {
            m.cuboid(
                v3(s * 0.885 - 0.006, 0.34, z - 0.006),
                v3(s * 0.885 + 0.006, 0.88, z + 0.006),
                dark,
            );
        }
        for z in [0.2f32, 0.98] {
            m.cuboid(
                v3(s * 0.89 - 0.012, 0.76, z - 0.07),
                v3(s * 0.89 + 0.012, 0.785, z + 0.01),
                chrome,
            );
        }
        // A wing mirror on its stalk.
        m.tube(
            v3(s * 0.86, 0.92, -0.7),
            v3(s * 1.0, 1.0, -0.72),
            0.012,
            0.012,
            4,
            v3(0.0, 1.0, 0.0),
            chrome,
        );
        m.prism(
            v3(s * 1.0, 1.0, -0.74),
            v3(s * 1.0, 1.0, -0.7),
            0.055,
            0.055,
            10,
            chrome,
        );
    }
    m.bevel(
        v3(-wr - 0.02, yr - 0.01, rz0 - 0.03),
        v3(wr + 0.02, yr + 0.05, bz1),
        0.025,
        &paint,
    );
    for x in [-0.45f32, 0.0, 0.45] {
        m.cuboid(
            v3(x - 0.015, yr + 0.05, 0.1),
            v3(x + 0.015, yr + 0.07, 1.7),
            chrome,
        );
    }
    quad_out(
        m,
        [
            v3(-wb + 0.04, yb + 0.02, bz1 + 0.005),
            v3(wb - 0.04, yb + 0.02, bz1 + 0.005),
            v3(wr - 0.02, yr - 0.02, bz1 + 0.005),
            v3(-wr + 0.02, yr - 0.02, bz1 + 0.005),
        ],
        v3(0.0, 1.1, 0.0),
        &glass,
    );
    // A tailgate seam and its handle.
    m.cuboid(
        v3(-0.78, 0.86, bz1 + 0.006),
        v3(0.78, 0.875, bz1 + 0.014),
        dark,
    );
    m.cuboid(v3(-0.12, 0.8, 1.97), v3(0.12, 0.83, 2.01), chrome);
    // The nose: grille, round lamps, bumper and its overriders.
    m.cuboid(v3(-0.44, 0.44, -2.01), v3(0.44, 0.7, -1.99), chrome);
    m.cuboid(v3(-0.41, 0.46, -2.02), v3(0.41, 0.68, -2.0), dark);
    for i in 0..9 {
        let x = -0.36 + i as f32 * 0.09;
        m.cuboid(
            v3(x - 0.008, 0.46, -2.025),
            v3(x + 0.008, 0.68, -2.01),
            chrome,
        );
    }
    for s in [-1.0f32, 1.0] {
        let c = v3(s * 0.6, 0.64, -1.98);
        m.prism(c, c.add(v3(0.0, 0.0, -0.05)), 0.11, 0.115, 16, chrome);
        m.prism(
            c.add(v3(0.0, 0.0, -0.05)),
            c.add(v3(0.0, 0.0, -0.06)),
            0.09,
            0.07,
            16,
            mtl(tex::GLASS, [0.55, 0.52, 0.42]).glow(0.02),
        );
        m.prism(
            v3(s * 0.62, 0.45, -1.97),
            v3(s * 0.62, 0.45, -2.01),
            0.035,
            0.035,
            8,
            mtl(tex::GLASS, [0.6, 0.38, 0.1]),
        );
        // Rear lamps.
        m.cuboid(
            v3(s * 0.62 - 0.08, 0.52, 1.95),
            v3(s * 0.62 + 0.08, 0.78, 2.01),
            mtl(tex::GLASS, [0.42, 0.05, 0.04]).glow(0.01),
        );
        for z in [-2.11f32, 2.11] {
            m.prism(
                v3(s * 0.36, 0.3, z),
                v3(s * 0.36, 0.48, z),
                0.04,
                0.03,
                8,
                chrome,
            );
        }
    }
    for z in [-2.07f32, 2.07] {
        m.prism(
            v3(-0.9, 0.36, z),
            v3(0.9, 0.36, z),
            0.055,
            0.055,
            10,
            chrome,
        );
        for s in [-1.0f32, 1.0] {
            m.tube(
                v3(s * 0.9, 0.36, z),
                v3(s * 0.94, 0.36, z - z.signum() * -0.12),
                0.05,
                0.04,
                8,
                v3(0.0, 1.0, 0.0),
                chrome,
            );
        }
    }
    // A number plate on the boot, letters long gone.
    m.cuboid(
        v3(-0.26, 0.52, 2.0),
        v3(0.26, 0.64, 2.012),
        mtl(tex::PAPER, [0.5, 0.48, 0.42]),
    );
    // Wheel arches (dark mouths with a lip) and the tyres in them.
    let tau = core::f32::consts::TAU;
    for (x, z) in [(-1.0f32, -1.3f32), (1.0, -1.3), (-1.0, 1.32), (1.0, 1.32)] {
        let side = x * (half(z) + 0.015);
        let hub = v3(side, 0.32, z);
        let steps = 12;
        for i in 0..steps {
            let a0 = i as f32 / steps as f32 * tau * 0.5;
            let a1 = (i + 1) as f32 / steps as f32 * tau * 0.5;
            let r = 0.4;
            let p0 = v3(side, 0.32 + a0.sin() * r, z + a0.cos() * r);
            let p1 = v3(side, 0.32 + a1.sin() * r, z + a1.cos() * r);
            quad_out(
                m,
                [hub, p0, p1, hub.add(p1.sub(hub).scale(0.001))],
                v3(0.0, 0.5, z),
                &dark,
            );
            let lip = |a: f32| v3(side + x * 0.03, 0.32 + a.sin() * 0.42, z + a.cos() * 0.42);
            m.tube(
                lip(a0),
                lip(a1),
                0.03,
                0.03,
                4,
                v3(x, 0.0, 0.0),
                if i % 5 == 2 { rust } else { paint },
            );
        }
        let (xi, xo) = (x * 0.68, x * (half(z) + 0.07));
        // Tyres sag a little: the bottom is flattened.
        m.prism(v3(xi, 0.31, z), v3(xo, 0.31, z), 0.31, 0.31, 18, rubber);
        m.cuboid(
            v3(xi.min(xo), 0.0, z - 0.2),
            v3(xi.max(xo), 0.06, z + 0.2),
            rubber,
        );
        m.prism(
            v3(xo, 0.31, z),
            v3(xo + x * 0.012, 0.31, z),
            0.2,
            0.18,
            16,
            chrome,
        );
        m.prism(
            v3(xo + x * 0.012, 0.31, z),
            v3(xo + x * 0.03, 0.31, z),
            0.06,
            0.03,
            8,
            chrome,
        );
    }
    // Rust bleeding along the sills.
    for s in [-1.0f32, 1.0] {
        m.cuboid(
            v3(s * 0.885 - 0.01, 0.27, -0.85),
            v3(s * 0.885 + 0.01, 0.36, 0.85),
            rust,
        );
    }
}

pub(crate) fn grandfather_clock(m: &mut Mesh) {
    // Front toward -z. A plinth on bracket feet, a narrow trunk (its glass
    // door is drawn with the moving parts), a hood with turned columns, a
    // painted dial and a broken-arch top with three brass finials.
    let case = mtl(tex::WOOD, [0.36, 0.2, 0.12]).density(2.5);
    let dark = mtl(tex::WOOD, [0.2, 0.11, 0.07]).density(2.5);
    let brass = mtl(tex::METAL, [0.7, 0.55, 0.28]).density(3.0);
    for (x, z) in [
        (-0.24f32, -0.19f32),
        (0.24, -0.19),
        (-0.24, 0.17),
        (0.24, 0.17),
    ] {
        m.cuboid(
            v3(x - 0.04, 0.0, z - 0.03),
            v3(x + 0.04, 0.07, z + 0.03),
            dark,
        );
    }
    m.cuboid(v3(-0.27, 0.07, -0.22), v3(0.27, 0.36, 0.2), case);
    m.cuboid(v3(-0.29, 0.34, -0.24), v3(0.29, 0.4, 0.21), dark);
    m.cuboid(v3(-0.18, 0.14, -0.225), v3(0.18, 0.3, -0.22), dark);
    // The trunk: sides and back, open at the front for the door.
    m.cuboid(v3(-0.21, 0.4, -0.17), v3(-0.17, 1.45, 0.18), case);
    m.cuboid(v3(0.17, 0.4, -0.17), v3(0.21, 1.45, 0.18), case);
    m.cuboid(v3(-0.21, 0.4, 0.14), v3(0.21, 1.45, 0.18), case);
    m.cuboid(v3(-0.17, 0.4, -0.17), v3(0.17, 0.42, 0.14), dark);
    m.cuboid(
        v3(-0.17, 0.42, 0.12),
        v3(0.17, 1.45, 0.14),
        mtl(tex::FLAT, [0.05, 0.035, 0.025]),
    );
    m.cuboid(v3(-0.25, 1.43, -0.22), v3(0.25, 1.5, 0.2), dark);
    // The hood: a box round the dial, columns at its corners.
    m.cuboid(v3(-0.25, 1.5, -0.18), v3(0.25, 1.98, 0.19), case);
    for x in [-0.23f32, 0.23] {
        m.prism(v3(x, 1.5, -0.2), v3(x, 1.98, -0.2), 0.022, 0.022, 8, dark);
        m.prism(v3(x, 1.5, -0.2), v3(x, 1.53, -0.2), 0.03, 0.03, 8, brass);
        m.prism(v3(x, 1.95, -0.2), v3(x, 1.98, -0.2), 0.03, 0.03, 8, brass);
    }
    // The dial: a brass bezel, a yellowed face, the hours as ticks.
    let c = v3(0.0, 1.74, -0.19);
    m.prism(c, c.add(v3(0.0, 0.0, -0.012)), 0.19, 0.19, 24, brass);
    m.prism(
        c.add(v3(0.0, 0.0, -0.012)),
        c.add(v3(0.0, 0.0, -0.016)),
        0.17,
        0.17,
        24,
        mtl(tex::CONCRETE, [0.8, 0.74, 0.58]).density(0.3),
    );
    for h in 0..12 {
        let a = h as f32 / 12.0 * core::f32::consts::TAU;
        let (s, co) = a.sin_cos();
        let (r0, r1) = if h % 3 == 0 {
            (0.12, 0.16)
        } else {
            (0.14, 0.16)
        };
        m.tube(
            c.add(v3(s * r0, co * r0, -0.017)),
            c.add(v3(s * r1, co * r1, -0.017)),
            0.006,
            0.006,
            3,
            v3(0.0, 0.0, -1.0),
            BLACK,
        );
    }
    // The broken arch over it, and the finials.
    for s in [-1.0f32, 1.0] {
        m.obox(
            v3(s * 0.15, 2.04, 0.0),
            v3(0.11, s * -0.035, 0.0),
            v3(0.03, 0.06, 0.0),
            v3(0.0, 0.0, 0.19),
            case,
        );
        m.prism(
            v3(s * 0.25, 1.98, -0.1),
            v3(s * 0.25, 2.05, -0.1),
            0.025,
            0.02,
            8,
            brass,
        );
        m.prism(
            v3(s * 0.25, 2.05, -0.1),
            v3(s * 0.25, 2.1, -0.1),
            0.02,
            0.0,
            8,
            brass,
        );
    }
    m.prism(
        v3(0.0, 2.05, -0.1),
        v3(0.0, 2.12, -0.1),
        0.03,
        0.025,
        8,
        brass,
    );
    m.prism(
        v3(0.0, 2.12, -0.1),
        v3(0.0, 2.2, -0.1),
        0.025,
        0.0,
        8,
        brass,
    );
}

pub(crate) fn fireplace(m: &mut Mesh) {
    let brick = mtl(tex::BRICK, W).density(2.0);
    m.cuboid(v3(-0.9, 0.0, -0.1), v3(-0.5, 1.2, 0.35), brick);
    m.cuboid(v3(0.5, 0.0, -0.1), v3(0.9, 1.2, 0.35), brick);
    m.cuboid(v3(-0.9, 0.8, -0.1), v3(0.9, 1.2, 0.35), brick);
    m.cuboid(v3(-1.0, 1.2, -0.2), v3(1.0, 1.3, 0.35), DARK_WOOD);
    m.cuboid(v3(-0.5, 0.0, 0.1), v3(0.5, 0.8, 0.35), BLACK);
    // Embers.
    for i in 0..5 {
        let x = -0.3 + i as f32 * 0.15;
        m.cuboid(
            v3(x, 0.02, 0.0),
            v3(x + 0.1, 0.07, 0.15),
            mtl(tex::FLAT, [1.0, 0.3, 0.05]).glow(1.2),
        );
    }
    m.cuboid(v3(-0.5, 1.3, 0.25), v3(0.5, 2.9, 0.35), brick);
}

pub(crate) fn bathtub(m: &mut Mesh, water: [f32; 3]) {
    m.cuboid(v3(-0.4, 0.0, -0.85), v3(0.4, 0.55, 0.85), CERAMIC);
    m.cuboid(
        v3(-0.33, 0.35, -0.78),
        v3(0.33, 0.551, 0.78),
        mtl(tex::FLAT, water).glow(0.02),
    );
}

pub(crate) fn toilet(m: &mut Mesh) {
    m.cuboid(v3(-0.18, 0.0, -0.25), v3(0.18, 0.42, 0.15), CERAMIC);
    m.cuboid(v3(-0.2, 0.42, -0.28), v3(0.2, 0.46, 0.15), CERAMIC);
    m.cuboid(v3(-0.22, 0.42, 0.12), v3(0.22, 0.85, 0.3), CERAMIC);
}

pub(crate) fn sink(m: &mut Mesh) {
    m.cuboid(
        v3(-0.3, 0.0, -0.22),
        v3(0.3, 0.8, 0.25),
        mtl(tex::WOOD, [0.8, 0.8, 0.8]).density(2.0),
    );
    m.cuboid(v3(-0.32, 0.8, -0.25), v3(0.32, 0.88, 0.27), CERAMIC);
    m.cuboid(v3(-0.03, 0.88, 0.15), v3(0.03, 1.05, 0.2), METAL_M);
}

pub(crate) fn mirror(m: &mut Mesh, broken: bool) {
    m.cuboid_faces(
        v3(-0.3, 0.0, 0.0),
        v3(0.3, 0.7, 0.03),
        [
            Some(DARK_WOOD),
            Some(DARK_WOOD),
            Some(DARK_WOOD),
            Some(DARK_WOOD),
            Some(
                mtl(
                    tex::GLASS,
                    if broken {
                        [0.5, 0.45, 0.45]
                    } else {
                        [0.8, 0.85, 0.9]
                    },
                )
                .glow(0.04),
            ),
            Some(DARK_WOOD),
        ],
    );
}

pub(crate) fn boxes_pile(m: &mut Mesh, seed: u32) {
    let mut rng = Rng::new(seed);
    let card = |t: f32| mtl(tex::BOARDS, [0.55 * t, 0.45 * t, 0.3 * t]).density(2.0);
    let mut y = 0.0;
    for _ in 0..(2 + rng.below(2)) {
        let (w, h, d) = (
            0.35 + rng.f() * 0.25,
            0.3 + rng.f() * 0.2,
            0.35 + rng.f() * 0.2,
        );
        let (ox, oz) = (rng.s() * 0.08, rng.s() * 0.08);
        m.cuboid(
            v3(ox - w, y, oz - d),
            v3(ox + w, y + h, oz + d),
            card(0.7 + rng.f() * 0.4),
        );
        y += h;
    }
}

pub(crate) fn dress_form(m: &mut Mesh) {
    m.prism(v3(0.0, 0.0, 0.0), v3(0.0, 0.9, 0.0), 0.02, 0.02, 4, BLACK);
    m.prism(v3(0.0, 0.0, 0.0), v3(0.0, 0.04, 0.0), 0.25, 0.25, 6, BLACK);
    m.prism(
        v3(0.0, 0.85, 0.0),
        v3(0.0, 1.25, 0.0),
        0.2,
        0.15,
        8,
        mtl(tex::FABRIC, [0.6, 0.55, 0.45]).density(2.0),
    );
    m.prism(
        v3(0.0, 1.25, 0.0),
        v3(0.0, 1.5, 0.0),
        0.15,
        0.2,
        8,
        mtl(tex::FABRIC, [0.6, 0.55, 0.45]).density(2.0),
    );
    m.prism(
        v3(0.0, 1.5, 0.0),
        v3(0.0, 1.58, 0.0),
        0.2,
        0.05,
        8,
        mtl(tex::FABRIC, [0.6, 0.55, 0.45]).density(2.0),
    );
}

pub(crate) fn boiler(m: &mut Mesh) {
    // An old coal boiler, front toward -z: a riveted drum on a brick
    // plinth, a domed top, the firebox door with the fire showing through
    // its slots, a pressure gauge, valves, and pipes up into the dark.
    let iron = mtl(tex::RUST, [0.5, 0.42, 0.36]).density(1.6);
    let black = mtl(tex::METAL, [0.14, 0.13, 0.12]).density(2.0);
    let brass = mtl(tex::METAL, [0.62, 0.48, 0.25]).density(3.0);
    let fire = mtl(tex::FLAT, [1.0, 0.32, 0.06]).glow(1.0);
    const COAL: Mtl = mtl(tex::FLAT, [0.03, 0.03, 0.03]);
    m.cuboid(
        v3(-0.6, 0.0, -0.6),
        v3(0.6, 0.3, 0.6),
        mtl(tex::BRICK, [0.42, 0.3, 0.26]).density(1.5),
    );
    m.lathe(
        v3(0.0, 0.3, 0.0),
        v3(1.0, 0.0, 0.0),
        v3(0.0, 1.0, 0.0),
        v3(0.0, 0.0, 1.0),
        &[
            (0.0, 0.52, 0.52, 0.0),
            (0.08, 0.54, 0.54, 0.0),
            (0.1, 0.52, 0.52, 0.0),
            (0.75, 0.52, 0.52, 0.0),
            (0.77, 0.54, 0.54, 0.0),
            (0.79, 0.52, 0.52, 0.0),
            (1.5, 0.52, 0.52, 0.0),
            (1.52, 0.54, 0.54, 0.0),
            (1.54, 0.5, 0.5, 0.0),
            (1.72, 0.42, 0.42, 0.0),
            (1.84, 0.24, 0.24, 0.0),
            (1.88, 0.0, 0.0, 0.0),
        ],
        20,
        &|_, _| 0.0,
        iron,
    );
    // Rivets round each seam.
    for y in [0.39f32, 1.08, 1.82] {
        for k in 0..18 {
            let a = k as f32 / 18.0 * core::f32::consts::TAU;
            let p = v3(a.cos() * 0.545, y, a.sin() * 0.545);
            m.prism(
                p,
                p.add(v3(a.cos() * 0.015, 0.0, a.sin() * 0.015)),
                0.012,
                0.008,
                5,
                black,
            );
        }
    }
    // The firebox door: a black plate, the slots glowing, a handle.
    m.cuboid(v3(-0.25, 0.42, -0.56), v3(0.25, 0.82, -0.52), black);
    for k in 0..5 {
        let x = -0.17 + k as f32 * 0.085;
        m.cuboid(
            v3(x - 0.018, 0.5, -0.565),
            v3(x + 0.018, 0.62, -0.555),
            fire,
        );
    }
    m.cuboid(v3(0.12, 0.68, -0.6), v3(0.22, 0.7, -0.56), brass);
    // An ash pan under it, spilling.
    m.cuboid(v3(-0.3, 0.3, -0.62), v3(0.3, 0.38, -0.5), black);
    m.cuboid(
        v3(-0.4, 0.0, -0.9),
        v3(0.35, 0.03, -0.6),
        mtl(tex::DIRT, [0.18, 0.17, 0.16]),
    );
    // The gauge, its needle well past the red.
    let g = v3(0.28, 1.45, -0.5);
    m.tube(
        v3(0.25, 1.3, -0.48),
        g.add(v3(0.0, -0.08, 0.0)),
        0.012,
        0.012,
        5,
        v3(1.0, 0.0, 0.0),
        brass,
    );
    m.prism(g, g.add(v3(0.0, 0.0, -0.04)), 0.09, 0.09, 16, brass);
    m.prism(
        g.add(v3(0.0, 0.0, -0.04)),
        g.add(v3(0.0, 0.0, -0.045)),
        0.075,
        0.075,
        16,
        mtl(tex::PAPER, [0.7, 0.66, 0.55]),
    );
    m.cuboid(
        v3(0.33, 1.4, -0.547),
        v3(0.36, 1.43, -0.546),
        mtl(tex::FLAT, [0.6, 0.05, 0.04]),
    );
    m.tube(
        g.add(v3(0.0, 0.0, -0.048)),
        g.add(v3(0.06, 0.035, -0.048)),
        0.005,
        0.004,
        3,
        v3(0.0, 0.0, 1.0),
        COAL,
    );
    // The flue and two pipes, with elbows and a valve wheel each.
    m.prism(v3(0.0, 2.15, 0.0), v3(0.0, 2.9, 0.0), 0.11, 0.11, 10, black);
    m.prism(v3(0.0, 2.15, 0.0), v3(0.0, 2.2, 0.0), 0.15, 0.15, 10, black);
    for (s, h) in [(-1.0f32, 1.25f32), (1.0, 0.95)] {
        let a = v3(s * 0.52, h, 0.1);
        let b = v3(s * 0.95, h, 0.1);
        m.prism(a, b, 0.05, 0.05, 8, iron);
        m.prism(b, v3(s * 0.95, 2.9, 0.1), 0.05, 0.05, 8, iron);
        m.prism(
            b.add(v3(-s * 0.05, 0.0, 0.0)),
            b.add(v3(s * 0.05, 0.0, 0.0)),
            0.07,
            0.07,
            8,
            black,
        );
        let w = v3(s * 0.75, h, 0.1 - 0.12);
        m.tube(
            v3(s * 0.75, h, 0.1),
            w,
            0.02,
            0.02,
            5,
            v3(1.0, 0.0, 0.0),
            brass,
        );
        for k in 0..6 {
            let a0 = k as f32 / 6.0 * core::f32::consts::TAU;
            let a1 = (k + 1) as f32 / 6.0 * core::f32::consts::TAU;
            let r = 0.09;
            m.tube(
                w.add(v3(a0.cos() * r, a0.sin() * r, 0.0)),
                w.add(v3(a1.cos() * r, a1.sin() * r, 0.0)),
                0.012,
                0.012,
                4,
                v3(0.0, 0.0, 1.0),
                mtl(tex::FLAT, [0.42, 0.05, 0.04]),
            );
        }
    }
    // Coal heaped by it, and the shovel left in it.
    for k in 0..14 {
        let a = k as f32 * 2.4;
        let r = 0.12 + (k % 4) as f32 * 0.06;
        let p = v3(
            -0.85 + a.cos() * r,
            0.04 + (3 - k % 4) as f32 * 0.035,
            -0.6 + a.sin() * r,
        );
        m.bevel(
            p.sub(v3(0.06, 0.04, 0.05)),
            p.add(v3(0.06, 0.04, 0.05)),
            0.02,
            &COAL,
        );
    }
    m.tube(
        v3(-0.75, 0.12, -0.55),
        v3(-0.6, 0.9, -0.35),
        0.016,
        0.016,
        5,
        v3(1.0, 0.0, 0.0),
        mtl(tex::WOOD, [0.4, 0.3, 0.2]),
    );
    m.obox(
        v3(-0.78, 0.08, -0.6),
        v3(0.1, 0.0, 0.0),
        v3(0.0, 0.02, 0.05),
        v3(0.0, 0.0, 0.08),
        black,
    );
}

pub(crate) fn chair_with_ropes(m: &mut Mesh) {
    chair(m);
    let rope = mtl(tex::FABRIC, [0.6, 0.5, 0.3]).density(4.0);
    m.cuboid(v3(-0.23, 0.5, 0.14), v3(0.23, 0.55, 0.24), rope);
    m.cuboid(v3(-0.23, 0.78, 0.14), v3(0.23, 0.83, 0.24), rope);
    m.cuboid(v3(-0.22, 0.2, -0.22), v3(-0.18, 0.25, -0.18), rope);
    m.cuboid(v3(0.18, 0.2, -0.22), v3(0.22, 0.25, -0.18), rope);
    // A dark stain under it.
    m.cuboid(
        v3(-0.6, 0.005, -0.5),
        v3(0.5, 0.01, 0.6),
        mtl(tex::FLAT, [0.12, 0.02, 0.02]),
    );
}

pub(crate) fn cage(m: &mut Mesh) {
    let bar = RUST_M;
    for i in 0..9 {
        let t = -0.8 + i as f32 * 0.2;
        m.cuboid(v3(t - 0.015, 0.0, -0.8), v3(t + 0.015, 1.6, -0.77), bar);
        m.cuboid(v3(t - 0.015, 0.0, 0.77), v3(t + 0.015, 1.6, 0.8), bar);
        m.cuboid(v3(-0.8, 0.0, t - 0.015), v3(-0.77, 1.6, t + 0.015), bar);
    }
    m.cuboid(v3(-0.8, 1.58, -0.8), v3(0.8, 1.62, 0.8), bar);
    m.cuboid(
        v3(-0.75, 0.0, -0.75),
        v3(0.75, 0.04, 0.75),
        mtl(tex::FABRIC, [0.3, 0.28, 0.22]),
    );
}

pub(crate) fn freezer(m: &mut Mesh) {
    m.cuboid(
        v3(-0.75, 0.0, -0.4),
        v3(0.75, 0.9, 0.4),
        mtl(tex::METAL, [0.8, 0.8, 0.75]).density(1.0),
    );
    m.cuboid(
        v3(-0.77, 0.9, -0.42),
        v3(0.77, 0.97, 0.42),
        mtl(tex::METAL, [0.7, 0.7, 0.65]).density(1.0),
    );
    m.cuboid(v3(-0.2, 0.8, -0.44), v3(0.2, 0.85, -0.42), BLACK);
}

pub(crate) fn trunk(m: &mut Mesh) {
    m.cuboid(
        v3(-0.55, 0.0, -0.32),
        v3(0.55, 0.55, 0.32),
        mtl(tex::WOOD, [0.5, 0.35, 0.25]).density(2.0),
    );
    m.cuboid(v3(-0.57, 0.55, -0.34), v3(0.57, 0.62, 0.34), DARK_WOOD);
    for x in [-0.4, 0.4] {
        m.cuboid(
            v3(x - 0.03, 0.0, -0.335),
            v3(x + 0.03, 0.62, 0.335),
            METAL_M,
        );
    }
}

pub(crate) fn crib(m: &mut Mesh) {
    let w = mtl(tex::FLAT, [0.65, 0.6, 0.55]);
    m.cuboid(v3(-0.4, 0.3, -0.65), v3(0.4, 0.35, 0.65), w);
    for i in 0..13 {
        let z = -0.6 + i as f32 * 0.1;
        m.cuboid(v3(-0.42, 0.0, z - 0.012), v3(-0.39, 0.95, z + 0.012), w);
        if i != 6 && i != 7 {
            m.cuboid(v3(0.39, 0.0, z - 0.012), v3(0.42, 0.95, z + 0.012), w);
        }
    }
    // The top rails round the edge, open over the mattress.
    for sx in [-1.0f32, 1.0] {
        m.cuboid(
            v3(sx * 0.42 - 0.03, 0.9, -0.66),
            v3(sx * 0.42 + 0.03, 0.95, 0.66),
            w,
        );
    }
    // Head and foot: corner posts, two rails and slats between.
    for sz in [-1.0f32, 1.0] {
        let z = sz * 0.65;
        for sx in [-1.0f32, 1.0] {
            m.cuboid(
                v3(sx * 0.42 - 0.03, 0.0, z - 0.03),
                v3(sx * 0.42 + 0.03, 1.02, z + 0.03),
                w,
            );
        }
        for y in [0.28f32, 0.9] {
            m.cuboid(v3(-0.42, y, z - 0.02), v3(0.42, y + 0.06, z + 0.02), w);
        }
        for i in 0..7 {
            let x = -0.3 + i as f32 * 0.1;
            m.cuboid(
                v3(x - 0.012, 0.3, z - 0.012),
                v3(x + 0.012, 0.92, z + 0.012),
                w,
            );
        }
    }
}

pub(crate) fn workbench(m: &mut Mesh) {
    table(m, 1.8, 0.7, 0.9, WOOD_M);
    m.cuboid(
        v3(-0.9, 0.9, 0.3),
        v3(0.9, 1.7, 0.35),
        mtl(tex::BOARDS, [0.6, 0.55, 0.5]).density(2.0),
    );
    for i in 0..6 {
        let x = -0.7 + i as f32 * 0.28;
        m.cuboid(v3(x, 1.25, 0.26), v3(x + 0.04, 1.45, 0.3), METAL_M);
    }
}

pub(crate) fn washing_machine(m: &mut Mesh) {
    m.cuboid(v3(-0.3, 0.0, -0.3), v3(0.3, 0.85, 0.3), WHITE);
    m.prism(
        v3(0.0, 0.42, -0.31),
        v3(0.0, 0.42, -0.3),
        0.18,
        0.18,
        10,
        mtl(tex::GLASS, W),
    );
}

pub(crate) fn fridge(m: &mut Mesh) {
    m.cuboid(
        v3(-0.35, 0.0, -0.33),
        v3(0.35, 1.8, 0.33),
        mtl(tex::METAL, [0.85, 0.85, 0.8]).density(1.0),
    );
    m.cuboid(v3(-0.35, 1.18, -0.34), v3(0.35, 1.2, -0.33), BLACK);
    m.cuboid(v3(0.25, 0.8, -0.38), v3(0.28, 1.1, -0.34), METAL_M);
}

pub(crate) fn stove(m: &mut Mesh) {
    m.cuboid(
        v3(-0.3, 0.0, -0.3),
        v3(0.3, 0.9, 0.3),
        mtl(tex::METAL, [0.5, 0.5, 0.48]).density(2.0),
    );
    for (x, z) in [(-0.13, -0.12), (0.13, -0.12), (-0.13, 0.12), (0.13, 0.12)] {
        m.prism(v3(x, 0.9, z), v3(x, 0.92, z), 0.09, 0.09, 8, BLACK);
    }
    m.cuboid(v3(-0.25, 0.15, -0.31), v3(0.25, 0.6, -0.3), BLACK);
}

pub(crate) fn rocking_horse(m: &mut Mesh) {
    let w = mtl(tex::WOOD, [0.7, 0.55, 0.4]).density(2.0);
    m.cuboid(v3(-0.08, 0.0, -0.45), v3(-0.05, 0.08, 0.45), w);
    m.cuboid(v3(0.05, 0.0, -0.45), v3(0.08, 0.08, 0.45), w);
    m.cuboid(v3(-0.1, 0.35, -0.3), v3(0.1, 0.55, 0.3), w);
    m.cuboid(v3(-0.07, 0.5, -0.45), v3(0.07, 0.8, -0.28), w);
    m.cuboid(v3(-0.06, 0.7, -0.55), v3(0.06, 0.8, -0.42), w);
    m.cuboid(v3(-0.08, 0.05, -0.25), v3(0.08, 0.35, -0.2), w);
    m.cuboid(v3(-0.08, 0.05, 0.2), v3(0.08, 0.35, 0.25), w);
}

pub(crate) fn railing(b: &mut Build, a: V3, c: V3) {
    let wood = mtl(tex::WOOD, [0.5, 0.4, 0.35]).density(2.0).room(b.room);
    b.mesh.cuboid(
        v3(a.x - 0.045, a.y + 0.88, a.z - 0.045),
        v3(c.x + 0.045, a.y + 0.95, c.z + 0.045),
        wood,
    );
    b.mesh.cuboid(
        v3(a.x - 0.03, a.y + 0.02, a.z - 0.03),
        v3(c.x + 0.03, a.y + 0.08, c.z + 0.03),
        wood,
    );
    let len = c.sub(a).len();
    let n = (len / 0.16) as u32;
    for i in 0..=n {
        let p = a.lerp(c, i as f32 / n.max(1) as f32);
        let end = i == 0 || i == n;
        if end {
            // Newel posts, with a ball on top.
            b.mesh.cuboid(
                v3(p.x - 0.05, a.y, p.z - 0.05),
                v3(p.x + 0.05, a.y + 1.05, p.z + 0.05),
                wood,
            );
            b.mesh.tube(
                v3(p.x, a.y + 1.05, p.z),
                v3(p.x, a.y + 1.15, p.z),
                0.05,
                0.0,
                10,
                v3(1.0, 0.0, 0.0),
                wood,
            );
            continue;
        }
        // A turned baluster: thin, swelling, thin.
        let y = |k: f32| v3(p.x, a.y + 0.08 + k * 0.8, p.z);
        b.mesh
            .tube(y(0.0), y(0.2), 0.018, 0.026, 8, v3(1.0, 0.0, 0.0), wood);
        b.mesh
            .tube(y(0.2), y(0.55), 0.026, 0.014, 8, v3(1.0, 0.0, 0.0), wood);
        b.mesh
            .tube(y(0.55), y(1.0), 0.014, 0.018, 8, v3(1.0, 0.0, 0.0), wood);
    }
    b.solid(
        v3(a.x - 0.05, a.y, a.z - 0.05),
        v3(c.x + 0.05, a.y + 1.0, c.z + 0.05),
    );
}

/// A flight of stairs in the box x0..x1, rising from h0 at z = za to h1 at
/// z = zb, drawn as steps over a solid side.
pub(crate) fn stairs(b: &mut Build, x0: f32, x1: f32, za: f32, zb: f32, h0: f32, h1: f32) {
    let steps = 15;
    let m = mtl(tex::WOOD, [0.75, 0.6, 0.5]).density(2.0).room(b.room);
    let dz = (zb - za) / steps as f32;
    let dh = (h1 - h0) / steps as f32;
    for i in 0..steps {
        let z = za + dz * i as f32;
        let top = h0 + dh * (i + 1) as f32;
        let (lo, hi) = (top.min(h0).min(h1), top);
        let lo = if dh > 0.0 { lo } else { top };
        let hi = if dh > 0.0 { hi } else { h0 + dh * i as f32 };
        b.mesh
            .cuboid(v3(x0, lo.min(hi) - 0.15, z), v3(x1, lo.max(hi), z + dz), m);
    }
    // The underside: a sloped plank so the stairs read as solid from below.
    let under = mtl(tex::PLASTER, [0.5, 0.48, 0.45]).room(b.room);
    b.mesh.quad(
        [
            v3(x0, h0 - 0.15, za),
            v3(x1, h0 - 0.15, za),
            v3(x1, h1 - 0.15, zb),
            v3(x0, h1 - 0.15, zb),
        ],
        [(0.0, 0.0), (1.0, 0.0), (1.0, 4.0), (0.0, 4.0)],
        &under,
    );
}

impl House {
    pub fn room_at(&self, p: V3) -> u8 {
        let lvl = level_of(p.y);
        for (i, r) in self.rooms.iter().enumerate().skip(1) {
            if (r.lvl == lvl || (i as u8 == PORCH && lvl == 1))
                && p.x >= r.x0
                && p.x < r.x1
                && p.z >= r.z0
                && p.z < r.z1
            {
                return i as u8;
            }
        }
        OUTSIDE
    }

    /// The rooms a light in `room` reaches.
    pub fn mask_for(&self, room: u8) -> u32 {
        let mut m = 1u32 << room;
        if let Some(r) = self.rooms.get(room as usize) {
            for o in r.open_to {
                m |= 1 << o;
            }
        }
        m
    }

    /// The floor under a point, if there is one within a step of it.
    pub fn floor_at(&self, x: f32, z: f32, y: f32, ladder: bool) -> Option<f32> {
        let mut best: Option<f32> = None;
        for w in &self.walks {
            if w.ladder && !ladder {
                continue;
            }
            if x >= w.x0 && x <= w.x1 && z >= w.z0 && z <= w.z1 {
                let h = w.height(z);
                if h <= y + 0.45 && best.map(|b| h > b).unwrap_or(true) {
                    best = Some(h);
                }
            }
        }
        best
    }

    /// Whether a line from a to b passes through something solid.
    pub fn blocked(&self, a: V3, b: V3, extra: &[Aabb]) -> bool {
        self.boxes
            .iter()
            .chain(extra.iter())
            .any(|bx| bx.hit(a, b).is_some())
    }

    /// Push a standing circle (feet at p.y, `r` round, `h` tall) out of
    /// everything solid. Returns the corrected position.
    pub fn collide(&self, mut p: V3, r: f32, h: f32, extra: &[Aabb]) -> V3 {
        for _ in 0..3 {
            for bx in self.boxes.iter().chain(extra.iter()) {
                if bx.max.y <= p.y + 0.35 || bx.min.y >= p.y + h || bx.max.y - bx.min.y < 0.15 {
                    continue;
                }
                let cx = clamp(p.x, bx.min.x, bx.max.x);
                let cz = clamp(p.z, bx.min.z, bx.max.z);
                let (dx, dz) = (p.x - cx, p.z - cz);
                let d2 = dx * dx + dz * dz;
                if d2 >= r * r {
                    continue;
                }
                if d2 > 1e-8 {
                    let d = d2.sqrt();
                    p.x = cx + dx / d * r;
                    p.z = cz + dz / d * r;
                } else {
                    // Centre inside the box: out by the shortest way.
                    let opts = [
                        (p.x - bx.min.x + r, -1.0, 0.0),
                        (bx.max.x - p.x + r, 1.0, 0.0),
                        (p.z - bx.min.z + r, 0.0, -1.0),
                        (bx.max.z - p.z + r, 0.0, 1.0),
                    ];
                    let mut best = opts[0];
                    for o in opts {
                        if o.0 < best.0 {
                            best = o;
                        }
                    }
                    p.x += best.1 * best.0;
                    p.z += best.2 * best.0;
                }
            }
        }
        p
    }

    /// The node nearest to p on its level that p can see.
    pub fn nearest_node(&self, p: V3, extra: &[Aabb]) -> usize {
        let lvl = level_of(p.y + 0.2);
        let mut best = (f32::MAX, 0usize);
        let mut fallback = (f32::MAX, 0usize);
        for (i, n) in self.nodes.iter().enumerate() {
            if level_of(n.y + 0.2) != lvl {
                continue;
            }
            let d = n.sub(p).len();
            if d < fallback.0 {
                fallback = (d, i);
            }
            if d < best.0
                && !self.blocked(p.add(v3(0.0, 1.0, 0.0)), n.add(v3(0.0, 1.0, 0.0)), extra)
            {
                best = (d, i);
            }
        }
        if best.0 < f32::MAX {
            best.1
        } else {
            fallback.1
        }
    }

    /// The shortest path between two nodes over the edges allowed now.
    pub fn path(&self, from: usize, to: usize, open: &dyn Fn(&Edge) -> bool) -> Vec<usize> {
        let n = self.nodes.len();
        let mut dist = vec![f32::MAX; n];
        let mut prev = vec![usize::MAX; n];
        let mut done = vec![false; n];
        if from >= n || to >= n {
            return Vec::new();
        }
        dist[from] = 0.0;
        for _ in 0..n {
            let mut u = usize::MAX;
            let mut best = f32::MAX;
            for i in 0..n {
                if !done[i] && dist[i] < best {
                    best = dist[i];
                    u = i;
                }
            }
            if u == usize::MAX || u == to {
                break;
            }
            done[u] = true;
            for e in &self.edges {
                let v = if e.a == u {
                    e.b
                } else if e.b == u {
                    e.a
                } else {
                    continue;
                };
                if !open(e) {
                    continue;
                }
                let d = dist[u] + self.nodes[u].sub(self.nodes[v]).len();
                if d < dist[v] {
                    dist[v] = d;
                    prev[v] = u;
                }
            }
        }
        if dist[to] == f32::MAX {
            return Vec::new();
        }
        let mut out = vec![to];
        let mut c = to;
        while prev[c] != usize::MAX {
            c = prev[c];
            out.push(c);
        }
        out.reverse();
        out
    }
}

// ---- building it ------------------------------------------------------------------

fn outside_of(rooms: &[Room], lvl: usize, x: f32, z: f32) -> bool {
    !rooms.iter().enumerate().skip(1).any(|(i, r)| {
        r.lvl == lvl && i as u8 != PORCH && x >= r.x0 && x < r.x1 && z >= r.z0 && z < r.z1
    })
}

/// Damp up the foot of every outside wall: a stained band, ragged at the
/// top, moss in the corner with the ground, a green streak here and there.
fn wall_feet(b: &mut Build, rooms: &[Room]) {
    b.room = OUTSIDE;
    let stain = mtl(tex::DIRT, [0.2, 0.22, 0.15]).density(1.5);
    let moss = mtl(tex::LEAF, [0.24, 0.32, 0.18]).density(8.0);
    let mut rng = Rng::new(5511);
    for wall in WALLS {
        if wall.lvl != 1 {
            continue;
        }
        let mut doors: Vec<(f32, f32)> = wall
            .gaps
            .iter()
            .filter(|g| g.bottom < 0.1)
            .map(|g| (g.at - g.w * 0.5, g.at + g.w * 0.5))
            .collect();
        doors.sort_by(|a, c| a.0.partial_cmp(&c.0).unwrap_or(core::cmp::Ordering::Equal));
        let mut t = wall.a;
        while t < wall.b - 0.05 {
            let step = (0.35 + rng.f() * 0.3).min(wall.b - t);
            let (t0, t1) = (t, t + step);
            t = t1;
            if doors.iter().any(|d| t1 > d.0 && t0 < d.1) {
                continue;
            }
            let mid = (t0 + t1) * 0.5;
            for side in [-1.0f32, 1.0] {
                let probe = wall.c + side * 0.4;
                let out = if wall.along_z {
                    outside_of(rooms, 1, probe, mid)
                } else {
                    outside_of(rooms, 1, mid, probe)
                };
                if !out {
                    continue;
                }
                let face = wall.c + side * (T * 0.5 + 0.006);
                let h = 0.25 + rng.f() * 0.35;
                let at = |s: f32, y: f32| {
                    if wall.along_z {
                        v3(face, y, s)
                    } else {
                        v3(s, y, face)
                    }
                };
                b.mesh.quad(
                    [
                        at(t0, -0.05),
                        at(t1, -0.05),
                        at(t1, h),
                        at(t0, h * 0.85 + 0.03),
                    ],
                    [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                    &stain,
                );
                if rng.f() < 0.5 {
                    let r = 0.05 + rng.f() * 0.07;
                    let c = at(mid + rng.s() * 0.1, -0.05);
                    let o = if wall.along_z {
                        v3(side * r, 0.0, 0.0)
                    } else {
                        v3(0.0, 0.0, side * r)
                    };
                    b.mesh.bevel(
                        c.sub(v3(r, 0.0, r)).add(o),
                        c.add(v3(r, r * 0.9, r)).add(o),
                        r * 0.5,
                        &moss,
                    );
                }
                if rng.f() < 0.08 {
                    let top = 1.2 + rng.f() * 1.4;
                    let s0 = mid - 0.05;
                    b.mesh.quad(
                        [
                            at(s0, h),
                            at(s0 + 0.1, h),
                            at(s0 + 0.08, top),
                            at(s0 + 0.02, top),
                        ],
                        [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                        &mtl(tex::DIRT, [0.18, 0.22, 0.14]).density(2.0),
                    );
                }
            }
        }
    }
}

pub fn build() -> House {
    let rooms = rooms();
    let mut b = Build {
        mesh: Mesh::new(),
        boxes: Vec::new(),
        room: 0,
        y: 0.0,
    };
    let room_at = |rooms: &[Room], lvl: usize, x: f32, z: f32| -> u8 {
        for (i, r) in rooms.iter().enumerate().skip(1) {
            if r.lvl == lvl && i as u8 != PORCH && x >= r.x0 && x < r.x1 && z >= r.z0 && z < r.z1 {
                return i as u8;
            }
        }
        OUTSIDE
    };
    let side_mtl = |rooms: &[Room], lvl: usize, x: f32, z: f32| -> Mtl {
        let r = room_at(rooms, lvl, x, z);
        let near = |f: (f32, f32, f32, f32)| {
            x > f.0 - 0.5 && x < f.2 + 0.5 && z > f.1 - 0.5 && z < f.3 + 0.5
        };
        let (gx0, gz0, gx1, gz1) = GROUNDS;
        let m = if r == OUTSIDE {
            if lvl == 0 {
                mtl(tex::BRICK, [0.5, 0.5, 0.5])
            } else if (x - gx0).abs() < 0.5
                || (x - gx1).abs() < 0.5
                || (z - gz0).abs() < 0.5
                || (z - gz1).abs() < 0.5
            {
                // The grounds' wall: old soot-black brick.
                mtl(tex::BRICK, [0.36, 0.34, 0.33]).density(0.8)
            } else if near(FOOTPRINTS[4]) {
                // The chapel's dressed stone.
                mtl(tex::CONCRETE, [0.66, 0.66, 0.64]).density(0.45)
            } else if near(FOOTPRINTS[3]) || near(FOOTPRINTS[5]) || near(FOOTPRINTS[6]) {
                mtl(tex::BRICK, [0.55, 0.42, 0.37])
            } else {
                rooms[0].wall
            }
        } else {
            rooms[r as usize].wall
        };
        m.room(r)
    };

    // Walls.
    let mut doors: Vec<DoorDef> = Vec::new();
    let mut windows: Vec<(usize, bool, f32, f32, f32, f32, f32, f32)> = Vec::new();
    for wall in WALLS {
        let y0 = LEVEL_Y[wall.lvl];
        let mut gaps: Vec<&Opening> = wall.gaps.iter().collect();
        gaps.sort_by(|a, c| {
            a.at.partial_cmp(&c.at)
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        // A box between t0 and t1 along the wall, from height ya to yb.
        // Where rooms meet along this wall: each side of a piece must face
        // one room, so pieces are cut there.
        let mut cuts: Vec<f32> = Vec::new();
        for r in rooms.iter().skip(1) {
            if r.lvl != wall.lvl {
                continue;
            }
            if wall.along_z {
                cuts.extend_from_slice(&[r.z0, r.z1]);
            } else {
                cuts.extend_from_slice(&[r.x0, r.x1]);
            }
        }
        let one_piece = |b: &mut Build, t0: f32, t1: f32, ya: f32, yb: f32| {
            let (a, c) = if wall.along_z {
                (
                    v3(wall.c - T * 0.5, y0 + ya, t0),
                    v3(wall.c + T * 0.5, y0 + yb, t1),
                )
            } else {
                (
                    v3(t0, y0 + ya, wall.c - T * 0.5),
                    v3(t1, y0 + yb, wall.c + T * 0.5),
                )
            };
            let mid = (t0 + t1) * 0.5;
            let (neg, pos) = if wall.along_z {
                (
                    side_mtl(&rooms, wall.lvl, wall.c - 0.3, mid),
                    side_mtl(&rooms, wall.lvl, wall.c + 0.3, mid),
                )
            } else {
                (
                    side_mtl(&rooms, wall.lvl, mid, wall.c - 0.3),
                    side_mtl(&rooms, wall.lvl, mid, wall.c + 0.3),
                )
            };
            let cap = Some(mtl(tex::WOOD, [0.5, 0.45, 0.4]).room(neg.room));
            let faces = if wall.along_z {
                [Some(neg), Some(pos), cap, cap, cap, cap]
            } else {
                [cap, cap, cap, cap, Some(neg), Some(pos)]
            };
            b.mesh.cuboid_faces(a, c, faces);
            b.solid(a, c);
            // Skirting boards and a cornice on each room's side of a full
            // wall: the lines that make a room read as built.
            if ya < 0.01 && yb > wall.h.min(WALL_H) - 0.01 {
                for (side, m) in [(-1.0f32, neg), (1.0, pos)] {
                    if matches!(
                        m.room,
                        OUTSIDE
                            | GARAGE
                            | BASEMENT
                            | BOILER
                            | CELLAR
                            | ATTIC
                            | PORCH
                            | CRYPT
                            | GREENHOUSE
                            | SCULLERY
                    ) {
                        continue;
                    }
                    let trim = mtl(tex::WOOD, [0.42, 0.37, 0.33]).density(3.0).room(m.room);
                    let face = wall.c + side * T * 0.5;
                    let strip = |b: &mut Build, h0: f32, h1: f32, out: f32| {
                        let (p, q) = if wall.along_z {
                            (v3(face, y0 + h0, t0), v3(face + side * out, y0 + h1, t1))
                        } else {
                            (v3(t0, y0 + h0, face), v3(t1, y0 + h1, face + side * out))
                        };
                        b.mesh.cuboid(p, q, trim);
                    };
                    strip(b, 0.0, 0.15, 0.022);
                    strip(b, 0.15, 0.17, 0.012);
                    strip(b, wall.h - 0.1, wall.h, 0.045);
                    strip(b, wall.h - 0.13, wall.h - 0.1, 0.02);
                }
            }
        };
        let piece = |b: &mut Build, t0: f32, t1: f32, ya: f32, yb: f32| {
            if t1 - t0 < 0.01 || yb - ya < 0.01 {
                return;
            }
            let mut marks: Vec<f32> = vec![t0, t1];
            for c in &cuts {
                if *c > t0 + 0.01 && *c < t1 - 0.01 {
                    marks.push(*c);
                }
            }
            marks.sort_by(|a, c| a.partial_cmp(c).unwrap_or(core::cmp::Ordering::Equal));
            marks.dedup_by(|a, c| (*a - *c).abs() < 0.01);
            for w in marks.windows(2) {
                one_piece(b, w[0], w[1], ya, yb);
            }
        };
        let mut t = wall.a;
        for g in &gaps {
            let (g0, g1) = (g.at - g.w * 0.5, g.at + g.w * 0.5);
            piece(&mut b, t, g0, 0.0, wall.h);
            piece(&mut b, g0, g1, g.top, wall.h);
            piece(&mut b, g0, g1, 0.0, g.bottom);
            t = g1;
            match g.kind {
                Gap::Window => {
                    windows.push((wall.lvl, wall.along_z, wall.c, g0, g1, y0, g.bottom, g.top))
                }
                Gap::Door(n) => {
                    let (hinge, along) = if wall.along_z {
                        (v3(wall.c, y0, g0), v3(0.0, 0.0, 1.0))
                    } else {
                        (v3(g0, y0, wall.c), v3(1.0, 0.0, 0.0))
                    };
                    let centre = if wall.along_z {
                        v3(wall.c, y0 + 1.0, g.at)
                    } else {
                        v3(g.at, y0 + 1.0, wall.c)
                    };
                    let (ra, rb) = if wall.along_z {
                        (
                            room_at(&rooms, wall.lvl, wall.c - 0.3, g.at),
                            room_at(&rooms, wall.lvl, wall.c + 0.3, g.at),
                        )
                    } else {
                        (
                            room_at(&rooms, wall.lvl, g.at, wall.c - 0.3),
                            room_at(&rooms, wall.lvl, g.at, wall.c + 0.3),
                        )
                    };
                    while doors.len() <= n as usize {
                        doors.push(DoorDef {
                            hinge: v3(0.0, 0.0, 0.0),
                            along: v3(1.0, 0.0, 0.0),
                            w: 1.0,
                            h: 2.1,
                            swing: 1.0,
                            lvl: 0,
                            centre: v3(0.0, -100.0, 0.0),
                            rooms: (0, 0),
                        });
                    }
                    // Doors open into the room that is not the hall or the
                    // landing, so they never cover a corridor.
                    let into_pos = !(rb == HALL || rb == CORRIDOR || rb == STAIRS || rb == OUTSIDE);
                    let swing = if wall.along_z {
                        if into_pos {
                            1.0
                        } else {
                            -1.0
                        }
                    } else if into_pos {
                        -1.0
                    } else {
                        1.0
                    };
                    doors[n as usize] = DoorDef {
                        hinge,
                        along,
                        w: g.w,
                        h: g.top,
                        swing,
                        lvl: wall.lvl,
                        centre,
                        rooms: (ra, rb),
                    };
                }
                Gap::Arch => {}
            }
            if matches!(g.kind, Gap::Door(_) | Gap::Arch) {
                for side in [-1.0f32, 1.0] {
                    let probe = wall.c + side * 0.3;
                    let room = if wall.along_z {
                        room_at(&rooms, wall.lvl, probe, g.at)
                    } else {
                        room_at(&rooms, wall.lvl, g.at, probe)
                    };
                    if room == OUTSIDE {
                        continue;
                    }
                    let trim = mtl(tex::WOOD, [0.4, 0.35, 0.3]).density(3.0).room(room);
                    let face = wall.c + side * T * 0.5;
                    let bar = |b: &mut Build, s0: f32, s1: f32, h0: f32, h1: f32| {
                        let (p, q) = if wall.along_z {
                            (v3(face, y0 + h0, s0), v3(face + side * 0.03, y0 + h1, s1))
                        } else {
                            (v3(s0, y0 + h0, face), v3(s1, y0 + h1, face + side * 0.03))
                        };
                        b.mesh.cuboid(p, q, trim);
                    };
                    bar(&mut b, g0 - 0.08, g0, 0.0, g.top + 0.08);
                    bar(&mut b, g1, g1 + 0.08, 0.0, g.top + 0.08);
                    bar(&mut b, g0 - 0.1, g1 + 0.1, g.top, g.top + 0.1);
                }
            }
        }
        piece(&mut b, t, wall.b, 0.0, wall.h);
    }
    // The front door opens outward onto the porch, the garage door upward.
    if let Some(d) = doors.get_mut(D_FRONT as usize) {
        d.swing = -1.0;
    }

    // Windows: night behind dirty glass, boards nailed across.
    let mut lamps: Vec<Lamp> = Vec::new();
    for (lvl, along_z, c, g0, g1, y0, bottom, top) in windows {
        let (gy0, gy1) = (y0 + bottom, y0 + top);
        let mid = (g0 + g1) * 0.5;
        // Inside is whichever side has a room.
        let plus = if along_z {
            room_at(&rooms, lvl, c + 0.4, mid)
        } else {
            room_at(&rooms, lvl, mid, c + 0.4)
        };
        let inner = if plus != OUTSIDE { c + 0.09 } else { c - 0.09 };
        let room = if along_z {
            room_at(&rooms, lvl, inner + (inner - c) * 3.0, mid)
        } else {
            room_at(&rooms, lvl, mid, inner + (inner - c) * 3.0)
        };
        let leaded = room == CHAPEL;
        let glass = if leaded {
            // Coloured glass, dim: deep red and blue in lead.
            let k = (mid * 3.7).sin() * 0.5 + 0.5;
            mtl(tex::GLASS, [0.5 + 0.4 * k, 0.25, 0.75 - 0.4 * k])
                .glow(0.5)
                .room(room)
        } else {
            mtl(tex::GLASS, [0.8, 0.85, 1.0]).glow(0.35).room(room)
        };
        let plank = mtl(tex::BOARDS, [0.6, 0.55, 0.5]).density(2.0).room(room);
        let boarded = !leaded;
        if along_z {
            b.mesh.quad(
                [
                    v3(c, gy0, g0),
                    v3(c, gy0, g1),
                    v3(c, gy1, g1),
                    v3(c, gy1, g0),
                ],
                [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                &glass,
            );
            for (k, y) in [0.25f32, 0.6, 0.9].iter().enumerate().filter(|_| boarded) {
                let tilt = if k == 1 { 0.12 } else { -0.05 };
                let (p, ax) = (v3(inner, gy0 + y, mid), v3(0.0, tilt, 0.68));
                b.mesh
                    .obox(p, v3(0.02, 0.0, 0.0), v3(0.0, 0.09, 0.0), ax, plank);
            }
            b.solid(v3(c - 0.1, gy0, g0), v3(c + 0.1, gy1, g1));
        } else {
            b.mesh.quad(
                [
                    v3(g0, gy0, c),
                    v3(g1, gy0, c),
                    v3(g1, gy1, c),
                    v3(g0, gy1, c),
                ],
                [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                &glass,
            );
            for (k, y) in [0.25f32, 0.6, 0.9].iter().enumerate().filter(|_| boarded) {
                let tilt = if k == 1 { 0.12 } else { -0.05 };
                let (p, ax) = (v3(mid, gy0 + y, inner), v3(0.68, tilt, 0.0));
                b.mesh
                    .obox(p, ax, v3(0.0, 0.09, 0.0), v3(0.0, 0.0, 0.02), plank);
            }
            b.solid(v3(g0, gy0, c - 0.1), v3(g1, gy1, c + 0.1));
        }
        // Lead between the coloured panes, a pointed head on top.
        if leaded {
            let lead = mtl(tex::METAL, [0.08, 0.08, 0.09]).room(room);
            let at = |s: f32, y: f32, o: f32| {
                if along_z {
                    v3(c + o, y, s)
                } else {
                    v3(s, y, c + o)
                }
            };
            for o in [-0.012f32, 0.012] {
                let mut y = gy0 + 0.3;
                while y < gy1 - 0.1 {
                    b.mesh.tube(
                        at(g0, y, o),
                        at(g1, y, o),
                        0.008,
                        0.008,
                        4,
                        v3(0.0, 1.0, 0.0),
                        lead,
                    );
                    y += 0.36;
                }
                b.mesh.tube(
                    at(mid, gy0, o),
                    at(mid, gy1, o),
                    0.008,
                    0.008,
                    4,
                    v3(1.0, 0.0, 0.0),
                    lead,
                );
            }
            b.mesh.tri(
                at(g0, gy1, 0.0),
                at(g1, gy1, 0.0),
                at(mid, gy1 + 0.45, 0.0),
                (0.0, 0.0),
                (1.0, 0.0),
                (0.5, 0.5),
                &glass,
            );
        }
        // From outside: a painted frame and glazing bars, a stone sill and
        // lintel, rain stains under it; some windows boarded from the yard,
        // some with the glass gone, a shutter hanging; and one, upstairs at
        // the front, with a faint light behind it that nobody lit.
        let out_s = -(inner - c).signum();
        let beyond = if along_z {
            room_at(&rooms, lvl, c + out_s * 0.5, mid)
        } else {
            room_at(&rooms, lvl, mid, c + out_s * 0.5)
        };
        if room != OUTSIDE && beyond == OUTSIDE && leaded {
            // The chapel's windows from outside: a dressed stone surround
            // following the pointed head, a deep sill, moss on it.
            let face = c + out_s * T * 0.5;
            let at = |s: f32, y: f32, o: f32| {
                if along_z {
                    v3(face + out_s * o, y, s)
                } else {
                    v3(s, y, face + out_s * o)
                }
            };
            let stone = mtl(tex::WEATHERED, [0.6, 0.58, 0.54]).density(2.0);
            let up = v3(0.0, 1.0, 0.0);
            let side_dir = if along_z {
                v3(0.0, 0.0, 1.0)
            } else {
                v3(1.0, 0.0, 0.0)
            };
            let _ = side_dir;
            for (s0, s1) in [(g0 - 0.12, g0), (g1, g1 + 0.12)] {
                let (p, q) = (at(s0, gy0, 0.0), at(s1, gy1, 0.07));
                b.mesh.cuboid(
                    v3(p.x.min(q.x), p.y, p.z.min(q.z)),
                    v3(p.x.max(q.x), q.y, p.z.max(q.z)),
                    stone,
                );
            }
            for (a0, a1) in [
                (at(g0 - 0.06, gy1, 0.04), at(mid, gy1 + 0.5, 0.04)),
                (at(mid, gy1 + 0.5, 0.04), at(g1 + 0.06, gy1, 0.04)),
            ] {
                b.mesh.tube(a0, a1, 0.07, 0.07, 4, up, stone);
            }
            let (p, q) = (at(g0 - 0.2, gy0 - 0.1, 0.0), at(g1 + 0.2, gy0, 0.18));
            b.mesh.cuboid(
                v3(p.x.min(q.x), p.y, p.z.min(q.z)),
                v3(p.x.max(q.x), q.y, p.z.max(q.z)),
                stone,
            );
            let c2 = at(g0 + 0.1, gy0, 0.1);
            b.mesh.bevel(
                c2.sub(v3(0.08, 0.0, 0.08)),
                c2.add(v3(0.08, 0.05, 0.08)),
                0.02,
                &mtl(tex::LEAF, [0.26, 0.34, 0.2]).density(8.0),
            );
        }
        if room != OUTSIDE && beyond == OUTSIDE && !leaded {
            let face = c + out_s * T * 0.5;
            let at = |s: f32, y: f32, o: f32| {
                if along_z {
                    v3(face + out_s * o, y, s)
                } else {
                    v3(s, y, face + out_s * o)
                }
            };
            let block =
                |b: &mut Build, s0: f32, s1: f32, h0: f32, h1: f32, o0: f32, o1: f32, m: Mtl| {
                    let (p, q) = (at(s0, h0, o0), at(s1, h1, o1));
                    b.mesh.cuboid(
                        v3(p.x.min(q.x), p.y, p.z.min(q.z)),
                        v3(p.x.max(q.x), q.y, p.z.max(q.z)),
                        m,
                    );
                };
            let paint = mtl(tex::WEATHERED, [0.5, 0.48, 0.44]).density(4.0);
            let stone = mtl(tex::WEATHERED, [0.62, 0.6, 0.55]).density(2.0);
            let hash = ((mid * 12.9898 + c * 78.233 + lvl as f32 * 37.719).sin() * 43758.547)
                .fract()
                .abs();
            // The frame round the opening, and the bars across the glass.
            block(&mut b, g0 - 0.08, g0, gy0, gy1 + 0.08, 0.0, 0.06, paint);
            block(&mut b, g1, g1 + 0.08, gy0, gy1 + 0.08, 0.0, 0.06, paint);
            block(
                &mut b,
                g0 - 0.08,
                g1 + 0.08,
                gy1,
                gy1 + 0.08,
                0.0,
                0.06,
                paint,
            );
            block(
                &mut b,
                mid - 0.02,
                mid + 0.02,
                gy0,
                gy1,
                -0.07,
                -0.03,
                paint,
            );
            block(
                &mut b,
                g0,
                g1,
                (gy0 + gy1) * 0.5 - 0.02,
                (gy0 + gy1) * 0.5 + 0.02,
                -0.07,
                -0.03,
                paint,
            );
            // Stone sill with its drip, and a lintel.
            block(
                &mut b,
                g0 - 0.16,
                g1 + 0.16,
                gy0 - 0.09,
                gy0,
                0.0,
                0.16,
                stone,
            );
            block(
                &mut b,
                g0 - 0.16,
                g1 + 0.16,
                gy0 - 0.12,
                gy0 - 0.09,
                0.12,
                0.16,
                stone,
            );
            block(
                &mut b,
                g0 - 0.2,
                g1 + 0.2,
                gy1 + 0.08,
                gy1 + 0.26,
                0.0,
                0.05,
                stone,
            );
            // Years of rain off the sill.
            for (k, w) in [(0.0f32, 0.16f32), (0.35, 0.1), (0.7, 0.13)] {
                let s0 = g0 + 0.05 + k * (g1 - g0 - 0.2);
                let len = 0.5 + hash * 0.6 + k * 0.2;
                block(
                    &mut b,
                    s0,
                    s0 + w,
                    (gy0 - 0.12 - len).max(y0 + 0.05),
                    gy0 - 0.12,
                    0.0,
                    0.004,
                    mtl(tex::DIRT, [0.16, 0.16, 0.13]).density(2.0),
                );
            }
            let lit = lvl == 2 && !along_z && (c - 12.0).abs() < 0.2 && (mid - 13.0).abs() < 0.3;
            if lit {
                // A low warm glow behind the dirt, as if a candle were left.
                let p = [
                    at(g0, gy0, -0.075),
                    at(g1, gy0, -0.075),
                    at(g1, gy1, -0.075),
                    at(g0, gy1, -0.075),
                ];
                b.mesh.quad(
                    p,
                    [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)],
                    &mtl(tex::GLASS, [1.0, 0.62, 0.3]).glow(0.9),
                );
            } else if hash < 0.3 {
                // Boarded from the yard too, planks nailed across the frame.
                for (k, y) in [0.18f32, 0.52, 0.86].iter().enumerate() {
                    let tilt = [0.05f32, -0.1, 0.03][k];
                    let (p, ax) = if along_z {
                        (at(mid, gy0 + y, 0.09), v3(0.0, tilt, 0.72))
                    } else {
                        (at(mid, gy0 + y, 0.09), v3(0.72, tilt, 0.0))
                    };
                    let thin = if along_z {
                        v3(0.018, 0.0, 0.0)
                    } else {
                        v3(0.0, 0.0, 0.018)
                    };
                    if along_z {
                        b.mesh.obox(
                            p,
                            thin,
                            v3(0.0, 0.1, 0.0),
                            ax,
                            mtl(tex::BOARDS, [0.5, 0.46, 0.42]).density(2.0),
                        );
                    } else {
                        b.mesh.obox(
                            p,
                            ax,
                            v3(0.0, 0.1, 0.0),
                            thin,
                            mtl(tex::BOARDS, [0.5, 0.46, 0.42]).density(2.0),
                        );
                    }
                }
            } else if hash < 0.55 {
                // The glass gone from two panes: black holes with teeth.
                let dark = mtl(tex::FLAT, [0.01, 0.01, 0.012]);
                for (s0, s1, h0, h1) in [
                    (g0, mid, (gy0 + gy1) * 0.5, gy1),
                    (mid, g1, gy0, (gy0 + gy1) * 0.5),
                ] {
                    let q = [
                        at(s0, h0, -0.074),
                        at(s1, h0, -0.074),
                        at(s1, h1, -0.074),
                        at(s0, h1, -0.074),
                    ];
                    b.mesh.quad(q, [(0.0, 0.0); 4], &dark);
                    let glass = mtl(tex::GLASS, [0.7, 0.76, 0.85]).glow(0.3);
                    let m2 = (s0 + s1) * 0.5;
                    b.mesh.tri(
                        at(s0, h0, -0.076),
                        at(m2, h0, -0.076),
                        at(s0 + 0.08, h0 + 0.2, -0.076),
                        (0.0, 0.0),
                        (1.0, 0.0),
                        (0.0, 1.0),
                        &glass,
                    );
                    b.mesh.tri(
                        at(s1, h1, -0.076),
                        at(s1 - 0.18, h1, -0.076),
                        at(s1, h1 - 0.25, -0.076),
                        (0.0, 0.0),
                        (1.0, 0.0),
                        (0.0, 1.0),
                        &glass,
                    );
                }
            } else if hash < 0.7 {
                // One shutter left, hanging off its top hinge.
                let sh = mtl(tex::BOARDS, [0.32, 0.36, 0.3]).density(2.5);
                let hinge = at(g0 - 0.08, gy1 + 0.05, 0.08);
                let along = if along_z {
                    v3(0.0, 0.0, -1.0)
                } else {
                    v3(-1.0, 0.0, 0.0)
                };
                let drop = v3(0.0, -1.0, 0.0);
                let tilt = along.scale(0.55).add(drop.scale(0.2));
                let p = hinge.add(tilt.scale(0.5)).add(drop.scale(0.5));
                let thin = if along_z {
                    v3(out_s * 0.02, 0.0, 0.0)
                } else {
                    v3(0.0, 0.0, out_s * 0.02)
                };
                b.mesh.obox(
                    p,
                    tilt.norm().scale(0.27),
                    drop.add(along.scale(-0.2)).norm().scale(0.55),
                    thin,
                    sh,
                );
            }
        }
        // A frame and a sill on the inside, and curtains in the lived-in rooms.
        if room != OUTSIDE {
            let side = if along_z {
                (inner - c).signum()
            } else {
                (inner - c).signum()
            };
            let face = c + side * T * 0.5;
            let trim = mtl(tex::WOOD, [0.4, 0.35, 0.3]).density(3.0).room(room);
            let bar = |b: &mut Build, s0: f32, s1: f32, h0: f32, h1: f32, out: f32| {
                let (p, q) = if along_z {
                    (v3(face, h0, s0), v3(face + side * out, h1, s1))
                } else {
                    (v3(s0, h0, face), v3(s1, h1, face + side * out))
                };
                b.mesh.cuboid(p, q, trim);
            };
            bar(&mut b, g0 - 0.07, g0, gy0 - 0.05, gy1 + 0.07, 0.03);
            bar(&mut b, g1, g1 + 0.07, gy0 - 0.05, gy1 + 0.07, 0.03);
            bar(&mut b, g0 - 0.09, g1 + 0.09, gy1, gy1 + 0.08, 0.03);
            bar(&mut b, g0 - 0.12, g1 + 0.12, gy0 - 0.04, gy0, 0.09);
            if matches!(
                room,
                LIVING
                    | DINING
                    | BEDROOM
                    | MASTER
                    | NURSERY
                    | STUDY
                    | KITCHEN
                    | SERVANTS_ROOMS
                    | HOUSEKEEPER
                    | GALLERY
                    | LODGE
            ) {
                let tint = match room {
                    LIVING | DINING => [0.35, 0.12, 0.1],
                    MASTER => [0.18, 0.2, 0.3],
                    NURSERY => [0.4, 0.3, 0.32],
                    _ => [0.3, 0.27, 0.2],
                };
                let cloth = mtl(tex::FABRIC, tint).density(3.0).room(room);
                // A pole, and two hanging panels that fall in soft folds.
                let rod_y = gy1 + 0.18;
                let (ra, rb) = if along_z {
                    (
                        v3(face + side * 0.1, rod_y, g0 - 0.35),
                        v3(face + side * 0.1, rod_y, g1 + 0.35),
                    )
                } else {
                    (
                        v3(g0 - 0.35, rod_y, face + side * 0.1),
                        v3(g1 + 0.35, rod_y, face + side * 0.1),
                    )
                };
                b.mesh.tube(
                    ra,
                    rb,
                    0.015,
                    0.015,
                    8,
                    v3(0.0, 1.0, 0.0),
                    mtl(tex::METAL, [0.3, 0.25, 0.15]).room(room),
                );
                for (s0, s1) in [(g0 - 0.33, g0 + 0.12), (g1 - 0.12, g1 + 0.33)] {
                    let folds = 9;
                    let bottom = y0 + 0.4;
                    for k in 0..folds {
                        let (u0, u1) = (k as f32 / folds as f32, (k + 1) as f32 / folds as f32);
                        let w0 = s0 + (s1 - s0) * u0;
                        let w1 = s0 + (s1 - s0) * u1;
                        let o0 = 0.06 + 0.035 * (u0 * folds as f32 * core::f32::consts::PI).sin();
                        let o1 = 0.06 + 0.035 * (u1 * folds as f32 * core::f32::consts::PI).sin();
                        let pt = |w: f32, o: f32, y: f32| {
                            if along_z {
                                v3(face + side * o, y, w)
                            } else {
                                v3(w, y, face + side * o)
                            }
                        };
                        b.mesh.quad(
                            [
                                pt(w0, o0, bottom),
                                pt(w1, o1, bottom),
                                pt(w1, o1, rod_y),
                                pt(w0, o0, rod_y),
                            ],
                            [(u0, 2.0), (u1, 2.0), (u1, 0.0), (u0, 0.0)],
                            &cloth,
                        );
                    }
                }
            }
        }
        // Moonlight through a few of them.
        if room != OUTSIDE
            && matches!(
                room,
                LIVING
                    | KITCHEN
                    | MASTER
                    | BEDROOM
                    | DINING
                    | NURSERY
                    | STUDY
                    | CHAPEL
                    | SERVANTS_ROOMS
                    | SERVANTS_HALL
                    | HOUSEKEEPER
                    | GALLERY
            )
        {
            let into = if along_z {
                v3(inner + (inner - c) * 8.0, gy0 + 0.4, mid)
            } else {
                v3(mid, gy0 + 0.4, inner + (inner - c) * 8.0)
            };
            lamps.push(Lamp {
                pos: into,
                color: [0.18, 0.24, 0.42],
                radius: 3.6,
                room,
                mask: 0,
                kind: LampKind::Moon,
            });
        }
    }

    // Floors and ceilings, per room, around the holes.
    let mut walks: Vec<Walk> = Vec::new();
    for (i, r) in rooms.iter().enumerate().skip(1) {
        let y = LEVEL_Y[r.lvl];
        b.room = i as u8;
        let mut pieces = vec![(r.x0, r.z0, r.x1, r.z1)];
        for h in floor_holes(r.lvl) {
            pieces = pieces.into_iter().flat_map(|p| rect_minus(p, *h)).collect();
        }
        for (x0, z0, x1, z1) in &pieces {
            b.mesh.cuboid_faces(
                v3(*x0, y - 0.12, *z0),
                v3(*x1, y, *z1),
                [None, None, None, Some(r.floor.room(i as u8)), None, None],
            );
            b.solid(v3(*x0, y - 0.12, *z0), v3(*x1, y - 0.02, *z1));
            walks.push(Walk {
                x0: *x0,
                z0: *z0,
                x1: *x1,
                z1: *z1,
                h0: y,
                h1: y,
                ramp: None,
                ladder: false,
            });
        }
        // The ceiling has the holes of the floor above. The chapel's is
        // high, under its roof; the greenhouse has only glass.
        let ceil_y = if i as u8 == CHAPEL { 4.2 } else { WALL_H };
        if r.lvl < 3 && i as u8 != PORCH && i as u8 != GREENHOUSE {
            let mut ceil = vec![(r.x0, r.z0, r.x1, r.z1)];
            for h in floor_holes(r.lvl + 1) {
                ceil = ceil.into_iter().flat_map(|p| rect_minus(p, *h)).collect();
            }
            for (x0, z0, x1, z1) in ceil {
                b.mesh.cuboid_faces(
                    v3(x0, y + ceil_y, z0),
                    v3(x1, y + ceil_y + 0.1, z1),
                    [None, None, Some(r.ceil.room(i as u8)), None, None, None],
                );
            }
        }
    }
    // The ground outside, dark earth, and a lawn of nothing beyond.
    b.room = OUTSIDE;
    b.mesh.cuboid_faces(
        v3(-30.0, -0.25, -30.0),
        v3(50.0, -0.05, 50.0),
        [
            None,
            None,
            None,
            Some(mtl(tex::DIRT, [0.36, 0.4, 0.3]).density(0.5)),
            None,
            None,
        ],
    );
    // The roof over the porch.
    b.room = PORCH;
    b.mesh.cuboid(
        v3(5.0, 2.7, 12.0),
        v3(11.0, 2.85, 14.5),
        mtl(tex::BOARDS, [0.4, 0.4, 0.4]).room(PORCH),
    );
    for x in [5.2, 10.8] {
        b.mesh.cuboid(
            v3(x - 0.08, 0.0, 14.2),
            v3(x + 0.08, 2.7, 14.36),
            mtl(tex::WOOD, [0.5, 0.5, 0.5]).room(PORCH),
        );
    }

    // Stairs: up from the stair hall, down to the basement, the attic ladder.
    b.room = STAIRS;
    stairs(&mut b, 8.6, 10.0, 5.4, 0.9, 0.0, 3.0);
    stairs(&mut b, 6.0, 7.4, 0.9, 4.8, 0.0, -3.0);
    walks.push(Walk {
        x0: 8.6,
        z0: 0.9,
        x1: 10.0,
        z1: 5.4,
        h0: 0.0,
        h1: 3.0,
        ramp: Some((5.4, 0.9)),
        ladder: false,
    });
    walks.push(Walk {
        x0: 6.0,
        z0: 0.9,
        x1: 7.4,
        z1: 4.8,
        h0: 0.0,
        h1: -3.0,
        ramp: Some((0.9, 4.8)),
        ladder: false,
    });
    walks.push(Walk {
        x0: 7.0,
        z0: 5.4,
        x1: 8.4,
        z1: 8.4,
        h0: 3.0,
        h1: 6.0,
        ramp: Some((5.4, 8.4)),
        ladder: true,
    });
    // Nobody walks under the stairs: a solid side, low enough that a person
    // on the steps passes over it.
    b.solid(v3(8.55, 0.0, 3.0), v3(8.65, 1.0, 4.9));
    b.solid(v3(8.6, 0.0, 3.0), v3(10.0, 1.55, 3.1));
    b.mesh.cuboid(
        v3(8.6, 0.0, 3.0),
        v3(10.0, 1.55, 3.1),
        mtl(tex::PLASTER, [0.55, 0.5, 0.45]).room(STAIRS),
    );
    // A side panel under the rising stairs.
    b.mesh.quad(
        [
            v3(8.6, 0.0, 3.1),
            v3(8.6, 0.0, 5.4),
            v3(8.6, 0.0, 5.4),
            v3(8.6, 1.5, 3.1),
        ],
        [(0.0, 0.0), (2.0, 0.0), (2.0, 0.0), (0.0, 1.5)],
        &mtl(tex::DAMASK, [0.8, 0.8, 0.8]).room(STAIRS),
    );
    // Railings round the stairwell upstairs.
    b.room = CORRIDOR;
    b.y = 3.0;
    railing(&mut b, v3(8.6, 3.0, 0.9), v3(8.6, 3.0, 5.4));
    railing(&mut b, v3(8.6, 3.0, 5.4), v3(10.0, 3.0, 5.4));
    // The attic: a steep roof, low walls under it, boards across the floor.
    b.room = ATTIC;
    b.y = 6.0;
    let roof = mtl(tex::BOARDS, [0.55, 0.5, 0.45]).room(ATTIC);
    for (z0, z1, y0, y1) in [(0.0, 6.0, 6.0, 9.4), (12.0, 6.0, 6.0, 9.4)] {
        b.mesh.quad(
            [
                v3(0.0, y0, z0),
                v3(16.0, y0, z0),
                v3(16.0, y1, z1),
                v3(0.0, y1, z1),
            ],
            [(0.0, 0.0), (16.0, 0.0), (16.0, 6.0), (0.0, 6.0)],
            &roof,
        );
        let _ = (z1, y1);
    }
    for x in [0.0f32, 16.0] {
        b.mesh.tri(
            v3(x, 6.0, 0.0),
            v3(x, 6.0, 12.0),
            v3(x, 9.4, 6.0),
            (0.0, 0.0),
            (12.0, 0.0),
            (6.0, 3.4),
            &roof,
        );
        b.solid(v3(x - 0.1, 6.0, 0.0), v3(x + 0.1, 9.4, 12.0));
    }
    // Rafters.
    for i in 0..9 {
        let x = 0.9 + i as f32 * 1.8;
        for (z0, z1) in [(0.0f32, 6.0f32), (12.0, 6.0)] {
            let a = v3(x, 6.0 + 0.0, z0);
            let c = v3(x, 9.3, z1);
            b.mesh.prism(
                a.add(v3(0.0, -0.08, 0.0)),
                c.add(v3(0.0, -0.08, 0.0)),
                0.06,
                0.06,
                4,
                DARK_WOOD.room(ATTIC),
            );
        }
    }
    for z in [2.6f32, 9.4] {
        b.mesh
            .cuboid(v3(0.0, 6.0, z - 0.06), v3(16.0, 7.95, z + 0.06), roof);
        b.solid(v3(0.0, 6.0, z - 0.06), v3(16.0, 9.0, z + 0.06));
    }

    // The rest of the manor's shell: its roofs, its stairs, the glass, the
    // wall round the grounds.
    crate::manor::shell(&mut b, &mut walks);

    // ---- furniture, room by room -------------------------------------------------
    let walls_end = b.boxes.len();
    let mut hides: Vec<Hide> = Vec::new();
    let mut spots: Vec<Spot> = Vec::new();
    let mut notes: Vec<Spot> = Vec::new();
    let mut vases: Vec<V3> = Vec::new();
    let spot = |spots: &mut Vec<Spot>, x: f32, y: f32, z: f32, room: u8| {
        spots.push(Spot {
            pos: v3(x, y, z),
            room,
        })
    };

    // Living room.
    b.room = LIVING;
    b.y = 0.0;
    b.put(3.0, 11.5, 0, Some((1.1, 0.42, 0.9)), |m| {
        sofa(m, 2.2, [0.25, 0.32, 0.25])
    });
    b.put(0.35, 9.0, 3, Some((1.0, 0.25, 1.3)), fireplace);
    b.put(2.2, 8.0, 1, Some((0.45, 0.45, 0.9)), |m| {
        sofa(m, 0.9, [0.4, 0.25, 0.2])
    });
    b.put(3.0, 10.0, 0, Some((0.5, 0.3, 0.45)), |m| {
        table(m, 1.0, 0.6, 0.45, WOOD_M)
    });
    b.put(5.5, 11.6, 0, Some((0.25, 0.25, 0.65)), |m| {
        table(m, 0.5, 0.5, 0.65, WOOD_M)
    });
    b.put(1.0, 6.25, 2, Some((0.6, 0.18, 2.0)), |m| {
        shelf(m, 1.2, 2.0, 0.35, true, 11)
    });
    b.put(5.6, 7.0, 1, Some((0.5, 0.3, 0.8)), |m| {
        // An old television on a stand, its screen dead grey.
        table(m, 0.9, 0.5, 0.5, DARK_WOOD);
        m.cuboid(
            v3(-0.32, 0.5, -0.22),
            v3(0.32, 0.95, 0.22),
            mtl(tex::WOOD, [0.4, 0.3, 0.2]).density(2.0),
        );
        m.cuboid(
            v3(-0.25, 0.56, -0.225),
            v3(0.18, 0.9, -0.22),
            mtl(tex::GLASS, [0.3, 0.32, 0.3]),
        );
    });
    b.mesh.cuboid(
        v3(1.7, 0.0, 8.6),
        v3(4.3, 0.01, 10.6),
        mtl(tex::CARPET, [0.7, 0.6, 0.6]).density(1.0).room(LIVING),
    );
    b.put(3.0, 6.06, 2, None, |m| {
        m.cuboid(v3(-10.0, 0.0, 0.0), v3(-10.0, 0.0, 0.0), WHITE)
    });
    // His upright piano against the north wall, the lid down on the keys.
    {
        let s = b.mesh.verts();
        crate::film::piano(&mut b.mesh, v3(3.6, 0.0, 6.06), 0.0, LIVING, false);
        b.mesh.set_room(s, LIVING);
        b.solid(v3(2.86, 0.0, 6.06), v3(4.34, 1.34, 6.7));
    }
    b.put(3.0, 11.94, 0, None, |m| {
        let mut p = Mesh::new();
        crate::manor::scratched_portrait(&mut p, 0.8, 1.0, 91);
        m.place(&p, v3(0.0, 1.5, 0.0), 0.0);
    });
    spot(&mut spots, 3.0, 0.46, 10.0, LIVING);
    spot(&mut spots, 5.5, 0.66, 11.6, LIVING);
    spot(&mut spots, 1.0, 1.28, 6.3, LIVING);
    spot(&mut spots, 0.9, 1.31, 9.3, LIVING);
    vases.push(v3(5.5, 0.66, 11.45));
    notes.push(Spot {
        pos: v3(3.2, 0.46, 9.9),
        room: LIVING,
    });

    // Hall.
    b.room = HALL;
    b.put(6.25, 7.2, 3, Some((0.25, 0.2, 2.1)), grandfather_clock);
    b.put(9.65, 10.9, 1, Some((0.55, 0.3, 2.1)), wardrobe);
    hides.push(Hide {
        room: HALL,
        at: v3(9.3, 1.0, 10.9),
        eye: v3(9.68, 1.55, 10.9),
        yaw: FRAC_PI_2,
        exit: v3(9.0, 0.0, 10.9),
        kind: 1,
    });
    b.put(6.3, 10.8, 3, Some((0.3, 0.2, 0.8)), |m| {
        table(m, 0.6, 0.4, 0.8, WOOD_M)
    });
    b.mesh.cuboid(
        v3(7.2, 0.0, 7.0),
        v3(8.8, 0.01, 11.6),
        mtl(tex::CARPET, W).room(HALL),
    );
    spot(&mut spots, 6.3, 0.81, 10.95, HALL);
    vases.push(v3(6.3, 0.81, 10.6));
    // The keypad beside the front door, inside.
    let keypad = v3(9.05, 1.35, 11.9);
    b.mesh.cuboid(
        v3(8.9, 1.15, 11.88),
        v3(9.2, 1.55, 11.92),
        mtl(tex::METAL, [0.4, 0.4, 0.42]).room(HALL),
    );

    // Kitchen.
    b.room = KITCHEN;
    for (i, x) in [10.9f32, 11.5, 12.1, 12.7, 13.3, 13.9, 14.5]
        .iter()
        .enumerate()
    {
        match i {
            2 => b.put(*x, 11.6, 0, Some((0.3, 0.32, 0.92)), |m| {
                counter(m, 0.6);
                m.cuboid(v3(-0.22, 0.85, -0.2), v3(0.22, 0.921, 0.2), METAL_M);
            }),
            4 => b.put(*x, 11.6, 0, Some((0.3, 0.32, 0.92)), stove),
            _ => b.put(*x, 11.6, 0, Some((0.3, 0.32, 0.92)), |m| counter(m, 0.6)),
        }
    }
    b.put(15.4, 11.6, 0, Some((0.35, 0.34, 1.8)), fridge);
    b.put(13.0, 8.8, 0, Some((0.8, 0.5, 0.78)), |m| {
        table(m, 1.6, 1.0, 0.78, WOOD_M)
    });
    for (x, z, r) in [
        (12.4, 8.0, 2u8),
        (13.6, 8.0, 2),
        (12.4, 9.6, 0),
        (13.6, 9.6, 0),
    ] {
        b.put(x, z, r, Some((0.2, 0.2, 0.5)), chair);
    }
    b.put(15.75, 7.2, 1, Some((0.6, 0.18, 1.8)), |m| {
        shelf(m, 1.2, 1.8, 0.3, false, 12)
    });
    spot(&mut spots, 11.5, 0.93, 11.6, KITCHEN);
    spot(&mut spots, 14.5, 0.93, 11.6, KITCHEN);
    spot(&mut spots, 13.2, 0.79, 8.6, KITCHEN);
    spot(&mut spots, 15.7, 1.25, 7.0, KITCHEN);
    notes.push(Spot {
        pos: v3(12.7, 0.79, 9.0),
        room: KITCHEN,
    });

    // Dining room.
    b.room = DINING;
    b.put(3.0, 3.0, 0, Some((1.2, 0.5, 0.78)), |m| {
        table(m, 2.4, 1.0, 0.78, DARK_WOOD)
    });
    for (x, z, r) in [
        (2.2, 2.2, 2u8),
        (3.0, 2.2, 2),
        (3.8, 2.2, 2),
        (2.2, 3.8, 0),
        (3.0, 3.8, 0),
        (3.8, 3.8, 0),
    ] {
        b.put(x, z, r, Some((0.2, 0.2, 0.5)), chair);
    }
    b.put(3.0, 0.3, 2, Some((0.9, 0.25, 0.9)), |m| {
        table(m, 1.8, 0.5, 0.9, DARK_WOOD);
        m.cuboid(v3(-0.88, 0.1, -0.24), v3(0.88, 0.85, 0.24), DARK_WOOD);
    });
    b.put(5.65, 1.2, 1, Some((0.5, 0.25, 1.9)), |m| {
        shelf(m, 1.0, 1.9, 0.4, false, 13)
    });
    b.put(5.95, 2.6, 1, None, |m| {
        let mut p = Mesh::new();
        painting(&mut p, 0.9, 0.7, tex::DRAWING);
        m.place(&p, v3(0.0, 1.4, 0.0), 0.0);
    });
    spot(&mut spots, 3.0, 0.91, 0.3, DINING);
    spot(&mut spots, 2.4, 0.79, 3.0, DINING);
    spot(&mut spots, 0.4, 0.0, 5.5, DINING);
    notes.push(Spot {
        pos: v3(3.6, 0.79, 3.1),
        room: DINING,
    });

    // The stair hall and the cupboard under the stairs.
    b.room = STAIRS;
    b.put(7.48, 2.6, 3, None, |m| {
        let mut p = Mesh::new();
        crate::manor::scratched_portrait(&mut p, 0.7, 0.9, 92);
        m.place(&p, v3(0.0, 1.4, 0.0), 0.0);
    });
    spot(&mut spots, 9.3, 0.0, 1.5, STAIRS); // inside the cupboard

    // Downstairs bathroom.
    b.room = BATH_G;
    b.put(12.4, 0.4, 2, Some((0.22, 0.3, 0.85)), toilet);
    b.put(10.8, 0.35, 2, Some((0.32, 0.27, 0.9)), sink);
    b.put(10.8, 0.08, 2, None, |m| {
        let mut p = Mesh::new();
        mirror(&mut p, false);
        m.place(&p, v3(0.0, 1.3, 0.0), 0.0);
    });
    b.put(12.55, 3.6, 0, Some((0.4, 0.85, 0.55)), |m| {
        bathtub(m, [0.2, 0.25, 0.22])
    });
    spot(&mut spots, 10.8, 0.89, 0.4, BATH_G);
    spot(&mut spots, 12.2, 0.0, 5.5, BATH_G);

    // Laundry.
    b.room = LAUNDRY;
    b.put(13.5, 0.4, 2, Some((0.3, 0.3, 0.85)), washing_machine);
    b.put(14.2, 0.4, 2, Some((0.3, 0.3, 0.85)), washing_machine);
    b.put(15.72, 5.2, 1, Some((0.5, 0.2, 1.8)), |m| {
        shelf(m, 1.0, 1.8, 0.35, false, 14)
    });
    b.put(13.4, 5.5, 0, Some((0.3, 0.3, 1.5)), |m| {
        m.prism(
            v3(0.0, 0.0, 0.0),
            v3(0.0, 1.5, 0.0),
            0.3,
            0.3,
            10,
            mtl(tex::METAL, [0.7, 0.7, 0.68]).density(2.0),
        )
    });
    // A line across the room with her sheets still pegged on it, grey
    // and stiff; a wicker basket; a mangle; something rinsed out and left.
    crate::manor::here(&mut b, |m| {
        let cord = mtl(tex::FABRIC, [0.55, 0.5, 0.42]).density(4.0);
        let sheet = mtl(tex::CLOTH, [0.62, 0.6, 0.55]).density(1.5);
        let line_y = 2.3;
        m.tube(
            v3(13.05, line_y, 1.6),
            v3(15.85, line_y, 1.6),
            0.006,
            0.006,
            3,
            v3(0.0, 1.0, 0.0),
            cord,
        );
        m.tube(
            v3(13.05, line_y, 3.6),
            v3(15.85, line_y, 3.6),
            0.006,
            0.006,
            3,
            v3(0.0, 1.0, 0.0),
            cord,
        );
        let mut rng = Rng::new(717);
        for (z, x0, x1) in [
            (1.6f32, 13.3f32, 14.4f32),
            (1.6, 14.7, 15.6),
            (3.6, 13.4, 15.1),
        ] {
            // A sheet in folds: narrow strips, each a little in or out.
            let n = 9;
            for k in 0..n {
                let a = x0 + (x1 - x0) * k as f32 / n as f32;
                let b2 = x0 + (x1 - x0) * (k + 1) as f32 / n as f32;
                let dz = if k % 2 == 0 { 0.03 } else { -0.03 };
                let drop = 0.55 + rng.f() * 0.15 + if k == n / 2 { 0.1 } else { 0.0 };
                m.quad(
                    [
                        v3(a, line_y, z),
                        v3(b2, line_y, z),
                        v3(b2, line_y - drop, z + dz),
                        v3(a, line_y - drop, z + dz),
                    ],
                    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
                    &sheet,
                );
            }
            for x in [x0 + 0.05, (x0 + x1) * 0.5, x1 - 0.05] {
                m.cuboid(
                    v3(x - 0.012, line_y - 0.05, z - 0.012),
                    v3(x + 0.012, line_y + 0.02, z + 0.012),
                    WOOD_M,
                );
            }
        }
        // The basket, and a sheet spilled from it with a rust-brown stain.
        m.lathe(
            v3(13.5, 0.0, 2.6),
            v3(1.0, 0.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            &[
                (0.0, 0.0, 0.0, 0.0),
                (0.0, 0.22, 0.16, 0.0),
                (0.4, 0.27, 0.2, 0.0),
                (0.42, 0.25, 0.18, 0.0),
            ],
            12,
            &|_, _| 0.0,
            mtl(tex::FABRIC, [0.6, 0.48, 0.3]).density(5.0),
        );
        m.cuboid(v3(13.6, 0.0, 2.75), v3(14.4, 0.02, 3.3), sheet);
        m.cuboid(
            v3(13.9, 0.02, 2.95),
            v3(14.2, 0.025, 3.15),
            mtl(tex::FLAT, [0.25, 0.08, 0.04]),
        );
        // A mangle: iron frame, two wooden rollers, the wheel.
        let iron = mtl(tex::METAL, [0.2, 0.2, 0.19]).density(2.0);
        let (mx, mz) = (15.4f32, 0.6f32);
        for dz in [-0.22f32, 0.22] {
            m.tube(
                v3(mx - 0.2, 0.0, mz + dz),
                v3(mx, 0.95, mz + dz),
                0.025,
                0.02,
                5,
                v3(1.0, 0.0, 0.0),
                iron,
            );
            m.tube(
                v3(mx + 0.2, 0.0, mz + dz),
                v3(mx, 0.95, mz + dz),
                0.025,
                0.02,
                5,
                v3(1.0, 0.0, 0.0),
                iron,
            );
        }
        for y in [0.82f32, 0.96] {
            m.prism(
                v3(mx, y, mz - 0.22),
                v3(mx, y, mz + 0.22),
                0.065,
                0.065,
                10,
                WOOD_M,
            );
        }
        let wc = v3(mx, 0.9, mz + 0.3);
        for k in 0..10 {
            let a0 = k as f32 / 10.0 * core::f32::consts::TAU;
            let a1 = (k + 1) as f32 / 10.0 * core::f32::consts::TAU;
            m.tube(
                wc.add(v3(a0.cos() * 0.28, a0.sin() * 0.28, 0.0)),
                wc.add(v3(a1.cos() * 0.28, a1.sin() * 0.28, 0.0)),
                0.015,
                0.015,
                4,
                v3(0.0, 0.0, 1.0),
                iron,
            );
        }
        for k in 0..4 {
            let a = k as f32 / 4.0 * core::f32::consts::TAU + 0.3;
            m.tube(
                wc,
                wc.add(v3(a.cos() * 0.28, a.sin() * 0.28, 0.0)),
                0.01,
                0.01,
                3,
                v3(0.0, 0.0, 1.0),
                iron,
            );
        }
    });
    b.solid(v3(15.15, 0.0, 0.3), v3(15.65, 1.05, 0.9));
    b.solid(v3(13.22, 0.0, 2.32), v3(13.78, 0.42, 2.88));
    spot(&mut spots, 13.5, 0.86, 0.4, LAUNDRY);
    spot(&mut spots, 15.7, 1.21, 5.0, LAUNDRY);
    spot(&mut spots, 15.6, 0.0, 0.5, LAUNDRY);

    // Garage.
    b.room = GARAGE;
    let car_at = v3(19.0, 0.0, 2.6);
    b.put(car_at.x, car_at.z, 2, Some((0.9, 2.0, 1.4)), car);
    b.put(21.6, 1.6, 1, Some((0.9, 0.35, 0.9)), workbench);
    b.put(21.7, 4.7, 1, Some((0.5, 0.2, 1.8)), |m| {
        shelf(m, 1.0, 1.8, 0.35, false, 15)
    });
    for (x, z) in [(16.7, 0.6), (16.7, 1.4)] {
        b.put(x, z, 0, Some((0.35, 0.35, 0.25)), |m| {
            m.prism(v3(0.0, 0.0, 0.0), v3(0.0, 0.25, 0.0), 0.35, 0.35, 10, BLACK)
        });
    }
    let garage_button = v3(16.12, 1.3, 5.2);
    b.mesh.cuboid(
        v3(16.08, 1.2, 5.1),
        v3(16.14, 1.4, 5.3),
        mtl(tex::METAL, [0.5, 0.5, 0.3]).room(GARAGE),
    );
    spot(&mut spots, 21.6, 0.91, 1.3, GARAGE);
    spot(&mut spots, 21.7, 1.21, 4.5, GARAGE);
    spot(&mut spots, 17.0, 0.26, 1.0, GARAGE);

    // Upstairs: the landing.
    b.room = CORRIDOR;
    b.y = 3.0;
    b.put(6.3, 11.0, 3, Some((0.3, 0.2, 0.8)), |m| {
        table(m, 0.6, 0.4, 0.8, WOOD_M)
    });
    b.put(9.95, 11.0, 1, None, |m| {
        let mut p = Mesh::new();
        crate::manor::scratched_portrait(&mut p, 0.7, 0.9, 93);
        m.place(&p, v3(0.0, 1.4, 0.0), 0.0);
    });
    b.mesh.cuboid(
        v3(6.6, 3.0, 6.0),
        v3(9.4, 3.01, 11.6),
        mtl(tex::CARPET, [0.8, 0.8, 0.8]).room(CORRIDOR),
    );
    spot(&mut spots, 6.3, 3.81, 11.15, CORRIDOR);
    vases.push(v3(6.3, 3.81, 10.8));
    notes.push(Spot {
        pos: v3(6.35, 3.81, 11.3),
        room: CORRIDOR,
    });

    // The spare room: where you wake.
    b.room = BEDROOM;
    b.put(1.05, 9.0, 3, Some((0.5, 1.0, 0.65)), |m| {
        bed(m, 1.0, 2.0, [0.4, 0.35, 0.3])
    });
    hides.push(Hide {
        room: BEDROOM,
        at: v3(2.3, 3.3, 9.0),
        eye: v3(1.2, 3.2, 9.0),
        yaw: -FRAC_PI_2,
        exit: v3(2.5, 3.0, 9.0),
        kind: 0,
    });
    b.put(0.3, 7.7, 3, Some((0.22, 0.22, 0.55)), |m| {
        table(m, 0.44, 0.44, 0.55, DARK_WOOD)
    });
    b.put(0.3, 7.7, 3, None, |m| {
        let mut p = Mesh::new();
        lamp_shade(&mut p, 1.0);
        m.place(&p, v3(0.0, 0.9, 0.0), 0.0);
    });
    b.put(1.5, 6.32, 2, Some((0.55, 0.3, 2.1)), wardrobe);
    hides.push(Hide {
        room: BEDROOM,
        at: v3(1.5, 4.0, 6.9),
        eye: v3(1.5, 4.55, 6.32),
        yaw: PI,
        exit: v3(1.5, 3.0, 7.2),
        kind: 1,
    });
    b.put(5.7, 11.3, 1, Some((0.5, 0.25, 0.9)), |m| {
        table(m, 1.0, 0.5, 0.9, DARK_WOOD);
        m.cuboid(v3(-0.48, 0.1, -0.24), v3(0.48, 0.85, 0.24), DARK_WOOD);
    });
    spot(&mut spots, 0.3, 3.56, 7.6, BEDROOM);
    spot(&mut spots, 5.7, 3.91, 11.0, BEDROOM);
    notes.push(Spot {
        pos: v3(0.32, 3.56, 7.85),
        room: BEDROOM,
    });

    // The big bedroom.
    b.room = MASTER;
    b.put(14.95, 9.0, 1, Some((0.8, 1.05, 0.65)), |m| {
        bed(m, 1.6, 2.1, [0.35, 0.1, 0.1])
    });
    hides.push(Hide {
        room: MASTER,
        at: v3(13.6, 3.3, 9.0),
        eye: v3(14.7, 3.2, 9.0),
        yaw: FRAC_PI_2,
        exit: v3(13.4, 3.0, 9.0),
        kind: 0,
    });
    b.put(11.2, 11.68, 0, Some((0.55, 0.3, 2.1)), wardrobe);
    hides.push(Hide {
        room: MASTER,
        at: v3(11.2, 4.0, 11.1),
        eye: v3(11.2, 4.55, 11.68),
        yaw: 0.0,
        exit: v3(11.2, 3.0, 10.8),
        kind: 1,
    });
    for z in [7.7f32, 10.3] {
        b.put(15.7, z, 1, Some((0.22, 0.22, 0.55)), |m| {
            table(m, 0.44, 0.44, 0.55, DARK_WOOD)
        });
    }
    b.put(11.8, 6.3, 2, Some((0.6, 0.25, 0.9)), |m| {
        table(m, 1.2, 0.5, 0.9, DARK_WOOD);
        m.cuboid(v3(-0.58, 0.1, -0.24), v3(0.58, 0.85, 0.24), DARK_WOOD);
        let mut p = Mesh::new();
        mirror(&mut p, true);
        m.place(&p, v3(0.0, 1.0, 0.22), PI);
    });
    let safe = v3(15.5, 3.0, 11.5);
    b.put(15.55, 11.55, 1, Some((0.32, 0.32, 0.65)), |m| {
        m.cuboid(
            v3(-0.32, 0.0, -0.32),
            v3(0.32, 0.65, 0.32),
            mtl(tex::METAL, [0.3, 0.32, 0.3]).density(1.0),
        );
        m.prism(
            v3(0.0, 0.38, -0.33),
            v3(0.0, 0.38, -0.36),
            0.07,
            0.07,
            10,
            METAL_M,
        );
    });
    b.put(13.2, 11.95, 0, None, |m| {
        let mut p = Mesh::new();
        crate::manor::scratched_portrait(&mut p, 0.9, 0.7, 94);
        m.place(&p, v3(0.0, 1.5, 0.0), 0.0);
    });
    // Their bed was a four-poster: its posts, its rails, and what is left
    // of the canopy hanging in strips.
    crate::manor::here(&mut b, |m| {
        let post = mtl(tex::WOOD, [0.32, 0.18, 0.11]).density(2.5);
        let cloth = mtl(tex::CLOTH, [0.3, 0.07, 0.08]).density(2.0);
        let y0 = 3.0;
        let (x0, x1, z0, z1) = (13.92f32, 15.98f32, 8.22f32, 9.78f32);
        for (x, z) in [(x0, z0), (x0, z1), (x1, z0), (x1, z1)] {
            m.prism(v3(x, y0, z), v3(x, y0 + 2.35, z), 0.04, 0.035, 8, post);
            m.prism(
                v3(x, y0 + 0.5, z),
                v3(x, y0 + 0.58, z),
                0.055,
                0.055,
                8,
                post,
            );
            m.prism(v3(x, y0 + 2.35, z), v3(x, y0 + 2.45, z), 0.03, 0.0, 8, post);
        }
        for (a, b2) in [
            ((x0, z0), (x1, z0)),
            ((x0, z1), (x1, z1)),
            ((x0, z0), (x0, z1)),
            ((x1, z0), (x1, z1)),
        ] {
            m.prism(
                v3(a.0, y0 + 2.3, a.1),
                v3(b2.0, y0 + 2.3, b2.1),
                0.03,
                0.03,
                6,
                post,
            );
        }
        let mut rng = Rng::new(4242);
        for k in 0..16 {
            let side = k % 4;
            let t = rng.f();
            let (x, z) = match side {
                0 => (x0 + t * (x1 - x0), z0),
                1 => (x0 + t * (x1 - x0), z1),
                2 => (x0, z0 + t * (z1 - z0)),
                _ => (x1, z0 + t * (z1 - z0)),
            };
            let len = 0.4 + rng.f() * 1.3;
            let along = if side < 2 {
                v3(0.06, 0.0, 0.0)
            } else {
                v3(0.0, 0.0, 0.06)
            };
            let swing = v3(rng.s() * 0.08, 0.0, rng.s() * 0.08);
            m.obox(
                v3(x, y0 + 2.28 - len * 0.5, z).add(swing),
                along,
                v3(0.0, len * 0.5, 0.0),
                if side < 2 {
                    v3(0.0, 0.0, 0.004)
                } else {
                    v3(0.004, 0.0, 0.0)
                },
                cloth,
            );
        }
        // A rug, worn through, with a stain no one cleaned.
        m.cuboid(
            v3(11.6, y0 + 0.005, 7.8),
            v3(13.7, y0 + 0.012, 10.2),
            mtl(tex::CARPET, [0.75, 0.7, 0.65]).density(0.5),
        );
        m.cuboid(
            v3(12.4, y0 + 0.012, 8.6),
            v3(13.2, y0 + 0.016, 9.3),
            mtl(tex::FLAT, [0.1, 0.02, 0.02]),
        );
        // Her hairbrush and a cracked hand mirror on the floor by the
        // dressing table.
        m.cuboid(
            v3(12.2, y0, 7.0),
            v3(12.42, y0 + 0.03, 7.06),
            mtl(tex::WOOD, [0.5, 0.35, 0.2]),
        );
        m.prism(
            v3(12.7, y0, 7.2),
            v3(12.7, y0 + 0.012, 7.2),
            0.07,
            0.07,
            12,
            mtl(tex::GLASS, [0.5, 0.52, 0.55]),
        );
    });
    b.put(10.75, 7.3, 1, Some((0.42, 0.42, 1.0)), |m| {
        crate::manor::sheeted_chair(m)
    });
    spot(&mut spots, 15.7, 3.56, 7.7, MASTER);
    spot(&mut spots, 15.7, 3.56, 10.3, MASTER);
    spot(&mut spots, 11.8, 3.91, 6.3, MASTER);
    vases.push(v3(12.3, 3.91, 6.3));
    notes.push(Spot {
        pos: v3(15.65, 3.56, 10.1),
        room: MASTER,
    });

    // The nursery.
    b.room = NURSERY;
    b.put(0.9, 1.5, 3, Some((0.45, 0.85, 0.6)), |m| {
        bed(m, 0.9, 1.7, [0.5, 0.35, 0.45])
    });
    hides.push(Hide {
        room: NURSERY,
        at: v3(2.0, 3.3, 1.5),
        eye: v3(1.0, 3.2, 1.5),
        yaw: -FRAC_PI_2,
        exit: v3(2.2, 3.0, 1.5),
        kind: 0,
    });
    b.put(4.6, 0.75, 0, Some((0.42, 0.66, 0.95)), crib);
    b.put(2.5, 5.2, 0, Some((0.12, 0.5, 0.8)), rocking_horse);
    b.put(5.4, 5.4, 1, Some((0.5, 0.3, 0.6)), trunk);
    b.put(3.0, 0.06, 2, None, |m| {
        let mut p = Mesh::new();
        painting(&mut p, 0.6, 0.6, tex::DRAWING);
        m.place(&p, v3(0.0, 1.2, 0.0), 0.0);
    });
    b.put(5.94, 2.0, 1, None, |m| {
        let mut p = Mesh::new();
        painting(&mut p, 0.5, 0.5, tex::DRAWING);
        m.place(&p, v3(0.0, 1.0, 0.0), 0.0);
    });
    for (x, z, s) in [
        (2.6, 2.4, 0.07f32),
        (2.8, 2.5, 0.06),
        (2.7, 2.3, 0.05),
        (3.5, 1.2, 0.07),
    ] {
        let tint = [0.6 + s, 0.3, 0.25];
        b.mesh.cuboid(
            v3(x - s, 3.0, z - s),
            v3(x + s, 3.0 + s * 2.0, z + s),
            mtl(tex::FLAT, tint).room(NURSERY),
        );
    }
    spot(&mut spots, 5.4, 3.62, 5.4, NURSERY);
    spot(&mut spots, 3.4, 3.0, 4.0, NURSERY);
    notes.push(Spot {
        pos: v3(4.6, 3.31, 0.9),
        room: NURSERY,
    });

    // Upstairs bath.
    b.room = BATH_U;
    b.put(11.2, 5.55, 1, Some((0.85, 0.4, 0.55)), |m| {
        bathtub(m, [0.22, 0.04, 0.03])
    });
    b.put(12.65, 2.5, 1, Some((0.32, 0.27, 0.9)), sink);
    b.put(12.92, 2.5, 1, None, |m| {
        let mut p = Mesh::new();
        mirror(&mut p, true);
        m.place(&p, v3(0.0, 1.3, 0.0), 0.0);
    });
    b.put(11.5, 0.4, 2, Some((0.22, 0.3, 0.85)), toilet);
    // A rail over the bath and what is left of its curtain; towels on
    // the floor, gone hard; the cabinet over the sink hanging open.
    crate::manor::here(&mut b, |m| {
        let y = 3.0;
        let rail = mtl(tex::METAL, [0.55, 0.55, 0.52]).density(3.0);
        let curtain = mtl(tex::CLOTH, [0.55, 0.62, 0.6]).density(1.5);
        m.tube(
            v3(10.15, y + 2.0, 4.75),
            v3(12.25, y + 2.0, 4.75),
            0.012,
            0.012,
            5,
            v3(0.0, 1.0, 0.0),
            rail,
        );
        m.tube(
            v3(12.25, y + 2.0, 4.75),
            v3(12.25, y + 2.0, 6.0),
            0.012,
            0.012,
            5,
            v3(1.0, 0.0, 0.0),
            rail,
        );
        let mut rng = Rng::new(1313);
        // Bunched at one end, torn off its rings in the middle.
        for k in 0..12 {
            let x = 10.2 + k as f32 * 0.09;
            if (5..8).contains(&k) {
                continue;
            }
            let drop = if k > 8 {
                0.4 + rng.f() * 0.4
            } else {
                1.35 + rng.f() * 0.2
            };
            let dz = if k % 2 == 0 { 0.035 } else { -0.035 };
            let (s1, s2) = (rng.s() * 0.03, rng.s() * 0.03);
            m.quad(
                [
                    v3(x, y + 1.98, 4.75),
                    v3(x + 0.09, y + 1.98, 4.75),
                    v3(x + 0.09 + s1, y + 1.98 - drop, 4.75 + dz),
                    v3(x + s2, y + 1.98 - drop, 4.75 + dz),
                ],
                [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
                &curtain,
            );
        }
        for k in 0..16 {
            let x = 10.25 + k as f32 * 0.12;
            m.prism(
                v3(x, y + 1.95, 4.75),
                v3(x, y + 2.02, 4.75),
                0.018,
                0.018,
                6,
                rail,
            );
        }
        let towel = mtl(tex::FABRIC, [0.5, 0.45, 0.42]).density(3.0);
        m.cuboid(v3(11.6, y, 3.2), v3(12.2, y + 0.04, 3.7), towel);
        m.cuboid(v3(11.75, y + 0.04, 3.3), v3(12.05, y + 0.07, 3.55), towel);
        m.cuboid(
            v3(11.85, y + 0.04, 3.6),
            v3(12.0, y + 0.045, 3.7),
            mtl(tex::FLAT, [0.22, 0.05, 0.03]),
        );
        // The cabinet: a box on the wall, its door swung out, bottles.
        let wood = mtl(tex::WOOD, [0.75, 0.72, 0.65]).density(2.0);
        let cx = 12.9;
        m.cuboid(v3(cx - 0.12, y + 1.75, 2.15), v3(cx, y + 2.15, 2.85), wood);
        m.obox(
            v3(cx - 0.35, y + 1.95, 2.15),
            v3(0.25, 0.0, 0.0),
            v3(0.0, 0.2, 0.0),
            v3(0.0, 0.0, 0.01),
            wood,
        );
        for (k, z) in [2.3f32, 2.45, 2.6, 2.72].iter().enumerate() {
            let c = [
                [0.35, 0.2, 0.08],
                [0.2, 0.3, 0.35],
                [0.6, 0.58, 0.5],
                [0.3, 0.12, 0.1],
            ][k];
            m.prism(
                v3(cx - 0.06, y + 1.8, *z),
                v3(cx - 0.06, y + 1.9 + k as f32 * 0.015, *z),
                0.025,
                0.022,
                8,
                mtl(tex::GLASS, c),
            );
        }
        // One rolled off and broke in the sink.
        m.prism(
            v3(12.6, y + 0.86, 2.45),
            v3(12.6, y + 0.87, 2.45),
            0.04,
            0.04,
            8,
            mtl(tex::GLASS, [0.35, 0.2, 0.08]),
        );
    });
    spot(&mut spots, 12.65, 3.89, 2.5, BATH_U);
    spot(&mut spots, 10.4, 3.0, 4.2, BATH_U);

    // The study.
    b.room = STUDY;
    b.put(14.5, 0.55, 2, Some((0.7, 0.4, 0.78)), |m| {
        table(m, 1.4, 0.8, 0.78, DARK_WOOD);
        m.cuboid(v3(-0.68, 0.1, -0.38), v3(-0.3, 0.73, 0.38), DARK_WOOD);
        // A typewriter.
        m.cuboid(
            v3(-0.2, 0.78, -0.15),
            v3(0.2, 0.9, 0.15),
            mtl(tex::METAL, [0.25, 0.25, 0.25]).density(2.0),
        );
        m.cuboid(v3(-0.15, 0.9, 0.05), v3(0.15, 1.05, 0.08), PAPER_M);
    });
    b.put(14.5, 1.4, 0, Some((0.2, 0.2, 0.5)), chair);
    b.put(13.25, 3.5, 3, Some((0.9, 0.2, 2.2)), |m| {
        shelf(m, 1.8, 2.2, 0.38, true, 16)
    });
    b.put(15.2, 0.4, 2, None, |m| {
        let mut p = Mesh::new();
        lamp_shade(&mut p, 0.8);
        m.place(&p, v3(0.0, 1.05, 0.0), 0.0);
    });
    spot(&mut spots, 14.0, 3.79, 0.5, STUDY);
    spot(&mut spots, 13.3, 4.28, 3.2, STUDY);
    spot(&mut spots, 15.5, 3.0, 5.4, STUDY);
    notes.push(Spot {
        pos: v3(14.8, 3.79, 0.6),
        room: STUDY,
    });
    notes.push(Spot {
        pos: v3(13.3, 3.85, 4.0),
        room: STUDY,
    });

    // The attic.
    b.room = ATTIC;
    b.y = 6.0;
    let mut sheet = v3(0.0, 0.0, 0.0);
    for (i, (x, z)) in [
        (1.5f32, 3.5f32),
        (2.5, 8.5),
        (5.0, 3.3),
        (11.0, 3.4),
        (13.8, 8.4),
        (15.0, 4.0),
    ]
    .iter()
    .enumerate()
    {
        b.put(*x, *z, (i % 4) as u8, Some((0.5, 0.45, 0.9)), |m| {
            boxes_pile(m, 200 + i as u32)
        });
    }
    b.put(10.0, 8.6, 0, Some((0.55, 0.32, 0.62)), trunk);
    hides.push(Hide {
        room: ATTIC,
        at: v3(10.0, 6.6, 8.0),
        eye: v3(10.0, 6.69, 8.35),
        yaw: 0.0,
        exit: v3(10.0, 6.0, 7.7),
        kind: 2,
    });
    b.put(4.0, 7.0, 1, Some((0.25, 0.25, 1.6)), dress_form);
    b.put(12.5, 6.2, 3, Some((0.42, 0.66, 0.95)), crib);
    b.put(6.0, 4.0, 2, Some((0.2, 0.2, 0.5)), chair);
    {
        sheet.x = 3.2;
        sheet.z = 4.8;
        sheet.y = 6.0;
    }
    spot(&mut spots, 1.5, 6.9, 3.5, ATTIC);
    spot(&mut spots, 13.8, 6.85, 8.4, ATTIC);
    spot(&mut spots, 15.0, 6.9, 4.0, ATTIC);
    spot(&mut spots, 6.0, 6.46, 4.0, ATTIC);
    notes.push(Spot {
        pos: v3(10.0, 6.63, 8.6),
        room: ATTIC,
    });

    // The basement.
    b.room = BASEMENT;
    b.y = -3.0;
    // The shelves stand clear of the bricked arch at z 7.25.
    for z in [3.0f32, 5.2, 10.0] {
        b.put(0.3, z, 3, Some((0.9, 0.22, 2.0)), |m| {
            shelf(m, 1.8, 2.0, 0.4, false, 30 + z as u32)
        });
    }
    b.put(5.0, 11.6, 0, Some((0.9, 0.35, 0.9)), workbench);
    b.put(4.0, 6.5, 0, Some((0.22, 0.22, 0.5)), chair_with_ropes);
    b.put(8.6, 10.4, 0, Some((0.8, 0.8, 1.6)), cage);
    b.put(2.4, 11.55, 0, Some((0.77, 0.42, 0.97)), freezer);
    hides.push(Hide {
        room: BASEMENT,
        at: v3(2.4, -2.3, 10.9),
        eye: v3(2.4, -1.97, 11.2),
        yaw: 0.0,
        exit: v3(2.4, -3.0, 10.7),
        kind: 2,
    });
    for (x, z) in [(3.6f32, 6.0f32), (4.4, 7.0), (6.0, 9.5)] {
        b.mesh.prism(
            v3(x, -0.12, z),
            v3(x, -1.6, z),
            0.02,
            0.02,
            4,
            METAL_M.room(BASEMENT),
        );
    }
    spot(&mut spots, 0.4, -1.65, 5.2, BASEMENT);
    spot(&mut spots, 5.5, -2.09, 11.5, BASEMENT);
    spot(&mut spots, 9.0, -3.0, 1.0, BASEMENT);
    notes.push(Spot {
        pos: v3(4.6, -2.09, 11.5),
        room: BASEMENT,
    });

    // Boiler room and cellar.
    b.room = BOILER;
    b.put(14.6, 3.0, 0, Some((0.6, 0.6, 2.0)), boiler);
    let fuse_box = v3(12.0, -1.6, 0.12);
    b.mesh.cuboid(
        v3(11.7, -1.95, 0.08),
        v3(12.3, -1.25, 0.25),
        mtl(tex::METAL, [0.45, 0.48, 0.42]).room(BOILER),
    );
    b.mesh.prism(
        v3(12.3, -1.6, 0.15),
        v3(14.0, -1.6, 0.15),
        0.03,
        0.03,
        4,
        BLACK.room(BOILER),
    );
    spot(&mut spots, 11.0, -3.0, 5.4, BOILER);
    spot(&mut spots, 15.4, -3.0, 0.6, BOILER);
    b.room = CELLAR;
    for z in [7.0f32, 8.6, 10.2] {
        b.put(15.6, z, 1, Some((0.7, 0.2, 1.8)), |m| {
            shelf(m, 1.4, 1.8, 0.35, false, 40 + z as u32)
        });
    }
    for (x, z) in [(11.0f32, 11.3f32), (11.9, 11.3), (11.0, 10.5)] {
        b.put(x, z, 0, Some((0.38, 0.38, 0.9)), |m| {
            m.prism(
                v3(0.0, 0.0, 0.0),
                v3(0.0, 0.9, 0.0),
                0.38,
                0.38,
                10,
                mtl(tex::WOOD, [0.55, 0.4, 0.3]).density(2.0),
            )
        });
    }
    // A wine rack along the west wall, half its bottles gone, the rest
    // furred with dust; sacks gone to rot; a bulb on its flex.
    b.put(10.25, 8.4, 3, Some((0.25, 1.1, 1.9)), |m| {
        let wood = mtl(tex::WOOD, [0.45, 0.33, 0.24]).density(2.0);
        for x in [-1.1f32, -0.37, 0.37, 1.1] {
            m.cuboid(v3(x - 0.03, 0.0, -0.22), v3(x + 0.03, 1.9, 0.22), wood);
        }
        for k in 0..7 {
            let y = 0.1 + k as f32 * 0.27;
            m.cuboid(v3(-1.13, y, -0.22), v3(1.13, y + 0.025, 0.22), wood);
            let mut rng = Rng::new(900 + k);
            for j in 0..11 {
                if rng.f() < 0.45 {
                    continue;
                }
                let x = -1.0 + j as f32 * 0.2;
                let glass = mtl(
                    tex::GLASS,
                    if rng.f() < 0.6 {
                        [0.12, 0.2, 0.1]
                    } else {
                        [0.25, 0.08, 0.08]
                    },
                );
                m.prism(
                    v3(x, y + 0.1, 0.2),
                    v3(x, y + 0.1, -0.12),
                    0.04,
                    0.04,
                    8,
                    glass,
                );
                m.prism(
                    v3(x, y + 0.1, -0.12),
                    v3(x, y + 0.1, -0.2),
                    0.04,
                    0.014,
                    8,
                    glass,
                );
            }
        }
    });
    crate::manor::here(&mut b, |m| {
        let y = -3.0;
        let sack = mtl(tex::FABRIC, [0.5, 0.42, 0.3]).density(3.0);
        for (x, z, r) in [
            (14.4f32, 11.4f32, 0.0f32),
            (14.95, 11.35, 0.4),
            (14.6, 10.85, 1.2),
        ] {
            let (c, sn) = (r.cos(), r.sin());
            m.obox(
                v3(x, y + 0.22, z),
                v3(0.25 * c, 0.0, 0.25 * sn),
                v3(0.0, 0.22, 0.0),
                v3(-0.18 * sn, 0.0, 0.18 * c),
                sack,
            );
            m.obox(
                v3(x, y + 0.48, z),
                v3(0.15 * c, 0.0, 0.15 * sn),
                v3(0.0, 0.06, 0.0),
                v3(-0.1 * sn, 0.0, 0.1 * c),
                sack,
            );
        }
        // What leaked out of them, black on the floor.
        m.cuboid(
            v3(14.1, y + 0.003, 10.4),
            v3(15.3, y + 0.008, 11.0),
            mtl(tex::DIRT, [0.08, 0.07, 0.05]),
        );
        // The bulb on its flex.
        m.tube(
            v3(12.8, y + 2.6, 9.0),
            v3(12.8, y + 1.9, 9.0),
            0.005,
            0.005,
            3,
            v3(1.0, 0.0, 0.0),
            mtl(tex::FLAT, [0.05, 0.05, 0.05]),
        );
        m.prism(
            v3(12.8, y + 1.9, 9.0),
            v3(12.8, y + 1.78, 9.0),
            0.035,
            0.02,
            8,
            mtl(tex::FLAT, [1.0, 0.8, 0.5]).glow(0.8),
        );
    });
    b.solid(v3(14.1, -3.0, 10.6), v3(15.25, -2.5, 11.7));
    spot(&mut spots, 13.0, -3.0, 11.4, CELLAR);
    spot(&mut spots, 15.5, -2.39, 8.6, CELLAR);
    spot(&mut spots, 12.5, -3.0, 6.6, CELLAR);

    // The new rooms, the grounds, and the rot in all of it.
    let mfix = crate::manor::rooms(&mut b, &mut hides, &mut spots, &mut notes, &mut vases);
    crate::manor::grounds(&mut b, &mut spots, &mut notes);
    crate::manor::outside(&mut b);
    wall_feet(&mut b, &rooms);
    crate::manor::decay(&mut b, &rooms);

    // ---- lamps ---------------------------------------------------------------------
    let mut lamp = |pos: V3, color: [f32; 3], radius: f32, room: u8, kind: LampKind| {
        lamps.push(Lamp {
            pos,
            color,
            radius,
            room,
            mask: 0,
            kind,
        });
    };
    let warm = [1.0, 0.72, 0.42];
    lamp(
        v3(8.0, 2.45, 9.0),
        [0.9, 0.68, 0.45],
        6.0,
        HALL,
        LampKind::Flicker,
    );
    lamp(
        v3(0.9, 0.5, 9.0),
        [1.2, 0.4, 0.1],
        4.5,
        LIVING,
        LampKind::Fire,
    );
    lamp(
        v3(13.0, 2.5, 9.0),
        [0.7, 0.75, 0.6],
        5.5,
        KITCHEN,
        LampKind::Flicker,
    );
    lamp(
        v3(8.0, 2.5, 3.0),
        [0.8, 0.6, 0.4],
        4.5,
        STAIRS,
        LampKind::Steady,
    );
    lamp(
        v3(19.0, 2.7, 3.0),
        [0.7, 0.85, 0.9],
        7.0,
        GARAGE,
        LampKind::Power,
    );
    lamp(v3(8.0, 5.5, 3.0), warm, 5.0, CORRIDOR, LampKind::Steady);
    lamp(v3(8.0, 5.5, 10.0), warm, 5.5, CORRIDOR, LampKind::Dying);
    lamp(
        v3(0.4, 3.85, 7.7),
        [1.1, 0.68, 0.36],
        6.2,
        BEDROOM,
        LampKind::Steady,
    );
    lamp(
        v3(0.4, 3.6, 5.5),
        [0.4, 0.45, 0.9],
        2.5,
        NURSERY,
        LampKind::Steady,
    );
    lamp(
        v3(15.2, 4.0, 0.5),
        [0.5, 0.8, 0.45],
        3.5,
        STUDY,
        LampKind::Steady,
    );
    lamp(v3(8.0, 8.4, 5.5), warm, 6.0, ATTIC, LampKind::Flicker);
    lamp(
        v3(4.0, -0.6, 6.5),
        [0.9, 0.6, 0.35],
        5.0,
        BASEMENT,
        LampKind::Flicker,
    );
    lamp(
        v3(14.6, -2.5, 2.3),
        [1.0, 0.3, 0.05],
        3.0,
        BOILER,
        LampKind::Fire,
    );
    // The lanterns on the gate posts: someone still lights them.
    for px in [16.75f32, 21.25] {
        lamp(
            v3(px, 4.7, 30.0),
            [0.9, 0.6, 0.32],
            6.5,
            OUTSIDE,
            LampKind::Flicker,
        );
    }
    // The cellar's one bulb, low and yellow, ticking on its flex.
    lamp(
        v3(12.8, -1.25, 9.0),
        [0.75, 0.58, 0.36],
        5.0,
        CELLAR,
        LampKind::Flicker,
    );
    lamp(
        v3(8.0, 2.4, 13.2),
        [0.6, 0.7, 0.9],
        6.0,
        PORCH,
        LampKind::Porch,
    );
    crate::manor::lamps(&mut lamp);
    // Which rooms see into which.
    let mut links: Vec<RoomLink> = Vec::new();
    let mut windowed = 0u32;
    for wall in WALLS {
        for g in wall.gaps {
            let (x, z) = if wall.along_z {
                (wall.c, g.at)
            } else {
                (g.at, wall.c)
            };
            let (ox, oz) = if wall.along_z { (0.3, 0.0) } else { (0.0, 0.3) };
            let r1 = room_at(&rooms, wall.lvl, x - ox, z - oz);
            let r2 = room_at(&rooms, wall.lvl, x + ox, z + oz);
            if r1 == r2 {
                continue;
            }
            match g.kind {
                Gap::Door(n) => links.push(RoomLink {
                    a: r1,
                    b: r2,
                    door: Some(n),
                    hatch: false,
                }),
                Gap::Arch => links.push(RoomLink {
                    a: r1,
                    b: r2,
                    door: None,
                    hatch: false,
                }),
                Gap::Window => {
                    if r1 == OUTSIDE {
                        windowed |= 1 << r2;
                    }
                    if r2 == OUTSIDE {
                        windowed |= 1 << r1;
                    }
                }
            }
        }
    }
    for lvl in 1..4 {
        for h in floor_holes(lvl) {
            let (cx, cz) = ((h.0 + h.2) * 0.5, (h.1 + h.3) * 0.5);
            links.push(RoomLink {
                a: room_at(&rooms, lvl, cx, cz),
                b: room_at(&rooms, lvl - 1, cx, cz),
                door: None,
                hatch: lvl == 3,
            });
        }
    }
    for (i, r) in rooms.iter().enumerate() {
        for o in r.open_to {
            links.push(RoomLink {
                a: i as u8,
                b: *o,
                door: None,
                hatch: false,
            });
        }
    }
    let mut house = House {
        cells: Vec::new(),
        links,
        windowed,
        rooms,
        lamps,
        walks,
        boxes: b.boxes,
        walls_end,
        mesh: Mesh::new(),
        doors,
        hides,
        nodes: Vec::new(),
        edges: Vec::new(),
        spots,
        creaks: vec![
            v3(8.5, 0.0, 10.2),
            v3(7.2, 3.0, 10.6),
            v3(8.0, 3.0, 3.0),
            v3(4.0, 0.0, 8.2),
            v3(12.0, 0.0, 10.4),
            v3(6.0, 6.0, 6.0),
            v3(12.3, 3.0, 8.0),
            v3(3.0, 3.0, 4.2),
            v3(5.0, -3.0, 8.5),
        ],
        vases,
        notes,
        fix: Fixtures {
            keypad,
            fuse_box,
            safe,
            car: car_at,
            car_fuel: v3(20.0, 0.9, 3.8),
            garage_button,
            hatch: HATCH,
            hatch_pull: v3(7.7, 5.7, 7.4),
            clock: v3(6.25, 0.0, 7.2),
            doll: v3(3.0, 3.0, 3.2),
            rocking: v3(4.5, 3.0, 7.2),
            sheet,
            tv: v3(5.4, 0.75, 7.0),
            flare_box: v3(21.05, 0.91, 1.62),
            gate_dial: mfix.gate_dial,
            attic_scratch: mfix.attic_scratch,
            dumb: v3(DUMB_AT.0, 0.85, DUMB_AT.1),
            doll_tomb: v3(-8.62, -2.3, 6.3),
            piano: v3(3.6, 0.75, 6.62),
            cot: v3(4.6, 3.55, 0.75),
            slab: v3(-12.1, -3.0, 5.05),
            levers: [v3(35.75, 1.1, 20.4), v3(15.72, 1.1, -6.0)],
        },
        patrol: Vec::new(),
        old_nodes: 0,
    };
    for i in 0..house.lamps.len() {
        let m = house.mask_for(house.lamps[i].room);
        house.lamps[i].mask = m;
    }
    // Creaky boards look a shade darker, for the person who notices.
    for c in house.creaks.clone() {
        let room = house.room_at(c.add(v3(0.0, 0.2, 0.0)));
        b.mesh.cuboid(
            v3(c.x - 0.45, c.y + 0.002, c.z - 0.1),
            v3(c.x + 0.45, c.y + 0.006, c.z + 0.1),
            mtl(tex::FLOOR, [0.55, 0.5, 0.45]).room(room),
        );
    }
    // In runs by where they stand, so a frame draws only what is near and
    // in front (IC-1013: the manor is three houses of triangles).
    let (mesh, cells) = b.mesh.into_cells(6.0, &|room| room);
    house.mesh = mesh;
    house.cells = cells;
    nav(&mut house);
    house
}

/// The Keeper's paths: a node in each room and at each opening, and the
/// stairs between floors.
fn nav(h: &mut House) {
    let n = |lvl: usize, x: f32, z: f32| v3(x, LEVEL_Y[lvl], z);
    let mut nodes = vec![
        n(1, 3.0, 8.5),   // 0 living
        n(1, 8.0, 9.0),   // 1 hall
        n(1, 8.0, 11.2),  // 2 hall by the front door
        n(1, 13.0, 10.4), // 3 kitchen
        n(1, 4.5, 4.8),   // 4 dining
        n(1, 8.0, 5.4),   // 5 stair hall
        n(1, 8.0, 1.0),   // 6 stair hall north
        n(1, 11.5, 2.5),  // 7 bathroom
        n(1, 14.5, 3.0),  // 8 laundry
        n(1, 17.4, 5.0),  // 9 garage
        n(1, 6.0, 9.0),   // 10 arch living-hall
        n(1, 10.0, 9.0),  // 11 door hall-kitchen
        n(1, 3.0, 6.0),   // 12 door living-dining
        n(1, 6.0, 5.4),   // 13 door dining-stairs
        n(1, 7.4, 0.45),  // 14 basement door
        n(1, 6.7, 0.45),  // 15 top of the basement stairs
        n(1, 14.5, 6.0),  // 16 door kitchen-laundry
        n(1, 11.5, 6.0),  // 17 door kitchen-bath
        n(1, 16.0, 3.0),  // 18 door laundry-garage
        n(1, 8.0, 6.0),   // 19 arch hall-stairs
        n(1, 9.3, 5.8),   // 20 foot of the stairs
        n(2, 9.3, 0.45),  // 21 top of the stairs
        n(2, 7.6, 1.0),   // 22 landing north
        n(2, 7.4, 4.5),   // 23 landing middle
        n(2, 8.0, 9.0),   // 24 landing south
        n(2, 8.0, 11.2),  // 25 landing end
        n(2, 6.0, 4.5),   // 26 nursery door
        n(2, 6.0, 9.0),   // 27 spare room door
        n(2, 10.0, 0.45), // 28 bath door
        n(2, 10.0, 9.0),  // 29 big bedroom door
        n(2, 14.5, 6.0),  // 30 study door
        n(2, 3.4, 3.6),   // 31 nursery
        n(2, 3.5, 9.6),   // 32 spare room
        n(2, 11.4, 2.6),  // 33 upstairs bath
        n(2, 12.6, 8.8),  // 34 big bedroom
        n(2, 14.5, 3.0),  // 35 study
        n(2, 7.7, 5.0),   // 36 foot of the ladder
        n(3, 7.7, 8.8),   // 37 top of the ladder
        n(3, 4.0, 5.5),   // 38 attic west
        n(3, 9.6, 5.0),   // 39 attic middle
        n(3, 12.0, 5.5),  // 40 attic east
        n(0, 6.7, 5.4),   // 41 foot of the basement stairs
        n(0, 4.5, 8.5),   // 42 basement middle
        n(0, 4.5, 3.0),   // 43 basement north
        n(0, 8.5, 7.5),   // 44 basement east
        n(0, 10.0, 3.0),  // 45 boiler door
        n(0, 12.6, 3.0),  // 46 boiler room
        n(0, 10.0, 9.0),  // 47 cellar arch
        n(0, 13.0, 9.0),  // 48 cellar
        n(1, 11.0, 9.0),  // 49 kitchen, by the hall door
        n(1, 11.0, 7.0),  // 50 kitchen, north-west
        n(1, 14.8, 7.0),  // 51 kitchen, north-east
        n(1, 11.0, 10.5), // 52 kitchen, south-west
        n(0, 8.6, 5.6),   // 53 basement, past the stairs
        n(3, 9.6, 8.8),   // 54 attic, beside the ladder
        n(2, 6.5, 6.0),   // 55 landing, west of the attic ladder
        n(2, 6.5, 9.0),   // 56 landing, past the attic ladder
    ];
    let e = |a: usize, b: usize| Edge {
        a,
        b,
        door: None,
        ladder: false,
    };
    let d = |a: usize, b: usize, door: u8| Edge {
        a,
        b,
        door: Some(door),
        ladder: false,
    };
    let mut edges = vec![
        e(0, 10),
        e(10, 1),
        e(1, 2),
        e(1, 11),
        d(11, 49, 1),
        e(49, 52),
        e(52, 3),
        e(49, 50),
        e(50, 51),
        e(0, 12),
        d(12, 4, 2),
        e(4, 13),
        d(13, 5, 3),
        e(1, 19),
        e(19, 5),
        e(5, 6),
        d(6, 14, D_BASEMENT),
        e(14, 15),
        e(51, 16),
        d(16, 8, 6),
        e(50, 17),
        d(17, 7, 7),
        d(8, 18, 8),
        e(18, 9),
        e(19, 20),
        e(20, 21),
        e(21, 22),
        e(22, 23),
        // The attic ladder fills the middle of the landing: round it by the west side.
        e(23, 55),
        e(55, 56),
        e(56, 24),
        e(24, 25),
        e(23, 26),
        d(26, 31, 9),
        e(24, 27),
        d(27, 32, 10),
        e(21, 28),
        d(28, 33, 11),
        e(24, 29),
        d(29, 34, 12),
        e(34, 30),
        d(30, 35, 13),
        e(23, 36),
        Edge {
            a: 36,
            b: 37,
            door: None,
            ladder: true,
        },
        e(37, 54),
        e(54, 39),
        e(39, 38),
        e(39, 40),
        e(15, 41),
        e(41, 42),
        e(42, 43),
        e(42, 44),
        e(41, 53),
        e(53, 45),
        e(53, 44),
        d(45, 46, 14),
        e(44, 47),
        e(47, 48),
    ];
    let mut patrol = vec![
        0, 2, 3, 4, 7, 8, 9, 22, 25, 31, 32, 33, 34, 35, 38, 40, 42, 43, 46, 48,
    ];
    h.old_nodes = nodes.len();
    let (mn, me, mp) = crate::manor::nav(nodes.len());
    nodes.extend(mn);
    edges.extend(me);
    patrol.extend(mp);
    h.nodes = nodes;
    h.edges = edges;
    h.patrol = patrol;
}
