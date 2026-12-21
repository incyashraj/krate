// Words and buttons on top of the picture, in screen pixels: a 5x7 pixel
// font, filled boxes, and round touch controls, all one quad each.
use crate::font;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use krate::prelude::*;

pub type Rgba = [f32; 4];

pub const INK: Rgba = [0.86, 0.82, 0.74, 1.0];
pub const DIM: Rgba = [0.6, 0.57, 0.52, 0.9];
pub const RED: Rgba = [0.75, 0.08, 0.06, 1.0];
pub const PALE: Rgba = [0.95, 0.93, 0.88, 1.0];
pub const SHADOW: Rgba = [0.0, 0.0, 0.0, 0.6];

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn hit(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

pub struct Ui {
    pub v: Vec<f32>,
    pub screen: (f32, f32),
    pub px: f32,
    /// Buttons drawn this frame: (id, where).
    pub buttons: Vec<(u32, Rect)>,
    /// The pointer, in screen pixels, for hover.
    pub hover: Option<(f32, f32)>,
    /// The keyboard's choice among the buttons.
    pub focus: Option<u32>,
    /// Drawing inside a part of the window (what the notch and the home
    /// bar leave): `screen` is that part's size, `origin` its corner, and
    /// `full` the whole window.
    pub origin: (f32, f32),
    pub full: (f32, f32),
    /// Every run of words drawn this frame and the box it fills, in window
    /// pixels: a probe checks that nothing overlaps.
    pub texts: Vec<(String, Rect)>,
    /// Where centred words and menus go, and how wide they may be: the
    /// whole screen, or one column of two.
    pub col: Option<(f32, f32)>,
    /// Window pixels to a point: words are never drawn with letters
    /// shorter than seven points; a line that would be wraps instead.
    pub density: f32,
}

/// A screen laid out from its real size: one column, or two side by side
/// when the screen is wide and too short for one. Heights are in units of
/// `px`, the size chosen to fit.
#[derive(Clone, Copy, Debug)]
pub struct Cols {
    pub px: f32,
    pub two: bool,
    /// Each half's centre line and top.
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    /// How wide each half may draw.
    pub w: f32,
}

impl Ui {
    /// Draw within the part of the window `safe` (top, right, bottom,
    /// left) leaves, until `whole`.
    pub fn inset(&mut self, safe: [f32; 4]) {
        self.origin = (safe[3], safe[0]);
        self.screen = (
            (self.full.0 - safe[1] - safe[3]).max(1.0),
            (self.full.1 - safe[0] - safe[2]).max(1.0),
        );
    }

    /// How wide centred words may be where they are drawn now.
    pub fn fit_w(&self) -> f32 {
        self.col.map(|c| c.1).unwrap_or(self.screen.0 * 0.94)
    }

    /// Choose the layout for a screen whose top half is `left` units tall
    /// and whose bottom half (or right column) is `right`, `gap` between
    /// them when stacked. Sets `px` to the size that fits; nothing is let
    /// past the edges.
    pub fn columns(&mut self, left: f32, right: f32, gap: f32) -> Cols {
        let (w, h) = self.screen;
        let full = self.px;
        let margin = (full * 3.0).min(h * 0.04);
        let room = (h - margin * 2.0).max(10.0);
        let one = left + gap + right;
        let px1 = (room / one).floor().min(full);
        let two_px = (room / left.max(right)).floor().min(full);
        let wide = w > h * 1.35;
        let two = wide && right > 0.0 && px1 < full * 0.85 && two_px > px1;
        if !two {
            let px = px1.max(2.0);
            let y0 = margin + (room - one * px).max(0.0) * 0.38;
            self.px = px;
            self.col = None;
            Cols {
                px,
                two: false,
                lx: w * 0.5,
                ly: y0,
                rx: w * 0.5,
                ry: y0 + (left + gap) * px,
                w: w * 0.94,
            }
        } else {
            let px = two_px.max(2.0);
            self.px = px;
            Cols {
                px,
                two: true,
                lx: w * 0.27,
                ly: margin + (room - left * px).max(0.0) * 0.4,
                rx: w * 0.73,
                ry: margin + (room - right * px).max(0.0) * 0.4,
                w: w * 0.45,
            }
        }
    }

    /// Draw centred things in the left half (or the only column).
    pub fn left(&mut self, c: &Cols) {
        self.col = if c.two { Some((c.lx, c.w)) } else { None };
    }

    /// Draw centred things in the right half (or the only column).
    pub fn right(&mut self, c: &Cols) {
        self.col = if c.two { Some((c.rx, c.w)) } else { None };
    }

    pub fn whole(&mut self) {
        self.origin = (0.0, 0.0);
        self.screen = self.full;
    }

    pub fn new(screen: (f32, f32), density: f32) -> Ui {
        let by_size = (screen.1.min(screen.0 * 0.62) / 200.0).clamp(2.0, 7.0);
        let px = by_size.max(density * 1.8).round();
        Ui {
            v: Vec::with_capacity(8000),
            screen,
            px,
            buttons: Vec::new(),
            hover: None,
            focus: None,
            origin: (0.0, 0.0),
            full: screen,
            texts: Vec::new(),
            col: None,
            density: density.max(1.0),
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: Rgba) {
        font::rect(
            &mut self.v,
            x + self.origin.0,
            y + self.origin.1,
            w,
            h,
            self.full,
            col,
        );
    }

    pub fn raw(&mut self, s: &str, x: f32, y: f32, px: f32, col: Rgba) {
        font::layout(
            &mut self.v,
            s,
            x + self.origin.0,
            y + self.origin.1,
            px,
            self.full,
            col,
        );
    }

    /// Words with a drop shadow, so they read on any picture.
    pub fn text(&mut self, s: &str, x: f32, y: f32, px: f32, col: Rgba) {
        self.texts.push((
            String::from(s),
            Rect {
                x: x + self.origin.0,
                y: y + self.origin.1,
                w: font::width(s, px),
                h: px * 7.0,
            },
        ));
        let sh = [SHADOW[0], SHADOW[1], SHADOW[2], SHADOW[3] * col[3]];
        self.raw(s, x + px * 0.6, y + px * 0.6, px, sh);
        self.raw(s, x, y, px, col);
    }

    pub fn width(&self, s: &str, px: f32) -> f32 {
        font::width(s, px)
    }

    /// The smallest letter size words may take.
    pub fn least(&self) -> f32 {
        self.density.round().max(1.0)
    }

    /// Centred on x, shrunk to fit the screen; past the least size, broken
    /// over two lines instead. Returns how tall it drew.
    pub fn centre_at(&mut self, s: &str, cx: f32, y: f32, px: f32, col: Rgba) -> f32 {
        let room = self.fit_w();
        let p = font::fit(s, px, room);
        let least = self.least().min(px);
        if p >= least || !s.contains(' ') {
            let p = p.max(least.min(px));
            let w = font::width(s, p);
            self.text(s, cx - w * 0.5, y, p, col);
            return p * 7.0;
        }
        // Break at the space nearest the middle.
        let n = s.chars().count();
        let mut best = 0;
        for (i, c) in s.char_indices() {
            if c == ' '
                && (best == 0
                    || (i as i32 - n as i32 / 2).abs() < (best as i32 - n as i32 / 2).abs())
            {
                best = i;
            }
        }
        let (a, b) = (s[..best].trim(), s[best..].trim());
        let longest = if a.len() > b.len() { a } else { b };
        let p = font::fit(longest, px, room).max(least);
        let (wa, wb) = (font::width(a, p), font::width(b, p));
        self.text(a, cx - wa * 0.5, y, p, col);
        self.text(b, cx - wb * 0.5, y + p * 9.0, p, col);
        p * 16.0
    }

    /// Words broken into lines no wider than `room` at size `px`.
    pub fn wrap(&self, s: &str, px: f32, room: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in s.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let trial = if line.is_empty() {
                    String::from(word)
                } else {
                    format!("{} {}", line, word)
                };
                if !line.is_empty() && font::width(&trial, px) > room {
                    out.push(core::mem::take(&mut line));
                    line = String::from(word);
                } else {
                    line = trial;
                }
            }
            out.push(line);
        }
        out
    }

    pub fn centre(&mut self, s: &str, y: f32, px: f32, col: Rgba) -> f32 {
        let cx = self.col.map(|c| c.0).unwrap_or(self.screen.0 * 0.5);
        self.centre_at(s, cx, y, px, col)
    }

    /// Several lines, centred, from y; returns where it ended.
    pub fn block(&mut self, text: &str, y: f32, px: f32, col: Rgba) -> f32 {
        let mut y = y;
        for line in text.split('\n') {
            self.centre(line, y, px, col);
            y += px * 10.0;
        }
        y
    }

    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, col: Rgba, ring: bool) {
        let to = |sx: f32, sy: f32| {
            (
                (sx + self.origin.0) / self.full.0 * 2.0 - 1.0,
                1.0 - (sy + self.origin.1) / self.full.1 * 2.0,
            )
        };
        let (ax, ay) = to(cx - r, cy - r);
        let (bx, by) = to(cx + r, cy + r);
        let off = if ring { -20.0 } else { -10.0 };
        let q = [
            (ax, ay, -1.0, -1.0),
            (bx, ay, 1.0, -1.0),
            (bx, by, 1.0, 1.0),
            (ax, ay, -1.0, -1.0),
            (bx, by, 1.0, 1.0),
            (ax, by, -1.0, 1.0),
        ];
        for (x, y, u, v) in q {
            self.v
                .extend_from_slice(&[x, y, u, v + off, col[0], col[1], col[2], col[3]]);
        }
    }

    /// A button: a dark box, a thin edge, its words. Lit when hovered or
    /// chosen with the keys.
    pub fn button(&mut self, id: u32, label: &str, cx: f32, y: f32, w: f32) -> Rect {
        let px = self.px;
        let h = px * 13.0;
        let r = Rect {
            x: cx - w * 0.5,
            y,
            w,
            h,
        };
        let (ox, oy) = self.origin;
        let hot = self
            .hover
            .map(|(x, y)| r.hit(x - ox, y - oy))
            .unwrap_or(false)
            || self.focus == Some(id);
        let bg = if hot {
            [0.32, 0.05, 0.04, 0.85]
        } else {
            [0.04, 0.035, 0.035, 0.78]
        };
        self.rect(r.x, r.y, r.w, r.h, bg);
        let edge = if hot {
            [0.85, 0.2, 0.15, 1.0]
        } else {
            [0.35, 0.3, 0.27, 1.0]
        };
        let t = (px * 0.5).max(1.0);
        self.rect(r.x, r.y, r.w, t, edge);
        self.rect(r.x, r.y + r.h - t, r.w, t, edge);
        self.rect(r.x, r.y, t, r.h, edge);
        self.rect(r.x + r.w - t, r.y, t, r.h, edge);
        let p = font::fit(label, px, w - px * 4.0);
        let tw = font::width(label, p);
        self.text(
            label,
            cx - tw * 0.5,
            y + (h - p * 7.0) * 0.5,
            p,
            if hot { PALE } else { INK },
        );
        // Kept in window pixels, where clicks and taps land.
        self.buttons.push((
            id,
            Rect {
                x: r.x + ox,
                y: r.y + oy,
                w: r.w,
                h: r.h,
            },
        ));
        r
    }

    /// A list of buttons down the middle, from y.
    pub fn menu(&mut self, items: &[(u32, &str)], y: f32) -> f32 {
        let w = (self.px * 80.0).min(self.fit_w() * 0.92);
        let cx = self.col.map(|c| c.0).unwrap_or(self.screen.0 * 0.5);
        let mut y = y;
        for (id, label) in items {
            self.button(*id, label, cx, y, w);
            y += self.px * 16.0;
        }
        y
    }

    /// A dark panel behind text.
    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.rect(x, y, w, h, [0.02, 0.018, 0.016, 0.86]);
        let t = (self.px * 0.5).max(1.0);
        let e = [0.3, 0.24, 0.2, 1.0];
        self.rect(x, y, w, t, e);
        self.rect(x, y + h - t, w, t, e);
        self.rect(x, y, t, h, e);
        self.rect(x + w - t, y, t, h, e);
    }

    /// A paper note: yellowed, the words in dark ink.
    pub fn note(&mut self, text: &str) {
        let px = self.px;
        let lines: Vec<&str> = text.split('\n').collect();
        let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(10) as f32;
        let mut p = px;
        while p > 2.0
            && (longest * p * 6.0 > self.screen.0 * 0.86
                || lines.len() as f32 * p * 10.0 > self.screen.1 * 0.8)
        {
            p -= 1.0;
        }
        let w = longest * p * 6.0 + p * 16.0;
        let h = lines.len() as f32 * p * 10.0 + p * 14.0;
        let (x, y) = ((self.screen.0 - w) * 0.5, (self.screen.1 - h) * 0.5);
        self.rect(x + p * 2.0, y + p * 2.0, w, h, [0.0, 0.0, 0.0, 0.5]);
        self.rect(x, y, w, h, [0.62, 0.57, 0.45, 0.97]);
        let mut ly = y + p * 7.0;
        for l in lines {
            self.raw(l, x + p * 8.0, ly, p, [0.13, 0.09, 0.07, 1.0]);
            ly += p * 10.0;
        }
    }
}

/// Backspace among the typed text: it takes the character before it.
pub const BACK: char = '\u{8}';

/// Text a person types: letters and digits only, in capitals, and
/// Backspace ([`BACK`]) where it came.
pub fn take_typing(into: &mut String, typed: &str, max: usize, digits_only: bool) {
    for c in typed.chars() {
        if c == BACK {
            into.pop();
            continue;
        }
        if into.chars().count() >= max {
            break;
        }
        let ok = if digits_only {
            c.is_ascii_digit()
        } else {
            c.is_ascii_alphanumeric() || c == ' '
        };
        if ok {
            into.push(c.to_ascii_uppercase());
        }
    }
}
