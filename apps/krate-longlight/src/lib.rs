// Long Light: glide a hang glider through rings of light over islands at
// the end of the day. Every pixel comes from this app's own shaders through
// krate:gpu: a physically based sky, ray-marched clouds, two cascades of
// sun shadows, PBR islands and trees, a sea that reflects the sky, bloom.
// Every sound is made from numbers at start (sound.rs).
//
//   krate run longlight.krate                    play
//   krate run longlight.krate -- auto            it flies itself (a demo)
//   krate run longlight.krate -- seconds=30      stop after thirty seconds
//   krate run longlight.krate -- sun=12          the sun 12 degrees up
//   krate run longlight.krate -- nohud           no words on screen (filming)
//   krate run longlight.krate -- quick           the check run: builds every
//                                                pipeline, draws offscreen,
//                                                flies every control, exits
//
// Controls: drag (mouse or finger) like a stick, or the arrow keys / WASD:
// left and right bank, up climbs, down dives. A gamepad's left stick does
// the same. Esc or P pauses (the II button on a phone), H shows the
// controls, C or the wheel moves the camera, M turns the sound off, I
// inverts the pitch, U hides the words, Q and E move the sun, R starts
// again, F shows the frame rate. After a crash any key or a tap flies again.
#![no_std]
extern crate alloc;

mod font;
mod math;
mod render;
mod sound;
mod world;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use krate::prelude::*;
use krate::{
    io::{args, stdio, streams::OutputStream},
    store as kv,
    time::clock,
    ui::{events, pointer, touch, tree, types, window},
    Guest,
};
use math::*;
use render::{Renderer, View};
use sound::Sound;
use world::*;

struct Component;

fn line(out: &OutputStream, s: &str) {
    let _ = out.write(format!("{s}\n").as_bytes());
}

const SEED: u32 = 20261205;
const CANVAS: u64 = 2;
/// The camera's distance presets, C cycles them: behind, close, far.
const CAM_PRESETS: [f32; 3] = [1.0, 0.62, 1.75];
const CAM_NAMES: [&str; 3] = ["BEHIND", "CLOSE", "FAR"];
/// The vertical field of view render.rs projects with.
const FOV_Y: f32 = 1.05;

struct Options {
    quick: bool,
    auto: bool,
    seconds: Option<f32>,
    sun_deg: f32,
    scale: f32,
    max_pixels: f32,
    clouds: bool,
    shadows: bool,
    hud: bool,
    /// Fly this many seconds by autopilot before the first frame (for
    /// pictures of later moments).
    skip: f32,
    grid: usize,
}

fn options() -> Options {
    let words = args::raw();
    let mut o = Options {
        quick: false,
        auto: false,
        seconds: None,
        sun_deg: 6.0,
        scale: 1.0,
        max_pixels: 2_100_000.0,
        clouds: true,
        shadows: true,
        hud: true,
        skip: 0.0,
        grid: 512,
    };
    for w in words.split('\n') {
        match w {
            "quick" => o.quick = true,
            "auto" => o.auto = true,
            "noclouds" => o.clouds = false,
            "noshadows" => o.shadows = false,
            "nohud" => o.hud = false,
            _ => {}
        }
        if let Some(v) = w.strip_prefix("seconds=").and_then(|s| s.parse().ok()) {
            o.seconds = Some(v);
        }
        if let Some(v) = w.strip_prefix("sun=").and_then(|s| s.parse().ok()) {
            o.sun_deg = v;
        }
        if let Some(v) = w.strip_prefix("scale=").and_then(|s| s.parse().ok()) {
            o.scale = clamp(v, 0.25, 2.0);
        }
        if let Some(v) = w.strip_prefix("skip=").and_then(|s| s.parse().ok()) {
            o.skip = v;
        }
        if let Some(v) = w
            .strip_prefix("grid=")
            .and_then(|s: &str| s.parse::<usize>().ok())
        {
            o.grid = v.clamp(64, 1024);
        }
        if let Some(v) = w
            .strip_prefix("pixels=")
            .and_then(|s: &str| s.parse::<f32>().ok())
        {
            o.max_pixels = v.max(100_000.0);
        }
    }
    o
}

fn sun_dir(deg: f32) -> V3 {
    let el = deg.to_radians();
    // Low on the right of the start: the islands lit from the side, with
    // shadows reaching across them, and the sun's path on the sea.
    let az: f32 = 0.95;
    v3(az.sin() * el.cos(), el.sin(), -az.cos() * el.cos()).norm()
}

/// Brighter pictures when the sun is lower, as an eye adapts.
fn exposure(sun_deg: f32) -> f32 {
    let s = sun_deg.to_radians().sin().max(0.0);
    0.15 / (0.06 + s.powf(0.9) * 1.4)
}

// ---- what is remembered between runs ------------------------------------------------

/// Settings and the best score, in the app's own store when the person
/// allowed it. Without it everything works and nothing is remembered.
#[derive(Clone, Copy, PartialEq)]
struct Settings {
    invert: bool,
    muted: bool,
    cam: u8,
    show_fps: bool,
}

const SETTINGS_KEY: &str = "settings";
const BEST_KEY: &str = "best";

fn load() -> (Settings, u32) {
    let mut s = Settings {
        invert: false,
        muted: false,
        cam: 0,
        show_fps: false,
    };
    if let Ok(Some(b)) = kv::get(SETTINGS_KEY) {
        if b.len() >= 4 {
            s = Settings {
                invert: b[0] == 1,
                muted: b[1] == 1,
                cam: b[2].min(2),
                show_fps: b[3] == 1,
            };
        }
    }
    let best = match kv::get(BEST_KEY) {
        Ok(Some(b)) if b.len() == 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        _ => 0,
    };
    (s, best)
}

fn save_settings(s: &Settings) -> bool {
    kv::set(
        SETTINGS_KEY,
        &[s.invert as u8, s.muted as u8, s.cam, s.show_fps as u8],
    )
    .is_ok()
}

fn save_best(best: u32) -> bool {
    kv::set(BEST_KEY, &best.to_le_bytes()).is_ok()
}

// ---- the camera ------------------------------------------------------------------

struct Camera {
    eye: V3,
    look: V3,
    roll: f32,
    /// How far behind, as a multiple of the usual distance; eases to `want`.
    zoom: f32,
    want: f32,
}

impl Camera {
    fn follow(&mut self, g: &Glider, dt: f32, snap: bool) {
        self.zoom += (self.want - self.zoom) * if snap { 1.0 } else { (dt * 4.0).min(1.0) };
        let z = self.zoom;
        let fwd = forward(g.yaw, g.pitch);
        let flat = v3(fwd.x, 0.0, fwd.z).norm();
        let want = g
            .pos
            .sub(flat.scale(11.0 * z))
            .add(v3(0.0, 4.6 * z.powf(0.8), 0.0))
            .sub(fwd.scale(1.5 * z));
        let look = g.pos.add(fwd.scale(14.0));
        let k = if snap { 1.0 } else { (dt * 5.0).min(1.0) };
        self.eye = self.eye.lerp(want, k);
        self.look = self
            .look
            .lerp(look, if snap { 1.0 } else { (dt * 8.0).min(1.0) });
        self.roll += (g.roll * 0.35 - self.roll) * if snap { 1.0 } else { (dt * 4.0).min(1.0) };
    }

