//! An app's own icon (IC-1017).
//!
//! The AI that writes an app also draws its icon, in the same pass: a small
//! `icon.svg` beside the manifest. The build paints that into one square PNG
//! (`ext/krate/icon/icon.png`) the bundle carries, and every surface shows
//! it: the dock and the installers on a desktop, the Players on a phone, the
//! hub's card, the gallery and link previews. An app without one shows the
//! Krate document icon everywhere, never a blank or a letter.
//!
//! The maker keeps the drawing, asks for another (one small call to the same
//! AI, `krate icon --remake`), or uses their own picture (`--use`). An icon
//! is how an app is shown rather than what it is, so changing it never
//! rebuilds the app: the bundle gets a new icon and a new signature.
//!
//! Painting is pure Rust (resvg), so it works on a fresh machine with no
//! system tools. A drawing that cannot be painted never fails a build: it is
//! said in one line and the app shows the Krate document icon.

use std::path::Path;

use anyhow::{Context, Result};

/// The file the AI draws, beside `manifest.toml`.
pub const ICON_SVG: &str = "icon.svg";
/// The side of the PNG a bundle carries. Every surface draws an icon at
/// 256 px or less (the hub card, the gallery, a phone's list, the dock); the
/// desktop installers make their own smaller sizes from this one.
pub const ICON_SIDE: u32 = 512;
/// Largest drawing taken. A real icon is one to four kilobytes.
const SVG_MAX: usize = 64 * 1024;

/// The Krate document icon, which every surface shows for an app with no
/// icon of its own.
pub const DOC_ICON_PNG: &[u8] = include_bytes!("../../../docs/landing/krate-document-icon.png");

/// Whether the AI draws an icon for a new app. On unless the maker turned it
/// off (`krate create --no-icon`, Studio's "Make an icon for new apps"),
/// which travels to every child as `KRATE_AI_ICON=0`.
pub fn ai_icons_on() -> bool {
    std::env::var("KRATE_AI_ICON").map_or(true, |v| v.trim() != "0")
}

/// What makes a good small icon. One text for the authoring pack, Krate
/// Mode and the "make another" request, so the three cannot drift.
pub const ICON_RULES: &str = "\
- One simple, bold symbol of what the app does: a drop for a watering \
reminder, a tick in a ring for a habit tracker, two cards for a card game. \
Not a scene, not a collage, not the app's screen shrunk down.
- A full-bleed background in the app's own colours: a filled rect over the \
whole 512 x 512 canvas. No transparent corners, no border, no rounded \
corners of your own -- phones and docks round or mask the corners \
themselves.
- No text, letters or numbers, no thin lines, no tiny detail. It has to \
read at 29 px, the smallest a phone shows it. Strokes 24 units wide or \
more; at most three colours besides the background.
- The symbol centred inside the middle 320 x 320, a 96-unit margin on \
every side, so a circle or rounded mask never cuts it.
- Plain shapes only: rect, circle, ellipse, path, polygon, line, g, and a \
linearGradient or radialGradient if it needs one. No <text>, no <image>, \
no links, no scripts, no style sheets, no filters.
- viewBox=\"0 0 512 512\", under 8 KB.
";

/// Three icons that follow the rules, for the pack.
pub const ICON_EXAMPLES: &str = "\
A habit tracker:

    <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 512 512\"><rect width=\"512\" height=\"512\" fill=\"#0f766e\"/><circle cx=\"256\" cy=\"256\" r=\"148\" fill=\"none\" stroke=\"#99f6e4\" stroke-width=\"36\"/><path d=\"M190 262l46 46 88-100\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"40\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>

A plant watering reminder:

    <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 512 512\"><rect width=\"512\" height=\"512\" fill=\"#14532d\"/><path d=\"M256 104c-62 84-114 148-114 210a114 114 0 0 0 228 0c0-62-52-126-114-210z\" fill=\"#4ade80\"/><path d=\"M204 318a52 52 0 0 0 52 52\" fill=\"none\" stroke=\"#dcfce7\" stroke-width=\"26\" stroke-linecap=\"round\"/></svg>

