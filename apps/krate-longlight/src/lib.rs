// Long Light: glide a hang glider through rings of light over islands at
// the end of the day. Every pixel comes from this app's own shaders through
// krate:gpu: a physically based sky, ray-marched clouds, two cascades of
// sun shadows, PBR islands and trees, a sea that reflects the sky, bloom.
//
//   krate run longlight.krate                    play
//   krate run longlight.krate -- auto            it flies itself (a demo)
//   krate run longlight.krate -- seconds=30      stop after thirty seconds
//   krate run longlight.krate -- sun=12          the sun 12 degrees up
//   krate run longlight.krate -- quick           the check run: builds every
//                                                pipeline, draws offscreen,
//                                                flies every control, exits
//
// Controls: drag (mouse or finger) like a stick, or the arrow keys / WASD:
// left and right bank, up climbs, down dives. A gamepad's left stick does
// the same. Q and E move the sun, R starts again, F shows the frame rate.
#![no_std]
extern crate alloc;

mod font;
mod math;
mod render;
mod world;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use krate::prelude::*;
use krate::{
    io::{args, stdio, streams::OutputStream},
    time::clock,
    ui::{events, pointer, touch, tree, types, window},
    Guest,
};
use math::*;
use render::{Renderer, View};
use world::*;

struct Component;

fn line(out: &OutputStream, s: &str) {
    let _ = out.write(format!("{s}\n").as_bytes());
}

const SEED: u32 = 20261205;
const CANVAS: u64 = 2;

struct Options {
    quick: bool,
    auto: bool,
    seconds: Option<f32>,
    sun_deg: f32,
    scale: f32,
    max_pixels: f32,
    clouds: bool,
    shadows: bool,
    /// Fly this many seconds by autopilot before the first frame (for
    /// pictures of later moments).
    skip: f32,
    grid: usize,
}