    fn up(&self) -> V3 {
        let f = self.look.sub(self.eye).norm();
        let r = f.cross(v3(0.0, 1.0, 0.0)).norm();
        let u = r.cross(f);
        u.scale(self.roll.cos()).add(r.scale(self.roll.sin()))
    }

    /// Where a point lands on a screen of `size` pixels: Some((x, y, in
    /// front)) with x, y in pixels from the top left (behind the camera the
    /// position is mirrored to say which way to turn).
    fn project(&self, p: V3, size: (f32, f32)) -> (f32, f32, bool) {
        let f = self.look.sub(self.eye).norm();
        let up = self.up();
        let right = f.cross(up).norm();
        let d = p.sub(self.eye);
        let (x, y, z) = (d.dot(right), d.dot(up), d.dot(f));
        let fy = 1.0 / (FOV_Y * 0.5).tan();
        let aspect = size.0 / size.1.max(1.0);
        let depth = z.abs().max(0.001);
        let nx = x / depth * fy / aspect;
        let ny = y / depth * fy;
        (
            (nx * 0.5 + 0.5) * size.0,
            (0.5 - ny * 0.5) * size.1,
            z > 0.0,
        )
    }
}

fn glider_model(g: &Glider) -> Mat {
    let fwd = forward(g.yaw, g.pitch);
    let r0 = fwd.cross(v3(0.0, 1.0, 0.0)).norm();
    let u0 = r0.cross(fwd);
    let (s, c) = g.roll.sin_cos();
    let right = r0.scale(c).sub(u0.scale(s));
    let up = u0.scale(c).add(r0.scale(s));
    basis(right, up, fwd.scale(-1.0), g.pos, 1.0)
}

// ---- input ----------------------------------------------------------------------

struct Press {
    from: (f32, f32),
    held: f32,
    moved: f32,
}

struct Input {
    drag_from: Option<(f32, f32)>,
    /// Where the last press landed, from its event: a quick press and drag
    /// can both happen between two frames, and the first position a frame
    /// sees is then already the end of the drag.
    pressed_at: Option<(f32, f32)>,
    manual: bool,
    idle: f32,
    /// The keys, eased: a tap nudges, a held key leans in, so the keyboard
    /// flies like a stick instead of slamming from level to full bank.
    key_roll: f32,
    key_pitch: f32,
    press: Option<Press>,
    /// A finger has touched the window: say "tap", not "press a key".
    saw_touch: bool,
    /// Gamepad buttons held last frame, to see presses.
    pad: [bool; 6],
}

const PAD_BUTTONS: [&str; 6] = [
    "south",
    "north",
    "start",
    "select",
    "dpad-left",
    "dpad-right",
];

/// One frame of input: the stick, whether anything was touched, and a tap
/// (a short press that barely moved) with where it began.
fn read_stick(
    win: u64,
    input: &mut Input,
    dt: f32,
    invert: bool,
) -> (Stick, bool, Option<(f32, f32)>) {
    let k = |name: &str| events::key_held(name);
    let mut kr = 0.0;
    let mut kp = 0.0;
    if k("ArrowLeft") || k("a") {
        kr -= 1.0;
    }
    if k("ArrowRight") || k("d") {
        kr += 1.0;
    }
    if k("ArrowUp") || k("w") {
        kp += 1.0;
    }
    if k("ArrowDown") || k("s") {
        kp -= 1.0;
    }
    let ease = |v: &mut f32, want: f32| {
        // Faster back to centre than out of it, as a hand lets go.
        let rate = if want.abs() < v.abs() { 7.0 } else { 4.5 };
        *v += (want - *v) * (dt * rate).min(1.0);
        if want == 0.0 && v.abs() < 0.01 {
            *v = 0.0;
        }
    };
    ease(&mut input.key_roll, kr);
    ease(&mut input.key_pitch, kp);
    let mut roll = input.key_roll;
    let mut pitch = input.key_pitch;
    roll += events::gamepad_axis("left-x");
    pitch += events::gamepad_axis("left-y");
    // A finger or a held mouse button is a stick: wherever it went down is
    // the centre, and the distance dragged from there is how hard it pushes.
    let held = pointer::button_held(pointer::PointerButton::Primary);
    let finger = touch::touches(win).first().map(|t| (t.x, t.y));
    if finger.is_some() {
        input.saw_touch = true;
    }
    let at = if held { pointer::position(win) } else { None }.or(finger);
    let mut tap = None;
    match (at, input.drag_from) {
        (Some(p), None) => {
            let from = input.pressed_at.take().unwrap_or(p);
            input.drag_from = Some(from);
            input.press = Some(Press {
                from,
                held: 0.0,
                moved: 0.0,
            });
        }
        (Some(p), Some(from)) => {
            roll += clamp((p.0 - from.0) / 90.0, -1.0, 1.0);
            pitch += clamp(-(p.1 - from.1) / 90.0, -1.0, 1.0);
            if let Some(pr) = input.press.as_mut() {
                pr.held += dt;
                pr.moved = pr
                    .moved
                    .max(((p.0 - from.0).powi(2) + (p.1 - from.1).powi(2)).sqrt());
            }
        }
        (None, _) => {
            if let Some(pr) = input.press.take() {
                if pr.held < 0.35 && pr.moved < 14.0 {
                    tap = Some(pr.from);
                }
            }
            input.drag_from = None;
            input.pressed_at = None;
        }
    }
    let pitch = if invert { -pitch } else { pitch };
    let touched = at.is_some() || kr != 0.0 || kp != 0.0 || roll.abs() > 0.05 || pitch.abs() > 0.05;
    if touched {
        input.idle = 0.0;
    } else {
        input.idle += dt;
    }
    (
        Stick {
            roll: clamp(roll, -1.0, 1.0),
            pitch: clamp(pitch, -1.0, 1.0),
        },
        touched,
        tap,
    )
}

// ---- the words on screen -----------------------------------------------------------

struct Hud<'a> {
    game: &'a Game,
    cam: &'a Camera,
    screen: (f32, f32),
    /// Screen pixels to a logical pixel: 3 on most phones, 2 on a Retina Mac.
    density: f32,
    autopilot: bool,
    demo: bool,
    fps: f32,
    show_fps: bool,
    paused: bool,
    touch: bool,
    gamepad: bool,
    climb: f32,
    warning: Option<&'a str>,
    toast: Option<&'a str>,
    best: u32,
}

/// The size of one font pixel in screen pixels: from the window's size, and
/// never under about two logical pixels, so a phone's words stay readable.
fn hud_px(screen: (f32, f32), density: f32) -> f32 {
    let by_size = (screen.1.min(screen.0 * 0.62) / 290.0).clamp(2.0, 6.0);
    by_size.max(density * 1.9).round()
}

