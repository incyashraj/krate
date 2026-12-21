// Hush: five days to get out of a house where something keeps you. A
// first-person horror game for one to four people, every wall, object,
// sound and texture made by this code, drawn through krate:gpu at a few
// hundred lines and blown up with hard pixel edges.
//
//   krate run hush.krate                     play
//   krate run hush.krate -- quick            the check run: builds the house
//                                            and every pipeline, draws offscreen,
//                                            plays the game in code, exits
//   krate run hush.krate -- host=abcde       open house abcde online at once
//   krate run hush.krate -- join=abcde       join house abcde at once
//   krate run hush.krate -- name=ANA         your name in the house
//   krate run hush.krate -- seconds=60       stop after a minute
//   krate run hush.krate -- hub=ws://127.0.0.1:8787   a local hub (tests)
//   krate run hush.krate -- at=8,0,9,0       start standing there (x,y,z,yaw degrees)
//   krate run hush.krate -- screen=win|lost|lobby|howto|settings|caught
//   krate run hush.krate -- keeper=x,y,z[,chase]   put the Keeper somewhere
//
// Controls: mouse to look (click to take the pointer), WASD to walk, Shift
// to run, C to crouch, E or a click to use, F the torch, G to drop, Q to
// throw, R to fit a battery, Esc to pause. Arrow keys also look. On a phone:
// the left thumb walks, the right looks, and the buttons do the rest.
#![no_std]
extern crate alloc;

mod draw;
mod film;
mod font;
mod game;
mod house;
mod hud;
mod keeper;
mod manor;
mod math;
mod mesh;
mod net;
mod people;
mod people_gpu;
mod person;
mod render;
mod sound;
mod talk;
mod tex;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::{FRAC_PI_2, PI};
use game::*;
use house::*;
use hud::*;
use krate::prelude::*;
use krate::{
    io::{args, stdio, streams::OutputStream},
    store as kv,
    time::clock,
    ui::{clipboard, events, pointer, screen, text_entry, touch, tree, types, window},
    Guest,
};
use math::*;
use mesh::Mesh;
use net::{Incoming, Link, Net};
use render::{Light, Renderer, SpotLight, View};
use sound::*;

struct Component;

fn line(out: &OutputStream, s: &str) {
    let _ = out.write(format!("{s}\n").as_bytes());
}

const CANVAS: u64 = 2;
const FOV: f32 = 1.2;
const PLAYER_COLOURS: [[f32; 3]; 4] = [
    [0.55, 0.15, 0.12],
    [0.15, 0.3, 0.55],
    [0.2, 0.45, 0.2],
    [0.55, 0.45, 0.15],
];

// ---- options ----------------------------------------------------------------------

/// The Keeper showing himself in pieces before you see all of him: stood
/// behind the wall beside a doorway, only a long hand curled round the
/// frame, or half his face leaning out past it. Gone when the torch finds it.
#[derive(Clone, Copy)]
struct Peek {
    pos: V3,
    yaw: f32,
    age: f32,
    life: f32,
    /// How far his head leans out sideways (signed, his right).
    lean: f32,
    /// For a hand: wrist, elbow, finger direction, palm facing.
    grip: Option<(V3, V3, V3, V3)>,
    /// The part of him that shows, for the torch.
    shows: V3,
}

/// Find a doorway in view for him to show himself at: `hand` for a hand
/// round the frame, else half a face.
fn find_peek(app: &App, eye: V3, yaw: f32, hand: bool) -> Option<Peek> {
    let doors = app.game.door_boxes(&app.house);
    let look = look_dir(yaw, 0.0);
    let mut best: Option<(f32, Peek)> = None;
    for (di, d) in app.house.doors.iter().enumerate() {
        if (d.hinge.y - (eye.y - 1.6)).abs() > 1.0 {
            continue;
        }
        // Only a door stood open: he comes round the frame, never through
        // the wood.
        if app.game.door_open.get(di).copied().unwrap_or(0.0) < 0.5 {
            continue;
        }
        let dist = flat_dist(d.centre, eye);
        if !(3.6..6.8).contains(&dist) {
            continue;
        }
        let ad = d.along.norm();
        let mut n = v3(ad.z, 0.0, -ad.x);
        if n.dot(d.centre.sub(eye)) < 0.0 {
            n = n.scale(-1.0);
        }
        for (j, out) in [(d.hinge, ad.scale(-1.0)), (d.hinge.add(ad.scale(d.w)), ad)] {
            let pos = j
                .add(out.scale(if hand { 0.25 } else { 0.34 }))
                .add(n.scale(0.32));
            let yaw_k = yaw_to(pos, pos.sub(n));
            let fwd = look_dir(yaw_k, 0.0);
            let right = v3(-fwd.z, 0.0, fwd.x);
            let open_on_right = out.scale(-1.0).dot(right) > 0.0;
            if hand && open_on_right {
                continue;
            }
            let shows = if hand {
                j.sub(n.scale(0.12))
                    .add(v3(0.0, 1.5, 0.0))
                    .sub(out.scale(0.035))
            } else {
                j.sub(out.scale(0.07))
                    .add(n.scale(0.04))
                    .add(v3(0.0, 1.85, 0.0))
            };
            // Seen from here: for the hand, the face of the frame on this
            // side; for the face, the gap itself (a shut door hides it).
            let probe = if hand {
                shows.sub(n.scale(0.1)).sub(out.scale(0.05))
            } else {
                shows
            };
            let to = shows.sub(eye);
            let c = to.norm().dot(look);
            // In the edge of the torch's beam, where it is half lit; the
            // middle of the beam sends him back.
            if !(0.86..0.955).contains(&c) || app.house.blocked(eye, probe, &doors) {
                continue;
            }
            let side = if open_on_right { 1.0 } else { -1.0 };
            let pk = Peek {
                pos,
                yaw: yaw_k,
                age: 0.0,
                life: if hand { 3.2 } else { 2.6 },
                lean: if hand { side * 0.1 } else { side * 0.5 },
                grip: if hand {
                    Some((
                        shows,
                        j.sub(out.scale(0.09))
                            .add(n.scale(0.04))
                            .add(v3(0.0, 1.38, 0.0)),
                        out.add(v3(0.0, 0.12, 0.0)).norm(),
                        n,
                    ))
                } else {
                    None
                },
                shows,
            };
            // Close enough to make out, not so close it is a fright.
            let score = -(to.len() - 4.8).abs();
            if best.map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, pk));
            }
        }
    }
    best.map(|b| b.1)
}

struct Options {
    quick: bool,
    seconds: Option<f32>,
    at: Option<(V3, f32)>,
    screen: Option<String>,
    keeper: Option<(V3, bool)>,
    host: Option<String>,
    join: Option<String>,
    name: Option<String>,
    /// How you look, as the eight digits the others are sent.
    look: Option<person::Look>,
    hub: String,
    day: u8,
    light: bool,
    pitch: f32,
    seed: Option<u32>,
    flags: u32,
    hold: Option<u8>,
    nohud: bool,
    stay: bool,
    tour: Option<String>,
    freeze: bool,
    hide: Option<u8>,
    kneel: bool,
    /// A shot of him stopped: 1 felled, 2 reeling, 3 listening.
    kpose: u8,
    /// Make him show himself at a doorway now: 1 a hand, 2 a face.
    peek: u8,
    /// Doors to stand open for a shot.
    open_doors: Vec<usize>,
    tame: bool,
    /// The chalk map: pieces found, open on screen, and live for this long.
    pieces: u8,
    map: bool,
    map_live: f32,
    /// The dumbwaiter's car, placed (0 down .. 1 up).
    dumb: Option<f32>,
    /// The crypt's stone door, held aside.
    slab: bool,
    level: u8,
    /// quality=auto|low|medium|high for this run.
    quality: Option<u8>,
    open_mic: bool,
    say: Option<String>,
    /// For pictures: things placed by hand (kind, where).
    place: Vec<(String, V3)>,
    /// Stand-in people for pictures: where, facing, how they move
    /// (0 still, 1 walk, 2 run, 3 crouch), how they look.
    figures: Vec<(V3, f32, u8, person::Look, f32)>,
    /// The character screen's pose to start in.
    pose: u8,
    /// Say where every button and line of words is (for the layout probe).
    layout: bool,
    /// Open paused (for the layout probe).
    pause: bool,
    /// The address this copy was opened from (the tab tells it), for a
    /// link that opens straight into a house.
    link: Option<String>,
    /// With host=: open the house and wait in its lobby, not start.
    wait: bool,
    /// Log what this machine shows ten times a second, not once.
    synclog: bool,
    /// The network as it was before 2026-12-19 (10 Hz, no smoothing), to
    /// measure the difference.
    oldnet: bool,
    /// The house runs where it was opened and its opener hosts, as before
    /// 2026-12-20: to measure the difference.
    nobest: bool,
    /// Start on its own once this many are in the house (`start=4`).
    start_at: usize,
    /// For the proof: open and close this door every few seconds, and say
    /// how long until this machine sees it move (`poke=6`).
    poke: Option<u8>,
    /// For the proof: walk back and forth between two spots
    /// (`pace=x1,z1,x2,z2`).
    pace: Option<[f32; 4]>,
    /// Open on the story: from the start, or held still at one shot and
    /// so many seconds into it (`film=3@4.5`), for pictures.
    film: Option<(f32, bool)>,
    /// For checking a still up close: the camera there instead
    /// (`filmcam=x,y,z,yaw,pitch`).
    film_cam: Option<[f32; 5]>,
    /// Play the story when a house starts, as if this machine had never
    /// seen it (the proofs open a fresh tab each time, so they do anyway;
    /// `seenfilm` says it has been seen).
    seen_film: bool,
}

fn options() -> Options {
    let mut o = Options {
        quick: false,
        seconds: None,
        at: None,
        screen: None,
        keeper: None,
        host: None,
        join: None,
        name: None,
        look: None,
        hub: String::from(net::SERVER),
        day: 1,
        light: false,
        pitch: 0.0,
        seed: None,
        flags: 0,
        hold: None,
        nohud: false,
        stay: false,
        tour: None,
        freeze: false,
        hide: None,
        kneel: false,
        kpose: 0,
        peek: 0,
        open_doors: Vec::new(),
        tame: false,
        pieces: 0,
        map: false,
        map_live: 0.0,
        dumb: None,
        slab: false,
        level: 0,
        quality: None,
        open_mic: false,
        say: None,
        place: Vec::new(),
        figures: Vec::new(),
        pose: 0,
        layout: false,
        pause: false,
        link: None,
        wait: false,
        synclog: false,
        oldnet: false,
        nobest: false,
        start_at: 0,
        poke: None,
        pace: None,
        film: None,
        film_cam: None,
        seen_film: false,
    };
    let nums =
        |s: &str| -> Vec<f32> { s.split(',').filter_map(|x| x.trim().parse().ok()).collect() };
    for w in args::raw().split('\n') {
        let w = w.trim();
        match w {
            "quick" => o.quick = true,
            "light" => o.light = true,
            "nohud" => o.nohud = true,
            "stay" => o.stay = true,
            "wait" => o.wait = true,
            "synclog" => o.synclog = true,
            "oldnet" => o.oldnet = true,
            "nobest" => o.nobest = true,
            "film" => o.film = Some((0.0, false)),
            "seenfilm" => o.seen_film = true,
            "tour" => o.tour = Some(String::from("door")),
            "freeze" => o.freeze = true,
            "kneel" => o.kneel = true,
            "kpose=fall" => o.kpose = 1,
            "kpose=reel" => o.kpose = 2,
            "kpose=listen" => o.kpose = 3,
            "peek=hand" => o.peek = 1,
            "peek=face" => o.peek = 2,
            "tame" => o.tame = true,
            "map" => o.map = true,
            "slab" => o.slab = true,
            "openmic" => o.open_mic = true,
            "quality=auto" => o.quality = Some(0),
            "quality=low" => o.quality = Some(1),
            "quality=medium" => o.quality = Some(2),
            "quality=high" => o.quality = Some(3),
            _ => {}
        }
        if let Some(v) = w.strip_prefix("start=").and_then(|s| s.parse().ok()) {
            o.start_at = v;
        }
        if let Some(v) = w.strip_prefix("poke=").and_then(|s| s.parse().ok()) {
            o.poke = Some(v);
        }
        if let Some(v) = w.strip_prefix("pace=") {
            let n = nums(v);
            if n.len() == 4 {
                o.pace = Some([n[0], n[1], n[2], n[3]]);
            }
        }
        if let Some(v) = w.strip_prefix("seconds=").and_then(|s| s.parse().ok()) {
            o.seconds = Some(v);
        }
        if let Some(v) = w.strip_prefix("at=") {
            let n = nums(v);
            if n.len() >= 3 {
                o.at = Some((
                    v3(n[0], n[1], n[2]),
                    n.get(3).copied().unwrap_or(0.0).to_radians(),
                ));
            }
        }
        if let Some(v) = w.strip_prefix("pitch=").and_then(|s| s.parse::<f32>().ok()) {
            o.pitch = v.to_radians();
        }
        if let Some(v) = w.strip_prefix("keeper=") {
            let n = nums(v);
            if n.len() >= 3 {
                o.keeper = Some((v3(n[0], n[1], n[2]), v.ends_with("chase")));
            }
        }
        if let Some(v) = w.strip_prefix("filmcam=") {
            let n = nums(v);
            if n.len() == 5 {
                o.film_cam = Some([n[0], n[1], n[2], n[3], n[4]]);
            }
        }
        if let Some(v) = w.strip_prefix("film=") {
            let mut it = v.split('@');
            let shot = it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(1);
            let into = it.next().and_then(|x| x.parse::<f32>().ok()).unwrap_or(4.0);
            let i = shot.clamp(1, film::SHOTS.len()) - 1;
            // Negative: that long before the shot's end.
            let hold = film::SHOTS[i].hold;
            let into = if into < 0.0 { hold + into } else { into };
            o.film = Some((film::start_of(i) + into.clamp(0.0, hold - 0.01), true));
        }
        if let Some(v) = w.strip_prefix("open=") {
            o.open_doors = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        }
        if let Some(v) = w.strip_prefix("screen=") {
            o.screen = Some(String::from(v));
        }
        if let Some(v) = w.strip_prefix("host=") {
            o.host = Some(String::from(v).to_ascii_lowercase());
        }
        if let Some(v) = w.strip_prefix("krate-link=") {
            if v.starts_with("https://") || v.starts_with("http://") {
                o.link = Some(String::from(v));
            }
        }
        if let Some(v) = w.strip_prefix("join=") {
            o.join = Some(String::from(v).to_ascii_lowercase());
        }
        if let Some(v) = w.strip_prefix("name=") {
            o.name = Some(String::from(v).to_ascii_uppercase());
        }
        if let Some(v) = w.strip_prefix("look=") {
            o.look = person::Look::parse(&v.to_ascii_uppercase());
        }
        if let Some(v) = w.strip_prefix("hub=") {
            o.hub = String::from(v);
        }
        if let Some(v) = w.strip_prefix("day=").and_then(|s| s.parse::<u8>().ok()) {
            o.day = v.clamp(1, 5);
        }
        if let Some(v) = w.strip_prefix("seed=").and_then(|s| s.parse().ok()) {
            o.seed = Some(v);
        }
        if let Some(v) = w.strip_prefix("flags=").and_then(|s| s.parse().ok()) {
            o.flags = v;
        }
        if let Some(v) = w.strip_prefix("pieces=").and_then(|s| s.parse().ok()) {
            o.pieces = v;
        }
        if let Some(v) = w.strip_prefix("maplive=").and_then(|s| s.parse().ok()) {
            o.map_live = v;
        }
        if let Some(v) = w.strip_prefix("dumb=").and_then(|s| s.parse().ok()) {
            o.dumb = Some(v);
        }
        if let Some(v) = w.strip_prefix("tour=") {
            o.tour = Some(String::from(v));
        }
        for kind in ["pale", "trap", "glass", "glimpse"] {
            if let Some(v) = w.strip_prefix(kind).and_then(|r| r.strip_prefix('=')) {
                let n = nums(v);
                if n.len() >= 3 {
                    o.place.push((String::from(kind), v3(n[0], n[1], n[2])));
                }
            }
        }
        if let Some(v) = w.strip_prefix("figure=") {
            let p: Vec<&str> = v.split(',').collect();
            let n: Vec<f32> = p.iter().take(5).filter_map(|x| x.parse().ok()).collect();
            if n.len() == 5 {
                let look = p
                    .get(5)
                    .and_then(|t| person::Look::parse(&t.to_ascii_uppercase()))
                    .unwrap_or(person::Look::DEFAULT);
                o.figures.push((
                    v3(n[0], n[1], n[2]),
                    n[3].to_radians(),
                    // 10 more: holding a lit torch.
                    (n[4] as u8).min(17),
                    look,
                    // Where they look, up or down, in degrees.
                    p.get(6)
                        .and_then(|x| x.parse::<f32>().ok())
                        .unwrap_or(0.0)
                        .to_radians(),
                ));
            }
        }
        if w == "layout" {
            o.layout = true;
        }
        if w == "pause" {
            o.pause = true;
        }
        if let Some(v) = w.strip_prefix("pose=").and_then(|s| s.parse::<u8>().ok()) {
            o.pose = v.min(3);
        }
        if let Some(v) = w.strip_prefix("say=") {
            o.say = Some(v.replace('_', " "));
        }
        if let Some(v) = w
            .strip_prefix("difficulty=")
            .and_then(|s| s.parse::<u8>().ok())
        {
            o.level = v.min(2);
        }
        if let Some(v) = w.strip_prefix("hide=").and_then(|s| s.parse::<u8>().ok()) {
            o.hide = Some(v);
        }
        if let Some(v) = w.strip_prefix("hold=").and_then(|s| s.parse::<u8>().ok()) {
            o.hold = Some(v);
        }
    }
    o
}

// ---- settings ------------------------------------------------------------------------

/// How much the house costs to draw, lowest first: the pixels it is drawn
/// at, bloom, the torch's shadows, how many lamps light it.
const LEVELS: [(f32, bool, bool, usize); 5] = [
    (300_000.0, false, false, 6),
    (550_000.0, false, true, 10),
    (850_000.0, true, true, 16),
    (1_300_000.0, true, true, 24),
    (1_900_000.0, true, true, 24),
];
const LEVEL_NAMES: [&str; 5] = ["lowest", "low", "medium", "high", "highest"];

/// Quality: fixed, or Auto -- which watches the frame rate, steps down
/// when frames are missed for a while and back up when there is room, and
/// bars a level that failed for a short while so it does not flicker
/// between two.
///
/// One slow stretch must never cost the rest of the night (K-1444): a
/// single long frame (loading a room, the keyboard coming up, the app
/// coming back from the background) is a hitch and is not counted; a level
/// steps down only after two slow windows in a row; and a failed level is
/// barred for 10 s, 20 s, then at most 40 s, after which Auto tries it
/// again if the frames have room.
///
/// A level that slips within its first seconds was caught by the same slow
/// spell as the one above it, so it is barred only briefly and does not
/// count as a miss; and a minute with no slow window forgets the misses
/// (K-1482). Otherwise one pulled-down notification shade or a warm phone
/// pinned the game at its blurriest for well over a minute.
struct Quality {
    auto: bool,
    level: usize,
    window_t: f32,
    window_frames: u32,
    since_change: f32,
    good_windows: u32,
    slow_windows: u32,
    /// The lowest level that missed frames, and how long it stays barred.
    ceiling: usize,
    ceiling_t: f32,
    misses: u32,
    /// Seconds since the last slow window.
    calm: f32,
    pub changes: u32,
}

/// A frame longer than this is a hitch, not the level's cost.
const HITCH_SECS: f32 = 0.25;

impl Quality {
    fn new(setting: u8, touch: bool) -> Quality {
        let mut q = Quality {
            auto: true,
            level: 2,
            window_t: 0.0,
            window_frames: 0,
            since_change: -2.0,
            good_windows: 0,
            slow_windows: 0,
            ceiling: LEVELS.len(),
            ceiling_t: 0.0,
            misses: 0,
            calm: 0.0,
            changes: 0,
        };
        q.choose(setting, touch);
        q
    }

    fn choose(&mut self, setting: u8, touch: bool) {
        self.auto = setting == 0;
        self.level = match setting {
            1 => 0,
            2 => 2,
            3 => 4,
            // Auto starts where a phone or a computer usually can.
            _ => {
                if touch {
                    2
                } else {
                    4
                }
            }
        };
        self.since_change = -2.0;
        self.ceiling = LEVELS.len();
        self.ceiling_t = 0.0;
        self.misses = 0;
        self.calm = 0.0;
        self.good_windows = 0;
        self.slow_windows = 0;
    }

    /// One frame drawn, `secs` after the last. Returns true when the level
    /// changed.
    fn tick(&mut self, secs: f32) -> bool {
        if !self.auto {
            return false;
        }
        if self.ceiling_t > 0.0 {
            self.ceiling_t -= secs;
            if self.ceiling_t <= 0.0 {
                self.ceiling = LEVELS.len();
            }
        }
        // A hitch says nothing about what this level costs: leave it out of
        // the window entirely.
        if secs > HITCH_SECS {
            return false;
        }
        self.since_change += secs;
        // The first seconds after a change (and the start) settle.
        if self.since_change < 0.0 {
            return false;
        }
        self.window_t += secs;
        self.window_frames += 1;
        if self.window_t < 1.5 {
            return false;
        }
        let fps = self.window_frames as f32 / self.window_t;
        self.window_t = 0.0;
        self.window_frames = 0;
        if fps < 50.0 && self.level > 0 {
            self.good_windows = 0;
            self.slow_windows += 1;
            self.calm = 0.0;
            // Far off steps at once, so a slow phone settles fast; just
            // under waits for a second slow window before giving up a level.
            if fps >= 30.0 && self.slow_windows < 2 {
                return false;
            }
            let down = if fps < 30.0 && self.level > 1 { 2 } else { 1 };
            // A level that had settled failed on its own; one that slipped
            // right after a step down was the same spell.
            let settled = self.since_change > 6.0;
            self.ceiling = self.level;
            self.ceiling_t = if settled {
                10.0 * (1u32 << self.misses.min(2)) as f32
            } else {
                4.0
            };
            if settled {
                self.misses += 1;
            }
            self.level -= down;
            self.since_change = -1.0;
            self.slow_windows = 0;
            self.changes += 1;
            return true;
        }
        self.slow_windows = 0;
        self.calm += 1.5;
        if self.calm >= 60.0 {
            self.misses = 0;
        }
        if fps >= 57.0 {
            self.good_windows += 1;
        } else {
            self.good_windows = 0;
        }
        if self.good_windows >= 4 && self.level + 1 < self.ceiling.min(LEVELS.len()) {
            self.level += 1;
            self.since_change = -1.0;
            self.good_windows = 0;
            self.changes += 1;
            return true;
        }
        false
    }
}

#[derive(Clone)]
struct Settings {
    look: f32,
    volume: f32,
    /// How loud the other players' voices are, 0..1.
    voices: f32,
    /// 0 auto, 1 low, 2 medium, 3 high.
    quality: u8,
    invert: bool,
    bright: f32,
    name: String,
    /// Voices: false is hold V (or the TALK button) to talk.
    open_mic: bool,
    /// How you look to the others; kept apart from the rest.
    figure: person::Look,
}

impl Settings {
    fn load() -> Settings {
        let mut s = Settings {
            look: 1.0,
            volume: 0.8,
            voices: 1.0,
            quality: 0,
            invert: false,
            bright: 1.0,
            name: String::new(),
            open_mic: false,
            figure: person::Look::DEFAULT,
        };
        // The first open picks a look at random (and keeps it), so two
        // friends new to the house do not arrive as twins.
        match kv::get("look") {
            Ok(Some(b)) => {
                if let Some(l) = core::str::from_utf8(&b).ok().and_then(person::Look::parse) {
                    s.figure = l;
                }
            }
            _ => {
                s.figure = person::Look::random(clock::monotonic_nanos());
                let _ = kv::set("look", s.figure.token().as_bytes());
            }
        }
        if let Ok(Some(b)) = kv::get("settings") {
            if let Ok(t) = core::str::from_utf8(&b) {
                let p: Vec<&str> = t.split('|').collect();
                if p.len() >= 6 {
                    s.look = p[0].parse().unwrap_or(1.0);
                    s.volume = p[1].parse().unwrap_or(0.8);
                    // Older saves held a line count here: they start on Auto.
                    s.quality = p[2]
                        .strip_prefix('q')
                        .and_then(|q| q.parse().ok())
                        .unwrap_or(0)
                        .min(3);
                    s.invert = p[3] == "1";
                    s.bright = p[4].parse().unwrap_or(1.0);
                    // A name from before the first-run question (or the old
                    // GUEST) means the question is still to be asked.
                    if !p[5].is_empty() && p[5] != "GUEST" {
                        s.name = clean_name(p[5]);
                    }
                    s.open_mic = p.get(6) == Some(&"1");
                    s.voices = p.get(7).and_then(|v| v.parse().ok()).unwrap_or(1.0);
                }
            }
        }
        s
    }
    fn save(&self) -> bool {
        let t = format!(
            "{:.2}|{:.2}|{}|{}|{:.2}|{}|{}|{:.2}",
            self.look,
            self.volume,
            format!("q{}", self.quality),
            if self.invert { 1 } else { 0 },
            self.bright,
            self.name,
            if self.open_mic { 1 } else { 0 },
            self.voices
        );
        kv::set("settings", t.as_bytes()).is_ok()
    }
    fn save_look(&self) -> bool {
        kv::set("look", self.figure.token().as_bytes()).is_ok()
    }
    fn quality_name(&self) -> &'static str {
        ["AUTO", "LOW", "MEDIUM", "HIGH"][self.quality.min(3) as usize]
    }
}

// ---- the person playing ----------------------------------------------------------------

struct Me {
    pos: V3,
    vy: f32,
    yaw: f32,
    pitch: f32,
    crouch: bool,
    crouch_k: f32,
    run: bool,
    stamina: f32,
    light: bool,
    battery: f32,
    hidden: Option<u8>,
    hide_look: f32,
    bob: f32,
    step_acc: f32,
    creak_on: Option<usize>,
    caught: Option<f32>,
    wake: f32,
    reading: Option<u8>,
    /// The number pad open: which lock (PAD_KEYPAD, PAD_SAFE, PAD_GATE)
    /// and the digits so far.
    pad: Option<(u8, String)>,
    pad_said: Option<(bool, f32)>,
    /// When this person last played a piano key (the app's clock).
    played_at: f32,
    /// The chalk map open.
    map: bool,
    escaped: Option<bool>,
}

impl Me {
    fn new(p: u8) -> Me {
        let (pos, yaw) = wake_point(p);
        Me {
            pos,
            vy: 0.0,
            yaw,
            pitch: -0.1,
            crouch: false,
            crouch_k: 0.0,
            run: false,
            stamina: 1.0,
            light: false,
            battery: 1.0,
            hidden: None,
            hide_look: 0.0,
            bob: 0.0,
            step_acc: 0.0,
            creak_on: None,
            caught: None,
            wake: 4.0,
            reading: None,
            pad: None,
            pad_said: None,
            played_at: -99.0,
            map: false,
            escaped: None,
        }
    }
    fn eye(&self, house: &House) -> (V3, f32, f32) {
        if let Some(h) = self.hidden {
            let hd = house.hides[h as usize];
            return (
                hd.eye,
                hd.yaw + self.hide_look,
                self.pitch.clamp(-0.35, 0.3),
            );
        }
        let h = lerp(1.6, 0.95, self.crouch_k);
        let bob = (self.bob * 2.0).sin().abs() * 0.035;
        (self.pos.add(v3(0.0, h + bob, 0.0)), self.yaw, self.pitch)
    }
}

// ---- touch --------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Finger {
    Stick(f32, f32),
    Look,
    Button(u32),
    Tap,
}

struct Touch {
    seen: bool,
    fingers: Vec<(u64, Finger, (f32, f32), (f32, f32))>,
    stick: (f32, f32),
    look: (f32, f32),
    pressed: Vec<u32>,
    held: Vec<u32>,
    taps: Vec<(f32, f32)>,
    online: bool,
    /// Where each button is this frame: (id, x, y, radius, label), pixels.
    spots: Vec<(u32, f32, f32, f32, &'static str)>,
    /// What the notch and the home bar cover: top, right, bottom, left, pixels.
    safe: [f32; 4],
    /// The walking stick's reach, pixels: sized in points like the buttons.
    stick_r: f32,
    /// Each finger seen lately: id, where it landed, where it was last,
    /// and when (seconds). A finger is the pointer too, so a host sends a
    /// tap also as a pointer press, where it landed or where it lifted
    /// and not always in the frame the finger goes: that press is the same
    /// tap, already counted when the finger lifts.
    recent: Vec<(u64, (f32, f32), (f32, f32), f64)>,
}

// Touch buttons, as fractions of the screen and of its height.
const T_USE: u32 = 1;
const T_TORCH: u32 = 2;
const T_CROUCH: u32 = 3;
const T_RUN: u32 = 4;
const T_DROP: u32 = 5;
const T_THROW: u32 = 6;
const T_PAUSE: u32 = 7;
const T_TALK: u32 = 8;
const T_CHAT: u32 = 9;
const T_WHO: u32 = 10;
const T_MAP: u32 = 11;
/// The buttons for two thumbs, sized in points so a thumb finds them on
/// any phone (48 to 72 points across, USE bigger), kept inside the part of
/// the screen the notch and the home bar leave, and clear of the words in
/// the corners. The left half is the walking stick.
fn touch_layout(
    w: f32,
    h: f32,
    density: f32,
    safe: [f32; 4],
) -> Vec<(u32, f32, f32, f32, &'static str)> {
    let [top, right, bottom, left] = safe;
    let hp = h / density;
    let s = clamp(hp.min(w / density) * 0.085, 24.0, 36.0) * density;
    let rx = w - right - s * 0.4;
    let row = top + s * 3.6;
    // The right thumb's buttons as (across from the edge, up or down from
    // the middle, size), in button sizes. Held upright the screen is
    // narrow and tall, so they stand in two columns; on its side they fan
    // round USE.
    let g = 2.7;
    let upright = h > w * 1.15;
    let cluster: [(u32, f32, f32, f32, &'static str); 7] = if upright {
        [
            (T_CROUCH, 1.45, -1.5 * g, 1.0, "DUCK"),
            (T_DROP, 1.45 + g, -1.5 * g, 0.85, "DROP"),
            (T_USE, 1.45, -0.5 * g, 1.35, "USE"),
            (T_TORCH, 1.45 + g, -0.5 * g, 1.0, "TORCH"),
            (T_RUN, 1.45, 0.5 * g, 1.0, "RUN"),
            (T_THROW, 1.45 + g, 0.5 * g, 0.85, "THROW"),
            (T_TALK, 1.45 + g, 1.5 * g, 1.0, "TALK"),
        ]
    } else {
        [
            (T_USE, 1.7, 0.0, 1.35, "USE"),
            (T_RUN, 4.5, 1.15, 1.0, "RUN"),
            (T_TORCH, 4.4, -1.35, 1.0, "TORCH"),
            (T_CROUCH, 1.3, -2.75, 1.0, "DUCK"),
            (T_DROP, 3.9, -3.85, 0.85, "DROP"),
            (T_THROW, 6.6, -2.3, 0.85, "THROW"),
            (T_TALK, 6.9, 1.0, 1.0, "TALK"),
        ]
    };
    // No two closer than a thumb, about 12 mm centre to centre (72 points):
    // on a small screen the fan opens out rather than the buttons touching.
    let mut near = f32::MAX;
    for (i, a) in cluster.iter().enumerate() {
        for b2 in &cluster[i + 1..] {
            near = near.min(((a.1 - b2.1).powi(2) + (a.2 - b2.2).powi(2)).sqrt());
        }
    }
    let k = (72.0 * density / (near * s)).max(1.0);
    let up = cluster
        .iter()
        .map(|c| c.2 * k - c.3)
        .fold(f32::MAX, f32::min);
    let down = cluster
        .iter()
        .map(|c| c.2 * k + c.3)
        .fold(f32::MIN, f32::max);
    // Upright, the row along the top reaches across over them, so they
    // stand below it; on its side they keep below the words at the top.
    let lowest = if upright {
        row + s * 1.6
    } else {
        top + s * 1.5
    } - up * s;
    let cy = clamp(
        h * 0.58,
        lowest,
        (h - bottom - s * 2.2 - down * s).max(lowest),
    );
    let mut out: Vec<(u32, f32, f32, f32, &'static str)> = cluster
        .iter()
        .map(|&(id, x, y, r, name)| (id, rx - x * k * s, cy + y * k * s, s * r, name))
        .collect();
    let step = (s * 2.0).max(72.0 * density);
    out.extend([
        (T_PAUSE, left + s * 1.2, row, s * 0.8, "II"),
        (T_CHAT, left + s * 1.2 + step, row, s * 0.8, "CHAT"),
        (T_WHO, left + s * 1.2 + step * 2.0, row, s * 0.8, "WHO"),
        (T_MAP, left + s * 1.2 + step * 3.0, row, s * 0.8, "MAP"),
    ]);
    out
}

/// The touch buttons that mean something now (talk and chat only online).
fn touch_shown(id: u32, online: bool) -> bool {
    online || (id != T_TALK && id != T_CHAT && id != T_WHO)
}

impl Touch {
    /// Remember every finger down now, for [`Touch::is_finger`].
    fn note(&mut self, now: &[(u64, f32, f32)], wall: f64) {
        self.recent.retain(|f| wall - f.3 < 0.6);
        for &(id, x, y) in now {
            match self.recent.iter_mut().find(|f| f.0 == id) {
                Some(f) => {
                    f.2 = (x, y);
                    f.3 = wall;
                }
                None => self.recent.push((id, (x, y), (x, y), wall)),
            }
        }
    }

    /// Whether a pointer press at (x, y) is a finger seen lately, where it
    /// landed or where it was last: within `near` pixels.
    fn is_finger(&self, x: f32, y: f32, near: f32) -> bool {
        let close = |p: (f32, f32)| (p.0 - x).abs() <= near && (p.1 - y).abs() <= near;
        self.recent.iter().any(|f| close(f.1) || close(f.2))
    }

    fn update(&mut self, now: &[(u64, f32, f32)], w: f32, h: f32, playing: bool) {
        self.pressed.clear();
        self.taps.clear();
        if !now.is_empty() {
            self.seen = true;
        }
        let mut i = 0;
        while i < self.fingers.len() {
            let (id, role, start, last) = self.fingers[i];
            if now.iter().any(|(n, _, _)| *n == id) {
                i += 1;
                continue;
            }
            self.fingers.remove(i);
            if role == Finger::Tap
                || (role == Finger::Look
                    && (last.0 - start.0).abs() + (last.1 - start.1).abs() < h * 0.02)
            {
                self.taps.push(start);
            }
        }
        self.look = (0.0, 0.0);
        for &(id, x, y) in now {
            if let Some(f) = self.fingers.iter_mut().find(|f| f.0 == id) {
                let (dx, dy) = (x - f.3 .0, y - f.3 .1);
                f.3 = (x, y);
                if matches!(f.1, Finger::Look | Finger::Button(_)) {
                    self.look.0 += dx;
                    self.look.1 += dy;
                }
                continue;
            }
            let role = if !playing {
                Finger::Tap
            } else if let Some(b) = self
                .spots
                .iter()
                .filter(|b| touch_shown(b.0, self.online))
                .find(|b| {
                    let (bx, by, r) = (b.1, b.2, b.3 * 1.2);
                    (x - bx) * (x - bx) + (y - by) * (y - by) <= r * r
                })
            {
                self.pressed.push(b.0);
                Finger::Button(b.0)
            } else if x < w * 0.45
                && y > self.safe[0] + h * 0.18
                && !self
                    .fingers
                    .iter()
                    .any(|f| matches!(f.1, Finger::Stick(..)))
            {
                Finger::Stick(x, y)
            } else {
                Finger::Look
            };
            self.fingers.push((id, role, (x, y), (x, y)));
        }
        self.held = self
            .fingers
            .iter()
            .filter_map(|f| {
                if let Finger::Button(b) = f.1 {
                    Some(b)
                } else {
                    None
                }
            })
            .collect();
        self.stick = (0.0, 0.0);
        for f in &self.fingers {
            if let Finger::Stick(cx, cy) = f.1 {
                let r = self.stick_r.max(h * 0.02);
                self.stick = (
                    clamp((f.3 .0 - cx) / r, -1.0, 1.0),
                    clamp((f.3 .1 - cy) / r, -1.0, 1.0),
                );
            }
        }
    }
}

// ---- screens -------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Screen {
    /// The first time: what the others should call you.
    Name,
    Title,
    Difficulty,
    Join,
    Lobby,
    HowTo,
    Settings,
    /// How you look: a turntable and a row per choice.
    Character,
    /// The story: stills from the house's past, before the first night (or
    /// again from the title).
    Film,
    Play,
    Won,
    Lost,
}

const B_SOLO: u32 = 10;
const B_CREATE: u32 = 11;
const B_JOIN: u32 = 12;
const B_HOWTO: u32 = 13;
const B_SETTINGS: u32 = 14;
const B_BACK: u32 = 15;
const B_START: u32 = 16;
const B_JOIN_GO: u32 = 17;
const B_NAME_OK: u32 = 55;
const B_RESUME: u32 = 18;
const B_QUIT: u32 = 19;
const B_AGAIN: u32 = 20;
const B_LOOK_DOWN: u32 = 21;
const B_LOOK_UP: u32 = 22;
const B_VOL_DOWN: u32 = 23;
const B_VOL_UP: u32 = 24;
const B_PIXELS: u32 = 25;
const B_INVERT: u32 = 26;
const B_BRIGHT_DOWN: u32 = 27;
const B_BRIGHT_UP: u32 = 28;
const B_NAME: u32 = 29;
const B_PAUSE_SETTINGS: u32 = 30;
const B_PAD: u32 = 100;
const B_NORMAL: u32 = 40;
const B_HARD: u32 = 41;
const B_NIGHTMARE: u32 = 42;
const B_LEVEL: u32 = 43;
const B_MIC: u32 = 44;
/// B_MUTE + player number.
const B_MUTE: u32 = 50;
const B_COPY_CODE: u32 = 51;
const B_VOICE_DOWN: u32 = 53;
const B_VOICE_UP: u32 = 54;
const B_COPY_LINK: u32 = 52;
const B_CHARACTER: u32 = 56;
/// Each row of the character screen: 60 + 2 * row steps back, one more
/// steps on.
const B_LOOK_ROW: u32 = 60;
const B_CHAR_POSE: u32 = 76;
const B_CHAR_RANDOM: u32 = 77;
const B_STORY: u32 = 78;
/// The body row came after the others had their numbers.
const B_BODY_ROW: u32 = 80;

/// A look row's two buttons (back, forward).
fn look_row_id(row: usize) -> u32 {
    if row < 8 {
        B_LOOK_ROW + 2 * row as u32
    } else {
        B_BODY_ROW
    }
}

/// The order the rows are shown in: the body first.
const LOOK_ORDER: [usize; 9] = [8, 0, 1, 2, 3, 4, 5, 6, 7];

const LEVEL_WORDS: [&str; 3] = [
    "FIVE DAYS. HE LEARNS AS YOU GO. FOR A FIRST TIME.",
    "FASTER, SHARPER EARS, TRAPS FROM THE FIRST DAY, TWO BATTERIES.",
    "ONE NIGHT. ONE BATTERY. NO WARNINGS. HE IS QUICKER STILL.",
];

const HOWTO: &str = "YOU WAKE IN A HOUSE THAT IS NOT YOURS. SOMETHING KEEPS IT.\nTHE FRONT DOOR HAS FOUR LOCKS. FIND WHAT OPENS THEM, OR ANOTHER WAY.\n\nHE HEARS RUNNING, DOORS, DROPPED THINGS, LOOSE BOARDS AND GLASS.\nHE SEES YOUR TORCH. HE LEARNS: WHERE YOU HID, DOORS YOU LEFT OPEN,\nWHAT YOU WENT FOR. EACH DAY HE LEAVES TRAPS. CROUCH, LOOK DOWN.\n\nIN THE CELLAR SOMETHING ELSE MOVES WHEN NO LIGHT IS ON IT.\nKEEP YOUR TORCH ON IT. BATTERIES ARE FEW.";

/// What a line of chat may hold: the letters the house's font can draw,
/// no control characters, at most 80 of them.
/// A name: chat's letters, without its punctuation, at most 12.
fn clean_name(s: &str) -> String {
    let mut out = String::new();
    for c in clean_chat(s).chars() {
        if c.is_ascii_alphanumeric() || c == ' ' {
            out.push(c);
        }
    }
    out.trim()
        .chars()
        .take(12)
        .collect::<String>()
        .trim()
        .into()
}

fn clean_chat(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if out.chars().count() >= 80 {
            break;
        }
        let c = c.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() || " .,:-!?/+()=".contains(c) {
            out.push(c);
        }
    }
    String::from(out.trim())
}

fn rand_code(seed: u64) -> String {
    let letters = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut r = Rng::new((seed as u32) ^ ((seed >> 32) as u32) ^ 0x9e37_79b9);
    let mut s = String::new();
    for _ in 0..5 {
        s.push(letters[r.below(letters.len())] as char);
    }
    s
}

// ---- lamps ---------------------------------------------------------------------------

fn lamp_level(i: usize, l: &Lamp, g: &Game, t: f32, dead_at: f32, keeper: V3) -> f32 {
    let h = |k: f32| hash2((t * k) as i32, i as i32 * 31, 77);
    let mut v = match l.kind {
        LampKind::Steady => 0.95 + 0.05 * h(20.0),
        LampKind::Flicker => {
            if h(9.0) < 0.06 {
                0.15
            } else {
                0.8 + 0.2 * (t * 1.3 + i as f32).sin()
            }
        }
        LampKind::Fire => 0.7 + 0.3 * h(12.0),
        LampKind::Dying => {
            if g.has(F_LAMP_DEAD) {
                let since = t - dead_at;
                if since < 2.6 {
                    if h(18.0) < 0.5 {
                        0.05
                    } else {
                        1.0
                    }
                } else {
                    0.0
                }
            } else {
                0.9 + 0.1 * h(15.0)
            }
        }
        LampKind::Power => {
            if g.has(F_POWER) {
                if h(6.0) < 0.03 {
                    0.4
                } else {
                    1.0
                }
            } else {
                0.0
            }
        }
        LampKind::Moon => 1.0,
        LampKind::Porch => {
            if g.door_open.first().copied().unwrap_or(0.0) > 0.05 {
                1.0
            } else {
                0.0
            }
        }
    };
    if g.haunt.flicker > 0.0 && l.room == g.haunt.flicker_room && l.kind != LampKind::Moon {
        v *= if h(16.0) < 0.55 { 0.0 } else { 1.2 };
    }
    // Lamps near him falter.
    let d = l.pos.sub(keeper).len();
    if d < 4.5 && l.kind != LampKind::Moon && h(14.0) < (1.0 - d / 4.5) * 0.7 {
        v *= 0.1;
    }
    v
}

// ---- the app -------------------------------------------------------------------------

struct App {
    house: House,
    game: Game,
    me: Me,
    net: Net,
    screen: Screen,
    paused: bool,
    settings: Settings,
    sound: Option<Sound>,
    time: f32,
    last_ev: u32,
    seq: u32,
    send_p: f32,
    send_s: f32,
    started: bool,
    joined_once: bool,
    toast: Option<(String, f32)>,
    dead_at: f32,
    /// How far out under the sky the eye is (0 indoors, 1 in the grounds),
    /// eased so the air changes over a step or two.
    outdoor: f32,
    keeper_step: f32,
    breath_t: f32,
    heart_t: f32,
    tick_t: f32,
    hum_t: f32,
    settle_t: f32,
    /// Seconds since your heart last beat (for the screen's pulse).
    beat_t: f32,
    /// Alone at a computer with the pointer free: the house waits.
    waiting_click: bool,
    /// The difficulty the next house starts at.
    level: u8,
    /// Your microphone, and the others' voices.
    mic: talk::Mic,
    speaking_t: [f32; 5],
    voice_pos: [V3; 5],
    muted: [bool; 5],
    voice_rx: [u32; 5],
    voice_log_t: f32,
    talk_noise_t: f32,
    mic_told: bool,
    /// Text in the house: (player, name, words, when).
    chat: Vec<(u8, String, String, f32)>,
    chat_open: bool,
    chat_text: String,
    chat_sent: Vec<f32>,
    chat_heard: [Vec<f32>; 5],
    kstate_was: u8,
    /// The last code typed had no house behind it.
    join_refused: bool,
    /// Which copy button was pressed and when (seconds), to say COPIED.
    copied: Option<(u32, f64, bool)>,
    /// This machine's clock, seconds, this frame; and what the others said,
    /// to draw them smoothly 100 ms behind (players, him, the pale thing).
    wall: f64,
    tracks: [Track; 4],
    ktrack: Track,
    ptrack: Track,
    /// The host's clock the Keeper shown here stands for (for the proof).
    k_host_t: f32,
    sync_log_t: f32,
    k_prev: V3,
    k_jump: f32,
    p_prev: [V3; 4],
    p_jump: [f32; 4],
    /// The roster: held open with Tab, or toggled with WHO on a phone.
    roster_open: bool,
    roster_shown: bool,
    at_applied: u32,
    /// The tour's own legs want to run.
    bot_run: bool,
    /// A shape at the edge of the torch, there and gone (yours alone).
    glimpse: Option<(V3, f32, f32, f32)>,
    glimpse_t: f32,
    /// Him in pieces at a doorway: a hand round the frame or half a face.
    peek: Option<Peek>,
    peek_done: bool,
    /// Someone came in and has not told us their name yet: since when.
    greet: [f32; 5],
    /// A flare just fired: a white flash fading over a moment.
    flash: f32,
    scuttle_t: f32,
    trapped_seen: bool,
    /// Sounds waiting to be played: (when, sound, where, gain, reach).
    later: Vec<(f32, usize, V3, f32, f32)>,
    fear: f32,
    silence: f32,
    others_step: [f32; 4],
    others_last: [V3; 4],
    day_card: f32,
    join_code: String,
    name_edit: bool,
    /// The name before Settings started changing it, kept if it is cleared.
    name_before: String,
    /// The character screen: which way the figure faces, how it moves.
    char_spin: f32,
    char_pose: u8,
    char_phase: f32,
    char_told: bool,
    /// What is being typed on the first-run name screen.
    name_typing: String,
    /// Where to go once the first-run name is given: host or join a code.
    after_name: Option<(bool, String)>,
    host_was: u8,
    /// Play asked for and the hub choosing the host: the house to build
    /// once it does (seed, difficulty, play the story, when asked).
    go: Option<(u32, u8, bool, f32)>,
    /// For the proof: the round trip to the host, the door pokes, the pace.
    q_t: f32,
    poke_t: f32,
    poke_wait: Option<(usize, bool, f64)>,
    pace_leg: bool,
    out_saw_power: bool,
    started_at: f32,
    caught_count: u32,
    win_how: String,
    stats_line: String,
    first_snapshot: bool,
    solo: bool,
    /// The story: seconds in as shown here, whether it was asked for from
    /// the title (nothing waits on it), held still (for pictures), over for
    /// this house, and the last time its sounds were cued.
    film_t: f32,
    film_replay: bool,
    film_hold: bool,
    film_done: bool,
    film_cued: f32,
    film_told: usize,
    /// This machine has seen the story; the others' word on it.
    film_seen: bool,
    peer_new: [bool; 5],
}

impl App {
    fn new(seed: u32, settings: Settings, server: &str) -> App {
        let house = house::build();
        let game = Game::new(&house, seed);
        App {
            house,
            game,
            me: Me::new(1),
            net: Net::new(server),
            screen: Screen::Title,
            paused: false,
            settings,
            sound: None,
            time: 0.0,
            last_ev: 0,
            seq: 0,
            send_p: 0.0,
            send_s: 0.0,
            started: false,
            joined_once: false,
            toast: None,
            dead_at: -100.0,
            outdoor: 0.0,
            keeper_step: 0.0,
            breath_t: 0.0,
            heart_t: 0.0,
            tick_t: 0.0,
            hum_t: 6.0,
            settle_t: 9.0,
            beat_t: 9.0,
            waiting_click: false,
            level: 0,
            mic: talk::Mic::new(),
            speaking_t: [-100.0; 5],
            voice_pos: [v3(0.0, 0.0, 0.0); 5],
            muted: [false; 5],
            voice_rx: [0; 5],
            voice_log_t: 0.0,
            talk_noise_t: 0.0,
            mic_told: false,
            chat: Vec::new(),
            chat_open: false,
            chat_text: String::new(),
            chat_sent: Vec::new(),
            chat_heard: Default::default(),
            kstate_was: 0,
            join_refused: false,
            copied: None,
            wall: 0.0,
            tracks: Default::default(),
            ktrack: Track::default(),
            ptrack: Track::default(),
            k_host_t: 0.0,
            sync_log_t: 0.0,
            k_prev: v3(0.0, 0.0, 0.0),
            k_jump: 0.0,
            p_prev: [v3(0.0, 0.0, 0.0); 4],
            p_jump: [0.0; 4],
            roster_open: false,
            roster_shown: false,
            at_applied: 0,
            bot_run: false,
            glimpse: None,
            glimpse_t: 50.0,
            peek: None,
            peek_done: false,
            greet: [0.0; 5],
            flash: 0.0,
            scuttle_t: 0.0,
            trapped_seen: false,
            later: Vec::new(),
            fear: 0.0,
            silence: 0.0,
            others_step: [0.0; 4],
            others_last: [v3(0.0, 0.0, 0.0); 4],
            day_card: 0.0,
            join_code: String::new(),
            name_edit: false,
            name_before: String::new(),
            char_spin: 0.4,
            char_pose: 0,
            char_phase: 0.0,
            char_told: false,
            name_typing: String::new(),
            after_name: None,
            host_was: 1,
            go: None,
            q_t: 0.0,
            poke_t: 0.0,
            poke_wait: None,
            pace_leg: false,
            out_saw_power: false,
            started_at: 0.0,
            caught_count: 0,
            win_how: String::new(),
            stats_line: String::new(),
            first_snapshot: true,
            solo: true,
            film_t: 0.0,
            film_replay: false,
            film_hold: false,
            film_done: false,
            film_cued: -1.0,
            film_told: usize::MAX,
            film_seen: matches!(kv::get("intro"), Ok(Some(_))),
            peer_new: [false; 5],
        }
    }

    /// A house has just started here as its host: the story first, if this
    /// machine or anyone in the house has not seen it.
    fn maybe_film(&mut self) {
        let someone_new = (1..=4u8).any(|q| {
            q != self.me_n()
                && self.net.online()
                && self.net.present[q as usize]
                && self.peer_new[q as usize]
        });
        if !self.film_seen || someone_new {
            self.game.film = 0.0;
            self.film_t = 0.0;
            self.film_replay = false;
            self.film_done = false;
            self.film_cued = -1.0;
            self.screen = Screen::Film;
        }
    }

    /// The story is over here (played out, or skipped by anyone).
    fn film_over(&mut self) {
        self.film_done = true;
        self.film_told = usize::MAX;
        if !self.film_seen {
            self.film_seen = true;
            let _ = kv::set("intro", b"1");
        }
        if !self.film_replay {
            self.game.film = -1.0;
        }
        self.screen = if self.film_replay || !self.started {
            Screen::Title
        } else {
            Screen::Play
        };
        self.film_replay = false;
        self.film_hold = false;
    }

    fn me_n(&self) -> u8 {
        self.net.me
    }

    fn is_host(&self) -> bool {
        self.net.is_host()
    }

    fn say(&mut self, s: &str) {
        self.toast = Some((String::from(s), 3.0));
    }

    fn player_name(&self, p: u8) -> String {
        if p == self.me_n() {
            return self.settings.name.clone();
        }
        let n = &self.game.players[(p.clamp(1, 4) - 1) as usize].name;
        if n.is_empty() {
            format!("PLAYER {}", p)
        } else {
            n.clone()
        }
    }

    fn chat_line(&mut self, p: u8, words: &str) {
        let name = if p == 0 {
            String::new()
        } else {
            self.player_name(p)
        };
        self.chat.push((p, name, String::from(words), self.time));
        if self.chat.len() > 8 {
            self.chat.remove(0);
        }
    }

    /// Send a line of chat: printable, short, and not more than three in
    /// five seconds.
    fn send_chat(&mut self, out: &OutputStream) {
        let words = clean_chat(&self.chat_text);
        self.chat_text.clear();
        if words.is_empty() {
            return;
        }
        let now = self.time;
        self.chat_sent.retain(|t| now - *t < 5.0);
        if self.chat_sent.len() >= 3 {
            self.say("SLOW DOWN: A FEW WORDS AT A TIME");
            return;
        }
        self.chat_sent.push(now);
        let me = self.me_n();
        self.net.send(&format!("M {} {}", me, words));
        line(out, &format!("chat:sent {}", words));
        self.chat_line(me, &words);
    }

    /// Start a fresh house (solo, or as the one who made it online).
    fn new_house(&mut self, seed: u32) {
        self.game = Game::new(&self.house, seed);
        self.game.set_difficulty(&self.house, self.level);
        self.me = Me::new(self.me_n());
        self.last_ev = 0;
        self.started = true;
        self.started_at = self.time;
        self.caught_count = 0;
        self.day_card = 5.0;
        self.dead_at = -100.0;
        self.first_snapshot = true;
        self.paused = false;
    }

    fn ear(&self) -> Ear {
        let (eye, yaw, _) = self.me.eye(&self.house);
        let f = look_dir(yaw, 0.0);
        Ear {
            pos: eye,
            right: v3(-f.z, 0.0, f.x),
            level: level_of(self.me.pos.y + 0.2),
        }
    }

    /// Ask the host to do something (or do it, being the host).
    fn act(&mut self, a: Act) {
        let me = self.me_n();
        if self.is_host() {
            self.game.act(&self.house, me, a);
            return;
        }
        let mut w = Wr(String::new());
        w.s("A");
        w.u(me as u32);
        match a {
            Act::Use(t) => {
                let (k, i) = t.encode();
                w.s("U");
                w.u(k as u32);
                w.u(i as u32);
            }
            Act::Drop(p) => {
                w.s("D");
                w.f(p.x);
                w.f(p.y);
                w.f(p.z);
            }
            Act::Throw(p, v) => {
                w.s("T");
                for x in [p.x, p.y, p.z, v.x, v.y, v.z] {
                    w.f(x);
                }
            }
            Act::Code(c) => {
                w.s("C");
                w.u(c as u32);
            }
            Act::SafeCode(c) => {
                w.s("F");
                w.u(c as u32);
            }
            Act::GateCode(c) => {
                w.s("G");
                w.u(c as u32);
            }
            Act::Clock(c) => {
                w.s("H");
                w.u(c as u32);
            }
            Act::Piano(c) => {
                w.s("P");
                w.u(c as u32);
            }
            Act::Battery => w.s("B"),
            Act::Skip => w.s("K"),
            Act::Fire(p, d) => {
                w.s("W");
                for x in [p.x, p.y, p.z, d.x, d.y, d.z] {
                    w.f(x);
                }
            }
            Act::Noise(p, l) => {
                w.s("N");
                w.f(p.x);
                w.f(p.y);
                w.f(p.z);
                w.f(l);
            }
        }
        self.net.send(&w.0);
    }

    fn noise(&mut self, pos: V3, loud: f32) {
        if loud > 0.0 {
            self.act(Act::Noise(pos, loud));
        }
    }

    fn on_peer(&mut self, text: &str, out: &OutputStream) {
        if let Some(rest) = text.strip_prefix("M ") {
            let mut it = rest.splitn(2, ' ');
            let p = it.next().and_then(|n| n.parse::<u8>().ok()).unwrap_or(0);
            let words = clean_chat(it.next().unwrap_or(""));
            if (1..=4).contains(&p) && p != self.me_n() && !words.is_empty() {
                let now = self.time;
                let heard = &mut self.chat_heard[p as usize];
                heard.retain(|t| now - *t < 5.0);
                if heard.len() < 5 {
                    heard.push(now);
                    line(
                        out,
                        &format!("chat:from {} {}: {}", p, self.player_name(p), words),
                    );
                    self.chat_line(p, &words);
                }
            }
            return;
        }
        let mut parts = text.split(' ');
        match parts.next() {
            Some("S") => {
                if self.is_host() && self.started {
                    return;
                }
                // The first word from a house: build the same house.
                let seed = parts
                    .nth(1)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let fresh_house = !self.started || seed != self.game.seed;
                if fresh_house {
                    self.go = None;
                    self.host_was = self.net.host();
                    self.film_done = false;
                    self.game = Game::new(&self.house, seed);
                    self.me = Me::new(self.me_n());
                    self.started = true;
                    self.started_at = self.time;
                    self.first_snapshot = true;
                    self.day_card = 5.0;
                    if matches!(self.screen, Screen::Lobby | Screen::Join | Screen::Title) {
                        self.screen = Screen::Play;
                        line(
                            out,
                            &format!("joined:house {} as player {}", self.net.code, self.me_n()),
                        );
                    }
                }
                let was_in = matches!(
                    self.screen,
                    Screen::Lobby | Screen::Join | Screen::Title | Screen::Play
                );
                if let Some((last, fresh)) = self.game.apply_snapshot(text, self.last_ev) {
                    // The house is still telling its story: watch it with them.
                    if fresh_house && was_in && self.game.film >= 0.0 && !self.film_done {
                        self.screen = Screen::Film;
                        self.film_replay = false;
                        self.film_t = self.game.film;
                        self.film_cued = self.film_t;
                        line(out, &format!("film:joined at {:.1}", self.film_t));
                    }
                    let (w, ht) = (self.wall, self.game.time);
                    let sent = if self.game.sent_at > 0.0 {
                        self.game.sent_at
                    } else {
                        w
                    };
                    let (kg, ky) = (self.game.keeper_goal(), self.game.keeper.yaw);
                    self.ktrack.push(w, sent, kg, ky, ht);
                    let (pg, py) = (self.game.pale_goal, self.game.pale.yaw);
                    self.ptrack.push(w, sent, pg, py, ht);
                    if self.first_snapshot {
                        self.first_snapshot = false;
                        if self.game.has(F_LAMP_DEAD) {
                            self.dead_at = -100.0;
                        }
                    } else {
                        for e in fresh {
                            self.on_event(e, out);
                        }
                    }
                    self.last_ev = last;
                }
            }
            Some("P") => {
                let mut r = Rd(text.split(' '));
                let _ = r.word();
                let Some(p) = r.u() else { return };
                if !(1..=4).contains(&p) || p as u8 == self.me_n() {
                    return;
                }
                let (Some(x), Some(y), Some(z), Some(yaw), Some(pitch), Some(bits), Some(hid)) =
                    (r.f(), r.f(), r.f(), r.f(), r.f(), r.u(), r.i())
                else {
                    return;
                };
                let name = r.word().unwrap_or("");
                // Their clock when they said it (older copies send none).
                let sent = r
                    .word()
                    .and_then(|w| w.parse::<f64>().ok())
                    .unwrap_or(self.wall);
                // How they look (older copies send none: told by seat).
                let look = r
                    .word()
                    .and_then(person::Look::parse)
                    .unwrap_or(person::Look::for_seat((p - 1) as usize));
                self.peer_new[p as usize] = r.word() == Some("n");
                self.tracks[(p - 1) as usize].push(self.wall, sent, v3(x, y, z), yaw, 0.0);
                let pl = &mut self.game.players[(p - 1) as usize];
                if !pl.present {
                    pl.shown = v3(x, y, z);
                }
                pl.present = true;
                pl.pos = v3(x, y, z);
                pl.yaw = yaw;
                pl.pitch = pitch;
                pl.light = bits & 1 != 0;
                pl.crouch = bits & 2 != 0;
                pl.run = bits & 4 != 0;
                pl.hidden = if hid >= 0 { Some(hid as u8) } else { None };
                pl.name = name.replace('_', " ");
                if pl.look != look {
                    pl.look = look;
                    line(out, &format!("look:player {} {}", p, look.token()));
                }
                let named = !pl.name.is_empty();
                let who = pl.name.clone();
                if named && self.greet[p as usize] > 0.0 {
                    self.greet[p as usize] = 0.0;
                    let words = format!("{} CAME INTO THE HOUSE", who);
                    line(out, &format!("chat:house {}", words));
                    self.chat_line(0, &words);
                }
            }
            Some("A") => {
                if !self.is_host() {
                    return;
                }
                let mut r = Rd(text.split(' '));
                let _ = r.word();
                let Some(p) = r.u() else { return };
                let p = p as u8;
                let a = match r.word() {
                    Some("U") => match (r.u(), r.u()) {
                        (Some(k), Some(i)) => Target::decode(k as u8, i as u8).map(Act::Use),
                        _ => None,
                    },
                    Some("D") => match (r.f(), r.f(), r.f()) {
                        (Some(x), Some(y), Some(z)) => Some(Act::Drop(v3(x, y, z))),
                        _ => None,
                    },
                    Some("T") => {
                        let v: Vec<f32> = (0..6).filter_map(|_| r.f()).collect();
                        if v.len() == 6 {
                            Some(Act::Throw(v3(v[0], v[1], v[2]), v3(v[3], v[4], v[5])))
                        } else {
                            None
                        }
                    }
                    Some("C") => r.u().map(|c| Act::Code(c as u16)),
                    Some("F") => r.u().map(|c| Act::SafeCode(c as u16)),
                    Some("G") => r.u().map(|c| Act::GateCode(c as u16)),
                    Some("H") => r.u().map(|c| Act::Clock(c as u16)),
                    Some("P") => r.u().map(|c| Act::Piano(c as u16)),
                    Some("B") => Some(Act::Battery),
                    Some("K") => Some(Act::Skip),
                    Some("W") => {
                        let v: Vec<f32> = (0..6).filter_map(|_| r.f()).collect();
                        if v.len() == 6 {
                            Some(Act::Fire(v3(v[0], v[1], v[2]), v3(v[3], v[4], v[5])))
                        } else {
                            None
                        }
                    }
                    Some("N") => match (r.f(), r.f(), r.f(), r.f()) {
                        (Some(x), Some(y), Some(z), Some(l)) => {
                            Some(Act::Noise(v3(x, y, z), l.min(1.2)))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(a) = a {
                    self.game.act(&self.house, p, a);
                }
            }
            // Play asked for: the house to build if the hub names us host.
            Some("G") => {
                let mut r = Rd(parts);
                if let (Some(seed), Some(level), Some(film)) = (r.u(), r.u(), r.u()) {
                    if !self.started {
                        self.go = Some((seed, (level as u8).min(2), film == 1, self.time));
                    }
                }
            }
            // The round trip to the host, for the proof: asked, and answered.
            Some("Q") => {
                if self.is_host() {
                    let p = parts.next().unwrap_or("0");
                    let t = parts.next().unwrap_or("0");
                    self.net.send(&format!("R {} {}", p, t));
                }
            }
            Some("R") => {
                let p = parts.next().and_then(|w| w.parse::<u8>().ok()).unwrap_or(0);
                let t = parts.next().and_then(|w| w.parse::<f64>().ok());
                if let (true, Some(t)) = (p == self.me_n(), t) {
                    line(
                        out,
                        &format!(
                            "ping:host {:.0} host {}",
                            (self.wall - t) * 1000.0,
                            self.net.host()
                        ),
                    );
                }
            }
            _ => {}
        }
    }

    /// Host the house: build it and play (on START, or once the hub names
    /// this machine host).
    fn start_hosting(&mut self, seed: u32, level: u8, film: bool, out: &OutputStream) {
        self.go = None;
        self.level = level;
        self.new_house(seed);
        self.screen = Screen::Play;
        self.host_was = self.me_n();
        line(out, &format!("started:house {} as host", self.net.code));
        if film {
            self.maybe_film();
            if self.screen == Screen::Film {
                line(out, "film:start");
            }
        }
    }

    /// Something happened in the house: make it heard and felt.
    fn on_event(&mut self, e: Ev, out: &OutputStream) {
        let ear = self.ear();
        let me = self.me_n() as i32;
        let near = |p: V3| p.sub(ear.pos).len();
        let snd = |s: &mut Option<Sound>, id: usize, pos: V3, gain: f32, reach: f32| {
            if let Some(s) = s.as_mut() {
                s.at(id, pos, gain, reach, &ear);
            }
        };
        match e.kind {
            EV_DOOR_OPEN => snd(&mut self.sound, S_CREAK_DOOR, e.pos, 0.9, 18.0),
            EV_DOOR_CLOSE => snd(&mut self.sound, S_DOOR_SHUT, e.pos, 0.8, 16.0),
            EV_DOOR_SLAM => snd(&mut self.sound, S_SLAM, e.pos, 1.2, 26.0),
            EV_PICKUP => snd(&mut self.sound, S_PICKUP, e.pos, 0.7, 6.0),
            EV_DROP => snd(&mut self.sound, S_DROP, e.pos, 0.9, 14.0),
            EV_SHATTER => snd(&mut self.sound, S_SHATTER, e.pos, 1.0, 24.0),
            EV_VASE => {
                snd(&mut self.sound, S_SHATTER, e.pos, 1.0, 24.0);
                if near(e.pos) < 3.0 {
                    self.say("YOU KNOCKED SOMETHING OVER");
                }
            }
            EV_UNLOCK => snd(&mut self.sound, S_UNLOCK, e.pos, 0.9, 10.0),
            EV_CHAIN => snd(&mut self.sound, S_CHAIN, e.pos, 1.0, 14.0),
            EV_PRY => snd(&mut self.sound, S_PRY, e.pos, 1.1, 24.0),
            EV_BEEP_OK => snd(&mut self.sound, S_BEEP, e.pos, 0.9, 10.0),
            EV_BEEP_BAD => {
                snd(&mut self.sound, S_BUZZ, e.pos, 0.9, 12.0);
                if near(e.pos) < 3.0 {
                    self.me.pad_said = Some((false, 1.2));
                }
            }
            EV_POWER => {
                snd(&mut self.sound, S_POWER, e.pos, 1.0, 30.0);
                self.say("SOMEWHERE, THE HOUSE HUMS");
            }
            EV_GARAGE => snd(&mut self.sound, S_GARAGE, e.pos, 1.3, 40.0),
            EV_CAR => {
                snd(&mut self.sound, S_CAR, e.pos, 1.3, 40.0);
            }
            EV_SAFE => {
                if e.a == 1 {
                    snd(&mut self.sound, S_SAFE, e.pos, 1.0, 10.0);
                } else {
                    snd(&mut self.sound, S_BUZZ, e.pos, 0.5, 6.0);
                    if near(e.pos) < 3.0 {
                        self.me.pad_said = Some((false, 1.2));
                    }
                }
            }
            EV_HATCH => snd(&mut self.sound, S_CREAK_DOOR, e.pos, 1.0, 18.0),
            EV_FUEL => snd(&mut self.sound, S_POUR, e.pos, 1.0, 10.0),
            EV_SPOTTED => {
                line(
                    out,
                    &format!(
                        "spotted:player {} at {:.1},{:.1},{:.1} keeper {:.1},{:.1},{:.1} t={:.0}",
                        e.a,
                        e.pos.x,
                        e.pos.y,
                        e.pos.z,
                        self.game.keeper.pos.x,
                        self.game.keeper.pos.y,
                        self.game.keeper.pos.z,
                        self.game.day_time
                    ),
                );
                if e.a == me {
                    if let Some(s) = self.sound.as_mut() {
                        s.play(S_STING, 1.0);
                    }
                    self.fear = 1.0;
                    self.silence = 0.0;
                }
            }
            EV_STARE => {
                if e.a == me {
                    if let Some(s) = self.sound.as_mut() {
                        s.play(S_STING, 0.6);
                    }
                    self.silence = 1.0;
                }
                line(
                    out,
                    &format!(
                        "stare:player {} at {:.1},{:.1},{:.1}",
                        e.a, e.pos.x, e.pos.y, e.pos.z
                    ),
                );
            }
            EV_CAUGHT => {
                let k = &self.game.keeper;
                line(out, &format!("caught:player {} day {} at {:.1},{:.1},{:.1} keeper {:.1},{:.1},{:.1} pale {:.1},{:.1},{:.1} t={:.0}", e.a, self.game.day, e.pos.x, e.pos.y, e.pos.z, k.pos.x, k.pos.y, k.pos.z, self.game.pale.pos.x, self.game.pale.pos.y, self.game.pale.pos.z, self.game.day_time));
                if e.a == me {
                    self.me.caught = Some(0.0);
                    self.me.hidden = None;
                    self.me.reading = None;
                    self.me.pad = None;
                    self.caught_count += 1;
                    if let Some(s) = self.sound.as_mut() {
                        s.play(S_SCREAM, 1.0);
                        s.play(S_SLAM, 1.0);
                    }
                }
            }
            EV_PULLED_OUT => {}
            EV_CHECK => {
                if self.me.hidden == Some(e.a as u8) {
                    if let Some(s) = self.sound.as_mut() {
                        s.play(S_BREATH, 1.0);
                    }
                }
            }
            EV_DAY => {}
            EV_ESCAPED => {
                line(
                    out,
                    &format!("escaped:player {} day {}", e.a, self.game.day),
                );
                if e.a == me {
                    self.me.escaped = Some(
                        self.game.has(F_IGNITION)
                            && flat_dist(self.me.pos, self.house.fix.car) < 5.0,
                    );
                    let at = self.me.pos;
                    self.win_how = String::from(if self.game.has(F_REST) {
                        "SHE SLEEPS. HE SITS DOWN AT HER DOOR, AND THE HOUSE LETS YOU GO"
                    } else if self.me.escaped == Some(true) {
                        "YOU DROVE OUT THROUGH THE GARAGE"
                    } else if at.x > 35.5 {
                        "THROUGH THE CART GATE, OUT INTO THE FIELDS"
                    } else if at.z > 29.5 {
                        "THROUGH THE IRON GATE AND DOWN THE LANE"
                    } else {
                        "OUT OF THE FRONT DOOR, INTO THE DARK"
                    });
                    self.stats_line = format!(
                        "DAY {} OF 5    {}    TAKEN {} TIMES",
                        self.game.day,
                        clock_text(self.time - self.started_at),
                        self.caught_count
                    );
                    self.screen = Screen::Won;
                    pointer::release(0);
                } else {
                    let name = self.game.players[(e.a.max(1) - 1) as usize].name.clone();
                    self.say(&format!(
                        "{} GOT OUT",
                        if name.is_empty() {
                            String::from("SOMEONE")
                        } else {
                            name
                        }
                    ));
                }
            }
            EV_LOST => {
                line(out, &format!("lost:day {}", self.game.day));
                self.stats_line = format!(
                    "{}    TAKEN {} TIMES",
                    clock_text(self.time - self.started_at),
                    self.caught_count
                );
            }
            EV_FLICKER => {
                snd(
                    &mut self.sound,
                    S_SPARK,
                    e.pos.add(v3(0.0, 2.0, 0.0)),
                    0.6,
                    8.0,
                );
            }
            EV_KNOCK => snd(&mut self.sound, S_KNOCK, e.pos, 1.0, 10.0),
            EV_STEPS_ABOVE => {
                // Slow steps crossing the ceiling, one after another.
                let dir = v3(
                    hash2(e.id as i32, 1, 3) - 0.5,
                    0.0,
                    hash2(e.id as i32, 2, 3) - 0.5,
                )
                .norm();
                for k in 0..7 {
                    let at = e.pos.add(dir.scale(k as f32 * 0.75));
                    self.later
                        .push((self.time + k as f32 * 0.8, S_KSTEP + k % 4, at, 1.25, 18.0));
                }
            }
            EV_MUSIC_BOX => snd(&mut self.sound, S_MUSIC, e.pos, 0.9, 16.0),
            EV_WHISPER => snd(&mut self.sound, S_WHISPER, e.pos, 0.8, 6.0),
            EV_LAMP_DIES => {
                self.dead_at = self.time;
                snd(&mut self.sound, S_SPARK, e.pos, 1.0, 14.0);
            }
            EV_TV => snd(&mut self.sound, S_STATIC, e.pos, 0.7, 12.0),
            EV_CHIME => snd(&mut self.sound, S_CHIME, e.pos, 1.0, 30.0),
            EV_CREAK => snd(&mut self.sound, S_FLOOR, e.pos, 0.9, 12.0),
            EV_HEAD => snd(&mut self.sound, S_WETCLICK, e.pos, 1.2, 9.0),
            EV_GLASS => snd(
                &mut self.sound,
                S_CRUNCH,
                e.pos,
                if e.a == 1 { 1.0 } else { 0.35 },
                14.0,
            ),
            EV_BELL => snd(&mut self.sound, S_BELL, e.pos, 1.0, 22.0),
            EV_DISARM => snd(&mut self.sound, S_SNAP, e.pos, 0.6, 10.0),
            EV_FLARE => {
                snd(&mut self.sound, S_FLARE, e.pos, 1.5, 60.0);
                self.flash = 1.0;
                line(
                    out,
                    &format!(
                        "flare:{} from {:.1},{:.1},{:.1}",
                        if e.a == 1 { "hit" } else { "miss" },
                        e.pos.x,
                        e.pos.y,
                        e.pos.z
                    ),
                );
                if e.a == 1 {
                    self.say("HE GOES DOWN. THE WHOLE HOUSE HEARD THAT");
                } else {
                    self.say("MISSED. THE WHOLE HOUSE HEARD THAT");
                }
            }
            EV_SPRAY => {
                snd(&mut self.sound, S_SPRAY, e.pos, 1.0, 8.0);
                line(
                    out,
                    &format!("spray:{}", if e.a == 1 { "hit" } else { "miss" }),
                );
                if e.a == 1 {
                    self.say("RIGHT IN HIS EYES. GO");
                } else if self.game.keeper.pos.sub(e.pos).len() > 1.9 {
                    self.say("TOO FAR. IT HAS TO BE ARM'S LENGTH");
                }
            }
            EV_TUNE => {
                snd(&mut self.sound, S_MUSIC, e.pos, 1.0, 40.0);
                self.later
                    .push((self.time + 4.2, S_MUSIC, e.pos, 0.8, 40.0));
                line(out, "musicbox:wound");
                if e.a == me || near(e.pos) < 6.0 {
                    // The notes, as a tuner would write them on the lid.
                    self.toast = Some((
                        String::from("HER TUNE: E G B A G ... HE STOPS TO LISTEN"),
                        6.0,
                    ));
                }
            }
            EV_FELL => {
                snd(&mut self.sound, S_SLAM, e.pos, 1.2, 24.0);
                line(out, &format!("keeper:stopped {} s", e.a));
            }
            EV_RISE => {
                snd(
                    &mut self.sound,
                    S_SCREAM,
                    e.pos.add(v3(0.0, 2.0, 0.0)),
                    0.9,
                    40.0,
                );
                line(out, &format!("keeper:up angrier {}", e.a));
                self.say("HE IS UP AGAIN. ANGRIER");
            }
            EV_MAP_PIECE => {
                snd(&mut self.sound, S_PICKUP, e.pos, 0.6, 6.0);
                line(out, &format!("map:piece {}", e.a));
                self.say(match e.a {
                    1 => "A TORN PIECE OF A CHALK MAP. ONE OF THREE",
                    2 => "ANOTHER PIECE OF THE MAP. ONE MORE",
                    _ => "THE MAP IS WHOLE. IT IS ONLY CHALK. FOR NOW",
                });
            }
            EV_MIDNIGHT => {
                let pos = e.pos;
                for k in 0..12 {
                    self.later
                        .push((self.time + k as f32 * 2.2, S_BELL, pos, 1.0, 80.0));
                }
                line(out, &format!("midnight:pieces {}", e.a));
                self.say(if e.a >= 3 {
                    "MIDNIGHT. THE CHALK ON THE MAP IS MOVING (M)"
                } else {
                    "THE CHAPEL BELL. MIDNIGHT"
                });
            }
            EV_CLOCK | EV_CLOCK_OPEN => {
                let n = e.a.clamp(1, 12);
                for k in 0..n {
                    self.later
                        .push((self.time + k as f32 * 1.1, S_CHIME, e.pos, 1.0, 30.0));
                }
                line(
                    out,
                    &format!("clock:set {} open {}", e.a, e.kind == EV_CLOCK_OPEN),
                );
                if e.kind == EV_CLOCK_OPEN {
                    self.later
                        .push((self.time + n as f32 * 1.1, S_CREAK_DOOR, e.pos, 0.8, 10.0));
                    if near(e.pos) < 6.0 {
                        self.say("THE CLOCK STRIKES HER HOUR. ITS CASE SWINGS OPEN");
                    }
                } else if near(e.pos) < 6.0 {
                    self.say("IT STRIKES, LOUD. NOTHING ELSE HAPPENS");
                }
            }
            EV_PIANO => {
                line(out, &format!("piano:played {}", e.a));
                // The one who played heard each key go down already.
                let played_here = self.me.played_at > self.time - 3.0;
                if !played_here {
                    let keys: &[usize] = if e.a >= 1 {
                        &[2, 4, 6, 5, 4]
                    } else {
                        &[0, 1, 5, 2, 6]
                    };
                    for (k, n) in keys.iter().enumerate() {
                        self.later.push((
                            self.time + k as f32 * 0.42,
                            S_KEYS + *n,
                            e.pos,
                            0.9,
                            30.0,
                        ));
                    }
                }
                if e.a == 1 && near(e.pos) < 8.0 {
                    self.say("SHE STIRS UPSTAIRS. SOMETHING IS MISSING FROM HER BED");
                } else if e.a == 0 && played_here {
                    self.say("WRONG NOTES. THE WHOLE HOUSE HEARD THEM");
                }
            }
            EV_DOLLBED => {
                snd(&mut self.sound, S_FLOOR, e.pos, 0.5, 6.0);
                line(out, "doll:in her bed");
                if near(e.pos) < 4.0 {
                    self.say("HER DOLL IN HER BED. SOMEWHERE, A PIANO KEY SOUNDS");
                }
                self.later
                    .push((self.time + 1.5, S_KEYS + 2, self.house.fix.piano, 0.5, 40.0));
            }
            EV_REST => {
                line(out, "rest:she sleeps");
                snd(&mut self.sound, S_MUSIC, e.pos, 1.0, 80.0);
                self.say("SHE IS ASLEEP");
            }
            EV_LEVER => {
                snd(&mut self.sound, S_CHAIN, e.pos, 0.9, 20.0);
                line(out, &format!("lever:pulled {}", e.a));
            }
            EV_LEVER_BACK => {
                snd(&mut self.sound, S_CLICK, e.pos, 1.0, 14.0);
                line(out, &format!("lever:back {}", e.a));
                if near(e.pos) < 4.0 {
                    self.say("IT SPRINGS BACK. BOTH AT ONCE, THEN");
                }
            }
            EV_CART => {
                snd(&mut self.sound, S_CREAK_DOOR, e.pos, 1.3, 60.0);
                snd(&mut self.sound, S_CHAIN, e.pos, 1.2, 60.0);
                line(out, "cart:open");
                self.say("THE CART GATE GROANS OPEN. EAST WALL");
            }
            EV_SLAB_UP => {
                snd(&mut self.sound, S_STONE, e.pos, 1.0, 20.0);
                line(out, &format!("slab:held {}", e.a));
            }
            EV_SLAB_DOWN => {
                snd(&mut self.sound, S_SLAM, e.pos, 1.2, 24.0);
                line(out, "slab:fell");
            }
            EV_DUMB => {
                snd(&mut self.sound, S_CREAK_DOOR, e.pos, 0.8, 14.0);
                self.later.push((
                    self.time + 1.6,
                    S_CREAK_DOOR,
                    e.pos.add(v3(0.0, 1.5, 0.0)),
                    0.6,
                    14.0,
                ));
                line(
                    out,
                    &format!("dumbwaiter:going {}", if e.a != 0 { "up" } else { "down" }),
                );
            }
            EV_DRY => {
                snd(&mut self.sound, S_CLICK, e.pos, 0.6, 6.0);
                let k = e.a as u8;
                self.say(match k {
                    FLARE_GUN => "EMPTY. FIND ANOTHER FLARE",
                    MUSIC_BOX => "IT WILL NOT WIND AGAIN TONIGHT",
                    _ => "EMPTY",
                });
            }
            EV_SHUT_BEHIND => {
                snd(&mut self.sound, S_DOOR_SHUT, e.pos, 1.0, 18.0);
                snd(
                    &mut self.sound,
                    S_WETCLICK,
                    e.pos.add(v3(0.0, 1.0, 0.0)),
                    1.0,
                    9.0,
                );
            }
            EV_TRAP => {
                snd(&mut self.sound, S_SNAP, e.pos, 1.4, 26.0);
                if e.a == me {
                    if let Some(s) = self.sound.as_mut() {
                        s.play(S_YELL, 0.9);
                    }
                    self.say("A TRAP. YOUR LEG. HE HEARD THAT");
                } else {
                    snd(
                        &mut self.sound,
                        S_YELL,
                        e.pos.add(v3(0.0, 1.2, 0.0)),
                        1.0,
                        30.0,
                    );
                }
                line(
                    out,
                    &format!(
                        "trap:player {} at {:.1},{:.1},{:.1}",
                        e.a, e.pos.x, e.pos.y, e.pos.z
                    ),
                );
            }
            EV_PALE => {
                line(out, &format!("pale:caught player {}", e.a));
            }
            _ => {}
        }
    }

    fn send_me(&mut self) {
        let me = self.me_n();
        let (eye, yaw, pitch) = self.me.eye(&self.house);
        let _ = eye;
        let mut w = Wr(String::new());
        w.s("P");
        w.u(me as u32);
        w.f(self.me.pos.x);
        w.f(self.me.pos.y);
        w.f(self.me.pos.z);
        w.f(yaw);
        w.f(pitch);
        w.u(self.me.light as u32 | (self.me.crouch as u32) << 1 | (self.me.run as u32) << 2);
        w.i(self.me.hidden.map(|h| h as i32).unwrap_or(-1));
        let name: String = self
            .settings
            .name
            .chars()
            .map(|c| if c == ' ' { '_' } else { c })
            .collect();
        let fallback = format!("PLAYER_{}", me);
        w.s(if name.is_empty() { &fallback } else { &name });
        w.s(&format!("{:.3}", self.wall));
        w.s(&self.settings.figure.token());
        // Whether this machine has seen the story (the host plays it for
        // anyone who has not).
        w.s(if self.film_seen { "s" } else { "n" });
        self.net.send(&w.0);
    }
}

fn clock_text(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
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

/// One frame of input, gathered from the events and the held keys.
#[derive(Default)]
struct Frame {
    keys: Vec<String>,
    typed: String,
    clicks: Vec<(f32, f32)>,
    closed: bool,
    resized: Option<(f32, f32)>,
}

fn camera(eye: V3, yaw: f32, pitch: f32, aspect: f32) -> Mat {
    let f = look_dir(yaw, pitch);
    let view = look_at(eye, eye.add(f), v3(0.0, 1.0, 0.0));
    mul(&perspective(FOV, aspect, 0.04), &view)
}

impl App {
    /// Everything the renderer needs for one frame, from the game as it is.
    fn scene(
        &self,
        eye: V3,
        yaw: f32,
        pitch: f32,
        dynamic: &mut Mesh,
        lights: &mut Vec<Light>,
        spots: &mut Vec<SpotLight>,
        scare_k: Option<f32>,
    ) -> usize {
        let g = &self.game;
        let house = &self.house;
        let t = self.time;
        let levels: Vec<f32> = house
            .lamps
            .iter()
            .enumerate()
            .map(|(i, l)| lamp_level(i, l, g, t, self.dead_at, g.keeper.pos))
            .collect();
        // The moon over the grounds only counts from out under it: indoors
        // it would take a light the rooms need.
        let under_sky = matches!(
            house.room_at(eye),
            house::OUTSIDE | house::PORCH | house::GREENHOUSE | house::LODGE | house::CHAPEL
        );
        for (i, l) in house.lamps.iter().enumerate() {
            let v = levels[i];
            if v < 0.02 {
                continue;
            }
            if l.room == house::OUTSIDE && l.kind == LampKind::Moon && !under_sky {
                continue;
            }
            let k = if l.kind == LampKind::Moon { 0.55 } else { 1.0 };
            lights.push(Light {
                pos: l.pos,
                radius: l.radius,
                color: [l.color[0] * v * k, l.color[1] * v * k, l.color[2] * v * k],
                mask: l.mask,
            });
        }
        // A spent flare burning red where it fell, and the flash of one fired.
        if let Some((p, left)) = g.flare_burn {
            let fl = 0.85 + 0.15 * (t * 23.0).sin() * (t * 7.3).cos();
            let k = fl * (left / 4.0).min(1.0);
            lights.push(Light {
                pos: p.add(v3(0.0, 0.25, 0.0)),
                radius: 7.0,
                color: [2.6 * k, 0.42 * k, 0.22 * k],
                mask: u32::MAX >> 1,
            });
        }
        if self.flash > 0.0 {
            let f = self.flash;
            lights.push(Light {
                pos: eye.add(look_dir(yaw, pitch).scale(0.6)),
                radius: 9.0,
                color: [3.0 * f, 1.6 * f, 1.1 * f],
                mask: u32::MAX >> 1,
            });
        }
        // More lamps than the shader takes: keep the nearest.
        if lights.len() > render::MAX_LIGHTS {
            lights.sort_by(|a, b| {
                let da = a.pos.sub(eye).len() - a.radius;
                let db = b.pos.sub(eye).len() - b.radius;
                da.partial_cmp(&db).unwrap_or(core::cmp::Ordering::Equal)
            });
            lights.truncate(render::MAX_LIGHTS - 1);
        }
        // The torches.
        let me = self.me_n();
        if self.me.light && self.me.battery > 0.0 && self.me.caught.is_none() {
            let f = look_dir(yaw, pitch);
            let low = self.me.battery < 0.15;
            let flick = if low && hash2((t * 10.0) as i32, 3, 9) < 0.35 {
                0.25
            } else {
                1.0
            };
            let power = (0.5 + self.me.battery.min(0.5) * 3.2) * flick;
            spots.push(SpotLight {
                pos: eye.add(v3(0.0, -0.08, 0.0)).sub(f.scale(0.05)),
                dir: f,
                power,
                cos: 0.84,
                mask: u32::MAX >> 1,
            });
        }
        for (q, p) in g.players.iter().enumerate() {
            if q as u8 + 1 == me || !p.present || p.escaped || p.hidden.is_some() {
                continue;
            }
            if p.light && spots.len() < render::MAX_SPOTS {
                spots.push(SpotLight {
                    pos: p.eye(),
                    dir: look_dir(p.yaw, p.pitch),
                    power: 1.4,
                    cos: 0.85,
                    mask: u32::MAX >> 1,
                });
            }
        }
        // The story puts its own people in the house, and the doors and the
        // things lying about as they were then.
        let film_shot = if self.screen == Screen::Film {
            film::find(self.film_t).map(|f| f.0)
        } else {
            None
        };
        let looks = draw::Looks {
            lamps: levels,
            time: t,
            doors: film_shot.map(film::doors).unwrap_or_default(),
            things: film_shot.is_none(),
        };
        draw::world(dynamic, house, g, &looks);
        if film_shot.is_some() {
            return dynamic.verts();
        }
        let k = &g.keeper;
        let kroom = house.room_at(k.pos.add(v3(0.0, 0.3, 0.0)));
        // Taking someone else, he is still there for everyone else to see.
        if scare_k.is_none() {
            let taking = g.keeper.state == KState::Catch;
            draw::keeper(
                dynamic,
                k.pos,
                k.yaw,
                draw::Pose {
                    stride: k.stride,
                    reach: if taking { 1.0 } else { k.reach },
                    kneel: k.kneel,
                    head: k.head,
                    still: k.halt > 0.0,
                    t,
                    shade: 1.0,
                    fall: k.fall,
                    reel: k.reel_k,
                    listen: if k.listen > 0.0 { 1.0 } else { 0.0 },
                    peek: 0.0,
                    grip: None,
                },
                kroom,
            );
        }
        for (q, p) in g.players.iter().enumerate() {
            if q as u8 + 1 == me || !p.present || p.escaped || p.hidden.is_some() {
                continue;
            }
            let room = house.room_at(p.pos.add(v3(0.0, 0.3, 0.0)));
            let near = p.shown.sub(eye).len() < 5.0;
            person::person(
                dynamic,
                &person::Pose::of(p, t + q as f32),
                &p.look,
                room,
                near,
            );
        }
        // The pale thing, in the basement once the cellar is open.
        if g.has(F_CELLAR) {
            let pr = house.room_at(g.pale.pos.add(v3(0.0, 0.3, 0.0)));
            draw::pale(
                dynamic,
                g.pale.pos,
                g.pale.yaw,
                g.pale.crawl,
                g.pale.moving,
                t,
                pr,
            );
        }
        draw::traps(dynamic, house, g, t);
        // A shape at the edge of the torch.
        if let Some((p, yaw, _, _)) = self.glimpse {
            let gr = house.room_at(p.add(v3(0.0, 0.3, 0.0)));
            draw::keeper(
                dynamic,
                p,
                yaw,
                draw::Pose {
                    stride: t * 2.0,
                    reach: 0.0,
                    kneel: 0.0,
                    head: 0.4,
                    still: true,
                    t,
                    shade: 0.35,
                    fall: 0.0,
                    reel: 0.0,
                    listen: 0.0,
                    peek: 0.0,
                    grip: None,
                },
                gr,
            );
        }
        if let Some(pk) = self.peek {
            let pr = house.room_at(pk.pos.add(v3(0.0, 0.3, 0.0)));
            draw::keeper(
                dynamic,
                pk.pos,
                pk.yaw,
                draw::Pose {
                    stride: 0.0,
                    reach: 0.0,
                    // Stooped to look round under the top of the frame.
                    kneel: if pk.grip.is_some() { 0.0 } else { 0.4 },
                    head: 0.0,
                    still: true,
                    t,
                    shade: 1.5,
                    fall: 0.0,
                    reel: 0.0,
                    listen: 0.0,
                    peek: pk.lean,
                    grip: pk.grip,
                },
                pr,
            );
        }
        let casters = dynamic.verts();
        let room = house.room_at(eye.sub(v3(0.0, 1.0, 0.0)));
        if let Some(s) = scare_k {
            draw::scare(dynamic, eye, yaw, pitch, s, t, room);
            // His face, lit from below by your torch.
            lights.push(Light {
                pos: eye
                    .add(look_dir(yaw, pitch).scale(0.2))
                    .sub(v3(0.0, 0.4, 0.0)),
                radius: 3.0,
                color: [1.6, 0.5, 0.35],
                mask: u32::MAX >> 1,
            });
        } else if self.me.hidden.is_none() && self.screen == Screen::Play {
            let held = g.held_by(me).map(|i| g.items[i].kind);
            draw::held(
                dynamic,
                held,
                self.me.light && self.me.battery > 0.0,
                eye,
                yaw,
                pitch,
                self.me.bob,
                room,
            );
        }
        casters
    }
}

// ---- what can be seen --------------------------------------------------------------

/// The rooms the eye could see into, as bits: its own, and on through
/// every door that stands open, arch and stairwell; the grounds through a
/// window. Out under the sky, or with a way out standing open, everything.
fn seen_parts(house: &House, g: &Game, eye: V3) -> u32 {
    // The room of the body under the eye: a standing eye is nearly at the
    // next floor's height.
    let start = house.room_at(eye.sub(v3(0.0, 0.6, 0.0)));
    if matches!(start, house::OUTSIDE | house::PORCH | house::GREENHOUSE) {
        return u32::MAX;
    }
    let open = |l: &house::RoomLink| match l.door {
        Some(D_GARAGE) => g.garage_lift > 0.02,
        Some(d) => g.door_open.get(d as usize).copied().unwrap_or(0.0) > 0.02,
        None => !l.hatch || g.hatch_open > 0.02,
    };
    let mut seen = 1u32 << start;
    let mut grew = true;
    while grew {
        grew = false;
        for l in &house.links {
            let (a, b) = (1u32 << l.a, 1u32 << l.b);
            if (seen & a != 0) != (seen & b != 0) && open(l) {
                seen |= a | b;
                grew = true;
            }
        }
    }
    if seen & 1 != 0 {
        return u32::MAX;
    }
    if seen & house.windowed != 0 {
        seen |= 1;
    }
    seen
}

// ---- the number pad ----------------------------------------------------------------

const PAD_KEYPAD: u8 = 0;
const PAD_SAFE: u8 = 1;
const PAD_GATE: u8 = 2;
/// The hall clock's hands: two figures, 01 to 12.
const PAD_CLOCK: u8 = 3;
/// The piano: seven white keys, C to B, five notes.
const PAD_PIANO: u8 = 4;

fn pad_len(mode: u8) -> usize {
    match mode {
        PAD_SAFE => 3,
        PAD_CLOCK => 2,
        PAD_PIANO => 5,
        _ => 4,
    }
}

fn pad_act(mode: u8, v: u16) -> Act {
    match mode {
        PAD_SAFE => Act::SafeCode(v),
        PAD_GATE => Act::GateCode(v),
        PAD_CLOCK => Act::Clock(v),
        PAD_PIANO => Act::Piano(v),
        _ => Act::Code(v),
    }
}

/// The piano's keys, as the pad shows them.
const KEYS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];

// ---- the check run ---------------------------------------------------------------

/// The puzzles, the teamwork doors, both endings and the chalk map, each
/// played by the rules on a fresh house.
fn puzzle_checks(house: &House, out: &OutputStream, fails: &mut Vec<&str>) {
    let ok = |cond: bool, what: &'static str, fails: &mut Vec<&str>| {
        line(
            out,
            &format!("{}:{}", what, if cond { "yes" } else { "no" }),
        );
        if !cond {
            fails.push(what);
        }
    };
    let take = |g: &mut Game, kind: u8, nth: usize| -> bool {
        let Some(i) = g
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.kind == kind)
            .nth(nth)
            .map(|(i, _)| i)
        else {
            return false;
        };
        let was = g.items[i];
        g.players[0].pos = was.pos;
        g.act(house, 1, Act::Use(Target::Item(i as u8)));
        g.items[i].holder == 1 || (g.items[i].gone && !was.gone)
    };
    let run = |g: &mut Game, secs: f32| {
        let mut t = 0.0;
        while t < secs {
            g.step(house, 0.05);
            t += 0.05;
        }
    };
    let fresh = || {
        let mut g = Game::new(house, 4242);
        g.players[0].present = true;
        g.players[0].pos = v3(8.0, 0.0, 9.0);
        g.keeper.pos = v3(30.0, -3.0, 30.0);
        g
    };
    // The portraits' safe: the plates say the code in the riddle's order.
    let mut g = fresh();
    let piece0_shut = !take(&mut g, MAP_PIECE, 0);
    let sc = g.safe_code;
    g.act(
        house,
        1,
        Act::SafeCode(sc[0] as u16 * 100 + sc[1] as u16 * 10 + sc[2] as u16),
    );
    let piece0 = take(&mut g, MAP_PIECE, 0) && g.map_pieces() == 1;
    // The clock: the wrong hour strikes and stays shut; hers opens it.
    let wrong = g.death_hour % 12 + 1;
    g.act(house, 1, Act::Clock(wrong as u16));
    let clock_holds = !g.has(F_CLOCK) && !take(&mut g, MAP_PIECE, 1);
    g.act(house, 1, Act::Clock(g.death_hour as u16));
    let piece1 = g.has(F_CLOCK) && take(&mut g, MAP_PIECE, 2 - 1) && g.map_pieces() == 2;
    // The dumbwaiter: its piece sits upstairs behind nails; called down
    // from the scullery it can be taken.
    let up_locked = !take(&mut g, MAP_PIECE, 2);
    g.players[0].pos = v3(25.8, 0.0, 2.65);
    g.act(house, 1, Act::Use(Target::Dumbwaiter(0)));
    run(&mut g, 4.0);
    let came_down = g.dumb < 0.05;
    let piece2 = take(&mut g, MAP_PIECE, 2) && g.map_pieces() == 3;
    // It carries: a crowbar put in below rides up.
    let carried = take(&mut g, CROWBAR, 0) && {
        g.players[0].pos = v3(25.8, 0.0, 2.65);
        g.act(house, 1, Act::Use(Target::Dumbwaiter(0)));
        g.act(house, 1, Act::Use(Target::Dumbwaiter(0)));
        run(&mut g, 4.0);
        let i = g
            .items
            .iter()
            .position(|it| it.kind == CROWBAR)
            .unwrap_or(0);
        g.dumb > 0.95 && g.items[i].pos.y > 3.5 && g.locked(&g.items[i])
    };
    g.players[0].pos = v3(25.8, 3.0, 2.65);
    g.act(house, 1, Act::Use(Target::Dumbwaiter(1)));
    let nails_hold = !g.has(F_DUMB);
    line(
        out,
        &format!(
            "puzzles:safe piece shut {} opens {} clock wrong holds {} hour {} opens {} dumbwaiter piece locked up {} called down {} taken {} carries {} nails hold bare hands {}",
            piece0_shut, piece0, clock_holds, g.death_hour, piece1, up_locked, came_down, piece2, carried, nails_hold
        ),
    );
    ok(
        piece0_shut
            && piece0
            && clock_holds
            && piece1
            && up_locked
            && came_down
            && piece2
            && carried
            && nails_hold,
        "puzzles",
        fails,
    );
    // The chalk map: whole, it wakes at midnight for 45 s, once a night.
    g.day_time = MIDNIGHT - 1.0;
    run(&mut g, 2.0);
    let woke = g.map_live > 40.0;
    run(&mut g, 50.0);
    let slept = g.map_live == 0.0;
    run(&mut g, 120.0);
    let once = g.map_live == 0.0;
    let mut h = fresh();
    h.day_time = MIDNIGHT - 1.0;
    run(&mut h, 2.0);
    let torn_stays_cold = h.map_live == 0.0;
    line(
        out,
        &format!(
            "chalk_map:whole wakes at midnight {} sleeps after {} once a night {} torn stays cold {}",
            woke, slept, once, torn_stays_cold
        ),
    );
    ok(woke && slept && once && torn_stays_cold, "chalk_map", fails);
    // Put her to rest: her tune alone only stops him; with her doll in
    // her bed, she sleeps and everyone is let go.
    let mut g = fresh();
    g.act(house, 1, Act::Piano(TUNE));
    let tune_alone = !g.has(F_REST) && g.keeper.listen > 0.0;
    let doll = take(&mut g, DOLL, 0);
    g.players[0].pos = house.fix.cot.add(v3(0.0, -0.55, 0.8));
    g.act(house, 1, Act::Use(Target::Cot));
    let in_bed = g.has(F_DOLLBED);
    g.act(house, 1, Act::Piano(11111));
    let wrong_notes = !g.has(F_REST);
    g.act(house, 1, Act::Piano(TUNE));
    run(&mut g, 8.0);
    let rested = g.has(F_REST) && g.players[0].escaped;
    line(
        out,
        &format!(
            "rest_ending:tune alone stops him {} doll {} in bed {} wrong notes nothing {} she sleeps and all go {}",
            tune_alone, doll, in_bed, wrong_notes, rested
        ),
    );
    ok(
        tune_alone && doll && in_bed && wrong_notes && rested,
        "rest_ending",
        fails,
    );
    // The cart gate: two levers within 3 s; one alone springs back.
    let mut g = fresh();
    g.players[1].present = true;
    g.players[0].pos = v3(35.2, 0.0, 20.4);
    g.players[1].pos = v3(15.0, 0.0, -5.0);
    g.act(house, 1, Act::Use(Target::Lever(0)));
    run(&mut g, 3.5);
    g.act(house, 2, Act::Use(Target::Lever(1)));
    let alone_springs = !g.has(F_LEVERS);
    run(&mut g, 3.5);
    g.act(house, 1, Act::Use(Target::Lever(0)));
    run(&mut g, 1.0);
    g.act(house, 2, Act::Use(Target::Lever(1)));
    run(&mut g, 3.0);
    let opened = g.has(F_LEVERS) && g.door_open[D_CART as usize] > 0.6;
    // Walk out east with a player's own legs: the same collisions and
    // floor a person has, no stepping over anything.
    let doors = g.door_boxes(house);
    let mut at = v3(34.6, 0.0, 18.0);
    for _ in 0..200 {
        let next = house.collide(at.add(v3(0.03, 0.0, 0.0)), 0.27, 1.75, &doors);
        match house.floor_at(next.x, next.z, at.y, false) {
            Some(f) if f >= at.y - 0.35 => at = v3(next.x, f, next.z),
            _ => break,
        }
    }
    let walked = at.x > 37.0;
    g.players[0].pos = at;
    run(&mut g, 0.2);
    let out_east = g.players[0].escaped;
    line(
        out,
        &format!(
            "cart_gate:one lever springs back {} two together open {} walked through to x {:.1} {} out east {}",
            alone_springs, opened, at.x, walked, out_east
        ),
    );
    ok(
        alone_springs && opened && walked && out_east,
        "cart_gate",
        fails,
    );
    // The crypt's stone door: held from one side it stays aside; the one
    // holding it cannot walk through, so it takes two.
    let mut g = fresh();
    g.players[1].present = true;
    let sl = house.fix.slab;
    let shut_box = g
        .door_boxes(house)
        .iter()
        .any(|b| b.hit(v3(-12.1, -2.0, 4.4), v3(-12.1, -2.0, 5.8)).is_some());
    g.players[0].pos = v3(sl.x, -3.0, sl.z + 0.9);
    g.act(house, 1, Act::Use(Target::Slab));
    run(&mut g, 2.5);
    let open_box = g
        .door_boxes(house)
        .iter()
        .any(|b| b.hit(v3(-12.1, -2.0, 4.4), v3(-12.1, -2.0, 5.8)).is_some());
    let held = g.door_open[D_SLAB as usize] > 0.95 && !open_box;
    g.players[1].pos = v3(sl.x, -3.0, sl.z - 0.9);
    run(&mut g, 0.5);
    let other_passes = g.door_open[D_SLAB as usize] > 0.95;
    g.players[0].pos = v3(sl.x, -3.0, sl.z - 0.9);
    run(&mut g, 1.0);
    let holder_cannot = g.slab_by == 0 && g.door_open[D_SLAB as usize] < 0.5;
    line(
        out,
        &format!(
            "slab:shut blocks {} held aside {} the other passes {} the holder cannot follow {}",
            shut_box, held, other_passes, holder_cannot
        ),
    );
    ok(
        shut_box && held && other_passes && holder_cannot,
        "slab",
        fails,
    );
    // Everything new crosses the wire.
    let mut g = fresh();
    g.dumb = 0.4;
    g.dumb_up = false;
    g.slab_by = 2;
    g.levers = [1.5, 0.0];
    g.map_live = 12.0;
    let text = g.snapshot(1);
    let mut j = Game::new(house, 4242);
    j.apply_snapshot(&text, 0);
    let synced = j.death_hour == g.death_hour
        && (j.dumb - 0.4).abs() < 0.01
        && !j.dumb_up
        && j.slab_by == 2
        && (j.levers[0] - 1.5).abs() < 0.01
        && (j.map_live - 12.0).abs() < 0.01
        && j.rest < 0.0;
    line(out, &format!("puzzle_sync:{}", synced));
    ok(synced, "puzzle_sync", fails);
}

fn quick(out: &OutputStream) -> i32 {
    let started = clock::monotonic_nanos();
    let house = house::build();
    line(out, &format!("house:{} triangles, {} boxes, {} rooms, {} doors, {} lamps, {} hiding places, {} nodes", house.mesh.verts() / 3, house.boxes.len(), house.rooms.len(), house.doors.len(), house.lamps.len(), house.hides.len(), house.nodes.len()));
    let mut g = Game::new(&house, 1234);
    g.players[0].present = true;
    g.players[0].name = String::from("CHECK");
    let mut fails: Vec<&str> = Vec::new();
    let mut ok = |cond: bool, what: &'static str, fails: &mut Vec<&str>| {
        line(
            out,
            &format!("{}:{}", what, if cond { "yes" } else { "no" }),
        );
        if !cond {
            fails.push(what);
        }
    };
    // Every room reachable for the Keeper: a path from the basement to each patrol node.
    let open_all = |_: &Edge| true;
    let all_paths = house
        .patrol
        .iter()
        .all(|n| !house.path(42, *n, &open_all).is_empty());
    ok(all_paths, "paths", &mut fails);
    // Walking: stairs up from the hall carry you up a floor.
    let mut p = v3(9.3, 0.0, 5.8);
    for _ in 0..175 {
        let next = v3(p.x, p.y, p.z - 0.03);
        if let Some(f) = house.floor_at(next.x, next.z, p.y, false) {
            p = v3(next.x, f, next.z);
        }
    }
    ok(p.y > 2.9, "stairs_up", &mut fails);
    let mut p = v3(6.7, 0.0, 0.5);
    for _ in 0..200 {
        let next = v3(p.x, p.y, p.z + 0.03);
        let f = house.floor_at(next.x, next.z, p.y, false);
        if let Some(f) = f {
            p = v3(next.x, f.max(p.y - 0.1), next.z);
        }
    }
    ok(p.y < -2.9, "stairs_down", &mut fails);
    // Walls stop you.
    let stopped = house.collide(v3(6.0, 0.0, 3.0), 0.28, 1.7, &g.door_boxes(&house));
    ok((stopped.x - 6.0).abs() > 0.2, "walls", &mut fails);
    // Take every item, use each where it belongs.
    let mut used = 0;
    let me = 1u8;
    let mut take = |g: &mut Game, kind: u8| -> bool {
        if let Some(i) = g
            .items
            .iter()
            .position(|it| it.kind == kind && !it.gone && it.holder == 0)
        {
            g.players[0].pos = g.items[i].pos;
            g.act(&house, me, Act::Use(Target::Item(i as u8)));
            g.holding(me, kind).is_some()
        } else {
            false
        }
    };
    let took_hammer = take(&mut g, HAMMER);
    g.act(&house, me, Act::Use(Target::Plank));
    used += g.has(F_PLANK) as u32;
    let took_crowbar = take(&mut g, CROWBAR);
    g.act(&house, me, Act::Use(Target::Boards));
    used += g.has(F_BOARDS) as u32;
    let took_cutters = take(&mut g, CUTTERS);
    g.act(&house, me, Act::Use(Target::Chain));
    used += g.has(F_CHAIN) as u32;
    let took_key = take(&mut g, PADLOCK_KEY);
    g.act(&house, me, Act::Use(Target::Padlock));
    used += g.has(F_PADLOCK) as u32;
    let took_cellar = take(&mut g, CELLAR_KEY);
    g.act(&house, me, Act::Use(Target::CellarLock));
    used += g.has(F_CELLAR) as u32;
    let took_hook = take(&mut g, HOOK);
    g.act(&house, me, Act::Use(Target::Hatch));
    used += g.has(F_HATCH) as u32;
    for _ in 0..120 {
        g.animate(1.0 / 30.0);
    }
    let took_fuse = take(&mut g, FUSE);
    g.act(&house, me, Act::Use(Target::FuseBox));
    used += g.has(F_POWER) as u32;
    let code = g.keypad_code;
    g.act(&house, me, Act::Code(1111));
    let wrong = !g.has(F_KEYPAD) || code == [1, 1, 1, 1];
    g.act(
        &house,
        me,
        Act::Code(
            code[0] as u16 * 1000 + code[1] as u16 * 100 + code[2] as u16 * 10 + code[3] as u16,
        ),
    );
    used += g.has(F_KEYPAD) as u32;
    let sc = g.safe_code;
    g.act(
        &house,
        me,
        Act::SafeCode(sc[0] as u16 * 100 + sc[1] as u16 * 10 + sc[2] as u16),
    );
    used += g.has(F_SAFE) as u32;
    let took_fuel = take(&mut g, FUEL);
    g.act(&house, me, Act::Use(Target::Car));
    used += g.has(F_FUELED) as u32;
    let took_carkey = take(&mut g, CAR_KEY);
    g.act(&house, me, Act::Use(Target::Car));
    used += g.has(F_IGNITION) as u32;
    let took_battery = take(&mut g, BATTERY);
    g.act(&house, me, Act::Battery);
    let battery_used = g.holding(me, BATTERY).is_none();
    let took_bottle = take(&mut g, BOTTLE);
    g.players[0].pos = v3(8.0, 0.0, 9.0);
    g.act(
        &house,
        me,
        Act::Throw(v3(8.0, 1.5, 9.0), v3(0.0, 2.0, -6.0)),
    );
    let mut shattered = false;
    for _ in 0..200 {
        g.step(&house, 1.0 / 30.0);
        if g.events.iter().any(|e| e.kind == EV_SHATTER) {
            shattered = true;
            break;
        }
    }
    let took_all = took_hammer
        && took_crowbar
        && took_cutters
        && took_key
        && took_cellar
        && took_hook
        && took_fuse
        && took_fuel
        && took_carkey
        && took_battery
        && took_bottle;
    line(out, &format!("used:{} locks and fittings", used));
    ok(took_all, "took_every_item", &mut fails);
    ok(used == 11, "used_every_item", &mut fails);
    ok(wrong, "wrong_code_refused", &mut fails);
    ok(battery_used, "battery", &mut fails);
    ok(shattered, "bottle_shatters", &mut fails);
    // The Keeper hears a noise and goes to it.
    let mut g = Game::new(&house, 99);
    g.players[0].present = true;
    g.players[0].pos = v3(2.6, 3.0, 9.0);
    g.players[0].hidden = Some(0);
    let k0 = g.keeper.pos;
    g.noise(v3(8.0, 0.0, 10.5), 1.0);
    let mut heard = false;
    // He stands and listens first (up to 1.7 s), then goes.
    for _ in 0..90 {
        g.step(&house, 1.0 / 30.0);
        if g.keeper.state == KState::Investigate {
            heard = true;
        }
    }
    let walked = g.keeper.pos.sub(k0).len() > 0.5;
    ok(heard && walked, "keeper_hears", &mut fails);
    // He sees someone in front of him with a torch, chases, and catches.
    let mut g = Game::new(&house, 7);
    g.players[0].present = true;
    g.keeper.pos = v3(8.0, 0.0, 7.0);
    g.keeper.yaw = PI;
    g.keeper.state = KState::Patrol;
    g.day_time = 200.0;
    g.players[0].pos = v3(8.0, 0.0, 11.0);
    g.players[0].light = true;
    let mut chased = false;
    let mut caught = false;
    for _ in 0..300 {
        g.step(&house, 1.0 / 30.0);
        chased |= g.keeper.state == KState::Chase;
        if g.events.iter().any(|e| e.kind == EV_CAUGHT) {
            caught = true;
            break;
        }
    }
    ok(chased, "keeper_sees_and_chases", &mut fails);
    ok(caught && g.day == 2, "caught_next_day", &mut fails);
    // Hidden, unseen: he walks past.
    let mut g = Game::new(&house, 8);
    g.players[0].present = true;
    g.players[0].hidden = Some(1);
    g.players[0].pos = house.hides[1].exit;
    g.keeper.pos = v3(4.0, 3.0, 9.0);
    g.keeper.state = KState::Patrol;
    g.day_time = 200.0;
    let mut seen = false;
    for _ in 0..200 {
        g.step(&house, 1.0 / 30.0);
        seen |= g.keeper.state == KState::Chase;
    }
    ok(!seen, "hiding_works", &mut fails);
    // Day five, caught: the game is lost.
    let mut g = Game::new(&house, 9);
    g.players[0].present = true;
    g.day = 5;
    g.keeper.pos = v3(8.0, 0.0, 10.0);
    g.keeper.state = KState::Chase;
    g.keeper.target = 1;
    g.players[0].pos = v3(8.0, 0.0, 10.4);
    for _ in 0..30 {
        g.step(&house, 1.0 / 30.0);
    }
    ok(g.phase == Phase::Lost, "day_five_lost", &mut fails);
    // Out of the front door is only the garden: the walls hold you until
    // the gate's numbers are set at the lodge; then out into the lane.
    let mut g = Game::new(&house, 10);
    g.players[0].present = true;
    g.flags |= FRONT_LOCKS;
    g.act(&house, 1, Act::Use(Target::FrontDoor));
    for _ in 0..120 {
        g.step(&house, 1.0 / 30.0);
    }
    g.players[0].pos = v3(8.0, 0.0, 13.2);
    g.step(&house, 1.0 / 30.0);
    let porch_holds = !g.players[0].escaped;
    let gc = g.gate_code;
    let gate_v = gc[0] as u16 * 1000 + gc[1] as u16 * 100 + gc[2] as u16 * 10 + gc[3] as u16;
    g.players[0].pos = v3(25.2, 0.0, 27.6);
    g.act(&house, 1, Act::GateCode((gate_v + 1) % 10000));
    let gate_refused = !g.has(F_GATE);
    g.act(&house, 1, Act::GateCode(gate_v));
    for _ in 0..90 {
        g.step(&house, 1.0 / 30.0);
    }
    let shown = note_text(NOTE_GATE, &g).contains(&alloc::format!(
        "{} {} {} {}",
        gc[0],
        gc[1],
        gc[2],
        gc[3]
    ));
    g.players[0].pos = v3(19.0, 0.0, 31.0);
    g.step(&house, 1.0 / 30.0);
    line(
        out,
        &format!(
            "gate:porch holds {} wrong refused {} glass shows code {} open {:.2}",
            porch_holds, gate_refused, shown, g.door_open[D_GATE as usize]
        ),
    );
    ok(
        porch_holds && gate_refused && shown && g.players[0].escaped,
        "gate_escape",
        &mut fails,
    );
    // The old passage: bricked until a crowbar breaks it, then he can use it
    // too. The back door's bar only lifts from the yard.
    let mut g = Game::new(&house, 12);
    g.players[0].present = true;
    let bricked = g.door_boxes(&house).len();
    g.act(&house, 1, Act::Use(Target::Bricks));
    let no_bar_bare_hands = !g.has(F_TUNNEL);
    if let Some(i) = g.items.iter().position(|it| it.kind == CROWBAR) {
        g.players[0].pos = g.items[i].pos;
        g.act(&house, 1, Act::Use(Target::Item(i as u8)));
    }
    g.act(&house, 1, Act::Use(Target::Bricks));
    let broke = g.has(F_TUNNEL) && g.door_boxes(&house).len() + 1 == bricked;
    g.players[0].pos = v3(26.5, 0.0, 10.0);
    g.act(&house, 1, Act::Use(Target::BackBar));
    let inside_cannot = !g.has(F_BACKBAR);
    g.players[0].pos = v3(26.5, 0.0, 13.0);
    g.act(&house, 1, Act::Use(Target::BackBar));
    line(
        out,
        &format!(
            "passages:bricks hold bare hands {} crowbar breaks {} bar holds from inside {} lifts from yard {}",
            no_bar_bare_hands,
            broke,
            inside_cannot,
            g.has(F_BACKBAR)
        ),
    );
    ok(
        no_bar_bare_hands && broke && inside_cannot && g.has(F_BACKBAR),
        "passages",
        &mut fails,
    );
    puzzle_checks(&house, out, &mut fails);
    // The plan, for drawing the floor plan from (scripts read these lines).
    for (i, r) in house.rooms.iter().enumerate().skip(1) {
        line(
            out,
            &format!(
                "plan:room {} {} {:.1} {:.1} {:.1} {:.1} {}",
                i,
                r.lvl,
                r.x0,
                r.z0,
                r.x1,
                r.z1,
                r.name.replace(' ', "_")
            ),
        );
    }
    for (i, d) in house.doors.iter().enumerate() {
        if d.centre.y < -50.0 {
            continue;
        }
        line(
            out,
            &format!(
                "plan:door {} {} {:.2} {:.2}",
                i, d.lvl, d.centre.x, d.centre.z
            ),
        );
    }
    for lvl in 1..4 {
        for h in house::floor_holes(lvl) {
            line(
                out,
                &format!(
                    "plan:hole {} {:.1} {:.1} {:.1} {:.1}",
                    lvl, h.0, h.1, h.2, h.3
                ),
            );
        }
    }
    for h in &house.hides {
        line(
            out,
            &format!(
                "plan:hide {} {:.2} {:.2}",
                level_of(h.at.y + 0.2),
                h.at.x,
                h.at.z
            ),
        );
    }
    for n in &house.notes {
        line(
            out,
            &format!(
                "plan:note {} {:.2} {:.2}",
                level_of(n.pos.y - 0.5),
                n.pos.x,
                n.pos.z
            ),
        );
    }
    let f = &house.fix;
    for (name, p) in [
        ("keypad", f.keypad),
        ("fuse_box", f.fuse_box),
        ("safe", f.safe),
        ("car", f.car),
        ("garage_button", f.garage_button),
        ("hatch", f.hatch_pull),
        ("clock", f.clock),
        ("flare_gun", f.flare_box),
        ("gate_dial", f.gate_dial),
        ("attic_glass", f.attic_scratch),
        ("piano", f.piano),
        ("cot", f.cot),
        ("dumb_low", f.dumb.add(v3(0.0, 0.3, 0.0))),
        ("dumb_high", f.dumb.add(v3(0.0, 3.3, 0.0))),
        ("slab", f.slab.add(v3(0.0, 0.5, 0.0))),
        ("lever_a", f.levers[0]),
        ("lever_b", f.levers[1]),
        ("doll_tomb", f.doll_tomb.add(v3(0.0, 0.3, 0.0))),
    ] {
        line(
            out,
            &format!(
                "plan:fix {} {} {:.2} {:.2}",
                name,
                level_of(p.y - 0.3),
                p.x,
                p.z
            ),
        );
    }
    // The story: every note spot has a note with words, each story note
    // turns up once, and the ones that belong to a room are found there.
    let mut story_ok = true;
    let mut seen_notes = 0usize;
    for seed in [3u32, 77, 1234, 9001] {
        let g = Game::new(&house, seed);
        let mut ids: Vec<u8> = g.notes.clone();
        story_ok &= g.notes.iter().all(|id| !note_text(*id, &g).is_empty());
        for (room, id) in STORY_ROOMS {
            story_ok &= g
                .notes
                .iter()
                .enumerate()
                .any(|(i, n)| *n == id && house.notes[i].room == room);
        }
        ids.sort();
        let before = ids.len();
        ids.dedup();
        story_ok &= ids.len() == before;
        seen_notes = ids.len();
    }
    line(
        out,
        &format!(
            "story:{} note spots, {} story notes, every one once with words and in its room {}",
            seen_notes,
            STORY.len(),
            story_ok
        ),
    );
    ok(
        story_ok && seen_notes == STORY.len() + 2,
        "story_notes",
        &mut fails,
    );
    // A bear trap shuts on a foot, holds it, and he hears it.
    let mut g = Game::new(&house, 21);
    g.players[0].present = true;
    g.players[0].pos = v3(8.0, 0.0, 10.0);
    g.traps.push(Trap {
        pos: v3(8.0, 0.0, 10.0),
        kind: 1,
        armed: true,
        door: 0,
    });
    g.keeper.pos = v3(8.0, 0.0, 3.0);
    g.keeper.state = KState::Patrol;
    g.day_time = 300.0;
    g.players[0].hidden = None;
    g.step(&house, 1.0 / 30.0);
    let held = g.players[0].trapped > 0.0 && g.players[0].hurt > 0.0;
    let mut heard_trap = false;
    for _ in 0..40 {
        g.step(&house, 1.0 / 30.0);
        heard_trap |= matches!(g.keeper.state, KState::Investigate | KState::Chase);
    }
    ok(held && heard_trap, "bear_trap", &mut fails);
    // The pale thing: still in the torchlight, coming in the dark.
    let mut g = Game::new(&house, 22);
    g.flags |= F_CELLAR;
    g.players[0].present = true;
    g.players[0].pos = v3(4.5, -3.0, 4.0);
    g.pale.pos = v3(4.5, -3.0, 9.0);
    g.players[0].yaw = PI;
    g.players[0].pitch = -0.2;
    g.players[0].light = true;
    g.keeper.pos = v3(13.0, 3.0, 9.0);
    let p0 = g.pale.pos;
    for _ in 0..30 {
        g.step(&house, 1.0 / 30.0);
    }
    let frozen = g.pale.pos.sub(p0).len() < 0.05;
    g.players[0].light = false;
    for _ in 0..30 {
        g.step(&house, 1.0 / 30.0);
    }
    let came = g.pale.pos.sub(p0).len() > 0.8;
    ok(frozen && came, "pale_moves_only_unseen", &mut fails);
    // He shuts a door someone left open, and starts to search.
    let mut g = Game::new(&house, 23);
    g.players[0].present = true;
    g.players[0].pos = v3(2.6, 3.0, 8.4);
    g.players[0].hidden = Some(1);
    g.door_want[1] = false;
    g.act(&house, 1, Act::Use(Target::Door(1)));
    g.keeper.pos = v3(10.4, 0.0, 9.0);
    g.keeper.state = KState::Patrol;
    g.day_time = 300.0;
    g.step(&house, 1.0 / 30.0);
    ok(
        !g.door_want[1]
            && matches!(g.keeper.state, KState::Search | KState::Investigate)
            && g.events.iter().any(|e| e.kind == EV_SHUT_BEHIND),
        "closes_open_doors",
        &mut fails,
    );
    // Nightmare is one night: the first catch ends it.
    let mut g = Game::new(&house, 24);
    g.set_difficulty(&house, 2);
    g.players[0].present = true;
    g.keeper.pos = v3(8.0, 0.0, 10.0);
    g.keeper.state = KState::Chase;
    g.keeper.target = 1;
    g.players[0].pos = v3(8.0, 0.0, 10.4);
    for _ in 0..30 {
        g.step(&house, 1.0 / 30.0);
    }
    let one_battery = g
        .items
        .iter()
        .filter(|it| it.kind == BATTERY && !it.gone)
        .count()
        == 1;
    ok(
        g.phase == Phase::Lost && one_battery && !g.traps.is_empty(),
        "nightmare_one_night",
        &mut fails,
    );
    // He never stands stuck at the attic hatch: from the top of the ladder
    // he finds his way back down within half a minute.
    let mut g = Game::new(&house, 25);
    g.flags |= F_HATCH;
    g.hatch_open = 1.0;
    g.players[0].present = true;
    g.players[0].pos = v3(3.0, 0.0, 9.0);
    g.players[0].hidden = Some(0);
    g.keeper.pos = v3(8.0, 6.0, 9.0);
    g.keeper.state = KState::Patrol;
    g.day_time = 300.0;
    let mut left_attic = false;
    for _ in 0..(30 * 40) {
        g.step(&house, 1.0 / 30.0);
        // Down the ladder and round it, not back up it.
        left_attic |= g.keeper.pos.y < 4.0 && flat_dist(g.keeper.pos, v3(7.7, 0.0, 7.0)) > 2.5;
    }
    ok(left_attic, "keeper_leaves_attic", &mut fails);
    // A chase down the stairs reaches the bottom: replanning part way down
    // never turns him back to the top.
    let mut g = Game::new(&house, 4242);
    g.day = 5;
    g.flags = 5639;
    g.set_difficulty(&house, 0);
    g.players[0].present = true;
    g.players[0].pos = v3(9.6, 0.0, 5.7);
    g.players[0].crouch = true;
    g.keeper.pos = v3(9.3, 2.9, 1.0);
    g.keeper.state = KState::Chase;
    g.keeper.target = 1;
    // He saw them go down: he heads for where they were.
    g.keeper.last_seen = g.players[0].pos;
    g.day_time = 300.0;
    let mut low = 9.0f32;
    for _ in 0..(30 * 12) {
        g.step(&house, 1.0 / 30.0);
        low = low.min(g.keeper.pos.y);
        if g.players[0].down > 0.0 {
            low = 0.0;
            break;
        }
    }
    ok(low < 0.5, "keeper_chases_down_the_stairs", &mut fails);
    // A voice frame survives the wire: 100 ms at 16 kHz, well under the
    // room's 8 KB, and close to what was said.
    {
        let pcm: Vec<i16> = (0..1600)
            .map(|i| ((i as f32 * 0.055).sin() * 9000.0) as i16)
            .collect();
        let b = talk::pack(2, 7, v3(1.0, 2.0, 3.0), talk::Adpcm::default(), &pcm);
        let back = talk::unpack(&b);
        let err = back.as_ref().map(|pk| {
            let n = pk.pcm.len().min(pcm.len());
            let e: f32 = (0..n)
                .map(|i| (pk.pcm[i] as f32 - pcm[i] as f32).abs())
                .sum::<f32>()
                / n as f32;
            e
        });
        let shape = back
            .as_ref()
            .map(|pk| pk.from == 2 && pk.seq == 7 && pk.pcm.len() == 1600 && pk.pos.z == 3.0)
            .unwrap_or(false);
        ok(
            b.len() < 1000 && shape && err.unwrap_or(1e9) < 400.0,
            "voice_frame_round_trip",
            &mut fails,
        );
        let near = talk::place(
            v3(0.0, 1.6, 2.0),
            v3(0.0, 1.6, 0.0),
            v3(1.0, 0.0, 0.0),
            false,
        );
        let wall = talk::place(
            v3(0.0, 1.6, 2.0),
            v3(0.0, 1.6, 0.0),
            v3(1.0, 0.0, 0.0),
            true,
        );
        let far = talk::place(
            v3(0.0, 1.6, 12.0),
            v3(0.0, 1.6, 0.0),
            v3(1.0, 0.0, 0.0),
            false,
        );
        ok(
            wall.0 + wall.1 < near.0 + near.1 && far.0 + far.1 < near.0 + near.1,
            "voice_quieter_far_and_through_walls",
            &mut fails,
        );
        ok(
            clean_chat("hi\u{7}  there\n<script>") == "HI  THERESCRIPT"
                && clean_chat(&"A".repeat(300)).len() == 80,
            "chat_is_cleaned_and_capped",
            &mut fails,
        );
    }
    // What stops him. Each is tried in the hall: the Keeper four metres
    // off, you at the front door end with the thing in your hand.
    let armed = |kind: u8, seed: u32| -> Game {
        let mut g = Game::new(&house, seed);
        g.players[0].present = true;
        g.players[0].pos = v3(8.0, 0.0, 11.0);
        g.players[0].yaw = PI;
        g.keeper.pos = v3(8.0, 0.0, 7.0);
        g.keeper.yaw = 0.0;
        g.keeper.state = KState::Patrol;
        g.day_time = 30.0;
        if let Some(i) = g.items.iter().position(|it| it.kind == kind && !it.gone) {
            g.items[i].holder = 1;
            g.items[i].in_safe = false;
            g.items[i].charges = full_charges(kind);
        }
        g
    };
    // How long he stays stopped, and that he gets up angrier and goes to
    // where it came from.
    let stopped_for = |g: &mut Game, state: KState| -> (f32, bool) {
        let mut t = 0.0;
        let anger0 = g.keeper.anger;
        while g.keeper.state == state && t < 200.0 {
            g.step(&house, 1.0 / 30.0);
            t += 1.0 / 30.0;
        }
        let rose =
            g.events.iter().any(|e| e.kind == EV_RISE) || g.keeper.state == KState::Investigate;
        (t, rose && g.keeper.anger >= anger0)
    };
    {
        let mut g = armed(FLARE_GUN, 301);
        let from = g.players[0].eye();
        let at = g.keeper.pos.add(v3(0.0, 1.4, 0.0));
        g.act(&house, me, Act::Fire(from, at.sub(from)));
        let down = g.keeper.state == KState::Down;
        let (t, rose) = stopped_for(&mut g, KState::Down);
        line(
            out,
            &format!("flare:down {:.1} s, then {}", t, g.keeper.state.name()),
        );
        ok(
            down && (55.0..=65.0).contains(&t) && rose,
            "flare_drops_him_a_minute",
            &mut fails,
        );
        ok(g.keeper.anger >= 1, "flare_makes_him_angrier", &mut fails);
        // One shot: the gun is empty after.
        let empty = g
            .held_by(me)
            .map(|i| g.items[i].charges == 0)
            .unwrap_or(false);
        ok(empty, "flare_gun_one_shot", &mut fails);
        // A miss still wakes him: he goes to where it was fired.
        let mut g = armed(FLARE_GUN, 302);
        g.keeper.pos = v3(4.0, 3.0, 9.0);
        let from = g.players[0].eye();
        g.act(&house, me, Act::Fire(from, v3(0.0, 0.2, 1.0)));
        let mut went = false;
        for _ in 0..60 {
            g.step(&house, 1.0 / 30.0);
            went |= matches!(g.keeper.state, KState::Investigate | KState::Chase);
        }
        ok(
            went && g.keeper.state != KState::Down,
            "flare_miss_wakes_him",
            &mut fails,
        );
    }
    {
        let mut g = armed(SPRAY, 303);
        g.keeper.pos = v3(8.0, 0.0, 9.6);
        let from = g.players[0].eye();
        let face = g.keeper.pos.add(v3(0.0, 2.05, 0.0));
        g.act(&house, me, Act::Fire(from, face.sub(from)));
        let reel = g.keeper.state == KState::Reel;
        let (t, rose) = stopped_for(&mut g, KState::Reel);
        line(out, &format!("spray:reeled {:.1} s", t));
        ok(
            reel && (13.0..=17.0).contains(&t) && rose,
            "spray_reels_him",
            &mut fails,
        );
        // Out of reach the burst is wasted.
        let mut g = armed(SPRAY, 304);
        let from = g.players[0].eye();
        let face = g.keeper.pos.add(v3(0.0, 2.05, 0.0));
        g.act(&house, me, Act::Fire(from, face.sub(from)));
        let left = g.held_by(me).map(|i| g.items[i].charges).unwrap_or(0);
        ok(
            g.keeper.state != KState::Reel && left == 2,
            "spray_miss_is_wasted",
            &mut fails,
        );
        g.act(&house, me, Act::Fire(from, face.sub(from)));
        g.act(&house, me, Act::Fire(from, face.sub(from)));
        ok(g.held_by(me).is_none(), "spray_three_bursts", &mut fails);
    }
    {
        let mut g = armed(MUSIC_BOX, 305);
        let from = g.players[0].eye();
        g.act(&house, me, Act::Fire(from, v3(0.0, 0.0, -1.0)));
        let k0 = g.keeper.pos;
        let mut t = 0.0;
        while g.keeper.listen > 0.0 && t < 60.0 {
            g.step(&house, 1.0 / 30.0);
            t += 1.0 / 30.0;
        }
        let held = g.keeper.pos.sub(k0).len() < 0.05;
        line(out, &format!("musicbox:listened {:.1} s", t));
        ok(
            (7.0..=9.0).contains(&t) && held && g.keeper.state == KState::Investigate,
            "music_box_holds_him",
            &mut fails,
        );
        let before = g.keeper.listen;
        g.act(&house, me, Act::Fire(from, v3(0.0, 0.0, -1.0)));
        ok(
            g.keeper.listen == before,
            "music_box_once_a_night",
            &mut fails,
        );
    }
    // The gun is in a locked tin: shut to bare hands, open to the crowbar.
    // It holds one flare; the spare hidden in the house loads it again.
    {
        let mut g = Game::new(&house, 307);
        g.players[0].present = true;
        let gun = g
            .items
            .iter()
            .position(|it| it.kind == FLARE_GUN)
            .unwrap_or(0);
        g.players[0].pos = g.items[gun].pos;
        g.act(&house, me, Act::Use(Target::Item(gun as u8)));
        let shut = g.holding(me, FLARE_GUN).is_none();
        g.act(&house, me, Act::Use(Target::FlareBox));
        let still_shut = !g.has(F_FLAREBOX);
        let took_bar = take(&mut g, CROWBAR);
        g.players[0].pos = house.fix.flare_box;
        g.act(&house, me, Act::Use(Target::FlareBox));
        let opened = g.has(F_FLAREBOX);
        if let Some(i) = g.held_by(me) {
            g.items[i].holder = 0;
            g.items[i].pos = v3(0.0, -50.0, 0.0);
        }
        g.players[0].pos = g.items[gun].pos;
        g.act(&house, me, Act::Use(Target::Item(gun as u8)));
        let have = g.holding(me, FLARE_GUN).map(|i| g.items[i].charges);
        let from = g.players[0].eye();
        g.act(&house, me, Act::Fire(from, v3(0.0, 0.0, 1.0)));
        let fired = g.holding(me, FLARE_GUN).map(|i| g.items[i].charges);
        let flare = g.items.iter().position(|it| it.kind == FLARE && !it.gone);
        if let Some(f) = flare {
            g.players[0].pos = g.items[f].pos;
            g.act(&house, me, Act::Use(Target::Item(f as u8)));
        }
        let loaded = g.holding(me, FLARE_GUN).map(|i| g.items[i].charges);
        line(
            out,
            &format!(
                "flarebox:shut {} {}, crowbar {}, opened {}, gun {:?}, fired {:?}, reloaded {:?}",
                shut, still_shut, took_bar, opened, have, fired, loaded
            ),
        );
        ok(
            shut && still_shut
                && took_bar
                && opened
                && have == Some(1)
                && fired == Some(0)
                && loaded == Some(1),
            "flare_gun_in_the_tin",
            &mut fails,
        );
    }
    // Nightmare leaves you only the music box.
    {
        let mut g = Game::new(&house, 306);
        g.set_difficulty(&house, 2);
        let none = !g
            .items
            .iter()
            .any(|it| !it.gone && matches!(it.kind, FLARE_GUN | FLARE | SPRAY));
        let tune = g.items.iter().any(|it| !it.gone && it.kind == MUSIC_BOX);
        ok(none && tune, "nightmare_only_the_music_box", &mut fails);
    }
    // The story: nine stills of four to six seconds; the house holds still
    // while it plays, a snapshot carries its clock, and one SKIP ends it.
    {
        let holds_ok = film::SHOTS.len() == 9
            && film::SHOTS
                .iter()
                .all(|s| (4.0..=6.0).contains(&s.hold) && (1..=3).contains(&s.lines.len()));
        let mut g = Game::new(&house, 77);
        g.film = 0.0;
        let k0 = g.keeper.pos;
        let t0 = g.time;
        for _ in 0..120 {
            g.step(&house, 1.0 / 60.0);
        }
        let held = g.time == t0 && g.keeper.pos.sub(k0).len() < 1e-4 && (g.film - 2.0).abs() < 0.01;
        let mut j = Game::new(&house, 77);
        let _ = j.apply_snapshot(&g.snapshot(1), 0);
        let carried = (j.film - g.film).abs() < 0.02;
        g.act(&house, 2, Act::Skip);
        let skipped = g.film < 0.0;
        let mut whole = Game::new(&house, 78);
        whole.film = 0.0;
        for _ in 0..(film::length() * 60.0) as usize + 30 {
            whole.step(&house, 1.0 / 60.0);
        }
        line(
            out,
            &format!(
                "film: {} stills, {:.1} s; held {} carried {} skipped {} ends {}",
                film::SHOTS.len(),
                film::length(),
                held,
                carried,
                skipped,
                whole.film < 0.0
            ),
        );
        ok(
            holds_ok && held && carried && skipped && whole.film < 0.0,
            "film",
            &mut fails,
        );
    }
    // The house survives the wire: a snapshot read back is the same house.
    let mut a = Game::new(&house, 55);
    a.flags = F_POWER | F_CHAIN;
    a.keeper.pos = v3(3.25, 0.0, 7.5);
    a.door_want[2] = true;
    a.emit(EV_KNOCK, v3(1.0, 2.0, 3.0), 4);
    let text = a.snapshot(1);
    let mut b = Game::new(&house, 55);
    let r = b.apply_snapshot(&text, 0);
    let same = r.map(|(_, ev)| ev.len() == a.events.len()).unwrap_or(false)
        && b.flags == a.flags
        && b.keeper.pos.sub(a.keeper.pos).len() < 0.02
        && b.door_want[2]
        && b.items.len() == a.items.len();
    ok(same, "snapshot", &mut fails);
    line(out, &format!("snapshot_bytes:{}", text.len()));
    ok(text.len() < 8000, "snapshot_fits", &mut fails);

    // The renderer, offscreen.
    let (_, device) = match render::open_device() {
        Ok(d) => d,
        Err(why) => {
            line(out, &format!("gpu:none {why}"));
            return 1;
        }
    };
    let mut r = match Renderer::new(device, None, "rgba8unorm", &house.mesh.v, 64) {
        Ok(r) => r,
        Err(why) => {
            line(out, &format!("pipelines:failed {why}"));
            return 1;
        }
    };
    // The modelled people: read, on the GPU, or why not.
    if let Some(why) = r.people_error.as_ref() {
        line(out, &format!("people:failed {why}"));
        return 1;
    }
    if let Some(l) = people::report() {
        line(out, &l);
    }
    if let Some(l) = people::self_check() {
        line(out, &l);
        if l.contains("false") {
            return 1;
        }
    }
    r.set_cells(house.cells.clone());
    let (w, h) = (320u32, 180u32);
    if let Err(why) = r.resize(w, h) {
        line(out, &format!("resize:failed {why}"));
        return 1;
    }
    let (texh, target) = match r.offscreen_target(w, h) {
        Ok(t) => t,
        Err(why) => {
            line(out, &format!("target:failed {why}"));
            return 1;
        }
    };
    let mut app = App::new(
        1234,
        Settings {
            look: 1.0,
            volume: 0.0,
            voices: 1.0,
            quality: 1,
            invert: false,
            bright: 1.0,
            name: String::from("CHECK"),
            open_mic: false,
            figure: person::Look::DEFAULT,
        },
        net::SERVER,
    );
    app.screen = Screen::Play;
    app.me.light = true;
    app.me.pos = v3(8.0, 0.0, 10.5);
    app.me.yaw = 0.0;
    app.game.keeper.pos = v3(8.0, 0.0, 7.0);
    let mut colour = [0.0; 3];
    for f in 0..3 {
        let (eye, yaw, pitch) = app.me.eye(&app.house);
        let mut dynm = Mesh::new();
        let mut lights = Vec::new();
        let mut spots = Vec::new();
        let casters = app.scene(
            eye,
            yaw,
            pitch,
            &mut dynm,
            &mut lights,
            &mut spots,
            if f == 2 { Some(0.5) } else { None },
        );
        // Someone else in the hall, walking with a torch, the modelled way.
        let mut other = PlayerPub::empty();
        other.shown = v3(8.0, 0.0, 9.2);
        other.shown_yaw = 0.0;
        other.light = true;
        other.speed = 1.3;
        other.stride = 1.0;
        other.phase = f as f32;
        let before = dynm.verts();
        let look = person::Look::random(7 + f as u64);
        let room = app.house.room_at(other.shown.add(v3(0.0, 0.3, 0.0)));
        person::person(
            &mut dynm,
            &person::Pose::of(&other, f as f32),
            &look,
            room,
            true,
        );
        if f == 0 {
            line(
                out,
                &format!(
                    "people:drawn {} modelled {} carried vertices {}",
                    look.token(),
                    people::ready(),
                    dynm.verts() - before
                ),
            );
        }
        let mut ui = Ui::new((w as f32, h as f32), 1.0);
        ui.centre("DAY 1", 10.0, 2.0, INK);
        ui.note(STORY[0]);
        let v = View {
            view_proj: camera(eye, yaw, pitch, w as f32 / h as f32),
            eye,
            time: f as f32,
            ambient: 0.02,
            fog: 0.08,
            brightness: 1.0,
            fx: [0.0, 0.0, 0.0, 0.05],
            lights: &lights,
            spots: &spots,
            torch_shadow: !spots.is_empty(),
            beam: 1.0,
            pulse: 0.0,
            dynamic: &dynm.v,
            casters,
            text: &ui.v,
        };
        if let Err(why) = r.draw(&v, target) {
            line(out, &format!("draw:failed {why}"));
            return 1;
        }
        if f == 0 {
            line(
                out,
                &format!(
                    "dynamic:{} triangles, {} lights, {} torches",
                    dynm.verts() / 3,
                    lights.len(),
                    spots.len()
                ),
            );
        }
    }
    match r.read_back(texh, w, h) {
        Ok(c) => colour = c,
        Err(why) => line(out, &format!("readback:failed {why}")),
    }
    let lit = (colour[0] + colour[1] + colour[2]) / 3.0;
    line(out, &format!("frames:{}", r.frame_no));
    line(out, &format!("brightness:{:.0}", lit));
    ok(lit > 2.0, "picture", &mut fails);
    // Settings are kept.
    let runs = match kv::get("check-runs") {
        Ok(Some(b)) if b.len() == 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        _ => 0,
    } + 1;
    let saved = kv::set("check-runs", &runs.to_le_bytes()).is_ok();
    line(
        out,
        &format!("saved:{} runs:{}", if saved { "yes" } else { "no" }, runs),
    );
    line(
        out,
        &format!("ms:{}", (clock::monotonic_nanos() - started) / 1_000_000),
    );
    if fails.is_empty() {
        0
    } else {
        line(out, &format!("check:failed {}", fails.join(",")));
        1
    }
}

// ---- running -------------------------------------------------------------------

impl Guest for Component {
    fn run() -> i32 {
        let out = stdio::stdout();
        let mut opt = options();
        if opt.quick {
            return quick(&out);
        }
        let Ok(win) = window::create(
            "Hush",
            types::WindowSize {
                width: 1280,
                height: 720,
            },
        ) else {
            line(&out, "window:refused");
            return 1;
        };
        layout(win);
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
        let t0 = clock::monotonic_nanos();
        let mut settings = Settings::load();
        if let Some(n) = opt.name.as_ref() {
            settings.name = n.clone();
        }
        if let Some(l) = opt.look {
            settings.figure = l;
        }
        let seed = opt.seed.unwrap_or((t0 as u32) ^ 0x5eed_0001);
        let mut app = App::new(seed, settings, &opt.hub);
        app.level = opt.level;
        app.net.want_best = !opt.nobest;
        let gen_ms = (clock::monotonic_nanos() - t0) / 1_000_000;
        let mut r = match Renderer::new(
            device,
            Some((surface, format.clone())),
            "",
            &app.house.mesh.v,
            tex::SIZE,
        ) {
            Ok(r) => r,
            Err(why) => {
                line(&out, &why);
                return 1;
            }
        };
        if let Some(why) = r.people_error.as_ref() {
            line(&out, &format!("people:old {why}"));
        }
        if let Some(l) = people::report() {
            line(&out, &l);
        }
        r.scale = 1.0;
        r.set_cells(app.house.cells.clone());
        let touch_screen = matches!(screen::facts(win).input, screen::InputKind::Touch);
        let mut quality = Quality::new(opt.quality.unwrap_or(app.settings.quality), touch_screen);
        app.sound = Sound::open();
        if let Some(s) = app.sound.as_mut() {
            s.volume = app.settings.volume;
            s.voices_volume = app.settings.voices;
        }
        line(
            &out,
            &format!(
                "ready:{} ms house, {} triangles, format {}, sound {}",
                gen_ms,
                app.house.mesh.verts() / 3,
                format,
                if app.sound.is_some() { "on" } else { "none" }
            ),
        );

        // The first time, before anything else: a name for the others.
        // Not for check runs and scenes, which bring their own.
        let ask_name = app.settings.name.is_empty()
            && opt.screen.is_none()
            && opt.film.is_none()
            && !opt.quick
            && opt.tour.is_none();
        // Straight in, when asked (once there is a name).
        if ask_name {
            app.after_name = opt
                .host
                .clone()
                .map(|c| (true, c))
                .or_else(|| opt.join.clone().map(|c| (false, c)));
            app.screen = Screen::Name;
            text_entry::start(win);
            line(&out, "name:asked");
        } else if let Some(code) = opt.host.clone() {
            app.solo = false;
            app.net.join(&code);
            app.screen = Screen::Lobby;
        } else if let Some(code) = opt.join.clone() {
            app.solo = false;
            app.net.join_existing(&code);
            app.screen = Screen::Lobby;
        }
        let mut auto_start = opt.host.is_some() && !opt.wait;
        let shown = opt.screen.clone().unwrap_or_default();
        let set_scene = |app: &mut App, opt: &Options| {
            app.new_house(seed);
            app.game.day = opt.day;
            app.game.flags |= opt.flags;
            let mut left = opt.pieces;
            for it in app.game.items.iter_mut() {
                if it.kind == MAP_PIECE && left > 0 {
                    it.gone = true;
                    left -= 1;
                }
            }
            app.game.map_live = opt.map_live;
            app.me.map = opt.map;
            if let Some(d) = opt.dumb {
                app.game.dumb = d;
                app.game.dumb_up = d > 0.5;
            }
            if opt.slab {
                app.game.slab_by = 2;
                let d = D_SLAB as usize;
                app.game.door_want[d] = true;
                app.game.door_open[d] = 1.0;
            }
            if opt.flags & F_HATCH != 0 {
                app.game.hatch_open = 1.0;
            }
            if opt.flags & F_GARAGE != 0 {
                app.game.garage_lift = 1.0;
            }
            if let Some((p, yaw)) = opt.at {
                app.me.pos = p;
                app.me.yaw = yaw;
            }
            app.me.pitch = opt.pitch;
            app.me.light = opt.light;
            app.me.wake = 0.0;
            app.day_card = 0.0;
            if let Some(k) = opt.hold {
                if let Some(i) = app.game.items.iter().position(|it| it.kind == k) {
                    app.game.items[i].holder = 1;
                }
            }
            if let Some((p, chase)) = opt.keeper {
                app.game.keeper.pos = p;
                app.game.keeper.yaw = yaw_to(p, app.me.pos);
                app.game.keeper.state = if chase { KState::Chase } else { KState::Patrol };
                app.game.keeper.target = 1;
                app.game.day_time = 300.0;
            }
            if let Some(h) = opt.hide {
                if (h as usize) < app.house.hides.len() {
                    app.me.hidden = Some(h);
                    if opt.keeper.is_some() {
                        let eye = app.house.hides[h as usize].eye;
                        app.game.keeper.yaw = yaw_to(app.game.keeper.pos, eye);
                    }
                }
            }
            if opt.kneel {
                app.game.keeper.kneel = 1.0;
            }
            for &d in &opt.open_doors {
                if d < app.game.door_open.len() {
                    app.game.door_open[d] = 1.0;
                    app.game.door_want[d] = true;
                }
            }
            let k = &mut app.game.keeper;
            match opt.kpose {
                1 => {
                    k.state = KState::Down;
                    k.stop_for = 1.0e6;
                    k.fall = 1.0;
                }
                2 => {
                    k.state = KState::Reel;
                    k.stop_for = 1.0e6;
                    k.reel_k = 1.0;
                }
                3 => k.listen = 1.0e6,
                _ => {}
            }
            for (kind, p) in &opt.place {
                match kind.as_str() {
                    "pale" => {
                        app.game.flags |= F_CELLAR;
                        app.game.pale.pos = *p;
                        app.game.pale.yaw = yaw_to(*p, app.me.pos);
                    }
                    "trap" => app.game.traps.push(Trap {
                        pos: *p,
                        kind: 1,
                        armed: true,
                        door: 0,
                    }),
                    "glass" => app.game.traps.push(Trap {
                        pos: *p,
                        kind: 0,
                        armed: true,
                        door: 0,
                    }),
                    _ => app.glimpse = Some((*p, yaw_to(*p, app.me.pos), -1000.0, 1.0e6)),
                }
            }
            app.screen = Screen::Play;
        };
        match shown.as_str() {
            "lobby" => {
                app.screen = Screen::Lobby;
                app.net.code = String::from("k7m2q");
            }
            "howto" => app.screen = Screen::HowTo,
            "difficulty" => app.screen = Screen::Difficulty,
            "settings" => app.screen = Screen::Settings,
            "character" => {
                app.screen = Screen::Character;
                app.char_pose = opt.pose;
            }
            "join" => app.screen = Screen::Join,
            "win" => {
                set_scene(&mut app, &opt);
                app.screen = Screen::Won;
                app.win_how = String::from("OUT OF THE FRONT DOOR, INTO THE DARK");
                app.stats_line = String::from("DAY 3 OF 5    14:05    TAKEN 2 TIMES");
            }
            "lost" => {
                set_scene(&mut app, &opt);
                app.screen = Screen::Lost;
                app.stats_line = String::from("21:40    TAKEN 5 TIMES");
            }
            "caught" => {
                set_scene(&mut app, &opt);
                app.me.caught = Some(0.55);
            }
            "play" => set_scene(&mut app, &opt),
            _ => {
                // `start=N` goes through the lobby; the spots are taken once
                // the house starts.
                if (opt.at.is_some() || opt.keeper.is_some() || opt.tour.is_some())
                    && opt.start_at == 0
                {
                    set_scene(&mut app, &opt);
                }
            }
        }
        let still_shot = !shown.is_empty() && shown != "play";
        if opt.seen_film {
            app.film_seen = true;
        }
        // The story on its own, from the start or held at one still.
        if let Some((at, hold)) = opt.film {
            app.screen = Screen::Film;
            app.film_replay = true;
            app.film_hold = hold;
            app.film_t = at;
            app.film_cued = at;
            line(
                &out,
                &format!("film:open at {:.1}{}", at, if hold { " held" } else { "" }),
            );
        }

        let mut touch = Touch {
            seen: false,
            fingers: Vec::new(),
            stick: (0.0, 0.0),
            look: (0.0, 0.0),
            pressed: Vec::new(),
            held: Vec::new(),
            taps: Vec::new(),
            online: false,
            spots: Vec::new(),
            safe: [0.0; 4],
            stick_r: 80.0,
            recent: Vec::new(),
        };
        let mut logical = (1280.0f32, 720.0f32);
        let mut touch_tick = 0u32;
        let mut spots_told = false;
        let start = clock::monotonic_nanos();
        let mut last = start;
        let mut frames = 0u32;
        let mut busy = 0u64;
        let mut report = start;
        let mut fps = 0.0f32;
        let mut focus: Option<u32> = None;
        let mut prev_buttons: Vec<(u32, Rect)> = Vec::new();
        let mut told_buttons: Vec<u32> = Vec::new();
        let mut told_layout = String::new();
        let mut pause_done = false;
        let mut density_now = 1.0f32;
        let mut want_capture = false;
        let mut saved_ok = true;
        let mut placed = opt.start_at == 0;
        let mut tour: Option<Tour> = opt.tour.clone().map(|k| Tour {
            jobs: tour_jobs(&k, &app.house),
            at: 0,
            walk: None,
            wait: 2.0,
            phase: 0,
            done: false,
            flee: None,
            flee_t: 0.0,
            face_t: 0.0,
            stair_wait: 0.0,
            catches_seen: 0,
            hiding: None,
            hold_t: 0.0,
            replan: 0.0,
        });
        loop {
            let mut fr = Frame::default();
            while let Some(ev) = events::poll() {
                match ev {
                    types::Event::CloseRequested(_) => fr.closed = true,
                    types::Event::Resized(s) => {
                        fr.resized = Some((s.width.max(1) as f32, s.height.max(1) as f32))
                    }
                    types::Event::Pointer(p) if p.pressed => fr.clicks.push((p.x, p.y)),
                    types::Event::Key(k) if k.pressed => {
                        // Backspace goes in with the text, in the order it
                        // came: a phone's keyboard sends a correction as
                        // Backspaces and then the new word, often in one
                        // frame, and taking the text first and one
                        // Backspace after ate the last letter (K-1487).
                        if k.key.eq_ignore_ascii_case("backspace") {
                            fr.typed.push(BACK);
                        }
                        fr.keys.push(k.key.to_ascii_lowercase())
                    }
                    types::Event::TextInput(s) => fr.typed.push_str(&s),
                    _ => {}
                }
            }
            if fr.closed {
                break;
            }
            if let Some(s) = fr.resized {
                logical = s;
            }
            let now = clock::monotonic_nanos();
            let real_dt = (now - last) as f32 / 1e9;
            app.wall = now as f64 / 1e9;
            let dt = real_dt.clamp(0.0, 0.05);
            last = now;
            if quality.tick(real_dt.min(1.0)) {
                line(
                    &out,
                    &format!(
                        "quality:{} ({} px)",
                        LEVEL_NAMES[quality.level], LEVELS[quality.level].0 as u32
                    ),
                );
            }
            {
                let (px, bloom, _, _) = LEVELS[quality.level];
                r.bloom_on = bloom;
                if let Err(why) = r.set_budget(px) {
                    line(&out, &why);
                }
            }
            let secs = (now - start) as f32 / 1e9;
            if opt.seconds.is_some_and(|s| secs >= s) {
                break;
            }
            app.time += dt;
            // The window's size first: the words are laid out for it.
            if let Err(why) = r.prepare() {
                line(&out, &why);
                return 1;
            }
            let (sw, sh) = r.surface_size;
            let screen = (sw.max(1) as f32, sh.max(1) as f32);
            let density = (screen.0 / logical.0).max(0.5);
            density_now = density;
            let to_px = |p: (f32, f32)| (p.0 * density, p.1 * density);
            // No pointer, no hover: a button stays lit only while the
            // mouse is on it or a finger holds it, never after a tap.
            let hover = pointer::position(win).map(to_px);
            let fingers: Vec<(u64, f32, f32)> = touch::touches(win)
                .iter()
                .map(|t| (t.id, t.x * density, t.y * density))
                .collect();
            touch.online = app.net.online();
            touch_tick = touch_tick.wrapping_add(1);
            if touch_tick % 30 == 1 || touch.spots.is_empty() {
                let f = screen::facts(win);
                touch.safe = [
                    f.safe.top * density,
                    f.safe.right * density,
                    f.safe.bottom * density,
                    f.safe.left * density,
                ];
            }
            let spots = touch_layout(screen.0, screen.1, density, touch.safe);
            if touch.seen && (spots != touch.spots || !spots_told) {
                spots_told = true;
                // Where each control sits, in the window's points, so a
                // probe can check none is under a notch or too small.
                let mut l = String::from("touch:spots ");
                for (id, x, y, r, label) in &spots {
                    if touch_shown(*id, touch.online) {
                        l.push_str(&format!(
                            "{},{:.0},{:.0},{:.0};",
                            label,
                            x / density,
                            y / density,
                            r / density
                        ));
                    }
                }
                line(&out, &l);
            }
            touch.spots = spots;
            touch.stick_r = clamp((screen.0.min(screen.1) / density) * 0.16, 44.0, 72.0) * density;
            touch.update(
                &fingers,
                screen.0,
                screen.1,
                app.screen == Screen::Play
                    && !app.paused
                    && app.me.reading.is_none()
                    && app.me.pad.is_none(),
            );
            // A tap is counted once, when the finger lifts: the pointer
            // press the host also sends for it is dropped. Counting both
            // moved every + and - in Settings two steps and flipped every
            // switch twice, back where it was (K-1486). A mouse click is
            // never near a finger, so a computer's clicks all count.
            touch.note(&fingers, app.wall);
            let mut clicks: Vec<(f32, f32)> = fr
                .clicks
                .iter()
                .map(|c| to_px(*c))
                .filter(|&(x, y)| !touch.is_finger(x, y, 6.0 * density))
                .collect();
            clicks.extend(touch.taps.iter().copied());
            let pressed = |k: &str| fr.keys.iter().any(|x| x == k);
            let focus_now = focus;
            let clicked = |id: u32| {
                clicks
                    .iter()
                    .any(|(x, y)| prev_buttons.iter().any(|(b, r)| *b == id && r.hit(*x, *y)))
                    || (focus_now == Some(id) && (pressed("enter") || pressed("space")))
            };

            // The network.
            let incoming = app.net.poll(dt);
            for m in incoming {
                match m {
                    Incoming::Role => {
                        line(
                            &out,
                            &format!(
                                "room:{} player {} of {} here",
                                app.net.code,
                                app.net.me,
                                app.net.count()
                            ),
                        );
                        // A reconnect keeps where you are; only a fresh join starts in bed.
                        if !app.started {
                            app.me = Me::new(app.net.me);
                        }
                        app.send_me();
                    }
                    Incoming::Joined(p) => {
                        line(&out, &format!("peer-joined:{}", p));
                        // Said with their name, once their first word arrives.
                        app.greet[p as usize] = app.time.max(0.001);
                        app.send_me();
                        app.game.players[(p - 1) as usize].present = true;
                        if app.started && app.is_host() {
                            app.send_s = 0.0;
                        }
                    }
                    Incoming::Gone(p) => {
                        line(&out, &format!("peer-gone:{}", p));
                        let who = app.player_name(p);
                        app.chat_line(0, &format!("{} LEFT", who));
                        let pl = &mut app.game.players[(p - 1) as usize];
                        pl.present = false;
                        let pos = pl.pos;
                        let name = pl.name.clone();
                        if let Some(i) = app.game.held_by(p) {
                            app.game.items[i].holder = 0;
                            app.game.items[i].pos = pos;
                        }
                        app.say(&format!(
                            "{} LEFT THE HOUSE",
                            if name.is_empty() {
                                String::from("SOMEONE")
                            } else {
                                name
                            }
                        ));
                    }
                    Incoming::Host(p) => {
                        let rtt: Vec<String> = (1..=4usize)
                            .filter(|q| app.net.rtt[*q] > 0)
                            .map(|q| format!("{}:{}", q, app.net.rtt[q]))
                            .collect();
                        line(
                            &out,
                            &format!("host:chosen {} me {} rtt {}", p, app.net.me, rtt.join(",")),
                        );
                        if !app.started && matches!(app.screen, Screen::Lobby) {
                            app.host_was = p;
                            if p == app.me_n() {
                                let (seed, lvl, film, _) = app.go.take().unwrap_or((
                                    (clock::monotonic_nanos() as u32) ^ 0xbeef,
                                    app.level,
                                    false,
                                    0.0,
                                ));
                                app.start_hosting(seed, lvl, film, &out);
                                want_capture = true;
                            }
                        }
                    }
                    Incoming::Peer(t) => app.on_peer(&t, &out),
                    Incoming::Bytes(b) => {
                        if let Some(pk) = talk::unpack(&b) {
                            let p = pk.from as usize;
                            if pk.from != app.me_n() {
                                app.voice_rx[p] += 1;
                                app.speaking_t[p] = app.time;
                                app.voice_pos[p] = pk.pos;
                                if !app.muted[p] {
                                    if let Some(s) = app.sound.as_mut() {
                                        s.talk_push(p, &pk.pcm);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for q in 1..=4u8 {
                let here = q == app.me_n() || (app.net.online() && app.net.present[q as usize]);
                if !here {
                    app.game.players[(q - 1) as usize].present = false;
                }
            }
            if !placed && app.started {
                placed = true;
                if let Some((p, yaw)) = opt.at {
                    app.me.pos = p;
                    app.me.yaw = yaw;
                    app.me.wake = 0.0;
                }
                if let (Some((p, _)), true) = (opt.keeper, app.is_host()) {
                    app.game.keeper.pos = p;
                    app.game.keeper.state = KState::Patrol;
                }
            }
            let host_now = app.net.host();
            if app.started && host_now != app.host_was {
                line(&out, &format!("host:{} (was {})", host_now, app.host_was));
                if host_now == app.me_n() && app.net.online() {
                    app.say("THE HOST LEFT. YOUR MACHINE RUNS THE HOUSE NOW");
                    app.game.continue_events_after(app.last_ev);
                }
                app.host_was = host_now;
            }

            // Screens.
            let mut ui = Ui::new(screen, density);
            ui.hover = hover;
            ui.focus = focus;
            let mut menu_ids: Vec<u32> = Vec::new();
            // The key or tap that ends the story is not also the house's.
            let mut left_film = false;
            // Menus keep clear of the notch and the home bar too.
            ui.inset(touch.safe);
            let menu_screen = ui.screen;
            let full_px = ui.px;
            // On a touch screen menus start finger-sized (a button about 44
            // points tall) and shrink only where the screen is too short.
            if touch_screen || touch.seen {
                ui.px = ui.px.max((density * 3.4).round());
            }
            match app.screen {
                Screen::Name => {
                    take_typing(&mut app.name_typing, &fr.typed, 12, false);
                    let name = clean_name(&app.name_typing);
                    let ready = !name.is_empty();
                    if ready && (pressed("enter") || clicked(B_NAME_OK)) {
                        app.settings.name = name.clone();
                        let kept = app.settings.save();
                        text_entry::stop(win);
                        line(&out, &format!("name:set {} kept {}", name, kept));
                        match app.after_name.take() {
                            Some((true, code)) => {
                                app.solo = false;
                                app.net.join(&code);
                                app.screen = Screen::Lobby;
                            }
                            Some((false, code)) => {
                                app.solo = false;
                                app.net.join_existing(&code);
                                app.screen = Screen::Lobby;
                            }
                            None => app.screen = Screen::Title,
                        }
                    }
                    let c = ui.columns(49.0, 43.0, 7.0);
                    let px = c.px;
                    ui.left(&c);
                    ui.centre("HUSH", c.ly, px * 3.0, RED);
                    ui.centre(
                        "WHAT SHOULD THE OTHERS CALL YOU?",
                        c.ly + px * 30.0,
                        px,
                        INK,
                    );
                    ui.centre(
                        "YOU CAN CHANGE IT LATER IN SETTINGS",
                        c.ly + px * 42.0,
                        (px * 0.75).round().max(2.0),
                        DIM,
                    );
                    ui.right(&c);
                    let mut shown = app.name_typing.clone();
                    if (app.time * 2.0) as i32 % 2 == 0 && shown.chars().count() < 12 {
                        shown.push('_');
                    }
                    let top = c.ry;
                    let pw = (px * 100.0).min(c.w);
                    let pcx = if c.two { c.rx } else { menu_screen.0 * 0.5 };
                    ui.panel(pcx - pw * 0.5, top, pw, px * 22.0);
                    let np = font::fit(&shown, px * 2.0, pw - px * 6.0);
                    ui.centre(&shown, top + px * 5.0, np, PALE);
                    let items = [(B_NAME_OK, if ready { "THAT IS ME" } else { "TYPE A NAME" })];
                    ui.menu(&items, top + px * 30.0);
                    menu_ids = items.iter().map(|i| i.0).collect();
                }
                Screen::Title => {
                    if clicked(B_SOLO) {
                        app.screen = Screen::Difficulty;
                        focus = None;
                    } else if clicked(B_CREATE) {
                        app.solo = false;
                        let code = rand_code(clock::monotonic_nanos());
                        app.net.join(&code);
                        app.screen = Screen::Lobby;
                    } else if clicked(B_JOIN) {
                        app.screen = Screen::Join;
                        app.join_code.clear();
                        text_entry::start(win);
                    } else if clicked(B_HOWTO) {
                        app.screen = Screen::HowTo;
                    } else if clicked(B_SETTINGS) {
                        app.screen = Screen::Settings;
                    } else if clicked(B_CHARACTER) {
                        app.screen = Screen::Character;
                        line(
                            &out,
                            &format!("character:open {}", app.settings.figure.token()),
                        );
                    } else if clicked(B_STORY) {
                        app.screen = Screen::Film;
                        app.film_replay = true;
                        app.film_hold = false;
                        app.film_t = 0.0;
                        app.film_cued = -1.0;
                        line(&out, "film:replay");
                    }
                    // Two-column when short and wide: the name of the game
                    // on the left, the menu on the right.
                    let c = ui.columns(41.0, 7.0 * 16.0 - 3.0 + 13.0, 10.0);
                    let px = c.px;
                    ui.left(&c);
                    ui.centre("HUSH", c.ly, px * 4.0, RED);
                    ui.centre(
                        "FIVE DAYS. ONE HOUSE. SOMETHING THAT KEEPS IT.",
                        c.ly + px * 34.0,
                        px,
                        DIM,
                    );
                    ui.right(&c);
                    let items = [
                        (B_SOLO, "PLAY ALONE"),
                        (B_CREATE, "OPEN A HOUSE ONLINE"),
                        (B_JOIN, "JOIN A HOUSE BY CODE"),
                        (B_CHARACTER, "YOUR CHARACTER"),
                        (B_STORY, "THE STORY"),
                        (B_HOWTO, "HOW TO PLAY"),
                        (B_SETTINGS, "SETTINGS"),
                    ];
                    let end = ui.menu(&items, c.ry);
                    menu_ids = items.iter().map(|i| i.0).collect();
                    ui.centre(
                        &format!("YOU ARE {}", app.settings.name),
                        end + px * 3.0,
                        px,
                        DIM,
                    );
                }
                Screen::Character => {
                    let mut changed = false;
                    for row in 0..person::ROWS.len() {
                        let id = look_row_id(row);
                        if clicked(id) || clicked(id + 1) {
                            app.settings.figure.step(row, clicked(id));
                            changed = true;
                        }
                    }
                    if clicked(B_CHAR_RANDOM) {
                        app.settings.figure = person::Look::random(clock::monotonic_nanos());
                        changed = true;
                    }
                    if clicked(B_CHAR_POSE) {
                        app.char_pose = (app.char_pose + 1) % 4;
                    }
                    if changed {
                        let kept = app.settings.save_look();
                        line(
                            &out,
                            &format!(
                                "character:look {} kept {}",
                                app.settings.figure.token(),
                                kept
                            ),
                        );
                    }
                    if clicked(B_BACK) || pressed("escape") {
                        app.screen = Screen::Title;
                    }
                    // The figure has the left of a wide screen, the top of
                    // a tall one; the choices the rest, in one column or,
                    // when that would make them too small, two.
                    let (sw_, sh_) = menu_screen;
                    let wide = sw_ > sh_ * 1.1;
                    let full_px = ui.px;
                    let margin = (full_px * 3.0).min(sh_ * 0.04);
                    let (rx0, rw, top) = if wide {
                        (sw_ * 0.42, sw_ * 0.56, margin)
                    } else {
                        (sw_ * 0.04, sw_ * 0.92, sh_ * 0.46)
                    };
                    let room_h = sh_ - top - margin;
                    let n = person::ROWS.len() as f32;
                    // One column stacks the pose and SURPRISE ME on rows of
                    // their own, so both read at full size.
                    let one = 15.0 + (n + 3.0) * 14.5;
                    let two = 15.0 + ((n / 2.0).ceil() + 2.0) * 14.5;
                    let px_one = (room_h / one).floor().min(full_px).max(2.0);
                    let px_two = (room_h / two).floor().min(full_px).max(2.0);
                    let split = wide && px_one < full_px * 0.85 && px_two > px_one;
                    let px = if split { px_two } else { px_one };
                    ui.px = px;
                    let used = (if split { two } else { one }) * px;
                    let mut y = top + ((room_h - used) * 0.4).max(0.0);
                    let cx = rx0 + rw * 0.5;
                    let w = (px * if split { 190.0 } else { 96.0 }).min(rw);
                    ui.col = Some((cx, w));
                    ui.centre_at("YOUR CHARACTER", cx, y, px * 1.5, INK);
                    ui.col = None;
                    y += px * 15.0;
                    let small = px * 13.0;
                    let per = if split {
                        (person::ROWS.len() + 1) / 2
                    } else {
                        person::ROWS.len()
                    };
                    let colw = if split { (w - px * 3.0) * 0.5 } else { w };
                    // < LABEL VALUE > on every row, all at one size: the size
                    // the longest row fits at. Where that would be too small
                    // the label goes on a smaller line above the value.
                    let bw = colw - 2.0 * (small + px * 2.0);
                    let rows_n = person::ROWS.len();
                    let room_w = bw - px * 3.0;
                    let one = (0..rows_n)
                        .map(|r| {
                            let t = format!(
                                "{}  {}",
                                person::ROWS[r].0,
                                person::Look::longest_value(r)
                            );
                            font::fit(&t, px, room_w)
                        })
                        .fold(px, f32::min);
                    let two_lines = one < (px * 0.8).round().max(ui.least());
                    let pl = (0..rows_n)
                        .map(|r| font::fit(person::ROWS[r].0, (px * 0.42).round(), room_w))
                        .fold(px, f32::min)
                        .max(ui.least());
                    let pv = if two_lines {
                        (0..rows_n)
                            .map(|r| font::fit(person::Look::longest_value(r), px, room_w))
                            .fold((px * 0.85).floor(), f32::min)
                            .min(((px * 13.0 - px * 3.0 - pl * 7.0) / 7.0).floor())
                            .max(ui.least())
                    } else {
                        one
                    };
                    for (slot, &row) in LOOK_ORDER.iter().enumerate() {
                        let name = person::ROWS[row].0;
                        let id = look_row_id(row);
                        let (c, line_no) = (slot / per, slot % per);
                        let left = cx - w * 0.5 + c as f32 * (colw + px * 3.0);
                        let ry = y + line_no as f32 * px * 14.5;
                        ui.button(id, "<", left + small * 0.5, ry, small);
                        let mid = left + small + px * 2.0 + bw * 0.5;
                        ui.button(id + 1, "", mid, ry, bw);
                        ui.button(id + 1, ">", left + colw - small * 0.5, ry, small);
                        let value = app.settings.figure.value_name(row);
                        if two_lines {
                            let lw = ui.width(name, pl);
                            let top = ry + (px * 13.0 - pl * 7.0 - px * 1.0 - pv * 7.0) * 0.5;
                            ui.text(name, mid - lw * 0.5, top, pl, DIM);
                            let vw = ui.width(value, pv);
                            ui.text(value, mid - vw * 0.5, top + pl * 7.0 + px, pv, INK);
                        } else {
                            let t = format!("{}  {}", name, value);
                            let tw = ui.width(&t, pv);
                            ui.text(
                                &t,
                                mid - tw * 0.5,
                                ry + (px * 13.0 - pv * 7.0) * 0.5,
                                pv,
                                INK,
                            );
                        }
                        menu_ids.push(id + 1);
                    }
                    y += per as f32 * px * 14.5;
                    let pose =
                        ["STANDING", "WALKING", "RUNNING", "CROUCHING"][app.char_pose as usize];
                    if split {
                        let half = (w - px * 3.0) * 0.5;
                        let p = font::fit("CROUCHING", px, half - px * 4.0).min(font::fit(
                            "SURPRISE ME",
                            px,
                            half - px * 4.0,
                        ));
                        for (id, t, x) in [
                            (B_CHAR_POSE, pose, cx - w * 0.5 + half * 0.5),
                            (B_CHAR_RANDOM, "SURPRISE ME", cx + w * 0.5 - half * 0.5),
                        ] {
                            ui.button(id, "", x, y, half);
                            let tw = ui.width(t, p);
                            ui.text(t, x - tw * 0.5, y + (px * 13.0 - p * 7.0) * 0.5, p, INK);
                        }
                        y += px * 14.5;
                    } else {
                        ui.button(B_CHAR_POSE, pose, cx, y, w);
                        y += px * 14.5;
                        ui.button(B_CHAR_RANDOM, "SURPRISE ME", cx, y, w);
                        y += px * 14.5;
                    }
                    ui.button(B_BACK, "DONE", cx, y, w);
                    menu_ids.extend_from_slice(&[B_CHAR_POSE, B_CHAR_RANDOM, B_BACK]);
                    ui.px = full_px;
                }
                Screen::Join => {
                    take_typing(&mut app.join_code, &fr.typed.to_ascii_lowercase(), 5, false);
                    let ready = app.join_code.chars().count() >= 4;
                    if (pressed("enter") && ready) || clicked(B_JOIN_GO) {
                        if ready {
                            let code = app.join_code.to_ascii_lowercase();
                            app.net.join_existing(&code);
                            app.join_refused = false;
                            app.screen = Screen::Lobby;
                            text_entry::stop(win);
                        }
                    } else if pressed("escape") || clicked(B_BACK) {
                        app.screen = Screen::Title;
                        text_entry::stop(win);
                    }
                    let c = ui.columns(38.0, 59.0, 8.0);
                    let px = c.px;
                    ui.left(&c);
                    ui.centre("JOIN A HOUSE", c.ly, px * 2.0, INK);
                    if app.join_refused {
                        ui.centre("NO HOUSE WITH THAT CODE", c.ly + px * 20.0, px, RED);
                        ui.centre(
                            "CHECK IT WITH YOUR FRIEND AND TYPE IT AGAIN",
                            c.ly + px * 31.0,
                            (px * 0.75).round().max(2.0),
                            DIM,
                        );
                    } else {
                        ui.centre("TYPE THE CODE YOUR FRIEND SEES", c.ly + px * 20.0, px, DIM);
                    }
                    ui.right(&c);
                    let mut shown_code = app.join_code.clone();
                    if (app.time * 2.0) as i32 % 2 == 0 && shown_code.chars().count() < 5 {
                        shown_code.push('-');
                    }
                    let pcx = if c.two { c.rx } else { menu_screen.0 * 0.5 };
                    ui.panel(pcx - px * 30.0, c.ry, px * 60.0, px * 22.0);
                    ui.centre(&shown_code, c.ry + px * 5.0, px * 2.0, PALE);
                    let items = [(B_JOIN_GO, "JOIN"), (B_BACK, "BACK")];
                    ui.menu(&items, c.ry + px * 30.0);
                    menu_ids = items.iter().map(|i| i.0).collect();
                }
                Screen::Difficulty => {
                    let chosen = [(B_NORMAL, 0u8), (B_HARD, 1), (B_NIGHTMARE, 2)]
                        .iter()
                        .find(|(b, _)| clicked(*b))
                        .map(|(_, l)| *l);
                    if let Some(l) = chosen {
                        app.level = l;
                        app.solo = true;
                        app.net.close();
                        app.net.me = 1;
                        app.new_house((clock::monotonic_nanos() as u32) ^ 0xa11ce);
                        app.screen = Screen::Play;
                        want_capture = true;
                        line(&out, &format!("started:alone on {}", rules(l).name));
                        app.maybe_film();
                        if app.screen == Screen::Film {
                            line(&out, "film:start");
                        }
                    } else if clicked(B_BACK) || pressed("escape") {
                        app.screen = Screen::Title;
                    }
                    let c = ui.columns(14.0, 3.0 * 26.0 + 13.0, 8.0);
                    let px = c.px;
                    ui.left(&c);
                    ui.centre("HOW LONG CAN YOU LAST", c.ly, px * 2.0, INK);
                    ui.right(&c);
                    let items = [
                        (B_NORMAL, "NORMAL"),
                        (B_HARD, "HARD"),
                        (B_NIGHTMARE, "NIGHTMARE"),
                        (B_BACK, "BACK"),
                    ];
                    let mut y = c.ry;
                    let bx = if c.two { c.rx } else { menu_screen.0 * 0.5 };
                    for (i, (id, label)) in items.iter().enumerate() {
                        let w = (px * 80.0).min(ui.fit_w() * 0.92);
                        ui.button(*id, label, bx, y, w);
                        y += px * 15.0;
                        if let Some(words) = LEVEL_WORDS.get(i) {
                            let drawn = ui.centre(
                                words,
                                y,
                                (px * 0.75).round().max(2.0),
                                if i == 2 { RED } else { DIM },
                            );
                            y += (px * 11.0).max(drawn + px * 4.0);
                        }
                    }
                    menu_ids = items.iter().map(|i| i.0).collect();
                }
                Screen::Lobby => {
                    // A code nobody opened: back to the code, to type again.
                    if app.net.link == Link::NoHouse {
                        line(&out, &format!("join:refused no house {}", app.net.code));
                        app.join_code = app.net.code.to_ascii_uppercase();
                        app.join_refused = true;
                        app.net.close();
                        app.solo = true;
                        app.screen = Screen::Join;
                        text_entry::start(win);
                    }
                    let host = app.is_host();
                    if clicked(B_LEVEL) && host {
                        app.level = (app.level + 1) % 3;
                    }
                    let auto_now = auto_start && app.net.count() >= opt.start_at;
                    let going = app.go.is_some() || app.net.moving > 0.0;
                    if (clicked(B_START) || auto_now)
                        && host
                        && app.net.link == Link::Live
                        && !going
                    {
                        let by_hand = !auto_now;
                        auto_start = false;
                        let seed = (clock::monotonic_nanos() as u32) ^ 0xbeef;
                        // Opened straight into play by a test: no story.
                        let film = by_hand || opt.film.is_some();
                        if app.net.best && app.net.count() > 1 {
                            // The hub places the house for everyone and names
                            // the host; whoever it names builds this house.
                            app.go = Some((seed, app.level, film, app.time));
                            app.net
                                .send(&format!("G {} {} {}", seed, app.level, film as u8));
                            app.net.ask_play();
                            line(&out, &format!("play:asked {}", app.net.code));
                        } else {
                            app.start_hosting(seed, app.level, film, &out);
                            want_capture = true;
                        }
                    } else if let Some((seed, lvl, film, at)) = app.go {
                        // No word from the hub: start here, as before.
                        if app.time - at > 10.0 && app.net.lead.is_none() && host {
                            line(&out, "play:no answer from the hub, starting here");
                            app.start_hosting(seed, lvl, film, &out);
                            want_capture = true;
                        }
                    } else if clicked(B_BACK) || pressed("escape") {
                        app.net.close();
                        app.screen = Screen::Title;
                    }
                    let here = (1..=4u8)
                        .filter(|q| {
                            if app.net.online() {
                                *q == app.net.me || app.net.present[*q as usize]
                            } else {
                                *q == app.me_n()
                            }
                        })
                        .count() as f32;
                    let buttons = if host && app.go.is_none() && app.net.moving <= 0.0 {
                        3.0
                    } else {
                        1.0
                    };
                    let c = ui.columns(
                        84.0,
                        0.8 * (14.0 + 13.0 * here) + 2.0 + 16.0 + buttons * 16.0 - 3.0,
                        8.0,
                    );
                    let px = c.px;
                    ui.left(&c);
                    let pcx = if c.two { c.lx } else { menu_screen.0 * 0.5 };
                    ui.centre("THE HOUSE", c.ly, px * 2.0, INK);
                    let starting = app.go.is_some() || app.net.moving > 0.0;
                    let status = match &app.net.link {
                        _ if starting => String::from("STARTING..."),
                        Link::Connecting => String::from("KNOCKING..."),
                        Link::Live => String::from("THE DOOR IS OPEN"),
                        Link::Full => String::from("THAT HOUSE IS FULL"),
                        Link::NoHouse => String::from("NO HOUSE WITH THAT CODE"),
                        Link::Failed(why) => {
                            format!("CANNOT REACH THE HOUSE: {}", why.to_ascii_uppercase())
                        }
                        Link::Off => String::from("NOT CONNECTED"),
                    };
                    ui.centre(
                        &status,
                        c.ly + px * 20.0,
                        px,
                        if app.net.link == Link::Live || starting {
                            DIM
                        } else {
                            RED
                        },
                    );
                    // Copy the code, or a link that opens straight into
                    // this house (the tab says where Hush was opened from).
                    let now_s = clock::monotonic_nanos() as f64 / 1e9;
                    let code_up = app.net.code.to_ascii_uppercase();
                    let link = opt
                        .link
                        .as_ref()
                        .map(|l| format!("{}?arg=join%3D{}", l, app.net.code));
                    for (id, text) in [
                        (B_COPY_CODE, Some(code_up.clone())),
                        (B_COPY_LINK, link.clone()),
                    ] {
                        if let (true, Some(t)) = (clicked(id), text) {
                            let ok = clipboard::write_text(&t).is_ok();
                            line(
                                &out,
                                &format!("copy:{} {}", if ok { "ok" } else { "refused" }, t),
                            );
                            app.copied = Some((id, now_s, ok));
                        }
                    }
                    let said = |id: u32, label: &'static str| -> &'static str {
                        match app.copied {
                            Some((c, t, ok)) if c == id && now_s - t < 1.6 => {
                                if ok {
                                    "COPIED"
                                } else {
                                    "COULD NOT COPY"
                                }
                            }
                            _ => label,
                        }
                    };
                    let ptop = c.ly + px * 34.0;
                    let pw = (px * 100.0).min(c.w);
                    ui.panel(pcx - pw * 0.5, ptop, pw, px * 50.0);
                    ui.centre("HOUSE CODE", ptop + px * 4.0, px, DIM);
                    // Inside the panel, whatever the code's length.
                    let cp = font::fit(&code_up, px * 2.4, pw - px * 8.0);
                    ui.centre(&code_up, ptop + px * 13.5, cp, PALE);
                    let by = ptop + px * 34.0;
                    let half = (pw - px * 12.0) * 0.5;
                    if link.is_some() {
                        ui.button(
                            B_COPY_CODE,
                            said(B_COPY_CODE, "COPY CODE"),
                            pcx - px * 2.0 - half * 0.5,
                            by,
                            half,
                        );
                        ui.button(
                            B_COPY_LINK,
                            said(B_COPY_LINK, "COPY LINK"),
                            pcx + px * 2.0 + half * 0.5,
                            by,
                            half,
                        );
                    } else {
                        ui.button(
                            B_COPY_CODE,
                            said(B_COPY_CODE, "COPY CODE"),
                            pcx,
                            by,
                            pw * 0.6,
                        );
                    }
                    ui.right(&c);
                    let rcx = if c.two { c.rx } else { menu_screen.0 * 0.5 };
                    let mut y = if c.two { c.ry } else { c.ly + px * 92.0 };
                    y = draw_roster(&mut ui, &app, rcx, y, px, false);
                    y += px * 4.0;
                    let level_label = format!("DIFFICULTY: {}", rules(app.level).name);
                    let items: Vec<(u32, &str)> = if host && !starting {
                        vec![
                            (B_LEVEL, level_label.as_str()),
                            (B_START, "START"),
                            (B_BACK, "LEAVE"),
                        ]
                    } else {
                        vec![(B_BACK, "LEAVE")]
                    };
                    if !host {
                        ui.centre("WAITING FOR THE HOST TO START", y, px, DIM);
                        y += px * 12.0;
                    } else {
                        ui.centre("SEND THE CODE. UP TO FOUR IN ONE HOUSE.", y, px, DIM);
                        y += px * 12.0;
                    }
                    ui.menu(&items, y);
                    menu_ids = items.iter().map(|i| i.0).collect();
                }
                Screen::HowTo => {
                    if clicked(B_BACK) || pressed("escape") {
                        app.screen = if app.started {
                            Screen::Play
                        } else {
                            Screen::Title
                        };
                    }
                    // The words wrap to their column at a readable size; the
                    // size is the largest at which everything fits.
                    let wide = menu_screen.0 > menu_screen.1 * 1.35;
                    let colw = menu_screen.0 * if wide { 0.45 } else { 0.94 };
                    let least = ui.least();
                    let start_px = ui.px;
                    let mut pick = (start_px, Vec::new());
                    let mut cand = start_px;
                    while cand >= 2.0 {
                        let bp = (cand * 0.8).round().max(least);
                        let lines = ui.wrap(HOWTO, bp, colw);
                        let left = 22.0 + lines.len() as f32 * bp * 10.0 / cand;
                        let right = 9.0 * (bp * 10.0 / cand) + 4.0 + 13.0;
                        let room = menu_screen.1 * 0.92;
                        let fits = if wide {
                            left.max(right) * cand <= room
                        } else {
                            (left + 4.0 + right) * cand <= room
                        };
                        pick = (cand, lines);
                        if fits {
                            break;
                        }
                        cand -= 1.0;
                    }
                    let (want_px, lines) = pick;
                    let bp = (want_px * 0.8).round().max(least);
                    let left = 22.0 + lines.len() as f32 * bp * 10.0 / want_px;
                    let right = 9.0 * (bp * 10.0 / want_px) + 4.0 + 13.0;
                    ui.px = want_px;
                    let c = ui.columns(left, right, 4.0);
                    let px = c.px;
                    ui.left(&c);
                    ui.centre("HOW TO PLAY", c.ly, px * 2.0, INK);
                    let mut y = c.ly + px * 22.0;
                    for l in &lines {
                        if !l.is_empty() {
                            let cx = if c.two { c.lx } else { menu_screen.0 * 0.5 };
                            let w = ui.width(l, bp);
                            ui.text(l, cx - w * 0.5, y, bp, INK);
                        }
                        y += bp * 10.0;
                    }
                    ui.right(&c);
                    let mut y = if c.two { c.ry } else { y + px * 4.0 };
                    let kx = if c.two { c.rx } else { menu_screen.0 * 0.5 };
                    let rows: [(&str, &str); 10] = [
                        ("MOUSE", "LOOK"),
                        ("W A S D", "WALK"),
                        ("SHIFT", "RUN (HE HEARS IT)"),
                        ("C", "CROUCH (SILENT)"),
                        ("E, CLICK", "TAKE, OPEN, HIDE, READ"),
                        ("F", "TORCH"),
                        ("G, Q", "DROP, THROW"),
                        ("R", "FIT A BATTERY"),
                        ("M", "THE CHALK MAP"),
                        ("ESC", "PAUSE"),
                    ];
                    // Keys and what they do, both halves fitted to the column.
                    let widest = rows
                        .iter()
                        .map(|(k, v)| ui.width(k, 1.0).max(ui.width(v, 1.0)))
                        .fold(0.0f32, f32::max);
                    let _ = widest;
                    // The keys right-aligned to a gap, what they do after it:
                    // the pair centred on the column, fitted across it.
                    let wk = rows
                        .iter()
                        .map(|(k, _)| ui.width(k, 1.0))
                        .fold(0.0f32, f32::max);
                    let wv = rows
                        .iter()
                        .map(|(_, v)| ui.width(v, 1.0))
                        .fold(0.0f32, f32::max);
                    let kp = ((px * 0.8).round())
                        .min((ui.fit_w() * 0.98 / (wk + wv + 6.0)).floor())
                        .max(ui.least());
                    let x0 = kx - (wk + wv + 6.0) * kp * 0.5;
                    for (k, v) in rows {
                        let kw = ui.width(k, kp);
                        ui.text(k, x0 + wk * kp - kw, y, kp, [0.9, 0.6, 0.4, 1.0]);
                        ui.text(v, x0 + (wk + 6.0) * kp, y, kp, INK);
                        y += kp * 10.0;
                    }
                    ui.menu(&[(B_BACK, "BACK")], y + px * 4.0);
                    menu_ids = vec![B_BACK];
                }
                Screen::Settings => {
                    let mut changed = false;
                    if app.name_edit {
                        take_typing(&mut app.settings.name, &fr.typed, 12, false);
                        if pressed("enter") {
                            app.name_edit = false;
                            text_entry::stop(win);
                            changed = true;
                        }
                    }
                    if clicked(B_LOOK_DOWN) {
                        app.settings.look = (app.settings.look - 0.25).max(0.25);
                        changed = true;
                    }
                    if clicked(B_LOOK_UP) {
                        app.settings.look = (app.settings.look + 0.25).min(4.0);
                        changed = true;
                    }
                    if clicked(B_VOL_DOWN) {
                        app.settings.volume = (app.settings.volume - 0.1).max(0.0);
                        changed = true;
                    }
                    if clicked(B_VOL_UP) {
                        app.settings.volume = (app.settings.volume + 0.1).min(1.0);
                        changed = true;
                    }
                    if clicked(B_VOICE_DOWN) {
                        app.settings.voices = (app.settings.voices - 0.1).max(0.0);
                        changed = true;
                    }
                    if clicked(B_VOICE_UP) {
                        app.settings.voices = (app.settings.voices + 0.1).min(1.0);
                        changed = true;
                    }
                    if clicked(B_BRIGHT_DOWN) {
                        app.settings.bright = (app.settings.bright - 0.1).max(0.6);
                        changed = true;
                    }
                    if clicked(B_BRIGHT_UP) {
                        app.settings.bright = (app.settings.bright + 0.1).min(2.0);
                        changed = true;
                    }
                    if clicked(B_PIXELS) {
                        app.settings.quality = (app.settings.quality + 1) % 4;
                        quality.choose(app.settings.quality, touch.seen || touch_screen);
                        changed = true;
                    }
                    if clicked(B_INVERT) {
                        app.settings.invert = !app.settings.invert;
                        changed = true;
                    }
                    if clicked(B_MIC) {
                        app.settings.open_mic = !app.settings.open_mic;
                        changed = true;
                    }
                    if clicked(B_NAME) {
                        app.name_edit = !app.name_edit;
                        if app.name_edit {
                            app.name_before = app.settings.name.clone();
                            text_entry::start(win);
                        } else {
                            text_entry::stop(win);
                            changed = true;
                        }
                    }
                    if changed {
                        let n = clean_name(&app.settings.name);
                        app.settings.name = if n.is_empty() {
                            app.name_before.clone()
                        } else {
                            n
                        };
                        saved_ok = app.settings.save();
                        if let Some(s) = app.sound.as_mut() {
                            s.volume = app.settings.volume;
                            s.voices_volume = app.settings.voices;
                        }
                    }
                    if (clicked(B_BACK) || pressed("escape")) && !app.name_edit {
                        app.screen = if app.started {
                            Screen::Play
                        } else {
                            Screen::Title
                        };
                    }
                    let c = ui.columns(26.0 + 4.0 * 16.0 - 3.0, 5.0 * 16.0 - 3.0 + 12.0, 3.0);
                    let px = c.px;
                    ui.left(&c);
                    let sx = if c.two { c.lx } else { menu_screen.0 * 0.5 };
                    ui.centre("SETTINGS", c.ly, px * 2.0, INK);
                    let s = &app.settings;
                    let rows = [
                        (format!("LOOK SPEED {:.2}", s.look), B_LOOK_DOWN, B_LOOK_UP),
                        (
                            format!("GAME {}", (s.volume * 10.0).round() as i32),
                            B_VOL_DOWN,
                            B_VOL_UP,
                        ),
                        (
                            format!("VOICES {}", (s.voices * 10.0).round() as i32),
                            B_VOICE_DOWN,
                            B_VOICE_UP,
                        ),
                        (
                            format!("BRIGHTNESS {:.1}", s.bright),
                            B_BRIGHT_DOWN,
                            B_BRIGHT_UP,
                        ),
                    ];
                    let mut y = c.ly + px * 26.0;
                    let bw = px * 14.0;
                    // The label between its - and +, all inside the column.
                    let widest = rows
                        .iter()
                        .map(|(l, _, _)| ui.width(l, 1.0))
                        .fold(0.0f32, f32::max);
                    let lp = px.min(((ui.fit_w() - bw * 4.0) / widest).floor()).max(1.0);
                    let lw = widest * lp;
                    for (label, down, up) in rows.iter() {
                        ui.centre_at(label, sx, y + (px * 13.0 - lp * 7.0) * 0.5, lp, INK);
                        ui.button(*down, "-", sx - lw * 0.5 - bw, y, bw);
                        ui.button(*up, "+", sx + lw * 0.5 + bw, y, bw);
                        y += px * 16.0;
                    }
                    ui.right(&c);
                    let y = if c.two { c.ry } else { y - px * 2.0 + px * 3.0 };
                    let name_label = if app.name_edit {
                        format!("NAME: {}_  (ENTER)", app.settings.name)
                    } else {
                        format!("NAME: {}", app.settings.name)
                    };
                    let items = [
                        (
                            B_PIXELS,
                            format!("QUALITY: {}", app.settings.quality_name()),
                        ),
                        (
                            B_INVERT,
                            format!(
                                "INVERT LOOK: {}",
                                if app.settings.invert { "ON" } else { "OFF" }
                            ),
                        ),
                        (B_NAME, name_label),
                        (
                            B_MIC,
                            String::from(if app.settings.open_mic {
                                "VOICE: MIC ALWAYS OPEN"
                            } else {
                                "VOICE: HOLD V TO TALK"
                            }),
                        ),
                        (B_BACK, String::from("BACK")),
                    ];
                    let refs: Vec<(u32, &str)> =
                        items.iter().map(|(i, s)| (*i, s.as_str())).collect();
                    let end = ui.menu(&refs, y);
                    menu_ids = vec![
                        B_LOOK_DOWN,
                        B_LOOK_UP,
                        B_VOL_DOWN,
                        B_VOL_UP,
                        B_BRIGHT_DOWN,
                        B_BRIGHT_UP,
                        B_PIXELS,
                        B_INVERT,
                        B_NAME,
                        B_BACK,
                    ];
                    if !saved_ok {
                        ui.centre("SETTINGS WILL NOT BE KEPT: NO STORAGE", end, px, DIM);
                    }
                }
                Screen::Won | Screen::Lost => {
                    if clicked(B_AGAIN) {
                        if app.net.online() && !app.is_host() {
                            app.screen = Screen::Play;
                        } else {
                            app.new_house((clock::monotonic_nanos() as u32) ^ 0x77);
                            app.screen = Screen::Play;
                            want_capture = true;
                        }
                    } else if clicked(B_QUIT) {
                        app.net.close();
                        app.started = false;
                        app.screen = Screen::Title;
                    }
                    let c = ui.columns(53.0, 29.0, 12.0);
                    let px = c.px;
                    ui.left(&c);
                    let won = app.screen == Screen::Won;
                    if won {
                        ui.centre(
                            if app.game.has(F_REST) {
                                "SHE IS AT REST"
                            } else {
                                "YOU GOT OUT"
                            },
                            c.ly,
                            px * 3.0,
                            PALE,
                        );
                        ui.centre(&app.win_how.clone(), c.ly + px * 30.0, px, INK);
                    } else {
                        ui.centre("THE HOUSE KEEPS YOU", c.ly, px * 3.0, RED);
                        ui.centre(
                            "THE SIXTH MORNING CAME. YOU ARE NOT A GUEST ANY MORE.",
                            c.ly + px * 30.0,
                            px,
                            INK,
                        );
                    }
                    ui.centre(&app.stats_line.clone(), c.ly + px * 46.0, px, DIM);
                    ui.right(&c);
                    let items = [
                        (
                            B_AGAIN,
                            if app.net.online() {
                                "BACK TO THE HOUSE"
                            } else {
                                "PLAY AGAIN"
                            },
                        ),
                        (B_QUIT, "TITLE"),
                    ];
                    ui.menu(&items, c.ry);
                    menu_ids = items.iter().map(|i| i.0).collect();
                }
                Screen::Film => {
                    // The clock: the host's (the house waits on it), a
                    // joiner's own kept close to the host's, or this
                    // machine's alone when it was asked for from the title.
                    let len = film::length();
                    let shared = !app.film_replay && app.started;
                    let mut ended = false;
                    if app.film_hold {
                    } else if !shared {
                        app.film_t += dt;
                    } else if app.is_host() {
                        if app.game.film < 0.0 {
                            ended = true;
                        } else {
                            app.film_t = app.game.film;
                        }
                    } else if app.game.film < 0.0 {
                        ended = true;
                        if app.film_t < len - 0.6 {
                            app.say("THE STORY WAS SKIPPED");
                        }
                    } else {
                        app.film_t += dt;
                        if (app.game.film - app.film_t).abs() > 0.4 {
                            app.film_t = app.game.film;
                        }
                    }
                    if app.film_t >= len {
                        ended = true;
                    }
                    // Its sounds, as the clock passes them.
                    if !app.film_hold {
                        let (a, b) = (app.film_cued, app.film_t);
                        if b > a {
                            for i in 0..film::SHOTS.len() {
                                let s0 = film::start_of(i);
                                let s1 = s0 + film::SHOTS[i].hold;
                                if b < s0 || a >= s1 {
                                    continue;
                                }
                                for (snd, gain) in film::cues(i, a - s0, b - s0) {
                                    if let Some(s) = app.sound.as_mut() {
                                        s.play(snd, gain);
                                    }
                                }
                            }
                        }
                        app.film_cued = b;
                    }
                    // Anyone can end it: a tap, a click, Escape, Space or
                    // Enter (not in the first moment, so the click that
                    // started the house does not end its story too).
                    let skip = app.film_t > 0.4
                        && !app.film_hold
                        && (!clicks.is_empty()
                            || pressed("escape")
                            || pressed("space")
                            || pressed("enter"));
                    if skip {
                        if shared {
                            app.act(Act::Skip);
                        }
                        line(&out, &format!("film:skipped at {:.1}", app.film_t));
                        app.film_over();
                    } else if ended {
                        line(&out, &format!("film:ended at {:.1}", app.film_t));
                        app.film_over();
                    } else if let Some((i, local)) = film::find(app.film_t) {
                        if i != app.film_told {
                            app.film_told = i;
                            line(&out, &format!("film:shot {} at {:.1}", i + 1, app.film_t));
                        }
                        draw_film(
                            &mut ui,
                            i,
                            local,
                            shared && app.net.online(),
                            touch_screen || touch.seen,
                            touch.safe,
                        );
                    }
                    if app.screen != Screen::Film {
                        left_film = true;
                        want_capture = app.started;
                    }
                }
                Screen::Play => {}
            }
            ui.px = full_px;
            ui.col = None;
            ui.whole();
            if app.screen != Screen::Play && !matches!(app.screen, Screen::Won | Screen::Lost) {
                // Menus with the keys.
                if pressed("arrowdown") || pressed("tab") {
                    let i = focus
                        .and_then(|f| menu_ids.iter().position(|x| *x == f))
                        .map(|i| (i + 1) % menu_ids.len().max(1))
                        .unwrap_or(0);
                    focus = menu_ids.get(i).copied();
                }
                if pressed("arrowup") {
                    let n = menu_ids.len().max(1);
                    let i = focus
                        .and_then(|f| menu_ids.iter().position(|x| *x == f))
                        .map(|i| (i + n - 1) % n)
                        .unwrap_or(0);
                    focus = menu_ids.get(i).copied();
                }
            }

            // Playing.
            let mut scare_k: Option<f32> = None;
            let mut fx = [0.0f32, 0.0, 0.0, 0.03];
            let mut prompt: Option<String> = None;
            if app.screen == Screen::Play && app.started && !left_film {
                let me = app.me_n();
                let captured = pointer::captured(win);
                if want_capture && !touch.seen && !opt.stay {
                    let _ = pointer::capture(win);
                    want_capture = false;
                }
                let modal = app.me.reading.is_some() || app.me.pad.is_some();
                if pressed("escape") && app.chat_open {
                    // Escape drops the line being typed; it does not pause.
                    app.chat_open = false;
                    app.chat_text.clear();
                    text_entry::stop(win);
                } else if pressed("escape") {
                    if modal {
                        app.me.reading = None;
                        app.me.pad = None;
                    } else {
                        app.paused = !app.paused;
                        if app.paused {
                            pointer::release(win);
                        } else {
                            want_capture = true;
                        }
                    }
                }
                if touch.pressed.contains(&T_PAUSE) {
                    app.paused = !app.paused;
                }
                // Solo stops the world while the pointer is away; online it
                // never stops.
                let desktop_idle = !captured && !touch.seen && !opt.stay && app.solo;
                let frozen = app.solo && (app.paused || desktop_idle);
                app.waiting_click = desktop_idle && !app.paused && !modal;
                if app.paused {
                    if clicked(B_RESUME) {
                        app.paused = false;
                        want_capture = true;
                    } else if clicked(B_PAUSE_SETTINGS) {
                        app.screen = Screen::Settings;
                    } else if clicked(B_HOWTO) {
                        app.screen = Screen::HowTo;
                    } else if clicked(B_MIC) {
                        app.settings.open_mic = !app.settings.open_mic;
                        saved_ok = app.settings.save();
                    } else if let Some(q) = (1..=4u32).find(|q| clicked(B_MUTE + q)) {
                        app.muted[q as usize] = !app.muted[q as usize];
                        line(
                            &out,
                            &format!("mute:player {} {}", q, app.muted[q as usize]),
                        );
                    } else if clicked(B_QUIT) {
                        app.mic.close();
                        app.chat.clear();
                        app.net.close();
                        app.started = false;
                        app.paused = false;
                        app.screen = Screen::Title;
                        pointer::release(win);
                    }
                } else if !captured && !touch.seen && !opt.stay && !clicks.is_empty() && !modal {
                    let _ = pointer::capture(win);
                    clicks.clear();
                }

                // The host's world.
                let host = app.is_host();
                let g_dt = if frozen || opt.freeze { 0.0 } else { dt };
                // Me, into the house's list.
                {
                    let held = app.game.held_by(me).map(|i| app.game.items[i].kind);
                    let (eye, yaw, pitch) = app.me.eye(&app.house);
                    let _ = eye;
                    let name = app.settings.name.clone();
                    let pl = &mut app.game.players[(me - 1) as usize];
                    pl.present = true;
                    pl.name = name;
                    pl.pos = if let Some(h) = app.me.hidden {
                        app.house.hides[h as usize].exit
                    } else {
                        app.me.pos
                    };
                    pl.yaw = yaw;
                    pl.pitch = pitch;
                    pl.light = app.me.light && app.me.battery > 0.0;
                    pl.crouch = app.me.crouch;
                    pl.run = app.me.run;
                    pl.hidden = app.me.hidden;
                    pl.item = held;
                    if app.me.caught.is_some() || app.me.escaped.is_some() {
                        pl.hidden = None;
                    }
                }
                if host {
                    if opt.tame && app.game.keeper.state != KState::Chase {
                        app.game.keeper.grace = 5.0;
                    }
                    app.game.step(&app.house, g_dt);
                    let fresh: Vec<Ev> = app
                        .game
                        .events
                        .iter()
                        .filter(|e| e.id > app.last_ev)
                        .copied()
                        .collect();
                    for e in fresh {
                        app.last_ev = app.last_ev.max(e.id);
                        app.on_event(e, &out);
                    }
                    app.send_s -= dt;
                    if app.net.online() && app.send_s <= 0.0 {
                        app.seq += 1;
                        app.game.sent_at = app.wall;
                        let s = app.game.snapshot(app.seq);
                        app.net.send(&s);
                        app.send_s = if opt.oldnet { 0.1 } else { 0.05 };
                    }
                } else {
                    app.game.animate(dt);
                    // Him and the pale thing, as the host last said, drawn
                    // 100 ms behind so every word is between two others.
                    app.ktrack.tick(app.wall);
                    app.ptrack.tick(app.wall);
                    match app.ktrack.at(app.wall) {
                        Some((p, y, ht)) if !opt.oldnet => {
                            app.game.keeper.pos = p;
                            app.game.keeper.yaw = y;
                            app.k_host_t = ht;
                        }
                        _ => app.game.glide_keeper(dt),
                    }
                    if let Some((p, y, _)) = app.ptrack.at(app.wall).filter(|_| !opt.oldnet) {
                        app.game.pale.pos = p;
                        app.game.pale.yaw = y;
                    }
                }
                // The others, where this machine shows them, walking only as
                // fast as they really move.
                let me_i = app.me_n().saturating_sub(1) as usize;
                for q in 0..4 {
                    app.tracks[q].tick(app.wall);
                    if q == me_i || !app.game.players[q].present {
                        continue;
                    }
                    let pl = &app.game.players[q];
                    let (p, y) = app.tracks[q]
                        .at(app.wall)
                        .filter(|_| !opt.oldnet)
                        .map(|(p, y, _)| (p, y))
                        .unwrap_or((pl.pos, pl.yaw));
                    app.game.players[q].show(p, y, dt);
                }
                {
                    let kp = app.game.keeper.pos;
                    let j = kp.sub(app.k_prev).len();
                    if j < 2.5 {
                        app.k_jump = app.k_jump.max(j / real_dt.max(1e-3));
                    }
                    app.k_prev = kp;
                    for q in 0..4 {
                        let sp = app.game.players[q].shown;
                        let j = sp.sub(app.p_prev[q]).len();
                        if j < 2.5 && q != me_i {
                            app.p_jump[q] = app.p_jump[q].max(j / real_dt.max(1e-3));
                        }
                        app.p_prev[q] = sp;
                    }
                }
                // For the proof: what every machine shows, once a second.
                app.sync_log_t -= dt;
                if app.net.online() && app.sync_log_t <= 0.0 {
                    app.sync_log_t = if opt.synclog { 0.1 } else { 1.0 };
                    let k = &app.game.keeper;
                    let ht = if app.is_host() {
                        app.game.time
                    } else {
                        app.k_host_t
                    };
                    let mut l = format!(
                        "sync:keeper {:.3},{:.3},{:.3} at {:.3} state {:?} host {}",
                        k.pos.x,
                        k.pos.y,
                        k.pos.z,
                        ht,
                        k.state,
                        app.is_host() as u8
                    );
                    // The fastest it was drawn moving between two frames:
                    // a snap shows as a speed nothing in the house has.
                    l.push_str(&format!(
                        " kjump {:.2} delay {:.3}",
                        app.k_jump,
                        app.ktrack.delay()
                    ));
                    app.k_jump = 0.0;
                    for q in 0..4 {
                        let pl = &app.game.players[q];
                        if q != me_i && pl.present {
                            l.push_str(&format!(
                                " p{} speed {:.2} phase {:.2} stride {:.2} jump {:.2}",
                                q + 1,
                                pl.speed,
                                pl.phase,
                                pl.stride,
                                app.p_jump[q]
                            ));
                        }
                        app.p_jump[q] = 0.0;
                    }
                    line(&out, &l);
                }
                app.send_p -= dt;
                if app.net.online() && app.send_p <= 0.0 {
                    app.send_me();
                    app.send_p = if opt.oldnet { 1.0 / 15.0 } else { 1.0 / 20.0 };
                }
                // For the proof: the round trip to the host, once a second.
                if opt.synclog && app.net.online() {
                    app.q_t -= dt;
                    if app.q_t <= 0.0 {
                        app.q_t = 1.0;
                        if !app.is_host() {
                            app.net.send(&format!("Q {} {:.4}", app.me_n(), app.wall));
                        }
                        line(
                            &out,
                            &format!(
                                "net:rtt room {} host {} to-host {}",
                                app.net.rtt[app.me_n() as usize],
                                app.net.host(),
                                app.net.rtt_to_host()
                            ),
                        );
                    }
                }
                // For the proof: a door opened and shut every few seconds,
                // and how long until this machine sees it move.
                if let Some(d) = opt.poke.map(|d| d as usize) {
                    if d < app.game.door_want.len() && app.time - app.started_at > 6.0 {
                        if let Some((pd, want, t0)) = app.poke_wait {
                            if app.game.door_want[pd] == want {
                                line(
                                    &out,
                                    &format!("door:seen {} {:.0}", pd, (app.wall - t0) * 1000.0),
                                );
                                app.poke_wait = None;
                            } else if app.wall - t0 > 3.0 {
                                line(&out, &format!("door:lost {}", pd));
                                app.poke_wait = None;
                            }
                        }
                        app.poke_t -= dt;
                        if app.poke_t <= 0.0 && app.poke_wait.is_none() {
                            app.poke_t = 3.0;
                            let want = !app.game.door_want[d];
                            app.poke_wait = Some((d, want, app.wall));
                            app.act(Act::Use(Target::Door(d as u8)));
                            if app.game.door_want[d] == want {
                                line(&out, &format!("door:seen {} 0", d));
                                app.poke_wait = None;
                            }
                        }
                    }
                }

                // Caught: his face, the dark, and waking again.
                if let Some(t) = app.me.caught.as_mut() {
                    if !opt.freeze {
                        *t += dt;
                    }
                    let t = *t;
                    if t < 1.25 {
                        scare_k = Some(clamp(t / 0.9, 0.0, 1.0));
                        fx[1] = if t < 0.15 {
                            1.0
                        } else {
                            (1.0 - t / 1.25) * 0.6
                        };
                    } else if t < 3.2 {
                        fx[2] = 1.0;
                    } else if app.game.phase == Phase::Lost {
                        app.screen = Screen::Lost;
                        pointer::release(win);
                        if app.stats_line.is_empty() {
                            app.stats_line = format!(
                                "{}    TAKEN {} TIMES",
                                clock_text(app.time - app.started_at),
                                app.caught_count
                            );
                        }
                    } else {
                        let (p, yaw) = wake_point(me);
                        app.me.pos = p;
                        app.me.yaw = yaw;
                        app.me.pitch = -0.2;
                        app.me.caught = None;
                        app.me.wake = 4.0;
                        app.me.light = false;
                        app.day_card = 5.0;
                        app.me.stamina = 1.0;
                    }
                }
                if app.game.phase == Phase::Lost
                    && app.me.caught.is_none()
                    && app.screen == Screen::Play
                {
                    app.screen = Screen::Lost;
                    pointer::release(win);
                }

                // Moving and looking.
                // Chat: T or Enter to type, Enter to send, Escape to drop it.
                let chat_was_open = app.chat_open;
                if app.net.online() && !app.paused && !modal {
                    if app.chat_open {
                        // What was typed this frame lands before its Enter.
                        for c in fr.typed.chars() {
                            if c == BACK {
                                app.chat_text.pop();
                            } else if app.chat_text.chars().count() < 80 && !c.is_control() {
                                app.chat_text.push(c.to_ascii_uppercase());
                            }
                        }
                        if pressed("enter") {
                            app.send_chat(&out);
                            app.chat_open = false;
                            text_entry::stop(win);
                        }
                    } else if pressed("t") || pressed("enter") || touch.pressed.contains(&T_CHAT) {
                        app.chat_open = true;
                        app.chat_text.clear();
                        let keyboard = text_entry::start(win);
                        line(&out, &format!("chat:open keyboard {}", keyboard));
                    }
                }
                // While typing, letters are words, not the torch or a door.
                let typing = chat_was_open || app.chat_open;
                if touch.pressed.contains(&T_WHO) {
                    app.roster_open = !app.roster_open;
                }
                if touch.pressed.contains(&T_MAP) || (!typing && fr.keys.iter().any(|x| x == "m")) {
                    app.me.map = !app.me.map;
                    if app.me.map {
                        line(
                            &out,
                            &format!(
                                "map:open pieces {} live {:.0}",
                                app.game.map_pieces(),
                                app.game.map_live
                            ),
                        );
                    }
                }
                app.roster_shown = app.net.online()
                    && (app.roster_open
                        || (!typing && (events::key_held("tab") || events::key_held("Tab"))));
                let pressed = |k: &str| !typing && fr.keys.iter().any(|x| x == k);
                // Online, `at=` places you once the house has started (a join
                // builds the house and wakes you in bed first).
                if let Some((p, yaw)) = opt.at {
                    if app.started && !app.solo && app.at_applied != app.game.seed {
                        app.at_applied = app.game.seed;
                        app.me.pos = p;
                        app.me.yaw = yaw;
                        app.me.wake = 0.0;
                    }
                }
                if let Some(say) = opt.say.take() {
                    if app.net.online() && app.started && app.time - app.started_at > 12.0 {
                        app.chat_text = say;
                        app.send_chat(&out);
                    } else {
                        opt.say = Some(say);
                    }
                }
                // Voices: hold V (or TALK) to talk, or an open microphone.
                {
                    let held_v = !app.chat_open && (events::key_held("v") || events::key_held("V"));
                    let want = app.net.online()
                        && app.started
                        && !app.paused
                        && (app.settings.open_mic
                            || opt.open_mic
                            || held_v
                            || touch.held.contains(&T_TALK));
                    if want && app.mic.state == talk::MicState::Off {
                        app.mic.open();
                        line(
                            &out,
                            &format!(
                                "mic:{}",
                                match &app.mic.state {
                                    talk::MicState::Live => String::from("live"),
                                    talk::MicState::Refused(w) => w.clone(),
                                    _ => String::from("off"),
                                }
                            ),
                        );
                    }
                    if let talk::MicState::Refused(w) = app.mic.state.clone() {
                        if want && !app.mic_told {
                            app.mic_told = true;
                            app.say(&w);
                        }
                    }
                    app.mic.talking = want && app.mic.state == talk::MicState::Live;
                    let me_n = app.me_n();
                    let mouth = app
                        .me
                        .pos
                        .add(v3(0.0, if app.me.crouch { 1.0 } else { 1.6 }, 0.0));
                    let was_live = app.mic.state == talk::MicState::Live;
                    for pk in app.mic.pump(me_n, mouth) {
                        app.net.send_bytes(pk);
                    }
                    if was_live {
                        if let talk::MicState::Refused(w) = &app.mic.state {
                            line(&out, &format!("mic:{}", w));
                        }
                    }
                    // He hears you talk like any other sound: a whisper is
                    // nearly nothing, a shout carries through the house.
                    app.talk_noise_t -= dt;
                    if app.mic.talking && app.mic.level > 0.015 && app.talk_noise_t <= 0.0 {
                        let loud = clamp(app.mic.level * 5.0, 0.06, 1.0);
                        let at = app.me.pos;
                        app.noise(at, loud);
                        app.talk_noise_t = 0.5;
                        line(
                            &out,
                            &format!("voice:noise {:.2} level {:.3}", loud, app.mic.level),
                        );
                    }
                    // Where each voice comes from, as heard from here.
                    let ear = app.ear();
                    let doors = app.game.door_boxes(&app.house);
                    let now = app.time;
                    app.voice_log_t -= dt;
                    let log_now = app.voice_log_t <= 0.0;
                    if log_now {
                        app.voice_log_t = 1.0;
                    }
                    for p in 1..=4usize {
                        if p as u8 == me_n || now - app.speaking_t[p] > 1.0 {
                            continue;
                        }
                        let from = app.voice_pos[p];
                        let wall = app.house.blocked(ear.pos, from, &doors);
                        let (gl, gr, muffle) = talk::place(from, ear.pos, ear.right, wall);
                        if let Some(s) = app.sound.as_mut() {
                            s.talk_place(p, gl, gr, muffle);
                            if log_now {
                                line(&out, &format!("voice:heard player {} level {:.4} gain {:.3} wall {} dist {:.1} packets {} from {:.1},{:.1},{:.1} ear {:.1},{:.1},{:.1} peak_voice {:.3} peak_game {:.3}", p, s.heard[p], (gl + gr) * 0.5, wall, from.sub(ear.pos).len(), app.voice_rx[p], from.x, from.y, from.z, ear.pos.x, ear.pos.y, ear.pos.z, s.peak_voice, s.peak_game));
                                s.peak_voice = 0.0;
                                s.peak_game = 0.0;
                            }
                        }
                    }
                    // For the proof: when he turns toward a sound.
                    let ks = app.game.keeper.state as u8;
                    if app.is_host() && ks != app.kstate_was {
                        if app.game.keeper.state == KState::Investigate {
                            let g = app.game.keeper_goal();
                            line(
                                &out,
                                &format!(
                                    "keeper:listening toward {:.1},{:.1},{:.1}",
                                    g.x, g.y, g.z
                                ),
                            );
                        }
                        app.kstate_was = ks;
                    }
                }
                let busy = app.paused
                    || app.me.caught.is_some()
                    || modal
                    || app.me.escaped.is_some()
                    || app.chat_open;
                let mut motion = pointer::take_motion(win);
                if !captured {
                    motion = (0.0, 0.0);
                }
                let sens = 0.0024 * app.settings.look;
                let inv = if app.settings.invert { -1.0 } else { 1.0 };
                let mut dyaw = -motion.0 * sens - touch.look.0 * sens * 1.6;
                let mut dpitch = -(motion.1 * sens + touch.look.1 * sens * 1.6) * inv;
                let k = |n: &str| events::key_held(n);
                if k("arrowleft") || k("ArrowLeft") {
                    dyaw += dt * 2.2;
                }
                if k("arrowright") || k("ArrowRight") {
                    dyaw -= dt * 2.2;
                }
                if k("arrowup") || k("ArrowUp") {
                    dpitch += dt * 1.5;
                }
                if k("arrowdown") || k("ArrowDown") {
                    dpitch -= dt * 1.5;
                }
                if !busy {
                    if app.me.hidden.is_some() {
                        app.me.hide_look = clamp(app.me.hide_look + dyaw, -0.7, 0.7);
                    } else {
                        app.me.yaw = wrap_angle(app.me.yaw + dyaw);
                    }
                    app.me.pitch = clamp(app.me.pitch + dpitch, -1.45, 1.4);
                }
                let mut mv = (0.0f32, 0.0f32);
                if !busy {
                    if k("w") {
                        mv.1 += 1.0;
                    }
                    if k("s") {
                        mv.1 -= 1.0;
                    }
                    if k("a") {
                        mv.0 -= 1.0;
                    }
                    if k("d") {
                        mv.0 += 1.0;
                    }
                    mv.0 += touch.stick.0;
                    mv.1 -= touch.stick.1;
                }
                if let Some(t) = tour.as_mut() {
                    if let Some((fwd, yaw)) = tour_step(&mut app, t, dt, &out) {
                        mv = (0.0, fwd);
                        app.me.yaw += wrap_angle(yaw - app.me.yaw) * (dt * 8.0).min(1.0);
                    }
                }
                if let Some([ax, az, bx, bz]) = opt.pace {
                    let (gx, gz) = if app.pace_leg { (bx, bz) } else { (ax, az) };
                    let (dx, dz) = (gx - app.me.pos.x, gz - app.me.pos.z);
                    if dx * dx + dz * dz < 0.09 {
                        app.pace_leg = !app.pace_leg;
                    } else {
                        mv = (0.0, 1.0);
                        let yaw = (-dx).atan2(-dz);
                        app.me.yaw += wrap_angle(yaw - app.me.yaw) * (dt * 8.0).min(1.0);
                    }
                }
                // Holding the crypt's stone aside: you stand braced. A step
                // lets it go.
                if app.game.slab_by == me && (mv.0 != 0.0 || mv.1 != 0.0) {
                    let moving = pressed("w")
                        || pressed("s")
                        || pressed("a")
                        || pressed("d")
                        || touch.stick.0.abs() + touch.stick.1.abs() > 0.6;
                    if moving {
                        app.act(Act::Use(Target::Slab));
                        app.game.slab_by = 0;
                    }
                    mv = (0.0, 0.0);
                }
                if pressed("c") || touch.pressed.contains(&T_CROUCH) {
                    app.me.crouch = !app.me.crouch;
                }
                app.me.run = !busy
                    && (k("Shift") || k("shift") || touch.held.contains(&T_RUN) || app.bot_run)
                    && !app.me.crouch
                    && (mv.0 != 0.0 || mv.1 != 0.0);
                app.me.crouch_k += ((if app.me.crouch { 1.0 } else { 0.0 }) - app.me.crouch_k)
                    * (dt * 8.0).min(1.0);
                let mut light_press = pressed("f") || touch.pressed.contains(&T_TORCH);
                if busy {
                    light_press = false;
                }
                if light_press {
                    if app.me.battery > 0.0 {
                        app.me.light = !app.me.light;
                        if let Some(s) = app.sound.as_mut() {
                            s.play(S_CLICK, 0.5);
                        }
                    } else {
                        app.say("THE TORCH IS DEAD. FIND A BATTERY");
                    }
                }
                if app.me.light && !frozen {
                    app.me.battery =
                        (app.me.battery - dt / rules(app.game.difficulty).battery_secs).max(0.0);
                    if app.me.battery <= 0.0 {
                        app.me.light = false;
                        app.say("THE TORCH DIES");
                    }
                }
                if app.me.hidden.is_some()
                    && (mv.0 != 0.0 || mv.1 != 0.0)
                    && !busy
                    && (pressed("w")
                        || pressed("s")
                        || pressed("a")
                        || pressed("d")
                        || touch.stick.0.abs() + touch.stick.1.abs() > 0.6)
                {
                    // Out of hiding.
                    let h = app.house.hides[app.me.hidden.unwrap_or(0) as usize];
                    app.me.pos = h.exit;
                    app.me.yaw = h.yaw + app.me.hide_look;
                    app.me.hidden = None;
                }
                if app.me.hidden.is_none()
                    && app.me.caught.is_none()
                    && app.me.escaped.is_none()
                    && !frozen
                {
                    let mine = &app.game.players[(me - 1) as usize];
                    let (trapped, hurt) = (mine.trapped > 0.0, mine.hurt > 0.0);
                    if hurt {
                        app.me.run = false;
                    }
                    let speed = if trapped {
                        0.0
                    } else if app.me.crouch {
                        1.25
                    } else if app.me.run && app.me.stamina > 0.0 {
                        3.9
                    } else {
                        2.3
                    } * if hurt { 0.62 } else { 1.0 };
                    if app.me.run {
                        app.me.stamina = (app.me.stamina
                            - dt / if app.game.difficulty == 0 { 8.0 } else { 6.0 })
                        .max(0.0);
                    } else {
                        app.me.stamina = (app.me.stamina + dt / 9.0).min(1.0);
                    }
                    let f = look_dir(app.me.yaw, 0.0);
                    let right = v3(-f.z, 0.0, f.x);
                    let mut wish = f.scale(mv.1).add(right.scale(mv.0));
                    if wish.len() > 1.0 {
                        wish = wish.norm();
                    }
                    let doors = app.game.door_boxes(&app.house);
                    let height = lerp(1.75, 1.05, app.me.crouch_k);
                    let old = app.me.pos;
                    let mut next = app.me.pos.add(wish.scale(speed * dt));
                    next = app.house.collide(next, 0.27, height, &doors);
                    let ladder = app.game.hatch_open > 0.9;
                    match app.house.floor_at(next.x, next.z, app.me.pos.y, ladder) {
                        Some(f) if f >= app.me.pos.y - 0.35 => {
                            next.y = f;
                            app.me.vy = 0.0;
                        }
                        Some(f) => {
                            app.me.vy -= 9.8 * dt;
                            next.y = (app.me.pos.y + app.me.vy * dt).max(f);
                        }
                        None => next = old,
                    }
                    app.me.pos = next;
                    let moved = flat_dist(next, old);
                    app.me.bob += moved * 3.2;
                    app.me.step_acc += moved;
                    let stride = if app.me.run {
                        0.85
                    } else if app.me.crouch {
                        0.55
                    } else {
                        0.7
                    };
                    if app.me.step_acc > stride {
                        app.me.step_acc = 0.0;
                        let (gain, loud) = if app.me.run {
                            (0.55, 0.5)
                        } else if app.me.crouch {
                            (0.1, 0.0)
                        } else {
                            (0.28, 0.11)
                        };
                        let i = (app.time * 13.0) as usize % 4;
                        if let Some(s) = app.sound.as_mut() {
                            s.play(S_STEP + i, gain);
                        }
                        let pos = app.me.pos;
                        app.noise(pos, loud);
                    }
                    // Loose boards.
                    let on = app.house.creaks.iter().position(|c| {
                        flat_dist(*c, app.me.pos) < 0.5 && (c.y - app.me.pos.y).abs() < 0.3
                    });
                    if on.is_some() && on != app.me.creak_on && !app.me.crouch && moved > 0.0 {
                        let pos = app.me.pos;
                        if let Some(s) = app.sound.as_mut() {
                            s.play(S_FLOOR, 0.8);
                        }
                        app.noise(pos, 0.55);
                    }
                    app.me.creak_on = on;
                }

                // Using things.
                let (eye, yaw, pitch) = app.me.eye(&app.house);
                let dir = look_dir(yaw, pitch);
                let doors = app.game.door_boxes(&app.house);
                let aim = if app.me.hidden.is_none() && !busy {
                    app.game.aim(&app.house, eye, dir, &doors)
                } else {
                    None
                };
                let use_press = pressed("e")
                    || touch.pressed.contains(&T_USE)
                    || (captured && !clicks.is_empty() && !app.paused);
                if app.me.reading.is_some() {
                    if use_press || pressed("enter") || pressed("space") || !clicks.is_empty() {
                        app.me.reading = None;
                    }
                } else if let Some((mode, code)) = app.me.pad.as_mut() {
                    let len = pad_len(*mode);
                    let mut keys_hit: Vec<usize> = Vec::new();
                    if *mode == PAD_PIANO {
                        // Letters as the keys are named, or 1..7.
                        for c in fr.typed.chars() {
                            if c == BACK {
                                code.pop();
                                continue;
                            }
                            let k = match c.to_ascii_uppercase() {
                                'C' | '1' => Some(0),
                                'D' | '2' => Some(1),
                                'E' | '3' => Some(2),
                                'F' | '4' => Some(3),
                                'G' | '5' => Some(4),
                                'A' | '6' => Some(5),
                                'B' | '7' => Some(6),
                                _ => None,
                            };
                            if let Some(k) = k {
                                if code.len() < len {
                                    code.push((b'1' + k as u8) as char);
                                    keys_hit.push(k);
                                }
                            }
                        }
                    } else {
                        take_typing(code, &fr.typed, len, true);
                    }
                    let (mode, code_now) = (*mode, code.clone());
                    // Buttons on screen for a mouse or a finger.
                    for (id, rect) in prev_buttons.iter() {
                        if *id >= B_PAD
                            && *id < B_PAD + 12
                            && clicks.iter().any(|(x, y)| rect.hit(*x, *y))
                        {
                            let d = *id - B_PAD;
                            if let Some((_, c)) = app.me.pad.as_mut() {
                                if mode == PAD_PIANO && (1..=7).contains(&d) && c.len() < len {
                                    c.push((b'0' + d as u8) as char);
                                    keys_hit.push(d as usize - 1);
                                } else if mode == PAD_PIANO && d < 10 {
                                } else if d < 10 && c.len() < len {
                                    c.push((b'0' + d as u8) as char);
                                } else if d == 10 {
                                    c.pop();
                                } else if d == 11 {
                                    app.me.pad = None;
                                }
                            }
                        }
                    }
                    for k in keys_hit {
                        app.me.played_at = app.time;
                        let at = app.house.fix.piano;
                        let ear = app.ear();
                        if let Some(s) = app.sound.as_mut() {
                            s.at(S_KEYS + k, at, 1.0, 30.0, &ear);
                        }
                    }
                    if let Some((_, c)) = app.me.pad.as_ref() {
                        if c.len() == len {
                            let v: u16 = c.parse().unwrap_or(0);
                            app.act(pad_act(mode, v));
                            if let Some(s) = app.sound.as_mut() {
                                s.play(S_TICK, 0.6);
                            }
                            app.me.pad = None;
                            let _ = code_now;
                        }
                    }
                } else if use_press && !busy {
                    if let Some(h) = app.me.hidden {
                        let hd = app.house.hides[h as usize];
                        app.me.pos = hd.exit;
                        app.me.yaw = hd.yaw + app.me.hide_look;
                        app.me.hidden = None;
                    } else if let Some((t, _)) = aim {
                        match t {
                            Target::Note(i) => {
                                app.me.reading =
                                    Some(app.game.notes.get(i as usize).copied().unwrap_or(0));
                                if let Some(s) = app.sound.as_mut() {
                                    s.play(S_PICKUP, 0.3);
                                }
                            }
                            Target::Hide(i) => {
                                app.me.hidden = Some(i);
                                app.me.hide_look = 0.0;
                                app.me.light = false;
                                app.me.pitch = 0.0;
                                if let Some(s) = app.sound.as_mut() {
                                    s.play(S_CREAK_DOOR, 0.3);
                                }
                                let pos = app.me.pos;
                                app.noise(pos, 0.08);
                            }
                            Target::Keypad if app.game.has(F_POWER) && !app.game.has(F_KEYPAD) => {
                                app.me.pad = Some((PAD_KEYPAD, String::new()))
                            }
                            Target::Safe if !app.game.has(F_SAFE) => {
                                app.me.pad = Some((PAD_SAFE, String::new()))
                            }
                            Target::GateDial if !app.game.has(F_GATE) => {
                                app.me.pad = Some((PAD_GATE, String::new()))
                            }
                            Target::Clock if !app.game.has(F_CLOCK) => {
                                app.me.pad = Some((PAD_CLOCK, String::new()))
                            }
                            Target::Piano if !app.game.has(F_REST) => {
                                app.me.pad = Some((PAD_PIANO, String::new()))
                            }
                            Target::AtticWindow => {
                                app.me.reading = Some(NOTE_GATE);
                            }
                            Target::Keypad
                            | Target::Safe
                            | Target::GateDial
                            | Target::Clock
                            | Target::Piano => {}
                            _ => {
                                app.act(Act::Use(t));
                                if let Some(s) = app.sound.as_mut() {
                                    s.play(S_TICK, 0.3);
                                }
                            }
                        }
                    } else if app.game.holding(me, BATTERY).is_some() {
                        app.me.battery = 1.0;
                        app.act(Act::Battery);
                        app.say("A NEW BATTERY IN THE TORCH");
                    }
                }
                if !busy && app.me.hidden.is_none() {
                    if (pressed("r")) && app.game.holding(me, BATTERY).is_some() {
                        app.me.battery = 1.0;
                        app.act(Act::Battery);
                        app.say("A NEW BATTERY IN THE TORCH");
                    }
                    if (pressed("g") || touch.pressed.contains(&T_DROP))
                        && app.game.held_by(me).is_some()
                    {
                        let f = look_dir(app.me.yaw, 0.0);
                        let at = app.me.pos.add(f.scale(0.5)).add(v3(0.0, 0.2, 0.0));
                        app.act(Act::Drop(at));
                    }
                    if (pressed("q") || touch.pressed.contains(&T_THROW))
                        && app.game.held_by(me).is_some()
                    {
                        let kind = app.game.held_by(me).map(|i| app.game.items[i].kind);
                        if matches!(kind, Some(FLARE_GUN | SPRAY | MUSIC_BOX)) {
                            // Use it on him: fire, spray, wind.
                            app.act(Act::Fire(eye, dir));
                        } else {
                            let from = eye.add(dir.scale(0.35));
                            app.act(Act::Throw(from, dir.scale(8.5).add(v3(0.0, 1.5, 0.0))));
                        }
                    }
                }
                if let Some((t, _)) = aim {
                    prompt = Some(app.game.prompt(t, me));
                }

                // Fear, felt and heard.
                let k = &app.game.keeper;
                let kd = k.pos.sub(app.me.pos).len();
                let same_floor = level_of(k.pos.y + 0.2) == level_of(app.me.pos.y + 0.2);
                let hunted = k.state == KState::Chase && k.target == me;
                let near = if same_floor {
                    clamp(1.0 - kd / 9.0, 0.0, 1.0)
                } else {
                    clamp(1.0 - kd / 5.0, 0.0, 1.0) * 0.5
                };
                let want_fear = if hunted { 1.0 } else { near * 0.8 };
                app.fear += (want_fear - app.fear)
                    * (dt * if want_fear > app.fear { 3.0 } else { 0.35 }).min(1.0);
                // Silence that builds: when he is close and has not been seen.
                let seen_him = {
                    let head = k.pos.add(v3(0.0, 1.9, 0.0));
                    let to = head.sub(eye);
                    to.len() < 14.0
                        && to.norm().dot(dir) > 0.6
                        && !app.house.blocked(eye, head, &doors)
                };
                let want_silence = if !hunted && same_floor && kd < 11.0 && !seen_him {
                    clamp(1.0 - kd / 11.0, 0.0, 1.0) * 1.2
                } else {
                    0.0
                };
                app.silence += (clamp(want_silence, 0.0, 0.9) - app.silence) * (dt * 0.6).min(1.0);
                if app.me.wake > 0.0 {
                    app.me.wake -= dt;
                }
                app.day_card = (app.day_card - dt).max(0.0);
                let warn = rules(app.game.difficulty).warnings;
                fx[0] = if hunted && warn {
                    0.6 + app.fear * 0.4
                } else {
                    0.0
                };
                if app.me.wake > 0.0 && app.me.caught.is_none() {
                    fx[2] = clamp(app.me.wake / 3.0, 0.0, 1.0);
                }
                fx[3] = 0.03 + app.fear * 0.05;
                let ear = app.ear();
                if let Some(s) = app.sound.as_mut() {
                    s.fear = app.fear;
                    s.silence = app.silence;
                    s.chase = if hunted { 1.0 } else { 0.0 };
                    // He hums as he walks the house: heard before he is seen.
                    app.hum_t -= dt;
                    if app.hum_t <= 0.0 {
                        if matches!(
                            k.state,
                            KState::Patrol | KState::Away | KState::Search | KState::Investigate
                        ) {
                            s.at(S_HUM, k.pos.add(v3(0.0, 1.9, 0.0)), 1.0, 16.0, &ear);
                        }
                        app.hum_t = 9.0 + hash2((app.time * 10.0) as i32, 5, 11) * 9.0;
                    }
                    // Sounds that were waiting for their moment.
                    let now_t = app.time;
                    let due: Vec<(f32, usize, V3, f32, f32)> =
                        app.later.iter().filter(|l| l.0 <= now_t).copied().collect();
                    app.later.retain(|l| l.0 > now_t);
                    for (_, id, at, gain, reach) in due {
                        s.at(id, at, gain, reach, &ear);
                    }
                    // The house settling: a board, a hinge, somewhere close.
                    app.settle_t -= dt;
                    if app.settle_t <= 0.0 {
                        let a = hash2((app.time * 10.0) as i32, 6, 12) * core::f32::consts::TAU;
                        let at = ear.pos.add(v3(a.cos() * 4.5, -0.8, a.sin() * 4.5));
                        let which = if hash2((app.time * 10.0) as i32, 7, 13) < 0.6 {
                            S_FLOOR
                        } else {
                            S_CREAK_DOOR
                        };
                        s.at(which, at, 0.35, 9.0, &ear);
                        app.settle_t = 8.0 + hash2((app.time * 10.0) as i32, 8, 14) * 16.0;
                    }
                    // His steps: heavy, slow, louder as he nears, through floors.
                    let step_now = (k.stride / PI).floor();
                    if step_now != app.keeper_step && k.speed_now > 0.1 {
                        app.keeper_step = step_now;
                        let i = (step_now as i64).rem_euclid(4) as usize;
                        s.at(
                            S_KSTEP + i,
                            k.pos,
                            if hunted { 1.3 } else { 1.0 },
                            24.0,
                            &ear,
                        );
                    }
                    // Breathing, when he is close and not running.
                    app.breath_t -= dt;
                    if kd < 7.0 && app.breath_t <= 0.0 && k.state != KState::Catch {
                        // Slow through his teeth; quick and wet once he has heard you.
                        if k.alert > 0.0 || hunted {
                            s.at(S_PANT, k.pos.add(v3(0.0, 2.1, 0.0)), 1.3, 9.0, &ear);
                            app.breath_t = 1.25;
                        } else {
                            s.at(S_BREATH, k.pos.add(v3(0.0, 2.1, 0.0)), 1.1, 7.0, &ear);
                            app.breath_t = 2.6;
                        }
                    }
                    // The pale thing, scuttling, whenever it moves.
                    app.scuttle_t -= dt;
                    if app.game.pale.moving && app.scuttle_t <= 0.0 {
                        s.at(S_SCUTTLE, app.game.pale.pos, 1.0, 16.0, &ear);
                        app.scuttle_t = 0.3;
                    }
                    // Your heart.
                    app.heart_t -= dt;
                    app.beat_t += dt;
                    if warn && app.fear > 0.25 && app.heart_t <= 0.0 && app.me.caught.is_none() {
                        s.play(S_HEART, clamp(app.fear * 1.1, 0.0, 1.0) * 0.9);
                        app.beat_t = 0.0;
                        app.heart_t = 60.0 / (62.0 + app.fear * 95.0);
                    }
                    // The hall clock.
                    app.tick_t -= dt;
                    if app.tick_t <= 0.0 {
                        let ck = app.house.fix.clock.add(v3(0.0, 1.6, 0.0));
                        s.at(S_TICK, ck, 0.45, 9.0, &ear);
                        app.tick_t = 1.0;
                    }
                }
                // Glimpses: a shape that stands at the end of the landing or
                // crosses a doorway, and is gone when the torch gets there.
                app.glimpse_t -= dt;
                for q in 1..5 {
                    if app.greet[q] > 0.0 && app.time - app.greet[q] > 5.0 {
                        app.greet[q] = 0.0;
                        line(&out, "chat:house SOMEONE CAME INTO THE HOUSE");
                        app.chat_line(0, "SOMEONE CAME INTO THE HOUSE");
                    }
                }
                app.flash = (app.flash - dt * 3.0).max(0.0);
                if let Some(gl) = app.glimpse.as_mut() {
                    gl.2 += dt;
                    let crossing = gl.3 > 3.0;
                    if crossing {
                        let step = look_dir(gl.1, 0.0).scale(1.7 * dt);
                        gl.0 = gl.0.add(step);
                    }
                    let to = gl.0.add(v3(0.0, 1.6, 0.0)).sub(eye);
                    let lit_on = app.me.light && to.norm().dot(dir) > 0.94 && to.len() < 11.0;
                    if gl.2 > gl.3 || lit_on || to.len() < 4.5 {
                        app.glimpse = None;
                    }
                }
                let calm = !hunted
                    && kd > 11.0
                    && app.me.hidden.is_none()
                    && app.game.day_time > 25.0
                    && app.me.caught.is_none();
                // Never online: a shape only one of you sees would read as
                // him to that one and as nothing to the rest.
                if app.net.online() {
                    app.glimpse = None;
                    app.peek = None;
                }
                if let Some(pk) = app.peek.as_mut() {
                    pk.age += dt;
                    let to = pk.shows.sub(eye);
                    let lit_on = app.me.light && to.norm().dot(dir) > 0.975 && to.len() < 11.0;
                    let held = opt.peek > 0 && opt.freeze;
                    if !held && (pk.age > pk.life || lit_on || to.len() < 2.8) {
                        line(
                            &out,
                            if lit_on {
                                "peek:gone in the torch"
                            } else {
                                "peek:gone"
                            },
                        );
                        app.peek = None;
                    }
                }
                let forced = opt.peek > 0 && app.peek.is_none() && !app.peek_done;
                if forced {
                    app.peek_done = true;
                    app.peek = find_peek(&app, eye, yaw, opt.peek == 1);
                    match app.peek {
                        Some(pk) => line(
                            &out,
                            &format!(
                                "peek:{} at {:.1},{:.1},{:.1}",
                                if pk.grip.is_some() { "hand" } else { "face" },
                                pk.shows.x,
                                pk.shows.y,
                                pk.shows.z
                            ),
                        ),
                        None => line(&out, "peek:none in view"),
                    }
                }
                if app.glimpse.is_none()
                    && app.peek.is_none()
                    && app.glimpse_t <= 0.0
                    && calm
                    && !app.net.online()
                {
                    app.glimpse_t = 40.0 + hash2((app.time * 7.0) as i32, 9, 21) * 50.0;
                    // Half the time he shows a piece of himself at a doorway
                    // instead: a hand round the frame, or half a face.
                    let roll = hash2((app.time * 5.0) as i32, 3, 17);
                    if roll < 0.5 {
                        app.peek = find_peek(&app, eye, yaw, roll < 0.25);
                    }
                }
                if let Some(pk) = app.peek.filter(|p| p.age == 0.0 && !forced) {
                    line(
                        &out,
                        &format!(
                            "peek:{} at {:.1},{:.1},{:.1}",
                            if pk.grip.is_some() { "hand" } else { "face" },
                            pk.shows.x,
                            pk.shows.y,
                            pk.shows.z
                        ),
                    );
                    if let Some(p) = app.peek.as_mut() {
                        p.age = 0.0001;
                    }
                }
                if app.glimpse.is_none()
                    && app.peek.is_none()
                    && app.glimpse_t <= 0.0
                    && calm
                    && !app.net.online()
                {
                    let lvl = level_of(app.me.pos.y + 0.2);
                    let mut best: Option<(f32, V3)> = None;
                    for n in &app.house.nodes {
                        if level_of(n.y + 0.2) != lvl {
                            continue;
                        }
                        let head = n.add(v3(0.0, 1.8, 0.0));
                        let to = head.sub(eye);
                        let d = to.len();
                        if !(7.0..14.0).contains(&d) {
                            continue;
                        }
                        let c = to.scale(1.0 / d).dot(look_dir(yaw, 0.0));
                        if c < 0.72 || app.house.blocked(eye, head, &doors) {
                            continue;
                        }
                        if best.map(|b| c > b.0).unwrap_or(true) {
                            best = Some((c, *n));
                        }
                    }
                    if let Some((_, at)) = best {
                        let crossing = hash2((app.time * 3.0) as i32, 4, 8) < 0.5;
                        let face = if crossing {
                            yaw + core::f32::consts::FRAC_PI_2
                        } else {
                            yaw_to(at, app.me.pos)
                        };
                        let start = if crossing {
                            at.sub(look_dir(face, 0.0).scale(1.2))
                        } else {
                            at
                        };
                        app.glimpse = Some((start, face, 0.0, if crossing { 3.2 } else { 2.4 }));
                        line(
                            &out,
                            &format!(
                                "glimpse:{} at {:.1},{:.1},{:.1}",
                                if crossing { "crossing" } else { "standing" },
                                at.x,
                                at.y,
                                at.z
                            ),
                        );
                    }
                }
                // Other people's footsteps.
                for q in 0..4 {
                    let p = app.game.players[q].clone();
                    if q as u8 + 1 == me || !p.present {
                        continue;
                    }
                    let d = flat_dist(p.pos, app.others_last[q]);
                    app.others_last[q] = p.pos;
                    if d < 1.0 {
                        app.others_step[q] += d;
                    }
                    if app.others_step[q] > 0.75 {
                        app.others_step[q] = 0.0;
                        if let Some(s) = app.sound.as_mut() {
                            s.at(
                                S_STEP + q,
                                p.pos,
                                if p.run {
                                    0.6
                                } else if p.crouch {
                                    0.1
                                } else {
                                    0.3
                                },
                                14.0,
                                &ear,
                            );
                        }
                    }
                }

                // The scripted tour (for proofs): walk a list of jobs.
            }
            // The host got out first: the others are still inside, so the
            // house goes on for them (him, the doors, their escape), told
            // to them as it was while the host played.
            if app.screen == Screen::Won
                && app.started
                && app.is_host()
                && app.net.online()
                && app.game.players.iter().any(|p| p.present && !p.escaped)
            {
                app.game.step(&app.house, dt);
                let fresh: Vec<Ev> = app
                    .game
                    .events
                    .iter()
                    .filter(|e| e.id > app.last_ev)
                    .copied()
                    .collect();
                for e in fresh {
                    app.last_ev = app.last_ev.max(e.id);
                    app.on_event(e, &out);
                }
                app.send_s -= dt;
                if app.send_s <= 0.0 {
                    app.seq += 1;
                    app.game.sent_at = app.wall;
                    let s = app.game.snapshot(app.seq);
                    app.net.send(&s);
                    app.send_s = 0.05;
                }
            }
            // Watching the story in a house: the host's clock runs it and
            // tells the others; everyone still says where they are.
            if app.screen == Screen::Film && app.started && !app.film_replay {
                if app.is_host() {
                    app.game.step(&app.house, dt);
                    app.send_s -= dt;
                    if app.net.online() && app.send_s <= 0.0 {
                        app.seq += 1;
                        app.game.sent_at = app.wall;
                        let s = app.game.snapshot(app.seq);
                        app.net.send(&s);
                        app.send_s = 0.05;
                    }
                }
                app.send_p -= dt;
                if app.net.online() && app.send_p <= 0.0 {
                    app.send_me();
                    app.send_p = 1.0 / 20.0;
                }
            }

            // Draw.
            if let Err(why) = r.prepare() {
                line(&out, &why);
                return 1;
            }
            let (sw, sh) = r.surface_size;
            let aspect = sw.max(1) as f32 / sh.max(1) as f32;
            let menu_scene = matches!(app.screen, Screen::Title | Screen::Character);
            let wide = sw as f32 > sh as f32 * 1.1;
            // The character screen: you, on a turntable in the hall.
            let fig_d = if wide { 2.0 } else { 3.7 };
            let fig_at = v3(8.0, 0.0, 11.4 - fig_d);
            let film_now = if app.screen == Screen::Film {
                film::find(app.film_t)
            } else {
                None
            };
            let (eye, yaw, pitch) = if let Some((i, local)) = film_now {
                let (e, y, p, _) = film::camera(i, local);
                match opt.film_cam {
                    Some(c) => (v3(c[0], c[1], c[2]), c[3].to_radians(), c[4].to_radians()),
                    None => (e, y, p),
                }
            } else if app.screen == Screen::Character {
                let (nx, ny) = if wide { (-0.42, 0.0) } else { (0.0, 0.46) };
                let k = (FOV * 0.5).tan();
                let eye_y: f32 = 1.15;
                let yaw = (nx * k * aspect).atan();
                let pitch = (0.86 - eye_y).atan2(fig_d) - (ny * k).atan();
                (fig_at.add(v3(0.0, eye_y, fig_d)), yaw, pitch)
            } else if app.started && !menu_scene {
                app.me.eye(&app.house)
            } else {
                // Behind the title: drifting slowly down the hall at night.
                let t = app.time * 0.05;
                (
                    v3(8.0 + t.sin() * 0.6, 1.5, 11.2 - (t * 0.7).sin() * 0.8),
                    (t * 0.9).sin() * 0.35,
                    -0.08,
                )
            };
            let mut dynm = Mesh::new();
            let mut lights = Vec::new();
            let mut spots = Vec::new();
            if (!app.started || menu_scene) && film_now.is_none() {
                // The title: the Keeper, far down the hall, still.
                app.game.keeper.pos = v3(8.0, 0.0, 6.4);
                app.game.keeper.yaw = 0.0;
                app.game.keeper.stride = 0.0;
                app.game.keeper.reach = 0.0;
                spots.push(SpotLight {
                    pos: eye,
                    dir: look_dir(yaw, pitch),
                    power: 0.9,
                    cos: 0.86,
                    mask: u32::MAX >> 1,
                });
            }
            let title_torch = !spots.is_empty();
            let casters = app.scene(eye, yaw, pitch, &mut dynm, &mut lights, &mut spots, scare_k);
            let casters = if let Some((i, local)) = film_now {
                film::stage(i, local, app.time, eye, &mut dynm, &mut lights, &mut spots);
                dynm.verts()
            } else {
                casters
            };
            // Standing, walking, running, crouching, creeping; then taken by
            // the Keeper: struck (5), falling (6), down (7).
            let speed_of =
                |pose: u8| [0.0, 2.3, 3.9, 0.0, 1.25, 0.0, 0.0, 0.0][pose.min(7) as usize];
            let v = speed_of(app.char_pose);
            app.char_phase += dt * v * people::step_rate(v, app.char_pose == 3);
            let stand_in = |at: V3, yaw: f32, pose: u8, phase: f32| {
                let mut p = PlayerPub::empty();
                p.light = pose >= 10;
                let pose = pose % 10;
                p.run = pose == 2;
                p.crouch = pose == 3 || pose == 4;
                p.down = [0.0, 0.0, 0.0, 0.0, 0.0, 7.8, 6.8, 4.3][pose.min(7) as usize];
                p.stride = if speed_of(pose) > 0.0 { 1.0 } else { 0.0 };
                p.speed = speed_of(pose);
                p.phase = phase;
                p.shown = at;
                p.shown_yaw = yaw;
                p
            };
            if app.screen == Screen::Play {
                for (i, (at, yaw, pose, look, pitch)) in opt.figures.iter().enumerate() {
                    let v = speed_of(*pose % 10);
                    let ph = app.time * v * people::step_rate(v, matches!(*pose % 10, 3 | 4))
                        + i as f32 * 1.3;
                    let mut p = stand_in(*at, *yaw, *pose, ph);
                    p.pitch = *pitch;
                    let room = app.house.room_at(at.add(v3(0.0, 0.3, 0.0)));
                    let near = at.sub(eye).len() < 7.0;
                    person::person(&mut dynm, &person::Pose::of(&p, app.time), look, room, near);
                }
            }
            if app.screen == Screen::Character {
                app.char_spin += dt * 0.45;
                let p = stand_in(fig_at, app.char_spin, app.char_pose, app.char_phase);
                let room = app.house.room_at(fig_at.add(v3(0.0, 0.3, 0.0)));
                let began = dynm.verts();
                person::person(
                    &mut dynm,
                    &person::Pose::of(&p, app.time),
                    &app.settings.figure,
                    room,
                    true,
                );
                if !app.char_told {
                    app.char_told = true;
                    line(&out, &format!("character:verts {}", dynm.verts() - began));
                }
                // A warm lamp to the front and side, a cold edge behind.
                lights.insert(
                    0,
                    Light {
                        pos: fig_at.add(v3(0.9, 1.9, 1.2)),
                        radius: 4.5,
                        color: [1.5, 1.2, 0.9],
                        mask: u32::MAX >> 1,
                    },
                );
                lights.insert(
                    1,
                    Light {
                        pos: fig_at.add(v3(-0.8, 1.6, -1.0)),
                        radius: 3.0,
                        color: [0.35, 0.45, 0.7],
                        mask: u32::MAX >> 1,
                    },
                );
            }
            let my_torch = title_torch
                || (app.screen == Screen::Play
                    && app.me.light
                    && app.me.battery > 0.0
                    && app.me.caught.is_none());
            if matches!(app.screen, Screen::Won) {
                fx[2] = 0.55;
            }
            if matches!(app.screen, Screen::Lost) {
                fx[2] = 0.6;
                fx[0] = 0.8;
            }
            if !matches!(
                app.screen,
                Screen::Play | Screen::Won | Screen::Lost | Screen::Film
            ) {
                fx[2] = 0.35;
            }
            if let Some((i, local)) = film_now {
                fx[2] = film::fade(i, local);
            }
            // The play HUD.
            if app.screen == Screen::Play && !opt.nohud {
                ui.inset(touch.safe);
                hud_play(&mut ui, &app, prompt.as_deref(), &touch, fps);
                ui.whole();
            }
            if let Some((_, t)) = app.toast.as_mut() {
                *t -= dt;
            }
            if app.toast.as_ref().is_some_and(|(_, t)| *t <= 0.0) {
                app.toast = None;
            }
            // When fewer lamps may light the house, the nearest ones do.
            if lights.len() > LEVELS[quality.level].3 {
                lights.sort_by(|a: &Light, b: &Light| {
                    a.pos
                        .sub(eye)
                        .len()
                        .partial_cmp(&b.pos.sub(eye).len())
                        .unwrap_or(core::cmp::Ordering::Equal)
                });
            }
            // The story's own lens and air; on a tall screen the lens opens
            // up so the band across the middle frames what a wide one would.
            let (view_proj, ambient, fog) = if let Some((i, local)) = film_now {
                let (_, _, _, fov) = film::camera(i, local);
                let (_, bh) = film_band(sw as f32, sh as f32);
                let k = (sh as f32 / bh.max(1.0)).max(1.0);
                let fov_full = (2.0 * ((fov * 0.5).tan() * k).atan()).min(2.7);
                let f = look_dir(yaw, pitch);
                let view = look_at(eye, eye.add(f), v3(0.0, 1.0, 0.0));
                let shot = &film::SHOTS[i];
                (
                    mul(&perspective(fov_full, aspect, 0.04), &view),
                    shot.ambient,
                    shot.fog,
                )
            } else {
                // Under the sky the air is thinner and the moon reaches
                // further than any lamp indoors.
                let out_room = matches!(
                    app.house.room_at(eye),
                    house::OUTSIDE | house::PORCH | house::GREENHOUSE
                );
                let want = if out_room { 1.0 } else { 0.0 };
                app.outdoor += (want - app.outdoor) * (dt * 3.0).min(1.0);
                let o = app.outdoor;
                (
                    camera(eye, yaw, pitch, aspect),
                    0.075 + 0.01 * o,
                    0.11 - 0.065 * o,
                )
            };
            let v = View {
                view_proj,
                eye,
                time: app.time,
                ambient,
                fog,
                brightness: app.settings.bright,
                fx,
                lights: &lights[..lights.len().min(LEVELS[quality.level].3)],
                spots: &spots,
                torch_shadow: my_torch && !spots.is_empty() && LEVELS[quality.level].2,
                beam: if my_torch { 1.0 } else { 0.0 },
                pulse: if app.fear > 0.3 {
                    (-app.beat_t * 7.0).exp() * app.fear
                } else {
                    0.0
                },
                dynamic: &dynm.v,
                casters,
                text: &ui.v,
            };
            if let Some(s) = app.sound.as_mut() {
                if app.screen != Screen::Play {
                    s.fear = 0.0;
                    s.silence = 0.3;
                }
                s.pump(dt);
            }
            r.parts = if film_now.is_some() {
                u32::MAX
            } else {
                seen_parts(&app.house, &app.game, eye)
            };
            let began = clock::monotonic_nanos();
            match r.present(&v) {
                Ok(true) => frames += 1,
                Ok(false) => {}
                Err(why) => {
                    line(&out, &why);
                    return 1;
                }
            }
            // Where the buttons are, in the window's points, each time the
            // set changes: a probe presses them where a person would.
            {
                let ids: Vec<u32> = ui.buttons.iter().map(|b| b.0).collect();
                if ids != told_buttons {
                    let mut l = format!("buttons:{:?}", app.screen);
                    for (id, r) in &ui.buttons {
                        l.push_str(&format!(
                            " {}={:.0},{:.0}",
                            id,
                            (r.x + r.w * 0.5) / density_now,
                            (r.y + r.h * 0.5) / density_now
                        ));
                    }
                    line(&out, &l);
                    told_buttons = ids;
                }
            }
            if opt.pause && !pause_done && app.screen == Screen::Play && app.started {
                app.paused = true;
                pause_done = true;
            }
            if opt.layout && (app.screen != Screen::Play || app.paused) {
                let d = density_now;
                let key = format!(
                    "{:?} {:.0}x{:.0} {:?} {}",
                    app.screen,
                    screen.0 / d,
                    screen.1 / d,
                    ui.buttons.iter().map(|b| b.0).collect::<Vec<u32>>(),
                    ui.texts.len()
                );
                if key != told_layout {
                    let mut l = format!(
                        "layout:{:?} {:.0}x{:.0} safe={:.0},{:.0},{:.0},{:.0}",
                        app.screen,
                        screen.0 / d,
                        screen.1 / d,
                        touch.safe[0] / d,
                        touch.safe[1] / d,
                        touch.safe[2] / d,
                        touch.safe[3] / d
                    );
                    for (id, r) in &ui.buttons {
                        l.push_str(&format!(
                            " |B{} {:.1},{:.1},{:.1},{:.1}",
                            id,
                            r.x / d,
                            r.y / d,
                            r.w / d,
                            r.h / d
                        ));
                    }
                    for (t, r) in &ui.texts {
                        l.push_str(&format!(
                            " |T{} {:.1},{:.1},{:.1},{:.1}",
                            t.replace(' ', "_").replace('|', "/"),
                            r.x / d,
                            r.y / d,
                            r.w / d,
                            r.h / d
                        ));
                    }
                    line(&out, &l);
                    told_layout = key;
                }
            }
            prev_buttons = core::mem::take(&mut ui.buttons);
            busy += clock::monotonic_nanos() - began;
            let now = clock::monotonic_nanos();
            if now - report >= 1_000_000_000 {
                let el = (now - report) as f32 / 1e9;
                fps = frames as f32 / el;
                let (rw, rh) = r.render_size();
                let k = &app.game.keeper;
                let me = app.me_n();
                let held = app
                    .game
                    .held_by(me)
                    .map(|i| ITEM_NAMES[app.game.items[i].kind as usize])
                    .unwrap_or("NOTHING");
                line(
                    &out,
                    &format!(
                        "fps={:.1} frame-ms={:.2} size={}x{} render={}x{} quality={} screen={:?} film={:.1} day={} me={} host={} players={} pos={:.1},{:.1},{:.1} yaw={:.0} pitch={:.0} captured={} room={} keeper={:.1},{:.1},{:.1} kstate={} flags={} held={} light={} hidden={} net={:?} sent={} recv={} paused={} still={} drawn={} seen={:x}",
                        fps,
                        busy as f32 / 1e6 / frames.max(1) as f32,
                        sw,
                        sh,
                        rw,
                        rh,
                        LEVEL_NAMES[quality.level],
                        app.screen,
                        if app.screen == Screen::Film { app.film_t } else { -1.0 },
                        app.game.day,
                        me,
                        app.net.host(),
                        app.net.count(),
                        app.me.pos.x,
                        app.me.pos.y,
                        app.me.pos.z,
                        app.me.yaw.to_degrees(),
                        app.me.pitch.to_degrees(),
                        pointer::captured(win),
                        app.house.rooms[app.house.room_at(app.me.pos.add(v3(0.0, 0.3, 0.0))) as usize].name.replace(' ', "_"),
                        k.pos.x,
                        k.pos.y,
                        k.pos.z,
                        k.state.name(),
                        app.game.flags,
                        held.replace(' ', "_"),
                        app.me.light,
                        app.me.hidden.is_some(),
                        app.net.link,
                        app.net.sent,
                        app.net.received,
                        app.paused,
                        still_shot,
                        r.drawn,
                        r.parts
                    ),
                );
                frames = 0;
                busy = 0;
                report = now;
            }
            app.joined_once |= app.started;
            app.out_saw_power |= app.game.has(F_POWER);
        }
        app.net.close();
        line(
            &out,
            &format!(
                "day:{}\ncaught:{}\nflags:{}",
                app.game.day, app.caught_count, app.game.flags
            ),
        );
        let _ = window::close(win);
        0
    }
}

/// The story's picture: a band as wide as the screen and no taller than a
/// cinema frame allows, centred (in pixels: top, height). On a tall phone
/// it is a strip across the middle, the words under it.
fn film_band(w: f32, h: f32) -> (f32, f32) {
    // A cinema frame on a wide screen; on a phone held upright a squarer
    // one, so the picture fills more of it.
    let frame = if w < h { 1.2 } else { 1.85 };
    let bh = (w / frame).min(h);
    ((h - bh) * 0.5, bh)
}

/// The story's black bars, words and the way out of it.
fn draw_film(ui: &mut Ui, i: usize, local: f32, online: bool, touch: bool, safe: [f32; 4]) {
    // The whole window: the bars run under the notch; the words keep clear
    // of it by `safe` themselves.
    ui.whole();
    let (w, h) = ui.full;
    let (top, bh) = film_band(w, h);
    let black = [0.0, 0.0, 0.0, 1.0];
    if top > 0.5 {
        ui.rect(0.0, 0.0, w, top, black);
        ui.rect(0.0, top + bh, w, h - top - bh, black);
    }
    let shot = &film::SHOTS[i];
    let fade = film::fade(i, local);
    let alpha = (1.0 - fade).clamp(0.0, 1.0);
    let with = |c: Rgba, a: f32| [c[0], c[1], c[2], c[3] * a];
    // Words big enough to read on a phone held at arm's length.
    let px = if w < h {
        (ui.density * 2.0).round().max(2.0)
    } else {
        (h.min(w * 0.75) / 165.0)
            .max(ui.density * 2.2)
            .round()
            .max(2.0)
    };
    let line_h = px * 10.5;
    let room = w * if w > h { 0.86 } else { 0.9 };
    // A line too long for the width breaks into lines of even length, not
    // a long one and a word left over.
    let lines: Vec<String> = shot
        .lines
        .iter()
        .flat_map(|l| {
            let n = ui.wrap(l, px, room).len();
            let mut fit = room;
            if n > 1 {
                let (mut lo, mut hi) = (room * 0.3, room);
                for _ in 0..14 {
                    let mid = (lo + hi) * 0.5;
                    if ui.wrap(l, px, mid).len() > n {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                fit = hi;
            }
            ui.wrap(l, px, fit)
        })
        .collect();
    let block = lines.len() as f32 * line_h;
    let below = h - top - bh;
    let typed = film::typed(local);
    if i == film::TITLE {
        // The name of the game, then what it asks of you.
        let k = ((local - 0.9) / 1.2).clamp(0.0, 1.0) * alpha;
        let big = (px * 4.0).min(w * 0.8 / font::width("HUSH", 1.0));
        let cy = top + bh * 0.5 - big * 4.5;
        let tw = font::width("HUSH", big);
        ui.text("HUSH", w * 0.5 - tw * 0.5, cy, big, with(RED, k));
        let words = "STAY QUIET.";
        let n = ((local - 2.2) * 12.0).max(0.0) as usize;
        let shown: String = words.chars().take(n).collect();
        let sw = font::width(words, px * 1.3);
        ui.text(
            &shown,
            w * 0.5 - sw * 0.5,
            cy + big * 9.0,
            px * 1.3,
            with(PALE, alpha),
        );
    } else {
        // Under the picture when there is room, else over its foot on a
        // dark wash so the words read on any still.
        let y0 = if below > block + px * 8.0 {
            top + bh + px * 4.0
        } else {
            let foot = top + bh - safe[2].max(px * 3.0);
            let y = foot - block - px * 2.0;
            let steps = 8;
            let wash_top = y - px * 6.0;
            let span = (top + bh - wash_top).max(1.0);
            for k in 0..steps {
                let a = (k as f32 + 1.0) / steps as f32;
                let y1 = wash_top + span * k as f32 / steps as f32;
                ui.rect(
                    0.0,
                    y1,
                    w,
                    span / steps as f32 + 1.0,
                    [0.0, 0.0, 0.0, 0.55 * a * a * alpha.max(0.3)],
                );
            }
            y
        };
        let mut left = typed;
        for (k, l) in lines.iter().enumerate() {
            if left == 0 {
                break;
            }
            let n = l.chars().count();
            let shown: String = l.chars().take(left).collect();
            left = left.saturating_sub(n);
            let lw = font::width(l, px);
            ui.text(
                &shown,
                w * 0.5 - lw * 0.5,
                y0 + k as f32 * line_h,
                px,
                with(INK, alpha),
            );
        }
    }
    // How to leave it, quietly in the corner.
    let hint = match (touch, online) {
        (true, true) => "TAP TO SKIP FOR EVERYONE",
        (true, false) => "TAP TO SKIP",
        (false, true) => "ESC TO SKIP FOR EVERYONE",
        (false, false) => "ESC TO SKIP",
    };
    let hp = (px * 0.7).round().max(ui.least());
    let hw = font::width(hint, hp);
    let hy = if top > hp * 12.0 {
        top - hp * 10.0
    } else {
        safe[0] + hp * 4.0
    };
    ui.text(hint, w - safe[1] - hw - hp * 5.0, hy, hp, DIM);
}

/// The words over the game.
/// Who is in the house: a row each, in the player's colour, the host
/// marked, a light by whoever is talking, and what has become of them.
fn draw_roster(ui: &mut Ui, app: &App, cx: f32, top: f32, px: f32, playing: bool) -> f32 {
    let me = app.me_n();
    let mut rows: Vec<(u8, String, String)> = Vec::new();
    for q in 1..=4u8 {
        let here = if app.net.online() {
            q == app.net.me || app.net.present[q as usize]
        } else {
            q == me
        };
        if !here {
            continue;
        }
        let pl = &app.game.players[(q - 1) as usize];
        let mut name = app.player_name(q);
        if q == me {
            name = format!("{} (YOU)", name);
        }
        if app.net.online() && q == app.net.host() {
            name = format!("{}  HOST", name);
        }
        let state = if !playing {
            String::from("IN THE LOBBY")
        } else if pl.escaped {
            String::from("GOT OUT")
        } else if pl.down > 0.0 {
            String::from("TAKEN")
        } else if pl.hidden.is_some() {
            String::from("HIDING")
        } else if pl.trapped > 0.0 {
            String::from("IN A TRAP")
        } else {
            let r = app.house.room_at(pl.pos.add(v3(0.0, 0.3, 0.0))) as usize;
            app.house
                .rooms
                .get(r)
                .map(|r| format!("IN THE {}", r.name))
                .unwrap_or_default()
        };
        rows.push((q, name, state));
    }
    // Smaller in a narrow column, so a name never runs into its place.
    let wide1 = rows
        .iter()
        .map(|(_, n, st)| ui.width(n, 1.0) + ui.width(st, 1.0))
        .fold(0.0f32, f32::max)
        + 20.0;
    let tp = (px * 0.8)
        .round()
        .max(2.0)
        .min((ui.fit_w() / wide1).floor())
        .max(1.0);
    let row_h = tp * 13.0;
    // Wide enough for the longest name beside its place, never past the screen.
    let need = rows
        .iter()
        .map(|(_, n, st)| ui.width(n, tp) + ui.width(st, tp))
        .fold(0.0f32, f32::max)
        + tp * 20.0;
    let w = need.max(px * 120.0).min(ui.fit_w());
    let h = tp * 14.0 + row_h * rows.len() as f32;
    ui.panel(cx - w * 0.5, top, w, h);
    ui.text(
        "WHO IS HERE",
        cx - w * 0.5 + tp * 4.0,
        top + tp * 4.0,
        tp,
        DIM,
    );
    let mut y = top + tp * 15.0;
    for (q, name, state) in rows {
        let c = PLAYER_COLOURS[(q - 1) as usize];
        let col = [c[0] * 1.8, c[1] * 1.8, c[2] * 1.8, 1.0];
        let x = cx - w * 0.5 + tp * 4.0;
        let talking = app.time - app.speaking_t[q as usize] < 0.4
            || (q == me && app.mic.talking && app.mic.level > 0.015);
        let pulse = if talking {
            0.6 + 0.4 * (app.time * 14.0).sin().abs()
        } else {
            1.0
        };
        ui.disc(
            x + tp * 2.5,
            y + tp * 3.0,
            tp * 2.5,
            [col[0], col[1], col[2], pulse],
            !talking,
        );
        ui.text(&name, x + tp * 8.0, y, tp, col);
        let muted = q != me && app.muted[q as usize];
        let right = if muted {
            format!("{}  MUTED", state)
        } else {
            state
        };
        let rw = ui.width(&right, tp);
        let warn = right.starts_with("TAKEN") || right.starts_with("IN A TRAP");
        ui.text(
            &right,
            cx + w * 0.5 - rw - tp * 4.0,
            y,
            tp,
            if warn { RED } else { DIM },
        );
        y += row_h;
    }
    top + h
}

/// Elias's chalk map: the pieces found so far, the floor you stand on, and
/// for a little while after the bell strikes twelve, everyone in the house.
fn draw_map(ui: &mut Ui, app: &App, w: f32, h: f32, px: f32) {
    let g = &app.game;
    let pieces = g.map_pieces();
    let lvl = level_of(app.me.pos.y + 0.2);
    let (gx0, gz0, gx1, gz1) = GROUNDS;
    let (mw, mh) = (gx1 - gx0, gz1 - gz0);
    let k = ((w * 0.92) / mw).min((h * 0.72) / mh);
    let (pw, ph) = (mw * k, mh * k);
    let (x0, y0) = ((w - pw) * 0.5, (h - ph) * 0.5 + px * 6.0);
    ui.rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.55]);
    ui.rect(
        x0 - px * 3.0,
        y0 - px * 3.0,
        pw + px * 6.0,
        ph + px * 6.0,
        [0.018, 0.02, 0.022, 0.97],
    );
    let to = |x: f32, z: f32| (x0 + (x - gx0) * k, y0 + (z - gz0) * k);
    let third = |x: f32| -> u8 {
        if x < gx0 + mw / 3.0 {
            0
        } else if x < gx0 + mw * 2.0 / 3.0 {
            1
        } else {
            2
        }
    };
    // Which thirds are found: the pieces in the order they were taken.
    let found = |t: u8| t < pieces;
    let chalk: Rgba = [0.86, 0.86, 0.8, 0.9];
    let faint: Rgba = [0.86, 0.86, 0.8, 0.25];
    let line_w = (px * 0.5).max(1.0);
    let outline = |ui: &mut Ui, ax: f32, az: f32, bx: f32, bz: f32, col: Rgba| {
        let (a, b) = (to(ax, az), to(bx, bz));
        ui.rect(a.0, a.1, b.0 - a.0, line_w, col);
        ui.rect(a.0, b.1 - line_w, b.0 - a.0, line_w, col);
        ui.rect(a.0, a.1, line_w, b.1 - a.1, col);
        ui.rect(b.0 - line_w, a.1, line_w, b.1 - a.1, col);
    };
    for t in 0..3u8 {
        if !found(t) {
            // A torn gap where a piece is missing.
            let (a, _) = to(gx0 + mw * t as f32 / 3.0, gz0);
            ui.rect(a, y0, pw / 3.0, ph, [0.0, 0.0, 0.0, 0.95]);
        }
    }
    if lvl == 1 {
        for t in 0..3u8 {
            if found(t) {
                let ax = gx0 + mw * t as f32 / 3.0;
                outline(ui, ax, gz0, ax + mw / 3.0, gz1, faint);
            }
        }
    }
    for r in app.house.rooms.iter().skip(1) {
        let cx = (r.x0 + r.x1) * 0.5;
        if r.lvl as usize != lvl || !found(third(cx)) {
            continue;
        }
        outline(ui, r.x0, r.z0, r.x1, r.z1, chalk);
        let tpx = (px * 0.5).max(ui.density).round();
        let name = r.name.to_uppercase();
        if ui.width(&name, tpx) < (r.x1 - r.x0) * k * 0.92 {
            let (c, m) = (to(cx, (r.z0 + r.z1) * 0.5), tpx * 3.5);
            ui.centre_at(&name, c.0, c.1 - m, tpx, faint);
        }
    }
    let live = g.map_live > 0.0 && pieces >= 3;
    if live {
        let dot = |ui: &mut Ui, p: V3, col: Rgba, r: f32| {
            let (x, y) = to(p.x, p.z);
            let here = level_of(p.y + 0.2) == lvl;
            ui.disc(x, y, r, col, !here);
        };
        let tpx = (px * 0.6).max(ui.density).round();
        let mut tag = |ui: &mut Ui, p: V3, s: &str, col: Rgba| {
            let (x, y) = to(p.x, p.z);
            ui.text(s, x + px * 2.6, y - tpx * 3.5, tpx, col);
        };
        for (i, pl) in g.players.iter().enumerate() {
            if pl.present && !pl.escaped {
                let c = PLAYER_COLOURS[i];
                let col = [c[0], c[1], c[2], 1.0];
                dot(ui, pl.pos, col, px * 1.6);
                if i as u8 + 1 == app.me_n() {
                    tag(ui, pl.pos, "YOU", col);
                } else if !pl.name.is_empty() {
                    tag(ui, pl.pos, &pl.name.clone(), col);
                }
            }
        }
        dot(ui, g.keeper.pos, RED, px * 2.4);
        tag(ui, g.keeper.pos, "HIM", RED);
        dot(ui, g.pale.pos, [0.9, 0.9, 1.0, 0.85], px * 1.2);
        tag(ui, g.pale.pos, "HER", [0.9, 0.9, 1.0, 0.85]);
    }
    let floor = [
        "THE CRYPT AND CELLARS",
        "THE GROUND FLOOR AND GROUNDS",
        "UPSTAIRS",
        "THE ATTIC",
    ];
    ui.centre("THE CHALK MAP", y0 - px * 20.0, px * 1.4, INK);
    ui.centre(
        &format!("{}  -  {} OF 3 PIECES", floor[lvl.min(3)], pieces),
        y0 - px * 9.0,
        (px * 0.75).round().max(2.0),
        DIM,
    );
    let foot = if pieces == 0 {
        String::from("NOTHING YET. ITS PIECES ARE LOCKED AWAY IN THE HOUSE")
    } else if live {
        format!("THE CHALK IS MOVING. {} SECONDS", g.map_live.ceil() as u32)
    } else if pieces < 3 {
        String::from("TORN. FIND THE REST OF IT")
    } else {
        String::from("THE CHALK IS COLD. IT WAKES WHEN THE CHAPEL BELL STRIKES TWELVE")
    };
    ui.centre(
        &foot,
        y0 + ph + px * 6.0,
        (px * 0.75).round().max(2.0),
        if live { PALE } else { DIM },
    );
}

fn hud_play(ui: &mut Ui, app: &App, prompt: Option<&str>, touch: &Touch, _fps: f32) {
    let (w, h) = ui.screen;
    let px = ui.px;
    let me = app.me_n();
    let g = &app.game;
    if app.me.caught.is_some() {
        return;
    }
    // The day card at the start of each day.
    if app.day_card > 0.0 {
        let a = clamp(app.day_card.min(5.0 - app.day_card) * 1.2, 0.0, 1.0);
        let left = 6 - g.day as i32;
        ui.centre(
            &format!("DAY {}", g.day),
            h * 0.36,
            px * 3.0,
            [0.8, 0.1, 0.08, a],
        );
        let sub = match left {
            _ if rules(g.difficulty).days == 1 => String::from("ONE NIGHT. NO SECOND CHANCE"),
            5 => String::from("FIVE DAYS TO LEAVE"),
            1 => String::from("THE LAST DAY"),
            n => format!("{} DAYS LEFT", n),
        };
        ui.centre(&sub, h * 0.36 + px * 28.0, px, [0.8, 0.76, 0.7, a]);
    }
    // The crosshair: a dot, brighter over something usable.
    if app.me.hidden.is_none() && app.me.reading.is_none() && app.me.pad.is_none() {
        let c = if prompt.is_some() {
            [0.95, 0.9, 0.8, 0.9]
        } else {
            [0.8, 0.8, 0.8, 0.35]
        };
        let s = (px * 0.8).max(2.0);
        ui.rect(w * 0.5 - s * 0.5, h * 0.5 - s * 0.5, s, s, c);
        if let Some(p) = prompt {
            let label = if touch.seen {
                String::from(p)
            } else {
                format!("E  {}", p)
            };
            ui.centre(&label, h * 0.5 + px * 8.0, px, INK);
        }
    }
    if let Some(hd) = app.me.hidden {
        let kind = app.house.hides[hd as usize].kind;
        if kind == 2 {
            // The crack under a lid.
            ui.rect(0.0, 0.0, w, h * 0.43, [0.0, 0.0, 0.0, 0.97]);
            ui.rect(0.0, h * 0.57, w, h * 0.43, [0.0, 0.0, 0.0, 0.97]);
        }
        ui.centre(
            if touch.seen {
                "HIDING. MOVE TO COME OUT"
            } else {
                "HIDING. E OR WALK TO COME OUT"
            },
            h - px * 30.0,
            px,
            DIM,
        );
    }
    // Top left: the day, and whether you are online.
    ui.text(
        &format!("DAY {}", g.day),
        px * 4.0,
        px * 4.0,
        px,
        [0.75, 0.12, 0.1, 0.9],
    );
    if app.net.online() {
        let n = app.net.count();
        let status = match &app.net.link {
            Link::Live => format!(
                "HOUSE {}  {} HERE{}",
                app.net.code.to_ascii_uppercase(),
                n,
                if app.is_host() { "  HOST" } else { "" }
            ),
            Link::Connecting => String::from("RECONNECTING..."),
            Link::Full => String::from("HOUSE FULL"),
            Link::NoHouse => String::from("NO HOUSE WITH THAT CODE"),
            Link::Failed(_) => String::from("LOST THE HOUSE. TRYING AGAIN..."),
            Link::Off => String::new(),
        };
        let sw = ui.width(&status, px);
        ui.text(&status, w - sw - px * 4.0, px * 4.0, px, DIM);
    }
    // Bottom left: what is in your hand, the torch, your breath.
    let held = g.held_by(me).map(|i| g.items[i].kind);
    let y = h - px * 14.0;
    match held {
        Some(k) => {
            let it = g.held_by(me).map(|i| g.items[i]);
            let name = match (k, it.map(|i| i.charges)) {
                (FLARE_GUN, Some(0)) => String::from("FLARE GUN, EMPTY"),
                (SPRAY, Some(c)) => format!("SPRAY CAN, {} LEFT", c),
                (MUSIC_BOX, Some(0)) => String::from("MUSIC BOX, RUN DOWN"),
                _ => String::from(ITEM_NAMES[k as usize]),
            };
            let name = if matches!(k, FLARE_GUN | SPRAY | MUSIC_BOX) && !touch.seen {
                format!("{}   Q TO USE", name)
            } else {
                name
            };
            ui.text(&name, px * 4.0, y - px * 10.0, px, PALE);
            ui.text(
                ITEM_HINTS[k as usize],
                px * 4.0,
                y,
                (px * 0.75).round().max(2.0),
                DIM,
            );
        }
        None => ui.text(
            "EMPTY HANDS",
            px * 4.0,
            y,
            (px * 0.75).round().max(2.0),
            DIM,
        ),
    }
    let bw = px * 30.0;
    let bx = w - bw - px * 4.0;
    ui.text(
        "TORCH",
        bx - px * 36.0,
        y,
        (px * 0.75).round().max(2.0),
        DIM,
    );
    ui.rect(bx, y, bw, px * 2.0, [0.15, 0.14, 0.13, 0.8]);
    let bc = if app.me.battery < 0.15 {
        [0.8, 0.15, 0.1, 0.9]
    } else {
        [0.8, 0.75, 0.55, 0.9]
    };
    ui.rect(bx, y, bw * app.me.battery, px * 2.0, bc);
    if app.me.stamina < 0.99 {
        ui.rect(
            bx,
            y - px * 4.0,
            bw * app.me.stamina,
            px * 1.0,
            [0.6, 0.6, 0.65, 0.7],
        );
    }
    let mine = &g.players[(me - 1) as usize];
    if mine.trapped > 0.0 {
        ui.centre("YOUR LEG IS CAUGHT IN A TRAP", h * 0.62, px, RED);
    } else if mine.hurt > 0.0 {
        ui.text(
            "LIMPING",
            px * 4.0,
            y - px * 22.0,
            (px * 0.75).round().max(2.0),
            RED,
        );
    }
    // Names over the others.
    let (eye, yaw, pitch) = app.me.eye(&app.house);
    let vp = camera(eye, yaw, pitch, w / h.max(1.0));
    for (q, p) in g.players.iter().enumerate() {
        if q as u8 + 1 == me || !p.present || p.escaped || p.hidden.is_some() {
            continue;
        }
        let head = p.pos.add(v3(0.0, if p.crouch { 1.3 } else { 2.0 }, 0.0));
        let c = [
            vp[0] * head.x + vp[4] * head.y + vp[8] * head.z + vp[12],
            vp[1] * head.x + vp[5] * head.y + vp[9] * head.z + vp[13],
            vp[3] * head.x + vp[7] * head.y + vp[11] * head.z + vp[15],
        ];
        if c[2] <= 0.05 || head.sub(eye).len() > 18.0 {
            continue;
        }
        let (sx, sy) = ((c[0] / c[2] * 0.5 + 0.5) * w, (0.5 - c[1] / c[2] * 0.5) * h);
        let name = if p.name.is_empty() {
            format!("PLAYER {}", q + 1)
        } else {
            p.name.clone()
        };
        let col = PLAYER_COLOURS[q];
        let np = (px * 0.75).round().max(2.0);
        let label = if p.down > 0.0 {
            format!("{} (TAKEN)", name)
        } else if app.muted[q + 1] {
            format!("{} (MUTED)", name)
        } else {
            name
        };
        if app.time - app.speaking_t[q + 1] < 0.4 && !app.muted[q + 1] {
            // Speaking: a small mouth of light beside the name.
            let lw = ui.width(&label, np);
            let pulse = 0.6 + 0.4 * (app.time * 14.0).sin().abs();
            ui.disc(
                sx + lw * 0.5 + np * 4.0,
                sy - np * 4.5,
                np * 2.2,
                [0.9, 0.85, 0.6, pulse],
                false,
            );
        }
        ui.centre_at(
            &label,
            sx,
            sy - np * 8.0,
            np,
            [col[0] * 1.8, col[1] * 1.8, col[2] * 1.8, 0.9],
        );
    }
    if app.roster_shown {
        draw_roster(ui, app, w * 0.5, px * 22.0, px, true);
    }
    // Chat: the last few lines, fading, bottom left.
    if app.net.online() || !app.chat.is_empty() {
        let cp = (px * 0.75).round().max(2.0);
        // On a phone the left thumb lives at the bottom left: chat reads
        // from the upper left, downwards, instead.
        let phone = touch.seen;
        let step = if phone { -1.0 } else { 1.0 };
        let mut y = if phone { h * 0.34 } else { h - px * 36.0 };
        if app.chat_open {
            let typed = format!("SAY: {}_", app.chat_text);
            let tw = ui.width(&typed, cp).max(px * 60.0);
            ui.panel(px * 3.0, y - cp * 2.0, tw + px * 3.0, cp * 11.0);
            ui.text(&typed, px * 4.5, y, cp, INK);
            y -= step * cp * 12.0;
        }
        let mut shown: Vec<&(u8, String, String, f32)> = app.chat.iter().rev().take(5).collect();
        if phone {
            shown.reverse();
        }
        for (p, name, words, at) in shown {
            let age = app.time - at;
            let a = if app.chat_open {
                1.0
            } else {
                clamp((14.0 - age) / 4.0, 0.0, 1.0)
            };
            if a <= 0.0 {
                continue;
            }
            if *p == 0 {
                ui.text(words, px * 4.0, y, cp, [0.62, 0.58, 0.52, a * 0.9]);
            } else {
                let col = PLAYER_COLOURS[(*p - 1) as usize];
                let who = format!("{}: ", name);
                ui.text(
                    &who,
                    px * 4.0,
                    y,
                    cp,
                    [col[0] * 1.9, col[1] * 1.9, col[2] * 1.9, a],
                );
                let ww = ui.width(&who, cp);
                ui.text(words, px * 4.0 + ww, y, cp, [0.86, 0.82, 0.76, a]);
            }
            y -= step * cp * 10.0;
        }
    }
    if app.net.online() {
        let cp = (px * 0.75).round().max(2.0);
        if app.mic.talking {
            let lvl = clamp(app.mic.level * 6.0, 0.0, 1.0);
            ui.text(
                "TALKING",
                w - px * 50.0,
                h - px * 24.0,
                cp,
                [0.9, 0.85, 0.6, 1.0],
            );
            ui.rect(
                w - px * 50.0,
                h - px * 18.0,
                px * 30.0,
                cp,
                [0.1, 0.1, 0.1, 0.7],
            );
            ui.rect(
                w - px * 50.0,
                h - px * 18.0,
                px * 30.0 * lvl,
                cp,
                if lvl > 0.6 {
                    [0.8, 0.15, 0.1, 0.9]
                } else {
                    [0.85, 0.8, 0.6, 0.9]
                },
            );
        } else if app.time - app.started_at < 30.0
            && !touch.seen
            && !matches!(app.mic.state, talk::MicState::Refused(_))
        {
            let hint = if app.settings.open_mic {
                "MIC OPEN.  T TO TYPE.  TAB: WHO IS HERE"
            } else {
                "HOLD V TO TALK.  T TO TYPE.  TAB: WHO IS HERE"
            };
            ui.text(
                hint,
                w - ui.width(hint, cp) - px * 4.0,
                h - px * 24.0,
                cp,
                DIM,
            );
        }
    }
    if let Some((s, t)) = app.toast.as_ref() {
        ui.centre(s, h * 0.72, px, [0.85, 0.8, 0.72, clamp(*t, 0.0, 1.0)]);
    }
    // Reading, typing a code, paused.
    if let Some(id) = app.me.reading {
        let text = note_text(id, g);
        ui.note(&text);
        ui.centre(
            if touch.seen {
                "TAP TO PUT IT DOWN"
            } else {
                "E OR CLICK TO PUT IT DOWN"
            },
            h - px * 12.0,
            (px * 0.75).round().max(2.0),
            DIM,
        );
    }
    if app.me.map {
        draw_map(ui, app, w, h, px);
    }
    if let Some((mode, code)) = app.me.pad.as_ref() {
        let len = pad_len(*mode);
        let pw = px * 70.0;
        let ph = px * 100.0;
        let (x0, y0) = ((w - pw) * 0.5, (h - ph) * 0.5);
        ui.panel(x0, y0, pw, ph);
        ui.centre(
            match *mode {
                PAD_SAFE => "THE SAFE'S DIAL",
                PAD_GATE => "THE GATE'S DIAL",
                PAD_CLOCK => "SET THE HANDS: AN HOUR, 01 TO 12",
                PAD_PIANO => "THE PIANO: FIVE NOTES",
                _ => "THE KEYPAD",
            },
            y0 + px * 5.0,
            px,
            DIM,
        );
        let mut shown: String = if *mode == PAD_PIANO {
            code.chars()
                .map(|c| {
                    let k = (c as u8).saturating_sub(b'1') as usize;
                    KEYS[k.min(6)]
                })
                .collect::<Vec<&str>>()
                .join("")
        } else {
            code.clone()
        };
        while shown.chars().count() < len {
            shown.push('-');
        }
        ui.centre(&shown, y0 + px * 16.0, px * 2.0, PALE);
        let keys: &[&str] = if *mode == PAD_PIANO {
            &["C", "D", "E", "F", "G", "A", "B", "<", "X"]
        } else {
            &["1", "2", "3", "4", "5", "6", "7", "8", "9", "<", "0", "X"]
        };
        for (i, label) in keys.iter().enumerate() {
            let (col, row) = (i % 3, i / 3);
            let id = match *label {
                "<" => B_PAD + 10,
                "X" => B_PAD + 11,
                d if *mode == PAD_PIANO => {
                    B_PAD + 1 + KEYS.iter().position(|k| *k == d).unwrap_or(0) as u32
                }
                d => B_PAD + d.parse::<u32>().unwrap_or(0),
            };
            let cx = x0 + pw * (0.25 + col as f32 * 0.25);
            ui.button(
                id,
                label,
                cx,
                y0 + px * 34.0 + row as f32 * px * 15.0,
                px * 14.0,
            );
        }
        if let Some((_, t)) = app.me.pad_said {
            if t > 0.0 {
                ui.centre("WRONG", y0 - px * 12.0, px, RED);
            }
        }
    }
    if app.waiting_click && app.me.caught.is_none() && app.me.escaped.is_none() {
        ui.rect(0.0, h * 0.42, w, px * 26.0, [0.0, 0.0, 0.0, 0.6]);
        ui.centre("CLICK TO PLAY", h * 0.42 + px * 5.0, px * 1.5, PALE);
        ui.centre(
            "THE HOUSE WAITS WHILE YOUR MOUSE IS AWAY",
            h * 0.42 + px * 17.0,
            (px * 0.75).round().max(2.0),
            DIM,
        );
    }
    if app.paused {
        ui.rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 0.55]);
        // The probe judges the menu, not the dimmed play screen under it.
        ui.texts.clear();
        let n_items = 4.0
            + if app.net.online() {
                1.0 + (1..=4u8)
                    .filter(|q| *q != me && g.players[(*q - 1) as usize].present)
                    .count() as f32
            } else {
                0.0
            };
        let full_px = ui.px;
        if touch.seen {
            ui.px = ui.px.max((ui.density * 3.4).round());
        }
        let c = ui.columns(27.0, n_items * 16.0 - 3.0, 7.0);
        let px = c.px;
        ui.left(&c);
        ui.centre("PAUSED", c.ly, px * 2.0, INK);
        if !app.solo {
            ui.centre("THE HOUSE DOES NOT STOP FOR YOU", c.ly + px * 20.0, px, RED);
        }
        ui.right(&c);
        let mic_label = String::from(if app.settings.open_mic {
            "MIC: ALWAYS OPEN"
        } else {
            "MIC: HOLD V TO TALK"
        });
        let mut items: Vec<(u32, String)> = vec![
            (B_RESUME, String::from("BACK TO THE HOUSE")),
            (B_PAUSE_SETTINGS, String::from("SETTINGS")),
            (B_HOWTO, String::from("HOW TO PLAY")),
        ];
        if app.net.online() {
            items.push((B_MIC, mic_label));
            for q in 1..=4u8 {
                if q != me && g.players[(q - 1) as usize].present {
                    let n = app.player_name(q);
                    items.push((
                        B_MUTE + q as u32,
                        if app.muted[q as usize] {
                            format!("HEAR {}", n)
                        } else {
                            format!("MUTE {}", n)
                        },
                    ));
                }
            }
        }
        items.push((B_QUIT, String::from("LEAVE")));
        let refs: Vec<(u32, &str)> = items.iter().map(|(i, l)| (*i, l.as_str())).collect();
        ui.menu(&refs, c.ry);
        ui.px = full_px;
        ui.col = None;
    }
    // Touch controls.
    if touch.seen && !app.paused {
        let mut fingers_stick = None;
        for f in &touch.fingers {
            if let Finger::Stick(cx, cy) = f.1 {
                let (ox, oy) = ui.origin;
                fingers_stick = Some((cx - ox, cy - oy, f.3 .0 - ox, f.3 .1 - oy));
            }
        }
        let base = touch.stick_r;
        let rest = (base * 1.6, h - base * 1.6);
        let (cx, cy, x, y) = fingers_stick.unwrap_or((rest.0, rest.1, rest.0, rest.1));
        ui.disc(cx, cy, base, [0.9, 0.9, 0.9, 0.12], false);
        ui.disc(cx, cy, base, [0.9, 0.9, 0.9, 0.35], true);
        let (dx, dy) = (x - cx, y - cy);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let k = if len > base * 0.6 {
            base * 0.6 / len
        } else {
            1.0
        };
        ui.disc(
            cx + dx * k,
            cy + dy * k,
            base * 0.45,
            [0.9, 0.9, 0.9, 0.4],
            false,
        );
        let weapon = app.game.held_by(app.me_n()).map(|i| app.game.items[i].kind);
        for &(id, bx, by, r, label) in &touch.spots {
            if !touch_shown(id, app.net.online()) {
                continue;
            }
            let label = match (id, weapon) {
                (T_THROW, Some(FLARE_GUN)) => "FIRE",
                (T_THROW, Some(SPRAY)) => "SPRAY",
                (T_THROW, Some(MUSIC_BOX)) => "WIND",
                _ => label,
            };
            // The spots are window pixels; the HUD draws inside the safe part.
            let (bx, by) = (bx - ui.origin.0, by - ui.origin.1);
            let held = touch.held.contains(&id);
            ui.disc(
                bx,
                by,
                r,
                if held {
                    [0.6, 0.1, 0.08, 0.5]
                } else {
                    [0.05, 0.05, 0.05, 0.45]
                },
                false,
            );
            ui.disc(bx, by, r, [0.9, 0.85, 0.8, 0.5], true);
            let lp = ((r * 0.42) / 14.0).round().max(2.0).min(px * 1.2);
            ui.centre_at(label, bx, by - lp * 3.5, lp, PALE);
        }
    }
}

/// One job of the scripted tour.
#[derive(Clone, Copy, Debug)]
enum Job {
    Take(u8),
    Use(Target, V3),
    Read(u8),
    Hide(u8),
    Keypad,
    Safe,
    /// The four numbers at the gate's dial, in the lodge.
    Gate,
    /// Read the numbers off the attic's round window.
    Glass,
    Battery,
    Throw,
    Caught,
    /// Out of the front door and down the path to the lodge.
    Out,
    /// Through the open gate and into the lane.
    Leave,
    Wait(f32),
    /// Wait here until the house has this flag (a partner's work).
    WaitFlag(u32),
    /// Both of you through the crypt's stone door: whoever is on the far
    /// side holds it for the other; if neither is, the lower number holds
    /// it from below while the other goes up, then the other way round.
    Cross,
    /// Stand at this lever until the partner is at the other, then pull.
    Lever(u8),
    /// Out through the open cart gate into the fields.
    Cart,
}

/// The tour's walker: follows the Keeper's paths with the player's own
/// legs (the same movement, collisions and stairs a person gets).
struct Walker {
    goal: V3,
    points: Vec<V3>,
    i: usize,
    stuck: f32,
    best: f32,
    reach: f32,
    /// Doors it has pushed open on this walk, and when (a door he shut
    /// again is tried once more after a pause, never every frame).
    tried: Vec<(usize, f32)>,
    /// Times it has chosen its way again after getting stuck.
    replans: u8,
}

struct Tour {
    jobs: Vec<Job>,
    at: usize,
    walk: Option<Walker>,
    wait: f32,
    phase: u8,
    done: bool,
    /// Running from him: where to, and for how long before choosing again.
    flee: Option<Walker>,
    flee_t: f32,
    face_t: f32,
    /// How long it has waited at the stairs for him to go.
    stair_wait: f32,
    catches_seen: u32,
    /// Hiding until he has gone: which place, how long in it, on the way to it.
    hiding: Option<(u8, f32, bool)>,
    /// Holding the stone: how long the partner has been away from it.
    hold_t: f32,
    /// Seconds to the next look at whether the way ahead runs into him.
    replan: f32,
}

fn tour_jobs(kind: &str, house: &House) -> Vec<Job> {
    let fr = house.doors[D_FRONT as usize].centre;
    let stand_front = v3(fr.x, 0.0, fr.z - 1.0);
    match kind {
        // The shortest way out, as a player who only wants to escape would
        // go: every front-door lock, the power for the keypad, and out. No
        // torch battery, bottle, petrol, safe or car.
        "front" => {
            let full = tour_jobs("door", house);
            let mut jobs: Vec<Job> = Vec::new();
            for j in full {
                let extra = matches!(
                    j,
                    Job::Take(BATTERY)
                        | Job::Battery
                        | Job::Take(BOTTLE)
                        | Job::Throw
                        | Job::Hide(_)
                );
                if !extra {
                    jobs.push(j);
                }
                if matches!(jobs.last(), Some(Job::Keypad)) {
                    break;
                }
            }
            jobs.extend([Job::Glass, Job::Out, Job::Gate, Job::Leave]);
            jobs
        }
        // Two people, no front door: one opens the cellar, the other breaks
        // the bricked wall through to the crypt; one holds the stone while
        // the other goes up, then the other way round; across the grounds
        // to a lever each, pulled together, and out of the cart gate.
        "team1" => vec![
            Job::Take(CELLAR_KEY),
            Job::Use(Target::CellarLock, v3(8.0, 0.0, 0.5)),
            Job::WaitFlag(F_TUNNEL),
            Job::Cross,
            Job::Lever(0),
            Job::Cart,
        ],
        "team2" => vec![
            Job::Take(CROWBAR),
            Job::WaitFlag(F_CELLAR),
            Job::Use(Target::Bricks, v3(1.2, -3.0, 7.25)),
            Job::Cross,
            Job::Lever(1),
            Job::Cart,
        ],
        "lose" => vec![
            Job::Wait(2.0),
            Job::Caught,
            Job::Wait(5.0),
            Job::Caught,
            Job::Wait(5.0),
            Job::Caught,
            Job::Wait(5.0),
            Job::Caught,
            Job::Wait(5.0),
            Job::Caught,
            Job::Wait(6.0),
        ],
        _ => vec![
            Job::Read(0),
            Job::Take(HAMMER),
            Job::Use(Target::Plank, stand_front),
            Job::Take(CROWBAR),
            Job::Use(Target::Boards, v3(8.0, 0.0, 1.95)),
            Job::Take(CUTTERS),
            Job::Use(Target::Chain, stand_front),
            Job::Take(PADLOCK_KEY),
            Job::Use(Target::Padlock, stand_front),
            Job::Take(HOOK),
            Job::Use(Target::Hatch, v3(7.7, 3.0, 7.0)),
            Job::Take(FUSE),
            Job::Take(CELLAR_KEY),
            Job::Use(Target::CellarLock, v3(8.0, 0.0, 0.5)),
            Job::Take(FUSE),
            Job::Use(Target::FuseBox, v3(12.0, -3.0, 0.9)),
            Job::Take(BATTERY),
            Job::Battery,
            Job::Take(BOTTLE),
            Job::Throw,
            Job::Hide(4),
            Job::Keypad,
            Job::Take(FUEL),
            Job::Use(Target::Car, v3(20.2, 0.0, 3.2)),
            Job::Safe,
            Job::Take(CAR_KEY),
            Job::Use(Target::Car, v3(20.2, 0.0, 3.2)),
            Job::Use(Target::GarageButton, v3(16.8, 0.0, 5.2)),
            Job::Wait(3.0),
            Job::Glass,
            Job::Out,
            Job::Gate,
            Job::Leave,
        ],
    }
}

impl App {
    fn walk_to(&self, goal: V3, reach: f32) -> Walker {
        let doors = self.game.door_boxes(&self.house);
        let from = self.house.nearest_node(self.me.pos, &doors);
        let to = self.house.nearest_node(goal, &[]);
        let g = &self.game;
        let hatch = g.hatch_open > 0.9;
        // A careful person goes round him: no way that passes within a few
        // metres of where he stands, if there is another.
        let k = g.keeper.pos;
        let nodes = &self.house.nodes;
        let clear_of_him = |e: &Edge| {
            let (a, b) = (nodes[e.a], nodes[e.b]);
            if (a.y - k.y).abs() > 1.6 && (b.y - k.y).abs() > 1.6 {
                return true;
            }
            let ab = v3(b.x - a.x, 0.0, b.z - a.z);
            let ak = v3(k.x - a.x, 0.0, k.z - a.z);
            let t = clamp(ak.dot(ab) / ab.dot(ab).max(0.01), 0.0, 1.0);
            ak.sub(ab.scale(t)).len() > 3.2
        };
        let open = |e: &Edge| {
            (!e.ladder || hatch)
                && match e.door {
                    Some(D_BASEMENT) => g.has(F_CELLAR),
                    Some(D_FRONT) => g.door_want[D_FRONT as usize],
                    Some(D_GARAGE) => g.garage_lift > 0.7,
                    Some(D_TUNNEL) => g.has(F_TUNNEL),
                    Some(D_BACKDOOR) => g.has(F_BACKBAR),
                    Some(D_GATE) => g.has(F_GATE),
                    Some(D_CART) => g.has(F_LEVERS),
                    Some(D_SLAB) => g.door_open[D_SLAB as usize] > 0.9 && g.slab_by != self.me_n(),
                    _ => true,
                }
        };
        let near = g.keeper.state != KState::Down && k.sub(self.me.pos).len() < 14.0;
        let mut path = if near {
            self.house
                .path(from, to, &|e: &Edge| open(e) && clear_of_him(e))
        } else {
            Vec::new()
        };
        if path.is_empty() {
            path = self.house.path(from, to, &open);
        }
        let mut points: Vec<V3> = path.iter().map(|n| self.house.nodes[*n]).collect();
        points.push(goal);
        Walker {
            goal,
            points,
            i: 0,
            stuck: 0.0,
            best: f32::MAX,
            reach,
            tried: Vec::new(),
            replans: 0,
        }
    }
}

/// Past the crypt's stone: on the steps above it, in the chapel or out on
/// the grounds (the team's way never opens the house's own doors).
fn far_of_stone(app: &App, q: V3) -> bool {
    let sl = app.house.fix.slab;
    let on_steps = q.z > sl.z + 0.25 && q.x < -11.2 && q.x > -13.0 && q.y > -3.2 && q.y < 0.6;
    on_steps
        || matches!(
            app.house.room_at(q.add(v3(0.0, 0.3, 0.0))),
            house::OUTSIDE | house::CHAPEL | house::PORCH | house::GREENHOUSE | house::LODGE
        )
}

/// Where the other player in the house is (the tour's partner), if anyone.
fn partner_pos(app: &App) -> Option<V3> {
    let me = app.me_n();
    app.game
        .players
        .iter()
        .enumerate()
        .find(|(q, pl)| pl.present && *q as u8 + 1 != me && !pl.escaped)
        .map(|(_, pl)| pl.pos)
}

/// Where the tour's legs go this frame: (forward, yaw), or None when there.
fn walker_drive(app: &mut App, w: &mut Walker, dt: f32, out: &OutputStream) -> Option<(f32, f32)> {
    let p = app.me.pos;
    while w.i < w.points.len() {
        let q = w.points[w.i];
        let last = w.i + 1 == w.points.len();
        let r = if last { w.reach } else { 0.45 };
        if flat_dist(p, q) < r && (q.y - p.y).abs() < 1.4 {
            w.i += 1;
            w.best = f32::MAX;
            w.stuck = 0.0;
        } else {
            break;
        }
    }
    if w.i >= w.points.len() {
        return None;
    }
    let q = w.points[w.i];
    let d = flat_dist(p, q);
    if d < w.best - 0.05 {
        w.best = d;
        w.stuck = 0.0;
    } else {
        w.stuck += dt;
    }
    // A shut door in the way: open it, as a person would. Only the one on
    // the way to the next point, and not again straight after he shut it.
    let me = app.me_n();
    let n_doors = app.house.doors.len();
    let now = app.time;
    for i in 0..n_doors {
        let door_centre = app.house.doors[i].centre;
        if i == D_FRONT as usize
            || i == D_GARAGE as usize
            || i == D_TUNNEL as usize
            || i == D_GATE as usize
            || special_door(i) && !matches!(i as u8, D_BASEMENT | D_CUPBOARD | D_BACKDOOR)
            || (i == D_BACKDOOR as usize && !app.game.has(F_BACKBAR))
            || app.game.door_want[i]
        {
            continue;
        }
        let to = door_centre.sub(p);
        let seg = v3(q.x - p.x, 0.0, q.z - p.z);
        let along = clamp(
            v3(to.x, 0.0, to.z).dot(seg) / seg.dot(seg).max(0.01),
            0.0,
            1.0,
        );
        let off = v3(to.x, 0.0, to.z).sub(seg.scale(along)).len();
        let recent = w.tried.iter().any(|(d, at)| *d == i && now - *at < 2.5);
        if v3(to.x, 0.0, to.z).len() < 1.3
            && off < 0.9
            && !recent
            && (door_centre.y - 1.0 - p.y).abs() < 1.0
        {
            w.tried.retain(|(d, _)| *d != i);
            w.tried.push((i, now));
            let t = if i == D_BASEMENT as usize && !app.game.has(F_CELLAR) {
                continue;
            } else if i == D_CUPBOARD as usize && !app.game.has(F_BOARDS) {
                continue;
            } else {
                Target::Door(i as u8)
            };
            app.act(Act::Use(t));
            line(out, &format!("tour:opened door {}", i));
            let _ = me;
        }
    }
    if w.stuck > 4.0 {
        // Far from the next point: think again before anything else (a
        // door shut, a stone fell); only a short step is ever skipped.
        let hop = p.sub(q).len();
        if hop > 1.6 && w.replans < 3 {
            let replans = w.replans + 1;
            *w = app.walk_to(w.goal, w.reach);
            w.replans = replans;
            line(
                out,
                &format!(
                    "tour:no way on at {:.1},{:.1},{:.1}, choosing again",
                    p.x, p.y, p.z
                ),
            );
            return Some((0.0, app.me.yaw));
        }
        line(
            out,
            &format!(
                "tour:stuck at {:.1},{:.1},{:.1} going to {:.1},{:.1},{:.1}; stepping on {:.1} m",
                p.x, p.y, p.z, q.x, q.y, q.z, hop
            ),
        );
        let f = app.house.floor_at(q.x, q.z, q.y + 0.3, true).unwrap_or(q.y);
        app.me.pos = v3(q.x, f, q.z);
        w.stuck = 0.0;
        w.i += 1;
        return Some((0.0, app.me.yaw));
    }
    Some((1.0, yaw_to(p, q)))
}

fn tour_step(app: &mut App, t: &mut Tour, dt: f32, out: &OutputStream) -> Option<(f32, f32)> {
    app.bot_run = false;
    if t.done || app.me.caught.is_some() || app.me.wake > 1.0 {
        return None;
    }
    // A line every half minute: what it is doing, where, where he is.
    if (app.time / 30.0).floor() != ((app.time - dt) / 30.0).floor() {
        let k = &app.game.keeper;
        line(out, &format!("tour:status job {} {:?} at {:.1},{:.1},{:.1} keeper {:?} {:.1},{:.1},{:.1} day {} hiding {}", t.at, t.jobs.get(t.at), app.me.pos.x, app.me.pos.y, app.me.pos.z, k.state, k.pos.x, k.pos.y, k.pos.z, app.game.day, t.hiding.is_some()));
    }
    // Caught: wake in bed and start the job again from there.
    if app.caught_count != t.catches_seen {
        t.catches_seen = app.caught_count;
        t.walk = None;
        t.flee = None;
        t.phase = 0;
        t.wait = 1.0;
        app.me.hidden = None;
        if let Some(Job::Use(..)) = t.jobs.get(t.at) {
            let holding = app.game.held_by(app.me_n()).is_some();
            if !holding && t.at > 0 {
                if let Some(Job::Take(_)) = t.jobs.get(t.at - 1) {
                    t.at -= 1;
                }
            }
        }
        line(
            out,
            &format!("tour:woke on day {}, going back to the job", app.game.day),
        );
        return None;
    }
    let me = app.me_n();
    let k_pos = app.game.keeper.pos;
    let k_state = app.game.keeper.state;
    let p = app.me.pos;
    let same_floor = level_of(k_pos.y + 0.2) == level_of(p.y + 0.2);
    let hunted = k_state == KState::Chase && app.game.keeper.target == me;
    // Hiding, the way a careful person does: get out of his sight first,
    // slip into the nearest place, and stay until he has gone.
    if let Some((h, held, arrived)) = t.hiding {
        let hd = app.house.hides[h as usize];
        if !arrived {
            if t.walk.is_none() {
                t.walk = Some(app.walk_to(hd.exit, 0.35));
            }
            if let Some(mut w) = t.walk.take() {
                let drive = walker_drive(app, &mut w, dt, out);
                if drive.is_some() {
                    t.walk = Some(w);
                    app.bot_run = hunted;
                    return drive;
                }
            }
            app.me.hidden = Some(h);
            app.me.pos = hd.exit;
            t.hiding = Some((h, 0.0, true));
            line(
                out,
                &format!(
                    "tour:hid in {} from him",
                    app.house.rooms[hd.room as usize].name
                ),
            );
            return None;
        }
        let held = held + dt;
        let near = (level_of(k_pos.y + 0.2) == level_of(hd.exit.y + 0.2)
            && k_pos.sub(hd.exit).len() < 15.0)
            || k_pos.sub(hd.exit).len() < 8.0
            || (matches!(
                k_state,
                KState::Search | KState::Investigate | KState::Check
            ) && k_pos.sub(hd.exit).len() < 12.0);
        // Out only once he has gone: a minute at most while he is about,
        // two if he is standing right outside.
        let outside = k_pos.sub(hd.exit).len() < 6.0;
        if held < 6.0 || (near && held < 60.0) || (outside && held < 120.0) || hunted {
            t.hiding = Some((h, held, true));
            return None;
        }
        app.me.hidden = None;
        app.me.pos = hd.exit;
        t.hiding = None;
        t.walk = None;
        t.phase = 0;
        line(out, &format!("tour:came out after {:.0} s", held));
        return None;
    }
    let pick_hide = |app: &App, reach: f32| -> Option<u8> {
        let mut best: Option<(f32, u8)> = None;
        for (i, hd) in app.house.hides.iter().enumerate() {
            if level_of(hd.exit.y + 0.2) != level_of(p.y + 0.2) {
                continue;
            }
            let dm = hd.exit.sub(p).len();
            let dk = hd.exit.sub(k_pos).len();
            if dm > reach || dk < dm + 1.5 || app.game.hide_memory.get(i).copied().unwrap_or(0) > 0
            {
                continue;
            }
            let score =
                dm - dk * 0.3 + app.game.hide_memory.get(i).copied().unwrap_or(0) as f32 * 10.0;
            if best.map(|b| score < b.0).unwrap_or(true) {
                best = Some((score, i as u8));
            }
        }
        best.map(|b| b.1)
    };
    if hunted && !app.game.saw_recently(me, 0.9) {
        if let Some(h) = pick_hide(app, 7.0) {
            t.hiding = Some((h, 0.0, false));
            t.walk = None;
            t.flee = None;
            return None;
        }
    }
    // Close and coming this way, not yet hunting: get out of his road.
    let facing_me =
        look_dir(app.game.keeper.yaw + app.game.keeper.head, 0.0).dot(p.sub(k_pos).norm()) > 0.2;
    let noticed = app.game.saw_recently(me, 0.6);
    if !hunted
        && !noticed
        && same_floor
        && (k_pos.sub(p).len() < 4.5
            || (facing_me
                && k_pos.sub(p).len() < 10.0
                && !app.house.blocked(
                    p.add(v3(0.0, 1.2, 0.0)),
                    k_pos.add(v3(0.0, 1.8, 0.0)),
                    &app.game.door_boxes(&app.house),
                )))
    {
        if let Some(h) = pick_hide(app, 6.0) {
            t.hiding = Some((h, 0.0, false));
            t.walk = None;
            return None;
        }
    }
    // Run when he hunts you (walk, quickly, when he has only half seen you):
    // to the far side of the floor, out of his sight, choosing again every
    // couple of seconds. Never into a hiding place while he is watching.
    if hunted || noticed {
        t.flee_t -= dt;
        if t.flee.is_none() || t.flee_t <= 0.0 {
            let lvl = level_of(p.y + 0.2);
            let mut best: Option<(f32, V3)> = None;
            for n in &app.house.nodes {
                let nl = level_of(n.y + 0.2);
                if nl != lvl && (nl as i32 - lvl as i32).abs() != 1 {
                    continue;
                }
                let out_of_sight =
                    app.house
                        .blocked(k_pos.add(v3(0.0, 1.9, 0.0)), n.add(v3(0.0, 1.2, 0.0)), &[]);
                let score = n.sub(k_pos).len() - n.sub(p).len() * 0.6
                    + if nl != lvl { 3.0 } else { 0.0 }
                    + if out_of_sight { 5.0 } else { 0.0 };
                if best.map(|b| score > b.0).unwrap_or(true) {
                    // Never a way out that runs past him.
                    let w = app.walk_to(*n, 0.6);
                    let here = k_pos.sub(p).len();
                    let past_him = w
                        .points
                        .iter()
                        .any(|q| q.sub(k_pos).len() < (here - 0.5).min(2.5));
                    if !past_him {
                        best = Some((score, *n));
                    }
                }
            }
            if let Some((_, goal)) = best {
                t.flee = Some(app.walk_to(goal, 0.6));
                t.flee_t = 2.5;
            } else if t.flee.is_none() {
                // Cornered: every way out goes by him. Back away from him.
                let away = p.add(p.sub(k_pos).norm().scale(2.0));
                app.me.crouch = false;
                app.bot_run = hunted;
                return Some((1.0, yaw_to(p, away)));
            }
        }
        app.me.crouch = false;
        app.bot_run = hunted;
        if let Some(mut w) = t.flee.take() {
            let drive = walker_drive(app, &mut w, dt, out);
            if drive.is_some() {
                t.flee = Some(w);
                return drive;
            }
        }
        // Reached the far side and still hunted: hide if anywhere is near.
        t.flee_t = 0.0;
        if let Some(h) = pick_hide(app, 9.0) {
            t.hiding = Some((h, 0.0, false));
            t.walk = None;
        }
        return None;
    }
    if t.flee.take().is_some() {
        t.walk = None;
        t.phase = 0;
        line(out, "tour:lost him, back to the job");
    }
    // About to go to his floor by the stairs while he is near them: wait at
    // the top (or bottom) and listen, as a person would.
    let ends = [(20usize, 21usize), (15, 41), (36, 37)];
    if ends.iter().all(|(a, b)| {
        app.house.nodes[*a].sub(p).len() > 4.0 && app.house.nodes[*b].sub(p).len() > 4.0
    }) {
        t.stair_wait = 0.0;
    }
    // Near one end of a stair while he is near the other: wait at the end
    // you are at, and if you are already on the steps, go back up (or down)
    // to it rather than walk into him.
    for (a, b) in ends {
        for (mine, his) in [(a, b), (b, a)] {
            let (m, hpos) = (app.house.nodes[mine], app.house.nodes[his]);
            let his_end = hpos.sub(k_pos).len() < 6.5 && m.sub(k_pos).len() > 2.5;
            if m.sub(p).len() < 3.6 && his_end && t.stair_wait < 20.0 {
                t.stair_wait += dt;
                if (p.y - m.y).abs() > 0.4 {
                    return Some((1.0, yaw_to(p, m)));
                }
                // Not in the mouth of the stairs, where he would step
                // straight onto you: a few paces back from it.
                if flat_dist(p, m) < 2.6 {
                    let away = p.add(p.sub(m));
                    return Some((1.0, yaw_to(p, away)));
                }
                let wait_yaw = app.me.yaw;
                app.me.crouch = true;
                return Some((0.0, wait_yaw));
            }
        }
    }
    // Look down: spring shut a bear trap in the way, creep over glass.
    let mut over_glass = false;
    for (i, tr) in app.game.traps.clone().iter().enumerate() {
        if !tr.armed || (tr.pos.y - p.y).abs() > 0.6 {
            continue;
        }
        let d = flat_dist(tr.pos, p);
        if tr.kind == 1 && d < 1.3 {
            app.act(Act::Use(Target::Trap(i as u8)));
            line(
                out,
                &format!(
                    "tour:sprang a trap shut at {:.1},{:.1},{:.1}",
                    tr.pos.x, tr.pos.y, tr.pos.z
                ),
            );
        }
        if tr.kind == 0 && d < 1.4 {
            over_glass = true;
        }
    }
    // Quiet when he is near or on this floor: crouch.
    app.me.crouch =
        (same_floor && k_pos.sub(p).len() < 14.0) || k_pos.sub(p).len() < 7.0 || over_glass;
    // In the basement the torch stays on, and every so often the pale thing
    // gets looked at until it stops.
    let below = level_of(p.y + 0.2) == 0;
    app.me.light = below && app.me.battery > 0.0;
    if below && app.game.has(F_CELLAR) {
        let pale = app.game.pale.pos;
        let d = pale.sub(p).len();
        t.face_t -= dt;
        // It comes out of the dark at you: keep the torch on it until it
        // is still, as the notes say.
        if d < 8.0 && app.game.pale.moving {
            t.face_t = t.face_t.max(0.6);
        } else if d < 10.0 && app.game.pale.moving && t.face_t <= -1.5 {
            t.face_t = 1.2;
        }
        if t.face_t > 0.0 {
            app.me.pitch = -0.15;
            return Some((0.0, yaw_to(p, pale)));
        }
    }
    if t.wait > 0.0 {
        t.wait -= dt;
        return None;
    }
    // He has stepped into the way ahead: choose another way round.
    t.replan -= dt;
    if t.replan <= 0.0 {
        t.replan = 1.5;
        if let Some(w) = t.walk.as_ref() {
            let in_way = w.points[w.i.min(w.points.len())..]
                .iter()
                .take(4)
                .any(|q| q.sub(k_pos).len() < 3.0);
            if in_way && k_pos.sub(p).len() < 12.0 {
                let (goal, reach) = (w.goal, w.reach);
                let fresh = app.walk_to(goal, reach);
                if !fresh
                    .points
                    .iter()
                    .take(4)
                    .any(|q| q.sub(k_pos).len() < 3.0)
                {
                    line(out, "tour:he is in the way, going round");
                    t.walk = Some(fresh);
                }
            }
        }
    }
    if let Some(mut w) = t.walk.take() {
        let drive = walker_drive(app, &mut w, dt, out);
        if drive.is_some() {
            t.walk = Some(w);
            return drive;
        }
    }
    let Some(job) = t.jobs.get(t.at).copied() else {
        t.done = true;
        line(out, "tour:done");
        return None;
    };
    let me = app.me_n();
    let next = |t: &mut Tour| {
        t.at += 1;
        t.phase = 0;
        t.wait = 0.6;
    };
    match job {
        Job::Wait(s) => {
            t.wait = s;
            next(t);
            t.wait = s;
        }
        Job::Read(n) => {
            if t.phase == 0 {
                let s = app.house.notes[n as usize].pos;
                t.walk = Some(app.walk_to(
                    v3(
                        s.x,
                        app.house.floor_at(s.x, s.z, s.y, true).unwrap_or(s.y - 0.5),
                        s.z,
                    ),
                    1.2,
                ));
                t.phase = 1;
            } else if t.phase == 1 {
                app.me.reading = Some(app.game.notes[n as usize]);
                line(
                    out,
                    &format!("tour:reading note {}", app.game.notes[n as usize]),
                );
                t.phase = 2;
                t.wait = 3.0;
            } else {
                app.me.reading = None;
                next(t);
            }
        }
        Job::Take(kind) => {
            let found = app.game.items.iter().position(|it| {
                it.kind == kind
                    && !it.gone
                    && it.holder == 0
                    && !(it.in_safe && !app.game.has(F_SAFE))
            });
            let Some(i) = found else {
                line(
                    out,
                    &format!("tour:no {} to take", ITEM_NAMES[kind as usize]),
                );
                next(t);
                return None;
            };
            let at = app.game.items[i].pos;
            if t.phase == 0 {
                let floor = app
                    .house
                    .floor_at(at.x, at.z, at.y + 0.2, true)
                    .unwrap_or(at.y);
                t.walk = Some(app.walk_to(v3(at.x, floor, at.z), 1.0));
                t.phase = 1;
            } else {
                let (eye, _, _) = app.me.eye(&app.house);
                let d = eye.sub(at).len();
                app.act(Act::Use(Target::Item(i as u8)));
                line(
                    out,
                    &format!(
                        "tour:took {} at {:.1} m, holding {}",
                        ITEM_NAMES[kind as usize],
                        d,
                        app.game.holding(me, kind).is_some() || !app.is_host()
                    ),
                );
                next(t);
            }
        }
        Job::Use(target, stand) => {
            if t.phase == 0 {
                t.walk = Some(app.walk_to(stand, 0.5));
                t.phase = 1;
            } else {
                let before = app.game.flags;
                app.act(Act::Use(target));
                line(
                    out,
                    &format!(
                        "tour:used {:?} flags {} -> {}",
                        target, before, app.game.flags
                    ),
                );
                next(t);
            }
        }
        Job::Hide(h) => {
            let hd = app.house.hides[h as usize];
            if t.phase == 0 {
                t.walk = Some(app.walk_to(hd.exit, 0.5));
                t.phase = 1;
            } else if t.phase == 1 {
                app.me.hidden = Some(h);
                line(
                    out,
                    &format!(
                        "tour:hiding in {} ({})",
                        app.house.rooms[hd.room as usize].name,
                        if hd.kind == 0 {
                            "under a bed"
                        } else {
                            "a wardrobe"
                        }
                    ),
                );
                t.phase = 2;
                t.wait = 4.0;
            } else {
                app.me.hidden = None;
                app.me.pos = hd.exit;
                line(out, "tour:out of hiding");
                next(t);
            }
        }
        Job::Glass => {
            if t.phase == 0 {
                t.walk = Some(app.walk_to(v3(0.9, 6.0, 6.0), 0.5));
                t.phase = 1;
            } else if t.phase == 1 {
                app.me.yaw = FRAC_PI_2;
                app.me.pitch = 0.0;
                app.me.reading = Some(NOTE_GATE);
                let c = app.game.gate_code;
                line(
                    out,
                    &format!(
                        "tour:read the attic glass, gate {}{}{}{}",
                        c[0], c[1], c[2], c[3]
                    ),
                );
                t.phase = 2;
                t.wait = 3.0;
            } else {
                app.me.reading = None;
                next(t);
            }
        }
        Job::Keypad | Job::Safe | Job::Gate => {
            let mode = match job {
                Job::Keypad => PAD_KEYPAD,
                Job::Safe => PAD_SAFE,
                _ => PAD_GATE,
            };
            let keypad = mode == PAD_KEYPAD;
            let what = ["keypad", "safe", "gate"][mode as usize];
            if t.phase == 0 {
                let stand = match mode {
                    PAD_KEYPAD => v3(9.0, 0.0, 11.2),
                    PAD_SAFE => v3(14.9, 3.0, 11.3),
                    _ => v3(25.2, 0.0, 27.6),
                };
                t.walk = Some(app.walk_to(stand, 0.5));
                t.phase = 1;
            } else if t.phase == 1 {
                // Wrong first, then right, through the same pad a person uses.
                let digits: &[u8] = match mode {
                    PAD_KEYPAD => &app.game.keypad_code,
                    PAD_SAFE => &app.game.safe_code,
                    _ => &app.game.gate_code,
                };
                let code: String = digits.iter().map(|d| (b'0' + d) as char).collect();
                let wrong: String = code
                    .chars()
                    .map(|c| if c == '9' { '0' } else { (c as u8 + 1) as char })
                    .collect();
                let v: u16 = wrong.parse().unwrap_or(0);
                app.act(pad_act(mode, v));
                app.me.pad = Some((mode, code.clone()));
                line(
                    out,
                    &format!("tour:{} wrong code {} then {}", what, wrong, code),
                );
                t.phase = 2;
                t.wait = 1.5;
            } else {
                let code = app.me.pad.take().map(|p| p.1).unwrap_or_default();
                let v: u16 = code.parse().unwrap_or(0);
                app.act(pad_act(mode, v));
                let _ = keypad;
                line(
                    out,
                    &format!("tour:{} code entered, flags {}", what, app.game.flags),
                );
                next(t);
            }
        }
        Job::Battery => {
            app.act(Act::Battery);
            app.me.battery = 1.0;
            line(out, "tour:battery fitted");
            next(t);
        }
        Job::Throw => {
            let (eye, yaw, pitch) = app.me.eye(&app.house);
            let dir = look_dir(yaw, pitch);
            app.act(Act::Throw(
                eye.add(dir.scale(0.35)),
                dir.scale(8.0).add(v3(0.0, 1.5, 0.0)),
            ));
            line(out, "tour:bottle thrown");
            next(t);
        }
        Job::Caught => {
            // The Keeper, right behind you, hunting.
            let behind = app.me.pos.sub(look_dir(app.me.yaw, 0.0).scale(2.0));
            let k = &mut app.game.keeper;
            k.pos = v3(behind.x, app.me.pos.y, behind.z);
            k.state = KState::Chase;
            k.target = me;
            line(
                out,
                &format!("tour:the keeper is behind you on day {}", app.game.day),
            );
            next(t);
            t.wait = 3.0;
        }
        Job::Out => {
            if t.phase == 0 {
                t.walk = Some(app.walk_to(v3(8.0, 0.0, 11.2), 0.5));
                t.phase = 1;
            } else if t.phase == 1 {
                app.act(Act::Use(Target::FrontDoor));
                line(out, &format!("tour:front door, flags {}", app.game.flags));
                t.phase = 2;
                t.wait = 2.5;
            } else if t.phase == 2 {
                // Down the path, along the drive, to the lodge by the gate.
                t.walk = Some(app.walk_to(v3(24.0, 0.0, 27.8), 0.6));
                line(out, "tour:out on the grounds, going to the lodge");
                t.phase = 3;
            } else {
                next(t);
            }
        }
        Job::WaitFlag(f) => {
            if app.game.has(f) {
                line(out, &format!("tour:the house has flag {}, going on", f));
                next(t);
            } else {
                t.wait = 0.5;
            }
        }
        Job::Cross => {
            let sl = app.house.fix.slab;
            let partner = partner_pos(app);
            let far = |q: V3| far_of_stone(app, q);
            let me_far = far(p);
            let p_far = partner.map(far).unwrap_or(true);
            let holding = app.game.slab_by == me;
            let up_for_me = app.game.door_open[D_SLAB as usize] > 0.9
                && app.game.slab_by != 0
                && app.game.slab_by != me;
            let p_near = partner
                .map(|q| flat_dist(q, sl) < 4.5 && (q.y - sl.y).abs() < 2.0)
                .unwrap_or(false);
            let partner_n = app
                .game
                .players
                .iter()
                .enumerate()
                .find(|(q, pl)| pl.present && *q as u8 + 1 != me && !pl.escaped)
                .map(|(q, _)| q as u8 + 1)
                .unwrap_or(0);
            // Where to stand: below (in the crypt) or above (on the steps).
            let below = v3(sl.x + 0.1, LEVEL_Y[0], sl.z - 0.75);
            let above = v3(-12.1, -2.45, 6.35);
            let wait_below = v3(sl.x + 1.0, LEVEL_Y[0], sl.z - 1.1);
            let go = |app: &App, t: &mut Tour, at: V3, why: &str| {
                if flat_dist(app.me.pos, at) > 0.6 || (app.me.pos.y - at.y).abs() > 0.8 {
                    t.walk = Some(app.walk_to(at, 0.4));
                    line(out, &format!("tour:{}", why));
                }
            };
            if me_far && p_far {
                if holding {
                    app.act(Act::Use(Target::Slab));
                }
                line(out, "tour:both through the stone door");
                next(t);
                t.wait = 1.2;
            } else if holding {
                // Hold until the partner is through (or has gone: caught).
                if p_far || !p_near && t.hold_t > 4.0 {
                    app.act(Act::Use(Target::Slab));
                    line(
                        out,
                        &format!("tour:let the stone fall, partner through {}", p_far),
                    );
                    t.wait = 1.2;
                } else {
                    t.hold_t += dt;
                    if p_near {
                        t.hold_t = 0.0;
                    }
                }
            } else if me_far {
                // Hold it for the one below, once they are near.
                go(app, t, above, "to the steps above the stone");
                if t.walk.is_none() && p_near && app.game.slab_by == 0 {
                    app.act(Act::Use(Target::Slab));
                    t.hold_t = 0.0;
                    line(out, "tour:holding the stone aside");
                } else {
                    t.wait = 0.3;
                }
            } else if up_for_me {
                line(out, "tour:the stone is up, going through");
                t.walk = Some(app.walk_to(above.add(v3(0.0, 0.0, 0.9)), 0.45));
            } else if p_far || partner_n < me {
                // Wait below for the partner to hold it.
                go(app, t, wait_below, "waiting by the stone");
                t.wait = 0.3;
            } else {
                // Neither through and I am first: hold it from below.
                go(app, t, below, "to the stone, to hold it");
                if t.walk.is_none() && p_near && app.game.slab_by == 0 {
                    app.act(Act::Use(Target::Slab));
                    t.hold_t = 0.0;
                    line(out, "tour:holding the stone aside");
                } else {
                    t.wait = 0.3;
                }
            }
        }
        Job::Lever(i) => {
            let l = app.house.fix.levers[i as usize];
            // Lever A on the wall's inside face, lever B on its post just
            // east of the well: stand west of the one, south of the other.
            let stand = |k: usize| {
                let l = app.house.fix.levers[k];
                if k == 0 {
                    v3(l.x - 0.7, 0.0, l.z)
                } else {
                    v3(l.x + 0.05, 0.0, l.z + 1.1)
                }
            };
            let other = stand(1 - i as usize);
            if t.phase == 0 {
                t.walk = Some(app.walk_to(stand(i as usize), 0.4));
                t.phase = 1;
            } else if t.phase == 1 {
                if app.game.has(F_LEVERS) {
                    next(t);
                    return None;
                }
                app.me.yaw = yaw_to(p, l);
                if let Some(q) = partner_pos(app) {
                    if !far_of_stone(app, q) && far_of_stone(app, p) {
                        // Caught and woken inside: go back and hold the
                        // stone for them.
                        line(out, "tour:the partner is back inside, going to the stone");
                        t.jobs.insert(t.at, Job::Cross);
                        t.phase = 0;
                        return None;
                    }
                }
                let ready = partner_pos(app)
                    .map(|q| flat_dist(q, other) < 1.6)
                    .unwrap_or(false)
                    || app.game.levers[1 - i as usize] > 0.0;
                if ready {
                    app.act(Act::Use(Target::Lever(i)));
                    line(out, &format!("tour:pulled lever {}", i));
                    t.phase = 2;
                    t.wait = 3.6;
                } else {
                    t.wait = 0.2;
                }
            } else if app.game.has(F_LEVERS) {
                line(out, "tour:the cart gate is open");
                next(t);
            } else {
                // Too far apart in time: try again.
                t.phase = 1;
            }
        }
        Job::Cart => {
            if t.phase == 0 {
                t.walk = Some(app.walk_to(v3(37.6, 0.0, 18.0), 0.5));
                t.phase = 1;
            } else {
                line(
                    out,
                    &format!("tour:out of the cart gate, flags {}", app.game.flags),
                );
                next(t);
            }
        }
        Job::Leave => {
            if t.phase == 0 {
                t.walk = Some(app.walk_to(v3(19.0, 0.0, 33.0), 0.5));
                t.phase = 1;
            } else {
                line(
                    out,
                    &format!("tour:through the gate, flags {}", app.game.flags),
                );
                next(t);
            }
        }
    }
    None
}

krate::export!(Component);

#[allow(dead_code)]
const _UNUSED: f32 = FRAC_PI_2;
