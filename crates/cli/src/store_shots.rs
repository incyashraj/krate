//! The pictures an app's store page shows (IC-1015): three from a phone and
//! one from a computer, rendered headless from the app itself.
//!
//! A phone picture is the canvas a phone gives an app: 402x874 points with
//! the notch and home bar kept clear (`KRATE_SCREEN`), drawn at 3x, so it
//! is 1206x2622 pixels, the size the App Store asks of a 6.3-inch iPhone.
//! The computer's is a 1280x800 window at 2x.
//!
//! Which frames: the app at several moments of its first seconds (a game's
//! a few seconds in, past its loading), taken in one run
//! (`KRATE_SHOOT_SERIES`), then the ones that differ most from each other by
//! a cheap pixel difference. Three near-identical pictures say less than
//! one, so frames that look the same are kept once. An app can do better
//! than its first seconds: `[[shots]]` in its listing.toml names moments
//! and steps (krate-check.toml's own), and a `krate-check.toml` beside the
//! bundle puts the app in the state its task ends in for one of the three.

use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The phone's canvas, in points, and its scale.
pub const PHONE: (u32, u32) = (402, 874);
pub const PHONE_SCALE: f32 = 3.0;
/// The computer's window, in points, and its scale.
pub const DESKTOP: (u32, u32) = (1280, 800);
pub const DESKTOP_SCALE: f32 = 2.0;
/// How many phone pictures Krate picks by itself.
pub const PHONE_PICKS: usize = 3;
/// The most a hub takes for one picture.
pub const UPLOAD_MAX: usize = 4 * 1024 * 1024;
/// Most pictures one listing holds.
pub const SHOTS_MAX: usize = 8;
/// Two frames closer than this (mean difference per channel, 0-255, on a
/// small grid) are the same picture.
const SAME: f64 = 1.5;

/// One picture made for a store page.
#[derive(Debug, Clone)]
pub struct Shot {
    pub path: PathBuf,
    pub phone: bool,
    pub w: u32,
    pub h: u32,
    /// What it shows, in a few words: "after 1.2 s", "after its task".
    pub moment: String,
}

/// A PNG's width and height, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

/// A picture taller than it is wide is a phone's; any other a computer's.
pub fn is_phone_shape(w: u32, h: u32) -> bool {
    h > w
}

/// What one run left: its frames (path, the moment it shows), and whether
/// they can be shown (a task that did not finish shows the wrong state).
struct Finished {
    phone: bool,
    /// From the maker's own plan or quick check, not the automatic series.
    own: bool,
    frames: Vec<(PathBuf, String)>,
    usable: bool,
}

/// One headless run of the app, asking for frames.
struct Run {
    /// Its own throwaway profile: nothing one picture's run saves (a name
    /// typed in a task) changes another's, or the person's own data.
    profile: String,
    screen: (u32, u32),
    scale: f32,
    /// Delays for a series; empty for a task run, which shoots at its end.
    delays: Vec<u64>,
    task: Option<PathBuf>,
    out: PathBuf,
}