/// The pause button's box in screen pixels: top right, and on a touch
/// screen at least a thumb (about 44 logical pixels) across.
fn pause_box(screen: (f32, f32), px: f32, density: f32, touch: bool) -> (f32, f32, f32, f32) {
    let s = if touch {
        (px * 11.0).max(density * 44.0)
    } else {
        px * 11.0
    };
    let pad = px * 5.0;
    (screen.0 - pad - s, pad, s, s)
}

enum Row<'a> {
    /// Centred words at a multiple of the font size.
    Text(String, f32, [f32; 4]),
    /// A key and what it does, either side of the middle.
    Pair(&'a str, &'a str),
    /// Space, in font pixels.
    Gap(f32),
}

/// A block of rows in the middle of the screen, shrunk until it fits.
fn panel(text: &mut Vec<f32>, rows: &[Row], screen: (f32, f32), px: f32, alpha: f32) {
    let ink = [1.0, 0.92, 0.80, 0.95 * alpha];
    let key_ink = [1.0, 0.8, 0.45, 0.95 * alpha];
    let shadow = [0.0, 0.0, 0.0, 0.45 * alpha];
    let height = |p: f32| -> f32 {
        rows.iter()
            .map(|r| match r {
                Row::Text(_, m, _) => p * m * 11.0,
                Row::Pair(..) => p * 11.0,
                Row::Gap(g) => p * g,
            })
            .sum()
    };
    let wide = |p: f32| -> f32 {
        let (mut k, mut v, mut t) = (0.0f32, 0.0f32, 0.0f32);
        for r in rows {
            match r {
                Row::Pair(a, b) => {
                    k = k.max(font::width(a, p));
                    v = v.max(font::width(b, p));
                }
                Row::Text(s, m, _) => t = t.max(font::width(s, p * m)),
                Row::Gap(_) => {}
            }
        }
        (k.max(v) * 2.0 + p * 8.0).max(t)
    };
    let mut p = px;
    while p > 2.0 && (height(p) > screen.1 * 0.9 || wide(p) > screen.0 * 0.94) {
        p -= 1.0;
    }
    let mut y = (screen.1 - height(p)) * 0.5;
    let mid = screen.0 * 0.5;
    for r in rows {
        match r {
            Row::Text(s, m, c) => {
                let q = (p * m).round().max(2.0);
                let x = (screen.0 - font::width(s, q)) * 0.5;
                font::layout(text, s, x + q * 0.6, y + q * 0.6, q, screen, shadow);
                font::layout(text, s, x, y, q, screen, [c[0], c[1], c[2], c[3] * alpha]);
                y += p * m * 11.0;
            }
            Row::Pair(a, b) => {
                let kx = mid - p * 4.0 - font::width(a, p);
                font::layout(text, a, kx + p * 0.6, y + p * 0.6, p, screen, shadow);
                font::layout(text, a, kx, y, p, screen, key_ink);
                let vx = mid + p * 4.0;
                font::layout(text, b, vx + p * 0.6, y + p * 0.6, p, screen, shadow);
                font::layout(text, b, vx, y, p, screen, ink);
                y += p * 11.0;
            }
            Row::Gap(g) => y += p * g,
        }
    }
}

