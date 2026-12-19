// The Keeper, as he is now: Elias Wren, who built the house and tuned its
// piano, forty years on. Too tall, stooped, in the clothes he tuned in:
// an off-white shirt gone yellow and brown, the sleeves rolled, a brown
// waistcoat with a button gone, a red tie pulled loose, trousers that stop
// short of bony ankles, old brogues. His right knee bends backward, his
// left elbow the wrong way, and the right one jumps now and then. His
// neck is long and crooked; the face is stretched grey skin, the left eye
// wide with no lid, the right sewn shut, the nose fallen in, no lips, and
// a jaw that hangs open further than it should and to one side. A tuning
// hammer in his right hand.
//
// Built standing in his own frame, then tipped over whole when he falls.

use crate::draw::Pose;
use crate::math::*;
use crate::mesh::*;
use crate::person::{egg, frame, reach, shell};
use crate::tex;
use core::f32::consts::{FRAC_PI_2, PI};
use krate::prelude::*;

const SHIRT: [f32; 3] = [0.3, 0.27, 0.2];
const WAISTCOAT: [f32; 3] = [0.17, 0.105, 0.06];
const TROUSERS: [f32; 3] = [0.13, 0.12, 0.105];
const TIE: [f32; 3] = [0.3, 0.05, 0.045];
const SKIN: [f32; 3] = [0.3, 0.295, 0.275];
const FACE: [f32; 3] = [0.42, 0.41, 0.38];

fn g(x: f32, w: f32) -> f32 {
    (-(x * x) / w).exp()
}

/// Old stains, by where on him a point is (his own frame, so they stay put
/// as he walks): 0 clean, 1 soaked.
fn stain(x: f32, y: f32, z: f32) -> f32 {
    let a = (x * 13.1 + y * 7.3).sin()
        * (y * 11.7 - z * 9.1 + 1.3).sin()
        * (z * 12.9 + x * 5.7 + 2.1).sin();
    sstep(-0.05, 0.3, a)
}

fn blood(x: f32, y: f32, z: f32) -> f32 {
    let a = (x * 21.0 + 0.4).sin() * (y * 17.0 + z * 3.0).sin() * (z * 19.0 - x * 7.0 + 0.9).sin();
    sstep(0.1, 0.4, a)
}