A card game:

    <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 512 512\"><rect width=\"512\" height=\"512\" fill=\"#7f1d1d\"/><rect x=\"140\" y=\"156\" width=\"150\" height=\"210\" rx=\"22\" fill=\"#fde68a\" transform=\"rotate(-12 215 261)\"/><rect x=\"222\" y=\"146\" width=\"150\" height=\"210\" rx=\"22\" fill=\"#ffffff\" transform=\"rotate(10 297 251)\"/><path d=\"M297 206l36 45-36 45-36-45z\" fill=\"#dc2626\"/></svg>
";

/// The pack's section on the icon (KRATE_AUTHORING.md and Krate Mode).
pub fn pack_section() -> String {
    format!(
        "## The app's icon\n\n\
Every app gets its own icon, and you draw it now, in this same pass. Write \
`icon.svg` beside `manifest.toml`. Krate paints it into the icon the app \
wears everywhere: the dock and the Start menu, a phone's home screen, its \
card on Krate Cloud and the picture in a shared link.\n\n\
What makes a good small icon:\n\n{ICON_RULES}\n{ICON_EXAMPLES}\n\
If the person attached a logo or a picture for the icon, copy it to \
`assets/icon.png` and write no icon.svg. When you change an app later, \
leave icon.svg as it is unless the person asked for a new icon.\n\n"
    )
}

/// The line the author prompt carries, so a model that skims the pack still
/// draws the icon. Empty when the maker turned AI icons off.
pub fn author_prompt_line() -> String {
    if !ai_icons_on() {
        return String::new();
    }
    format!(
        "\n\nDraw the app's icon too, in this same pass: write icon.svg beside \
manifest.toml. The rules:\n\n{ICON_RULES}"
    )
}

/// The one small request "make another" sends: a new drawing and nothing
/// else.
pub fn remake_prompt(name: &str, about: &str, now: Option<&str>) -> String {
    let about = if about.trim().is_empty() {
        String::new()
    } else {
        format!(" What it does: {}.", about.trim().trim_end_matches('.'))
    };
    let now = match now {
        Some(svg) if !svg.trim().is_empty() => format!(
            "\n\nThe icon it has now is below. Draw a different one: another \
symbol, or the same idea in other colours. Still about what the app does.\n\n{}",
            svg.trim()
        ),
        _ => String::new(),
    };
    format!(
        "Draw the icon for an app called {name}.{about}\n\n\
Reply with ONE <svg> element and nothing else: no prose, no code fences. \
Do not write or change any file.\n\n{ICON_RULES}{now}"
    )
}

/// The first `<svg ...>...</svg>` in a model's answer, which may wrap it in
/// prose, a code fence or a JSON string.
pub fn svg_in_text(text: &str) -> Option<String> {
    // A JSON-quoted answer (a CLI's stream) carries escaped quotes.
    let candidates = [
        text.to_string(),
        text.replace("\\\"", "\"").replace("\\n", "\n"),
    ];
    for text in &candidates {
        let Some(start) = text.find("<svg") else {
            continue;
        };
        let Some(end) = text[start..].find("</svg>") else {
            continue;
        };
        let svg = &text[start..start + end + "</svg>".len()];
        if draw_svg(svg.as_bytes(), 32).is_ok() {
            return Some(svg.to_string());
        }
    }
    None
}

/// Paint an SVG into a square `side` x `side` PNG. The drawing is fitted
/// inside the square and centred, so a drawing that is not square is not
/// stretched.
pub fn draw_svg(svg: &[u8], side: u32) -> std::result::Result<Vec<u8>, String> {
    use resvg::{tiny_skia, usvg};
    if svg.len() > SVG_MAX {
        return Err(format!(
            "it is {} KB, and an icon is a few",
            svg.len() / 1024
        ));
    }
    let options = usvg::Options::default();
    // An icon is shapes. A drawing that points at a picture, here or on
    // disk, gets nothing: painting never reads a file it was not handed.
    // The update fills `font` when usvg's text feature is on in a build.
    #[allow(clippy::needless_update)]
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(svg, &options, &resolvers).map_err(|err| err.to_string())?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    if w <= 0.0 || h <= 0.0 {
        return Err("it has no size".to_string());
    }
    let scale = side as f32 / w.max(h);
    let dx = (side as f32 - w * scale) / 2.0;
    let dy = (side as f32 - h * scale) / 2.0;
    let mut pixmap =
        tiny_skia::Pixmap::new(side, side).ok_or_else(|| "no room to paint it".to_string())?;
    let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    let mut painted = false;
    for px in pixmap.pixels() {
        let c = px.demultiply();
        painted |= c.alpha() > 0;
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    if !painted {
        return Err("it draws nothing".to_string());
    }
    encode_png(side, side, &rgba).map_err(|err| err.to_string())
}

/// A maker's own picture (PNG, JPEG or SVG) as a square icon: the middle
/// square of it, scaled to [`ICON_SIDE`].
pub fn picture_to_icon(bytes: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let head = &bytes[..bytes.len().min(512)];
    let looks_svg = String::from_utf8_lossy(head).contains("<svg")
        || String::from_utf8_lossy(head)
            .trim_start()
            .starts_with("<?xml");
    if looks_svg {
        return draw_svg(bytes, ICON_SIDE);
    }
    let (w, h, rgba) = if bytes.starts_with(b"\x89PNG") {
        decode_png(bytes)?
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes)?
    } else {
        return Err("it is not a PNG, JPG or SVG".to_string());
    };
    let side = w.min(h);
    if side < 16 {
        return Err(format!("it is {w}x{h}, too small for an icon"));
    }
    let (x0, y0) = ((w - side) / 2, (h - side) / 2);
    let scaled = resample(&rgba, w, x0, y0, side, ICON_SIDE);
    encode_png(ICON_SIDE, ICON_SIDE, &scaled).map_err(|err| err.to_string())
}

