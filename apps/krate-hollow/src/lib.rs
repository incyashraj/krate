//! Hollow -- a first-person horror game in a dark house, drawn with scene3d.
//!
//! You wake up in an old house. Three keys are hidden in its rooms and the
//! front door takes all three. Someone else lives here: she walks slowly, she
//! hears you run, and if she reaches you the night starts again.
//!
//! This is Krate's model for a 3D game, and the shape a request like "a horror
//! game like Granny", "a Minecraft-style world" or "an FPS" should start from.
//! Everything a first- or third-person game needs is here, small enough to
//! transform:
//!
//! - **The view**: a camera from yaw and pitch, first person by default and
//!   over the shoulder on `V` (a third-person game starts there instead).
//! - **Looking around**: the mouse is captured on the first click
//!   (`pointer::capture`), so it turns the view however far it travels;
//!   Escape gives it back. A held button drags the view where capture is
//!   refused. On a phone, the left thumb walks and the right thumb looks
//!   (`touch::touches`), and a gamepad's two sticks do the same.
//! - **The world**: a grid map in text, turned into wall, floor, ceiling,
//!   doorway and furniture meshes once at startup, and drawn with one call
//!   per material each frame. Collision reads the same grid.
//! - **The look**: tiny procedural textures (16 pixels a side) that the host
//!   magnifies with hard edges -- the low-pixel look of a 2000s horror game --
//!   dense near-black fog, a low ambient floor, and the light pointing where
//!   the camera looks, so the view reads as a torch in a dark room.
//! - **Someone after you**: a chaser that wanders, hears footsteps (louder
//!   when you run), sees down corridors, and follows a breadth-first path over
//!   the grid when she knows where you are.
//! - **The rest of a finished game**: a title, a HUD in an Overlay over the
//!   scene, synthesized sound (steps, her steps, a heartbeat, a key, the
//!   catch), a stamina limit on running, and the fastest escape kept in
//!   `store.kv`.
//!
//! `quick` plays it by itself: the autopilot walks the grid's paths to every
//! key and out of the front door with the chaser loose, then prints what
//! happened, so the automated check proves the whole loop moved and not just
//! that a frame was drawn.
//!
//! `#![no_std]`: every mesh is built once at startup into `Vec`s and reused;
//! nothing in a frame allocates except the HUD's few changed labels.

#![no_std]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use krate::audio::playback::{self, StreamConfig};
use krate::audio::types::SampleFormat;
use krate::bindings::krate::io::{args, stdio};
use krate::bindings::krate::time::clock;
use krate::gfx::{scene3d, types as gfx};
use krate::math::F32Ext;
use krate::ui::{events, pointer, screen, touch, tree, types, window};

// ---- the house --------------------------------------------------------------

/// The house, one character per cell, seen from above with north at the top.
///
/// `#` wall, `.` floor, `d` doorway, `K` a key, `E` the front door (in the
/// outer wall), `P` where you wake, `G` where she starts, and furniture that
/// blocks the cell: `B` bed, `T` table, `C` wardrobe. A new level is a new
/// picture: every mesh, every collision and every path is read from it.
const MAP: [&[u8; 16]; 14] = [
    b"################",
    b"#P..#.....#....#",
    b"#...#..C..#..K.#",
    b"#...d.....d....#",
    b"#B..#.....#....#",
    b"##d####d####d###",
    b"#......#.......#",
    b"#..T...d...G...#",
    b"#......#.......#",
    b"###d#######d####",
    b"#K...#.........#",
    b"#....d....T....E",
    b"#....#.......K.#",
    b"################",
];
const COLS: i32 = 16;
const ROWS: i32 = 14;
/// Metres a cell is across.
const CELL: f32 = 2.0;
/// Ceiling height.
const WALL_H: f32 = 2.6;
/// Top of a doorway; the lintel fills the rest.
const DOOR_H: f32 = 2.1;
/// How far a door frame's posts stand in from the cell's edge.
const POST: f32 = 0.16;
const KEYS: usize = 3;

// ---- feel ------------------------------------------------------------------

const EYE: f32 = 1.55;
const RADIUS: f32 = 0.28;
const WALK: f32 = 2.5;
const RUN: f32 = 4.0;
/// Seconds of running a full breath buys.
const STAMINA: f32 = 3.0;
/// Radians the view turns per pixel of mouse motion.
const MOUSE_TURN: f32 = 0.0025;
/// Radians per pixel a thumb drags on a touch screen.
const TOUCH_TURN: f32 = 0.006;
/// Radians a second the arrow keys and a right stick turn at full tilt.
const KEY_TURN: f32 = 2.2;
const PITCH_LIMIT: f32 = 1.2;
const STICK_DEADZONE: f32 = 0.15;
/// Pixels a thumb travels from where it landed to push the stick all the way.
const THUMB_TRAVEL: f32 = 70.0;

const HER_WANDER: f32 = 1.1;
const HER_HUNT: f32 = 2.0;
/// Each key she notices you took makes her this much faster.
const HER_PER_KEY: f32 = 0.2;
/// How long she keeps hunting after she last heard or saw you.
const HER_MEMORY: f32 = 5.0;
const CATCH: f32 = 0.75;

const BEST_KEY: &str = "best-escape-tenths";
/// Frames the quick run draws; it simulates `QUICK_STEPS` steps per frame.
const QUICK_FRAMES: u32 = 420;
const QUICK_STEPS: u32 = 6;

const ROOT_ID: u64 = 1;
const SCENE_ID: u64 = 2;

// ---- small maths -------------------------------------------------------------

type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn norm(a: V3) -> V3 {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len > 0.0 {
        scale(a, 1.0 / len)
    } else {
        a
    }
}

fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

/// A repeatable 0..1 value for a pixel or a cell, so the textures and the
/// wandering are the same on every run and every machine.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65_535.0
}

// ---- the grid ----------------------------------------------------------------

fn cell(cx: i32, cz: i32) -> u8 {
    if cx < 0 || cz < 0 {
        return b'#';
    }
    MAP.get(cz as usize)
        .and_then(|row| row.get(cx as usize))
        .copied()
        .unwrap_or(b'#')
}

fn is_wall(c: u8) -> bool {
    c == b'#' || c == b'E'
}

/// Walls and furniture: nothing walks through these.
fn blocks(c: u8) -> bool {
    is_wall(c) || c == b'B' || c == b'T' || c == b'C'
}

fn cell_of(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (z / CELL).floor() as i32)
}

fn centre(cx: i32, cz: i32) -> (f32, f32) {
    ((cx as f32 + 0.5) * CELL, (cz as f32 + 0.5) * CELL)
}

/// Whether a doorway runs north-south (walls either side of it east and
/// west). Otherwise it runs east-west.
fn doorway_runs_north_south(cx: i32, cz: i32) -> bool {
    is_wall(cell(cx - 1, cz)) && is_wall(cell(cx + 1, cz))
}

/// Whether a point on the floor is inside something solid. A doorway is open
/// except for the posts of its frame.
fn solid(x: f32, z: f32) -> bool {
    let (cx, cz) = cell_of(x, z);
    let c = cell(cx, cz);
    if blocks(c) {
        return true;
    }
    if c == b'd' {
        let lx = x - cx as f32 * CELL;
        let lz = z - cz as f32 * CELL;
        let across = if doorway_runs_north_south(cx, cz) {
            lx
        } else {
            lz
        };
        return !(POST..=CELL - POST).contains(&across);
    }
    false
}

/// Whether a body of `RADIUS` fits at a point.
fn fits(x: f32, z: f32) -> bool {
    !(solid(x - RADIUS, z - RADIUS)
        || solid(x + RADIUS, z - RADIUS)
        || solid(x - RADIUS, z + RADIUS)
        || solid(x + RADIUS, z + RADIUS))
}

/// Move by (dx, dz), one axis at a time, so a body slides along a wall
/// instead of sticking to it.
fn slide(x: &mut f32, z: &mut f32, dx: f32, dz: f32) {
    if fits(*x + dx, *z) {
        *x += dx;
    }
    if fits(*x, *z + dz) {
        *z += dz;
    }
}