fn draw_hud(text: &mut Vec<f32>, h: &Hud) {
    let screen = h.screen;
    let px = hud_px(screen, h.density);
    let pad = px * 6.0;
    let shadow = [0.0, 0.0, 0.0, 0.45];
    let ink = [1.0, 0.92, 0.80, 0.95];
    let dim = [0.9, 0.86, 0.8, 0.8];
    let gold = [1.0, 0.8, 0.35, 1.0];
    let warm = [1.0, 0.85, 0.7, 1.0];
    let room = screen.0 - pad * 2.0;
    let say = |text: &mut Vec<f32>, s: &str, x: f32, y: f32, px: f32, ink: [f32; 4]| {
        font::layout(text, s, x + px * 0.6, y + px * 0.6, px, screen, shadow);
        font::layout(text, s, x, y, px, screen, ink);
    };
    // Centred, shrunk to fit a narrow (portrait) screen.
    let centre = |text: &mut Vec<f32>, s: &str, y: f32, px: f32, ink: [f32; 4]| {
        let p = font::fit(s, px, room);
        say(text, s, (screen.0 - font::width(s, p)) * 0.5, y, p, ink);
    };
    let g = h.game;
    let crashed = matches!(g.phase, Phase::Crashed(_));
    let tap = h.touch;

    // A run's summary, after a crash with the person flying: nothing else.
    if let Phase::Crashed(t) = g.phase {
        let splash = g.glider.pos.y < 2.0;
        let head = if splash { "SPLASH!" } else { "CRASHED" };
        if h.autopilot || t < 0.9 {
            centre(text, head, screen.1 * 0.42, px * 1.5, warm);
            return;
        }
        let a = clamp((t - 0.9) * 4.0, 0.0, 1.0);
        font::rect(
            text,
            0.0,
            0.0,
            screen.0,
            screen.1,
            screen,
            [0.02, 0.03, 0.06, 0.5 * a],
        );
        let go = if tap {
            "TAP TO FLY AGAIN"
        } else if h.gamepad {
            "PRESS A OR ANY KEY TO FLY AGAIN"
        } else {
            "PRESS SPACE OR CLICK TO FLY AGAIN"
        };
        let blink = 0.65 + 0.35 * (t * 3.0).sin();
        let mut rows = alloc::vec![
            Row::Text(String::from(head), 2.0, warm),
            Row::Gap(6.0),
            Row::Text(format!("SCORE {}", g.score), 1.5, ink),
            Row::Gap(4.0)
        ];
        if g.run_rings > 0 {
            rows.push(Row::Text(
                format!("RINGS {}   LONGEST STREAK {}", g.run_rings, g.longest),
                1.0,
                dim,
            ));
        } else {
            rows.push(Row::Text(
                String::from("TIP: FOLLOW THE ARROW TO THE NEXT RING"),
                1.0,
                dim,
            ));
        }
        rows.push(Row::Text(
            format!("FLOWN {:.1} KM   BEST {}", g.run_flown / 1000.0, h.best),
            1.0,
            dim,
        ));
        if g.new_best {
            rows.push(Row::Gap(4.0));
            rows.push(Row::Text(String::from("NEW BEST!"), 1.5, gold));
        }
        rows.push(Row::Gap(10.0));
        rows.push(Row::Text(String::from(go), 1.0, [1.0, 0.95, 0.85, blink]));
        panel(text, &rows, screen, px, a);
        return;
    }

    if h.paused {
        font::rect(
            text,
            0.0,
            0.0,
            screen.0,
            screen.1,
            screen,
            [0.02, 0.03, 0.06, 0.6],
        );
        let mut rows = alloc::vec![
            Row::Text(String::from("PAUSED"), 2.0, warm),
            Row::Gap(6.0),
            Row::Text(String::from("FLY THROUGH THE RINGS OF LIGHT."), 1.0, ink),
            Row::Text(
                String::from("EACH RING IN A ROW PAYS ONE MORE, UP TO 5."),
                1.0,
                dim
            ),
            Row::Text(
                String::from("SLOPES FACING THE WIND LIFT YOU UP."),
                1.0,
                dim
            ),
            Row::Gap(8.0),
        ];
        if tap {
            rows.extend([
                Row::Pair("DRAG", "A STICK FROM WHERE YOU TOUCH"),
                Row::Pair("LEFT / RIGHT", "BANK"),
                Row::Pair("UP / DOWN", "CLIMB / DIVE"),
                Row::Pair("II", "PAUSE"),
            ]);
        } else {
            rows.extend([
                Row::Pair("ARROWS / WASD", "BANK, CLIMB, DIVE"),
                Row::Pair("DRAG", "A STICK FROM WHERE YOU CLICK"),
                Row::Pair("ESC / P", "PAUSE"),
                Row::Pair("R", "START AGAIN"),
                Row::Pair("C / WHEEL", "CAMERA"),
                Row::Pair("Q / E", "MOVE THE SUN"),
                Row::Pair("M", "SOUND"),
                Row::Pair("I", "INVERT PITCH"),
                Row::Pair("U", "HIDE THE WORDS"),
                Row::Pair("F", "FRAME RATE"),
            ]);
        }
        if h.gamepad {
            rows.extend([
                Row::Pair("PAD STICK", "FLY"),
                Row::Pair("START / Y", "PAUSE / CAMERA"),
            ]);
        }
        rows.push(Row::Gap(8.0));
        rows.push(Row::Text(
            String::from(if tap {
                "TAP TO GO ON"
            } else {
                "ESC OR CLICK TO GO ON"
            }),
            1.2,
            warm,
        ));
        panel(text, &rows, screen, px, 1.0);
        return;
    }

    // The way to the next ring: a number under it, or an arrow at the edge.
    if !h.autopilot || h.demo {
        if let Some(r) = g.rings.first() {
            let (sx, sy, front) = h.cam.project(r.pos, screen);
            let metres = g.glider.pos.sub(r.pos).len();
            let inset = px * 14.0;
            let on =
                front && sx > inset && sx < screen.0 - inset && sy > inset && sy < screen.1 - inset;
            let mp = (px * 0.75).max(2.0).round();
            if on {
                if metres > 60.0 {
                    // Under the ring's bottom edge, not across it.
                    let (_, below, _) = h
                        .cam
                        .project(r.pos.sub(v3(0.0, RING_RADIUS * 1.25, 0.0)), screen);
                    let s = format!("{:.0} M", metres);
                    say(
                        text,
                        &s,
                        sx - font::width(&s, mp) * 0.5,
                        below.max(sy + px * 3.0),
                        mp,
                        [1.0, 0.92, 0.75, 0.75],
                    );
                }
            } else {
                // From the screen's middle toward the ring, to the inset edge.
                let (cx, cy) = (screen.0 * 0.5, screen.1 * 0.5);
                let (mut dx, mut dy) = (sx - cx, sy - cy);
                if !front {
                    // Behind: turn the shorter way, never "straight ahead".
                    dy = dy.abs() * 0.2;
                    if dx.abs() < 1.0 {
                        dx = 1.0;
                    }
                }
                let kx = if dx.abs() > 1e-3 {
                    (cx - inset) / dx.abs()
                } else {
                    f32::MAX
                };
                let ky = if dy.abs() > 1e-3 {
                    (cy - inset) / dy.abs()
                } else {
                    f32::MAX
                };
                let k = kx.min(ky);
                let (ax, ay) = (cx + dx * k, cy + dy * k);
                let glyph = if kx < ky {
                    if dx < 0.0 {
                        font::LEFT
                    } else {
                        font::RIGHT
                    }
                } else if dy < 0.0 {
                    font::UP
                } else {
                    font::DOWN
                };
                let big = px * 1.6;
                let pulse = 0.75 + 0.25 * (g.flown * 0.05).sin();
                let s = String::from(glyph as char);
                say(
                    text,
                    &s,
                    ax - font::width(&s, big) * 0.5,
                    ay - big * 4.0,
                    big,
                    [1.0, 0.85, 0.5, pulse],
                );
                let m = format!("{:.0} M", metres);
                let mx = clamp(
                    ax - font::width(&m, mp) * 0.5,
                    pad,
                    screen.0 - pad - font::width(&m, mp),
                );
                let my = if glyph == font::DOWN {
                    ay - big * 4.0 - mp * 9.0
                } else {
                    ay + big * 4.5
                };
                say(text, &m, mx, my, mp, [1.0, 0.92, 0.75, 0.8]);
            }
        }
    }

    // Score, streak, rings and best; height, speed and the climb rate.
    let small = (px * 0.8).round().max(2.0);
    let streak = if g.streak >= 2 {
        format!("  X{}", g.streak.min(STREAK_CAP))
    } else {
        String::new()
    };
    let top = format!("SCORE {}{}", g.score, streak);
    say(text, &top, pad, pad, px, ink);
    if g.ring_flash > 0.0 && g.last_gain > 0 {
        let s = format!("+{}", g.last_gain);
        let a = clamp(g.ring_flash * 1.4, 0.0, 1.0);
        say(
            text,
            &s,
            pad + font::width(&top, px) + px * 4.0,
            pad - (1.0 - g.ring_flash) * px * 6.0,
            px,
            [gold[0], gold[1], gold[2], a],
        );
    }
    say(
        text,
        &format!(
            "RINGS {}   BEST {}",
            g.run_rings,
            h.best.max(if g.counts { g.score } else { 0 })
        ),
        pad,
        pad + px * 10.0,
        small,
        dim,
    );
    let kmh = g.glider.speed * 3.6;
    let climb = if h.climb >= 0.0 {
        format!("+{:.1}", h.climb)
    } else {
        format!("{:.1}", h.climb)
    };
    let alt = format!(
        "ALT {} M   {} KM/H   {} M/S",
        g.glider.pos.y.max(0.0) as i32,
        kmh as i32,
        climb
    );
    let (bx, by, bw, bh) = pause_box(screen, px, h.density, tap);
    let alt_px = font::fit(&alt, small, bx - pad * 2.0);
    say(
        text,
        &alt,
        pad,
        pad + px * 10.0 + small * 10.0,
        alt_px,
        if h.climb > 0.4 {
            [0.75, 1.0, 0.8, 0.9]
        } else {
            dim
        },
    );

    // The pause button, and the frame rate under it.
    font::rect(text, bx, by, bw, bh, screen, [0.0, 0.0, 0.0, 0.28]);
    let bar = bw * 0.14;
    font::rect(
        text,
        bx + bw * 0.32,
        by + bh * 0.27,
        bar,
        bh * 0.46,
        screen,
        [1.0, 0.95, 0.88, 0.9],
    );
    font::rect(
        text,
        bx + bw * 0.68 - bar,
        by + bh * 0.27,
        bar,
        bh * 0.46,
        screen,
        [1.0, 0.95, 0.88, 0.9],
    );
    if h.show_fps {
        let s = format!("{:.0} FPS", h.fps);
        say(
            text,
            &s,
            screen.0 - pad - font::width(&s, small),
            by + bh + px * 3.0,
            small,
            [0.8, 0.95, 0.8, 0.9],
        );
    }

    // A word in the middle of the sky: a warning first, then news.
    if !crashed {
        if let Some(w) = h.warning {
            let blink = if (g.flown * 0.11).sin() > -0.3 {
                1.0
            } else {
                0.35
            };
            centre(text, w, screen.1 * 0.3, px * 1.4, [1.0, 0.45, 0.35, blink]);
        } else if g.miss_flash > 0.0 {
            centre(
                text,
                "MISSED - STREAK LOST",
                screen.1 * 0.3,
                px,
                [1.0, 0.7, 0.55, clamp(g.miss_flash, 0.0, 1.0)],
            );
        }
        if let Some(t) = h.toast {
            centre(text, t, screen.1 * 0.3 + px * 14.0, px, ink);
        }
    }

    if h.autopilot {
        if !h.demo {
            centre(
                text,
                "LONG LIGHT",
                screen.1 * 0.24,
                px * 3.0,
                [1.0, 0.95, 0.88, 0.95],
            );
            centre(
                text,
                "FLY THROUGH THE RINGS OF LIGHT",
                screen.1 * 0.24 + px * 30.0,
                px,
                ink,
            );
            if h.best > 0 {
                centre(
                    text,
                    &format!("BEST {}", h.best),
                    screen.1 * 0.24 + px * 42.0,
                    px,
                    gold,
                );
            }
        }
        let s = if tap {
            "DRAG ANYWHERE TO FLY"
        } else {
            "DRAG OR PRESS AN ARROW TO FLY  -  H FOR HELP"
        };
        centre(
            text,
            s,
            screen.1 - pad - px * 8.0,
            px,
            [1.0, 0.95, 0.85, 0.9],
        );
    }
}

