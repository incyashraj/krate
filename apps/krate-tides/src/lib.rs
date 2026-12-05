//! Tides -- one live match for everyone who opens the link (IC-1006).
//!
//! Four colours share one square map. Your dot walks to wherever your thumb
//! is; the ground under a dot takes its colour, and where two crowds meet on
//! the same ground the thicker crowd wins it. Rounds last 90 seconds, the
//! colour holding the most ground takes the round, the map wipes, and the
//! next round starts. Alone you paint a stripe; with a hundred teammates you
//! are a tide that pushes the other colours back.
//!
//! The match runs on the hub (cloud/worker/src/crowd.js), not here: this app
//! sends only where the thumb points, at most four times a second and only
//! when it moved, and draws the whole picture the hub sends ten times a
//! second. Your own dot is predicted here so it answers the thumb at once;
//! everyone else's glides toward where the hub last saw them.
//!
//! Started with `watch`, it joins as a big screen that only watches: no dot,
//! the crowd count large, for a TV or a projector at the front of a room.
//! `room=<code>` picks another match than the one everyone shares.

#![no_std]
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use krate::bindings::krate::io::{args, stdio};
use krate::bindings::krate::time::clock;
use krate::gfx::{canvas2d, types as gfx};
use krate::net::ws::{self, WsEvent, WsMessage};
use krate::ui::{events, pointer, tree, types, window};

const ROOT_ID: u64 = 1;
const CANVAS_ID: u64 = 2;

/// Where the match lives. A proof build points it at a hub on this machine
/// (`TIDES_SERVER=ws://127.0.0.1:8787 cargo component build --release`).
const SERVER: &str = match option_env!("TIDES_SERVER") {
    Some(s) => s,
    None => "wss://hub.krate.tech",
};
const DEFAULT_ROOM: &str = "tides";

// The hub's layout (crowd.js). Kept in step by hand; the frame check in
// `Frame::parse` refuses a frame whose size does not add up.
const GRID: usize = 40;
const POS_SCALE: f32 = 6.0;
const HEADER: usize = 26;
const SPEED: f32 = 7.0;
const SEND_GAP_MS: u64 = 250;
/// A ping every ten seconds is enough to show the round trip on screen,
/// and keeps pings to about 3% of what a player sends.
const PING_GAP_MS: u64 = 10_000;
/// How long a resting match waits before looking again.
const REST_GAP_MS: u64 = 600_000;

/// First wait before joining again after the match is lost (doubles up to
/// 30 s). A proof build shortens it with `TIDES_RETRY_MS` to walk the
/// reconnect path many times in a minute.
const RETRY_MS: u64 = match option_env!("TIDES_RETRY_MS") {
    Some(_) => 50,
    None => 1000,
};

const NAMES: [&str; 4] = ["CORAL", "LIME", "SKY", "GOLD"];

