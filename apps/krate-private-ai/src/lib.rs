//! Private AI: chat with a language model that runs on this device.
//!
//! The model (Qwen3-0.6B, Apache-2.0) ships inside the app as bundled
//! assets, `model.000`, `model.001` ..., which `tools/convert.py` makes from
//! the published checkpoint. The app asks for a window and memory, and no
//! network: every word is computed here, one token at a time, with the
//! WebAssembly SIMD kernels in `kernels.rs`.

#![no_std]
extern crate alloc;

mod kernels;
mod letters;
mod model;
mod tokenizer;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use krate::bindings::krate::io::{args, stdio};
use krate::bindings::krate::resources::assets;
use krate::bindings::krate::time::clock;
use krate::gfx::{canvas2d, types as gfx};
use krate::layout::{Look, Palette, Rect, Said, Screen};
use krate::ui::{events, text_entry, tree, types, window};

use model::{Model, Sampler, Session};
use tokenizer::Utf8Stream;

const ROOT_ID: u64 = 1;
const CANVAS_ID: u64 = 2;
/// Tokens of conversation the model keeps in mind. Its cache costs 112 KB a
/// token (28 layers, keys and values, 1024 numbers each in bf16).
const CONTEXT: usize = 2048;
/// The longest single answer.
const MAX_REPLY: usize = 900;

const SUGGESTIONS: [&str; 3] = [
    "Write a short, polite message asking my landlord to fix the heating",
    "Explain compound interest with a simple example",
    "Give me a packing list for a weekend hiking trip",
];

struct Component;

/// A laid-out message: where, its lines (text, bold), from the person, stats.
type Block = (Rect, Vec<(String, bool)>, bool, Option<String>);

fn now_ns() -> u64 {
    clock::monotonic_nanos()
}

fn print(line: &str) {
    let out = stdio::stdout();
    let _ = out.write(line.as_bytes());
    let _ = out.write(b"\n");
}

struct Message {
    user: bool,
    text: String,
    stats: Option<String>,
}

/// One answer being written.
struct Reply {
    /// Prompt tokens still to feed.
    prompt: Vec<u32>,
    fed: usize,
    stream: Utf8Stream,
    seen: Vec<u32>,
    generated: usize,
    started: u64,
    prompt_done: Option<u64>,
    first_token: Option<u64>,
    last: Option<u32>,
}

/// Character widths, measured once each per size: wrapping a streamed answer
/// on every token would otherwise be one host call per word per token.
struct Widths {
    size: f32,
    map: BTreeMap<char, f32>,
}

impl Widths {
    fn width(&mut self, canvas: u64, s: &str) -> f32 {
        let mut w = 0.0;
        for ch in s.chars() {
            w += *self.map.entry(ch).or_insert_with(|| {
                let mut buf = [0u8; 4];
                canvas2d::measure_text(canvas, ch.encode_utf8(&mut buf), self.size)
                    .map(|m| m.width)
                    .unwrap_or(self.size * 0.5)
            });
        }
        w
    }
}

/// Split `text` into lines no wider than `max`.
fn wrap(widths: &mut Widths, canvas: u64, text: &str, max: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let mut line_w = 0.0;
        for word in para.split_inclusive(' ') {
            let ww = widths.width(canvas, word);
            if line_w + ww > max && !line.is_empty() {
                lines.push(core::mem::take(&mut line));
                line_w = 0.0;
            }
            if ww > max {
                // A word longer than the line: break it by characters.
                for ch in word.chars() {
                    let mut b = [0u8; 4];
                    let cw = widths.width(canvas, ch.encode_utf8(&mut b));
                    if line_w + cw > max && !line.is_empty() {
                        lines.push(core::mem::take(&mut line));
                        line_w = 0.0;
                    }
                    line.push(ch);
                    line_w += cw;
                }
                continue;
            }
            line.push_str(word);
            line_w += ww;
        }
        lines.push(line);
    }
    lines
}

