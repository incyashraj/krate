//! Krate Aurora -- a living northern-lights scene.
//!
//! The aurora itself is not a gradient or a sprite: it is computed per pixel,
//! every frame, into an RGBA buffer that is handed to the canvas in one call.
//! Three curtains of light, each a flowing sine field with its own speed and
//! hue, are summed additively the way real light adds -- so where two curtains
//! cross, the colour goes brighter and whiter rather than muddier. That single
//! decision is what separates this from a picture of an aurora.
//!
//! Around it, drawn with the vector primitives: a star field that twinkles on
//! its own clock, two mountain ridges in silhouette, and a lake that reflects
//! the sky above it, mirrored and dimmed and disturbed by a slow ripple.
//!
//! Everything is time-based, nothing is random per frame, and the scene is
//! laid out from the window it really has. A desktop window gets the picture
//! it was drawn as: at 900 x 600 every number below lands where it always
//! did. A phone held upright gets the same night composed for a tall screen:
//! more sky, the curtains seen closer, the title under the clock and the
//! caption above the home bar, with the sky and the lake running to every
//! edge, under the notch too.

#![no_std]

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;


use krate::gfx::{canvas2d, types as gfx};
use krate::bindings::krate::io::{args, stdio};
use krate::bindings::krate::time::clock;
use krate::layout::{Rect as LRect, Said, Screen};
use krate::ui::{events, tree, types, window};

const ROOT_ID: u64 = 1;
const CANVAS_ID: u64 = 2;

/// The window asked for on a desktop, and the picture the scene was drawn
/// as. Only a starting point: every frame is laid out from the canvas the
/// app is really given, and these are the numbers the proportions are
/// measured against.
const WIDTH: f32 = 900.0;
const HEIGHT: f32 = 600.0;

/// Where the water started in that picture. Sky above, reflection below.
const HORIZON: f32 = 330.0;

/// Below this width the window is a phone held upright: the title and the
/// caption are set for a hand-held screen. Every position is worked out
/// from the window either side of it, so resizing across it only changes
/// the type.
const COMPACT_W: f32 = 600.0;

/// The aurora buffer is computed at a lower resolution than the screen and
/// scaled up when drawn. Light has no hard edges, so the softness costs
/// nothing visually and buys a large amount of headroom per frame.
const SKY_W: u32 = 300;
const SKY_H: u32 = 150;

/// The band of the sky buffer that actually carries the curtains on the
/// picture's own window. Only this part is worth mirroring into the lake; a
/// tall sky hangs its curtains lower, so it mirrors more (`Scene::band`).
const BAND: u32 = SKY_H * 2 / 3;

/// Frames the `quick` run draws before reporting. A handful is enough to
/// prove the scene animates; the headless check has a fuel budget, not a
/// wall clock, so drawing more only risks exhausting it.
const QUICK_FRAMES: u32 = 6;

fn color(r: f32, g: f32, b: f32, a: f32) -> gfx::Color {
    gfx::Color { r, g, b, a }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> gfx::Rect {
    gfx::Rect { x, y, width, height }
}

fn point(x: f32, y: f32) -> gfx::Point {
    gfx::Point { x, y }
}

fn style(weight: u16, spacing: f32) -> gfx::TextStyle {
    gfx::TextStyle {
        weight,
        italic: false,
        letter_spacing: spacing,
        family: gfx::FontFamily::Sans,
    }
}

fn radii(all: f32) -> gfx::CornerRadii {
    gfx::CornerRadii {
        top_left: all,
        top_right: all,
        bottom_right: all,
        bottom_left: all,
    }
}

// ---------------------------------------------------------------------------
// Deterministic noise
// ---------------------------------------------------------------------------

/// A cheap hash to a stable 0..1. Used for star placement and twinkle phase,
/// so the sky is identical every launch instead of jittering per frame.
fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x & 0xFFFF) as f32 / 65_535.0
}

/// Smooth 1-D value noise: the shape of the curtains. Interpolating between
/// hashed lattice points with a smoothstep gives a wandering line that never
/// repeats visibly, which a single sine cannot do.
fn noise1(x: f32, seed: u32) -> f32 {
    let i = libm::floorf(x);
    let f = x - i;
    let a = hash01((i as i32 as u32).wrapping_add(seed.wrapping_mul(9973)));
    let b = hash01(((i as i32 + 1) as u32).wrapping_add(seed.wrapping_mul(9973)));
    let u = f * f * (3.0 - 2.0 * f);
    a + (b - a) * u
}