impl Run {
    fn spawn(&self, bundle: &Path) -> Result<std::process::Child> {
        let exe = std::env::current_exe().unwrap_or_else(|_| "krate".into());
        let mut cmd = Command::new(exe);
        cmd.arg("run")
            .arg(bundle)
            .arg("--shoot")
            .arg(&self.out)
            .arg("--shoot-scale")
            .arg(self.scale.to_string())
            // Krate looking at the app, not a person running it: only what
            // painting needs (IC-221).
            .arg("--for-screenshot")
            .arg("--profile")
            .arg(&self.profile)
            .env(
                "KRATE_SCREEN",
                format!("{}x{}", self.screen.0, self.screen.1),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let longest = self.delays.iter().copied().max().unwrap_or(0);
        match &self.task {
            Some(task) => {
                cmd.arg("--task").arg(task);
                // The frame is the task's last: shot when the window closes.
                cmd.env("KRATE_SHOOT_AFTER_MS", "600000");
                cmd.env("KRATE_HEADLESS_SECS", "30");
            }
            None => {
                let series = self
                    .delays
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                cmd.env("KRATE_SHOOT_SERIES", series);
                cmd.env(
                    "KRATE_HEADLESS_SECS",
                    format!("{:.1}", longest as f64 / 1000.0 + 2.5),
                );
            }
        }
        cmd.spawn()
            .context("could not start Krate to take the pictures")
    }

    /// The frames it wrote, with their delay, in order.
    fn frames(&self) -> Vec<(PathBuf, String)> {
        if self.task.is_some() {
            return self
                .out
                .exists()
                .then(|| (self.out.clone(), "after its task".to_string()))
                .into_iter()
                .collect();
        }
        self.delays
            .iter()
            .enumerate()
            .map(|(n, ms)| {
                (
                    krate_runtime::phase3_gui_host::series_frame_path(&self.out, n),
                    format!("after {:.1} s", *ms as f64 / 1000.0),
                )
            })
            .filter(|(path, _)| path.exists())
            .collect()
    }
}

/// The moments a frame is taken at, by what the app is: a game is past its
/// loading a few seconds in; anything else shows itself at once.
fn moments(game: bool) -> Vec<u64> {
    if game {
        vec![2000, 3000, 4000, 5500, 7000]
    } else {
        vec![500, 1200, 2000, 3000, 4500]
    }
}

/// A small picture of a frame for telling frames apart: 24x48 cells of
/// average colour, and whether it is one colour all over (a blank).
fn fingerprint(path: &Path) -> Option<(Vec<f64>, bool)> {
    let file = fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None,
    };
    let (w, h) = (info.width as usize, info.height as usize);
    let (gw, gh) = (24usize, 48usize);
    let mut cells = vec![0f64; gw * gh * 3];
    let mut counts = vec![0f64; gw * gh];
    // Every fourth pixel each way is plenty for a fingerprint.
    for y in (0..h).step_by(4) {
        for x in (0..w).step_by(4) {
            let at = (y * w + x) * channels;
            let cell = (y * gh / h) * gw + (x * gw / w);
            for c in 0..3 {
                cells[cell * 3 + c] += f64::from(buf[at + c]);
            }
            counts[cell] += 1.0;
        }
    }
    for (i, n) in counts.iter().enumerate() {
        if *n > 0.0 {
            for c in 0..3 {
                cells[i * 3 + c] /= n;
            }
        }
    }
    let first = [cells[0], cells[1], cells[2]];
    let blank = cells
        .chunks_exact(3)
        .all(|p| (0..3).all(|c| (p[c] - first[c]).abs() < 2.0));
    Some((cells, blank))
}

/// How different two frames look: the mean difference per colour channel.
fn difference(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len()).max(1);
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / n as f64
}

/// Up to `want` frames that differ from each other, in the order they were
/// taken. `keep` are taken whatever (the maker's own, a task's end); the
/// rest are chosen one at a time as the frame most unlike those chosen.
/// Blank frames and near-repeats are left out.
pub fn pick_different(
    keep: Vec<(PathBuf, String)>,
    candidates: Vec<(PathBuf, String)>,
    want: usize,
) -> Vec<(PathBuf, String)> {
    let mut chosen: Vec<((PathBuf, String), Vec<f64>)> = Vec::new();
    for frame in keep {
        if let Some((print, _)) = fingerprint(&frame.0) {
            chosen.push((frame, print));
        }
    }
    let mut pool: Vec<((PathBuf, String), Vec<f64>)> = candidates
        .into_iter()
        .filter_map(|frame| {
            let (print, blank) = fingerprint(&frame.0)?;
            (!blank).then_some((frame, print))
        })
        .collect();
    while chosen.len() < want && !pool.is_empty() {
        let (best, distance) = pool
            .iter()
            .enumerate()
            .map(|(i, (_, print))| {
                let nearest = chosen
                    .iter()
                    .map(|(_, other)| difference(print, other))
                    .fold(f64::INFINITY, f64::min);
                (i, nearest)
            })
            // The first frame is the app as it opens: when nothing is chosen
            // yet every distance is infinite, and the earliest wins.
            .fold(
                (0, f64::NEG_INFINITY),
                |acc, (i, d)| {
                    if d > acc.1 {
                        (i, d)
                    } else {
                        acc
                    }
                },
            );
        if distance < SAME {
            break;
        }
        chosen.push(pool.remove(best));
    }
    let order = |p: &Path| p.to_string_lossy().into_owned();
    let mut out: Vec<(PathBuf, String)> = chosen.into_iter().map(|(f, _)| f).collect();
    out.sort_by_key(|(p, _)| order(p));
    out
}