/// Every cell's step count to `target` over walkable cells, breadth first.
/// `u16::MAX` where it cannot be reached. One pass gives a path from
/// anywhere, so one search a few times a second steers the chaser and the
/// autopilot alike.
fn paths_to(target: (i32, i32)) -> [u16; (COLS * ROWS) as usize] {
    let mut dist = [u16::MAX; (COLS * ROWS) as usize];
    let mut queue = [0_u16; (COLS * ROWS) as usize];
    let index = |cx: i32, cz: i32| (cz * COLS + cx) as usize;
    if blocks(cell(target.0, target.1)) {
        return dist;
    }
    if let Some(d) = dist.get_mut(index(target.0, target.1)) {
        *d = 0;
    }
    let (mut head, mut tail) = (0_usize, 0_usize);
    if let Some(q) = queue.get_mut(tail) {
        *q = index(target.0, target.1) as u16;
        tail += 1;
    }
    while head < tail {
        let at = queue.get(head).copied().unwrap_or(0) as i32;
        head += 1;
        let (cx, cz) = (at % COLS, at / COLS);
        let here = dist.get(at as usize).copied().unwrap_or(u16::MAX);
        for (nx, nz) in [(cx + 1, cz), (cx - 1, cz), (cx, cz + 1), (cx, cz - 1)] {
            if blocks(cell(nx, nz)) || nx < 0 || nz < 0 || nx >= COLS || nz >= ROWS {
                continue;
            }
            if let Some(d) = dist.get_mut(index(nx, nz)) {
                if *d == u16::MAX {
                    *d = here.saturating_add(1);
                    if let Some(q) = queue.get_mut(tail) {
                        *q = index(nx, nz) as u16;
                        tail += 1;
                    }
                }
            }
        }
    }
    dist
}

/// The point to walk toward to get one step closer along `dist`: the next
/// cell's centre, or the target itself once in its cell.
fn next_step(dist: &[u16], x: f32, z: f32, goal: (f32, f32)) -> (f32, f32) {
    let (cx, cz) = cell_of(x, z);
    let here = dist
        .get((cz * COLS + cx).max(0) as usize)
        .copied()
        .unwrap_or(u16::MAX);
    if here == 0 {
        return goal;
    }
    let mut best = (here, centre(cx, cz));
    for (nx, nz) in [(cx + 1, cz), (cx - 1, cz), (cx, cz + 1), (cx, cz - 1)] {
        if nx < 0 || nz < 0 || nx >= COLS || nz >= ROWS {
            continue;
        }
        let d = dist
            .get((nz * COLS + nx) as usize)
            .copied()
            .unwrap_or(u16::MAX);
        if d < best.0 {
            best = (d, centre(nx, nz));
        }
    }
    best.1
}

/// Whether nothing but air lies between two points at eye height.
fn line_of_sight(a: (f32, f32), b: (f32, f32)) -> bool {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dz * dz).sqrt();
    let steps = (len / 0.25) as i32;
    for i in 1..steps.max(1) {
        let t = i as f32 / steps as f32;
        let (cx, cz) = cell_of(a.0 + dx * t, a.1 + dz * t);
        if is_wall(cell(cx, cz)) {
            return false;
        }
    }
    true
}

// ---- meshes ------------------------------------------------------------------

/// Triangles with texture coordinates, in the shape `scene3d::textured`
/// takes: nine floats per triangle in `v`, six in `uv`.
#[derive(Default)]
struct Mesh {
    v: Vec<f32>,
    uv: Vec<f32>,
}

impl Mesh {
    /// A quad from four corners going round, `u` and `v` tiles across it.
    fn quad(&mut self, a: V3, b: V3, c: V3, d: V3, u: f32, v: f32) {
        for p in [a, b, c, a, c, d] {
            self.v.extend_from_slice(&p);
        }
        self.uv
            .extend_from_slice(&[0.0, v, u, v, u, 0.0, 0.0, v, u, 0.0, 0.0, 0.0]);
    }

    /// An axis-aligned box from its low and high corners, its texture tiled
    /// once every `tile` metres.
    fn cuboid(&mut self, lo: V3, hi: V3, tile: f32) {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let (w, h, d) = ((x1 - x0) / tile, (y1 - y0) / tile, (z1 - z0) / tile);
        self.quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], w, h);
        self.quad([x1, y0, z1], [x0, y0, z1], [x0, y1, z1], [x1, y1, z1], w, h);
        self.quad([x0, y0, z1], [x0, y0, z0], [x0, y1, z0], [x0, y1, z1], d, h);
        self.quad([x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0], d, h);
        self.quad([x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1], w, d);
        self.quad([x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0], w, d);
    }
}

/// Everything that never moves, by material.
struct House {
    walls: Mesh,
    floor: Mesh,
    ceiling: Mesh,
    wood: Mesh,
    cloth: Mesh,
    door: Mesh,
    /// Where the keys lie and where you and she start.
    keys: [(f32, f32); KEYS],
    start: (f32, f32),
    her_start: (f32, f32),
    /// The front door: its cell, and the point in front of it.
    exit: (i32, i32),
    exit_front: (f32, f32),
}

fn build_house() -> House {
    let mut house = House {
        walls: Mesh::default(),
        floor: Mesh::default(),
        ceiling: Mesh::default(),
        wood: Mesh::default(),
        cloth: Mesh::default(),
        door: Mesh::default(),
        keys: [(0.0, 0.0); KEYS],
        start: centre(1, 1),
        her_start: centre(COLS - 2, ROWS - 2),
        exit: (COLS - 1, 0),
        exit_front: centre(COLS - 2, 1),
    };
    let (w, d) = (COLS as f32 * CELL, ROWS as f32 * CELL);
    // One floor and one ceiling for the whole house: walls stand on top of
    // them, and the texture repeats once a cell.
    house.floor.quad(
        [0.0, 0.0, 0.0],
        [w, 0.0, 0.0],
        [w, 0.0, d],
        [0.0, 0.0, d],
        COLS as f32,
        ROWS as f32,
    );
    house.ceiling.quad(
        [0.0, WALL_H, 0.0],
        [w, WALL_H, 0.0],
        [w, WALL_H, d],
        [0.0, WALL_H, d],
        COLS as f32,
        ROWS as f32,
    );
    let mut found = 0;
    for cz in 0..ROWS {
        for cx in 0..COLS {
            let c = cell(cx, cz);
            let (x0, z0) = (cx as f32 * CELL, cz as f32 * CELL);
            let (x1, z1) = (x0 + CELL, z0 + CELL);
            if is_wall(c) {
                // A face wherever a wall cell meets an open one. Inner faces
                // nobody can see are never made.
                let faces: [(i32, i32, V3, V3); 4] = [
                    (0, -1, [x1, 0.0, z0], [x0, 0.0, z0]),
                    (0, 1, [x0, 0.0, z1], [x1, 0.0, z1]),
                    (-1, 0, [x0, 0.0, z0], [x0, 0.0, z1]),
                    (1, 0, [x1, 0.0, z1], [x1, 0.0, z0]),
                ];
                for (dx, dz, a, b) in faces {
                    if is_wall(cell(cx + dx, cz + dz)) {
                        continue;
                    }
                    let top_a = [a[0], WALL_H, a[2]];
                    let top_b = [b[0], WALL_H, b[2]];
                    if c == b'E' {
                        house.exit = (cx, cz);
                        house.exit_front = centre(cx + dx, cz + dz);
                        house.door.quad(a, b, top_b, top_a, 1.0, 1.0);
                    } else {
                        house.walls.quad(a, b, top_b, top_a, 1.0, 1.0);
                    }
                }
                continue;
            }
            match c {
                b'P' => house.start = centre(cx, cz),
                b'G' => house.her_start = centre(cx, cz),
                b'K' => {
                    if let Some(slot) = house.keys.get_mut(found) {
                        *slot = centre(cx, cz);
                        found += 1;
                    }
                }
                b'd' => {
                    // A frame round the opening: a lintel over it and a post
                    // either side, so a doorway reads as a door.
                    house.wood.cuboid([x0, DOOR_H, z0], [x1, WALL_H, z1], 0.5);
                    if doorway_runs_north_south(cx, cz) {
                        house
                            .wood
                            .cuboid([x0, 0.0, z0], [x0 + POST, DOOR_H, z1], 0.5);
                        house
                            .wood
                            .cuboid([x1 - POST, 0.0, z0], [x1, DOOR_H, z1], 0.5);
                    } else {
                        house
                            .wood
                            .cuboid([x0, 0.0, z0], [x1, DOOR_H, z0 + POST], 0.5);
                        house
                            .wood
                            .cuboid([x0, 0.0, z1 - POST], [x1, DOOR_H, z1], 0.5);
                    }
                }
                b'T' => {
                    house.wood.cuboid(
                        [x0 + 0.25, 0.72, z0 + 0.35],
                        [x1 - 0.25, 0.8, z1 - 0.35],
                        0.5,
                    );
                    for (lx, lz) in [(0.35, 0.45), (1.55, 0.45), (0.35, 1.45), (1.55, 1.45)] {
                        house.wood.cuboid(
                            [x0 + lx, 0.0, z0 + lz],
                            [x0 + lx + 0.1, 0.72, z0 + lz + 0.1],
                            0.5,
                        );
                    }
                }
                b'B' => {
                    house
                        .wood
                        .cuboid([x0 + 0.15, 0.0, z0 + 0.1], [x1 - 0.15, 0.35, z1 - 0.1], 0.5);
                    house.wood.cuboid(
                        [x0 + 0.15, 0.0, z0 + 0.05],
                        [x1 - 0.15, 1.1, z0 + 0.15],
                        0.5,
                    );
                    house.cloth.cuboid(
                        [x0 + 0.2, 0.35, z0 + 0.15],
                        [x1 - 0.2, 0.55, z1 - 0.15],
                        0.6,
                    );
                    house.cloth.cuboid(
                        [x0 + 0.4, 0.55, z0 + 0.22],
                        [x1 - 0.4, 0.68, z0 + 0.6],
                        0.3,
                    );
                }
                b'C' => {
                    house
                        .wood
                        .cuboid([x0 + 0.2, 0.0, z0 + 0.2], [x1 - 0.2, 1.95, z1 - 0.6], 0.5);
                }
                _ => {}
            }
        }
    }
    house
}