fn rgb(r: u8, g: u8, b: u8) -> gfx::Color {
    gfx::Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> gfx::Color {
    gfx::Color { a, ..rgb(r, g, b) }
}

/// The bright colour of each team: dots, bars, the winner's banner.
fn bright(team: usize) -> gfx::Color {
    match team {
        0 => rgb(255, 107, 94),
        1 => rgb(140, 230, 80),
        2 => rgb(72, 170, 255),
        _ => rgb(255, 204, 64),
    }
}

/// The ground a team holds: the same hue, deep enough that dots stand out.
fn ground(team: usize) -> gfx::Color {
    match team {
        0 => rgb(196, 62, 66),
        1 => rgb(70, 160, 52),
        2 => rgb(34, 104, 196),
        _ => rgb(204, 146, 26),
    }
}

const INK: (u8, u8, u8) = (240, 242, 248);
const MUTED: (u8, u8, u8) = (150, 156, 176);
const BACK: (u8, u8, u8) = (14, 16, 26);
const FIELD: (u8, u8, u8) = (30, 34, 50);

fn ink() -> gfx::Color {
    rgb(INK.0, INK.1, INK.2)
}
fn muted() -> gfx::Color {
    rgb(MUTED.0, MUTED.1, MUTED.2)
}

fn now_ms() -> u64 {
    clock::monotonic_nanos() / 1_000_000
}

fn say(line: &str) {
    let out = stdio::stdout();
    let _ = out.write(line.as_bytes());
    let _ = out.write(b"\n");
}

/// One picture from the hub.
struct Frame {
    phase: u8,
    tenths_left: u16,
    round: u16,
    cells: [u16; 4],
    sizes: [u16; 4],
    winner: u8,
    board: [u8; GRID * GRID],
    /// (id, team, x, y) in cells.
    dots: Vec<(u16, usize, f32, f32)>,
}

impl Frame {
    fn parse(b: &[u8]) -> Option<Frame> {
        if b.len() < HEADER + GRID * GRID / 2 || b.first() != Some(&0x53) {
            return None;
        }
        let u16_at = |i: usize| -> u16 { u16::from_le_bytes([b[i], b[i + 1]]) };
        let n = u16_at(6) as usize;
        if b.len() != HEADER + GRID * GRID / 2 + n * 4 {
            return None;
        }
        let mut cells = [0_u16; 4];
        let mut sizes = [0_u16; 4];
        for t in 0..4 {
            cells[t] = u16_at(8 + t * 2);
            sizes[t] = u16_at(16 + t * 2);
        }
        let mut board = [0_u8; GRID * GRID];
        for i in 0..GRID * GRID / 2 {
            let byte = b[HEADER + i];
            board[i * 2] = byte & 0x0f;
            board[i * 2 + 1] = byte >> 4;
        }
        let mut dots = Vec::with_capacity(n);
        let mut o = HEADER + GRID * GRID / 2;
        for _ in 0..n {
            let x = b[o] as f32 / POS_SCALE;
            let y = b[o + 1] as f32 / POS_SCALE;
            let id = b[o + 2] as u16 | (((b[o + 3] & 0x3f) as u16) << 8);
            let team = (b[o + 3] >> 6) as usize;
            dots.push((id, team, x, y));
            o += 4;
        }
        Some(Frame {
            phase: b[1],
            tenths_left: u16_at(2),
            round: u16_at(4),
            cells,
            sizes,
            winner: b[24],
            board,
            dots,
        })
    }
}

/// Where things go on a canvas of this size. Recomputed every frame, so a
/// phone held upright, a laptop and a TV each get the layout that fits.
struct Layout {
    w: f32,
    h: f32,
    head: f32,
    bx: f32,
    by: f32,
    side: f32,
}

impl Layout {
    fn new(w: f32, h: f32, watch: bool) -> Layout {
        let head = if watch {
            (h * 0.16).clamp(110.0, 170.0)
        } else {
            104.0
        };
        let foot = 40.0;
        let side = (w - 24.0).min(h - head - foot).max(80.0);
        Layout {
            w,
            h,
            head,
            bx: (w - side) / 2.0,
            // The map sits right under the score bar; on a tall phone the
            // spare height goes below it, where the thumb rests, not
            // between the bar and the map.
            by: head + 6.0,
            side,
        }
    }
    fn cell(&self) -> f32 {
        self.side / GRID as f32
    }
    fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        (self.bx + x * self.cell(), self.by + y * self.cell())
    }
    fn to_board(&self, sx: f32, sy: f32) -> (f32, f32) {
        let c = self.cell();
        (
            ((sx - self.bx) / c).clamp(0.0, GRID as f32 - 0.01),
            ((sy - self.by) / c).clamp(0.0, GRID as f32 - 0.01),
        )
    }
}

enum Link {
    Connecting,
    Live,
    /// Waiting to try again, until this time.
    Retry(u64),
    /// The hub rests this match until midnight UTC; look again at this time.
    Resting(u64),
}

struct Game {
    watch: bool,
    room: String,
    /// The room actually joined: `room`, or `room2`.. when the first is full.
    shard: u32,
    handle: Option<u64>,
    /// Connections that ended, polled until the host forgets them. The WIT
    /// says a terminal event retires the handle, but Players up to v0.5.5
    /// keep it until one more poll (K-1396) and refuse a seventeenth
    /// connection, so without this a phone that dropped sixteen times
    /// could never rejoin.
    retiring: Vec<u64>,
    link: Link,
    tries: u32,
    id: Option<u16>,
    team: Option<usize>,
    frame: Option<Frame>,
    /// Where each dot is drawn, gliding toward where the hub last put it.
    shown: BTreeMap<u16, (f32, f32)>,
    /// My own dot, predicted: (x, y) and where it is going.
    me: (f32, f32),
    aim: (f32, f32),
    last_sent: (u8, u8),
    last_send_at: u64,
    last_ping_at: u64,
    rtt: Option<u64>,
    last_round: u16,
    frames_seen: u64,
    said_at: u64,
}

