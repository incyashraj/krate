// Every texture in the house, painted from numbers at start: 64 by 64
// pixels a layer, all layers in one array texture, sampled without
// smoothing so the house keeps its chunky look up close.
use crate::math::*;
use alloc::vec;
use alloc::vec::Vec;
use krate::prelude::*;

pub const SIZE: u32 = 256;
/// The patterns are drawn on a 64-unit square; each unit is SIZE/64 pixels.
const BASE: f32 = 64.0;
pub const MIPS: u32 = 9;

pub const PLASTER: u8 = 0;
pub const STRIPE: u8 = 1;
pub const DAMASK: u8 = 2;
pub const FLORAL: u8 = 3;
pub const FLOOR: u8 = 4;
pub const WOOD: u8 = 5;
pub const TILE: u8 = 6;
pub const CHECKER: u8 = 7;
pub const BRICK: u8 = 8;
pub const CONCRETE: u8 = 9;
pub const FABRIC: u8 = 10;
pub const METAL: u8 = 11;
pub const BOARDS: u8 = 12;
pub const CEILING: u8 = 13;
pub const PAPER: u8 = 14;
pub const PORTRAIT: u8 = 15;
pub const FLAT: u8 = 16;
pub const FACE: u8 = 17;
pub const COAT: u8 = 18;
pub const CARPET: u8 = 19;
pub const GLASS: u8 = 20;
pub const SCRAWL: u8 = 21;
pub const DRAWING: u8 = 22;
pub const PANEL: u8 = 23;
pub const RUST: u8 = 24;
pub const DIRT: u8 = 25;
/// People: skin with a soft mottle, cloth with a weave and creases, hair
/// in fine streaks. All near white, so the tint is the colour.
pub const SKIN: u8 = 26;
pub const CLOTH: u8 = 27;
pub const HAIR: u8 = 28;
/// Clipped box or yew: small overlapping leaves, dark between them.
pub const LEAF: u8 = 29;
/// Old carved stone out of doors: rain streaks and moss.
pub const WEATHERED: u8 = 30;
pub const LAYERS: u32 = 31;

fn noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let w = |i: i32| i.rem_euclid(period);
    let a = hash2(w(xi), w(yi), seed);
    let b = hash2(w(xi + 1), w(yi), seed);
    let c = hash2(w(xi), w(yi + 1), seed);
    let d = hash2(w(xi + 1), w(yi + 1), seed);
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    lerp(lerp(a, b, sx), lerp(c, d, sx), sy)
}

/// Tiling fractal noise over the 64-pixel square, 0..1.
fn fbm(x: f32, y: f32, base: i32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut p = base;
    for o in 0..4 {
        let k = p as f32 / BASE;
        sum += amp * noise(x * k, y * k, p, seed + o);
        amp *= 0.5;
        p *= 2;
    }
    sum / 0.9375
}

type Px = [f32; 3];