pub fn keeper(m: &mut Mesh, pos: V3, yaw: f32, pose: Pose, room: u8) {
    let fwd = look_dir(yaw, 0.0);
    let right = v3(-fwd.z, 0.0, fwd.x).norm();
    let up = v3(0.0, 1.0, 0.0);
    let s0 = m.verts();
    let t = pose.t;
    let (reach_k, kneel, reel, listen) = (pose.reach, pose.kneel, pose.reel, pose.listen);

    let cloth = |c: [f32; 3]| mtl(tex::CLOTH, c).density(2.0).room(room);
    let skin = mtl(tex::SKIN, SKIN).density(2.0).room(room);
    let thread = mtl(tex::FLAT, [0.05, 0.035, 0.025]).room(room);
    let brass = mtl(tex::METAL, [0.5, 0.36, 0.14]).room(room);
    let leather = mtl(tex::FLAT, [0.075, 0.042, 0.025]).room(room);

    // The stoop: how far forward his spine sits at a height. He leans in
    // further when he lunges, kneels to look under things, and rocks back
    // when he reels.
    let hunch = 0.16 + reach_k * 0.22 + kneel * 0.35 - reel * 0.28;
    let sink = kneel * 0.5;
    let lean = |y: f32| -> f32 {
        let u = ((y - 1.1) / 0.85).max(0.0);
        hunch * 0.42 * u * u.sqrt()
    };
    let sway = if pose.still {
        (t * 0.7).sin() * 0.012 * (0.4 + listen)
    } else {
        0.0
    };
    let body = |x: f32, y: f32, z: f32| -> V3 {
        let yy = y - if y > 0.9 { sink } else { sink * y / 0.9 };
        let out = ((y - 1.1) / 0.9).clamp(0.0, 1.2);
        pos.add(right.scale(x + sway * (y / 2.0) + pose.peek * 0.3 * out * out.sqrt()))
            .add(up.scale(yy))
            .add(fwd.scale(z + lean(y) - reel * 0.12))
    };

    // ---- legs -----------------------------------------------------------
    let swing = pose.stride.sin();
    let lift = pose.stride.cos().max(0.0);
    let roll = swing * 0.035;
    for side in [-1.0f32, 1.0] {
        let drag = side > 0.0;
        let hip = body(side * 0.105, 1.15 + if drag { -roll } else { roll }, -0.02);
        let step = swing * if drag { -0.5 } else { 1.0 };
        let raise = if drag || step < 0.0 {
            0.0
        } else {
            lift * 0.13 + reach_k * lift * 0.08
        };
        let ankle = pos
            .add(right.scale(side * 0.12))
            .add(up.scale(0.09 + raise))
            .add(fwd.scale(step * (0.34 + reach_k * 0.14) - reel * 0.12));
        // The right knee goes back, as no knee should; to show it the
        // right leg never quite straightens.
        let (l1, l2) = (0.56, 0.52);
        let ankle = if drag {
            hip.add(ankle.sub(hip).norm().scale(ankle.sub(hip).len().min(1.035)))
        } else {
            ankle
        };
        let bend = if drag {
            fwd.scale(-1.0).add(right.scale(0.15))
        } else {
            fwd.add(right.scale(side * 0.1))
        };
        let knee = reach(hip, ankle, l1, l2, bend);
        // Trousers: loose on the thigh, too short at the ankle.
        shell(
            m,
            hip.add(up.scale(0.04)),
            knee,
            fwd,
            &[
                (0.0, 0.08, 0.08, 0.0),
                (0.5, 0.072, 0.07, 0.0),
                (1.0, 0.06, 0.062, 0.0),
            ],
            10,
            &|_, a| 0.04 * (a * 3.0 + side).sin(),
            cloth(TROUSERS),
        );
        let cuff = knee.lerp(ankle, 0.8);
        shell(
            m,
            knee.sub(ankle.sub(knee).norm().scale(0.03)),
            cuff,
            fwd,
            &[
                (0.0, 0.062, 0.064, 0.0),
                (0.6, 0.056, 0.058, 0.0),
                (1.0, 0.058, 0.06, 0.0),
            ],
            10,
            &|_, _| 0.0,
            cloth(TROUSERS),
        );
        // A bare shin of bone, and the knob of the ankle.
        m.tube(
            cuff.sub(ankle.sub(knee).norm().scale(0.04)),
            ankle,
            0.027,
            0.024,
            8,
            fwd,
            skin,
        );
        let (er, ef) = frame(up, right);
        egg(
            m,
            ankle.add(right.scale(side * 0.018)),
            er,
            up,
            ef,
            (0.017, 0.02, 0.017),
            4,
            8,
            skin,
        );
        // An old brogue, the dragged one turned out.
        let out: f32 = if drag { 0.4 } else { 0.08 };
        let toe_dir = fwd
            .scale(out.cos())
            .add(right.scale(side * out.sin()))
            .norm();
        let heel = ankle.sub(up.scale(0.055)).sub(toe_dir.scale(0.06));
        let toe = heel.add(toe_dir.scale(0.3)).sub(up.scale(0.012));
        shell(
            m,
            heel,
            toe,
            up,
            &[
                (0.0, 0.03, 0.04, 0.0),
                (0.15, 0.042, 0.046, 0.0),
                (0.55, 0.036, 0.048, 0.0),
                (0.85, 0.028, 0.044, 0.0),
                (1.0, 0.0, 0.0, 0.0),
            ],
            10,
            &|_, _| 0.0,
            leather,
        );
        let mid = heel.lerp(toe, 0.5).sub(up.scale(0.034));
        let side_dir = up.cross(toe_dir).norm();
        m.obox(
            mid,
            side_dir.scale(0.047),
            up.scale(0.008),
            toe_dir.scale(0.16),
            mtl(tex::FLAT, [0.03, 0.02, 0.015]).room(room),
        );
    }

    // ---- body ------------------------------------------------------------
    let ring = |h: f32, rx: f32, rz: f32| -> (f32, f32, f32, f32) {
        let p = body(0.0, h, 0.0);
        (p.y - pos.y, rx, rz, p.sub(pos).dot(fwd))
    };
    // Trousers up over the hips, a belt.
    let seat = [
        ring(1.0, 0.13, 0.095),
        ring(1.09, 0.13, 0.092),
        ring(1.16, 0.124, 0.088),
    ];
    m.lathe(pos, right, up, fwd, &seat, 20, &|_, _| 0.0, cloth(TROUSERS));
    // The shirt, over a body with nothing much in it.
    let shirt = [
        ring(1.1, 0.122, 0.085),
        ring(1.22, 0.113, 0.08),
        ring(1.36, 0.118, 0.084),
        ring(1.5, 0.137, 0.093),
        ring(1.64, 0.152, 0.098),
        ring(1.76, 0.162, 0.098),
        ring(1.85, 0.158, 0.088),
        ring(1.91, 0.11, 0.068),
        ring(1.95, 0.055, 0.048),
    ];
    let folds = |ri: usize, a: f32| -> f32 {
        0.045 * (a * 5.0 + ri as f32 * 1.9).sin() * if ri < 3 { 1.0 } else { 0.6 }
            + 0.02 * (a * 11.0 + ri as f32).sin()
    };
    m.lathe(pos, right, up, fwd, &shirt, 24, &folds, cloth(SHIRT));
    // The waistcoat, open in a V at the top so the shirt and tie show.
    let wc = [
        ring(1.08, 0.13, 0.092),
        ring(1.24, 0.122, 0.088),
        ring(1.4, 0.128, 0.092),
        ring(1.52, 0.142, 0.098),
        ring(1.56, 0.144, 0.098),
    ];
    m.lathe(pos, right, up, fwd, &wc, 24, &|_, _| 0.06, cloth(WAISTCOAT));
    // Above that the waistcoat goes up over the shoulders in two panels,
    // open in a V down to the top button, so the shirt and tie show.
    for side in [-1.0f32, 1.0] {
        let mut prev: Option<[V3; 6]> = None;
        for j in 0..=4 {
            let u = j as f32 / 4.0;
            let h = 1.55 + u * 0.3;
            let (rx, rz) = (lerp(0.144, 0.16, u), lerp(0.098, 0.095, u));
            // Inner edge of the panel moves out as it rises; outer edge
            // wraps round the side.
            let inner = 0.012 + u * 0.085;
            let r = ring(h, 0.0, 0.0);
            let surf = |x: f32| -> V3 {
                let f = (1.0 - (x / rx).powi(2)).max(0.0).sqrt();
                pos.add(up.scale(r.0))
                    .add(fwd.scale(r.3 + rz * f * 1.08 + 0.002))
                    .add(right.scale(side * x * 1.06))
            };
            let mut row = [v3(0.0, 0.0, 0.0); 6];
            for (c, p) in row.iter_mut().enumerate() {
                *p = surf(lerp(inner, rx * 0.98, c as f32 / 5.0));
            }
            if let Some(low) = prev {
                let mt = cloth(WAISTCOAT);
                for c in 0..5 {
                    let (pa, pb, a, b) = (low[c], low[c + 1], row[c], row[c + 1]);
                    let mid = pa.lerp(b, 0.5).sub(body(0.0, h, 0.0));
                    let n = mid.sub(up.scale(mid.dot(up))).norm();
                    let quad = if side > 0.0 {
                        [pb, pa, a, b]
                    } else {
                        [pa, pb, b, a]
                    };
                    for k in [0usize, 1, 2, 0, 2, 3] {
                        m.vert(quad[k], n, (k as f32 * 0.3, h * 2.0), &mt);
                    }
                }
            }
            prev = Some(row);
        }
    }
    // Its two points at the front, below the belt line.
    for side in [-1.0f32, 1.0] {
        let a = body(side * 0.05, 1.1, 0.1);
        let b = body(side * 0.03, 1.02, 0.102);
        m.tube(a, b, 0.032, 0.004, 6, right, cloth(WAISTCOAT));
    }
    // Brass buttons, one gone and its thread left hanging.
    for (i, h) in [1.18f32, 1.3, 1.42, 1.54].into_iter().enumerate() {
        let r = ring(h, 0.0, 0.0);
        let rz = [0.09f32, 0.089, 0.094, 0.105][i] * 1.06;
        let c = pos.add(up.scale(r.0)).add(fwd.scale(r.3 + rz + 0.003));
        if i == 2 {
            m.tube(
                c,
                c.sub(up.scale(0.025)).add(right.scale(0.006)),
                0.0012,
                0.0008,
                3,
                fwd,
                thread,
            );
            continue;
        }
        let (br, bf) = frame(fwd, right);
        egg(m, c, br, fwd, bf, (0.009, 0.004, 0.009), 3, 8, brass);
    }
    // The collar, and the tie pulled loose and off to one side.
    let neck_base = body(0.0, 1.95, 0.0);
    for side in [-1.0f32, 1.0] {
        let c = body(side * 0.04, 1.93, 0.055);
        m.obox(
            c,
            right.scale(0.03).add(up.scale(side * -0.01)),
            up.scale(0.022),
            fwd.scale(0.006).add(right.scale(side * 0.004)),
            cloth(SHIRT),
        );
    }
    let knot = body(0.018, 1.88, 0.092);
    m.obox(
        knot,
        right.scale(0.017),
        up.scale(0.018),
        fwd.scale(0.012),
        cloth(TIE),
    );
    let tie_end = body(0.01, 1.6, 0.112);
    let tie_mid = knot.lerp(tie_end, 0.5);
    m.obox(
        tie_mid,
        right.scale(0.022),
        tie_end.sub(knot).scale(0.5),
        fwd.scale(0.003),
        cloth(TIE),
    );

    // ---- arms ------------------------------------------------------------
    let pop = {
        let c = (t * 0.27).fract();
        if c < 0.06 {
            (c / 0.06 * PI).sin()
        } else {
            0.0
        }
    };
    for side in [-1.0f32, 1.0] {
        let shoulder = body(
            side * 0.205,
            1.86 + if side > 0.0 { -0.04 } else { 0.015 },
            -0.01,
        );
        let (l1, l2) = (0.44, 0.46);
        // Where the hand wants to be: hanging by him, out after someone,
        // up at his face when the spray hits, held a little out when he
        // listens.
        let hang = body(
            side * 0.27,
            if side < 0.0 { 1.04 } else { 0.9 },
            0.05 - swing * side * 0.12,
        );
        let grab = body(side * 0.2, 1.55, 0.95);
        let face = body(side * 0.05, 2.05, 0.2);
        let cup = body(side * 0.36, 1.25, 0.12);
        let mut hand_at = hang.lerp(grab, reach_k);
        hand_at = hand_at.lerp(cup, listen * if side < 0.0 { 1.0 } else { 0.3 });
        hand_at = hand_at.lerp(face, reel);
        let grip = if side < 0.0 { pose.grip } else { None };
        if let Some(g) = grip {
            hand_at = g.0;
        }
        // Looking round a frame, the arm on that side is drawn in across
        // his chest, behind the wall, so only the face shows at the gap.
        if pose.peek.abs() > 0.2 && side * pose.peek > 0.0 {
            hand_at = body(-side * 0.06, 1.5, 0.14);
        }
        if side > 0.0 {
            hand_at = hand_at.add(right.scale(pop * 0.05));
        }
        // The left elbow bends forward; the right goes back like anyone's,
        // and jumps out sideways now and then.
        let bend = if side < 0.0 {
            fwd.add(right.scale(side * 0.4)).add(up.scale(0.2))
        } else {
            fwd.scale(-1.0).add(right.scale(side * (0.4 + pop * 2.0)))
        };
        let (elbow, wrist) = match grip {
            Some(g) => (g.1, g.0),
            None => {
                let e = reach(shoulder, hand_at, l1, l2, bend);
                (e, e.add(hand_at.sub(e).norm().scale(l2)))
            }
        };
        // A shoulder under the shirt, the sleeve rolled to the elbow.
        let (sr, sf) = frame(up, right);
        egg(
            m,
            shoulder,
            sr,
            up,
            sf,
            (0.052, 0.05, 0.05),
            5,
            10,
            cloth(SHIRT),
        );
        shell(
            m,
            shoulder,
            shoulder.lerp(elbow, 0.86),
            fwd,
            &[
                (0.0, 0.046, 0.046, 0.0),
                (0.5, 0.04, 0.04, 0.0),
                (1.0, 0.037, 0.037, 0.0),
            ],
            10,
            &|ri, a| 0.07 * (a * 3.0 + ri as f32 * 2.0).sin() + 0.03 * (a * 7.0).sin(),
            cloth(SHIRT),
        );
        let roll_at = shoulder.lerp(elbow, 0.8);
        m.tube(
            roll_at,
            shoulder.lerp(elbow, 0.97),
            0.046,
            0.045,
            10,
            fwd,
            cloth(SHIRT),
        );
        // A bare forearm, all tendon, and the knob of the elbow.
        let (er, ef) = frame(up, right);
        egg(m, elbow, er, up, ef, (0.03, 0.03, 0.03), 4, 8, skin);
        m.tube(elbow, wrist, 0.03, 0.02, 8, fwd, skin);
        let along = wrist.sub(elbow).norm();
        let off = along.cross(up).norm().scale(0.014);
        m.tube(
            elbow.add(off),
            wrist.add(off.scale(0.6)),
            0.007,
            0.005,
            5,
            up,
            skin,
        );
        match grip {
            // Round the frame: the hand turned flat to the wall, the long
            // fingers laid along it.
            Some(g) => hand(m, wrist, g.2, g.3, fwd, side, t, true, 0.0, room, false),
            None => hand(
                m,
                wrist,
                along,
                right.scale(-side),
                fwd,
                side,
                t,
                pose.still,
                reel,
                room,
                side > 0.0,
            ),
        }
    }

    // ---- neck and head ---------------------------------------------------
    let n0 = neck_base;
    let tilt0 = 0.28 + listen * 0.35 + (t * 0.5).sin() * 0.04 - pose.peek * 0.9;
    let n1 = n0
        .add(up.scale(0.085))
        .add(right.scale(0.03 + pose.peek * 0.3))
        .add(fwd.scale(0.035 + reach_k * 0.03));
    let n2 = n1
        .add(up.scale(0.07))
        .add(right.scale(-0.012 + tilt0 * 0.06 + pose.peek * 0.25))
        .add(fwd.scale(0.03 + reach_k * 0.04));
    m.tube(n0, n1, 0.05, 0.043, 10, fwd, skin);
    m.tube(n1, n2, 0.043, 0.04, 10, fwd, skin);
    let (ar, af) = frame(n1.sub(n0).norm(), right);
    egg(
        m,
        n0.lerp(n1, 0.55).add(fwd.scale(0.032)),
        ar,
        n1.sub(n0).norm(),
        af,
        (0.012, 0.016, 0.012),
        4,
        6,
        skin,
    );
    // The head turned on its own, rolled over, thrown back when he reels.
    let (hs, hc) = pose.head.sin_cos();
    let hf0 = fwd.scale(hc).sub(right.scale(hs)).norm();
    let hr0 = v3(-hf0.z, 0.0, hf0.x).norm();
    let (ts, tc) = tilt0.sin_cos();
    let hr1 = hr0.scale(tc).add(up.scale(ts));
    let hu1 = up.scale(tc).sub(hr0.scale(ts));
    let back = reel * 0.6 - reach_k * 0.15 + kneel * 0.2;
    let (ps, pc) = back.sin_cos();
    let hf = hf0.scale(pc).add(hu1.scale(ps)).norm();
    let hu = hu1.scale(pc).sub(hf0.scale(ps)).norm();
    let hr = hr1;
    let hcen = n2.add(hu.scale(0.1)).add(hf.scale(0.01));
    // Two cords of neck standing out from behind the ears to the collar.
    for side in [-1.0f32, 1.0] {
        let ear = hcen
            .add(hr.scale(side * 0.07))
            .sub(hu.scale(0.04))
            .sub(hf.scale(0.02));
        let low = n0.add(right.scale(side * 0.03)).add(fwd.scale(0.04));
        m.tube(ear, low, 0.009, 0.008, 5, fwd, skin);
    }
    head(m, hcen, hr, hu, hf, t, room);

    // ---- age and stains, baked into the colour ---------------------------
    let mut i = s0 * FLOATS;
    while i + FLOATS <= m.v.len() {
        let p = v3(m.v[i], m.v[i + 1], m.v[i + 2]).sub(pos);
        let (lx, ly, lz) = (p.dot(right), p.dot(up), p.dot(fwd));
        let layer = m.v[i + 7] as u8;
        if layer == tex::CLOTH {
            let s = stain(lx, ly, lz);
            let b = blood(lx, ly, lz) * sstep(1.3, 1.85, ly) * sstep(0.0, 0.06, lz);
            let grime = 1.0 - 0.35 * sstep(0.6, 0.1, ly);
            let mix3 = |c: f32, k: f32, tgt: f32| c * (1.0 - k + k * tgt);
            m.v[i + 12] = mix3(m.v[i + 12], s * 0.8, 0.62) * grime;
            m.v[i + 13] = mix3(m.v[i + 13], s * 0.8, 0.46) * grime;
            m.v[i + 14] = mix3(m.v[i + 14], s * 0.8, 0.26) * grime;
            m.v[i + 12] *= 1.0 - b * 0.35;
            m.v[i + 13] *= 1.0 - b * 0.7;
            m.v[i + 14] *= 1.0 - b * 0.72;
            // Darker patches where it has soaked through.
            let dk = 1.0 - 0.5 * sstep(0.2, 0.42, stain(lx * 1.9 + 0.7, ly * 1.6, lz * 1.9));
            m.v[i + 12] *= dk;
            m.v[i + 13] *= dk;
            m.v[i + 14] *= dk;
        } else if layer == tex::SKIN || layer == tex::FACE {
            // Blotched grey, darker in the creases of the joints.
            let s = stain(lx * 1.7, ly * 1.7, lz * 1.7);
            let k = 1.0 - 0.3 * s;
            m.v[i + 12] *= k;
            m.v[i + 13] *= k * 0.97;
            m.v[i + 14] *= k * 0.95;
        }
        let k = pose.shade;
        // Seen at the edge of the light (a hand round a frame, a face in a
        // gap), his skin keeps a little pallor of its own so it reads.
        if k > 1.0 && (layer == tex::SKIN || layer == tex::FACE) {
            m.v[i + 10] = m.v[i + 10].max((k - 1.0) * 2.4);
        }
        let k = k.min(1.0);
        m.v[i + 12] *= k;
        m.v[i + 13] *= k;
        m.v[i + 14] *= k;
        m.v[i + 10] *= k;
        i += FLOATS;
    }

    // ---- the fall: tipped over backward at the heels ---------------------
    if pose.fall > 0.001 {
        let th = pose.fall * 1.48;
        let (s, c) = th.sin_cos();
        let pivot = pos.sub(fwd.scale(0.12));
        let lift = 0.13 * s;
        let mut i = s0 * FLOATS;
        while i + FLOATS <= m.v.len() {
            for (o, is_p) in [(0usize, true), (4usize, false)] {
                let q = v3(m.v[i + o], m.v[i + o + 1], m.v[i + o + 2]);
                let d = if is_p { q.sub(pivot) } else { q };
                let (x, y, z) = (d.dot(right), d.dot(up), d.dot(fwd));
                let ny = y * c + z * s;
                let nz = z * c - y * s;
                let mut r = right.scale(x).add(up.scale(ny)).add(fwd.scale(nz));
                if is_p {
                    r = r.add(pivot).add(up.scale(lift));
                }
                m.v[i + o] = r.x;
                m.v[i + o + 1] = r.y;
                m.v[i + o + 2] = r.z;
            }
            i += FLOATS;
        }
    }
}