/// One line of the model's Markdown as plain text: `#` headings and lines
/// that are bold throughout are drawn bold, bullets become dots, and the
/// `**` and backtick marks are dropped.
fn markdown_line(src: &str) -> (String, bool) {
    let trimmed = src.trim_start();
    let indent = &src[..src.len() - trimmed.len()];
    let mut bold = false;
    let mut body = trimmed;
    let hashes = body.chars().take_while(|c| *c == '#').count();
    if hashes > 0 && body[hashes..].starts_with(' ') {
        body = &body[hashes + 1..];
        bold = true;
    }
    let mut out = String::from(indent);
    if let Some(rest) = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")) {
        out.push_str("\u{2022} ");
        body = rest;
    }
    if body.len() > 4
        && body.starts_with("**")
        && body.ends_with("**")
        && !body[2..body.len() - 2].contains("**")
    {
        bold = true;
    }
    if body.trim() == "---" {
        return (String::new(), false);
    }
    out.push_str(&body.replace("**", "").replace('`', ""));
    (out, bold)
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> gfx::Color {
    gfx::Color { r, g, b, a }
}

fn radii(r: f32) -> gfx::CornerRadii {
    gfx::CornerRadii {
        top_left: r,
        top_right: r,
        bottom_right: r,
        bottom_left: r,
    }
}

fn grect(r: Rect) -> gfx::Rect {
    gfx::Rect {
        x: r.x,
        y: r.y,
        width: r.w,
        height: r.h,
    }
}

fn style(weight: u16) -> gfx::TextStyle {
    gfx::TextStyle {
        weight,
        italic: false,
        letter_spacing: 0.0,
        family: gfx::FontFamily::Sans,
    }
}

struct App {
    win: u64,
    canvas: u64,
    screen: Screen,
    look: Look,
    pal: Palette,
    widths: Widths,
    small: Widths,
    model: Option<&'static Model>,
    session: Option<Session>,
    sampler: Sampler,
    messages: Vec<Message>,
    input: String,
    reply: Option<Reply>,
    /// The last answer's end-of-turn token is not in the cache yet.
    close_pending: bool,
    scroll: f32,
    content_h: f32,
    stick: bool,
    loading: Option<(usize, usize)>,
    error: Option<String>,
    // Hit areas from the last draw.
    send_rect: Rect,
    field_rect: Rect,
    chips: Vec<Rect>,
    view: Rect,
    /// Test runs only: draw nothing until the scripted answer is done, so
    /// `krate run --shoot` pictures the finished conversation.
    hold_frames: bool,
}

impl App {
    fn body(&self) -> f32 {
        self.look.text(16.0)
    }