fn options() -> Options {
    let words = args::raw();
    let mut o = Options { quick: false, auto: false, seconds: None, sun_deg: 6.0, scale: 1.0, max_pixels: 2_100_000.0, clouds: true, shadows: true, skip: 0.0, grid: 512 };
    for w in words.split('\n') {
        match w {
            "quick" => o.quick = true,
            "auto" => o.auto = true,
            "noclouds" => o.clouds = false,
            "noshadows" => o.shadows = false,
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
        if let Some(v) = w.strip_prefix("grid=").and_then(|s: &str| s.parse::<usize>().ok()) {
            o.grid = v.clamp(64, 1024);
        }
        if let Some(v) = w.strip_prefix("pixels=").and_then(|s: &str| s.parse::<f32>().ok()) {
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

struct Camera {
    eye: V3,
    look: V3,
    roll: f32,
}

impl Camera {
    fn follow(&mut self, g: &Glider, dt: f32, snap: bool) {
        let fwd = forward(g.yaw, g.pitch);
        let flat = v3(fwd.x, 0.0, fwd.z).norm();
        let want = g.pos.sub(flat.scale(11.0)).add(v3(0.0, 4.6, 0.0)).sub(fwd.scale(1.5));
        let look = g.pos.add(fwd.scale(14.0));
        let k = if snap { 1.0 } else { (dt * 5.0).min(1.0) };
        self.eye = self.eye.lerp(want, k);
        self.look = self.look.lerp(look, if snap { 1.0 } else { (dt * 8.0).min(1.0) });
        self.roll += (g.roll * 0.35 - self.roll) * if snap { 1.0 } else { (dt * 4.0).min(1.0) };
    }

    fn up(&self) -> V3 {
        let f = self.look.sub(self.eye).norm();
        let r = f.cross(v3(0.0, 1.0, 0.0)).norm();
        let u = r.cross(f);
        u.scale(self.roll.cos()).add(r.scale(self.roll.sin()))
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

struct Input {
    drag_from: Option<(f32, f32)>,
    /// Where the last press landed, from its event: a quick press and drag
    /// can both happen between two frames, and the first position a frame
    /// sees is then already the end of the drag.
    pressed_at: Option<(f32, f32)>,
    manual: bool,
    idle: f32,
    show_fps: bool,
}

fn read_stick(win: u64, input: &mut Input, dt: f32) -> (Stick, bool) {
    let k = |name: &str| events::key_held(name);
    let mut roll = 0.0;
    let mut pitch = 0.0;
    if k("ArrowLeft") || k("a") {
        roll -= 1.0;
    }
    if k("ArrowRight") || k("d") {
        roll += 1.0;
    }
    if k("ArrowUp") || k("w") {
        pitch += 1.0;
    }
    if k("ArrowDown") || k("s") {
        pitch -= 1.0;
    }
    roll += events::gamepad_axis("left-x");
    pitch += events::gamepad_axis("left-y");
    // A finger or a held mouse button is a stick: wherever it went down is
    // the centre, and the distance dragged from there is how hard it pushes.
    let held = pointer::button_held(pointer::PointerButton::Primary);
    let finger = touch::touches(win).first().map(|t| (t.x, t.y));
    let at = if held { pointer::position(win) } else { None }.or(finger);
    match (at, input.drag_from) {
        (Some(p), None) => input.drag_from = Some(input.pressed_at.take().unwrap_or(p)),
        (Some(p), Some(from)) => {
            roll += clamp((p.0 - from.0) / 90.0, -1.0, 1.0);
            pitch += clamp(-(p.1 - from.1) / 90.0, -1.0, 1.0);
        }
        (None, _) => {
            input.drag_from = None;
            input.pressed_at = None;
        }
    }
    let touched = at.is_some() || roll.abs() > 0.05 || pitch.abs() > 0.05;
    if touched {
        input.idle = 0.0;
    } else {
        input.idle += dt;
    }
    (Stick { roll: clamp(roll, -1.0, 1.0), pitch: clamp(pitch, -1.0, 1.0) }, touched)
}

fn hud(text: &mut Vec<f32>, game: &Game, screen: (f32, f32), autopilot: bool, fps: f32, show_fps: bool) {
    let px = (screen.1 / 260.0).clamp(2.0, 6.0).round();
    let pad = px * 6.0;
    let shadow = [0.0, 0.0, 0.0, 0.45];
    let ink = [1.0, 0.92, 0.80, 0.95];
    let mut say = |s: &str, x: f32, y: f32, ink: [f32; 4]| {
        font::layout(text, s, x + px * 0.6, y + px * 0.6, px, screen, shadow);
        font::layout(text, s, x, y, px, screen, ink);
    };
    let g = &game.glider;
    say(&format!("RINGS {}   BEST {}", game.score, game.best.max(game.score)), pad, pad, ink);
    let kmh = g.speed * 3.6;
    say(&format!("ALT {} M   {} KM/H", g.pos.y.max(0.0) as i32, kmh as i32), pad, pad + px * 10.0, [0.9, 0.86, 0.8, 0.8]);
    if show_fps {
        let s = format!("{:.0} FPS", fps);
        say(&s, screen.0 - pad - font::width(&s, px), pad, [0.8, 0.95, 0.8, 0.9]);
    }
    let centre = |s: &str| (screen.0 - font::width(s, px)) * 0.5;
    if let Phase::Crashed(_) = game.phase {
        let s = if g.pos.y < 2.0 { "SPLASH! AGAIN FROM THE START" } else { "CRASHED. AGAIN FROM THE START" };
        say(s, centre(s), screen.1 * 0.42, [1.0, 0.85, 0.7, 1.0]);
    } else if autopilot {
        let s = "DRAG OR PRESS AN ARROW TO FLY";
        say(s, centre(s), screen.1 - pad - px * 8.0, [1.0, 0.95, 0.85, 0.9]);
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
    let mut r = match Renderer::new(device, None, "rgba8unorm", &terrain, &trees, 16, &noise, &weather, 64) {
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
    let mut cam = Camera { eye: v3(0.0, 0.0, 0.0), look: v3(0.0, 0.0, -1.0), roll: 0.0 };
    cam.follow(&game.glider, 0.0, true);
    let dt = 1.0 / 30.0;
    // Fly every control and report what each did, read from the game.
    let level = Stick { roll: 0.0, pitch: 0.0 };
    let y0 = game.glider.pos.y;
    for _ in 0..30 {
        game.step(dt, &Stick { roll: 0.0, pitch: 1.0 }, &terrain);
    }
    let climbed = game.glider.pos.y - y0;
    game.respawn(&terrain);
    for _ in 0..30 {
        game.step(dt, &Stick { roll: 0.0, pitch: -1.0 }, &terrain);
    }
    let dived = y0 - game.glider.pos.y;
    let speed_after_dive = game.glider.speed;
    game.respawn(&terrain);
    let yaw0 = game.glider.yaw;
    for _ in 0..30 {
        game.step(dt, &Stick { roll: 1.0, pitch: 0.0 }, &terrain);
    }
    let right = wrap_angle(game.glider.yaw - yaw0);
    game.respawn(&terrain);
    for _ in 0..30 {
        game.step(dt, &Stick { roll: -1.0, pitch: 0.0 }, &terrain);
    }
    let left = wrap_angle(game.glider.yaw - yaw0);
    game.respawn(&terrain);
    // The autopilot flies the rings, the way a person would.
    let mut t = 0.0;
    while t < 90.0 && game.passed < 3 {
        let stick = game.autopilot(&terrain);
        game.step(dt, &stick, &terrain);
        t += dt;
    }
    let ring_score = game.score;
    // Then straight into the sea.
    let mut crashed = false;
    for _ in 0..3000 {
        game.step(dt, &Stick { roll: 0.0, pitch: -1.0 }, &terrain);
        if let Phase::Crashed(_) = game.phase {
            crashed = true;
            break;
        }
    }
    let _ = level;
    // Three frames offscreen, the last read back.
    let mut colour = [0.0; 3];
    for f in 0..3 {
        cam.follow(&game.glider, dt, f == 0);
        let mut text = Vec::new();
        hud(&mut text, &game, (w as f32, h as f32), false, 60.0, true);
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
    line(out, &format!("picture:{:.0},{:.0},{:.0}", colour[0], colour[1], colour[2]));
    line(out, &format!("brightness:{:.0}", lit));
    line(out, &format!("climbed:{:.1}", climbed));
    line(out, &format!("dived:{:.1}", dived));
    line(out, &format!("dive_speed:{:.1}", speed_after_dive));
    line(out, &format!("turned_right:{:.2}", right));
    line(out, &format!("turned_left:{:.2}", left));
    line(out, &format!("rings:{}", ring_score));
    line(out, &format!("score:{}", game.score));
    line(out, &format!("best:{}", game.best));
    line(out, &format!("crashed:{}", if crashed { "yes" } else { "no" }));
    line(out, &format!("crashes:{}", game.crashes));
    line(out, &format!("altitude:{:.0}", game.glider.pos.y));
    line(out, &format!("trees:{}", trees.len() / 4));
    line(out, &format!("ms:{}", (clock::monotonic_nanos() - started) / 1_000_000));
    let ok = climbed > 0.0 && dived > 0.0 && right > 0.0 && left < 0.0 && ring_score >= 1 && crashed && lit > 8.0;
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
        style: types::Style { width: None, height: None, grow: 1.0, padding: 0.0, text: None, place: None, box_: None },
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
        let Ok(win) = window::create("Long Light", types::WindowSize { width: 1280, height: 720 }) else {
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
        let format = caps.formats.iter().find(|f| f.ends_with("-srgb")).cloned().or_else(|| caps.formats.first().cloned()).unwrap_or_else(|| String::from("bgra8unorm"));
        let mut r = match Renderer::new(device, Some((surface, format.clone())), "", &terrain, &trees, 64, &noise, &weather, 256) {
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
        line(&out, &format!("ready:{} ms world, {} trees, format {}", gen_ms, trees.len() / 4, format));

        let mut game = Game::new(SEED, &terrain);
        let mut skipped = 0.0;
        while skipped < opt.skip {
            let stick = game.autopilot(&terrain);
            game.step(1.0 / 60.0, &stick, &terrain);
            skipped += 1.0 / 60.0;
        }
        let mut cam = Camera { eye: v3(0.0, 0.0, 0.0), look: v3(0.0, 0.0, -1.0), roll: 0.0 };
        cam.follow(&game.glider, 0.0, true);
        let mut input = Input { drag_from: None, pressed_at: None, manual: false, idle: 0.0, show_fps: false };
        let mut sun_deg = opt.sun_deg;
        let start = clock::monotonic_nanos();
        let mut last = start;
        let mut frames = 0u32;
        let mut busy = 0u64;
        let mut report = start;
        let mut fps = 0.0f32;
        let mut first_frame = true;
        loop {
            let mut closed = false;
            // One-shot keys come from the events, not from key_held: a quick
            // tap can start and end between two frames.
            let mut toggle_fps = false;
            let mut restart = false;
            while let Some(ev) = events::poll() {
                match ev {
                    types::Event::CloseRequested(_) => closed = true,
                    types::Event::Pointer(p) if p.pressed => input.pressed_at = Some((p.x, p.y)),
                    types::Event::Key(k) if k.pressed => match k.key.as_str() {
                        "f" | "F" => toggle_fps = true,
                        "r" | "R" => restart = true,
                        _ => {}
                    },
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
            let (stick, touched) = read_stick(win, &mut input, dt);
            if touched && !opt.auto {
                input.manual = true;
            }
            if input.idle > 25.0 {
                input.manual = false;
            }
            if toggle_fps {
                input.show_fps = !input.show_fps;
            }
            if restart {
                game.best = game.best.max(game.score);
                game.score = 0;
                game.respawn(&terrain);
                cam.follow(&game.glider, dt, true);
            }
            if events::key_held("q") {
                sun_deg = (sun_deg - dt * 6.0).max(-3.0);
            }
            if events::key_held("e") {
                sun_deg = (sun_deg + dt * 6.0).min(65.0);
            }
            let autopilot = !input.manual;
            let stick = if autopilot { game.autopilot(&terrain) } else { stick };
            let was = game.phase;
            game.step(dt, &stick, &terrain);
            let respawned = matches!(was, Phase::Crashed(_)) && game.phase == Phase::Flying;
            if !matches!(game.phase, Phase::Crashed(_)) {
                cam.follow(&game.glider, dt, respawned || first_frame);
            }
            first_frame = false;
            if let Err(why) = r.prepare() {
                line(&out, &why);
                return 1;
            }
            let (sw, sh) = r.surface_size;
            let mut text = Vec::new();
            if sw > 0 {
                hud(&mut text, &game, (sw as f32, sh as f32), autopilot, fps, input.show_fps);
            }
            let v = view_for(&game, &cam, sun_deg, secs, text);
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
                line(
                    &out,
                    &format!(
                        "fps={:.1} frame-ms={:.2} size={}x{} render={}x{} rings={} best={} alt={:.0} speed={:.0} auto={} yaw={:.0} sun={:.1} x={:.0} z={:.0} crashes={} fpsshown={} held={}",
                        fps,
                        busy as f32 / 1e6 / frames.max(1) as f32,
                        r.surface_size.0,
                        r.surface_size.1,
                        rw,
                        rh,
                        game.score,
                        game.best,
                        game.glider.pos.y,
                        game.glider.speed * 3.6,
                        if autopilot { "yes" } else { "no" },
                        game.glider.yaw.to_degrees(),
                        sun_deg,
                        game.glider.pos.x,
                        game.glider.pos.z,
                        game.crashes,
                        if input.show_fps { "yes" } else { "no" },
                        if input.drag_from.is_some() { "yes" } else { "no" }
                    ),
                );
                frames = 0;
                busy = 0;
                report = now;
            }
        }
        line(&out, &format!("rings:{}\nbest:{}\ncrashes:{}\nflown:{:.0}", game.score, game.best.max(game.score), game.crashes, game.flown));
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