/// A long hand with knuckles: the right one shut round the handle of a
/// tuning hammer, the left open, fingers that will not keep still.
#[allow(clippy::too_many_arguments)]
fn hand(
    m: &mut Mesh,
    wrist: V3,
    along: V3,
    inward: V3,
    fwd: V3,
    side: f32,
    t: f32,
    still: bool,
    reel: f32,
    room: u8,
    hammer: bool,
) {
    let skin = mtl(tex::SKIN, SKIN).density(2.0).room(room);
    let nail = mtl(tex::FLAT, [0.32, 0.27, 0.16]).room(room);
    // The palm's frame: down the hand, across the knuckles, out of the palm.
    let palm_n = inward.sub(along.scale(inward.dot(along))).norm();
    let across = along.cross(palm_n).norm();
    let palm = wrist.add(along.scale(0.055));
    m.obox(
        palm,
        across.scale(0.036),
        along.scale(0.05),
        palm_n.scale(0.014),
        skin,
    );
    let twitch = (t * if still { 6.0 } else { 2.5 } + side).sin() * if still { 0.25 } else { 0.08 };
    let curl_all = if hammer { 1.3 } else { 0.35 + reel * 0.6 };
    for f in 0..4 {
        let fi = f as f32 - 1.5;
        let base = palm.add(along.scale(0.05)).add(across.scale(fi * 0.018));
        let lens = [0.055f32, 0.04, 0.032];
        let curl = curl_all + twitch * fi * 0.3 + (f as f32) * 0.05;
        let mut p = base;
        let mut d = along.add(across.scale(fi * 0.06)).norm();
        for (j, l) in lens.into_iter().enumerate() {
            let a = curl * 0.5 * (j as f32 + 1.0) * 0.6;
            let (s, c) = a.sin_cos();
            let dir = d.scale(c).add(palm_n.scale(s)).norm();
            let q = p.add(dir.scale(l));
            m.tube(
                p,
                q,
                0.0095 - j as f32 * 0.0012,
                0.0085 - j as f32 * 0.0015,
                6,
                across,
                skin,
            );
            if j == 2 {
                m.tube(
                    q.sub(dir.scale(0.008)),
                    q.add(dir.scale(0.004)),
                    0.006,
                    0.003,
                    4,
                    across,
                    nail,
                );
            }
            p = q;
            d = dir;
        }
    }
    // The thumb, along the front.
    let tb = palm
        .add(across.scale(-0.03 * side.signum() * -1.0))
        .sub(along.scale(0.02));
    let td = along.add(palm_n.scale(0.6)).add(fwd.scale(0.2)).norm();
    m.tube(tb, tb.add(td.scale(0.05)), 0.011, 0.009, 6, across, skin);
    m.tube(
        tb.add(td.scale(0.05)),
        tb.add(td.scale(0.085)),
        0.009,
        0.006,
        6,
        across,
        skin,
    );
    if hammer {
        // A tuning hammer: a wooden handle in the fist, the steel shaft
        // and its star socket standing out below.
        let grip = palm.add(along.scale(0.06)).add(palm_n.scale(0.025));
        let h_axis = across;
        let wood = mtl(tex::WOOD, [0.35, 0.2, 0.1]).room(room);
        m.tube(
            grip.sub(h_axis.scale(0.06)),
            grip.add(h_axis.scale(0.06)),
            0.016,
            0.016,
            8,
            along,
            wood,
        );
        let steel = mtl(tex::METAL, [0.4, 0.4, 0.42]).room(room);
        let shaft0 = grip.add(h_axis.scale(0.06));
        let shaft1 = shaft0.add(along.scale(0.11));
        m.tube(shaft0, shaft1, 0.006, 0.006, 6, palm_n, steel);
        m.tube(
            shaft1,
            shaft1.add(along.scale(0.03)),
            0.011,
            0.011,
            8,
            palm_n,
            steel,
        );
    }
}