/// An untextured box, for meshes drawn through `scene3d::place`.
fn solid_box(out: &mut Vec<f32>, lo: V3, hi: V3) {
    let mut mesh = Mesh::default();
    mesh.cuboid(lo, hi, 1.0);
    out.extend_from_slice(&mesh.v);
}

/// Her, standing at the origin facing -z, one mesh per colour.
struct Figure {
    dress: Vec<f32>,
    skin: Vec<f32>,
    hair: Vec<f32>,
    eyes: Vec<f32>,
}

fn build_her() -> Figure {
    let mut f = Figure {
        dress: Vec::new(),
        skin: Vec::new(),
        hair: Vec::new(),
        eyes: Vec::new(),
    };
    solid_box(&mut f.dress, [-0.3, 0.0, -0.22], [0.3, 1.1, 0.22]);
    solid_box(&mut f.dress, [-0.22, 1.1, -0.15], [0.22, 1.46, 0.15]);
    solid_box(&mut f.skin, [-0.34, 0.78, -0.08], [-0.23, 1.42, 0.08]);
    solid_box(&mut f.skin, [0.23, 0.78, -0.08], [0.34, 1.42, 0.08]);
    solid_box(&mut f.skin, [-0.14, 1.47, -0.15], [0.14, 1.76, 0.13]);
    solid_box(&mut f.hair, [-0.15, 1.7, -0.14], [0.15, 1.8, 0.15]);
    solid_box(&mut f.hair, [-0.09, 1.74, 0.08], [0.09, 1.9, 0.24]);
    solid_box(&mut f.eyes, [-0.1, 1.6, -0.165], [-0.03, 1.645, -0.15]);
    solid_box(&mut f.eyes, [0.03, 1.6, -0.165], [0.1, 1.645, -0.15]);
    f
}

/// You, for the over-the-shoulder view: blocky, facing -z.
struct Body {
    shirt: Vec<f32>,
    legs: Vec<f32>,
    skin: Vec<f32>,
}

fn build_body() -> Body {
    let mut b = Body {
        shirt: Vec::new(),
        legs: Vec::new(),
        skin: Vec::new(),
    };
    solid_box(&mut b.legs, [-0.2, 0.0, -0.1], [-0.02, 0.75, 0.1]);
    solid_box(&mut b.legs, [0.02, 0.0, -0.1], [0.2, 0.75, 0.1]);
    solid_box(&mut b.shirt, [-0.22, 0.75, -0.12], [0.22, 1.35, 0.12]);
    solid_box(&mut b.shirt, [-0.34, 0.8, -0.09], [-0.23, 1.33, 0.09]);
    solid_box(&mut b.shirt, [0.23, 0.8, -0.09], [0.34, 1.33, 0.09]);
    solid_box(&mut b.skin, [-0.15, 1.36, -0.15], [0.15, 1.66, 0.15]);
    b
}

/// An old key, centred on the origin.
fn build_key() -> Vec<f32> {
    let mut v = Vec::new();
    solid_box(&mut v, [-0.08, 0.1, -0.015], [0.08, 0.13, 0.015]);
    solid_box(&mut v, [-0.08, 0.25, -0.015], [0.08, 0.28, 0.015]);
    solid_box(&mut v, [-0.08, 0.1, -0.015], [-0.05, 0.28, 0.015]);
    solid_box(&mut v, [0.05, 0.1, -0.015], [0.08, 0.28, 0.015]);
    solid_box(&mut v, [-0.015, -0.16, -0.015], [0.015, 0.1, 0.015]);
    solid_box(&mut v, [0.015, -0.16, -0.015], [0.07, -0.12, 0.015]);
    solid_box(&mut v, [0.015, -0.07, -0.015], [0.055, -0.03, 0.015]);
    v
}

// ---- textures ----------------------------------------------------------------

/// A tiny image, drawn pixel by pixel. Kept tiny on purpose: the host
/// magnifies a texture with hard edges, so 16 pixels across a wall is the
/// chunky low-resolution look, at no cost.
struct Image {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

fn paint(w: u32, h: u32, mut pixel: impl FnMut(i32, i32) -> [f32; 3]) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let [r, g, b] = pixel(x, y);
            rgba.push(clamp(r, 0.0, 255.0) as u8);
            rgba.push(clamp(g, 0.0, 255.0) as u8);
            rgba.push(clamp(b, 0.0, 255.0) as u8);
            rgba.push(255);
        }
    }
    Image { w, h, rgba }
}

/// Old striped wallpaper with a skirting board and damp stains.
fn wallpaper() -> Image {
    paint(16, 32, |x, y| {
        let grime = hash(x, y, 1) * 14.0 - 7.0;
        if y >= 28 {
            return [52.0 + grime, 37.0 + grime, 26.0 + grime];
        }
        let stripe = if x % 4 == 0 { -16.0 } else { 0.0 };
        let stain = if hash(x / 3, y / 4, 2) > 0.86 {
            -22.0
        } else {
            0.0
        };
        let fade = y as f32 * 0.4;
        [
            98.0 + stripe + stain + grime + fade,
            92.0 + stripe + stain + grime + fade,
            68.0 + stripe + stain + grime,
        ]
    })
}

/// Floorboards: a plank every four pixels, each its own shade.
fn floorboards() -> Image {
    paint(16, 16, |x, y| {
        let plank = y / 4;
        let seam = if y % 4 == 3 { -30.0 } else { 0.0 };
        let end = if (x + plank * 5) % 16 == 0 {
            -24.0
        } else {
            0.0
        };
        let shade = hash(plank, 0, 3) * 24.0 - 12.0;
        let grain = hash(x, y, 4) * 10.0;
        [
            86.0 + shade + seam + end + grain,
            60.0 + shade + seam + end + grain,
            38.0 + shade * 0.6 + seam + end,
        ]
    })
}