fn mixc(a: Px, b: Px, t: f32) -> Px {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

fn shade(a: Px, k: f32) -> Px {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn paint(f: impl Fn(f32, f32) -> Px, seed: u32, size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let k = BASE / size as f32;
    for y in 0..size {
        for x in 0..size {
            let c = f((x as f32 + 0.5) * k, (y as f32 + 0.5) * k);
            // A fine grain at the texture's own resolution: paper, plaster,
            // wood fibre all have it.
            let g = 0.98 + 0.02 * hash2(x as i32, y as i32, seed);
            for ch in c {
                out.push((clamp(ch * g, 0.0, 1.0) * 255.0) as u8);
            }
            out.push(255);
        }
    }
    out
}

/// Half the size, each pixel the mean of four.
fn halve(src: &[u8], size: u32) -> Vec<u8> {
    let h = (size / 2).max(1);
    let mut out = Vec::with_capacity((h * h * 4) as usize);
    for y in 0..h {
        for x in 0..h {
            for c in 0..4 {
                let at = |xx: u32, yy: u32| {
                    src[((yy.min(size - 1) * size + xx.min(size - 1)) * 4 + c) as usize] as u32
                };
                let sum = at(2 * x, 2 * y)
                    + at(2 * x + 1, 2 * y)
                    + at(2 * x, 2 * y + 1)
                    + at(2 * x + 1, 2 * y + 1);
                out.push((sum / 4) as u8);
            }
        }
    }
    out
}

/// Grime: darker blotches and a stain that runs down from the top.
fn grime(c: Px, x: f32, y: f32, seed: u32, amount: f32) -> Px {
    let n = fbm(x, y, 4, seed);
    let k = 1.0 - amount * sstep(0.45, 0.85, n);
    shade(c, k * (0.95 + 0.05 * fbm(x * 2.0, y * 2.0, 8, seed + 9)))
}

fn plaster(x: f32, y: f32) -> Px {
    let base = [0.62, 0.6, 0.55];
    grime(shade(base, 0.85 + 0.15 * fbm(x, y, 8, 1)), x, y, 2, 0.35)
}

fn stripe(x: f32, y: f32) -> Px {
    let band = ((x / 8.0) as i32) % 2 == 0;
    let thin = (x as i32 % 8) == 0;
    let c = if thin {
        [0.55, 0.5, 0.3]
    } else if band {
        [0.36, 0.42, 0.33]
    } else {
        [0.42, 0.47, 0.37]
    };
    let peel = sstep(0.72, 0.8, fbm(x, y, 4, 33));
    grime(mixc(c, [0.55, 0.52, 0.45], peel), x, y, 3, 0.4)
}

fn damask(x: f32, y: f32) -> Px {
    // A repeating motif: diamonds with a flower in each.
    let (cx, cy) = ((x % 32.0) - 16.0, (y % 32.0) - 16.0);
    let d = cx.abs() + cy.abs();
    let r = (cx * cx + cy * cy).sqrt();
    let petal = ((cy.atan2(cx) * 4.0).cos() * 0.5 + 0.5) * 6.0 + 2.0;
    let on = (d > 13.0 && d < 15.0) || r < petal;
    let c = if on {
        [0.42, 0.16, 0.14]
    } else {
        [0.3, 0.09, 0.08]
    };
    grime(c, x, y, 4, 0.45)
}

fn floral(x: f32, y: f32) -> Px {
    let (gx, gy) = ((x % 16.0) - 8.0, (y % 16.0) - 8.0);
    let jitter = ((y / 16.0) as i32 % 2) as f32 * 8.0;
    let gx2 = ((x + jitter) % 16.0) - 8.0;
    let dot = (gx2 * gx2 + gy * gy).sqrt() < 2.6;
    let leaf = (gx - gy).abs() < 1.0 && gx.abs() < 5.0;
    let c = if dot {
        [0.55, 0.35, 0.33]
    } else if leaf {
        [0.38, 0.42, 0.28]
    } else {
        [0.6, 0.55, 0.4]
    };
    grime(c, x, y, 5, 0.45)
}

fn planks(x: f32, y: f32, base: Px, seed: u32, width: f32) -> Px {
    let row = (y / width) as i32;
    let offset = hash2(row, 0, seed) * 64.0;
    let seam = (y % width) < 1.0 || ((x + offset) % 64.0) < 1.0;
    let grain = (x * 0.05 + fbm(x, y * 4.0, 4, seed + row as u32) * 3.0).sin() * 0.5 + 0.5;
    let tone = 0.75 + 0.3 * hash2(row, 7, seed);
    let c = shade(base, tone * (0.85 + 0.2 * grain));
    if seam {
        shade(c, 0.45)
    } else {
        c
    }
}

fn wood(x: f32, y: f32) -> Px {
    let g = ((y * 0.35 + fbm(x * 0.3, y, 4, 20) * 6.0).sin() * 0.5 + 0.5) * 0.25;
    shade([0.32, 0.2, 0.12], 0.8 + g + 0.1 * fbm(x, y, 16, 21))
}

fn tile(x: f32, y: f32) -> Px {
    let grout = (x % 16.0) < 1.0 || (y % 16.0) < 1.0;
    let c = if grout {
        [0.35, 0.34, 0.3]
    } else {
        [0.72, 0.74, 0.7]
    };
    // A few hairline cracks, not a crazed glaze.
    let crack = (fbm(x, y, 4, 40) - 0.5).abs() < 0.006 && fbm(x, y, 2, 44) > 0.55;
    let c = if crack { shade(c, 0.6) } else { c };
    grime(c, x, y, 41, 0.3)
}

fn checker(x: f32, y: f32) -> Px {
    let dark = (((x / 16.0) as i32) + ((y / 16.0) as i32)) % 2 == 0;
    let c = if dark {
        [0.16, 0.16, 0.17]
    } else {
        [0.62, 0.6, 0.55]
    };
    grime(c, x, y, 42, 0.4)
}

fn brick(x: f32, y: f32) -> Px {
    let row = (y / 8.0) as i32;
    let off = if row % 2 == 0 { 0.0 } else { 8.0 };
    let mortar = (y % 8.0) < 1.0 || ((x + off) % 16.0) < 1.0;
    if mortar {
        return [0.3, 0.28, 0.25];
    }
    let b = (((x + off) / 16.0) as i32, row);
    let tone = 0.7 + 0.35 * hash2(b.0, b.1, 50);
    grime(shade([0.42, 0.2, 0.14], tone), x, y, 51, 0.5)
}

fn concrete(x: f32, y: f32) -> Px {
    let n = fbm(x, y, 8, 60);
    grime(shade([0.4, 0.4, 0.38], 0.75 + 0.35 * n), x, y, 61, 0.4)
}

fn fabric(x: f32, y: f32) -> Px {
    let tau = core::f32::consts::TAU;
    let weave = 0.9 + 0.1 * ((x * tau * 1.5).sin() * (y * tau * 1.5).cos());
    grime(shade([0.55, 0.5, 0.45], weave), x, y, 70, 0.5)
}

fn metal(x: f32, y: f32) -> Px {
    let brush = 0.85 + 0.15 * hash2(0, y as i32, 80);
    let rust = sstep(0.55, 0.75, fbm(x, y, 8, 81));
    mixc(
        shade([0.55, 0.56, 0.58], brush),
        [0.4, 0.22, 0.1],
        rust * 0.8,
    )
}

fn boards(x: f32, y: f32) -> Px {
    grime(planks(y, x, [0.36, 0.3, 0.24], 90, 12.0), x, y, 91, 0.5)
}

fn ceiling(x: f32, y: f32) -> Px {
    // Old water damage: soft brown blooms with a faint tide line.
    let n = fbm(x, y, 2, 100);
    let stain = sstep(0.55, 0.78, n);
    let tide = (1.0 - ((n - 0.56).abs() * 40.0).min(1.0)) * 0.15;
    let c = shade([0.58, 0.56, 0.5], 0.9 + 0.1 * fbm(x, y, 16, 101));
    let c = mixc(c, [0.45, 0.38, 0.27], stain * 0.45);
    shade(c, 1.0 - tide)
}

fn paper(x: f32, y: f32) -> Px {
    let line = (y as i32 % 6) == 0 && y > 6.0;
    let margin = (x as i32) == 8;
    let c = [0.82, 0.78, 0.66];
    let c = if line {
        [0.55, 0.6, 0.72]
    } else if margin {
        [0.75, 0.45, 0.45]
    } else {
        c
    };
    // Handwriting: dark strokes along the lines.
    let ink = y > 7.0
        && (y as i32 % 6) >= 2
        && (y as i32 % 6) <= 4
        && x > 10.0
        && x < 58.0
        && fbm(x * 2.0, y, 16, 110) > 0.55;
    let c = if ink { [0.15, 0.12, 0.12] } else { c };
    grime(c, x, y, 111, 0.3)
}

fn portrait(x: f32, y: f32) -> Px {
    // A frame, a dark ground, a pale long face whose eyes are holes.
    if !(4.0..60.0).contains(&x) || !(4.0..60.0).contains(&y) {
        return shade(
            [0.45, 0.32, 0.12],
            0.8 + 0.2 * hash2(x as i32, y as i32, 120),
        );
    }
    let (cx, cy) = ((x - 32.0) / 13.0, (y - 28.0) / 19.0);
    let face = cx * cx + cy * cy < 1.0;
    let body = y > 44.0 && (x - 32.0).abs() < 8.0 + (y - 44.0) * 1.2;
    let eye = |ex: f32| {
        let (dx, dy) = ((x - ex) / 3.0, (y - 25.0) / 2.2);
        dx * dx + dy * dy < 1.0
    };
    let mouth = (y - 37.0).abs() < 0.8 && (x - 32.0).abs() < 5.0;
    if face {
        if eye(27.0) || eye(37.0) || mouth {
            return [0.02, 0.01, 0.01];
        }
        return shade([0.7, 0.64, 0.55], 0.8 + 0.2 * fbm(x, y, 8, 121));
    }
    if body {
        return [0.08, 0.07, 0.08];
    }
    shade([0.12, 0.14, 0.1], 0.7 + 0.5 * fbm(x, y, 4, 122))
}

fn face(x: f32, y: f32) -> Px {
    // The Keeper's face: grey, sunken, too long. Black sockets, a mouth
    // stretched open with small teeth, stitches across it.
    let (u, v) = ((x - 32.0) / 32.0, y / 64.0);
    let cheek = (1.0 - ((u.abs() - 0.55) * 4.0).abs()).max(0.0) * sstep(0.45, 0.7, v) * 0.35;
    let wrinkle = ((y * 1.7 + (x * 0.3).sin() * 2.0).sin() * 0.5 + 0.5)
        * sstep(0.05, 0.3, v)
        * (1.0 - sstep(0.3, 0.4, v))
        * 0.25;
    let skin = shade(
        [0.5, 0.48, 0.45],
        (0.78 + 0.3 * fbm(x, y, 8, 130)) * (1.0 - cheek - wrinkle),
    );
    let socket = |ex: f32| {
        let (dx, dy) = ((x - ex) / 8.5, (y - 25.0 - (x - ex).abs() * 0.15) / 7.0);
        dx * dx + dy * dy
    };
    let s = socket(20.0).min(socket(44.0));
    if s < 1.0 {
        return shade([0.03, 0.015, 0.015], 0.5 + 0.5 * s * s);
    }
    // The mouth: a long dark oval, open.
    let (mx, my) = ((x - 32.0) / 13.0, (y - 48.0) / 6.5);
    let m = mx * mx + my * my;
    if m < 1.0 {
        let tooth = ((y - 42.5).abs() < 2.0 || (y - 53.5).abs() < 2.0)
            && (x as i32 % 3) != 0
            && mx.abs() < 0.8;
        if tooth {
            return [0.62, 0.58, 0.42];
        }
        return [0.06, 0.01, 0.01];
    }
    let stitch = (y - 48.0).abs() < 9.0 && m < 1.6 && (x as i32 % 5) == 0;
    if stitch {
        return [0.1, 0.05, 0.04];
    }
    let rim = sstep(1.0, 1.25, s.min(m));
    // Darker toward the edges, so the face sinks into the head.
    let edge = (1.0 - u.abs().powf(3.0)) * (1.0 - sstep(0.85, 1.0, v)) * sstep(0.0, 0.12, v);
    shade(skin, (0.55 + 0.45 * rim) * (0.35 + 0.65 * edge))
}

fn skin(x: f32, y: f32) -> Px {
    // Nearly even: a faint warm blush in places, nothing that reads as dirt.
    let mottle = fbm(x, y, 2, 160);
    let k = 0.95 + 0.04 * mottle;
    mixc(
        [0.96, 0.95, 0.94],
        [0.97, 0.9, 0.88],
        sstep(0.5, 0.8, mottle) * 0.5,
    )
    .map(|c| c * k)
}

fn cloth(x: f32, y: f32) -> Px {
    let tau = core::f32::consts::TAU;
    let weave = 0.97 + 0.03 * ((x * tau * 0.25).sin() * (y * tau * 0.25).sin()).abs();
    // A few soft creases, broken by noise: shading, not a pattern.
    let crease = ((y * 0.15 + fbm(x, y, 2, 170) * 3.0).sin() * 0.5 + 0.5).powf(4.0);
    let worn = fbm(x, y, 4, 171);
    shade(
        [0.92, 0.92, 0.92],
        weave * (0.93 + 0.05 * worn) * (1.0 - crease * 0.08),
    )
}

fn hair(x: f32, y: f32) -> Px {
    // Strands run along v: each column of the square its own shade.
    let strand = noise(x * 0.5, 0.0, 32, 180) * 0.6 + noise(x * 0.25, 3.0, 16, 181) * 0.4;
    let wave = (y * 0.2 + fbm(x, y, 4, 182) * 4.0).sin() * 0.5 + 0.5;
    shade([0.95, 0.95, 0.95], 0.86 + 0.1 * strand + 0.04 * wave)
}

fn coat(x: f32, y: f32) -> Px {
    let fold = ((x * 0.4 + fbm(x, y, 4, 140) * 4.0).sin() * 0.5 + 0.5) * 0.35;
    grime(shade([0.13, 0.12, 0.11], 0.75 + fold), x, y, 141, 0.4)
}

fn carpet(x: f32, y: f32) -> Px {
    let (cx, cy) = ((x % 32.0) - 16.0, (y % 32.0) - 16.0);
    let border = cx.abs().max(cy.abs());
    let c = if (11.0..13.0).contains(&border) {
        [0.5, 0.38, 0.18]
    } else if border < 5.0 {
        [0.25, 0.1, 0.12]
    } else {
        [0.32, 0.12, 0.14]
    };
    grime(
        shade(c, 0.85 + 0.15 * hash2(x as i32, y as i32, 150)),
        x,
        y,
        151,
        0.4,
    )
}

fn glass(x: f32, y: f32) -> Px {
    // Night through dirty glass: a faint sky, the black shapes of trees.
    let sky = mixc([0.08, 0.1, 0.16], [0.02, 0.03, 0.06], y / 64.0);
    let tree = y > 30.0 + 20.0 * fbm(x, 0.0, 8, 160);
    let c = if tree { [0.01, 0.015, 0.02] } else { sky };
    grime(c, x, y, 161, 0.5)
}

fn scrawl(x: f32, y: f32) -> Px {
    // Old wallpaper someone counted days on: rows of five tally marks.
    let c = floral(x, y);
    let gx = x % 16.0;
    let row = (y / 16.0) as i32;
    let in_row = (y % 16.0) > 3.0 && (y % 16.0) < 13.0;
    let mark = in_row && ((gx as i32) % 3 == 0) && gx < 12.0;
    let cross = in_row && ((y % 16.0) - 3.0 - gx * 0.8).abs() < 0.8 && gx < 13.0;
    if (mark || cross) && hash2(x as i32 / 16, row, 170) > 0.25 {
        [0.35, 0.03, 0.03]
    } else {
        c
    }
}

fn drawing(x: f32, y: f32) -> Px {
    // A child's crayon picture: a house, small figures, one tall black one.
    let paper = [0.85, 0.82, 0.72];
    let stick = |cx: f32, top: f32, h: f32, col: Px| -> Option<Px> {
        let head = ((x - cx).powi(2) + (y - top).powi(2)).sqrt() < h * 0.12;
        let body = (x - cx).abs() < 0.8 && y > top && y < top + h * 0.6;
        let legs = y > top + h * 0.6
            && y < top + h
            && ((x - cx).abs() - (y - top - h * 0.6) * 0.5).abs() < 0.9;
        if head || body || legs {
            Some(col)
        } else {
            None
        }
    };
    if let Some(c) = stick(46.0, 14.0, 40.0, [0.05, 0.05, 0.05]) {
        return c;
    }
    for (i, cx) in [14.0f32, 22.0, 30.0].iter().enumerate() {
        let col = [[0.7, 0.2, 0.2], [0.2, 0.3, 0.7], [0.2, 0.6, 0.3]][i];
        if let Some(c) = stick(*cx, 38.0, 18.0, col) {
            return c;
        }
    }
    let roof = y > 4.0 && y < 14.0 && (x - 20.0).abs() < (y - 4.0) * 1.4;
    if roof && (y as i32 % 2 == 0) {
        return [0.6, 0.15, 0.1];
    }
    paper
}

fn panel(x: f32, y: f32) -> Px {
    let frame = (x % 32.0) < 3.0 || (y % 32.0) < 3.0;
    let w = wood(x, y);
    if frame {
        shade(w, 0.6)
    } else {
        shade(w, 0.9)
    }
}

fn rust(x: f32, y: f32) -> Px {
    let n = fbm(x, y, 8, 180);
    mixc([0.3, 0.15, 0.08], [0.45, 0.25, 0.12], n)
}

fn dirt(x: f32, y: f32) -> Px {
    let n = fbm(x, y, 8, 190);
    let stone = hash2(x as i32 / 4, y as i32 / 4, 191) > 0.92;
    let c = shade([0.25, 0.2, 0.15], 0.7 + 0.4 * n);
    if stone {
        shade(c, 1.4)
    } else {
        c
    }
}

fn leaf(x: f32, y: f32) -> Px {
    // Leaves on a jittered grid, each a small tilted oval with a midrib;
    // where several overlap the one on top wins.
    let cell = 6.4f32;
    let (cx, cy) = ((x / cell).floor() as i32, (y / cell).floor() as i32);
    let mut best: Option<(f32, f32, f32)> = None;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (gx, gy) = (cx + dx, cy + dy);
            let w = |i: i32| i.rem_euclid((BASE / cell) as i32);
            for k in 0..2u32 {
                let h1 = hash2(w(gx), w(gy), 300 + k);
                let h2 = hash2(w(gx), w(gy), 310 + k);
                let h3 = hash2(w(gx), w(gy), 320 + k);
                let px = (gx as f32 + h1) * cell;
                let py = (gy as f32 + h2) * cell;
                let a = h3 * core::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                let (ux, uy) = (x - px, y - py);
                let along = ux * c + uy * s;
                let across = -ux * s + uy * c;
                let (ra, rb) = (3.6 + h1 * 1.2, 1.7 + h2 * 0.5);
                let d = (along / ra).powi(2) + (across / rb).powi(2);
                if d < 1.0 {
                    let depth = hash2(w(gx) * 7 + k as i32, w(gy), 330);
                    if best.map(|b| depth > b.0).unwrap_or(true) {
                        let rib = (across.abs() < 0.35) as i32 as f32;
                        best = Some((depth, d, rib));
                    }
                }
            }
        }
    }
    match best {
        Some((depth, d, rib)) => {
            let c = mixc([0.12, 0.22, 0.08], [0.3, 0.42, 0.14], depth);
            let c = mixc(c, [0.36, 0.46, 0.2], rib * 0.3);
            shade(c, 1.05 - d * 0.35)
        }
        None => [0.02, 0.035, 0.015],
    }
}