fn view_for(game: &Game, cam: &Camera, sun_deg: f32, time: f32, text: Vec<f32>) -> View {
    let rings = game
        .rings
        .iter()
        .enumerate()
        .map(|(i, r)| (r.pos, r.yaw, if i == 0 { 1.0 } else { 0.25 / i as f32 }))
        .collect();
    let crash = match game.phase {
        // In the air the white fades back; waiting for the person, it holds a
        // soft wash so the words read.
        Phase::Crashed(t) if game.hold => sstep(0.0, 0.25, t) * (1.0 - sstep(0.9, 1.5, t)) * 0.85,
        Phase::Crashed(t) => sstep(0.0, 0.25, t) * (1.0 - sstep(1.6, 2.2, t)) * 0.85,
        Phase::Flying => 0.0,
    };
    View {
        eye: cam.eye,
        at: cam.look,
        up: cam.up(),
        sun: sun_dir(sun_deg),
        time,
        exposure: exposure(sun_deg),
        cloud_cover: 0.5,
        wind: (time * 9.0 + 4000.0, time * 4.0 + 2500.0),
        model: glider_model(&game.glider),
        focus: game.glider.pos,
        rings,
        ring_flash: game.ring_flash,
        crash_fade: crash,
        text,
    }
}

/// Seconds until the ground, flying on as now, within three; None if clear.
fn seconds_to_ground(g: &Glider, terrain: &Terrain) -> Option<f32> {
    let v = forward(g.yaw, g.pitch)
        .scale(g.speed)
        .add(v3(0.0, g.lift, 0.0));
    for i in 1..=12 {
        let t = i as f32 * 0.25;
        let p = g.pos.add(v.scale(t));
        if p.y < terrain.height(p.x, p.z).max(0.0) + 3.0 {
            return Some(t);
        }
    }
    None
}

// ---- the check run ------------------------------------------------------------