impl Game {
    fn url(&self) -> String {
        let room = if self.shard == 0 {
            self.room.clone()
        } else {
            format!("{}{}", self.room, self.shard + 1)
        };
        if self.watch {
            format!("{}/crowd/{}?watch=1", SERVER, room)
        } else {
            format!("{}/crowd/{}", SERVER, room)
        }
    }

    fn connect(&mut self) {
        self.id = None;
        match ws::open(&self.url()) {
            Ok(h) => {
                self.handle = Some(h);
                self.link = Link::Connecting;
            }
            Err(why) => {
                say(&format!("tides:open-failed {:?}", why));
                self.retry_later();
            }
        }
    }

    fn retry_later(&mut self) {
        self.handle = None;
        self.tries += 1;
        // 1 s, 2 s, 4 s ... capped at 30 s, so a hub that is down is not
        // hammered by every phone that has the game open.
        let wait = (RETRY_MS << self.tries.min(5)).min(30_000);
        say(&format!(
            "tides:retry in {} ms (attempt {})",
            wait, self.tries
        ));
        self.link = Link::Retry(now_ms() + wait);
    }

    fn retire(&mut self) {
        self.retiring
            .retain(|&old| !matches!(ws::poll(old), WsEvent::UnknownHandle));
    }

    fn pump(&mut self) {
        self.retire();
        let Some(h) = self.handle else { return };
        // Drain everything that arrived; only the newest frame matters.
        for _ in 0..64 {
            match ws::poll(h) {
                WsEvent::Pending => break,
                WsEvent::Opened => {
                    self.link = Link::Live;
                    self.tries = 0;
                }
                WsEvent::Message(WsMessage::Binary(b)) => self.on_binary(&b),
                WsEvent::Message(WsMessage::Text(t)) => {
                    self.on_text(&t);
                    // A refusal already chose what happens next.
                    if self.handle.is_none() {
                        ws::close(h);
                        self.retiring.push(h);
                        break;
                    }
                }
                WsEvent::Closed | WsEvent::Failed(_) | WsEvent::UnknownHandle => {
                    self.retiring.push(h);
                    self.retry_later();
                    break;
                }
            }
        }
    }

    fn on_text(&mut self, t: &str) {
        if t.contains("\"t\":\"hi\"") {
            self.id = field(t, "\"id\":")
                .and_then(|v| u16::try_from(v).ok())
                .filter(|v| *v > 0);
            self.team = field(t, "\"team\":")
                .and_then(|v| usize::try_from(v).ok())
                .filter(|v| *v < 4);
            if let Some(team) = self.team {
                say(&format!(
                    "tides:joined team={} room={}",
                    NAMES[team],
                    self.url()
                ));
            } else {
                say(&format!("tides:watching room={}", self.url()));
            }
        } else if t.contains("\"t\":\"full\"") {
            // This room is full: the next one along takes the overflow.
            self.shard = (self.shard + 1) % 8;
            self.tries = 0;
            self.handle = None;
            self.link = Link::Retry(now_ms() + 300);
        } else if t.contains("\"t\":\"rest\"") {
            // Resting until midnight UTC: look again in ten minutes rather
            // than knocking every few seconds.
            self.handle = None;
            self.tries = 0;
            self.link = Link::Resting(now_ms() + REST_GAP_MS);
        }
    }

    fn on_binary(&mut self, b: &[u8]) {
        if b.first() == Some(&0x51) && b.len() >= 5 {
            let sent = u32::from_le_bytes([b[1], b[2], b[3], b[4]]) as u64;
            let now = now_ms() & 0xffff_ffff;
            self.rtt = Some(now.wrapping_sub(sent) & 0xffff_ffff);
            return;
        }
        let Some(frame) = Frame::parse(b) else { return };
        self.frames_seen += 1;
        let new_round = frame.round != self.last_round;
        self.last_round = frame.round;
        // Keep each dot's drawn place; new dots appear where they are.
        let mut shown = BTreeMap::new();
        for &(id, _, x, y) in &frame.dots {
            let at = match self.shown.get(&id) {
                Some(&p) if !new_round => p,
                _ => (x, y),
            };
            shown.insert(id, at);
            if Some(id) == self.id {
                let (mx, my) = self.me;
                let off = ((mx - x) * (mx - x) + (my - y) * (my - y)).sqrt_approx();
                // The hub is the truth. A new round moves everyone home; a
                // big gap means the prediction went wrong. Small gaps are
                // just the hub being a tick behind the thumb.
                if new_round || off > 2.5 || frame.phase != 0 {
                    self.me = (x, y);
                    if new_round || frame.phase != 0 {
                        self.aim = (x, y);
                    }
                }
            }
        }
        self.shown = shown;
        self.frame = Some(frame);
    }