/// The task a quick check gives, beside the bundle, if there is one.
pub fn quick_check_beside(bundle: &Path) -> Option<PathBuf> {
    let task = bundle.parent()?.join("krate-check.toml");
    task.is_file().then_some(task)
}

/// A listing's own steps as a task file for `run --task`.
fn task_file(steps: &[serde_json::Value], path: &Path) -> Result<()> {
    // A task must look at something to mean anything (`run --task`); a
    // picture's steps only put the app somewhere, so one look is added
    // that always holds.
    let mut steps = steps.to_vec();
    if !steps.iter().any(|s| {
        s.as_object()
            .is_some_and(|o| o.keys().any(|k| k.starts_with("expect")))
    }) {
        steps.push(serde_json::json!({ "expect_no_text": "krate store picture" }));
    }
    let task = serde_json::json!({ "name": "store picture", "step": steps });
    let text = toml::to_string(&task).context("the picture's steps do not make a task")?;
    fs::write(path, text).with_context(|| format!("write {}", path.display()))
}

/// Render an app's store pictures into `out`: phone ones first, then the
/// computer's, named phone-1.png ... and desktop-1.png.
/// `check` is a quick check's task to end one phone picture in, usually
/// [`quick_check_beside`] the bundle the person named.
pub fn render(bundle: &Path, out: &Path, check: Option<PathBuf>) -> Result<Vec<Shot>> {
    fs::create_dir_all(out).with_context(|| format!("create {}", out.display()))?;
    let work = out.join(".frames");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work)?;
    let opened = krate_bundle::open(bundle).map_err(|err| {
        anyhow::anyhow!("{}", err.user_message().unwrap_or_else(|| err.to_string()))
    })?;
    let listing = opened.listing().ok().flatten().unwrap_or_default();
    let game = listing.category.as_deref() == Some("games");

    // The runs: the maker's own pictures, else a series of moments for each
    // screen, and a quick check's end on the phone.
    let mut runs: Vec<(bool, bool, Run)> = Vec::new(); // (phone, the maker's own, run)
    let profile = |n: usize| format!("shots-{}-{n}", std::process::id());
    let screen = |phone: bool| {
        if phone {
            (PHONE, PHONE_SCALE)
        } else {
            (DESKTOP, DESKTOP_SCALE)
        }
    };
    let planned = !listing.shots.is_empty();
    if planned {
        for phone in [true, false] {
            let timed: Vec<u64> = listing
                .shots
                .iter()
                .filter(|s| s.phone() == phone && s.step.is_empty())
                .map(|s| s.after_ms.unwrap_or(800).min(20_000))
                .collect();
            if !timed.is_empty() {
                let (size, scale) = screen(phone);
                let name = if phone {
                    "phone-timed"
                } else {
                    "desktop-timed"
                };
                runs.push((
                    phone,
                    true,
                    Run {
                        profile: profile(runs.len()),
                        screen: size,
                        scale,
                        delays: timed,
                        task: None,
                        out: work.join(format!("{name}.png")),
                    },
                ));
            }
        }
        for (i, plan) in listing
            .shots
            .iter()
            .filter(|s| !s.step.is_empty())
            .enumerate()
        {
            let task = work.join(format!("steps-{i}.toml"));
            task_file(&plan.step, &task)?;
            let (size, scale) = screen(plan.phone());
            runs.push((
                plan.phone(),
                true,
                Run {
                    profile: profile(runs.len()),
                    screen: size,
                    scale,
                    delays: Vec::new(),
                    task: Some(task),
                    out: work.join(format!("steps-{i}.png")),
                },
            ));
        }
    }
    if !planned || !listing.shots.iter().any(|s| s.phone()) {
        runs.push((
            true,
            false,
            Run {
                profile: profile(runs.len()),
                screen: PHONE,
                scale: PHONE_SCALE,
                delays: moments(game),
                task: None,
                out: work.join("phone.png"),
            },
        ));
        if let Some(task) = check {
            runs.push((
                true,
                true,
                Run {
                    profile: profile(runs.len()),
                    screen: PHONE,
                    scale: PHONE_SCALE,
                    delays: Vec::new(),
                    task: Some(task),
                    out: work.join("phone-task.png"),
                },
            ));
        }
    }
    if !planned || !listing.shots.iter().any(|s| !s.phone()) {
        runs.push((
            false,
            false,
            Run {
                profile: profile(runs.len()),
                screen: DESKTOP,
                scale: DESKTOP_SCALE,
                delays: vec![if game { 3000 } else { 800 }],
                task: None,
                out: work.join("desktop.png"),
            },
        ));
    }

    // At most two at once: each is a whole app running.
    let mut finished: Vec<Finished> = Vec::new();
    for pair in runs.chunks(2) {
        let mut children = Vec::new();
        for (phone, own, run) in pair {
            children.push((phone, own, run, run.spawn(bundle)?));
        }
        for (phone, own, run, mut child) in children {
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            let _ = fs::remove_dir_all(crate::profile_dir(&run.profile));
            // A task that did not finish shows the wrong state.
            let usable = ok || run.task.is_none();
            finished.push(Finished {
                phone: *phone,
                own: *own,
                frames: run.frames(),
                usable,
            });
        }
    }

    let mut shots = Vec::new();
    for phone in [true, false] {
        let own: Vec<(PathBuf, String)> = finished
            .iter()
            .filter(|f| f.phone == phone && f.own && f.usable)
            .flat_map(|f| f.frames.clone())
            .collect();
        let auto: Vec<(PathBuf, String)> = finished
            .iter()
            .filter(|f| f.phone == phone && !f.own)
            .flat_map(|f| f.frames.clone())
            .collect();
        let want = if phone { PHONE_PICKS } else { 1 };
        let picked = if planned && !own.is_empty() {
            own
        } else {
            pick_different(own, auto, want)
        };
        for (i, (frame, moment)) in picked.into_iter().take(SHOTS_MAX).enumerate() {
            let name = format!("{}-{}.png", if phone { "phone" } else { "desktop" }, i + 1);
            let path = out.join(name);
            fs::copy(&frame, &path).with_context(|| format!("keep {}", frame.display()))?;
            let bytes = fit_for_upload(&fs::read(&path)?)?;
            fs::write(&path, &bytes)?;
            let (w, h) = png_size(&bytes).unwrap_or((0, 0));
            shots.push(Shot {
                path,
                phone,
                w,
                h,
                moment,
            });
        }
    }
    let _ = fs::remove_dir_all(&work);
    shots.truncate(SHOTS_MAX);
    Ok(shots)
}