fn plaster() -> Image {
    paint(16, 16, |x, y| {
        let n = hash(x, y, 5) * 12.0;
        let stain = if hash(x / 4, y / 4, 6) > 0.8 {
            -20.0
        } else {
            0.0
        };
        [106.0 + n + stain, 101.0 + n + stain, 90.0 + n + stain * 1.3]
    })
}

fn wood() -> Image {
    paint(16, 16, |x, y| {
        let grain = if (y + (x / 5)) % 5 == 0 { -14.0 } else { 0.0 };
        let n = hash(x, y, 7) * 10.0;
        [64.0 + grain + n, 42.0 + grain + n, 28.0 + grain]
    })
}

fn cloth() -> Image {
    paint(16, 16, |x, y| {
        let check = if (x / 4 + y / 4) % 2 == 0 { 10.0 } else { -6.0 };
        let n = hash(x, y, 8) * 8.0;
        [136.0 + check + n, 126.0 + check + n, 112.0 + check + n]
    })
}

/// The front door: vertical planks, iron straps, a brass handle.
fn front_door() -> Image {
    paint(16, 32, |x, y| {
        if x == 12 && (16..19).contains(&y) {
            return [200.0, 160.0, 70.0];
        }
        if y == 6 || y == 25 {
            return [40.0, 38.0, 36.0];
        }
        let seam = if x % 4 == 0 { -20.0 } else { 0.0 };
        let n = hash(x, y, 9) * 12.0;
        [92.0 + seam + n, 52.0 + seam + n, 34.0 + seam]
    })
}

// ---- sound -------------------------------------------------------------------

const RATE: u32 = 22_050;