    fn send_aim(&mut self, now: u64) {
        let (Some(h), Link::Live, Some(_)) = (self.handle, &self.link, self.id) else {
            return;
        };
        let ux = (self.aim.0 * POS_SCALE) as u8;
        let uy = (self.aim.1 * POS_SCALE) as u8;
        let moved = (ux as i32 - self.last_sent.0 as i32).abs()
            + (uy as i32 - self.last_sent.1 as i32).abs();
        if moved < 2 || now - self.last_send_at < SEND_GAP_MS {
            return;
        }
        if ws::send_binary(h, &[0x54, ux, uy]).is_ok() {
            self.last_sent = (ux, uy);
            self.last_send_at = now;
        }
    }

    fn ping(&mut self, now: u64) {
        let (Some(h), Link::Live) = (self.handle, &self.link) else {
            return;
        };
        if now - self.last_ping_at < PING_GAP_MS {
            return;
        }
        self.last_ping_at = now;
        let stamp = ((now & 0xffff_ffff) as u32).to_le_bytes();
        let _ = ws::send_binary(h, &[0x50, stamp[0], stamp[1], stamp[2], stamp[3]]);
    }

    fn players(&self) -> u32 {
        self.frame
            .as_ref()
            .map(|f| f.sizes.iter().map(|&s| s as u32).sum())
            .unwrap_or(0)
    }
}