fn decode_png(bytes: &[u8]) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|_| "the PNG could not be read")?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or_default()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|_| "the PNG could not be read")?;
    let pixels = &buf[..info.buffer_size()];
    let n = info.color_type.samples();
    let mut rgba = Vec::with_capacity((info.width * info.height * 4) as usize);
    for px in pixels.chunks_exact(n) {
        match n {
            1 => rgba.extend_from_slice(&[px[0], px[0], px[0], 255]),
            2 => rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]),
            3 => rgba.extend_from_slice(&[px[0], px[1], px[2], 255]),
            _ => rgba.extend_from_slice(&px[..4]),
        }
    }
    Ok((info.width, info.height, rgba))
}

fn decode_jpeg(bytes: &[u8]) -> std::result::Result<(u32, u32, Vec<u8>), String> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(1 << 14)
        .set_max_height(1 << 14);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let raw = decoder
        .decode()
        .map_err(|_| "the JPG could not be read".to_string())?;
    let (w, h) = decoder
        .dimensions()
        .ok_or_else(|| "the JPG has no size".to_string())?;
    let n = decoder
        .output_colorspace()
        .unwrap_or(ColorSpace::RGBA)
        .num_components();
    let pixels = w * h;
    if raw.len() < pixels * n {
        return Err("the JPG ended early".to_string());
    }
    let rgba = if n == 4 {
        raw[..pixels * 4].to_vec()
    } else {
        raw.chunks_exact(n)
            .take(pixels)
            .flat_map(|px| match n {
                1 => [px[0], px[0], px[0], 255],
                _ => [px[0], px[1], px[2], 255],
            })
            .collect()
    };
    Ok((w as u32, h as u32, rgba))
}

/// The `side` x `side` square at (x0, y0) of an RGBA image `width` wide,
/// scaled to `out` x `out`: an area average when shrinking (a photo stays
/// smooth), the nearest pixel when growing a small picture.
fn resample(rgba: &[u8], width: u32, x0: u32, y0: u32, side: u32, out: u32) -> Vec<u8> {
    let mut result = vec![0u8; (out * out * 4) as usize];
    let scale = side as f64 / out as f64;
    for oy in 0..out {
        let sy0 = (oy as f64 * scale) as u32;
        let sy1 = (((oy + 1) as f64 * scale).ceil() as u32).clamp(sy0 + 1, side);
        for ox in 0..out {
            let sx0 = (ox as f64 * scale) as u32;
            let sx1 = (((ox + 1) as f64 * scale).ceil() as u32).clamp(sx0 + 1, side);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let i = (((y0 + sy) * width + x0 + sx) * 4) as usize;
                    let a = rgba[i + 3] as u64;
                    // Weighted by alpha, so a transparent edge does not
                    // darken what is next to it.
                    sum[0] += rgba[i] as u64 * a;
                    sum[1] += rgba[i + 1] as u64 * a;
                    sum[2] += rgba[i + 2] as u64 * a;
                    sum[3] += a;
                    count += 1;
                }
            }
            let o = ((oy * out + ox) * 4) as usize;
            for channel in 0..3 {
                result[o + channel] = sum[channel].checked_div(sum[3]).unwrap_or(0) as u8;
            }
            result[o + 3] = (sum[3] / count.max(1)) as u8;
        }
    }
    result
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder.write_header().context("start the icon's PNG")?;
        writer.write_image_data(rgba).context("encode the icon")?;
    }
    Ok(out)
}