/// Several octaves of the above, which is what makes the edge of a curtain
/// look torn and organic rather than like a wave.
fn fbm(x: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    for octave in 0..4u32 {
        sum += noise1(x * freq, seed.wrapping_add(octave)) * amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum
}

// ---------------------------------------------------------------------------
// The aurora
// ---------------------------------------------------------------------------

/// One curtain's description: where it sits, how it moves, what colour it is.
struct Curtain {
    seed: u32,
    /// Height of the curtain's centre line, in buffer rows.
    base: f32,
    /// How far the centre line wanders.
    sway: f32,
    /// Horizontal drift per second.
    drift: f32,
    /// Vertical thickness of the glow.
    thickness: f32,
    /// Horizontal scale of the noise -- small is billowy, large is streaky.
    scale: f32,
    rgb: (f32, f32, f32),
    strength: f32,
}

const CURTAINS: [Curtain; 3] = [
    // The deep one at the back: wide, slow, blue-violet.
    Curtain {
        seed: 3,
        base: 74.0,
        sway: 20.0,
        drift: 0.020,
        thickness: 34.0,
        scale: 2.1,
        rgb: (0.35, 0.45, 1.00),
        strength: 0.75,
    },
    // The main green sheet, the one the eye reads as "the aurora".
    Curtain {
        seed: 11,
        base: 58.0,
        sway: 26.0,
        drift: 0.035,
        thickness: 22.0,
        scale: 3.4,
        rgb: (0.20, 1.00, 0.62),
        strength: 1.15,
    },
    // A thin fast ribbon on top, teal going white where it overlaps.
    Curtain {
        seed: 29,
        base: 44.0,
        sway: 30.0,
        drift: 0.062,
        thickness: 12.0,
        scale: 5.2,
        rgb: (0.55, 0.95, 1.00),
        strength: 0.95,
    },
];

/// Render the curtains into `buf` as straight RGBA.
///
/// The buffer is transparent where there is no light, so the starfield and the
/// night gradient painted underneath show through untouched. Light is summed
/// rather than blended, then tone-mapped at the end -- that is why crossings go
/// bright instead of dark.
fn render_aurora(buf: &mut [u8], t: f32, view: &Scene) {
    // The centre line and the ray banding depend only on the column, not the
    // row. Computing them once per column instead of once per pixel takes the
    // noise work down by a factor of SKY_H -- the difference between a scene
    // that animates freely and one that eats its whole frame budget.
    let mut centres = [[0.0f32; CURTAINS.len()]; SKY_W as usize];
    let mut rays = [[0.0f32; CURTAINS.len()]; SKY_W as usize];
    for col in 0..SKY_W as usize {
        // The part of the curtain field this sky shows: all of it on the
        // window it was drawn for, a closer piece on a tall phone, more of
        // it on a wide window, so a curtain keeps its shape everywhere.
        let x = view.x0 + col as f32 / SKY_W as f32 * view.span;
        for (slot, curtain) in CURTAINS.iter().enumerate() {
            let phase = x * curtain.scale + t * curtain.drift * 6.0;
            let wander = (fbm(phase, curtain.seed) - 0.5) * 2.0;
            if let Some(cell) = centres.get_mut(col).and_then(|c| c.get_mut(slot)) {
                // A tall sky hangs the curtains lower and longer, so they
                // fill the height a phone has rather than float in a strip.
                *cell = curtain.base + view.tall * 34.0 + wander * curtain.sway * (1.0 + 0.25 * view.tall);
            }
            // Vertical rays: the fine banding real curtains have. Two
            // frequencies multiplied, because one alone reads as a smooth
            // wobble rather than as the ribbed structure of real light.
            let coarse = noise1(
                x * 14.0 + t * curtain.drift * 2.0,
                curtain.seed.wrapping_add(77),
            );
            let fine = noise1(
                x * 47.0 + t * curtain.drift * 4.5,
                curtain.seed.wrapping_add(131),
            );
            let ray = (0.42 + 0.58 * coarse) * (0.60 + 0.40 * fine);
            if let Some(cell) = rays.get_mut(col).and_then(|c| c.get_mut(slot)) {
                *cell = ray;
            }
        }
    }

    for row in 0..SKY_H {
        let y = row as f32;
        // Curtains fade towards the bottom of their travel, the way the real
        // thing thins out as it descends. Constant across the row.
        let depth = 1.0 - (y / SKY_H as f32).min(1.0) * 0.35;

        for col in 0..SKY_W {
            let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);

            for (slot, curtain) in CURTAINS.iter().enumerate() {
                let centre = centres
                    .get(col as usize)
                    .and_then(|c| c.get(slot))
                    .copied()
                    .unwrap_or(curtain.base + view.tall * 34.0);

                // Distance from the centre line, as a soft falloff. Skip the
                // exp entirely once we are far enough out to contribute
                // nothing visible -- most pixels are, so this is most of the
                // saving.
                let d = (y - centre) / (curtain.thickness * (1.0 + 1.1 * view.tall));
                // Cull what cannot contribute. The trail reaches further
                // upward than downward, so the window is asymmetric too.
                if d < -3.4 || d > 2.6 {
                    continue;
                }
                let ray = rays
                    .get(col as usize)
                    .and_then(|c| c.get(slot))
                    .copied()
                    .unwrap_or(1.0);
                // Asymmetric falloff: tight above the centre line, long and
                // soft below it. A real curtain has a defined lower edge and
                // trails upward, which a symmetric blob never looks like.
                let spread = if d < 0.0 { 2.6 } else { 0.55 };
                let mut fall = libm::expf(-d * d * spread) * ray;

                // A brighter rim right at the lower edge, where the curtain
                // terminates and the light piles up.
                if d > -0.35 && d < 0.55 {
                    fall += libm::expf(-(d - 0.1) * (d - 0.1) * 26.0) * 0.55 * ray;
                }

                let amount = fall * curtain.strength * depth;

                r += curtain.rgb.0 * amount;
                g += curtain.rgb.1 * amount;
                b += curtain.rgb.2 * amount;
            }

            // Overall alpha from how much light landed here, then a gentle
            // tone-map so bright crossings roll off to white instead of
            // clipping into a flat slab of colour.
            let luma = (r * 0.35 + g * 0.5 + b * 0.15).min(2.4);
            let tone = |v: f32| (v / (1.0 + v * 0.55)).min(1.0);

            // Fade to nothing at every edge of the buffer. Without this the
            // buffer's rectangle is visible as a hard seam against the sky --
            // light has no straight edges, so neither can this.
            let u = col as f32 / SKY_W as f32;
            let v = row as f32 / SKY_H as f32;
            let edge_x = (u / view.edge).min((1.0 - u) / view.edge).min(1.0).max(0.0);
            let edge_y = (v / 0.10).min((1.0 - v) / 0.30).min(1.0).max(0.0);
            let edge = edge_x * edge_x * (3.0 - 2.0 * edge_x) * edge_y;

            let alpha = (luma * 0.85).min(1.0) * edge;

            let index = ((row * SKY_W + col) * 4) as usize;
            if let Some(px) = buf.get_mut(index..index + 4) {
                px[0] = (tone(r) * 255.0) as u8;
                px[1] = (tone(g) * 255.0) as u8;
                px[2] = (tone(b) * 255.0) as u8;
                px[3] = (alpha * 255.0) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The layout
// ---------------------------------------------------------------------------

/// Where everything goes in the window the app really has. Worked out once
/// per size from the canvas and the screen's covered edges, and used by
/// every draw, so nothing is placed by a number typed for one window.
#[derive(Clone, Copy, PartialEq)]
struct Scene {
    w: f32,
    h: f32,
    /// The waterline, and the shoreline: the ridges rise from it.
    horizon: f32,
    /// The sky's size against the picture's (330 high): ridge heights and
    /// star haze go by it.
    k: f32,
    /// The lake's depth against the picture's (270 deep): ripples, glints
    /// and the vignette go by it.
    kw: f32,
    /// How much of the curtain field shows across the sky, and from where.
    span: f32,
    x0: f32,
    /// How far in from each side the curtains fade out.
    edge: f32,
    /// 0 for a window as wide as the picture or wider, up to 1 for a phone
    /// held upright: how much the scene is recomposed for height.
    tall: f32,
    /// Rows of the sky buffer mirrored into the lake.
    band: u32,
    stars: u32,
    glints: u32,
    /// A phone held upright.
    compact: bool,
    /// Covered space at the top, right, bottom and left: the clock and
    /// notch, the home bar. The scene runs under it; text keeps out of it.
    safe: (f32, f32, f32, f32),
    /// The person's text size.
    text: f32,
}

impl Scene {
    fn new(w: f32, h: f32, safe: (f32, f32, f32, f32), text: f32) -> Scene {
        let (w, h) = (w.max(1.0), h.max(1.0));
        // A tall screen gets a little more sky: the curtains are the subject
        // and a phone has height to spare. Continuous in the window's shape,
        // so a window dragged taller never jumps.
        let tall = ((h / w - 1.0) / 0.8).clamp(0.0, 1.0);
        let horizon = h * (HORIZON / HEIGHT + 0.09 * tall);
        let k = horizon / HORIZON;
        let kw = (h - horizon) / (HEIGHT - HORIZON);
        // The field is as wide as the sky is, measured in the sky's own
        // height, so a curtain is the same shape on any window; a narrow
        // phone still shows half of it rather than one fold.
        let span = (w / (WIDTH * k)).max(0.5);
        let x0 = ((1.0 - span) * 0.5).max(0.0);
        // On the picture's own window the curtains fade before the sides; on
        // a narrow phone they run off the edge, as a sky does past a window.
        let edge = 0.18 * ((span - 0.5) / 0.5).clamp(0.05, 1.0);
        let area = (w * horizon) / (WIDTH * HORIZON);
        let stars = libm::roundf(150.0 * area).clamp(60.0, 420.0) as u32;
        let glints = libm::roundf(26.0 * w / WIDTH).clamp(10.0, 70.0) as u32;
        Scene {
            w,
            h,
            horizon,
            k,
            kw,
            span,
            x0,
            edge,
            tall,
            band: (BAND + libm::roundf(tall * 40.0) as u32).min(SKY_H),
            stars,
            glints,
            compact: w < COMPACT_W,
            safe,
            text: text.clamp(0.85, 1.6),
        }
    }
}

/// The title block: where AURORA's baseline starts, its size and tracking.
struct Title {
    x: f32,
    y: f32,
    size: f32,
    spacing: f32,
    sub: f32,
}

fn title_of(s: &Scene) -> Title {
    let (top, _, _, left) = s.safe;
    if s.compact {
        Title { x: left + 28.0, y: top + 58.0, size: 36.0, spacing: 6.0, sub: s.text * 14.0 }
    } else {
        Title { x: left + 52.0, y: top + 78.0, size: 44.0, spacing: 7.0, sub: s.text * 14.0 }
    }
}

/// The caption card: its box and its two lines' sizes and baselines.
struct Caption {
    card: gfx::Rect,
    first: f32,
    second: f32,
    first_y: f32,
    second_y: f32,
    text_x: f32,
}

fn caption_of(s: &Scene) -> Caption {
    let (_, right, bottom, _) = s.safe;
    let t = s.text;
    // The picture's card, or on a phone a larger one with type a thumb's
    // length away can read, over the home bar rather than under it.
    let (w, h, margin_r, margin_b, first, second) = if s.compact {
        (224.0 * t, 64.0 * t, 20.0, 20.0, 15.0 * t, 13.0 * t)
    } else {
        (198.0 * t, 54.0 * t, 52.0, 32.0, 13.0 * t, 11.5 * t)
    };
    let w = w.min(s.w - 40.0).max(0.0);
    let card = rect(s.w - right - margin_r - w, s.h - bottom - margin_b - h, w, h);
    Caption {
        card,
        first,
        second,
        first_y: card.y + h * (24.0 / 54.0),
        second_y: card.y + h * (41.0 / 54.0),
        text_x: card.x + (if s.compact { 40.0 } else { 38.0 }) * t,
    }
}

// ---------------------------------------------------------------------------
// The scene
// ---------------------------------------------------------------------------

/// Night sky behind everything: a vertical gradient from deep space blue down
/// to a faint warm haze at the horizon. From the top edge of the screen, so
/// a phone's clock sits on sky.
fn draw_sky(canvas: u64, s: &Scene) -> Result<(), gfx::GfxError> {
    canvas2d::linear_gradient_stops(
        canvas,
        rect(0.0, 0.0, s.w, s.horizon),
        90.0,
        &[
            gfx::GradientStop { offset: 0.0, color: color(0.016, 0.024, 0.075, 1.0) },
            gfx::GradientStop { offset: 0.55, color: color(0.031, 0.055, 0.14, 1.0) },
            gfx::GradientStop { offset: 1.0, color: color(0.055, 0.10, 0.20, 1.0) },
        ],
    )
}

/// A fixed star field that twinkles. Position comes from the hash so the sky
/// is the same every launch; only brightness moves.
fn draw_stars(canvas: u64, s: &Scene, t: f32) -> Result<(), gfx::GfxError> {
    for i in 0..s.stars {
        let x = hash01(i.wrapping_mul(3) + 1) * s.w;
        let y = hash01(i.wrapping_mul(7) + 2) * (s.horizon - 30.0 * s.k);

        // Stars thin out towards the horizon, as haze takes them.
        let height_fade = 1.0 - (y / s.horizon) * 0.65;

        let phase = hash01(i.wrapping_mul(11) + 3) * 6.283;
        let twinkle = 0.55 + 0.45 * libm::sinf(t * 1.7 + phase);
        let radius = 0.5 + hash01(i.wrapping_mul(13) + 4) * 1.3;
        let alpha = twinkle * height_fade * 0.9;

        canvas2d::fill_circle(canvas, point(x, y), radius, color(1.0, 0.98, 0.92, alpha))?;
    }
    Ok(())
}

/// A ridge line, drawn as a filled band of vertical slices. Two of these at
/// different darkness and height read instantly as depth.
fn draw_ridge(
    canvas: u64,
    s: &Scene,
    seed: u32,
    height: f32,
    roughness: f32,
    fill: gfx::Color,
    rim: gfx::Color,
) -> Result<(), gfx::GfxError> {
    // 3px slices: fine enough that the silhouette reads as a solid edge.
    let step = 3.0;
    // A tall screen keeps the hills low and close together, so the sky
    // stays the subject and the shore does not become one long slope.
    let height = height * s.k * (1.0 - 0.35 * s.tall);
    let reach = WIDTH * s.k * (1.0 - 0.45 * s.tall);
    let mut x = 0.0;
    while x < s.w {
        let n = fbm(x / reach * roughness, seed);
        let top = s.horizon - height * (0.45 + n * 0.85);
        // Fill only a shallow skirt below the crest, not all the way down to
        // the waterline: a ridge that fills every pixel beneath itself turns
        // the whole middle of the picture into one black slab.
        let base = s.horizon + 4.0;
        canvas2d::fill_rect(canvas, rect(x, top, step + 1.0, base - top), fill)?;
        // A lit crest: the aurora above is a light source, so the ridge line
        // catches it. Without this the near ridge is a black shape against a
        // near-black sky and the whole lower half reads as a void.
        canvas2d::fill_rect(canvas, rect(x, top, step + 1.0, 1.6), rim)?;
        x += step;
    }
    Ok(())
}

/// The lake: the aurora buffer drawn again upside down and dimmed, then
/// banded with horizontal ripples so it reads as water rather than a mirror.
/// It runs to the bottom edge, under a phone's home bar.
fn draw_water(
    canvas: u64,
    s: &Scene,
    sky: &[u8],
    mirrored: &mut [u8],
    t: f32,
) -> Result<(), gfx::GfxError> {
    let depth_h = s.h - s.horizon;
    let water = rect(0.0, s.horizon, s.w, depth_h);

    // The water body itself, darker than the sky it reflects.
    canvas2d::linear_gradient_stops(
        canvas,
        water,
        90.0,
        &[
            gfx::GradientStop { offset: 0.0, color: color(0.035, 0.075, 0.13, 1.0) },
            gfx::GradientStop { offset: 1.0, color: color(0.010, 0.020, 0.045, 1.0) },
        ],
    )?;

    // The reflection. Only the top of the sky buffer carries the curtains, so
    // mirroring the whole thing yields a faint smudge floating in the middle
    // of the lake. Take that band alone and flip it, so the brightest light
    // lands hard against the waterline where a real reflection starts.
    // The caller owns this buffer and reuses it. Allocating it here, once a
    // frame, is a needless megabyte of churn per second.
    let band = s.band;
    for row in 0..band {
        let source_row = band - 1 - row;
        // Fade out with depth, and lose the colour faster than the light --
        // water keeps brightness longer than hue.
        let fade = 1.0 - (row as f32 / band as f32) * 0.80;
        for col in 0..SKY_W {
            let from = ((source_row * SKY_W + col) * 4) as usize;
            let to = ((row * SKY_W + col) * 4) as usize;
            let (Some(src), Some(dst)) = (
                sky.get(from..from + 4).map(|s| [s[0], s[1], s[2], s[3]]),
                mirrored.get_mut(to..to + 4),
            ) else {
                continue;
            };
            dst[0] = (src[0] as f32 * 0.75) as u8;
            dst[1] = (src[1] as f32 * 0.80) as u8;
            dst[2] = src[2];
            dst[3] = (src[3] as f32 * 0.55 * fade) as u8;
        }
    }
    // The reflection starts exactly at the waterline and is compressed
    // vertically, the way a reflection foreshortens as it recedes. It is
    // never deeper than the sky it mirrors.
    let reflection_h = (depth_h * 0.78).min(s.horizon * 0.95);
    canvas2d::draw_pixels(
        canvas,
        rect(0.0, s.horizon, s.w, reflection_h),
        SKY_W,
        band,
        mirrored.get(..(SKY_W * band * 4) as usize).unwrap_or(mirrored),
    )?;

    // Ripples: translucent horizontal lines whose spacing opens up towards
    // the viewer, which is what sells a flat band as a receding surface.
    // Kept very faint -- at any real strength these read as scanlines across
    // the picture rather than as water.
    let mut i = 0u32;
    loop {
        let f = i as f32;
        let y = s.horizon + (f * f * 0.62 + f * 1.4) * s.kw;
        if y > s.h || i > 400 {
            break;
        }
        let sway = libm::sinf(t * 0.8 + f * 0.55) * 0.5 + 0.5;
        // Fade the ripples out towards the horizon so they do not cut across
        // the reflection's brightest part.
        let depth = ((y - s.horizon) / depth_h).min(1.0);
        let alpha = (0.012 + sway * 0.022) * depth;
        canvas2d::fill_rect(canvas, rect(0.0, y, s.w, 1.2), color(0.75, 0.92, 1.0, alpha))?;
        i += 1;
    }

    // Glints on the near water: a few bright specks riding the ripples, which
    // give the empty foreground something to hold the eye without competing
    // with the sky.
    let near = 30.0 * s.kw;
    for i in 0..s.glints {
        let gx = hash01(i.wrapping_mul(17) + 5) * s.w;
        let depth = hash01(i.wrapping_mul(23) + 6);
        let gy = s.horizon + near + depth * depth * (depth_h - near);
        let bob = libm::sinf(t * 1.1 + gx * 0.03 + depth * 5.0);
        let alpha = (0.10 + 0.16 * (bob * 0.5 + 0.5)) * (0.35 + depth * 0.65);
        // Glints stretch horizontally on water, so draw them wide and flat.
        let w = 5.0 + depth * 16.0;
        canvas2d::fill_round_rect(
            canvas,
            rect(gx - w * 0.5, gy, w, 1.6),
            radii(0.8),
            color(0.68, 0.94, 0.92, alpha),
        )?;
    }

    // A soft glow where sky meets water, hiding the seam.
    canvas2d::linear_gradient_stops(
        canvas,
        rect(0.0, s.horizon - 12.0, s.w, 26.0),
        90.0,
        &[
            gfx::GradientStop { offset: 0.0, color: color(0.35, 0.85, 0.70, 0.0) },
            gfx::GradientStop { offset: 0.5, color: color(0.40, 0.90, 0.75, 0.14) },
            gfx::GradientStop { offset: 1.0, color: color(0.35, 0.85, 0.70, 0.0) },
        ],
    )?;
    Ok(())
}

/// The title, and a caption pill. Deliberately restrained: the scene is the
/// subject, the type just has to look deliberate.
fn draw_title(canvas: u64, s: &Scene, t: f32) -> Result<(), gfx::GfxError> {
    // A breath on the title's glow ties it to the motion behind it.
    let breath = 0.5 + 0.5 * libm::sinf(t * 0.45);
    let title = title_of(s);

    canvas2d::radial_gradient(
        canvas,
        point(title.x + 28.0, title.y - 10.0),
        150.0,
        color(0.25, 0.95, 0.75, 0.10 + breath * 0.06),
        color(0.25, 0.95, 0.75, 0.0),
    )?;

    canvas2d::draw_text_styled(
        canvas,
        "AURORA",
        point(title.x, title.y),
        title.size,
        color(0.96, 0.99, 1.0, 0.96),
        style(700, title.spacing),
    )?;

    canvas2d::draw_text_styled(
        canvas,
        "68\u{00B0} 21' N  \u{2014}  live",
        point(title.x + 2.0, title.y + 26.0 * s.text),
        title.sub,
        color(0.62, 0.80, 0.88, 0.85),
        style(500, 2.4),
    )?;

    // A small glass caption in the corner, so the frame has a second focal
    // point and the composition is not all weight on the left.
    let c = caption_of(s);
    let card = c.card;
    let r = radii(14.0);
    canvas2d::drop_shadow_round_rect(
        canvas,
        rect(card.x, card.y + 5.0, card.width, card.height),
        r,
        16.0,
        color(0.0, 0.0, 0.0, 0.40),
    )?;
    canvas2d::fill_round_rect(canvas, card, r, color(1.0, 1.0, 1.0, 0.06))?;
    canvas2d::stroke_round_rect(canvas, card, r, 1.0, color(1.0, 1.0, 1.0, 0.13))?;

    // A live dot that pulses with the same breath.
    canvas2d::fill_circle(
        canvas,
        point(card.x + 22.0 * s.text, card.y + card.height * 0.5),
        4.0 * s.text,
        color(0.35, 1.0, 0.70, 0.55 + breath * 0.45),
    )?;
    canvas2d::draw_text_styled(
        canvas,
        "Kp 7 \u{2014} strong",
        point(c.text_x, c.first_y),
        c.first,
        color(0.92, 0.97, 1.0, 0.92),
        style(600, 0.0),
    )?;
    canvas2d::draw_text_styled(
        canvas,
        "visible overhead",
        point(c.text_x, c.second_y),
        c.second,
        color(0.60, 0.76, 0.85, 0.85),
        style(400, 0.0),
    )?;
    Ok(())
}

/// What a screen reader says the picture shows: the title, the place, and
/// the caption, each where it is drawn. Sent once per layout.
fn say(win: u64, s: &Scene) {
    let title = title_of(s);
    let c = caption_of(s);
    let mut said = Said::new();
    said.image(
        LRect::new(0.0, 0.0, s.w, s.h),
        "Northern lights over a mountain lake at night",
    );
    said.heading(
        LRect::new(title.x, title.y - title.size, title.size * 5.0, title.size * 1.2),
        "Aurora",
    );
    said.text(
        LRect::new(title.x, title.y + 6.0, title.size * 5.0, title.sub * 1.6),
        "68 degrees 21 minutes north, live",
    );
    said.text(
        LRect::new(c.card.x, c.card.y, c.card.width, c.card.height),
        "Kp 7, strong, visible overhead",
    );
    said.send(win);
}

/// One whole frame. `t` is seconds since launch. Both buffers are owned by
/// the caller and reused, so a frame allocates nothing.
fn draw(
    canvas: u64,
    s: &Scene,
    sky: &mut [u8],
    mirrored: &mut [u8],
    t: f32,
) -> Result<(), gfx::GfxError> {
    draw_sky(canvas, s)?;
    draw_stars(canvas, s, t)?;

    // The aurora, computed then composited over the stars.
    render_aurora(sky, t, s);
    canvas2d::draw_pixels(canvas, rect(0.0, 0.0, s.w, s.horizon), SKY_W, SKY_H, sky)?;

    // Ridges: the far one hazier and taller, the near one near-black. The
    // gap in value between them is what makes the distance read, and each
    // catches a little of the light above it along its crest.
    draw_ridge(
        canvas,
        s,
        41,
        70.0,
        3.0,
        color(0.075, 0.115, 0.20, 1.0),
        color(0.34, 0.72, 0.72, 0.30),
    )?;
    draw_ridge(
        canvas,
        s,
        67,
        44.0,
        5.0,
        color(0.020, 0.034, 0.062, 1.0),
        color(0.26, 0.58, 0.62, 0.22),
    )?;

    draw_water(canvas, s, sky, mirrored, t)?;

    // A vignette along the bottom edge: it settles the foreground and keeps
    // the caption legible over whatever the water is doing behind it.
    let fall = 150.0 * s.kw;
    canvas2d::linear_gradient_stops(
        canvas,
        rect(0.0, s.h - fall, s.w, fall),
        90.0,
        &[
            gfx::GradientStop { offset: 0.0, color: color(0.004, 0.008, 0.020, 0.0) },
            gfx::GradientStop { offset: 1.0, color: color(0.004, 0.008, 0.020, 0.75) },
        ],
    )?;

    draw_title(canvas, s, t)?;

    canvas2d::present(canvas)
}

/// The scene for the canvas as it is now, on the screen it is on now.
fn measure(canvas: u64, win: u64) -> Scene {
    let size = canvas2d::canvas_size(canvas).unwrap_or(gfx::Size {
        width: WIDTH,
        height: HEIGHT,
    });
    let screen = Screen::of(win);
    Scene::new(size.width, size.height, screen.safe, screen.look.text_scale)
}

fn out(line: &str) {
    let stdout = stdio::stdout();
    let _ = stdout.write(line.as_bytes());
    let _ = stdout.write(b"\n");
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
        let quick = raw.split_whitespace().any(|word| word == "quick");

        let win = match window::create(
            "Aurora",
            types::WindowSize {
                width: WIDTH as u32,
                height: HEIGHT as u32,
            },
        ) {
            Ok(win) => win,
            Err(_) => {
                out("window:no");
                return 1;
            }
        };
        if tree::set_root(win, &node(ROOT_ID, None, types::WidgetKind::Stack)).is_err() {
            out("tree:no");
            return 1;
        }
        let _ = tree::upsert_node(win, &node(CANVAS_ID, Some(ROOT_ID), types::WidgetKind::Canvas));
        let _ = window::show(win);

        let canvas = match canvas2d::bind(win, CANVAS_ID) {
            Ok(canvas) => canvas,
            Err(_) => {
                out("bind:no");
                return 1;
            }
        };
        // Laid out from the canvas the app really has, and again whenever
        // the window changes: a phone turned, a desktop window dragged.
        let mut scene = measure(canvas, win);
        say(win, &scene);

        // One buffer, reused every frame. Allocating this per frame is how an
        // otherwise fine animation turns into a stutter.
        let mut sky: Vec<u8> = vec![0u8; (SKY_W * SKY_H * 4) as usize];
        let mut mirrored: Vec<u8> = vec![0u8; (SKY_W * SKY_H * 4) as usize];

        let started = clock::monotonic_nanos();
        let mut frames: u32 = 0;

        // When the next frame is due. Pacing against the clock rather than
        // drawing on every wake is what keeps this at a steady frame rate
        // instead of pinning a core: `request_redraw` puts an event in the
        // queue, so a bare `wait` returns immediately and the loop spins as
        // fast as the machine allows.
        const FRAME_NANOS: u64 = 1_000_000_000 / 60;
        let mut next_frame = clock::monotonic_nanos();

        loop {
            let now = clock::monotonic_nanos();
            let t = if quick {
                frames as f32 / 30.0
            } else {
                now.saturating_sub(started) as f32 / 1_000_000_000.0
            };

            if draw(canvas, &scene, &mut sky, &mut mirrored, t).is_err() {
                out("draw:no");
                return 1;
            }
            frames += 1;

            if quick {
                if frames >= QUICK_FRAMES {
                    break;
                }
                continue;
            }

            // Deliberately no `request-redraw` here. This loop already draws
            // and presents every frame on its own schedule, and asking for a
            // redraw posts an event that comes straight back -- so the queue
            // is never empty, every `wait` returns instantly, and the app
            // pins a core while looking idle. Pacing below is what drives the
            // animation instead.

            // Schedule the next frame, and skip ahead if we fell behind so a
            // slow patch cannot build a backlog of owed frames.
            next_frame = next_frame.saturating_add(FRAME_NANOS);
            let after_draw = clock::monotonic_nanos();
            if next_frame < after_draw {
                next_frame = after_draw;
            }

            // Spend the rest of the frame waiting on events rather than
            // burning it. Drain whatever arrives, then block again until the
            // frame is actually due.
            let mut closing = false;
            let mut changed = false;
            loop {
                let now = clock::monotonic_nanos();
                let remaining = next_frame.saturating_sub(now);
                if remaining == 0 {
                    break;
                }
                let millis = (remaining / 1_000_000) as u32;
                match events::wait(Some(millis.max(1))) {
                    Some(types::Event::CloseRequested(_)) => {
                        closing = true;
                        break;
                    }
                    Some(types::Event::Resized(_)) | Some(types::Event::ThemeChanged(_)) => {
                        changed = true;
                    }
                    Some(_) | None => {}
                }
            }
            if closing {
                break;
            }
            // The canvas is asked every frame as well as on the event: a
            // host may grow the canvas a frame after it says the window did.
            let size = canvas2d::canvas_size(canvas).ok();
            if changed || size.is_some_and(|z| z.width != scene.w || z.height != scene.h) {
                let next = measure(canvas, win);
                if next != scene {
                    scene = next;
                    say(win, &scene);
                }
            }
        }

        out("curtains:3");
        out("aurora:live");
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