    fn draw(&mut self) {
        if self.hold_frames {
            return;
        }
        let c = self.canvas;
        let pal = self.pal;
        let body = self.body();
        if self.widths.size != body {
            self.widths = Widths {
                size: body,
                map: BTreeMap::new(),
            };
            self.small = Widths {
                size: self.look.text(12.5),
                map: BTreeMap::new(),
            };
        }
        let _ = canvas2d::clear(c, pal.background);
        let mut said = Said::new();
        let safe = self.screen.safe_area();
        let pad = if self.screen.compact() { 14.0 } else { 20.0 };
        let mut area = safe;

        // Header: the name, and the one fact this app is about.
        let header = area.take_top(60.0);
        let _ = canvas2d::draw_text_styled(
            c,
            "Private AI",
            gfx::Point {
                x: header.x + pad,
                y: header.y + 28.0,
            },
            self.look.text(18.0),
            pal.ink,
            style(650),
        );
        let _ = canvas2d::draw_text(
            c,
            "Qwen3 0.6B, running on this device",
            gfx::Point {
                x: header.x + pad,
                y: header.y + 47.0,
            },
            self.look.text(12.5),
            pal.muted,
        );
        let badge_text = "No network access";
        let bw = canvas2d::measure_text_styled(c, badge_text, self.look.text(12.5), style(600))
            .map(|m| m.width)
            .unwrap_or(120.0)
            + 38.0;
        let badge = Rect::new(header.right() - pad - bw, header.y + 16.0, bw, 28.0);
        let green = rgba(0.13, 0.62, 0.36, 1.0);
        let _ =
            canvas2d::fill_round_rect(c, grect(badge), radii(14.0), rgba(0.13, 0.62, 0.36, 0.12));
        let _ = canvas2d::fill_circle(
            c,
            gfx::Point {
                x: badge.x + 14.0,
                y: badge.y + 14.0,
            },
            4.0,
            green,
        );
        let _ = canvas2d::draw_text_styled(
            c,
            badge_text,
            gfx::Point {
                x: badge.x + 24.0,
                y: badge.y + 18.5,
            },
            self.look.text(12.5),
            green,
            style(600),
        );
        said.heading(header, "Private AI");
        said.text(
            badge,
            "No network access: this app cannot send anything anywhere",
        );
        let _ = canvas2d::fill_rect(c, grect(Rect::new(area.x, area.y, area.w, 1.0)), pal.line);

        // Composer at the foot.
        let mut foot = area.take_bottom(72.0);
        foot = foot.inset(12.0, pad, 12.0, pad);
        let send = Rect::new(foot.right() - 48.0, foot.y, 48.0, 48.0);
        let field = Rect::new(foot.x, foot.y, foot.w - 56.0, 48.0);
        self.send_rect = send;
        self.field_rect = field;
        let _ = canvas2d::fill_round_rect(c, grect(field), radii(24.0), pal.surface);
        let _ = canvas2d::stroke_round_rect(c, grect(field), radii(24.0), 1.0, pal.line);
        let busy = self.reply.is_some();
        let ready = self.model.is_some();
        {
            let inner = field.inset(0.0, 18.0, 0.0, 18.0);
            let shown: String;
            let (text, ink) = if self.input.is_empty() {
                let hint = if ready {
                    "Ask anything"
                } else {
                    "Loading the model..."
                };
                (hint, pal.muted)
            } else {
                // Show the end of what is typed when it is longer than the field.
                let mut start = 0;
                while self.widths.width(c, &self.input[start..]) > inner.w - 4.0 {
                    start += self.input[start..]
                        .chars()
                        .next()
                        .map_or(1, |ch| ch.len_utf8());
                }
                shown = String::from(&self.input[start..]);
                (shown.as_str(), pal.ink)
            };
            let _ = canvas2d::set_clip(c, inner.x, inner.y, inner.w, inner.h);
            // The placeholder starts after the caret, not under it.
            let tx = if self.input.is_empty() {
                inner.x + 5.0
            } else {
                inner.x
            };
            let _ = canvas2d::draw_text(
                c,
                text,
                gfx::Point {
                    x: tx,
                    y: inner.y + 29.5,
                },
                body,
                ink,
            );
            if !self.input.is_empty() || ready {
                let tw = if self.input.is_empty() {
                    0.0
                } else {
                    self.widths.width(c, text)
                };
                let caret = Rect::new(
                    inner.x + tw.min(inner.w - 2.0) + 1.0,
                    inner.y + 14.0,
                    1.5,
                    20.0,
                );
                let _ = canvas2d::fill_rect(c, grect(caret), pal.ink);
            }
            let _ = canvas2d::clear_clip(c);
        }
        said.field(field, "Message", &self.input);
        let can_send = ready && (busy || !self.input.trim().is_empty());
        let fill = if can_send { pal.accent } else { pal.line };
        let center = gfx::Point {
            x: send.x + 24.0,
            y: send.y + 24.0,
        };
        let _ = canvas2d::fill_circle(c, center, 22.0, fill);
        if busy {
            let sq = Rect::new(center.x - 6.0, center.y - 6.0, 12.0, 12.0);
            let _ = canvas2d::fill_round_rect(c, grect(sq), radii(2.0), pal.on_accent);
            said.button(send, "Stop");
        } else {
            // An arrow pointing up.
            let ink = pal.on_accent;
            let _ = canvas2d::fill_rect(
                c,
                grect(Rect::new(center.x - 1.25, center.y - 8.0, 2.5, 16.0)),
                ink,
            );
            for i in 0..7 {
                let d = i as f32;
                let _ = canvas2d::fill_rect(
                    c,
                    grect(Rect::new(center.x - 1.25 - d, center.y - 7.0 + d, 2.5, 2.5)),
                    ink,
                );
                let _ = canvas2d::fill_rect(
                    c,
                    grect(Rect::new(center.x - 1.25 + d, center.y - 7.0 + d, 2.5, 2.5)),
                    ink,
                );
            }
            said.button(send, "Send");
        }

        // The conversation.
        let view = area;
        self.view = view;
        let col_w = view.w.min(760.0) - pad * 2.0;
        let col_x = view.x + (view.w - col_w) / 2.0;
        let line_h = body * 1.45;
        self.chips.clear();
        let _ = canvas2d::set_clip(c, view.x, view.y, view.w, view.h);

        if let Some((done, total)) = self.loading {
            let mid = view.center(col_w.min(360.0), 90.0);
            let _ = canvas2d::draw_text_styled(
                c,
                "Loading the model onto this device",
                gfx::Point {
                    x: mid.x,
                    y: mid.y + 20.0,
                },
                body,
                pal.ink,
                style(600),
            );
            let bar = Rect::new(mid.x, mid.y + 40.0, mid.w, 6.0);
            let _ = canvas2d::fill_round_rect(c, grect(bar), radii(3.0), pal.line);
            let f = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            let _ = canvas2d::fill_round_rect(
                c,
                grect(Rect::new(bar.x, bar.y, bar.w * f, 6.0)),
                radii(3.0),
                pal.accent,
            );
            let _ = canvas2d::draw_text(
                c,
                "Nothing is downloaded: it is all inside the app.",
                gfx::Point {
                    x: mid.x,
                    y: mid.y + 72.0,
                },
                self.look.text(12.5),
                pal.muted,
            );
            said.text(mid, "Loading the model onto this device");
        } else if let Some(err) = &self.error {
            let mid = view.center(col_w.min(420.0), 60.0);
            let _ = canvas2d::draw_text_styled(
                c,
                "The model did not load",
                gfx::Point {
                    x: mid.x,
                    y: mid.y + 20.0,
                },
                body,
                pal.ink,
                style(600),
            );
            let _ = canvas2d::draw_text(
                c,
                err,
                gfx::Point {
                    x: mid.x,
                    y: mid.y + 44.0,
                },
                self.look.text(13.0),
                pal.muted,
            );
            said.text(mid, err);
        } else if self.messages.is_empty() {
            let title = self
                .look
                .text(if self.screen.compact() { 24.0 } else { 28.0 });
            let intro = "Answers are worked out right here on this device. The app has no network access, so nothing you type can leave it. It works in airplane mode.";
            let lines = wrap(&mut self.widths, c, intro, col_w);
            let chips_h = 3.0 * (52.0 + 10.0);
            let total_h = title * 1.3 + 12.0 + lines.len() as f32 * line_h + 24.0 + chips_h;
            let mut y = view.y + ((view.h - total_h) / 2.0).max(16.0);
            let _ = canvas2d::draw_text_styled(
                c,
                "Ask anything.",
                gfx::Point {
                    x: col_x,
                    y: y + title,
                },
                title,
                pal.ink,
                style(700),
            );
            said.heading(Rect::new(col_x, y, col_w, title * 1.3), "Ask anything.");
            y += title * 1.3 + 12.0;
            for l in &lines {
                let _ = canvas2d::draw_text(
                    c,
                    l,
                    gfx::Point {
                        x: col_x,
                        y: y + body,
                    },
                    body,
                    pal.muted,
                );
                y += line_h;
            }
            said.text(
                Rect::new(
                    col_x,
                    y - lines.len() as f32 * line_h,
                    col_w,
                    lines.len() as f32 * line_h,
                ),
                intro,
            );
            y += 24.0;
            for s in SUGGESTIONS {
                let lines = wrap(&mut self.small, c, s, col_w - 32.0);
                let h = (lines.len() as f32 * self.look.text(12.5) * 1.5 + 24.0).max(52.0);
                let chip = Rect::new(col_x, y, col_w, h);
                let _ = canvas2d::fill_round_rect(c, grect(chip), radii(14.0), pal.surface);
                let _ = canvas2d::stroke_round_rect(c, grect(chip), radii(14.0), 1.0, pal.line);
                let mut ty = chip.y + (h - lines.len() as f32 * self.look.text(12.5) * 1.5) / 2.0;
                for l in &lines {
                    let _ = canvas2d::draw_text(
                        c,
                        l,
                        gfx::Point {
                            x: chip.x + 16.0,
                            y: ty + self.look.text(13.5),
                        },
                        self.look.text(13.5),
                        pal.ink,
                    );
                    ty += self.look.text(12.5) * 1.5;
                }
                said.button(chip, s);
                self.chips.push(chip);
                y += h + 10.0;
            }
        } else {
            // Lay every message out, then draw what is in view.
            let mut blocks: Vec<Block> = Vec::new();
            let mut y = 16.0;
            let n = self.messages.len();
            for (i, m) in self.messages.iter().enumerate() {
                let streaming = busy && i == n - 1 && !m.user;
                let max_w = if m.user { col_w * 0.82 - 28.0 } else { col_w };
                let mut text = m.text.clone();
                if streaming && text.is_empty() {
                    text.push_str("...");
                }
                let mut lines: Vec<(String, bool)> = Vec::new();
                if m.user {
                    for l in wrap(&mut self.widths, c, &text, max_w) {
                        lines.push((l, false));
                    }
                } else {
                    for src in text.split('\n') {
                        let (clean, bold) = markdown_line(src);
                        // Bold runs a little wider than the regular widths measured.
                        let room = if bold { max_w * 0.93 } else { max_w };
                        for l in wrap(&mut self.widths, c, &clean, room) {
                            lines.push((l, bold));
                        }
                    }
                }
                let mut w = 0.0f32;
                if m.user {
                    for l in &lines {
                        w = w.max(self.widths.width(c, &l.0));
                    }
                }
                let h = lines.len() as f32 * line_h;
                let r = if m.user {
                    Rect::new(col_x + col_w - (w + 28.0), y, w + 28.0, h + 20.0)
                } else {
                    Rect::new(col_x, y, col_w, h)
                };
                y += r.h;
                let stats = m.stats.clone();
                if stats.is_some() {
                    y += 22.0;
                }
                y += 18.0;
                blocks.push((r, lines, m.user, stats));
            }
            self.content_h = y;
            let max_scroll = (self.content_h - view.h).max(0.0);
            if self.stick {
                self.scroll = max_scroll;
            }
            self.scroll = self.scroll.clamp(0.0, max_scroll);
            let off = view.y - self.scroll;
            for (r, lines, user, stats) in &blocks {
                let r = Rect::new(r.x, r.y + off, r.w, r.h);
                if r.bottom() + 30.0 < view.y || r.y > view.bottom() {
                    continue;
                }
                let full: String = lines
                    .iter()
                    .map(|l| l.0.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                if *user {
                    let _ = canvas2d::fill_round_rect(c, grect(r), radii(18.0), pal.accent);
                    let mut ty = r.y + 10.0;
                    for (l, _) in lines {
                        let _ = canvas2d::draw_text(
                            c,
                            l,
                            gfx::Point {
                                x: r.x + 14.0,
                                y: ty + body * 1.05,
                            },
                            body,
                            pal.on_accent,
                        );
                        ty += line_h;
                    }
                    said.text(r, &full);
                } else {
                    let mut ty = r.y;
                    for (l, bold) in lines {
                        let at = gfx::Point {
                            x: r.x,
                            y: ty + body * 1.05,
                        };
                        let _ = canvas2d::draw_text_styled(
                            c,
                            l,
                            at,
                            body,
                            pal.ink,
                            style(if *bold { 650 } else { 400 }),
                        );
                        ty += line_h;
                    }
                    said.text(r, &full);
                    if let Some(s) = stats {
                        let _ = canvas2d::draw_text(
                            c,
                            s,
                            gfx::Point {
                                x: r.x,
                                y: r.bottom() + 16.0,
                            },
                            self.look.text(12.0),
                            pal.muted,
                        );
                    }
                }
            }
        }
        let _ = canvas2d::clear_clip(c);
        let _ = canvas2d::present(c);
        said.send(self.win);
    }

    fn can_take(&self) -> bool {
        self.model.is_some() && self.reply.is_none()
    }

    /// Start answering `text`.
    fn ask(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() || !self.can_take() {
            return;
        }
        let model = self.model.unwrap();
        let cfg = &model.cfg;
        let session = self.session.as_mut().unwrap();
        let mut prompt = Vec::new();
        let mut user = Vec::new();
        model.tok.encode(&format!("user\n{text}"), &mut user);
        // Forget the oldest conversation when this turn would not fit.
        let need = user.len() + 16 + MAX_REPLY;
        if session.pos + need > session.ctx {
            session.reset();
            self.close_pending = false;
        }
        if self.close_pending {
            prompt.push(cfg.im_end);
            model.tok.encode("\n", &mut prompt);
            self.close_pending = false;
        }
        prompt.push(cfg.im_start);
        prompt.extend_from_slice(&user);
        prompt.push(cfg.im_end);
        model.tok.encode("\n", &mut prompt);
        prompt.push(cfg.im_start);
        model.tok.encode("assistant\n", &mut prompt);
        // Qwen3's non-thinking mode: an empty thought, then the answer.
        prompt.push(cfg.think);
        model.tok.encode("\n\n", &mut prompt);
        prompt.push(cfg.think_end);
        model.tok.encode("\n\n", &mut prompt);
        self.messages.push(Message {
            user: true,
            text: String::from(text),
            stats: None,
        });
        self.messages.push(Message {
            user: false,
            text: String::new(),
            stats: None,
        });
        self.reply = Some(Reply {
            prompt,
            fed: 0,
            stream: Utf8Stream::default(),
            seen: Vec::new(),
            generated: 0,
            started: now_ns(),
            prompt_done: None,
            first_token: None,
            last: None,
        });
        self.stick = true;
    }

    /// One token of work. True when something visible changed.
    fn work(&mut self) -> bool {
        let Some(reply) = self.reply.as_mut() else {
            return false;
        };
        let model = self.model.unwrap();
        let cfg = &model.cfg;
        let session = self.session.as_mut().unwrap();
        if reply.fed < reply.prompt.len() {
            let last = reply.fed + 1 == reply.prompt.len();
            session.step(model, reply.prompt[reply.fed], last);
            reply.fed += 1;
            if !last {
                return false;
            }
            reply.prompt_done = Some(now_ns());
        } else if let Some(t) = reply.last {
            session.step(model, t, true);
        }
        let t = self.sampler.sample(&mut session.logits, &reply.seen);
        let done = t == cfg.im_end
            || t == cfg.end_of_text
            || reply.generated >= MAX_REPLY
            || session.pos + 1 >= session.ctx;
        if reply.first_token.is_none() {
            reply.first_token = Some(now_ns());
        }
        if !done {
            reply.generated += 1;
            if !reply.seen.contains(&t) {
                reply.seen.push(t);
            }
            reply.last = Some(t);
            if let Some(m) = self.messages.last_mut() {
                reply.stream.push(model.tok.token_bytes(t), &mut m.text);
            }
            return true;
        }
        // The end-of-turn token was chosen but not fed.
        self.close_pending = true;
        self.finish();
        true
    }

    fn finish(&mut self) {
        let Some(reply) = self.reply.take() else {
            return;
        };
        let end = now_ns();
        let first = reply.first_token.unwrap_or(end);
        let gen_s = (end - first) as f64 / 1e9;
        let rate = if gen_s > 0.0 && reply.generated > 1 {
            (reply.generated - 1) as f64 / gen_s
        } else {
            0.0
        };
        let ttft = (first - reply.started) as f64 / 1e9;
        let prefill = reply
            .prompt_done
            .map(|p| (p - reply.started) as f64 / 1e9)
            .unwrap_or(ttft);
        let stats = format!(
            "{} tokens, {:.1} per second, first word after {:.2} s, on this device",
            reply.generated, rate, ttft
        );
        print(&format!(
            "answer: tokens={} prompt_tokens={} prefill_s={:.3} first_token_s={:.3} tokens_per_s={:.2}",
            reply.generated,
            reply.prompt.len(),
            prefill,
            ttft,
            rate
        ));
        if let Some(m) = self.messages.last_mut() {
            let trimmed = String::from(m.text.trim_end());
            m.text = trimmed;
            m.stats = Some(stats);
        }
        // A stopped answer leaves its last token unfed and no end of turn.
        if let (Some(t), Some(model), Some(session)) =
            (reply.last, self.model, self.session.as_mut())
        {
            if !self.close_pending && session.pos + 1 < session.ctx {
                session.step(model, t, false);
            }
        }
        self.close_pending = true;
    }

    fn hit(&mut self, x: f32, y: f32) {
        if self.send_rect.contains(x, y) {
            if self.reply.is_some() {
                self.finish();
            } else {
                let text = core::mem::take(&mut self.input);
                self.ask(&text);
            }
            return;
        }
        if self.field_rect.contains(x, y) {
            let _ = text_entry::start(self.win);
            return;
        }
        let chips = self.chips.clone();
        for (i, chip) in chips.iter().enumerate() {
            if chip.contains(x, y) && self.can_take() {
                self.ask(SUGGESTIONS[i]);
                return;
            }
        }
    }
}

/// Read the model's parts into one buffer that lives as long as the app.
fn load_model(app: &mut App) -> Result<&'static Model, String> {
    // model.index is the number of parts, written beside them by convert.py.
    let index = assets::read("model.index")
        .map_err(|_| String::from("The app's model files are missing."))?;
    let parts: usize = core::str::from_utf8(&index)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| String::from("The app's model index is damaged."))?;
    let names: Vec<String> = (0..parts).map(|i| format!("model.{i:03}")).collect();
    app.loading = Some((0, names.len()));
    app.draw();
    let mut buf: Vec<u8> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let part = assets::read(name).map_err(|_| format!("Could not read {name}."))?;
        if buf.capacity() == 0 {
            buf.reserve_exact(part.len() * names.len());
        }
        buf.extend_from_slice(&part);
        drop(part);
        app.loading = Some((i + 1, names.len()));
        app.draw();
        // Keep the window answering while it loads.
        while let Some(e) = events::poll() {
            if let types::Event::CloseRequested(_) = e {
                return Err(String::from("closed"));
            }
        }
    }
    let buf: &'static [u8] = alloc::boxed::Box::leak(buf.into_boxed_slice());
    let model = Model::load(buf).map_err(String::from)?;
    Ok(alloc::boxed::Box::leak(alloc::boxed::Box::new(model)))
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