fn quick(out: &OutputStream) -> i32 {
    let started = clock::monotonic_nanos();
    // A small world: the check runs on a compute budget.
    let terrain = Terrain::generate(96, SEED);
    let trees = terrain.trees(SEED, 400);
    let noise = cloud_noise(16, SEED);
    let weather = weather_map(64, SEED);
    let (_, device) = match render::open_device() {
        Ok(d) => d,
        Err(why) => {
            line(out, &format!("gpu:none {why}"));
            return 1;
        }
    };
    let mut r = match Renderer::new(
        device,
        None,
        "rgba8unorm",
        &terrain,
        &trees,
        16,
        &noise,
        &weather,
        64,
    ) {
        Ok(r) => r,
        Err(why) => {
            line(out, &format!("pipelines:failed {why}"));
            return 1;
        }
    };
    line(out, "pipelines:17");
    let (w, h) = (192u32, 108u32);
    if let Err(why) = r.resize(w, h) {
        line(out, &format!("resize:failed {why}"));
        return 1;
    }
    let (tex, target) = match r.offscreen_target(w, h) {
        Ok(t) => t,
        Err(why) => {
            line(out, &format!("target:failed {why}"));
            return 1;
        }
    };
    let mut game = Game::new(SEED, &terrain);
    let mut cam = Camera {
        eye: v3(0.0, 0.0, 0.0),
        look: v3(0.0, 0.0, -1.0),
        roll: 0.0,
        zoom: 1.0,
        want: 1.0,
    };
    cam.follow(&game.glider, 0.0, true);
    let dt = 1.0 / 30.0;
    // Fly every control and report what each did, read from the game.
    let y0 = game.glider.pos.y;
    for _ in 0..30 {
        game.step(
            dt,
            &Stick {
                roll: 0.0,
                pitch: 1.0,
            },
            &terrain,
        );
    }
    let climbed = game.glider.pos.y - y0;
    game.respawn(&terrain);
    for _ in 0..30 {
        game.step(
            dt,
            &Stick {
                roll: 0.0,
                pitch: -1.0,
            },
            &terrain,
        );
    }
    let dived = y0 - game.glider.pos.y;
    let speed_after_dive = game.glider.speed;
    game.respawn(&terrain);
    let yaw0 = game.glider.yaw;
    for _ in 0..30 {
        game.step(
            dt,
            &Stick {
                roll: 1.0,
                pitch: 0.0,
            },
            &terrain,
        );
    }
    let right = wrap_angle(game.glider.yaw - yaw0);
    game.respawn(&terrain);
    for _ in 0..30 {
        game.step(
            dt,
            &Stick {
                roll: -1.0,
                pitch: 0.0,
            },
            &terrain,
        );
    }
    let left = wrap_angle(game.glider.yaw - yaw0);
    game.respawn(&terrain);
    // The autopilot flies the rings, the way a person would; each ring in a
    // row pays one more.
    let mut t = 0.0;
    while t < 120.0 && game.run_rings < 3 {
        let stick = game.autopilot(&terrain);
        game.step(dt, &stick, &terrain);
        t += dt;
    }
    let ring_score = game.run_rings;
    let points = game.score;
    let streak = game.streak;
    // Then straight into the sea, with the crash held for the person.
    game.hold = true;
    let mut crashed = false;
    for _ in 0..3000 {
        game.step(
            dt,
            &Stick {
                roll: 0.0,
                pitch: -1.0,
            },
            &terrain,
        );
        if let Phase::Crashed(_) = game.phase {
            crashed = true;
            break;
        }
    }
    for _ in 0..200 {
        game.step(
            dt,
            &Stick {
                roll: 0.0,
                pitch: 0.0,
            },
            &terrain,
        );
    }
    let held = matches!(game.phase, Phase::Crashed(_));
    let crash_best = game.best;
    let new_best = game.new_best;
    game.new_run(&terrain);
    let went_on = game.phase == Phase::Flying && game.score == 0;
    // The ring pointer: a ring straight ahead lands in the middle of the
    // screen, one behind is reported behind.
    let ahead = cam.look.add(cam.look.sub(cam.eye).norm().scale(200.0));
    let (px, py, front) = cam.project(ahead, (1000.0, 500.0));
    let behind = cam.eye.sub(cam.look.sub(cam.eye).norm().scale(200.0));
    let (_, _, back_front) = cam.project(behind, (1000.0, 500.0));
    let pointer_ok = front && (px - 500.0).abs() < 60.0 && (py - 250.0).abs() < 60.0 && !back_front;
    // The saved data: a counter that goes up by one on every check run, so
    // two runs in a row prove the store keeps it.
    let runs = match kv::get("check-runs") {
        Ok(Some(b)) if b.len() == 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        _ => 0,
    } + 1;
    let saved = kv::set("check-runs", &runs.to_le_bytes()).is_ok();
    // Three frames offscreen with every word drawn: a pause and a crash
    // summary are the most text the screen ever holds.
    let mut colour = [0.0; 3];
    let mut glyphs = 0;
    for f in 0..3 {
        cam.follow(&game.glider, dt, f == 0);
        let mut text = Vec::new();
        let hud = Hud {
            game: &game,
            cam: &cam,
            screen: (w as f32, h as f32),
            density: 1.0,
            autopilot: false,
            demo: false,
            fps: 60.0,
            show_fps: true,
            paused: f == 1,
            touch: false,
            gamepad: true,
            climb: 1.5,
            warning: Some("PULL UP!"),
            toast: Some("CAMERA: CLOSE"),
            best: 9,
        };
        draw_hud(&mut text, &hud);
        glyphs = glyphs.max(text.len() / 48);
        let v = view_for(&game, &cam, 6.0, f as f32 * dt, text);
        if let Err(why) = r.draw(&v, target) {
            line(out, &format!("draw:failed {why}"));
            return 1;
        }
    }
    match r.read_back(tex, w, h) {
        Ok(c) => colour = c,
        Err(why) => line(out, &format!("readback:failed {why}")),
    }
    let lit = colour.iter().sum::<f32>() / 3.0;
    line(out, &format!("frames:{}", r.frame_no));
    line(
        out,
        &format!("picture:{:.0},{:.0},{:.0}", colour[0], colour[1], colour[2]),
    );
    line(out, &format!("brightness:{:.0}", lit));
    line(out, &format!("climbed:{:.1}", climbed));
    line(out, &format!("dived:{:.1}", dived));
    line(out, &format!("dive_speed:{:.1}", speed_after_dive));
    line(out, &format!("turned_right:{:.2}", right));
    line(out, &format!("turned_left:{:.2}", left));
    line(out, &format!("rings:{}", ring_score));
    line(out, &format!("points:{} streak:{}", points, streak));
    line(
        out,
        &format!("crashed:{}", if crashed { "yes" } else { "no" }),
    );
    line(
        out,
        &format!(
            "held:{} best:{} new_best:{}",
            if held { "yes" } else { "no" },
            crash_best,
            new_best
        ),
    );
    line(
        out,
        &format!("went_on:{}", if went_on { "yes" } else { "no" }),
    );
    line(
        out,
        &format!("pointer:{}", if pointer_ok { "yes" } else { "no" }),
    );
    line(
        out,
        &format!("saved:{} runs:{}", if saved { "yes" } else { "no" }, runs),
    );
    line(out, &format!("glyphs:{}", glyphs));
    line(out, &format!("crashes:{}", game.crashes));
    line(out, &format!("trees:{}", trees.len() / 4));
    line(
        out,
        &format!("ms:{}", (clock::monotonic_nanos() - started) / 1_000_000),
    );
    // Three rings in a row pay 1 + 2 + 3.
    let ok = climbed > 0.0
        && dived > 0.0
        && right > 0.0
        && left < 0.0
        && ring_score >= 3
        && points >= 6
        && crashed
        && held
        && went_on
        && pointer_ok
        && lit > 8.0;
    if ok {
        0
    } else {
        line(out, "check:failed");
        1
    }
}

// ---- the window ------------------------------------------------------------------

fn layout(win: u64) {
    let node = |id, parent, kind| types::WidgetNode {
        id,
        parent,
        kind,
        label: None,
        role: None,
        style: types::Style {
            width: None,
            height: None,
            grow: 1.0,
            padding: 0.0,
            text: None,
            place: None,
            box_: None,
        },
        checked: None,
        value: None,
        selected: None,
        text_cursor: None,
    };
    let _ = tree::set_root(win, &node(1, None, types::WidgetKind::Stack));
    let _ = tree::upsert_node(win, &node(CANVAS, Some(1), types::WidgetKind::Canvas));
}