/// What the build did about the icon, for its own report line.
#[derive(Debug, PartialEq, Eq)]
pub enum Embedded {
    /// Painted from icon.svg.
    Drawn,
    /// The icon the app had before this change, kept.
    Kept,
    /// No icon: the app shows the Krate document icon.
    None,
    /// icon.svg could not be painted; the reason. The app shows the Krate
    /// document icon.
    Broken(String),
}

/// Put the app's icon into a freshly packed bundle, before it is signed.
///
/// `changed_from` is the app this one replaces (a change, a repair): the
/// icon it had is carried over unless this change drew a new one, so a
/// maker's own picture or a "make another" survives every later change.
pub fn embed(bundle: &Path, app_dir: &Path, changed_from: Option<&Path>) -> Embedded {
    let svg_path = app_dir.join(ICON_SVG);
    let svg = std::fs::read(&svg_path).ok();
    if let Some(before) = changed_from {
        let had = krate_bundle::read_drawn_icon(before);
        if let (Some(png), false) = (had, redrawn(app_dir, before)) {
            return match krate_bundle::add_icon(bundle, &png) {
                Ok(()) => Embedded::Kept,
                Err(err) => Embedded::Broken(err.to_string()),
            };
        }
    }
    let Some(svg) = svg else {
        return Embedded::None;
    };
    match draw_svg(&svg, ICON_SIDE) {
        Ok(png) => match krate_bundle::add_icon(bundle, &png) {
            Ok(()) => Embedded::Drawn,
            Err(err) => Embedded::Broken(err.to_string()),
        },
        Err(why) => Embedded::Broken(why),
    }
}

/// Whether `app_dir` holds an icon.svg that differs from the one the app it
/// changes was built with: a change that redrew the icon is a change, even
/// with every line of code the same.
pub fn redrawn(app_dir: &Path, before: &Path) -> bool {
    let Some(svg) = std::fs::read(app_dir.join(ICON_SVG)).ok() else {
        return false;
    };
    let svg_before = krate_bundle::read_entry(
        before,
        &format!("{}{ICON_SVG}", krate_bundle::SOURCE_PREFIX),
        SVG_MAX,
    );
    Some(svg) != svg_before
}

/// The build's one line about the icon, or nothing worth saying.
pub fn report(embedded: &Embedded) -> Option<String> {
    match embedded {
        Embedded::Drawn => Some("drew the app's icon from icon.svg".to_string()),
        Embedded::Kept => Some("kept the app's icon".to_string()),
        Embedded::None => None,
        Embedded::Broken(why) => Some(format!(
            "icon.svg could not be drawn ({why}); the app shows the Krate document icon"
        )),
    }
}

/// The app's icon as PNG bytes and whether it is the app's own: its own
/// icon when it has one, the Krate document icon otherwise.
pub fn icon_or_document(bundle: &Path) -> (Vec<u8>, bool) {
    match krate_bundle::read_icon(bundle).ok().flatten() {
        Some(png) => (png, true),
        None => (DOC_ICON_PNG.to_vec(), false),
    }
}

/// An opened (unpacked) app's icon: the drawn or chosen one, else the
/// `assets/icon.png` it ships, else `None`.
pub fn opened_icon(opened: &krate_bundle::OpenBundle) -> Option<Vec<u8>> {
    let drawn = opened
        .extension_path(krate_bundle::ORG_MARK_OWNER, krate_bundle::ICON_NAME)
        .map(|root| root.join("icon.png"));
    let shipped = opened.assets_path().map(|assets| assets.join("icon.png"));
    [drawn, shipped]
        .into_iter()
        .flatten()
        .filter_map(|path| std::fs::read(path).ok())
        .find(|png| krate_bundle::check_icon_png(png).is_ok())
}