impl krate::Guest for Component {
    fn run() -> i32 {
        let raw = args::raw();
        let arg_list: Vec<&str> = raw.split('\n').collect();
        let quick = arg_list.contains(&"quick");
        // `ask=<question>` answers one question and exits: the measuring run.
        let scripted: Option<String> = arg_list
            .iter()
            .find_map(|a| a.strip_prefix("ask="))
            .map(String::from);

        let size = types::WindowSize {
            width: 480,
            height: 760,
        };
        let Ok(win) = window::create("Private AI", size) else {
            return 30;
        };
        if window::show(win).is_err() {
            return 31;
        }
        if tree::set_root(win, &node(ROOT_ID, None, types::WidgetKind::Stack)).is_err()
            || tree::upsert_node(
                win,
                &node(CANVAS_ID, Some(ROOT_ID), types::WidgetKind::Canvas),
            )
            .is_err()
        {
            let _ = window::close(win);
            return 32;
        }
        let Ok(canvas) = canvas2d::bind(win, CANVAS_ID) else {
            let _ = window::close(win);
            return 33;
        };
        let screen = Screen::of(win);
        let look = screen.look;
        let mut app = App {
            win,
            canvas,
            screen,
            look,
            pal: look.palette(),
            widths: Widths {
                size: 0.0,
                map: BTreeMap::new(),
            },
            small: Widths {
                size: 12.5,
                map: BTreeMap::new(),
            },
            model: None,
            session: None,
            sampler: Sampler::new(now_ns()),
            messages: Vec::new(),
            input: String::new(),
            reply: None,
            close_pending: false,
            scroll: 0.0,
            content_h: 0.0,
            stick: true,
            loading: None,
            error: None,
            send_rect: Rect::default(),
            field_rect: Rect::default(),
            chips: Vec::new(),
            view: Rect::default(),
            hold_frames: arg_list.contains(&"final-frame"),
        };

        let t0 = now_ns();
        match load_model(&mut app) {
            Ok(m) => {
                let t1 = now_ns();
                app.session = Some(Session::new(m, CONTEXT));
                app.model = Some(m);
                print(&format!(
                    "loaded: bits={} load_s={:.3} ready_s={:.3} memory_mb={}",
                    m.cfg.bits,
                    (t1 - t0) as f64 / 1e9,
                    (now_ns() - t0) as f64 / 1e9,
                    core::arch::wasm32::memory_size(0) * 65536 / (1024 * 1024)
                ));
            }
            Err(e) if e == "closed" => {
                let _ = window::close(win);
                return 0;
            }
            Err(e) => {
                print(&format!("load failed: {e}"));
                app.error = Some(e);
            }
        }
        app.loading = None;
        let mut dirty = true;
        if let Some(q) = &scripted {
            app.ask(q);
        }
        let mut idle_rounds = 0u32;
        let mut last_draw = 0u64;

        loop {
            let busy = app.reply.is_some();
            if dirty && (!busy || now_ns() - last_draw > 33_000_000) {
                app.draw();
                last_draw = now_ns();
                dirty = false;
            }
            let event = if busy {
                events::poll()
            } else {
                events::wait(Some(if dirty { 0 } else { 50 }))
            };
            if busy {
                dirty |= app.work();
                if app.reply.is_none() {
                    dirty = true;
                    if scripted.is_some() {
                        app.hold_frames = false;
                        app.draw();
                        if let Some(m) = app.messages.last() {
                            print(&format!("reply: {}", m.text));
                        }
                        break;
                    }
                }
            }
            if quick && event.is_none() && !busy {
                idle_rounds += 1;
                if idle_rounds > 200 {
                    break;
                }
            }
            let Some(event) = event else { continue };
            idle_rounds = 0;
            match event {
                types::Event::CloseRequested(_) => {
                    if app.reply.is_some() {
                        print("closed while answering");
                        app.finish();
                        if scripted.is_some() {
                            app.hold_frames = false;
                            app.draw();
                            if let Some(m) = app.messages.last() {
                                print(&format!("reply: {}", m.text));
                            }
                        }
                    }
                    break;
                }
                types::Event::Resized(_)
                | types::Event::RedrawRequested(_)
                | types::Event::ThemeChanged(_) => {
                    app.screen = Screen::of(win);
                    app.look = app.screen.look;
                    app.pal = app.look.palette();
                    dirty = true;
                }
                types::Event::Pointer(p) if p.pressed => {
                    app.hit(p.x, p.y);
                    dirty = true;
                }
                types::Event::Wheel(w) => {
                    app.scroll += w.dy;
                    let max = (app.content_h - app.view.h).max(0.0);
                    app.stick = app.scroll >= max - 2.0;
                    dirty = true;
                }
                types::Event::TextInput(text) => {
                    for ch in text.chars() {
                        if ch == '\n' || ch == '\r' {
                            if app.can_take() {
                                let t = core::mem::take(&mut app.input);
                                app.ask(&t);
                            }
                        } else if !ch.is_control() {
                            app.input.push(ch);
                        }
                    }
                    dirty = true;
                }
                types::Event::Key(k) if k.pressed => match k.key.as_str() {
                    "Backspace" => {
                        app.input.pop();
                        dirty = true;
                    }
                    "Enter" | "Return" if !k.modifiers.shift => {
                        if app.can_take() {
                            let t = core::mem::take(&mut app.input);
                            app.ask(&t);
                        }
                        dirty = true;
                    }
                    "Escape" if app.reply.is_some() => {
                        app.finish();
                        dirty = true;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
