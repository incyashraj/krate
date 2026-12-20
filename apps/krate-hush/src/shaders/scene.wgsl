// The house, lit only by what is in it: lamps that reach their own rooms,
// moonlight through boarded windows, and the torch you carry -- a real
// spotlight with soft shadows and a beam you can see in the dusty air.

struct Light {
    pos: vec4<f32>,   // xyz, radius
    col: vec4<f32>,   // rgb
};

struct Spot {
    pos: vec4<f32>,   // xyz, intensity
    dir: vec4<f32>,   // xyz, cosine of the cone's edge
};

struct Frame {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam: vec4<f32>,      // eye, seconds
    params: vec4<f32>,   // ambient, fog density, brightness, srgb-needs-encoding
    fx: vec4<f32>,       // chase red, flash, fade to black, grain
    res: vec4<f32>,      // render size, screen size
    torch: vec4<f32>,    // x shadowed torch (spot 0) on, y beam strength, z frame number, w heartbeat pulse
    lights: array<Light, 24>,
    spots: array<Spot, 4>,
    masks: array<vec4<u32>, 7>,
    counts: vec4<u32>,   // lights, spots
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex: texture_2d_array<f32>;
@group(0) @binding(3) var shadow: texture_depth_2d;
@group(0) @binding(4) var shadow_samp: sampler_comparison;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tint: vec3<f32>,
    @location(4) glow: f32,
    @location(5) @interpolate(flat) room: u32,
    @location(6) @interpolate(flat) layer: i32,
};

@vertex
fn vs_scene(
    @location(0) pos_room: vec4<f32>,
    @location(1) normal_layer: vec4<f32>,
    @location(2) uv_glow: vec4<f32>,
    @location(3) tint: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip = frame.view_proj * vec4<f32>(pos_room.xyz, 1.0);
    out.world = pos_room.xyz;
    out.normal = normal_layer.xyz;
    out.uv = uv_glow.xy;
    out.tint = tint.rgb;
    out.glow = uv_glow.z;
    out.room = u32(pos_room.w + 0.5);
    out.layer = i32(normal_layer.w + 0.5);
    return out;
}

// The torch's view, for its shadows.
@vertex
fn vs_shadow(@location(0) pos_room: vec4<f32>) -> @builtin(position) vec4<f32> {
    return frame.light_vp * vec4<f32>(pos_room.xyz, 1.0);
}

fn mask_of(i: u32) -> u32 {
    let v = frame.masks[i / 4u];
    let k = i % 4u;
    var m = v.x;
    if (k == 1u) { m = v.y; }
    if (k == 2u) { m = v.z; }
    if (k == 3u) { m = v.w; }
    return m;
}

// How shiny each texture is, and how deep its relief: plaster and fabric
// soak light up, tiles and metal and glass give a highlight back.
fn surface(layer: i32) -> vec2<f32> {
    var t = array<vec2<f32>, 31>(
        vec2<f32>(0.04, 1.0),  // plaster
        vec2<f32>(0.05, 0.6),  // stripe
        vec2<f32>(0.06, 0.6),  // damask
        vec2<f32>(0.05, 0.6),  // floral
        vec2<f32>(0.25, 1.4),  // floor boards
        vec2<f32>(0.3, 0.8),   // wood
        vec2<f32>(0.6, 1.2),   // tile
        vec2<f32>(0.45, 0.8),  // checker
        vec2<f32>(0.08, 2.2),  // brick
        vec2<f32>(0.08, 1.6),  // concrete
        vec2<f32>(0.02, 0.8),  // fabric
        vec2<f32>(0.8, 0.6),   // metal
        vec2<f32>(0.12, 1.6),  // boards
        vec2<f32>(0.03, 0.8),  // ceiling
        vec2<f32>(0.05, 0.3),  // paper
        vec2<f32>(0.4, 0.3),   // portrait (varnish)
        vec2<f32>(0.3, 0.0),   // flat
        vec2<f32>(0.9, 0.8),   // face (wet)
        vec2<f32>(0.1, 0.3),   // coat (old, damp)
        vec2<f32>(0.02, 0.8),  // carpet
        vec2<f32>(1.2, 0.2),   // glass
        vec2<f32>(0.05, 0.6),  // scrawl
        vec2<f32>(0.05, 0.3),  // drawing
        vec2<f32>(0.35, 0.8),  // panel
        vec2<f32>(0.3, 1.6),   // rust
        vec2<f32>(0.04, 1.8),  // dirt
        vec2<f32>(0.03, 0.1),  // skin (a faint sheen)
        vec2<f32>(0.0, 0.0),   // cloth (matte: folds are in the shape, not the texture)
        vec2<f32>(0.3, 0.06),  // hair
        vec2<f32>(0.1, 1.5),   // leaf (a little waxy, deep between leaves)
        vec2<f32>(0.03, 1.3)   // weathered stone
    );
    return t[clamp(layer, 0, 30)];
}