/// A picture the hub will take: as it is when it is small enough, else
/// packed tighter, else shrunk to two-thirds (a phone's 3x becomes 2x) as
/// often as it takes.
pub fn fit_for_upload(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() <= UPLOAD_MAX {
        return Ok(bytes.to_vec());
    }
    let (mut rgba, mut w, mut h) = decode_rgba(bytes)?;
    let mut packed = encode_rgba(&rgba, w, h)?;
    while packed.len() > UPLOAD_MAX && w > 200 {
        (rgba, w, h) = shrink(&rgba, w, h, 2, 3);
        packed = encode_rgba(&rgba, w, h)?;
    }
    Ok(packed)
}

fn decode_rgba(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .context("the picture is not a readable PNG")?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or_default()];
    let info = reader.next_frame(&mut buf)?;
    let pixels = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 0xFF])
            .collect(),
        other => anyhow::bail!("the picture is {other:?}; Krate packs 8-bit RGB or RGBA"),
    };
    Ok((rgba, info.width, info.height))
}

fn encode_rgba(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    // No alpha a store picture needs: RGB is a quarter smaller.
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        encoder.set_filter(png::Filter::Adaptive);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
    }
    Ok(out)
}

/// Scale by `num/den`, each new pixel the average of the old ones it
/// covers.
fn shrink(rgba: &[u8], w: u32, h: u32, num: u32, den: u32) -> (Vec<u8>, u32, u32) {
    let nw = (w * num / den).max(1);
    let nh = (h * num / den).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = y * h / nh;
        let y1 = ((y + 1) * h / nh).max(y0 + 1).min(h);
        for x in 0..nw {
            let x0 = x * w / nw;
            let x1 = ((x + 1) * w / nw).max(x0 + 1).min(w);
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let at = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(rgba[at + c]);
                    }
                    n += 1;
                }
            }
            let at = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[at + c] = (sum[c] / n.max(1)) as u8;
            }
        }
    }
    (out, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, w: u32, h: u32, colour: impl Fn(u32, u32) -> [u8; 3]) {
        let rgba: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let [r, g, b] = colour(x, y);
                [r, g, b, 255]
            })
            .collect();
        fs::write(path, encode_rgba(&rgba, w, h).unwrap()).unwrap();
    }

    #[test]
    fn frames_that_look_the_same_are_kept_once_and_blanks_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n);
        // a and b the same screen; c a different one; d blank.
        write_png(&p("0.png"), 60, 120, |x, _| [(x * 4) as u8, 40, 90]);
        write_png(&p("1.png"), 60, 120, |x, _| [(x * 4) as u8, 41, 90]);
        write_png(&p("2.png"), 60, 120, |_, y| [200, (y * 2) as u8, 10]);
        write_png(&p("3.png"), 60, 120, |_, _| [0, 0, 0]);
        let frames = ["0", "1", "2", "3"]
            .iter()
            .map(|n| (p(&format!("{n}.png")), n.to_string()))
            .collect();
        let picked = pick_different(Vec::new(), frames, 3);
        let names: Vec<&str> = picked.iter().map(|(_, m)| m.as_str()).collect();
        assert_eq!(
            names,
            ["0", "2"],
            "the first, then the one unlike it; no repeat, no blank"
        );
    }

    #[test]
    fn a_picture_too_big_for_the_hub_is_shrunk_until_it_fits() {
        // Noise does not compress: 1206x2622 of it is ~9 MB as RGB.
        let mut seed = 7u32;
        let mut rgba = Vec::new();
        for _ in 0..(1206 * 2622) {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            rgba.extend_from_slice(&[(seed >> 16) as u8, (seed >> 8) as u8, seed as u8, 255]);
        }
        let big = encode_rgba(&rgba, 1206, 2622).unwrap();
        assert!(big.len() > UPLOAD_MAX);
        let fitted = fit_for_upload(&big).unwrap();
        assert!(fitted.len() <= UPLOAD_MAX, "{} bytes", fitted.len());
        let (w, h) = png_size(&fitted).unwrap();
        assert!(is_phone_shape(w, h), "still a phone's shape: {w}x{h}");
        assert!(w < 1206);
        // Small enough already: the same bytes.
        assert_eq!(fit_for_upload(&fitted).unwrap(), fitted);
    }
}
