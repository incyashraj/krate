//! Pixels Check -- the browser Player's full-frame proof (K-1408,
//! crates/adapter-web/player/pixels-memory-proof.mjs).
//!
//! What a game with its own software renderer does: every frame it paints
//! the whole window into one buffer it keeps, 1366x748 RGBA (4 MB), and hands
//! it over with `canvas2d.draw-pixels`. In a tab, each of those calls used to
//! leave a fresh 4 MB copy behind for the browser to collect, which WebKit
//! does late enough to hold 1.5 GB or more.

#![no_std]
extern crate alloc;

use alloc::vec;
use krate::gfx::{canvas2d, types as gfx};
use krate::ui::{events, tree, types, window};

const ROOT_ID: u64 = 1;
const CANVAS_ID: u64 = 2;
const WIDTH: u32 = 1366;
const HEIGHT: u32 = 748;

struct Component;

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

/// A moving diagonal gradient, so every frame really is a new picture.
fn paint(frame: &mut [u8], t: u32) {
    for (i, px) in frame.chunks_exact_mut(4).enumerate() {
        let i = i as u32;
        let x = i % WIDTH;
        let y = i / WIDTH;
        px[0] = (x.wrapping_add(t) & 0xff) as u8;
        px[1] = (y.wrapping_add(t * 2) & 0xff) as u8;
        px[2] = ((x + y).wrapping_add(t * 3) >> 2 & 0xff) as u8;
        px[3] = 0xff;
    }
}

impl krate::Guest for Component {
    fn run() -> i32 {
        let size = types::WindowSize {
            width: WIDTH,
            height: HEIGHT,
        };
        let Ok(win) = window::create("Pixels Check", size) else {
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
        let _ = canvas2d::set_design_size(
            canvas,
            gfx::Size {
                width: WIDTH as f32,
                height: HEIGHT as f32,
            },
        );
        // What a game engine holds besides its frame -- its level, its
        // textures, its sounds -- about 200 MB, written once. The game this
        // stands for (K-1408) had 213-222 MB of memory; the size of what the
        // app holds is what lets the browser leave the copies uncollected.
        let mut world = vec![0_u8; 200 << 20];
        for (i, b) in world.iter_mut().enumerate().step_by(4096) {
            *b = i as u8;
        }
        let mut frame = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
        let area = gfx::Rect {
            x: 0.0,
            y: 0.0,
            width: WIDTH as f32,
            height: HEIGHT as f32,
        };
        let mut t: u32 = 0;
        loop {
            let shade = world
                .get((t as usize * 4096) % world.len())
                .copied()
                .unwrap_or(0);
            paint(&mut frame, t.wrapping_add(u32::from(shade)));
            t = t.wrapping_add(1);
            if canvas2d::draw_pixels(canvas, area, WIDTH, HEIGHT, &frame).is_err() {
                return 1;
            }
            if canvas2d::present(canvas).is_err() {
                return 1;
            }
            let _ = window::request_redraw(win);
            if let Some(types::Event::CloseRequested(_)) = events::wait(Some(16)) {
                return 0;
            }
        }
    }
}

krate::export!(Component);