fn ign(p: vec2<f32>, f: f32) -> f32 {
    let q = p + 5.588238 * (f % 64.0);
    return fract(52.9829189 * fract(dot(q, vec2<f32>(0.06711056, 0.00583715))));
}

// 1 lit, 0 in the torch's shadow; a few bilinear compare taps for a soft edge.
fn torch_shadow(world: vec3<f32>, n: vec3<f32>, taps: i32) -> f32 {
    let lp = frame.light_vp * vec4<f32>(world + n * 0.02, 1.0);
    if (lp.w <= 0.0) {
        return 0.0;
    }
    let ndc = lp.xyz / lp.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return 0.0;
    }
    let texel = 1.0 / 1024.0;
    let d = ndc.z * 1.0004 + 0.00002;
    if (taps <= 1) {
        return textureSampleCompareLevel(shadow, shadow_samp, uv, d);
    }
    var sum = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            sum = sum + textureSampleCompareLevel(shadow, shadow_samp, uv + vec2<f32>(f32(x), f32(y)) * texel * 1.5, d);
        }
    }
    return sum / 9.0;
}

// The night sky, by direction: a moon behind thin moving cloud, a few
// stars where it is clear. The dome that carries it glows -1 so nothing
// else is ever mistaken for it.
const MOON: vec3<f32> = vec3<f32>(0.34, 0.5, 0.8);

fn h21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = h21(i);
    let b = h21(i + vec2<f32>(1.0, 0.0));
    let c = h21(i + vec2<f32>(0.0, 1.0));
    let d = h21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sky(dir: vec3<f32>, t: f32) -> vec3<f32> {
    let m = normalize(MOON);
    let up = clamp(dir.y, 0.0, 1.0);
    var col = mix(vec3<f32>(0.03, 0.036, 0.055), vec3<f32>(0.006, 0.008, 0.016), sqrt(up));
    let md = max(dot(dir, m), 0.0);
    // Clouds: a sheet over the house, stretched toward the horizon.
    let q = dir.xz / (dir.y + 0.18) * 1.6 + vec2<f32>(t * 0.012, t * 0.004);
    var c = 0.0;
    var amp = 0.55;
    var f = 1.0;
    for (var k = 0; k < 4; k = k + 1) {
        c = c + vnoise(q * f) * amp;
        f = f * 2.1;
        amp = amp * 0.5;
    }
    let cover = smoothstep(0.42, 0.78, c) * smoothstep(-0.05, 0.12, dir.y);
    // Stars in the gaps.
    let sp = floor(dir * 420.0);
    let star = step(0.9965, h21(sp.xy + sp.z * 17.0)) * (1.0 - cover) * smoothstep(0.05, 0.3, dir.y);
    col = col + vec3<f32>(0.5, 0.55, 0.65) * star * 0.35;
    // The moon, its halo, and the light it throws on the cloud near it.
    let disc = smoothstep(0.99955, 0.99968, md);
    let halo = pow(md, 300.0) * 0.35 + pow(md, 24.0) * 0.06;
    col = col + vec3<f32>(0.85, 0.88, 0.8) * disc * 2.2 * (1.0 - cover * 0.85);
    col = col + vec3<f32>(0.5, 0.56, 0.7) * halo;
    let lit = vec3<f32>(0.05, 0.055, 0.07) + vec3<f32>(0.35, 0.38, 0.45) * pow(md, 10.0) * 0.6;
    col = mix(col, lit, cover * 0.85);
    return col;
}