/// A short sound as 16-bit mono PCM: a pitch sweep from `from_hz` to `to_hz`
/// over `millis`, as a sine (0), a square (1) or noise (2), with a fast
/// attack and a falling tail so it never clicks.
fn synth(millis: u32, from_hz: f32, to_hz: f32, shape: u8, volume: f32) -> Vec<u8> {
    let frames = RATE * millis / 1000;
    let mut out = Vec::with_capacity(frames as usize * 2);
    let mut phase = 0.0_f32;
    for i in 0..frames {
        let t = i as f32 / frames.max(1) as f32;
        phase += (from_hz + (to_hz - from_hz) * t) / RATE as f32;
        phase -= phase.floor();
        let wave = match shape {
            0 => (phase * core::f32::consts::TAU).sin(),
            1 => {
                if phase < 0.5 {
                    0.6
                } else {
                    -0.6
                }
            }
            _ => hash(i as i32, 0, 11) * 2.0 - 1.0,
        };
        let attack = clamp(t / 0.03, 0.0, 1.0);
        let tail = (1.0 - t) * (1.0 - t);
        let sample = (wave * attack * tail * volume * 30_000.0) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Every sound the game makes, loaded once. A machine with no sound device
/// leaves `stream` at 0 and every `play` does nothing.
struct Sounds {
    stream: u64,
    step: u64,
    her_step: u64,
    heart: u64,
    key: u64,
    caught: u64,
    unlock: u64,
}

impl Sounds {
    fn load() -> Self {
        let mut s = Sounds {
            stream: 0,
            step: 0,
            her_step: 0,
            heart: 0,
            key: 0,
            caught: 0,
            unlock: 0,
        };
        let Ok(stream) = playback::open(StreamConfig {
            sample_rate: RATE,
            channels: 1,
            format: SampleFormat::PcmS16,
            buffer_frames: 1024,
        }) else {
            return s;
        };
        if playback::start(stream).is_err() {
            return s;
        }
        s.stream = stream;
        let load = |pcm: Vec<u8>| playback::load_sound(stream, &pcm).unwrap_or(0);
        s.step = load(synth(70, 140.0, 60.0, 2, 0.35));
        s.her_step = load(synth(120, 90.0, 40.0, 2, 0.8));
        s.heart = load(synth(160, 70.0, 45.0, 0, 1.0));
        s.key = load(synth(380, 880.0, 1320.0, 0, 0.5));
        s.caught = load(synth(900, 620.0, 70.0, 1, 0.7));
        s.unlock = load(synth(600, 300.0, 900.0, 0, 0.6));
        s
    }

    fn play(&self, sound: u64, gain: f32) {
        if self.stream != 0 && sound != 0 && gain > 0.01 {
            let _ = playback::play_sound(self.stream, sound, clamp(gain, 0.0, 1.0));
        }
    }
}

// ---- the game ----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Title,
    Playing,
    Caught,
    Escaped,
}

struct Game {
    phase: Phase,
    /// Seconds in the current phase.
    clock: f32,
    x: f32,
    z: f32,
    yaw: f32,
    pitch: f32,
    breath: f32,
    running: bool,
    stride: f32,
    held: [bool; KEYS],
    her_x: f32,
    her_z: f32,
    her_yaw: f32,
    her_stride: f32,
    /// Seconds she will keep hunting without hearing or seeing you again.
    alert: f32,
    wander_to: (i32, i32),
    wander_clock: f32,
    route: [u16; (COLS * ROWS) as usize],
    route_clock: f32,
    heart_clock: f32,
    /// How long the "she heard you" line stays up.
    warned: f32,
    third_person: bool,
    /// How long the last escape took, in seconds.
    last_time: f32,
    /// Fastest escape on any of this person's devices, in tenths of a second.
    best: u32,
    seed: u32,
}

impl Game {
    fn new(house: &House) -> Self {
        let mut game = Game {
            phase: Phase::Title,
            clock: 0.0,
            x: 0.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            breath: STAMINA,
            running: false,
            stride: 0.0,
            held: [false; KEYS],
            her_x: 0.0,
            her_z: 0.0,
            her_yaw: 0.0,
            her_stride: 0.0,
            alert: 0.0,
            wander_to: (0, 0),
            wander_clock: 0.0,
            route: [u16::MAX; (COLS * ROWS) as usize],
            route_clock: 0.0,
            heart_clock: 0.0,
            warned: 0.0,
            third_person: false,
            last_time: 0.0,
            best: 0,
            seed: 1,
        };
        game.reset(house);
        game
    }

    /// Back to waking up: positions, keys and her, keeping the best time and
    /// the chosen view.
    fn reset(&mut self, house: &House) {
        self.x = house.start.0;
        self.z = house.start.1;
        // Face into the room, south, rather than at the wall.
        self.yaw = core::f32::consts::PI;
        self.pitch = 0.0;
        self.breath = STAMINA;
        self.held = [false; KEYS];
        self.her_x = house.her_start.0;
        self.her_z = house.her_start.1;
        self.alert = 0.0;
        self.wander_clock = 0.0;
        self.route_clock = 0.0;
        self.warned = 0.0;
        self.clock = 0.0;
    }

    fn keys_held(&self) -> u32 {
        self.held.iter().filter(|k| **k).count() as u32
    }

    fn forward(&self) -> V3 {
        let cp = self.pitch.cos();
        [self.yaw.sin() * cp, self.pitch.sin(), -self.yaw.cos() * cp]
    }

    /// One step of play: `walk` is (forward, right) from -1 to 1.
    fn step(&mut self, house: &House, sounds: &Sounds, walk: (f32, f32), run: bool, dt: f32) {
        self.clock += dt;
        if self.phase != Phase::Playing {
            return;
        }
        // You.
        let push = (walk.0 * walk.0 + walk.1 * walk.1).sqrt().min(1.0);
        self.running = run && push > 0.1 && self.breath > 0.0;
        if self.running {
            self.breath = (self.breath - dt).max(0.0);
        } else {
            self.breath = (self.breath + dt * 0.6).min(STAMINA);
        }
        let speed = if self.running { RUN } else { WALK };
        let (s, c) = (self.yaw.sin(), self.yaw.cos());
        let (mut fx, mut fz) = (walk.0 * s + walk.1 * c, -walk.0 * c + walk.1 * s);
        let len = (fx * fx + fz * fz).sqrt();
        if len > 1.0 {
            fx /= len;
            fz /= len;
        }
        let (before_x, before_z) = (self.x, self.z);
        slide(&mut self.x, &mut self.z, fx * speed * dt, fz * speed * dt);
        let moved = ((self.x - before_x).powi(2) + (self.z - before_z).powi(2)).sqrt();
        let stride_before = self.stride;
        self.stride += moved;
        let pace = if self.running { 1.3 } else { 1.1 };
        if (self.stride / pace).floor() > (stride_before / pace).floor() {
            sounds.play(sounds.step, if self.running { 0.9 } else { 0.5 });
        }

        // Keys.
        for (i, key) in house.keys.iter().enumerate() {
            if let Some(held) = self.held.get_mut(i) {
                let near = (key.0 - self.x).powi(2) + (key.1 - self.z).powi(2) < 0.9 * 0.9;
                if !*held && near {
                    *held = true;
                    sounds.play(sounds.key, 0.9);
                    if self.keys_held() as usize == KEYS {
                        sounds.play(sounds.unlock, 0.8);
                    }
                }
            }
        }

        // The front door.
        let (ex, ez) = house.exit_front;
        let at_door = (ex - self.x).powi(2) + (ez - self.z).powi(2) < 1.1 * 1.1;
        if at_door && self.keys_held() as usize == KEYS {
            self.phase = Phase::Escaped;
            self.last_time = self.clock;
            self.clock = 0.0;
            sounds.play(sounds.unlock, 1.0);
            return;
        }

        self.step_her(sounds, moved / dt.max(1e-4), dt);
    }

    /// Her turn: listen, look, choose where to go, walk there.
    fn step_her(&mut self, sounds: &Sounds, your_speed: f32, dt: f32) {
        let (dx, dz) = (self.x - self.her_x, self.z - self.her_z);
        let dist = (dx * dx + dz * dz).sqrt();
        // Running is loud, walking carries a little, standing still is
        // silent. She sees you down a clear line within twelve metres.
        let hearing = if self.running {
            13.0
        } else if your_speed > 0.5 {
            5.5
        } else {
            2.0
        };
        let sees = dist < 12.0 && line_of_sight((self.her_x, self.her_z), (self.x, self.z));
        if dist < hearing || sees {
            if self.alert <= 0.0 {
                self.warned = 2.0;
            }
            self.alert = HER_MEMORY;
        } else {
            self.alert -= dt;
        }
        self.warned = (self.warned - dt).max(0.0);

        // Where to: you, or somewhere in the house.
        let hunting = self.alert > 0.0;
        self.route_clock -= dt;
        self.wander_clock -= dt;
        let goal = if hunting {
            (self.x, self.z)
        } else {
            let (hx, hz) = cell_of(self.her_x, self.her_z);
            if self.wander_clock <= 0.0 || (hx, hz) == self.wander_to {
                self.wander_to = self.pick_room();
                self.wander_clock = 14.0;
                self.route_clock = 0.0;
            }
            centre(self.wander_to.0, self.wander_to.1)
        };
        if self.route_clock <= 0.0 {
            self.route = paths_to(cell_of(goal.0, goal.1));
            self.route_clock = 0.3;
        }
        let (tx, tz) = next_step(&self.route, self.her_x, self.her_z, goal);
        let (mx, mz) = (tx - self.her_x, tz - self.her_z);
        let len = (mx * mx + mz * mz).sqrt();
        if len > 0.05 {
            let speed = if hunting {
                HER_HUNT + HER_PER_KEY * self.keys_held() as f32
            } else {
                HER_WANDER
            };
            let stepped = (speed * dt).min(len);
            let before = (self.her_x, self.her_z);
            slide(
                &mut self.her_x,
                &mut self.her_z,
                mx / len * stepped,
                mz / len * stepped,
            );
            // She turns toward where she walks, easing round rather than
            // snapping.
            let want = (-mx).atan2(-mz);
            let mut turn = want - self.her_yaw;
            while turn > core::f32::consts::PI {
                turn -= core::f32::consts::TAU;
            }
            while turn < -core::f32::consts::PI {
                turn += core::f32::consts::TAU;
            }
            self.her_yaw += turn * clamp(dt * 6.0, 0.0, 1.0);
            let moved = ((self.her_x - before.0).powi(2) + (self.her_z - before.1).powi(2)).sqrt();
            let before_stride = self.her_stride;
            self.her_stride += moved;
            if (self.her_stride / 0.9).floor() > (before_stride / 0.9).floor() {
                sounds.play(sounds.her_step, 1.0 - dist / 16.0);
            }
        }

        // A heartbeat when she is close and knows it, faster the closer.
        self.heart_clock -= dt;
        if hunting && dist < 9.0 && self.heart_clock <= 0.0 {
            sounds.play(sounds.heart, 1.0 - dist / 10.0);
            self.heart_clock = 0.35 + dist * 0.08;
        }

        if dist < CATCH {
            self.phase = Phase::Caught;
            self.clock = 0.0;
            sounds.play(sounds.caught, 1.0);
        }
    }

    /// A random open cell for her to wander to.
    fn pick_room(&mut self) -> (i32, i32) {
        for _ in 0..64 {
            self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let cx = (hash(self.seed as i32, 1, 12) * COLS as f32) as i32;
            let cz = (hash(self.seed as i32, 2, 13) * ROWS as f32) as i32;
            if !blocks(cell(cx, cz)) {
                return (cx, cz);
            }
        }
        cell_of(self.her_x, self.her_z)
    }
}

/// Seconds as m:ss.
fn push_time(out: &mut String, seconds: f32) {
    let total = seconds.max(0.0) as u32;
    push_u32(out, total / 60);
    out.push(':');
    if total % 60 < 10 {
        out.push('0');
    }
    push_u32(out, total % 60);
}

fn push_u32(out: &mut String, mut v: u32) {
    let mut digits = [0_u8; 10];
    let mut len = 0;
    loop {
        if let Some(d) = digits.get_mut(len) {
            *d = b'0' + (v % 10) as u8;
        }
        len += 1;
        v /= 10;
        if v == 0 || len >= digits.len() {
            break;
        }
    }
    for i in (0..len).rev() {
        if let Some(d) = digits.get(i) {
            out.push(*d as char);
        }
    }
}

/// The fastest escape kept, in tenths of a second; 0 when none is.
fn load_best() -> u32 {
    let Ok(Some(bytes)) = krate::store::get(BEST_KEY) else {
        return 0;
    };
    let mut n = 0_u32;
    for b in bytes.iter() {
        if !b.is_ascii_digit() {
            return 0;
        }
        n = n.saturating_mul(10).saturating_add((b - b'0') as u32);
    }
    n
}

/// Keep this escape if it is the fastest. Reads the store first, so a faster
/// one from another device is never overwritten.
fn bank_best(game: &mut Game, tenths: u32) {
    let stored = load_best();
    if stored != 0 && (game.best == 0 || stored < game.best) {
        game.best = stored;
    }
    if game.best == 0 || tenths < game.best {
        game.best = tenths;
        let mut text = String::new();
        push_u32(&mut text, tenths);
        let _ = krate::store::set(BEST_KEY, text.as_bytes());
    }
}

// ---- input -------------------------------------------------------------------

/// What the hands asked for this frame.
struct Hands {
    walk: (f32, f32),
    turn: (f32, f32),
    run: bool,
    /// A click, a tap, Space or Enter: start, or try again.
    go: bool,
    toggle_view: bool,
}

/// Fingers on a touch screen, followed by id: one walks, one looks.
#[derive(Default)]
struct Thumbs {
    walker: Option<(u64, f32, f32)>,
    looker: Option<(u64, f32, f32)>,
    seen: bool,
    /// Where a held mouse button was last frame, for dragging the view
    /// where the pointer is not captured.
    dragged_from: Option<(f32, f32)>,
}

fn read_hands(
    win: u64,
    thumbs: &mut Thumbs,
    width: f32,
    pressed: &[String],
    clicked: bool,
    dt: f32,
) -> Hands {
    let held = |k: &str| events::key_held(k);
    let mut walk = (0.0_f32, 0.0_f32);
    if held("w") || held("W") || held("ArrowUp") {
        walk.0 += 1.0;
    }
    if held("s") || held("S") || held("ArrowDown") {
        walk.0 -= 1.0;
    }
    if held("d") || held("D") {
        walk.1 += 1.0;
    }
    if held("a") || held("A") {
        walk.1 -= 1.0;
    }
    let mut turn = (0.0_f32, 0.0_f32);
    if held("ArrowLeft") {
        turn.0 -= KEY_TURN * dt;
    }
    if held("ArrowRight") {
        turn.0 += KEY_TURN * dt;
    }
    let mut run = held("Shift");

    // A gamepad: left stick walks, right stick looks, the left trigger or
    // the south button runs.
    let stick = |axis: &str| {
        let v = events::gamepad_axis(axis);
        if v.abs() > STICK_DEADZONE {
            v
        } else {
            0.0
        }
    };
    walk.0 += stick("left-y");
    walk.1 += stick("left-x");
    turn.0 += stick("right-x") * KEY_TURN * dt;
    turn.1 += stick("right-y") * KEY_TURN * dt;
    run |= events::gamepad_held("south") || events::gamepad_axis("l2") > 0.5;

    // The mouse: captured, every movement turns the view; not captured, a
    // held button drags it, measured from where the pointer is, which every
    // host reports. Up is negative on screen and positive in pitch.
    let fingers = touch::touches(win);
    if !fingers.is_empty() {
        thumbs.seen = true;
    }
    let (mx, my) = pointer::take_motion(win);
    let held = pointer::button_held(pointer::PointerButton::Primary);
    if !thumbs.seen && pointer::captured(win) {
        turn.0 += mx * MOUSE_TURN;
        turn.1 -= my * MOUSE_TURN;
        thumbs.dragged_from = None;
    } else if !thumbs.seen && held {
        let at = pointer::position(win);
        if let (Some((x, y)), Some((fx, fy))) = (at, thumbs.dragged_from) {
            turn.0 += (x - fx) * MOUSE_TURN;
            turn.1 -= (y - fy) * MOUSE_TURN;
        }
        thumbs.dragged_from = at;
    } else {
        thumbs.dragged_from = None;
    }

    // Thumbs: the first finger down on the left half walks, measured from
    // where it landed; one on the right half looks, by how far it moved.
    let alive = |id: u64| fingers.iter().any(|f| f.id == id);
    if thumbs.walker.is_some_and(|(id, _, _)| !alive(id)) {
        thumbs.walker = None;
    }
    if thumbs.looker.is_some_and(|(id, _, _)| !alive(id)) {
        thumbs.looker = None;
    }
    for f in fingers.iter() {
        let taken = thumbs.walker.is_some_and(|(id, _, _)| id == f.id)
            || thumbs.looker.is_some_and(|(id, _, _)| id == f.id);
        if taken {
            continue;
        }
        if f.x < width * 0.5 && thumbs.walker.is_none() {
            thumbs.walker = Some((f.id, f.x, f.y));
        } else if thumbs.looker.is_none() {
            thumbs.looker = Some((f.id, f.x, f.y));
        }
    }
    if let Some((id, ax, ay)) = thumbs.walker {
        if let Some(f) = fingers.iter().find(|f| f.id == id) {
            let (sx, sy) = ((f.x - ax) / THUMB_TRAVEL, (ay - f.y) / THUMB_TRAVEL);
            walk.0 += clamp(sy, -1.0, 1.0);
            walk.1 += clamp(sx, -1.0, 1.0);
            // Pushed to the edge and beyond is a run.
            run |= (sx * sx + sy * sy).sqrt() > 1.3;
        }
    }
    if let Some((id, lx, ly)) = thumbs.looker {
        if let Some(f) = fingers.iter().find(|f| f.id == id) {
            turn.0 += (f.x - lx) * TOUCH_TURN;
            turn.1 -= (f.y - ly) * TOUCH_TURN;
            thumbs.looker = Some((id, f.x, f.y));
        }
    }

    let is = |k: &str| pressed.iter().any(|p| p == k);
    Hands {
        walk: (clamp(walk.0, -1.0, 1.0), clamp(walk.1, -1.0, 1.0)),
        turn,
        run,
        go: clicked || is("Space") || is("Enter") || events::gamepad_held("start"),
        toggle_view: is("v") || is("V"),
    }
}

/// The autopilot the quick run plays with: the nearest key it does not hold,
/// then the front door, along the grid's paths, looking where it walks.
fn autopilot(game: &mut Game, house: &House) -> (f32, f32) {
    let mut goal = house.exit_front;
    let mut best = f32::MAX;
    for (i, key) in house.keys.iter().enumerate() {
        if !game.held.get(i).copied().unwrap_or(true) {
            let d = (key.0 - game.x).powi(2) + (key.1 - game.z).powi(2);
            if d < best {
                best = d;
                goal = *key;
            }
        }
    }
    let route = paths_to(cell_of(goal.0, goal.1));
    let (tx, tz) = next_step(&route, game.x, game.z, goal);
    let (dx, dz) = (tx - game.x, tz - game.z);
    if dx * dx + dz * dz > 0.0001 {
        game.yaw = dx.atan2(-dz);
    }
    (1.0, 0.0)
}

// ---- the interface over the scene --------------------------------------------

/// The words over the 3D view, in an Overlay: keys top-left, the clock
/// top-right, the big message in the middle, the prompt at the bottom. Each
/// label is sent only when it changes.
struct Hud {
    shown: [String; 7],
    compact: bool,
}

const SLOT_KEYS: usize = 0;
const SLOT_CLOCK: usize = 1;
const SLOT_CENTRE: usize = 2;
const CENTRE_LINES: usize = 4;
const SLOT_FOOT: usize = 6;

fn white(a: u8) -> types::Color {
    types::Color {
        r: 236,
        g: 232,
        b: 222,
        a,
    }
}

fn ink(size: f32, bold: bool, warm: bool) -> types::TextStyle {
    types::TextStyle {
        color: Some(if warm {
            types::Color {
                r: 214,
                g: 64,
                b: 52,
                a: 255,
            }
        } else {
            white(255)
        }),
        // An outline, because the words sit on whatever the camera sees.
        outline: Some(types::Color {
            r: 0,
            g: 0,
            b: 0,
            a: 230,
        }),
        outline_width: 2.0,
        size: Some(size),
        bold,
    }
}

fn node(
    id: u64,
    parent: Option<u64>,
    kind: types::WidgetKind,
    place: Option<types::Placement>,
) -> types::WidgetNode {
    types::WidgetNode {
        id,
        parent,
        kind,
        label: None,
        role: None,
        style: types::Style {
            width: None,
            height: None,
            grow: if place.is_some() { 0.0 } else { 1.0 },
            padding: if place.is_some() { 22.0 } else { 0.0 },
            text: None,
            place,
            box_: None,
        },
        checked: None,
        value: None,
        selected: None,
        text_cursor: None,
    }
}

impl Hud {
    fn new(win: u64, compact: bool) -> Self {
        use types::Placement as P;
        for (id, place) in [
            (10, P::TopLeft),
            (11, P::TopRight),
            (12, P::Centre),
            (13, P::BottomCentre),
        ] {
            let _ = tree::upsert_node(
                win,
                &node(id, Some(ROOT_ID), types::WidgetKind::Stack, Some(place)),
            );
        }
        let mut hud = Hud {
            shown: Default::default(),
            compact,
        };
        for slot in 0..7 {
            // Every slot exists from the start, so a change is one upsert.
            hud.write(win, slot, " ");
        }
        hud
    }

    fn write(&mut self, win: u64, slot: usize, text: &str) {
        let k = if self.compact { 0.7 } else { 1.0 };
        let Some(shown) = self.shown.get_mut(slot) else {
            return;
        };
        if shown.as_str() == text {
            return;
        }
        let (parent, style, place) = match slot {
            SLOT_KEYS => (10, ink(24.0 * k, true, false), None),
            SLOT_CLOCK => (11, ink(24.0 * k, true, false), None),
            SLOT_FOOT => (
                13,
                ink(19.0 * k, false, false),
                Some(types::Placement::TopCentre),
            ),
            SLOT_CENTRE => (
                12,
                ink(76.0 * k, true, true),
                Some(types::Placement::TopCentre),
            ),
            _ => (
                12,
                ink(22.0 * k, false, false),
                Some(types::Placement::TopCentre),
            ),
        };
        let mut label = String::new();
        label.push_str(text);
        let mut n = node(
            100 + slot as u64,
            Some(parent),
            types::WidgetKind::Text,
            place,
        );
        n.style.grow = 0.0;
        n.style.padding = 0.0;
        n.style.text = Some(style);
        // An empty line takes no room, so the middle block stays centred on
        // what it actually says.
        if text.trim().is_empty() {
            n.style.height = Some(0.0);
        }
        n.label = Some(label);
        n.role = Some(String::from("text"));
        if tree::upsert_node(win, &n).is_ok() {
            shown.clear();
            shown.push_str(text);
        }
    }

    fn centre(&mut self, win: u64, lines: [&str; CENTRE_LINES]) {
        for (i, line) in lines.iter().enumerate() {
            self.write(win, SLOT_CENTRE + i, line);
        }
    }
}

fn show_hud(hud: &mut Hud, win: u64, game: &Game, touch_screen: bool, captured: bool) {
    let mut keys = String::from("KEYS ");
    push_u32(&mut keys, game.keys_held());
    keys.push('/');
    push_u32(&mut keys, KEYS as u32);
    if game.running || game.breath < STAMINA - 0.05 {
        keys.push_str("   BREATH ");
        let bars = (game.breath / STAMINA * 5.0 + 0.5) as u32;
        for i in 0..5 {
            keys.push(if i < bars { '|' } else { '.' });
        }
    }
    let mut time = String::new();
    push_time(
        &mut time,
        if game.phase == Phase::Playing {
            game.clock
        } else {
            0.0
        },
    );
    if game.best > 0 {
        time.push_str("   BEST ");
        push_time(&mut time, game.best as f32 / 10.0);
    }
    let playing = game.phase == Phase::Playing;
    hud.write(win, SLOT_KEYS, if playing { keys.as_str() } else { " " });
    hud.write(
        win,
        SLOT_CLOCK,
        if playing || game.best > 0 {
            time.as_str()
        } else {
            " "
        },
    );

    let start = if touch_screen {
        "Tap to start"
    } else {
        "Click or press Space to start"
    };
    let again = if touch_screen {
        "Tap to try again"
    } else {
        "Click or press Space to try again"
    };
    match game.phase {
        Phase::Title => {
            hud.centre(
                win,
                [
                    "HOLLOW",
                    "Three keys open the front door.",
                    "She walks slowly. She hears you run.",
                    " ",
                ],
            );
            hud.write(win, SLOT_FOOT, start);
        }
        Phase::Playing => {
            let warn = if game.warned > 0.0 {
                "She heard you"
            } else {
                " "
            };
            let door = if game.keys_held() as usize == KEYS {
                "The front door is open. Get out."
            } else {
                " "
            };
            hud.centre(win, [" ", warn, door, " "]);
            let help = if touch_screen {
                "Left thumb walks, right thumb looks. Push far to run."
            } else if captured {
                "WASD walk   Shift run   V view   Esc frees the mouse"
            } else {
                "Click to look with the mouse (or drag)   WASD walk   Shift run"
            };
            hud.write(win, SLOT_FOOT, if game.clock < 12.0 { help } else { " " });
        }
        Phase::Caught => {
            hud.centre(win, ["SHE GOT YOU", "The night starts again.", " ", " "]);
            hud.write(win, SLOT_FOOT, if game.clock > 1.5 { again } else { " " });
        }
        Phase::Escaped => {
            let mut line = String::from("Out in ");
            push_time(&mut line, game.last_time);
            hud.centre(
                win,
                [
                    "YOU GOT OUT",
                    line.as_str(),
                    "The cold air never felt so good.",
                    " ",
                ],
            );
            hud.write(win, SLOT_FOOT, if game.clock > 1.5 { again } else { " " });
        }
    }
}

// ---- drawing -----------------------------------------------------------------

fn colour(r: f32, g: f32, b: f32) -> gfx::Color {
    gfx::Color { r, g, b, a: 1.0 }
}

struct Look {
    walls: u64,
    floor: u64,
    ceiling: u64,
    wood: u64,
    cloth: u64,
    door: u64,
}

fn upload(scene: u64, image: Image) -> u64 {
    scene3d::upload_texture(scene, image.w, image.h, &image.rgba).unwrap_or(0)
}

struct Art {
    house: House,
    her: Figure,
    body: Body,
    key: Vec<f32>,
    look: Look,
}

fn draw(scene: u64, art: &Art, game: &Game, time: f32) -> Result<(), gfx::GfxError> {
    let fwd = game.forward();
    let bob = (game.stride * 5.5).sin() * 0.035;
    let head = [game.x, EYE + bob, game.z];
    let (eye, aim) = if game.third_person {
        // Over the shoulder: back along the view, pulled in wherever a wall
        // would come between the camera and you.
        let back = scale(fwd, -1.0);
        let pivot = [game.x, 1.45, game.z];
        let mut reach = 2.6_f32;
        while reach > 0.4 {
            let p = add(pivot, scale(back, reach));
            if !solid(p[0], p[2]) && p[1] < WALL_H - 0.1 && p[1] > 0.1 {
                break;
            }
            reach -= 0.2;
        }
        let eye = add(add(pivot, scale(back, reach)), [0.0, 0.35, 0.0]);
        (eye, add(pivot, scale(fwd, 2.0)))
    } else {
        (head, add(head, fwd))
    };
    if game.phase == Phase::Title {
        // A slow look round the room you wake in, behind the title.
        let sway = time * 0.25;
        let look = add(head, [sway.sin(), -0.1, sway.cos()]);
        scene3d::camera(scene, &head, &look, 70.0)?;
    } else {
        scene3d::camera(scene, &eye, &aim, 70.0)?;
    }
    // The light points where you look: a torch, so what is in front of you
    // is lit and the rest of the house is not.
    let torch = norm(add(fwd, [0.0, -0.3, 0.0]));
    scene3d::light(scene, &torch)?;
    scene3d::clear(scene, colour(0.01, 0.01, 0.015))?;

    let h = &art.house;
    let l = &art.look;
    let plain = colour(1.0, 1.0, 1.0);
    scene3d::textured(scene, &h.floor.v, &h.floor.uv, l.floor, plain)?;
    scene3d::textured(
        scene,
        &h.ceiling.v,
        &h.ceiling.uv,
        l.ceiling,
        colour(0.8, 0.8, 0.8),
    )?;
    scene3d::textured(scene, &h.walls.v, &h.walls.uv, l.walls, plain)?;
    scene3d::textured(scene, &h.wood.v, &h.wood.uv, l.wood, plain)?;
    scene3d::textured(scene, &h.cloth.v, &h.cloth.uv, l.cloth, plain)?;
    let open = game.keys_held() as usize == KEYS;
    let door_tint = if open {
        colour(1.0, 0.95, 0.8)
    } else {
        colour(0.75, 0.6, 0.55)
    };
    scene3d::textured(scene, &h.door.v, &h.door.uv, l.door, door_tint)?;

    // The keys still lying where they were left: turning, bobbing, and
    // brighter than anything near them so the eye finds them in the dark.
    for (i, key) in h.keys.iter().enumerate() {
        if game.held.get(i).copied().unwrap_or(true) {
            continue;
        }
        let y = 0.95 + (time * 2.0 + i as f32).sin() * 0.05;
        scene3d::place(
            scene,
            &art.key,
            &[key.0, y, key.1],
            &[0.0, time * 90.0, 0.0],
            1.6,
            colour(2.4, 1.9, 0.6),
        )?;
    }

    // Her: a slight sway as she walks, eyes that catch the light.
    let sway = (game.her_stride * 3.5).sin() * 3.0;
    let at = [
        game.her_x,
        (game.her_stride * 7.0).sin().abs() * 0.03,
        game.her_z,
    ];
    let turn = [0.0, game.her_yaw.to_degrees(), sway];
    let f = &art.her;
    scene3d::place(scene, &f.dress, &at, &turn, 1.0, colour(0.26, 0.27, 0.32))?;
    scene3d::place(scene, &f.skin, &at, &turn, 1.0, colour(0.78, 0.72, 0.66))?;
    scene3d::place(scene, &f.hair, &at, &turn, 1.0, colour(0.85, 0.85, 0.82))?;
    let glow = if game.alert > 0.0 { 3.0 } else { 1.2 };
    scene3d::place(scene, &f.eyes, &at, &turn, 1.0, colour(glow, 0.1, 0.08))?;

    if game.third_person && game.phase != Phase::Title {
        let you = [game.x, 0.0, game.z];
        let facing = [0.0, (-fwd[0]).atan2(-fwd[2]).to_degrees(), 0.0];
        let b = &art.body;
        scene3d::place(scene, &b.legs, &you, &facing, 1.0, colour(0.2, 0.24, 0.4))?;
        scene3d::place(scene, &b.shirt, &you, &facing, 1.0, colour(0.62, 0.2, 0.18))?;
        scene3d::place(scene, &b.skin, &you, &facing, 1.0, colour(0.9, 0.75, 0.6))?;
    }
    scene3d::present(scene)
}

// ---- run ---------------------------------------------------------------------

fn out(text: &str) {
    let handle = stdio::stdout();
    let _ = handle.write(text.as_bytes());
    let _ = handle.write(b"\n");
}

fn out_number(label: &str, value: u32) {
    let mut line = String::from(label);
    push_u32(&mut line, value);
    out(&line);
}

struct Component;

impl krate::Guest for Component {
    fn run() -> i32 {
        let quick = args::raw().split_whitespace().any(|w| w == "quick");
        let Ok(win) = window::create(
            "Hollow",
            types::WindowSize {
                width: 1280,
                height: 720,
            },
        ) else {
            out("window:no");
            return 1;
        };
        // An Overlay, so the words sit over the scene instead of beside it.
        if tree::set_root(win, &node(ROOT_ID, None, types::WidgetKind::Overlay, None)).is_err() {
            out("tree:no");
            return 1;
        }
        let _ = tree::upsert_node(
            win,
            &node(SCENE_ID, Some(ROOT_ID), types::WidgetKind::Canvas, None),
        );
        let Ok(scene) = scene3d::bind(win, SCENE_ID) else {
            out("bind:no");
            return 1;
        };
        // Near-black fog close in, a low floor of light, a faint cold fill
        // from above. Refused where there is no GPU; the house is still dark,
        // only without the air.
        let fog = scene3d::set_lighting(
            scene,
            &scene3d::Lighting {
                ambient: 0.14,
                specular: 0.0,
                shininess: 8.0,
                fog_density: 0.16,
                fog_color: colour(0.012, 0.012, 0.018),
                fill_direction: alloc::vec![0.2, -1.0, 0.1],
                fill_color: colour(0.05, 0.06, 0.09),
                shadow_radius: 0.0,
                shadow_softness: 0.0,
                exposure: 1.0,
            },
        )
        .is_ok();

        let art = Art {
            house: build_house(),
            her: build_her(),
            body: build_body(),
            key: build_key(),
            look: Look {
                walls: upload(scene, wallpaper()),
                floor: upload(scene, floorboards()),
                ceiling: upload(scene, plaster()),
                wood: upload(scene, wood()),
                cloth: upload(scene, cloth()),
                door: upload(scene, front_door()),
            },
        };
        let sounds = if quick {
            Sounds {
                stream: 0,
                step: 0,
                her_step: 0,
                heart: 0,
                key: 0,
                caught: 0,
                unlock: 0,
            }
        } else {
            Sounds::load()
        };
        let mut game = Game::new(&art.house);
        if !quick {
            game.best = load_best();
        }
        let facts = screen::facts(win);
        let mut touch_screen = facts.input == screen::InputKind::Touch;
        let mut width = facts.width.max(1.0);
        let mut hud = Hud::new(win, facts.width_class == screen::SizeClass::Compact);
        let mut thumbs = Thumbs::default();

        let started = clock::monotonic_nanos();
        let mut last = started;
        let mut frames = 0_u32;
        let mut hunted = false;
        let mut caught = 0_u32;
        let mut her_walked = 0.0_f32;
        if quick {
            game.phase = Phase::Playing;
        }

        loop {
            let mut closed = false;
            let mut clicked = false;
            let mut pressed: Vec<String> = Vec::new();
            while let Some(event) = events::poll() {
                match event {
                    types::Event::CloseRequested(_) => closed = true,
                    types::Event::Resized(size) => {
                        width = size.width.max(1) as f32;
                        let facts = screen::facts(win);
                        hud.compact = facts.width_class == screen::SizeClass::Compact;
                        touch_screen = facts.input == screen::InputKind::Touch;
                        hud.shown = Default::default();
                    }
                    types::Event::Pointer(p) if p.pressed => clicked = true,
                    types::Event::Key(k) if k.pressed => pressed.push(k.key),
                    _ => {}
                }
            }
            if closed {
                break;
            }
            let now = clock::monotonic_nanos();
            let dt = clamp((now.saturating_sub(last)) as f32 / 1e9, 0.0, 0.05);
            last = now;
            let time = (now.saturating_sub(started)) as f32 / 1e9;

            if quick {
                // The autopilot, at a fixed step so the run is the same on
                // every machine.
                for _ in 0..QUICK_STEPS {
                    let walk = autopilot(&mut game, &art.house);
                    let (hx, hz) = (game.her_x, game.her_z);
                    game.step(&art.house, &sounds, walk, true, 1.0 / 60.0);
                    her_walked += ((game.her_x - hx).powi(2) + (game.her_z - hz).powi(2)).sqrt();
                    hunted |= game.alert > 0.0;
                    if game.phase == Phase::Caught {
                        caught += 1;
                        let held = game.held;
                        game.reset(&art.house);
                        // Keep what the autopilot found, so a catch costs it
                        // the walk back and not the whole run.
                        game.held = held;
                        game.phase = Phase::Playing;
                    }
                }
            } else {
                let hands = read_hands(win, &mut thumbs, width, &pressed, clicked, dt);
                if thumbs.seen {
                    touch_screen = true;
                }
                // The first click on a computer takes the mouse, so moving it
                // turns the view. Escape (the host's) gives it back.
                if clicked && !touch_screen && !pointer::captured(win) {
                    let _ = pointer::capture(win);
                }
                if hands.toggle_view {
                    game.third_person = !game.third_person;
                }
                match game.phase {
                    Phase::Title => {
                        if hands.go {
                            game.reset(&art.house);
                            game.phase = Phase::Playing;
                        }
                    }
                    Phase::Playing => {
                        game.yaw += hands.turn.0;
                        game.pitch = clamp(game.pitch + hands.turn.1, -PITCH_LIMIT, PITCH_LIMIT);
                        game.step(&art.house, &sounds, hands.walk, hands.run, dt);
                        if game.phase == Phase::Escaped {
                            let tenths = (game.last_time * 10.0) as u32;
                            bank_best(&mut game, tenths);
                        }
                    }
                    Phase::Caught | Phase::Escaped => {
                        game.clock += dt;
                        if hands.go && game.clock > 1.5 {
                            game.reset(&art.house);
                            game.phase = Phase::Playing;
                        }
                    }
                }
            }

            show_hud(&mut hud, win, &game, touch_screen, pointer::captured(win));
            if draw(scene, &art, &game, time).is_err() {
                out("draw:no");
                return 1;
            }
            frames += 1;
            if quick && (frames >= QUICK_FRAMES || game.phase == Phase::Escaped) {
                break;
            }
        }

        if quick {
            out_number("frames:", frames);
            let nanos = clock::monotonic_nanos().saturating_sub(started).max(1);
            out_number("fps:", (frames as u64 * 1_000_000_000 / nanos) as u32);
            out_number("keys:", game.keys_held());
            out_number("caught:", caught);
            out(if game.phase == Phase::Escaped {
                "escaped:yes"
            } else {
                "escaped:no"
            });
            out(if fog { "fog:yes" } else { "fog:no" });
            // The claim the check pins: you walked the house and picked keys
            // up, and she moved and hunted you, through the same code a
            // person plays.
            let playable = game.keys_held() > 0 && her_walked > 2.0 && hunted;
            out(if playable {
                "playable:yes"
            } else {
                "playable:no"
            });
        }
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