/// `"key":123` in a small JSON line, without a JSON parser.
fn field(t: &str, key: &str) -> Option<i64> {
    let at = t.find(key)? + key.len();
    let rest = &t[at..];
    let end = rest
        .find(|c: char| c != '-' && !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

trait SqrtApprox {
    fn sqrt_approx(self) -> f32;
}
impl SqrtApprox for f32 {
    /// Newton's square root: no libm in a no_std guest, and three steps are
    /// plenty for distances on a 40-cell map.
    fn sqrt_approx(self) -> f32 {
        if self <= 0.0 {
            return 0.0;
        }
        let mut g = if self > 1.0 { self / 2.0 } else { 1.0 };
        for _ in 0..6 {
            g = 0.5 * (g + self / g);
        }
        g
    }
}

fn text(c: u64, s: &str, x: f32, y: f32, size: f32, ink: gfx::Color, weight: u16) {
    let _ = canvas2d::draw_text_styled(
        c,
        s,
        gfx::Point { x, y },
        size,
        ink,
        gfx::TextStyle {
            weight,
            italic: false,
            letter_spacing: if size > 30.0 { -0.5 } else { 0.0 },
            family: gfx::FontFamily::Sans,
        },
    );
}

fn width(c: u64, s: &str, size: f32, weight: u16) -> f32 {
    canvas2d::measure_text_styled(
        c,
        s,
        size,
        gfx::TextStyle {
            weight,
            italic: false,
            letter_spacing: if size > 30.0 { -0.5 } else { 0.0 },
            family: gfx::FontFamily::Sans,
        },
    )
    .map(|m| m.width)
    .unwrap_or(s.len() as f32 * size * 0.55)
}

fn rect(c: u64, x: f32, y: f32, w: f32, h: f32, fill: gfx::Color) {
    let _ = canvas2d::fill_rect(
        c,
        gfx::Rect {
            x,
            y,
            width: w,
            height: h,
        },
        fill,
    );
}

fn round_rect(c: u64, x: f32, y: f32, w: f32, h: f32, r: f32, fill: gfx::Color) {
    let _ = canvas2d::fill_round_rect(
        c,
        gfx::Rect {
            x,
            y,
            width: w,
            height: h,
        },
        gfx::CornerRadii {
            top_left: r,
            top_right: r,
            bottom_right: r,
            bottom_left: r,
        },
        fill,
    );
}

fn draw(c: u64, g: &Game, l: &Layout, now: u64) {
    let _ = canvas2d::clear(c, rgb(BACK.0, BACK.1, BACK.2));
    draw_board(c, g, l);
    draw_dots(c, g, l, now);
    draw_head(c, g, l);
    draw_foot(c, g, l);
    if let Some(f) = &g.frame {
        if f.phase == 1 {
            draw_banner(c, f, l);
        }
    }
    let _ = canvas2d::present(c);
}

fn draw_board(c: u64, g: &Game, l: &Layout) {
    round_rect(
        c,
        l.bx - 4.0,
        l.by - 4.0,
        l.side + 8.0,
        l.side + 8.0,
        10.0,
        rgb(FIELD.0, FIELD.1, FIELD.2),
    );
    let Some(f) = &g.frame else { return };
    let cell = l.cell();
    // One rectangle per run of same-coloured ground in a row: a few hundred
    // fills instead of 1,600, which keeps a phone's tab smooth.
    for y in 0..GRID {
        let mut x = 0;
        while x < GRID {
            let team = f.board[y * GRID + x];
            let mut end = x + 1;
            while end < GRID && f.board[y * GRID + end] == team {
                end += 1;
            }
            if team != 0 {
                let (sx, sy) = l.to_screen(x as f32, y as f32);
                rect(
                    c,
                    sx,
                    sy,
                    (end - x) as f32 * cell + 0.5,
                    cell + 0.5,
                    ground(team as usize - 1),
                );
            }
            x = end;
        }
    }
}

fn draw_dots(c: u64, g: &Game, l: &Layout, now: u64) {
    let Some(f) = &g.frame else { return };
    let r = (l.cell() * 0.46).max(2.5);
    for &(id, team, _, _) in &f.dots {
        if Some(id) == g.id {
            continue;
        }
        let Some(&(x, y)) = g.shown.get(&id) else {
            continue;
        };
        let (sx, sy) = l.to_screen(x, y);
        let _ = canvas2d::fill_circle(
            c,
            gfx::Point { x: sx, y: sy },
            r + 1.2,
            rgba(10, 12, 20, 0.85),
        );
        let _ = canvas2d::fill_circle(c, gfx::Point { x: sx, y: sy }, r, bright(team));
    }
    // Mine last, on top, larger, ringed in white and pulsing, so a person
    // finds themself in a crowd of hundreds in a glance.
    if let (Some(team), Some(_)) = (g.team, g.id) {
        let (sx, sy) = l.to_screen(g.me.0, g.me.1);
        let (ax, ay) = l.to_screen(g.aim.0, g.aim.1);
        let gap = ((ax - sx) * (ax - sx) + (ay - sy) * (ay - sy)).sqrt_approx();
        if gap > r * 2.0 {
            let _ = canvas2d::stroke_circle(
                c,
                gfx::Point { x: ax, y: ay },
                r * 1.2,
                2.0,
                rgba(INK.0, INK.1, INK.2, 0.5),
            );
        }
        let pulse = ((now % 1200) as f32 / 1200.0) * 2.0;
        let wave = if pulse > 1.0 { 2.0 - pulse } else { pulse };
        let big = r * 1.9;
        let _ = canvas2d::fill_circle(
            c,
            gfx::Point { x: sx, y: sy },
            big + 5.0 + wave * 4.0,
            rgba(INK.0, INK.1, INK.2, 0.18),
        );
        let _ = canvas2d::fill_circle(c, gfx::Point { x: sx, y: sy }, big + 2.5, ink());
        let _ = canvas2d::fill_circle(c, gfx::Point { x: sx, y: sy }, big, bright(team));
    }
}

fn clock_text(tenths: u16) -> String {
    let secs = (tenths as u32 + 9) / 10;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn draw_head(c: u64, g: &Game, l: &Layout) {
    let pad = 14.0_f32.max(l.bx.min(40.0));
    let right = l.w - pad;
    let big = if g.watch {
        (l.head * 0.36).min(56.0)
    } else {
        30.0
    };
    let base = if g.watch { l.head * 0.45 } else { 40.0 };

    // Left: who you are, or how to join.
    match (g.team, g.watch) {
        (Some(team), false) => {
            let label = "YOU ARE";
            text(c, label, pad, base - 18.0, 12.0, muted(), 600);
            text(c, NAMES[team], pad, base + 8.0, big, bright(team), 800);
        }
        _ if g.watch => {
            let n = g.players();
            let line = format!("{} playing", n);
            text(c, &line, pad, base + big * 0.35, big, ink(), 800);
        }
        _ => text(c, "TIDES", pad, base + 8.0, big, ink(), 800),
    }

    // Right: the clock, and the crowd.
    if let Some(f) = &g.frame {
        let t = if f.phase == 0 {
            clock_text(f.tenths_left)
        } else {
            String::from("0:00")
        };
        let tw = width(c, &t, big, 700);
        text(
            c,
            &t,
            right - tw,
            base + if g.watch { big * 0.35 } else { 8.0 },
            big,
            ink(),
            700,
        );
        if !g.watch {
            let n = format!("{} playing", g.players());
            let nw = width(c, &n, 12.0, 600);
            text(c, &n, right - nw, base - 18.0, 12.0, muted(), 600);
        }
    }

    // The score bar: each colour's share of the whole map, live.
    let bar_y = l.head - if g.watch { 34.0 } else { 38.0 };
    let bar_h = if g.watch { 22.0 } else { 18.0 };
    let bar_w = right - pad;
    round_rect(
        c,
        pad,
        bar_y,
        bar_w,
        bar_h,
        bar_h / 2.0,
        rgb(FIELD.0, FIELD.1, FIELD.2),
    );
    if let Some(f) = &g.frame {
        let total = (GRID * GRID) as f32;
        let mut x = pad;
        for t in 0..4 {
            let share = f.cells[t] as f32 / total;
            let w = share * bar_w;
            if w >= 1.0 {
                rect(c, x, bar_y, w, bar_h, bright(t));
                if w > 34.0 {
                    let pct = format!("{}%", (share * 100.0 + 0.5) as u32);
                    text(
                        c,
                        &pct,
                        x + 6.0,
                        bar_y + bar_h * 0.74,
                        bar_h * 0.62,
                        rgb(12, 14, 22),
                        800,
                    );
                }
            }
            x += w;
        }
    }
}

fn draw_foot(c: u64, g: &Game, l: &Layout) {
    let y = (l.by + l.side + 28.0).min(l.h - 12.0);
    let line: String = match &g.link {
        Link::Connecting => String::from("Joining the match..."),
        Link::Retry(_) => String::from("Lost the match. Joining again..."),
        Link::Resting(_) => String::from("The match is resting until 00:00 UTC. Come back then."),
        Link::Live => {
            let rtt = g.rtt.map(|r| format!("  ·  {} ms", r)).unwrap_or_default();
            if g.watch {
                format!("Everyone who opens the link joins this map{}", rtt)
            } else {
                format!("Drag to move. Paint the map with your team.{}", rtt)
            }
        }
    };
    let size = if g.watch { 16.0 } else { 13.0 };
    let w = width(c, &line, size, 500);
    text(c, &line, (l.w - w) / 2.0, y, size, muted(), 500);
}

fn draw_banner(c: u64, f: &Frame, l: &Layout) {
    let h = (l.side * 0.26).clamp(90.0, 180.0);
    let y = l.by + (l.side - h) / 2.0;
    round_rect(
        c,
        l.bx + 10.0,
        y,
        l.side - 20.0,
        h,
        16.0,
        rgba(10, 12, 20, 0.88),
    );
    let (line, color) = if (f.winner as usize) < 4 {
        let t = f.winner as usize;
        let pct = (f.cells[t] as u32 * 100 + (GRID * GRID) as u32 / 2) / (GRID * GRID) as u32;
        (format!("{} TAKES IT  {}%", NAMES[t], pct), bright(t))
    } else {
        (String::from("A DRAW"), ink())
    };
    let size = (l.side * 0.075).clamp(20.0, 52.0);
    let w = width(c, &line, size, 800);
    text(
        c,
        &line,
        l.bx + (l.side - w) / 2.0,
        y + h * 0.5,
        size,
        color,
        800,
    );
    let next = format!("Next round in {}", (f.tenths_left as u32 + 9) / 10);
    let nw = width(c, &next, size * 0.42, 500);
    text(
        c,
        &next,
        l.bx + (l.side - nw) / 2.0,
        y + h * 0.78,
        size * 0.42,
        muted(),
        500,
    );
}

fn node(id: u64, parent: Option<u64>, kind: types::WidgetKind) -> types::WidgetNode {
    types::WidgetNode {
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
    }
}

struct Component;

impl krate::Guest for Component {
    fn run() -> i32 {
        let raw = args::raw();
        let watch = raw.split_whitespace().any(|w| w == "watch");
        let room = raw
            .split_whitespace()
            .find_map(|w| w.strip_prefix("room="))
            .filter(|r| {
                r.len() >= 4
                    && r.len() <= 30
                    && r.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
            .unwrap_or(DEFAULT_ROOM);

        let title = if watch { "Tides - big screen" } else { "Tides" };
        let size = if watch {
            types::WindowSize {
                width: 1280,
                height: 800,
            }
        } else {
            types::WindowSize {
                width: 560,
                height: 800,
            }
        };
        let Ok(win) = window::create(title, size) else {
            return 1;
        };
        if tree::set_root(win, &node(ROOT_ID, None, types::WidgetKind::Stack)).is_err() {
            return 1;
        }
        let _ = tree::upsert_node(
            win,
            &node(CANVAS_ID, Some(ROOT_ID), types::WidgetKind::Canvas),
        );
        let Ok(canvas) = canvas2d::bind(win, CANVAS_ID) else {
            return 1;
        };

        let mut g = Game {
            watch,
            room: String::from(room),
            shard: 0,
            handle: None,
            retiring: Vec::new(),
            link: Link::Connecting,
            tries: 0,
            id: None,
            team: None,
            frame: None,
            shown: BTreeMap::new(),
            me: (0.0, 0.0),
            aim: (0.0, 0.0),
            last_sent: (0, 0),
            last_send_at: 0,
            last_ping_at: 0,
            rtt: None,
            last_round: 0,
            frames_seen: 0,
            said_at: 0,
        };
        g.connect();

        let mut last = now_ms();
        loop {
            let now = now_ms();
            let dt = ((now.saturating_sub(last)) as f32 / 1000.0).min(0.1);
            last = now;

            if let Link::Retry(at) | Link::Resting(at) = g.link {
                if now >= at {
                    g.connect();
                }
            }
            g.pump();

            let size = canvas2d::canvas_size(canvas).unwrap_or(gfx::Size {
                width: 560.0,
                height: 800.0,
            });
            let layout = Layout::new(size.width, size.height, watch);

            // The thumb: held anywhere, the dot walks toward it on the map.
            if !watch && g.id.is_some() {
                if pointer::button_held(types::PointerButton::Primary) {
                    if let Some((px, py)) = pointer::position(win) {
                        if py > layout.head - 10.0 {
                            g.aim = layout.to_board(px, py);
                        }
                    }
                }
                let playing = g.frame.as_ref().map(|f| f.phase == 0).unwrap_or(false);
                if playing {
                    let (dx, dy) = (g.aim.0 - g.me.0, g.aim.1 - g.me.1);
                    let d = (dx * dx + dy * dy).sqrt_approx();
                    let reach = SPEED * dt;
                    if d > reach {
                        g.me.0 += dx / d * reach;
                        g.me.1 += dy / d * reach;
                    } else {
                        g.me = g.aim;
                    }
                    g.send_aim(now);
                }
            }
            g.ping(now);

            // Others glide toward the hub's latest word on them.
            if let Some(f) = &g.frame {
                let k = (dt * 12.0).min(1.0);
                for &(id, _, x, y) in &f.dots {
                    if let Some(p) = g.shown.get_mut(&id) {
                        p.0 += (x - p.0) * k;
                        p.1 += (y - p.1) * k;
                    }
                }
            }

            draw(canvas, &g, &layout, now);

            // A line every five seconds for the automated checks.
            if now - g.said_at >= 5_000 && g.frames_seen > 0 {
                g.said_at = now;
                let rtt = g
                    .rtt
                    .map(|r| format!("{}", r))
                    .unwrap_or_else(|| String::from("-"));
                say(&format!(
                    "tides:players={} rtt_ms={} frames={}",
                    g.players(),
                    rtt,
                    g.frames_seen
                ));
            }

            let _ = window::request_redraw(win);
            match events::wait(Some(16)) {
                Some(types::Event::CloseRequested(_)) => break,
                Some(_) | None => {}
            }
        }
        if let Some(h) = g.handle {
            ws::close(h);
        }
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