/// What `krate icon` was asked to do to an app.
pub enum Change<'a> {
    /// Nothing: say what icon it wears.
    Show,
    /// Ask the same AI for another drawing: one small call.
    Remake { agent: Option<&'a str> },
    /// The maker's own picture (PNG, JPG or SVG), cropped square.
    Use(&'a Path),
    /// This drawing.
    Draw(&'a Path),
    /// No icon: the app shows the Krate document icon.
    Clear,
}

/// `krate icon`: show or change an app's icon in place, without rebuilding
/// it. Prints one JSON object Studio reads: whether the app wears its own
/// icon, and the icon it wears as a data URL (the Krate document icon when
/// it has none). `export` also writes that PNG to a file.
pub fn command(
    bundle: &Path,
    change: Change<'_>,
    export: Option<&Path>,
    ask: &dyn Fn(Option<&str>, &str) -> Result<String>,
) -> Result<u8> {
    let opened = krate_bundle::open(bundle)
        .map_err(|err| anyhow::anyhow!("could not open {}: {err}", bundle.display()))?;
    let manifest = opened.manifest().clone();
    // What the app is for, for "make another": its own one-line summary,
    // else the request it was made from when the maker kept it.
    let about = opened
        .listing()
        .ok()
        .flatten()
        .and_then(|l| l.summary)
        .or_else(|| {
            opened
                .build_provenance()
                .ok()
                .flatten()
                .and_then(|p| p.prompt)
        })
        .unwrap_or_default();
    let signer = match opened.signature_state() {
        Ok(krate_bundle::SignatureState::Signed(envelope)) => Some(envelope.public_key.clone()),
        _ => None,
    };
    drop(opened);
    let changes = !matches!(change, Change::Show);
    let mine = changes && crate::theirs::is_mine(bundle);
    if changes {
        // An icon is its maker's to change. Someone else's signed app keeps
        // the icon they gave it: a new one would need our signature over
        // their app.
        if let Some(signer) = &signer {
            let mine = crate::maker_key::public();
            let ours = mine.as_deref() == Some(signer.as_str())
                || mine.is_some_and(|me| crate::maker_key::predecessors_of(&me).contains(signer));
            if !ours {
                anyhow::bail!(
                    "{} is signed by someone else, so its icon is theirs to change",
                    bundle.display()
                );
            }
        }
    }
    let png =
        match change {
            Change::Show => None,
            Change::Clear => {
                krate_bundle::remove_icon(bundle).map_err(|err| anyhow::anyhow!("{err}"))?;
                None
            }
            Change::Use(picture) => {
                let bytes = std::fs::read(picture)
                    .with_context(|| format!("could not read {}", picture.display()))?;
                Some(picture_to_icon(&bytes).map_err(|why| {
                    anyhow::anyhow!("{} cannot be an icon: {why}", picture.display())
                })?)
            }
            Change::Draw(svg) => {
                let bytes = std::fs::read(svg)
                    .with_context(|| format!("could not read {}", svg.display()))?;
                Some(draw_svg(&bytes, ICON_SIDE).map_err(|why| {
                    anyhow::anyhow!("{} could not be drawn: {why}", svg.display())
                })?)
            }
            Change::Remake { agent } => {
                let now = krate_bundle::read_entry(
                    bundle,
                    &format!("{}{ICON_SVG}", krate_bundle::SOURCE_PREFIX),
                    SVG_MAX,
                )
                .map(|b| String::from_utf8_lossy(&b).into_owned());
                let prompt = remake_prompt(&manifest.app.name, &about, now.as_deref());
                let answer = ask(agent, &prompt)?;
                let svg = svg_in_text(&answer).ok_or_else(|| {
                    anyhow::anyhow!(
                        "the AI did not send back a drawing it could use; try Make another again"
                    )
                })?;
                Some(draw_svg(svg.as_bytes(), ICON_SIDE).map_err(|why| anyhow::anyhow!(why))?)
            }
        };
    if let Some(png) = &png {
        krate_bundle::add_icon(bundle, png).map_err(|err| anyhow::anyhow!("{err}"))?;
    }
    if changes {
        crate::maker_key::resign(bundle)?;
        // New bytes, the same author.
        if mine {
            crate::theirs::note_made(bundle);
        } else {
            crate::theirs::note_passed_on(bundle);
        }
    }
    let (wears, own) = icon_or_document(bundle);
    if let Some(path) = export {
        std::fs::write(path, &wears).with_context(|| format!("write {}", path.display()))?;
    }
    println!(
        "{}",
        serde_json::json!({
            "own": own,
            "icon": format!("data:image/png;base64,{}", base64(&wears)),
        })
    );
    Ok(0)
}

/// Standard base64, for a data URL.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> shift & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HABIT: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 512 512\"><rect width=\"512\" height=\"512\" fill=\"#0f766e\"/><circle cx=\"256\" cy=\"256\" r=\"148\" fill=\"#99f6e4\"/></svg>";

    fn pixel(png: &[u8], x: u32, y: u32) -> [u8; 4] {
        let (w, _, rgba) = decode_png(png).expect("decode");
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn a_drawing_paints_full_bleed_at_every_size() {
        for side in [29, 128, 512] {
            let png = draw_svg(HABIT.as_bytes(), side).expect("draws");
            krate_bundle::check_icon_png(&png).expect("a square PNG");
            assert_eq!(
                pixel(&png, 0, 0),
                [0x0f, 0x76, 0x6e, 255],
                "corner is the background"
            );
            assert_eq!(
                pixel(&png, side / 2, side / 2)[..3],
                [0x99, 0xf6, 0xe4],
                "centre is the symbol"
            );
        }
    }

    #[test]
    fn the_pack_examples_all_draw() {
        let mut found = 0;
        for line in ICON_EXAMPLES
            .lines()
            .filter(|l| l.trim_start().starts_with("<svg"))
        {
            draw_svg(line.trim().as_bytes(), 64).expect("every example in the pack draws");
            found += 1;
        }
        assert_eq!(found, 3);
    }

    #[test]
    fn a_broken_or_empty_drawing_says_why_and_never_panics() {
        assert!(draw_svg(b"not an svg", 64).is_err());
        assert!(draw_svg(
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"></svg>",
            64
        )
        .unwrap_err()
        .contains("nothing"));
        assert!(draw_svg(&vec![b' '; SVG_MAX + 1], 64).is_err());
    }

    #[test]
    fn the_svg_is_found_inside_a_chatty_answer() {
        let answer = format!("Sure! Here it is:\n```svg\n{HABIT}\n```\nEnjoy.");
        assert_eq!(svg_in_text(&answer).as_deref(), Some(HABIT));
        let quoted = format!("{{\"result\":\"{}\"}}", HABIT.replace('"', "\\\""));
        assert_eq!(svg_in_text(&quoted).as_deref(), Some(HABIT));
        assert_eq!(svg_in_text("no drawing here"), None);
    }

    #[test]
    fn a_wide_picture_is_cropped_to_its_middle_square() {
        // 300x100: red, green, blue thirds. The middle square is all green.
        let (w, h) = (300u32, 100u32);
        let mut rgba = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(match x / 100 {
                    0 => &[255, 0, 0, 255],
                    1 => &[0, 255, 0, 255],
                    _ => &[0, 0, 255, 255],
                });
            }
        }
        let png = encode_png(w, h, &rgba).unwrap();
        let icon = picture_to_icon(&png).expect("crops");
        krate_bundle::check_icon_png(&icon).expect("square");
        assert_eq!(pixel(&icon, 0, 0), [0, 255, 0, 255]);
        assert_eq!(pixel(&icon, ICON_SIDE - 1, ICON_SIDE - 1), [0, 255, 0, 255]);
        assert!(picture_to_icon(b"GIF89a....")
            .unwrap_err()
            .contains("PNG, JPG or SVG"));
    }

    #[test]
    fn a_change_that_redraws_the_icon_is_a_change_and_no_icon_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let before = dir.path().join("before.krate");
        // No icon.svg in the folder: nothing was redrawn.
        assert!(!redrawn(dir.path(), &before));
        // One the app it changes never had: redrawn.
        std::fs::write(dir.path().join(ICON_SVG), b"<svg/>").unwrap();
        assert!(redrawn(dir.path(), &before));
    }

    #[test]
    fn the_remake_request_is_small_and_names_the_app() {
        let prompt = remake_prompt("Habit Streaks", "tracks daily habits", Some(HABIT));
        assert!(prompt.contains("Habit Streaks"));
        assert!(prompt.contains("tracks daily habits"));
        assert!(prompt.contains(HABIT), "the current drawing rides along");
        assert!(
            prompt.len() < 4096,
            "one small call: {} bytes",
            prompt.len()
        );
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn the_document_icon_is_a_square_png() {
        krate_bundle::check_icon_png(DOC_ICON_PNG).expect("the fallback is a valid icon");
    }
}