fn weathered(x: f32, y: f32) -> Px {
    let n = fbm(x, y, 4, 340);
    let base = shade([0.42, 0.42, 0.4], 0.86 + 0.18 * n);
    // Rain runs: soft dark streaks, long in v, narrow in u.
    let streak = noise(x * 0.25, y * 0.03, 16, 341);
    let base = shade(base, 1.0 - (streak - 0.6).max(0.0) * 0.6);
    // Moss in the hollows.
    let moss = fbm(x, y, 4, 342);
    let c = if moss > 0.64 {
        mixc(base, [0.17, 0.2, 0.1], ((moss - 0.64) * 3.0).min(0.7))
    } else {
        base
    };
    grime(c, x, y, 343, 0.3)
}

/// Every layer, one after another, RGBA bytes.
/// Every layer at every mip level: `levels[k]` holds all layers at
/// SIZE >> k, one after another.
pub fn all_layers(size: u32) -> Vec<Vec<u8>> {
    let painters: [fn(f32, f32) -> Px; LAYERS as usize] = [
        plaster,
        stripe,
        damask,
        floral,
        |x, y| planks(x, y, [0.36, 0.24, 0.15], 30, 8.0),
        wood,
        tile,
        checker,
        brick,
        concrete,
        fabric,
        metal,
        boards,
        ceiling,
        paper,
        portrait,
        |_, _| [1.0, 1.0, 1.0],
        face,
        coat,
        carpet,
        glass,
        scrawl,
        drawing,
        panel,
        rust,
        dirt,
        skin,
        cloth,
        hair,
        leaf,
        weathered,
    ];
    let mips = 32 - size.leading_zeros();
    let mut levels: Vec<Vec<u8>> = (0..mips.min(MIPS)).map(|_| Vec::new()).collect();
    for (i, p) in painters.iter().enumerate() {
        let mut img = paint(p, 1000 + i as u32, size);
        let mut size = size;
        for level in levels.iter_mut() {
            level.extend_from_slice(&img);
            if size > 1 {
                img = halve(&img, size);
                size /= 2;
            }
        }
    }
    levels
}
