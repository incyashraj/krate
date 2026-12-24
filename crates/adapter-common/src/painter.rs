//! Shared CPU painter for the drawn-widget fallback.
//!
//! Both winit backends (Linux and Windows) present the same pixels: they
//! acquire a framebuffer from softbuffer and hand it here. Keeping the
//! painting in one place means the renderer slice (vello + real
//! typography) swaps a single implementation, not one per platform.
//!
//! Pixel format is 0xAARRGGBB in a row-major `&mut [u32]`, matching what
//! softbuffer presents on both hosts.

use crate::drawtext;
use crate::ui::{ImagePixels, WidgetId, WidgetKind, WidgetPlacement};

/// Widget palette for the drawn pass (0xAARRGGBB).
pub const COLOR_BACKGROUND: u32 = 0xFFF2F2F2;
/// Behind a picture: darker than the window so a letterboxed photo reads as
/// framed rather than as a gap in the layout.
pub const COLOR_IMAGE_BACKDROP: u32 = 0xFF1E1E1E;
pub const COLOR_BUTTON: u32 = 0xFF3B82F6;
pub const COLOR_BUTTON_HOVER: u32 = 0xFF5C93F8;
pub const COLOR_BUTTON_PRESSED: u32 = 0xFF2563EB;
pub const COLOR_BUTTON_LABEL: u32 = 0xFFFFFFFF;
pub const COLOR_FIELD_FILL: u32 = 0xFFFFFFFF;
pub const COLOR_TRACK: u32 = 0xFFD1D5DB;
pub const COLOR_KNOB: u32 = 0xFFFFFFFF;
pub const COLOR_FIELD_BORDER: u32 = 0xFF9CA3AF;
pub const COLOR_FIELD_TEXT: u32 = 0xFF1F2937;
pub const COLOR_TEXT: u32 = 0xFF111827;
/// Fill behind the selected row of a selectable container. A tinted
/// wash of the button blue, so selection reads as the same accent
/// without competing with a real button for attention.
pub const COLOR_SELECTION: u32 = 0xFFBFD8FD;

/// Krate's widget colours for the person's look (IC-925): the light palette
/// above, or its dark counterpart when the system is dark. An app's own box
/// and text colours are its own and are drawn as given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub background: u32,
    pub button: u32,
    pub button_hover: u32,
    pub button_pressed: u32,
    pub button_label: u32,
    pub field_fill: u32,
    pub track: u32,
    pub knob: u32,
    pub field_border: u32,
    pub field_text: u32,
    pub text: u32,
    pub selection: u32,
}

/// The widget colours to draw in now.
pub fn theme() -> Theme {
    theme_for(crate::ui::widget_look())
}

/// The widget colours for a look.
pub fn theme_for(look: crate::ui::Appearance) -> Theme {
    match (look.dark, look.high_contrast) {
        (false, contrast) => Theme {
            background: COLOR_BACKGROUND,
            button: if contrast { 0xFF1D4ED8 } else { COLOR_BUTTON },
            button_hover: COLOR_BUTTON_HOVER,
            button_pressed: COLOR_BUTTON_PRESSED,
            button_label: COLOR_BUTTON_LABEL,
            field_fill: COLOR_FIELD_FILL,
            track: COLOR_TRACK,
            knob: COLOR_KNOB,
            field_border: if contrast {
                0xFF4B5563
            } else {
                COLOR_FIELD_BORDER
            },
            field_text: COLOR_FIELD_TEXT,
            text: COLOR_TEXT,
            selection: COLOR_SELECTION,
        },
        (true, contrast) => Theme {
            background: 0xFF121214,
            button: COLOR_BUTTON,
            button_hover: COLOR_BUTTON_HOVER,
            button_pressed: COLOR_BUTTON_PRESSED,
            button_label: COLOR_BUTTON_LABEL,
            field_fill: 0xFF1E1E22,
            track: 0xFF3A3A41,
            knob: 0xFFE5E7EB,
            field_border: if contrast { 0xFFB0B4BC } else { 0xFF52525B },
            field_text: 0xFFE5E7EB,
            text: 0xFFF3F4F6,
            selection: 0xFF1E3A5F,
        },
    }
}

/// Transient pointer state a backend reports so widgets can render
/// hover and pressed feedback. Purely visual: event routing is separate.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PaintInteraction {
    /// Widget currently under the cursor, if any.
    pub hovered: Option<WidgetId>,
    /// Widget the primary button is currently held down on, if any.
    pub pressed: Option<WidgetId>,
}

/// Whether this placement needs painting at all.
///
/// A widget is painted when its KIND draws something -- a button, a field, a
/// label -- or when the app gave it a BOX to draw. Containers draw nothing by
/// themselves, which is why `stack`, `grid` and `scroll` are absent from
/// `drawn_kind`; but a stack the app gave a background and a corner radius is
/// a card, and it has to be filled before its children are drawn over it.
///
/// Separate from `drawn_kind` rather than folded into it, because
/// `drawn_kind` answers a question about the KIND and is read that way by the
/// widget-parity checker and by three winit hosts. This one is about a
/// specific placement.
pub fn paints_placement(placement: &crate::ui::WidgetPlacement) -> bool {
    drawn_kind(placement.kind)
        || placement
            .r#box
            .map(|b| b.paints_anything())
            .unwrap_or(false)
}

/// Whether the drawn-fallback painters can render this widget kind.
/// The winit hosts use this to filter placements, so painting support
/// and placement filtering can never drift apart again.
pub fn drawn_kind(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Button
            | WidgetKind::TextField
            | WidgetKind::TextArea
            | WidgetKind::Text
            | WidgetKind::Checkbox
            | WidgetKind::Radio
            | WidgetKind::Switch
            | WidgetKind::Slider
            | WidgetKind::Progress
            | WidgetKind::ListView
            | WidgetKind::TreeView
            | WidgetKind::Image
            // Canvas joined when gfx.canvas2d became real: its pixels arrive
            // exactly like an image widget's, drawn beneath any children the
            // canvas positions.
            | WidgetKind::Canvas
    )
}