impl Guest for Component {
    fn run() -> i32 {
        let out = stdio::stdout();
        let opt = options();
        if opt.quick {
            return quick(&out);
        }
        let Ok(win) = window::create(
            "Long Light",
            types::WindowSize {
                width: 1280,
                height: 720,
            },
        ) else {
            line(&out, "window:refused");
            return 1;
        };
        layout(win);
        let t0 = clock::monotonic_nanos();
        let terrain = Terrain::generate(opt.grid, SEED);
        let trees = terrain.trees(SEED, 9000);
        let noise = cloud_noise(64, SEED);
        let weather = weather_map(256, SEED);
        let gen_ms = (clock::monotonic_nanos() - t0) / 1_000_000;
        let surface = match krate::gpu::gpu::create_surface(win, CANVAS) {
            Ok(s) => s,
            Err(why) => {
                line(&out, &format!("surface:{why:?}"));
                return 1;
            }
        };
        let (adapter, device) = match render::open_device() {
            Ok(d) => d,
            Err(why) => {
                line(&out, &why);
                return 1;
            }
        };
        let caps = match krate::gpu::gpu::get_surface_capabilities(surface, adapter) {
            Ok(c) => c,
            Err(why) => {
                line(&out, &format!("surface caps:{why:?}"));
                return 1;
            }
        };
        let format = caps
            .formats
            .iter()
            .find(|f| f.ends_with("-srgb"))
            .cloned()
            .or_else(|| caps.formats.first().cloned())
            .unwrap_or_else(|| String::from("bgra8unorm"));
        let mut r = match Renderer::new(
            device,
            Some((surface, format.clone())),
            "",
            &terrain,
            &trees,
            64,
            &noise,
            &weather,
            256,
        ) {
            Ok(r) => r,
            Err(why) => {
                line(&out, &why);
                return 1;
            }
        };
        r.render_scale = opt.scale;
        r.clouds_on = opt.clouds;
        r.shadows_on = opt.shadows;
        r.max_pixels = opt.max_pixels;
        let (mut settings, saved_best) = load();
        let mut sound = Sound::open();
        if let Some(s) = sound.as_mut() {
            s.muted = settings.muted;
        }
        line(
            &out,
            &format!(
                "ready:{} ms world, {} trees, format {}, sound {}, best {}",
                gen_ms,
                trees.len() / 4,
                format,
                if sound.is_some() { "on" } else { "none" },
                saved_best
            ),
        );

        let mut game = Game::new(SEED, &terrain);
        game.best = saved_best;
        let mut best = saved_best;
        let mut skipped = 0.0;
        while skipped < opt.skip {
            let stick = game.autopilot(&terrain);
            game.step(1.0 / 60.0, &stick, &terrain);
            skipped += 1.0 / 60.0;
        }
        let mut cam = Camera {
            eye: v3(0.0, 0.0, 0.0),
            look: v3(0.0, 0.0, -1.0),
            roll: 0.0,
            zoom: CAM_PRESETS[settings.cam as usize],
            want: CAM_PRESETS[settings.cam as usize],
        };
        cam.follow(&game.glider, 0.0, true);
        let mut input = Input {
            drag_from: None,
            pressed_at: None,
            manual: false,
            idle: 0.0,
            key_roll: 0.0,
            key_pitch: 0.0,
            press: None,
            saw_touch: false,
            pad: [false; 6],
        };
        let mut sun_deg = opt.sun_deg;
        let mut hud_on = opt.hud;
        let mut paused = false;
        let mut logical = (1280.0f32, 720.0f32);
        let mut toast: Option<(String, f32)> = None;
        let mut climb = 0.0f32;
        let mut last_y = game.glider.pos.y;
        let mut warn_clock = 0.0f32;
        let mut play_time = 0.0f32;
        let start = clock::monotonic_nanos();
        let mut last = start;
        let mut frames = 0u32;
        let mut busy = 0u64;
        let mut report = start;
        let mut fps = 0.0f32;
        let mut first_frame = true;
        let mut saved_ok = true;
        let mut last_tap = (-1.0f32, -1.0f32);
        loop {
            let mut closed = false;
            // One-shot keys come from the events, not from key_held: a quick
            // tap can start and end between two frames.
            let mut keys: Vec<String> = Vec::new();
            let mut wheel = 0.0f32;
            while let Some(ev) = events::poll() {
                match ev {
                    types::Event::CloseRequested(_) => closed = true,
                    types::Event::Resized(s) => {
                        logical = (s.width.max(1) as f32, s.height.max(1) as f32)
                    }
                    types::Event::Pointer(p) if p.pressed => input.pressed_at = Some((p.x, p.y)),
                    types::Event::Wheel(w) => wheel += w.dy,
                    types::Event::Key(k) if k.pressed => keys.push(k.key.to_ascii_lowercase()),
                    _ => {}
                }
            }
            if closed {
                break;
            }
            let now = clock::monotonic_nanos();
            let dt = ((now - last) as f32 / 1e9).clamp(0.0, 0.05);
            last = now;
            let secs = (now - start) as f32 / 1e9;
            if opt.seconds.is_some_and(|s| secs >= s) {
                break;
            }
            // Gamepad buttons, as presses.
            let mut pad_pressed = [false; 6];
            for (i, b) in PAD_BUTTONS.iter().enumerate() {
                let held = events::gamepad_held(b);
                pad_pressed[i] = held && !input.pad[i];
                input.pad[i] = held;
            }
            let gamepad = events::gamepad_connected();
            let (stick, touched, tap) = read_stick(win, &mut input, dt, settings.invert);
            let (sw, sh) = r.surface_size;
            let screen = (sw.max(1) as f32, sh.max(1) as f32);
            let density = (screen.0 / logical.0).max(0.5);
            let px = hud_px(screen, density);
            // A tap, in screen pixels: on the pause button, or anywhere.
            let tap_px = tap.map(|(x, y)| (x / logical.0 * screen.0, y / logical.1 * screen.1));
            if let Some(t) = tap_px {
                last_tap = t;
            }
            let on_pause = tap_px.is_some_and(|(x, y)| {
                let (bx, by, bw, bh) = pause_box(screen, px, density, input.saw_touch);
                let slack = bw * 0.6;
                x > bx - slack && x < bx + bw + slack && y > by - slack && y < by + bh + slack
            });
            let pressed = |k: &str| keys.iter().any(|x| x == k);
            let crashed_for = match game.phase {
                Phase::Crashed(t) => Some(t),
                Phase::Flying => None,
            };
            let mut changed = false;
            let mut say_toast = |s: String| toast = Some((s, 1.6));
            if pressed("escape")
                || pressed("p")
                || pad_pressed[2]
                || (on_pause && crashed_for.is_none())
                || (paused && tap.is_some())
            {
                paused = !paused;
                if let Some(s) = sound.as_ref() {
                    s.click();
                }
            } else if pressed("h") || pad_pressed[3] {
                paused = !paused;
            }
            if pressed("f") {
                settings.show_fps = !settings.show_fps;
                changed = true;
            }
            if pressed("c") || pad_pressed[1] {
                settings.cam = (settings.cam + 1) % 3;
                cam.want = CAM_PRESETS[settings.cam as usize];
                say_toast(format!("CAMERA: {}", CAM_NAMES[settings.cam as usize]));
                changed = true;
            }
            if wheel != 0.0 {
                cam.want = clamp(
                    cam.want * if wheel > 0.0 { 1.08 } else { 1.0 / 1.08 },
                    0.5,
                    2.4,
                );
            }
            if pressed("m") {
                settings.muted = !settings.muted;
                if let Some(s) = sound.as_mut() {
                    s.muted = settings.muted;
                }
                say_toast(String::from(if settings.muted {
                    "SOUND OFF"
                } else {
                    "SOUND ON"
                }));
                changed = true;
            }
            if pressed("i") {
                settings.invert = !settings.invert;
                say_toast(String::from(if settings.invert {
                    "PITCH INVERTED: UP DIVES"
                } else {
                    "PITCH NORMAL: UP CLIMBS"
                }));
                changed = true;
            }
            if pressed("u") {
                hud_on = !hud_on;
            }
            if changed {
                saved_ok = save_settings(&settings);
            }
            if touched && !opt.auto && !paused {
                if !input.manual {
                    // The person takes over: what the autopilot scored was
                    // not theirs.
                    game.reset_score();
                }
                input.manual = true;
            }
            if input.idle > 25.0 && !paused {
                input.manual = false;
            }
            let autopilot = !input.manual;
            game.counts = !autopilot;
            game.hold = !autopilot;
            // After a crash, the person says when to fly again.
            if let Some(t) = crashed_for {
                let any_key = keys.iter().any(|k| {
                    !matches!(
                        k.as_str(),
                        "escape" | "p" | "h" | "f" | "c" | "m" | "i" | "u" | "q" | "e"
                    )
                });
                if !autopilot && t > 0.9 && (any_key || tap.is_some() || pad_pressed[0]) {
                    game.new_run(&terrain);
                    cam.follow(&game.glider, dt, true);
                    paused = false;
                }
            }
            if pressed("r") {
                game.new_run(&terrain);
                cam.follow(&game.glider, dt, true);
                paused = false;
            }
            if events::key_held("q") || events::gamepad_held("dpad-left") {
                sun_deg = (sun_deg - dt * 6.0).max(-3.0);
                say_toast(format!("SUN {} DEG", sun_deg.round() as i32));
            }
            if events::key_held("e") || events::gamepad_held("dpad-right") {
                sun_deg = (sun_deg + dt * 6.0).min(65.0);
                say_toast(format!("SUN {} DEG", sun_deg.round() as i32));
            }
            let step_dt = if paused { 0.0 } else { dt };
            if !paused {
                play_time += dt;
                let stick = if autopilot {
                    game.autopilot(&terrain)
                } else {
                    stick
                };
                let was = game.phase;
                game.step(dt, &stick, &terrain);
                let respawned = matches!(was, Phase::Crashed(_)) && game.phase == Phase::Flying;
                if !matches!(game.phase, Phase::Crashed(_)) {
                    cam.follow(&game.glider, dt, respawned || first_frame);
                }
                if respawned {
                    last_y = game.glider.pos.y;
                }
            } else {
                // The camera may still move to a new preset while paused.
                cam.zoom += (cam.want - cam.zoom) * (dt * 4.0).min(1.0);
            }
            first_frame = false;
            // The climb rate, smoothed like a variometer's needle.
            if step_dt > 0.0 {
                let v = (game.glider.pos.y - last_y) / step_dt;
                climb += (v - climb) * (step_dt * 2.5).min(1.0);
            }
            last_y = game.glider.pos.y;
            // Warnings while the person flies: too slow, or the ground close.
            let flying = game.phase == Phase::Flying && !paused;
            let warning = if flying && !autopilot {
                if seconds_to_ground(&game.glider, &terrain).is_some() {
                    Some("PULL UP!")
                } else if game.glider.speed < 15.5 {
                    Some("TOO SLOW - LOWER THE NOSE")
                } else {
                    None
                }
            } else {
                None
            };
            // Sounds for what happened this frame.
            let heard = core::mem::take(&mut game.heard);
            if let Some(s) = sound.as_mut() {
                if heard & HEARD_RING != 0 {
                    s.ring(game.streak);
                }
                if heard & HEARD_MISS != 0 {
                    s.miss();
                }
                if heard & (HEARD_CRASH | HEARD_SPLASH) != 0 {
                    s.crash(heard & HEARD_SPLASH != 0);
                    if game.new_best {
                        s.best();
                    }
                }
                warn_clock -= dt;
                if warning.is_some() && warn_clock <= 0.0 {
                    s.warn();
                    warn_clock = 0.7;
                }
                let air = if flying { game.glider.speed } else { 0.0 };
                s.wind(air, dt);
            }
            if game.counts && game.best > best {
                best = game.best;
                saved_ok = save_best(best);
            }
            if let Some((_, left)) = toast.as_mut() {
                *left -= dt;
            }
            if toast.as_ref().is_some_and(|(_, left)| *left <= 0.0) {
                toast = None;
            }

            if let Err(why) = r.prepare() {
                line(&out, &why);
                return 1;
            }
            let (sw, sh) = r.surface_size;
            let mut text = Vec::new();
            if sw > 0 && hud_on {
                let hud = Hud {
                    game: &game,
                    cam: &cam,
                    screen: (sw as f32, sh as f32),
                    density: sw as f32 / logical.0,
                    autopilot,
                    demo: opt.auto,
                    fps,
                    show_fps: settings.show_fps,
                    paused,
                    touch: input.saw_touch,
                    gamepad,
                    climb,
                    warning,
                    toast: toast.as_ref().map(|(s, _)| s.as_str()),
                    best,
                };
                draw_hud(&mut text, &hud);
            }
            let v = view_for(&game, &cam, sun_deg, play_time, text);
            let began = clock::monotonic_nanos();
            match r.present(&v) {
                Ok(true) => frames += 1,
                Ok(false) => {}
                Err(why) => {
                    line(&out, &why);
                    return 1;
                }
            }
            busy += clock::monotonic_nanos() - began;
            let now = clock::monotonic_nanos();
            if now - report >= 1_000_000_000 {
                let el = (now - report) as f32 / 1e9;
                fps = frames as f32 / el;
                let (rw, rh) = r.render_size();
                let phase = match game.phase {
                    Phase::Flying => "flying",
                    Phase::Crashed(t) if game.hold && t > 0.9 => "summary",
                    Phase::Crashed(_) => "crashed",
                };
                line(
                    &out,
                    &format!(
                        "fps={:.1} frame-ms={:.2} size={}x{} render={}x{} rings={} best={} alt={:.0} speed={:.0} auto={} yaw={:.0} sun={:.1} x={:.0} z={:.0} crashes={} fpsshown={} held={} score={} streak={} phase={} paused={} cam={} zoom={:.2} muted={} invert={} hud={} climb={:.1} warn={} saved={} touch={} tap={:.0},{:.0} logical={:.0}x{:.0}",
                        fps,
                        busy as f32 / 1e6 / frames.max(1) as f32,
                        r.surface_size.0,
                        r.surface_size.1,
                        rw,
                        rh,
                        game.run_rings,
                        best,
                        game.glider.pos.y,
                        game.glider.speed * 3.6,
                        if autopilot { "yes" } else { "no" },
                        game.glider.yaw.to_degrees(),
                        sun_deg,
                        game.glider.pos.x,
                        game.glider.pos.z,
                        game.crashes,
                        if settings.show_fps { "yes" } else { "no" },
                        if input.drag_from.is_some() { "yes" } else { "no" },
                        game.score,
                        game.streak,
                        phase,
                        if paused { "yes" } else { "no" },
                        settings.cam,
                        cam.zoom,
                        if settings.muted { "yes" } else { "no" },
                        if settings.invert { "yes" } else { "no" },
                        if hud_on { "yes" } else { "no" },
                        climb,
                        match warning {
                            Some("PULL UP!") => "pullup",
                            Some(_) => "slow",
                            None => "none",
                        },
                        if saved_ok { "yes" } else { "no" },
                        if input.saw_touch { "yes" } else { "no" },
                        last_tap.0,
                        last_tap.1,
                        logical.0,
                        logical.1
                    ),
                );
                frames = 0;
                busy = 0;
                report = now;
            }
        }
        if game.counts && game.score > best {
            let _ = save_best(game.score);
        }
        line(
            &out,
            &format!(
                "rings:{}\nbest:{}\ncrashes:{}\nflown:{:.0}",
                game.run_rings,
                best.max(if game.counts { game.score } else { 0 }),
                game.crashes,
                game.flown
            ),
        );
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