@fragment
fn fs_scene(in: VsOut) -> @location(0) vec4<f32> {
    let to_eye = frame.cam.xyz - in.world;
    let dist = length(to_eye);
    let v = to_eye / max(dist, 0.0001);
    // Mipmapped sample for colour; the derivatives below need a value that
    // varies smoothly, so take them before any branch.
    let albedo_raw = textureSample(tex, samp, in.uv, in.layer).rgb;
    let h = dot(albedo_raw, vec3<f32>(0.3, 0.5, 0.2));
    let dhx = dpdx(h);
    let dhy = dpdy(h);
    let dpx = dpdx(in.world);
    let dpy = dpdy(in.world);
    if (in.glow < -0.5) {
        return vec4<f32>(sky(normalize(-v), frame.cam.w), 1.0);
    }
    let albedo = albedo_raw * in.tint;
    let sf = surface(in.layer);
    var n0 = normalize(in.normal);
    n0 = select(n0, -n0, dot(n0, v) < 0.0);
    // Relief from the texture itself (surface-gradient bump mapping), so a
    // brick's mortar and a board's seams catch the torch.
    let r1 = cross(dpy, n0);
    let r2 = cross(n0, dpx);
    let det = dot(dpx, r1);
    let grad = sign(det) * (dhx * r1 + dhy * r2);
    var n = normalize(abs(det) * n0 - grad * sf.y * 0.45);
    if (abs(det) < 1e-10) {
        n = n0;
    }
    let bit = 1u << min(in.room, 31u);
    // The night that gets in everywhere: a cool, faint moonlight from
    // cracks and boarded windows, enough to see a room's shape by.
    var diffuse = vec3<f32>(0.82, 0.9, 1.12) * frame.params.x * (0.55 + 0.45 * max(n.y, 0.0) + 0.15 * abs(n.x));
    var spec = vec3<f32>(0.0);
    // Out under the sky the moon lights everything faintly from the south.
    if (in.room == 0u) {
        let mdir = normalize(MOON);
        let moon = vec3<f32>(0.5, 0.58, 0.82);
        diffuse = diffuse + moon * (max(dot(n, mdir), 0.0) * 0.14 + 0.025);
        spec = spec + moon * pow(max(dot(n, normalize(mdir + v)), 0.0), 80.0) * sf.x * 1.6;
    }
    let nl = frame.counts.x;
    for (var i = 0u; i < nl; i = i + 1u) {
        if ((mask_of(i) & bit) == 0u) {
            continue;
        }
        let l = frame.lights[i];
        let d = l.pos.xyz - in.world;
        let len = length(d);
        let ld = d / max(len, 0.0001);
        let att = clamp(1.0 - len / l.pos.w, 0.0, 1.0);
        let a2 = att * att;
        let ndl = max(dot(n, ld), 0.0) * 0.85 + 0.15 * max(dot(n0, ld) + 0.3, 0.0);
        diffuse = diffuse + l.col.rgb * a2 * ndl;
        let hv = normalize(ld + v);
        spec = spec + l.col.rgb * a2 * pow(max(dot(n, hv), 0.0), 40.0) * sf.x;
    }
    let ns = frame.counts.y;
    for (var i = 0u; i < ns; i = i + 1u) {
        if ((mask_of(24u + i) & bit) == 0u) {
            continue;
        }
        let s = frame.spots[i];
        let d = s.pos.xyz - in.world;
        let len = length(d);
        let l = d / max(len, 0.0001);
        let c = dot(-l, s.dir.xyz);
        let edge = s.dir.w;
        let cone = smoothstep(edge, edge + 0.07, c);
        let core = smoothstep(edge + 0.06, 1.0, c);
        // A faint ring and the dirty lens's spill, as an old torch throws.
        let ring = smoothstep(edge + 0.05, edge + 0.065, c) * (1.0 - smoothstep(edge + 0.065, edge + 0.09, c)) * 0.25;
        let spill = smoothstep(edge - 0.3, edge, c) * 0.05;
        let att = clamp(1.0 - len / 18.0, 0.0, 1.0) / (1.0 + 0.3 * len * len);
        var lit = 1.0;
        if (i == 0u && frame.torch.x > 0.5) {
            lit = torch_shadow(in.world, n0, 9);
        }
        let ndl = max(dot(n, l), 0.0);
        let power = s.pos.w * (cone * (0.7 + core * 0.7 + ring) + spill) * att;
        diffuse = diffuse + vec3<f32>(1.0, 0.9, 0.74) * power * ndl * lit;
        let hv = normalize(l + v);
        spec = spec + vec3<f32>(1.0, 0.92, 0.8) * power * lit * pow(max(dot(n, hv), 0.0), 60.0) * sf.x * 2.0;
        // Light bouncing back off whatever is close in front.
        diffuse = diffuse + vec3<f32>(0.6, 0.55, 0.45) * s.pos.w * 0.02 * clamp(1.0 - len / 3.0, 0.0, 1.0);
    }
    var col = albedo * diffuse * frame.params.z + spec * frame.params.z + albedo * in.glow * in.tint;
    // The air: dust in the torch beam, marched from the eye to this surface.
    if (frame.torch.y > 0.0 && ns > 0u) {
        let s = frame.spots[0];
        let steps = 10;
        let jitter = ign(in.clip.xy, frame.torch.z);
        let reach = min(dist, 14.0);
        let dir = -v;
        var beam = 0.0;
        for (var k = 0; k < steps; k = k + 1) {
            let t = (f32(k) + jitter) / f32(steps) * reach;
            let p = frame.cam.xyz + dir * t;
            let d = p - s.pos.xyz;
            let len = length(d);
            let c = dot(d / max(len, 0.001), s.dir.xyz);
            let cone = smoothstep(s.dir.w, s.dir.w + 0.08, c);
            if (cone <= 0.0) {
                continue;
            }
            var lit = 1.0;
            if (frame.torch.x > 0.5) {
                lit = torch_shadow(p, vec3<f32>(0.0), 1);
            }
            // Dust drifting: a slow, lumpy density.
            let q = p * 3.1 + vec3<f32>(frame.cam.w * 0.07, frame.cam.w * 0.03, 0.0);
            let dust = 0.6 + 0.4 * sin(q.x + sin(q.y * 1.7 + q.z)) * sin(q.z * 1.3 + q.y);
            beam = beam + cone * lit * dust / (1.0 + 0.35 * len * len);
        }
        col = col + vec3<f32>(1.0, 0.9, 0.75) * beam * reach / f32(steps) * s.pos.w * frame.torch.y * 0.014;
    }
    // Distance swallows everything into near-black.
    let fog = exp(-dist * frame.params.y);
    col = mix(vec3<f32>(0.004, 0.005, 0.008), col, fog);
    // Standing water outside holds the sky and the moon.
    if (in.room == 0u && in.layer == 20 && n0.y > 0.9) {
        let r = reflect(-v, vec3<f32>(0.0, 1.0, 0.0));
        let fres = 0.25 + 0.6 * pow(1.0 - max(v.y, 0.0), 3.0);
        col = col * (1.0 - fres) + sky(r, frame.cam.w) * fres * 1.4 * fog;
    }
    // A low mist lying on the grounds, thicker with distance.
    if (in.room == 0u) {
        let low = exp(-max(in.world.y + 0.05, 0.0) * 1.4);
        let far = 1.0 - exp(-dist * 0.07);
        col = mix(col, vec3<f32>(0.06, 0.066, 0.085), low * far * 0.7);
    }
    return vec4<f32>(col, 1.0);
}