/// Draw a picture into a rect, scaled to fit and centred.
///
/// Fit rather than fill: a photograph stretched to the widget's aspect ratio
/// is visibly wrong, and cropping to fill hides part of what somebody asked to
/// see. The letterbox is the honest option.
///
/// Nearest-neighbour sampling. A smooth filter would look better on a
/// downscaled photo and would also be the third pixel-processing loop to
/// maintain; this one is correct and small, and every host gets the same
/// output because they all call it.
pub fn draw_image(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    rect: (f32, f32, f32, f32),
    image: &ImagePixels,
    clip: Option<(f32, f32, f32, f32)>,
) {
    let (rx, ry, rw, rh) = rect;
    if rw <= 0.0 || rh <= 0.0 || image.width == 0 || image.height == 0 {
        return;
    }

    // Fit inside, preserving the picture's own proportions.
    let scale = (rw / image.width as f32).min(rh / image.height as f32);
    let draw_w = image.width as f32 * scale;
    let draw_h = image.height as f32 * scale;
    let ox = rx + (rw - draw_w) / 2.0;
    let oy = ry + (rh - draw_h) / 2.0;

    // The identity case: a source already rendered at exactly the
    // destination's size, landing on whole pixels, fully opaque -- which is
    // precisely what a full-window canvas placement is on a HiDPI host.
    // Bilinear-sampling 3 million pixels that need no sampling was the
    // single largest cost in the phone frame budget; a straight row copy is
    // the whole job.
    // Identity within float dust: a 2.625x display times a rounded logical
    // size lands at scale 1.000004, and a strict equality sent 2.6 million
    // pixels through bilinear for nothing (the Android player painted at 8
    // frames a second because of exactly that). Within half a pixel of
    // identity, snapping IS the honest interpretation.
    let near_identity = (scale - 1.0).abs() < 2e-3
        && (draw_w - image.width as f32).abs() < 1.0
        && (draw_h - image.height as f32).abs() < 1.0;
    if near_identity
        && clip.is_none()
        && image.rgba.len() == image.width as usize * image.height as usize * 4
    {
        let dst_x = ox.round() as i64;
        let dst_y = oy.round() as i64;
        let mut all_opaque = true;
        'rows: for sy in 0..image.height as i64 {
            let ty = dst_y + sy;
            if ty < 0 || ty >= height as i64 {
                continue;
            }
            for sx in 0..image.width as i64 {
                let tx = dst_x + sx;
                if tx < 0 || tx >= width as i64 {
                    continue;
                }
                let si = ((sy * image.width as i64 + sx) * 4) as usize;
                let a = image.rgba[si + 3];
                if a != 255 {
                    // Fall back to the sampling path for translucent
                    // sources rather than half-blending here.
                    all_opaque = false;
                    break 'rows;
                }
                let px = 0xFF00_0000u32
                    | (u32::from(image.rgba[si]) << 16)
                    | (u32::from(image.rgba[si + 1]) << 8)
                    | u32::from(image.rgba[si + 2]);
                buffer[(ty as usize) * width as usize + tx as usize] = px;
            }
        }
        if all_opaque {
            return;
        }
    }

    // Clamp to the buffer and to any scroll clip before touching a pixel, so
    // the sampling loop never has to bounds-check.
    // Both edges clamped to the buffer, top edge included. A hostile rect
    // whose position is finite but enormous would otherwise put x0 past width
    // while x1 pinned to width, and the guard below would save the range but
    // an intermediate index could still fall outside -- clamp the near edge
    // too so every pixel the loop visits exists.
    let mut x0 = ox.max(0.0).min(width as f32);
    let mut y0 = oy.max(0.0).min(height as f32);
    let mut x1 = (ox + draw_w).max(0.0).min(width as f32);
    let mut y1 = (oy + draw_h).max(0.0).min(height as f32);
    if let Some((cx, cy, cw, ch)) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw);
        y1 = y1.min(cy + ch);
    }
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let (x0, y0, x1, y1) = (x0 as u32, y0 as u32, x1 as u32, y1 as u32);

    // The opaque fast path: a game canvas or a photo has no translucent
    // pixels, so no blending is ever needed -- and nearest-neighbour
    // scaling means many destination rows sample the SAME source row.
    // Scale each unique source row once into a packed row, then memcpy it
    // to every destination row that maps to it. On the profile that
    // motivated this, the per-pixel loop below was ~a third of the whole
    // frame; this path replaces it with row copies.
    if image.rgba.chunks_exact(4).all(|px| px[3] == 255) {
        let row_len = (x1 - x0) as usize;
        let sx_offsets: Vec<usize> = (x0..x1)
            .map(|px| {
                let sx = (((px as f32 - ox) / scale) as u32).min(image.width - 1);
                sx as usize * 4
            })
            .collect();
        let mut packed: Vec<u32> = vec![0; row_len];
        let mut packed_sy = u32::MAX;
        for py in y0..y1 {
            let sy = (((py as f32 - oy) / scale) as u32).min(image.height - 1);
            if sy != packed_sy {
                let src_row = sy as usize * image.width as usize * 4;
                for (slot, offset) in packed.iter_mut().zip(&sx_offsets) {
                    let i = src_row + offset;
                    *slot = 0xFF00_0000
                        | (u32::from(image.rgba[i]) << 16)
                        | (u32::from(image.rgba[i + 1]) << 8)
                        | u32::from(image.rgba[i + 2]);
                }
                packed_sy = sy;
            }
            let dst = py as usize * width as usize + x0 as usize;
            buffer[dst..dst + row_len].copy_from_slice(&packed);
        }
        return;
    }

    for py in y0..y1 {
        // Which source row this destination row samples.
        let sy = (((py as f32 - oy) / scale) as u32).min(image.height - 1);
        let src_row = sy as usize * image.width as usize * 4;
        let dst_row = py as usize * width as usize;
        for px in x0..x1 {
            let sx = (((px as f32 - ox) / scale) as u32).min(image.width - 1);
            let i = src_row + sx as usize * 4;
            let (r, g, b, a) = (
                image.rgba[i] as u32,
                image.rgba[i + 1] as u32,
                image.rgba[i + 2] as u32,
                image.rgba[i + 3] as u32,
            );
            let dst = dst_row + px as usize;
            buffer[dst] = if a == 255 {
                0xFF00_0000 | (r << 16) | (g << 8) | b
            } else {
                // Blend over what is already there, so a transparent PNG shows
                // the window behind it rather than a black box.
                let under = buffer[dst];
                let blend = |s: u32, d: u32| ((s * a + d * (255 - a)) / 255) & 0xFF;
                0xFF00_0000
                    | (blend(r, (under >> 16) & 0xFF) << 16)
                    | (blend(g, (under >> 8) & 0xFF) << 8)
                    | blend(b, under & 0xFF)
            };
        }
    }
}

/// Resolve the fill color for a button under the given interaction.
pub fn button_fill_color(widget: WidgetId, interaction: PaintInteraction) -> u32 {
    if interaction.pressed == Some(widget) {
        theme().button_pressed
    } else if interaction.hovered == Some(widget) {
        theme().button_hover
    } else {
        theme().button
    }
}

/// A translucent wash showing hover or press on a button the APP coloured.
///
/// The host's own button swaps its whole fill between three blues, which
/// cannot work when the fill is the app's: the feedback would replace the
/// colour the app asked for. A wash over whatever is there keeps the app's
/// colour and still answers the pointer.
///
/// White to lighten on hover, black to darken on press, both at low alpha, so
/// it reads the same way on a light fill and a dark one.
pub fn button_interaction_wash(widget: WidgetId, interaction: PaintInteraction) -> Option<u32> {
    if interaction.pressed == Some(widget) {
        Some(0x30000000)
    } else if interaction.hovered == Some(widget) {
        Some(0x20FFFFFF)
    } else {
        None
    }
}