/// His face, worst of all: a long bald skull with grey skin stretched over
/// it, a nose fallen in to two slits, no lips over the teeth, the jaw hung
/// open and off to one side with strings of skin across the gap, the left
/// eye wide open with no lid and the right sewn shut.
#[allow(clippy::too_many_arguments)]
fn head(m: &mut Mesh, c: V3, hr: V3, hu: V3, hf: V3, t: f32, room: u8) {
    let face = mtl(tex::SKIN, FACE).density(2.0).room(room);
    let skin = mtl(tex::SKIN, SKIN).density(2.0).room(room);
    let dark = mtl(tex::FLAT, [0.01, 0.006, 0.006]).room(room);
    // The inside of the mouth gives no shine back.
    let hollow = mtl(tex::CARPET, [0.008, 0.004, 0.004]).room(room);
    let gum = mtl(tex::COAT, [0.24, 0.06, 0.055]).density(3.0).room(room);
    let tooth = mtl(tex::FLAT, [0.46, 0.4, 0.27]).room(room);
    let thread = mtl(tex::FLAT, [0.04, 0.03, 0.02]).room(room);
    let s0 = m.verts();
    // The skull from the upper teeth up: (height, half width, half depth,
    // forward). Taller than a head should be.
    let rings = [
        (-0.07f32, 0.0f32, 0.0f32, -0.02f32),
        (-0.068, 0.058, 0.07, -0.01),
        (-0.055, 0.074, 0.094, 0.0),
        (-0.02, 0.088, 0.108, -0.005),
        (0.022, 0.095, 0.112, -0.01),
        (0.062, 0.1, 0.116, -0.015),
        (0.1, 0.101, 0.118, -0.02),
        (0.14, 0.094, 0.113, -0.028),
        (0.178, 0.077, 0.096, -0.035),
        (0.205, 0.05, 0.066, -0.04),
        (0.22, 0.02, 0.026, -0.04),
        (0.224, 0.0, 0.0, -0.04),
    ];
    // Front is a = pi/2; his left (-hr) is past it, toward pi.
    let (el, er) = (FRAC_PI_2 + 0.42, FRAC_PI_2 - 0.42);
    let carve = |ri: usize, a: f32| -> f32 {
        let front = a.sin().max(0.0);
        let mut k = 0.0;
        match ri {
            3 => {
                // The nose gone: a hollow where it was. Cheeks fallen in.
                k -= 0.1 * g(a - FRAC_PI_2, 0.03);
                k -= 0.12 * (g(a - FRAC_PI_2 - 0.8, 0.06) + g(a - FRAC_PI_2 + 0.8, 0.06));
            }
            2 => {
                k -= 0.08 * (g(a - FRAC_PI_2 - 0.75, 0.06) + g(a - FRAC_PI_2 + 0.75, 0.06));
                k -= 0.05 * g(a - FRAC_PI_2, 0.05);
            }
            4 => {
                // The sockets: the left deep and torn wide, the right shut.
                k -= 0.2 * g(a - el, 0.035) + 0.11 * g(a - er, 0.025);
                k -= 0.04 * g(a - FRAC_PI_2, 0.02);
            }
            5 => {
                // A brow ridge standing over them.
                k += 0.025 * (g(a - el, 0.05) + g(a - er, 0.05));
                k -= 0.06 * g(a - el, 0.015);
            }
            6 | 7 => {
                // Hollow temples.
                k -= 0.06 * (g(a - FRAC_PI_2 - 1.25, 0.05) + g(a - FRAC_PI_2 + 1.25, 0.05));
            }
            _ => {}
        }
        k * front.max(0.25)
    };
    m.lathe(c, hr, hu, hf, &rings, 26, &carve, face);
    // The baked shade: dark in the sockets, under the brow and round the
    // hole of the nose.
    let eye_l = c
        .sub(hr.scale(0.043))
        .add(hu.scale(0.024))
        .add(hf.scale(0.08));
    let eye_r = c
        .add(hr.scale(0.043))
        .add(hu.scale(0.024))
        .add(hf.scale(0.085));
    let nose = c.sub(hu.scale(0.02)).add(hf.scale(0.1));
    {
        let mut i = s0 * FLOATS;
        while i + FLOATS <= m.v.len() {
            let p = v3(m.v[i], m.v[i + 1], m.v[i + 2]);
            let mut k = 1.0;
            for (e, w) in [(eye_l, 0.0005f32), (eye_r, 0.0004)] {
                let d = p.sub(e);
                k -= 0.5 * (-(d.dot(d)) / w).exp();
            }
            let d = p.sub(nose);
            k -= 0.4 * (-(d.dot(d)) / 0.0003).exp();
            let k = k.max(0.35);
            m.v[i + 12] *= k;
            m.v[i + 13] *= k;
            m.v[i + 14] *= k;
            i += FLOATS;
        }
    }
    // Two slits for a nose.
    for side in [-1.0f32, 1.0] {
        let p = nose.add(hr.scale(side * 0.009)).sub(hf.scale(0.006));
        m.obox(
            p,
            hr.scale(0.003).add(hu.scale(side * 0.002)),
            hu.scale(0.013),
            hf.scale(0.006),
            dark,
        );
    }
    // The left eye: too big, bloodshot, nothing to close over it, the pupil
    // a pinprick that catches the light.
    {
        let e = eye_l.sub(hf.scale(0.004));
        let (rr, rf) = frame(hu, hr);
        egg(
            m,
            e,
            rr,
            hu,
            rf,
            (0.022, 0.021, 0.022),
            6,
            12,
            mtl(tex::FLAT, [0.78, 0.66, 0.6]).glow(0.35).room(room),
        );
        let front = e.add(hf.scale(0.021));
        let (pr, pf) = frame(hf, hr);
        egg(m, front, pr, hf, pf, (0.0045, 0.002, 0.0045), 3, 8, dark);
        m.obox(
            front.add(hf.scale(0.0022)),
            hr.scale(0.0012),
            hu.scale(0.0012),
            hf.scale(0.0005),
            mtl(tex::FLAT, [1.0, 0.9, 0.7]).glow(2.5).room(room),
        );
        // Veins over the white, and a raw red rim where a lid should be.
        let vein = mtl(tex::FLAT, [0.45, 0.06, 0.05]).room(room);
        for v in 0..5 {
            let a = v as f32 * 1.3 + 0.4;
            let dir = hr.scale(a.cos()).add(hu.scale(a.sin()));
            let p0 = e.add(dir.scale(0.019)).add(hf.scale(0.01));
            let p1 = e.add(dir.scale(0.009)).add(hf.scale(0.019));
            m.tube(p0, p1, 0.0012, 0.0006, 3, hf, vein);
        }
        let mut prev: Option<V3> = None;
        for s in 0..=12 {
            let a = s as f32 / 12.0 * PI * 2.0;
            let p = e
                .add(hr.scale(a.cos() * 0.024))
                .add(hu.scale(a.sin() * 0.022))
                .add(hf.scale(0.012));
            if let Some(q) = prev {
                m.tube(
                    q,
                    p,
                    0.004,
                    0.004,
                    4,
                    hf,
                    mtl(tex::COAT, [0.34, 0.09, 0.08]).room(room),
                );
            }
            prev = Some(p);
        }
    }
    // The right eye, sewn shut with black thread.
    {
        let e = eye_r;
        let (rr, rf) = frame(hu, hr);
        egg(
            m,
            e,
            rr,
            hu,
            rf,
            (0.021, 0.012, 0.012),
            4,
            10,
            skin.tint([0.36, 0.3, 0.29]),
        );
        let slit = e.add(hf.scale(0.012));
        m.obox(
            slit,
            hr.scale(0.017),
            hu.scale(0.0012),
            hf.scale(0.001),
            dark,
        );
        for s in 0..4 {
            let x = (s as f32 - 1.5) * 0.009;
            let mid = slit.add(hr.scale(x)).add(hf.scale(0.001));
            for d in [-1.0f32, 1.0] {
                let a = mid.add(hr.scale(-0.004)).add(hu.scale(d * 0.006));
                let b = mid.add(hr.scale(0.004)).add(hu.scale(-d * 0.006));
                m.tube(a, b, 0.0013, 0.0013, 3, hf, thread);
            }
        }
    }
    // Ears, small and flat to the skull.
    for side in [-1.0f32, 1.0] {
        let p = c
            .add(hr.scale(side * 0.098))
            .add(hu.scale(0.015))
            .sub(hf.scale(0.01));
        let (er_, ef_) = frame(hu, hf);
        egg(m, p, er_, hu, ef_, (0.02, 0.03, 0.008), 4, 8, skin);
    }
    // No lips: gum and a row of long teeth, some gone.
    let upper = c.sub(hu.scale(0.06)).add(hf.scale(0.088));
    m.obox(
        upper.add(hu.scale(0.006)).sub(hf.scale(0.006)),
        hr.scale(0.045),
        hu.scale(0.008),
        hf.scale(0.01),
        gum,
    );
    for i in 0..9 {
        if i == 2 || i == 7 {
            continue;
        }
        let x = (i as f32 - 4.0) * 0.0105;
        let len = 0.016 + (((i * 7) % 5) as f32) * 0.004;
        let p = upper
            .add(hr.scale(x))
            .sub(hu.scale(len * 0.5))
            .sub(hf.scale(x.abs() * 0.35));
        m.obox(
            p,
            hr.scale(0.0045),
            hu.scale(len * 0.5),
            hf.scale(0.004),
            tooth,
        );
    }
    // The jaw, hanging open a full radian and off to one side, chewing
    // a little at nothing.
    let open = 0.95 + (t * 1.3).sin() * 0.06;
    let (so, co) = open.sin_cos();
    let jf = hf.scale(co).sub(hu.scale(so));
    let ju = hu.scale(co).add(hf.scale(so));
    let skew: f32 = 0.2;
    let (ss, sc) = skew.sin_cos();
    let jr = hr.scale(sc).add(ju.scale(ss));
    let ju = ju.scale(sc).sub(hr.scale(ss));
    let hinge = c
        .sub(hu.scale(0.055))
        .sub(hf.scale(0.01))
        .add(hr.scale(0.012));
    // Black behind the teeth.
    {
        let (mr, mf) = frame(hu, hr);
        egg(
            m,
            hinge.add(hf.scale(0.03)).sub(hu.scale(0.04)),
            mr,
            hu,
            mf,
            (0.045, 0.05, 0.045),
            5,
            10,
            hollow,
        );
    }
    let jaw = [
        (0.012f32, 0.08f32, 0.085f32, 0.0f32),
        (-0.025, 0.074, 0.09, 0.006),
        (-0.06, 0.056, 0.082, 0.012),
        (-0.082, 0.03, 0.056, 0.014),
        (-0.09, 0.0, 0.0, 0.012),
    ];
    let jaw_m = mtl(tex::SKIN, [0.33, 0.32, 0.3]).density(2.0).room(room);
    m.lathe(hinge, jr, ju, jf, &jaw, 18, &|_, _| 0.0, jaw_m);
    let lower = hinge.add(jf.scale(0.084)).add(ju.scale(0.012));
    m.obox(
        lower.sub(ju.scale(0.004)),
        jr.scale(0.04),
        ju.scale(0.007),
        jf.scale(0.008),
        gum,
    );
    for i in 0..8 {
        if i == 5 {
            continue;
        }
        let x = (i as f32 - 3.5) * 0.01;
        let len = 0.012 + (((i * 3) % 4) as f32) * 0.003;
        let p = lower
            .add(jr.scale(x))
            .add(ju.scale(len * 0.5))
            .sub(jf.scale(x.abs() * 0.35));
        m.obox(
            p,
            jr.scale(0.004),
            ju.scale(len * 0.5),
            jf.scale(0.0035),
            tooth,
        );
    }
    // Strings of skin across the gap at the corners of the mouth.
    for side in [-1.0f32, 1.0] {
        for k in 0..2 {
            let a = upper
                .add(hr.scale(side * (0.05 + k as f32 * 0.008)))
                .sub(hf.scale(0.025 + k as f32 * 0.01));
            let b = hinge
                .add(jf.scale(0.055 - k as f32 * 0.012))
                .add(jr.scale(side * (0.064 + k as f32 * 0.006)));
            let sag = a.lerp(b, 0.5).sub(hu.scale(0.008));
            m.tube(a, sag, 0.003, 0.0025, 4, hf, face);
            m.tube(sag, b, 0.0025, 0.003, 4, hf, face);
        }
    }
    // What hair he has left: greasy strands combed over the crown, longer
    // ones hanging at the back.
    let hair = mtl(tex::HAIR, [0.05, 0.045, 0.04]).room(room);
    let on_skull = |h: f32, a: f32| -> V3 {
        let mut i = 1;
        while i + 1 < rings.len() && rings[i + 1].0 < h {
            i += 1;
        }
        let (h0, x0, z0, o0) = rings[i];
        let (h1, x1, z1, o1) = rings[(i + 1).min(rings.len() - 1)];
        let f = ((h - h0) / (h1 - h0).max(1e-4)).clamp(0.0, 1.0);
        let (rx, rz, o) = (lerp(x0, x1, f), lerp(z0, z1, f), lerp(o0, o1, f));
        c.add(hu.scale(h))
            .add(hf.scale(o))
            .add(hr.scale(a.cos() * rx * 1.02))
            .add(hf.scale(a.sin() * rz * 1.02))
    };
    for s in 0..5 {
        let d = (s as f32 * 0.25 - 0.5) * 0.8 + 0.3;
        let at = |u: f32| {
            on_skull(
                0.13 + 0.09 * (u * PI).sin(),
                if u < 0.5 { PI - d } else { d },
            )
        };
        let mut prev = at(0.0);
        for j in 1..=6 {
            let p = at(j as f32 / 6.0);
            m.tube(prev, p, 0.0025, 0.0022, 3, hu, hair);
            prev = p;
        }
    }
    for s in 0..10 {
        let a = PI + 0.25 + s as f32 * 0.29;
        let root = on_skull(0.08 + (s % 3) as f32 * 0.02, a);
        let sw = (t * 1.1 + s as f32).sin() * 0.02;
        let tip = root
            .sub(v3(0.0, 0.22 + (s % 4) as f32 * 0.07, 0.0))
            .sub(hf.scale(0.03))
            .add(hr.scale(sw));
        m.tube(root, tip, 0.004, 0.0012, 3, hr, hair);
    }
}