/// Topmost interactive widget (buttons for now) containing the logical
/// point, honoring paint order: later placements draw on top.
pub fn topmost_interactive_at(placements: &[WidgetPlacement], x: f32, y: f32) -> Option<WidgetId> {
    placements
        .iter()
        .rev()
        .find(|placement| {
            placement.kind == WidgetKind::Button
                && x >= placement.x
                && y >= placement.y
                && x < placement.x + placement.width
                && y < placement.y + placement.height
        })
        .map(|placement| placement.widget)
}

/// Intersect two logical rectangles; None when they do not overlap.
pub fn intersect_rects(
    a: (f32, f32, f32, f32),
    b: (f32, f32, f32, f32),
) -> Option<(f32, f32, f32, f32)> {
    let x0 = a.0.max(b.0);
    let y0 = a.1.max(b.1);
    let x1 = (a.0 + a.2).min(b.0 + b.2);
    let y1 = (a.1 + a.3).min(b.1 + b.3);
    if x1 > x0 && y1 > y0 {
        Some((x0, y0, x1 - x0, y1 - y0))
    } else {
        None
    }
}

/// Fill an axis-aligned rectangle, clipped to the buffer bounds.
pub fn fill_rect(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    rect: (f32, f32, f32, f32),
    color: u32,
) {
    let (x, y, w, h) = rect;
    // Clamp both edges to the buffer. The left edge was clamped only at zero,
    // so a hostile x of 1e30 saturated x0 to u32::MAX while x1 stayed at
    // `width`, producing start > end and a slice-index panic -- a guest could
    // crash the host with one fill_rect. A NaN edge becomes 0 through `as`,
    // which is harmless. Both edges now sit inside the buffer, and the range
    // is skipped entirely if it comes out empty.
    let x0 = (x.max(0.0) as u32).min(width);
    let y0 = (y.max(0.0) as u32).min(height);
    let x1 = ((x + w).max(0.0) as u32).min(width);
    let y1 = ((y + h).max(0.0) as u32).min(height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    // Opaque fills overwrite (the fast path every solid UI element uses).
    // Translucent fills alpha-blend source-over onto what is already there --
    // this is what makes glows, soft edges, and layered light possible instead
    // of the last-drawn color simply winning. The branch is on the source
    // alpha, so nothing that passes a fully opaque color changes behavior.
    let src_a = color >> 24;
    for row in y0..y1 {
        let start = (row * width + x0) as usize;
        let end = (row * width + x1) as usize;
        // Bounded by construction now, but a defensive check keeps a future
        // edit to the arithmetic above from reintroducing an out-of-bounds
        // slice: index the buffer only where it exists.
        if let Some(span) = buffer.get_mut(start..end) {
            if src_a >= 255 {
                for pixel in span {
                    *pixel = color;
                }
            } else if src_a > 0 {
                for pixel in span {
                    *pixel = blend_over(color, *pixel);
                }
            }
            // src_a == 0 is fully transparent: draw nothing.
        }
    }
}

/// Composite a straight-alpha `src` over an opaque `dst`, both `0xAARRGGBB`.
///
/// Standard source-over: `out = src * a + dst * (1 - a)` per channel, with the
/// result kept opaque (canvas pixels are always opaque; alpha is only a draw
/// weight). Integer math, rounded, so a stack of translucent layers builds up
/// smoothly the way a real compositor blends them.
#[inline]
pub fn blend_over(src: u32, dst: u32) -> u32 {
    let a = (src >> 24) & 0xFF;
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return src | 0xFF00_0000;
    }
    let inv = 255 - a;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    // +127 for rounding on the /255.
    let r = (sr * a + dr * inv + 127) / 255;
    let g = (sg * a + dg * inv + 127) / 255;
    let b = (sb * a + db * inv + 127) / 255;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

/// Paint the lowered widget placements into a framebuffer.
///
/// `scale` is the window's device scale factor; placements arrive in
/// logical coordinates and are painted in physical pixels. With the
/// `vector-text` feature the frame renders through vello with
/// antialiased parley text, falling back to the bitmap painter when the
/// host has no usable fonts or `KRATE_BITMAP_TEXT` is set.
pub fn paint_placements(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    scale: f32,
    placements: &[WidgetPlacement],
    interaction: PaintInteraction,
) {
    #[cfg(feature = "vector-text")]
    if std::env::var_os("KRATE_BITMAP_TEXT").is_none()
        && crate::vector_text::try_paint_placements(
            buffer,
            width,
            height,
            scale,
            placements,
            interaction,
        )
    {
        return;
    }
    paint_placements_bitmap(buffer, width, height, scale, placements, interaction);
}

/// [`paint_placements`], with the canvas widgets in `holes` left transparent
/// for a surface drawn beneath the frame (a browser tab's WebGPU canvas):
/// see `vector_text::try_paint_placements_with_holes`. The bitmap painter
/// has no holes; a host that needs them builds with `vector-text`.
#[cfg(feature = "vector-text")]
pub fn paint_placements_with_holes(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    scale: f32,
    placements: &[WidgetPlacement],
    interaction: PaintInteraction,
    holes: &[crate::ui::WidgetId],
) {
    if holes.is_empty() {
        return paint_placements(buffer, width, height, scale, placements, interaction);
    }
    if !crate::vector_text::try_paint_placements_with_holes(
        buffer,
        width,
        height,
        scale,
        placements,
        interaction,
        holes,
    ) {
        paint_placements_bitmap(buffer, width, height, scale, placements, interaction);
    }
}

/// The zero-dependency painter: flat fills plus 5x7 bitmap-font labels.
pub fn paint_placements_bitmap(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    scale: f32,
    placements: &[WidgetPlacement],
    interaction: PaintInteraction,
) {
    buffer.fill(theme().background);
    let text_scale = (scale.round() as u32).max(1);
    for placement in placements {
        let (px, py) = (placement.x * scale, placement.y * scale);
        let (pw, ph) = (placement.width * scale, placement.height * scale);
        // Scroll clipping: skip fully-hidden widgets; for the rest the
        // fills intersect the clip and labels render only when their own
        // rect fits inside it (partial text rows wait for vello clip
        // layers).
        let clip_px = placement
            .clip
            .map(|(cx, cy, cw, ch)| (cx * scale, cy * scale, cw * scale, ch * scale));
        if let Some(clip) = clip_px {
            if intersect_rects((px, py, pw, ph), clip).is_none() {
                continue;
            }
        }
        let clip_fill = |rect: (f32, f32, f32, f32)| match clip_px {
            Some(clip) => intersect_rects(rect, clip),
            None => Some(rect),
        };
        let label_visible = clip_px
            .map(|clip| intersect_rects((px, py, pw, ph), clip) == Some((px, py, pw, ph)))
            .unwrap_or(true);
        let label = placement.label.as_deref().unwrap_or("");
        let label = if label_visible { label } else { "" };
        let th = drawtext::text_height(text_scale) as f32;
        match placement.kind {
            WidgetKind::Button => {
                let fill = button_fill_color(placement.widget, interaction);
                if let Some(clipped) = clip_fill((px, py, pw, ph)) {
                    fill_rect(buffer, width, height, clipped, fill)
                };
                let tw = drawtext::text_width(label, text_scale) as f32;
                drawtext::draw_text(
                    buffer,
                    width,
                    height,
                    ((px + (pw - tw) / 2.0) as i32, (py + (ph - th) / 2.0) as i32),
                    text_scale,
                    theme().button_label,
                    label,
                );
            }
            WidgetKind::TextField => {
                if let Some(clipped) = clip_fill((px, py, pw, ph)) {
                    fill_rect(buffer, width, height, clipped, theme().field_border)
                };
                if let Some(clipped) = clip_fill((
                    px + 1.0 * scale,
                    py + 1.0 * scale,
                    (pw - 2.0 * scale).max(0.0),
                    (ph - 2.0 * scale).max(0.0),
                )) {
                    fill_rect(buffer, width, height, clipped, theme().field_fill)
                };
                drawtext::draw_text(
                    buffer,
                    width,
                    height,
                    ((px + 4.0 * scale) as i32, (py + (ph - th) / 2.0) as i32),
                    text_scale,
                    theme().field_text,
                    label,
                );
                if let Some((start, end)) = placement.composing {
                    let cell = drawtext::text_width("x", text_scale).max(1) as f32;
                    let chars = |to: u32| {
                        label[..crate::composition::char_floor(label, to as usize)]
                            .chars()
                            .count() as f32
                    };
                    let rule = (
                        px + 4.0 * scale + chars(start) * cell,
                        py + (ph + th) / 2.0,
                        (chars(end) - chars(start)) * cell,
                        scale.max(1.0),
                    );
                    if let Some(clipped) = clip_fill(rule) {
                        fill_rect(buffer, width, height, clipped, theme().field_text)
                    };
                }
            }
            WidgetKind::TextArea => {
                if let Some(clipped) = clip_fill((px, py, pw, ph)) {
                    fill_rect(buffer, width, height, clipped, theme().field_border)
                };
                if let Some(clipped) = clip_fill((
                    px + 1.0 * scale,
                    py + 1.0 * scale,
                    (pw - 2.0 * scale).max(0.0),
                    (ph - 2.0 * scale).max(0.0),
                )) {
                    fill_rect(buffer, width, height, clipped, theme().field_fill)
                };
                // The bitmap font is a fixed cell, so wrapping is arithmetic
                // rather than shaping: how many glyphs fit across the inner
                // width. Lines fill downward from the top, like a note.
                let inset = 4.0 * scale;
                let cell = drawtext::text_width("x", text_scale).max(1) as f32;
                let per_line = (((pw - inset * 2.0) / cell).floor() as usize).max(1);
                let line_h = th + 2.0 * scale;
                let origin_x = px + inset;
                let origin_y = py + inset;

                // Selection and caret ride on the same fixed-cell grid the text
                // wraps on, so an offset in characters maps straight to a cell.
                // The app reports byte offsets; a character is one cell however
                // many bytes it takes. Paint the selection wash first so the
                // glyphs land on top of it.
                let chars = |to: u32| {
                    label[..crate::composition::char_floor(label, to as usize)]
                        .chars()
                        .count()
                };
                if let Some((start, end)) = placement.composing {
                    for offset in chars(start)..chars(end) {
                        let row = offset / per_line;
                        let rule = (
                            origin_x + (offset - row * per_line) as f32 * cell,
                            origin_y + row as f32 * line_h + th,
                            cell,
                            scale.max(1.0),
                        );
                        if let Some(clipped) = clip_fill(rule) {
                            fill_rect(buffer, width, height, clipped, theme().field_text)
                        };
                    }
                }
                if let Some((cursor, anchor)) = placement.text_cursor {
                    let cursor = chars(cursor);
                    let anchor = chars(anchor);
                    let (sel_start, sel_end) = (cursor.min(anchor), cursor.max(anchor));

                    let cell_rect = |offset: usize| -> (f32, f32) {
                        let row = offset / per_line;
                        let col = offset - row * per_line;
                        (origin_x + col as f32 * cell, origin_y + row as f32 * line_h)
                    };

                    // A wash cell per selected character keeps wrapping exact
                    // without a per-row span calculation.
                    let mut offset = sel_start;
                    while offset < sel_end {
                        let (cx, cy) = cell_rect(offset);
                        if let Some(clipped) = clip_fill((cx, cy, cell, th)) {
                            fill_rect(buffer, width, height, clipped, theme().selection)
                        };
                        offset += 1;
                    }

                    // The caret is a thin bar at the cursor cell's left edge.
                    let (caret_x, caret_y) = cell_rect(cursor);
                    let caret_w = (scale).max(1.0);
                    if let Some(clipped) = clip_fill((caret_x, caret_y, caret_w, th)) {
                        fill_rect(buffer, width, height, clipped, theme().field_text)
                    };
                }

                let mut line_y = origin_y;
                let mut rest = label;
                while !rest.is_empty() && line_y + th <= py + ph - inset {
                    let take = rest.chars().count().min(per_line);
                    let split = rest
                        .char_indices()
                        .nth(take)
                        .map(|(index, _)| index)
                        .unwrap_or(rest.len());
                    let (line, remainder) = rest.split_at(split);
                    drawtext::draw_text(
                        buffer,
                        width,
                        height,
                        ((origin_x) as i32, line_y as i32),
                        text_scale,
                        theme().field_text,
                        line,
                    );
                    rest = remainder;
                    line_y += line_h;
                }
            }
            WidgetKind::Image | WidgetKind::Canvas => {
                // An image widget with no picture yet -- a viewer before a
                // file is chosen -- draws its dark frame rather than leaving
                // whatever was behind it on screen. A canvas is different: it
                // doubled as a plain layout container long before gfx.canvas2d
                // existed, so an undrawn canvas must stay invisible or every
                // app that positions children with one grows a dark slab.
                let backdrop = placement.kind == WidgetKind::Image || placement.pixels.is_some();
                if backdrop {
                    if let Some(clipped) = clip_fill((px, py, pw, ph)) {
                        fill_rect(buffer, width, height, clipped, COLOR_IMAGE_BACKDROP)
                    }
                }
                if let Some(image) = placement.pixels.as_deref() {
                    draw_image(buffer, width, height, (px, py, pw, ph), image, clip_px);
                }
            }
            WidgetKind::Text => {
                drawtext::draw_text(
                    buffer,
                    width,
                    height,
                    (px as i32, (py + (ph - th) / 2.0) as i32),
                    text_scale,
                    theme().text,
                    label,
                );
            }
            WidgetKind::Checkbox | WidgetKind::Radio => {
                let box_side = ph.min(18.0 * scale);
                let by = py + (ph - box_side) / 2.0;
                if let Some(clipped) = clip_fill((px, by, box_side, box_side)) {
                    fill_rect(buffer, width, height, clipped, theme().field_border)
                };
                if let Some(clipped) = clip_fill((
                    px + scale,
                    by + scale,
                    (box_side - 2.0 * scale).max(0.0),
                    (box_side - 2.0 * scale).max(0.0),
                )) {
                    fill_rect(buffer, width, height, clipped, theme().field_fill)
                };
                if placement.checked == Some(true) {
                    let inset = 4.0 * scale;
                    if let Some(clipped) = clip_fill((
                        px + inset,
                        by + inset,
                        (box_side - 2.0 * inset).max(0.0),
                        (box_side - 2.0 * inset).max(0.0),
                    )) {
                        fill_rect(buffer, width, height, clipped, theme().button)
                    };
                }
                drawtext::draw_text(
                    buffer,
                    width,
                    height,
                    (
                        (px + box_side + 8.0 * scale) as i32,
                        (py + (ph - th) / 2.0) as i32,
                    ),
                    text_scale,
                    theme().text,
                    label,
                );
            }
            WidgetKind::Switch => {
                let track_w = (36.0 * scale).min(pw);
                let track_h = (20.0 * scale).min(ph);
                let ty = py + (ph - track_h) / 2.0;
                let on = placement.checked == Some(true);
                let track_color = if on { theme().button } else { theme().track };
                if let Some(clipped) = clip_fill((px, ty, track_w, track_h)) {
                    fill_rect(buffer, width, height, clipped, track_color)
                };
                let knob_side = (track_h - 4.0 * scale).max(0.0);
                let knob_x = if on {
                    px + track_w - knob_side - 2.0 * scale
                } else {
                    px + 2.0 * scale
                };
                if let Some(clipped) = clip_fill((knob_x, ty + 2.0 * scale, knob_side, knob_side)) {
                    fill_rect(buffer, width, height, clipped, theme().knob)
                };
            }
            WidgetKind::ListView | WidgetKind::TreeView => {
                // The container itself only paints the selection wash; the
                // rows are their own placements and paint their labels on
                // top, because parents lower before their children.
                if let Some((sx, sy, sw, sh)) = placement.selection {
                    if let Some(clipped) =
                        clip_fill((sx * scale, sy * scale, sw * scale, sh * scale))
                    {
                        fill_rect(buffer, width, height, clipped, theme().selection)
                    };
                }
            }
            WidgetKind::Slider | WidgetKind::Progress => {
                let fraction = placement.value.unwrap_or(0.0).clamp(0.0, 1.0);
                let groove_h = if placement.kind == WidgetKind::Slider {
                    4.0 * scale
                } else {
                    6.0 * scale
                };
                let gy = py + (ph - groove_h) / 2.0;
                if let Some(clipped) = clip_fill((px, gy, pw, groove_h)) {
                    fill_rect(buffer, width, height, clipped, theme().track)
                };
                if let Some(clipped) = clip_fill((px, gy, pw * fraction, groove_h)) {
                    fill_rect(buffer, width, height, clipped, theme().button)
                };
                if placement.kind == WidgetKind::Slider {
                    let thumb = (16.0 * scale).min(ph);
                    let tx = px + (pw - thumb) * fraction;
                    let ty2 = py + (ph - thumb) / 2.0;
                    if let Some(clipped) = clip_fill((tx, ty2, thumb, thumb)) {
                        fill_rect(buffer, width, height, clipped, theme().field_border)
                    };
                    if let Some(clipped) = clip_fill((
                        tx + scale,
                        ty2 + scale,
                        (thumb - 2.0 * scale).max(0.0),
                        (thumb - 2.0 * scale).max(0.0),
                    )) {
                        fill_rect(buffer, width, height, clipped, theme().knob)
                    };
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Krate's widgets go dark in dark mode (IC-925): a dark window behind
    /// light text, the accent kept, and the light palette unchanged.
    #[test]
    fn widgets_are_drawn_dark_in_dark_mode() {
        let light = theme_for(crate::ui::Appearance::default());
        assert_eq!(light.background, COLOR_BACKGROUND);
        assert_eq!(light.text, COLOR_TEXT);
        let dark = theme_for(crate::ui::Appearance {
            dark: true,
            ..Default::default()
        });
        let luma = |c: u32| ((c >> 16) & 0xFF) + ((c >> 8) & 0xFF) + (c & 0xFF);
        assert!(luma(dark.background) < 120, "a dark window");
        assert!(luma(dark.text) > 600, "light text on it");
        assert!(luma(dark.field_fill) < 150, "fields are dark too");
        assert_eq!(dark.button, light.button, "the accent stays");
    }

    fn solid(w: u32, h: u32, rgba: [u8; 4]) -> ImagePixels {
        ImagePixels::new(w, h, rgba.repeat((w * h) as usize)).expect("valid image")
    }

    #[test]
    fn a_picture_keeps_its_shape_rather_than_stretching_to_the_widget() {
        // A wide photo in a square widget must letterbox. Stretching it is the
        // difference between a photo viewer and a funhouse mirror.
        let mut buffer = vec![0u32; 40 * 40];
        let image = solid(20, 10, [255, 0, 0, 255]);
        draw_image(&mut buffer, 40, 40, (0.0, 0.0, 40.0, 40.0), &image, None);

        let red = 0xFFFF_0000;
        // Scaled 2x: 40 wide, 20 tall, centred vertically at rows 10..30.
        assert_eq!(buffer[20 * 40 + 20], red, "middle should be the picture");
        assert_eq!(buffer[2 * 40 + 20], 0, "top must stay untouched backdrop");
        assert_eq!(buffer[37 * 40 + 20], 0, "bottom must stay untouched");
    }

    #[test]
    fn a_downscaled_picture_samples_the_whole_source() {
        // The solid-colour tests above cannot catch a sampling bug: every pixel
        // is the same, so an off-by-one in the row or column index looks
        // identical to correct code. A gradient does catch it. Downscale 16x16
        // to 4x4 and every destination pixel must come from a different part of
        // the source, which is what stops a photo rendering as four copies of
        // its top-left corner.
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u8 {
            for x in 0..16u8 {
                // Red rises across, green rises down: every source pixel is
                // distinguishable from every other.
                rgba.extend_from_slice(&[x * 16, y * 16, 0, 255]);
            }
        }
        let image = ImagePixels::new(16, 16, rgba).expect("gradient");

        let mut buffer = vec![0u32; 4 * 4];
        draw_image(&mut buffer, 4, 4, (0.0, 0.0, 4.0, 4.0), &image, None);

        // Red must increase left to right, green top to bottom. A flipped or
        // stuck index breaks one of these.
        let red = |i: usize| (buffer[i] >> 16) & 0xFF;
        let green = |i: usize| (buffer[i] >> 8) & 0xFF;
        assert!(
            red(0) < red(3),
            "red must rise across the row: {:?}",
            (red(0), red(3))
        );
        assert!(
            green(0) < green(12),
            "green must rise down the column: {:?}",
            (green(0), green(12))
        );
        // And no two corners are the same pixel, which they would be if the
        // sampler always read the source origin.
        assert_ne!(buffer[0], buffer[3]);
        assert_ne!(buffer[0], buffer[12]);
        assert_ne!(buffer[0], buffer[15]);
    }

    #[test]
    fn an_upscaled_picture_covers_its_whole_rect() {
        // A 2x2 image blown up to 20x20 must fill the rect. An earlier version
        // of the clamp could leave the last row or column unwritten, which on a
        // real photo shows as a hairline of background along two edges.
        let mut rgba = Vec::new();
        for i in 0..4u8 {
            rgba.extend_from_slice(&[10 + i * 60, 20, 30, 255]);
        }
        let image = ImagePixels::new(2, 2, rgba).expect("tiny image");

        let mut buffer = vec![0u32; 20 * 20];
        draw_image(&mut buffer, 20, 20, (0.0, 0.0, 20.0, 20.0), &image, None);
        for (index, pixel) in buffer.iter().enumerate() {
            assert_ne!(
                *pixel,
                0,
                "pixel {} of {} was never written",
                index,
                buffer.len()
            );
        }
    }

    #[test]
    fn a_picture_never_writes_outside_the_buffer_or_its_clip() {
        // The blit indexes a buffer by row and column with no bounds check in
        // the inner loop, so the clamping above it is the only thing between a
        // large image in a small window and a panic.
        let mut buffer = vec![0u32; 10 * 10];
        let image = solid(100, 100, [0, 255, 0, 255]);
        draw_image(
            &mut buffer,
            10,
            10,
            (-50.0, -50.0, 200.0, 200.0),
            &image,
            None,
        );
        assert_eq!(buffer.len(), 100, "the buffer must not have been resized");

        // Inside a scroll container, the clip is what keeps a picture from
        // painting over the rows above it.
        let mut clipped = vec![0u32; 20 * 20];
        let image = solid(20, 20, [0, 0, 255, 255]);
        draw_image(
            &mut clipped,
            20,
            20,
            (0.0, 0.0, 20.0, 20.0),
            &image,
            Some((0.0, 10.0, 20.0, 10.0)),
        );
        assert_eq!(clipped[5 * 20 + 5], 0, "above the clip must stay clear");
        assert_ne!(clipped[15 * 20 + 5], 0, "inside the clip must be drawn");
    }

    #[test]
    fn a_transparent_pixel_shows_what_is_behind_it() {
        // A logo saved with transparency should sit on the backdrop, not in a
        // black rectangle.
        let mut buffer = vec![0xFFFF_FFFFu32; 4 * 4];
        let image = solid(4, 4, [0, 0, 0, 0]);
        draw_image(&mut buffer, 4, 4, (0.0, 0.0, 4.0, 4.0), &image, None);
        assert_eq!(
            buffer[5], 0xFFFF_FFFF,
            "a fully transparent pixel must leave the background as it was"
        );
    }

    #[test]
    fn an_image_widget_with_no_picture_draws_a_frame_not_a_hole() {
        let mut buffer = vec![0u32; 30 * 30];
        let mut p = placement(WidgetKind::Image, "", 0.0, 0.0, 30.0, 30.0);
        p.pixels = None;
        paint_placements_bitmap(&mut buffer, 30, 30, 1.0, &[p], PaintInteraction::default());
        assert_eq!(buffer[15 * 30 + 15], COLOR_IMAGE_BACKDROP);
    }

    #[test]
    fn a_picture_reaches_the_screen_through_a_placement() {
        let mut buffer = vec![0u32; 30 * 30];
        let mut p = placement(WidgetKind::Image, "", 0.0, 0.0, 30.0, 30.0);
        p.pixels = Some(std::sync::Arc::new(solid(30, 30, [255, 0, 0, 255])));
        paint_placements_bitmap(&mut buffer, 30, 30, 1.0, &[p], PaintInteraction::default());
        assert_eq!(buffer[15 * 30 + 15], 0xFFFF_0000);
    }

    #[test]
    fn an_undrawn_canvas_stays_invisible_and_a_drawn_one_paints() {
        // Canvas was a layout container before gfx.canvas2d existed. Apps
        // position children with one and expect it to paint nothing; giving
        // every canvas the image backdrop would put a dark slab behind them.
        let mut buffer = vec![0u32; 30 * 30];
        let mut p = placement(WidgetKind::Canvas, "", 0.0, 0.0, 30.0, 30.0);
        p.pixels = None;
        paint_placements_bitmap(&mut buffer, 30, 30, 1.0, &[p], PaintInteraction::default());
        assert_eq!(
            buffer[15 * 30 + 15],
            COLOR_BACKGROUND,
            "undrawn canvas is invisible"
        );

        let mut buffer = vec![0u32; 30 * 30];
        let mut p = placement(WidgetKind::Canvas, "", 0.0, 0.0, 30.0, 30.0);
        p.pixels = Some(std::sync::Arc::new(solid(30, 30, [0, 0, 255, 255])));
        paint_placements_bitmap(&mut buffer, 30, 30, 1.0, &[p], PaintInteraction::default());
        assert_eq!(
            buffer[15 * 30 + 15],
            0xFF00_00FF,
            "drawn canvas shows its raster"
        );
    }

    fn placement(kind: WidgetKind, label: &str, x: f32, y: f32, w: f32, h: f32) -> WidgetPlacement {
        WidgetPlacement {
            widget: crate::ui::WidgetId::new(1).unwrap(),
            kind,
            label: Some(label.to_string()),
            checked: None,
            value: None,
            selection: None,
            text_cursor: None,
            composing: None,
            clip: None,
            x,
            y,
            width: w,
            height: h,
            clickable: false,
            role: None,
            pixels: None,
            text: None,
            r#box: None,
        }
    }

    #[test]
    fn paints_button_field_and_text_pixels() {
        let (w, h) = (200u32, 120u32);
        let mut buffer = vec![0u32; (w * h) as usize];
        let placements = [
            placement(WidgetKind::Button, "Click me", 10.0, 10.0, 100.0, 30.0),
            placement(WidgetKind::TextField, "hello", 10.0, 50.0, 150.0, 24.0),
            placement(WidgetKind::Text, "Title", 10.0, 84.0, 100.0, 16.0),
        ];
        paint_placements_bitmap(
            &mut buffer,
            w,
            h,
            1.0,
            &placements,
            PaintInteraction::default(),
        );

        let at = |x: u32, y: u32| buffer[(y * w + x) as usize];
        // Background fills untouched space.
        assert_eq!(at(w - 1, h - 1), COLOR_BACKGROUND);
        // Button body is filled; its centered label leaves white pixels.
        assert_eq!(at(12, 12), COLOR_BUTTON);
        let button_rows = 10..40u32;
        assert!(button_rows
            .flat_map(|y| (10..110u32).map(move |x| (x, y)))
            .any(|(x, y)| at(x, y) == COLOR_BUTTON_LABEL));
        // Field has a border, a white fill, and dark label pixels.
        assert_eq!(at(10, 50), COLOR_FIELD_BORDER);
        assert_eq!(at(80, 60), COLOR_FIELD_FILL);
        assert!((50..74u32)
            .flat_map(|y| (10..160u32).map(move |x| (x, y)))
            .any(|(x, y)| at(x, y) == COLOR_FIELD_TEXT));
        // Text widget renders glyph pixels straight on the background.
        assert!((84..100u32)
            .flat_map(|y| (10..110u32).map(move |x| (x, y)))
            .any(|(x, y)| at(x, y) == COLOR_TEXT));
    }

    #[test]
    fn text_area_paints_caret_and_selection_when_a_cursor_is_set() {
        let (w, h) = (200u32, 80u32);
        let mut buffer = vec![0u32; (w * h) as usize];
        // A text area whose app selected "he" of "hello" with the caret at 2.
        let mut area = placement(WidgetKind::TextArea, "hello", 10.0, 10.0, 180.0, 60.0);
        area.text_cursor = Some((2, 0));
        paint_placements_bitmap(&mut buffer, w, h, 1.0, &[area], PaintInteraction::default());
        let at = |x: u32, y: u32| buffer[(y * w + x) as usize];
        // The selection wash tints the first cells of the first text row.
        let inset = 4u32;
        let row = 14u32 + 2; // origin_y + a couple pixels into the glyph band
        assert!(
            (10 + inset..10 + inset + 6).any(|x| at(x, row) == COLOR_SELECTION),
            "the selected characters must be washed with the selection color"
        );
        // Somewhere along the row a caret bar (field-text color) appears.
        assert!(
            (10 + inset..10 + inset + 40)
                .flat_map(|x| (14..30u32).map(move |y| (x, y)))
                .any(|(x, y)| at(x, y) == COLOR_FIELD_TEXT),
            "a caret bar must be painted at the cursor"
        );
    }

    #[test]
    fn text_area_without_a_cursor_paints_no_selection_wash() {
        let (w, h) = (200u32, 80u32);
        let mut buffer = vec![0u32; (w * h) as usize];
        let area = placement(WidgetKind::TextArea, "hello", 10.0, 10.0, 180.0, 60.0);
        paint_placements_bitmap(&mut buffer, w, h, 1.0, &[area], PaintInteraction::default());
        let at = |x: u32, y: u32| buffer[(y * w + x) as usize];
        // A passive text area (no caret reported) must not tint any cell.
        assert!(
            !(10..190u32)
                .flat_map(|x| (10..70u32).map(move |y| (x, y)))
                .any(|(x, y)| at(x, y) == COLOR_SELECTION),
            "no selection wash without a reported cursor"
        );
    }

    #[test]
    fn pressed_and_hovered_buttons_change_fill() {
        let (w, h) = (100u32, 60u32);
        let mut buffer = vec![0u32; (w * h) as usize];
        let placements = [placement(WidgetKind::Button, "", 10.0, 10.0, 40.0, 20.0)];
        let id = placements[0].widget;
        let at = |b: &Vec<u32>, x: u32, y: u32| b[(y * w + x) as usize];

        let hover = PaintInteraction {
            hovered: Some(id),
            pressed: None,
        };
        paint_placements_bitmap(&mut buffer, w, h, 1.0, &placements, hover);
        assert_eq!(at(&buffer, 20, 20), COLOR_BUTTON_HOVER);

        let pressed = PaintInteraction {
            hovered: Some(id),
            pressed: Some(id),
        };
        paint_placements_bitmap(&mut buffer, w, h, 1.0, &placements, pressed);
        assert_eq!(at(&buffer, 20, 20), COLOR_BUTTON_PRESSED);
    }

    #[test]
    fn hit_test_honors_paint_order_and_kind() {
        let below = placement(WidgetKind::Button, "", 0.0, 0.0, 50.0, 50.0);
        let mut top = placement(WidgetKind::Button, "", 20.0, 20.0, 50.0, 50.0);
        top.widget = crate::ui::WidgetId::new(2).unwrap();
        let text = placement(WidgetKind::Text, "", 0.0, 0.0, 200.0, 200.0);
        let placements = [below.clone(), top.clone(), text];
        assert_eq!(
            topmost_interactive_at(&placements, 30.0, 30.0),
            Some(top.widget)
        );
        assert_eq!(
            topmost_interactive_at(&placements, 5.0, 5.0),
            Some(below.widget)
        );
        assert_eq!(topmost_interactive_at(&placements, 150.0, 150.0), None);
    }

    #[test]
    fn drawn_kinds_cover_every_painted_arm() {
        for kind in [
            WidgetKind::Button,
            WidgetKind::TextField,
            WidgetKind::TextArea,
            WidgetKind::Text,
            WidgetKind::Checkbox,
            WidgetKind::Radio,
            WidgetKind::Switch,
            WidgetKind::Slider,
            WidgetKind::Progress,
            WidgetKind::ListView,
            WidgetKind::TreeView,
        ] {
            assert!(drawn_kind(kind), "{kind:?} must be drawable");
        }
        assert!(!drawn_kind(WidgetKind::Stack));
        // Canvas crossed over when gfx.canvas2d became real: it still lays out
        // children like a container, and it can now also carry a raster the
        // way an image widget carries a photo.
        assert!(drawn_kind(WidgetKind::Canvas));
        assert!(drawn_kind(WidgetKind::Image));
    }

    #[test]
    fn list_view_paints_selection_only_where_selected() {
        let (w, h) = (200u32, 80u32);
        let at = |b: &Vec<u32>, x: u32, y: u32| b[(y * w + x) as usize];

        // No selection: the container contributes no fill of its own.
        let mut empty = vec![0u32; (w * h) as usize];
        let list = placement(WidgetKind::ListView, "", 0.0, 0.0, 200.0, 80.0);
        paint_placements_bitmap(
            &mut empty,
            w,
            h,
            1.0,
            std::slice::from_ref(&list),
            PaintInteraction::default(),
        );
        assert_eq!(
            at(&empty, 10, 10),
            COLOR_BACKGROUND,
            "an unselected list must not tint its own area"
        );

        // Selecting the second row fills that row's rect, and only it.
        let mut painted = vec![0u32; (w * h) as usize];
        let selected = WidgetPlacement {
            selection: Some((0.0, 24.0, 200.0, 24.0)),
            ..list
        };
        paint_placements_bitmap(
            &mut painted,
            w,
            h,
            1.0,
            &[selected],
            PaintInteraction::default(),
        );
        assert_eq!(
            at(&painted, 10, 30),
            COLOR_SELECTION,
            "the selected row rect must carry the selection fill"
        );
        assert_eq!(
            at(&painted, 10, 10),
            COLOR_BACKGROUND,
            "rows above the selection stay unpainted"
        );
        assert_eq!(
            at(&painted, 10, 60),
            COLOR_BACKGROUND,
            "rows below the selection stay unpainted"
        );
    }

    #[test]
    fn list_view_selection_is_clipped_by_a_scroll_ancestor() {
        let (w, h) = (200u32, 80u32);
        let at = |b: &Vec<u32>, x: u32, y: u32| b[(y * w + x) as usize];
        let mut buffer = vec![0u32; (w * h) as usize];
        // Selection spans y 0..40 but the scroll clip only admits y 20..80,
        // so the top half of the highlight must not reach the buffer.
        let list = WidgetPlacement {
            selection: Some((0.0, 0.0, 200.0, 40.0)),
            clip: Some((0.0, 20.0, 200.0, 60.0)),
            ..placement(WidgetKind::ListView, "", 0.0, 0.0, 200.0, 80.0)
        };
        paint_placements_bitmap(&mut buffer, w, h, 1.0, &[list], PaintInteraction::default());
        assert_eq!(
            at(&buffer, 10, 10),
            COLOR_BACKGROUND,
            "highlight above the clip must be cut"
        );
        assert_eq!(
            at(&buffer, 10, 30),
            COLOR_SELECTION,
            "highlight inside the clip must survive"
        );
    }

    #[test]
    fn stateful_widgets_render_their_state() {
        let (w, h) = (200u32, 40u32);
        let at = |b: &Vec<u32>, x: u32, y: u32| b[(y * w + x) as usize];

        // Checkbox: checked fills the inner box with the accent color.
        let mut unchecked = vec![0u32; (w * h) as usize];
        let mut node = placement(WidgetKind::Checkbox, "ok", 10.0, 10.0, 120.0, 20.0);
        paint_placements_bitmap(
            &mut unchecked,
            w,
            h,
            1.0,
            &[node.clone()],
            PaintInteraction::default(),
        );
        let mut checked = vec![0u32; (w * h) as usize];
        node.checked = Some(true);
        paint_placements_bitmap(
            &mut checked,
            w,
            h,
            1.0,
            &[node],
            PaintInteraction::default(),
        );
        assert_eq!(at(&unchecked, 19, 20), COLOR_FIELD_FILL);
        assert_eq!(at(&checked, 19, 20), COLOR_BUTTON);

        // Switch: the knob sits left when off, right when on.
        let mut off = vec![0u32; (w * h) as usize];
        let mut switch = placement(WidgetKind::Switch, "", 10.0, 10.0, 40.0, 20.0);
        switch.checked = Some(false);
        paint_placements_bitmap(
            &mut off,
            w,
            h,
            1.0,
            &[switch.clone()],
            PaintInteraction::default(),
        );
        let mut on = vec![0u32; (w * h) as usize];
        switch.checked = Some(true);
        paint_placements_bitmap(&mut on, w, h, 1.0, &[switch], PaintInteraction::default());
        assert_eq!(at(&off, 14, 20), COLOR_KNOB);
        assert_eq!(at(&on, 14, 20), COLOR_BUTTON);
        assert_eq!(at(&on, 41, 20), COLOR_KNOB);

        // Progress: the filled fraction uses the accent color.
        let mut bar = vec![0u32; (w * h) as usize];
        let mut progress = placement(WidgetKind::Progress, "", 10.0, 10.0, 100.0, 20.0);
        progress.value = Some(0.5);
        paint_placements_bitmap(
            &mut bar,
            w,
            h,
            1.0,
            &[progress],
            PaintInteraction::default(),
        );
        assert_eq!(at(&bar, 30, 20), COLOR_BUTTON);
        assert_eq!(at(&bar, 90, 20), COLOR_TRACK);
    }

    #[test]
    fn clip_limits_fills_and_hides_out_of_view_widgets() {
        let (w, h) = (100u32, 100u32);
        let at = |b: &Vec<u32>, x: u32, y: u32| b[(y * w + x) as usize];
        // Clip region y 20..60: a button half-below the clip bottom only
        // paints inside it, and a button entirely below paints nothing.
        let mut half = placement(WidgetKind::Button, "", 10.0, 50.0, 40.0, 20.0);
        half.clip = Some((0.0, 20.0, 100.0, 40.0));
        let mut hidden = placement(WidgetKind::Button, "", 10.0, 70.0, 40.0, 20.0);
        hidden.clip = Some((0.0, 20.0, 100.0, 40.0));
        let mut buffer = vec![0u32; (w * h) as usize];
        paint_placements_bitmap(
            &mut buffer,
            w,
            h,
            1.0,
            &[half, hidden],
            PaintInteraction::default(),
        );
        assert_eq!(at(&buffer, 20, 55), COLOR_BUTTON, "inside clip paints");
        assert_eq!(at(&buffer, 20, 62), COLOR_BACKGROUND, "below clip is cut");
        assert_eq!(
            at(&buffer, 20, 75),
            COLOR_BACKGROUND,
            "hidden widget skipped"
        );
    }

    #[test]
    fn scale_doubles_physical_geometry() {
        let (w, h) = (100u32, 60u32);
        let mut buffer = vec![0u32; (w * h) as usize];
        let placements = [placement(WidgetKind::Button, "", 10.0, 10.0, 20.0, 10.0)];
        paint_placements_bitmap(
            &mut buffer,
            w,
            h,
            2.0,
            &placements,
            PaintInteraction::default(),
        );
        let at = |x: u32, y: u32| buffer[(y * w + x) as usize];
        // Logical (10,10)-(30,20) becomes physical (20,20)-(60,40).
        assert_eq!(at(21, 21), COLOR_BUTTON);
        assert_eq!(at(59, 39), COLOR_BUTTON);
        assert_eq!(at(19, 21), COLOR_BACKGROUND);
        assert_eq!(at(61, 41), COLOR_BACKGROUND);
    }
}
