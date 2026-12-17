// The house, lit only by what is in it: lamps that reach their own rooms,
// moonlight through boarded windows, and the torches people carry. Drawn
// small, into a few hundred lines, then blown up with hard pixel edges.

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
    cam: vec4<f32>,      // eye, seconds
    params: vec4<f32>,   // ambient, fog density, brightness, srgb-needs-encoding
    fx: vec4<f32>,       // chase red, flash, fade to black, grain
    res: vec4<f32>,      // render size, screen size
    lights: array<Light, 24>,
    spots: array<Spot, 4>,
    masks: array<vec4<u32>, 7>,
    counts: vec4<u32>,   // lights, spots
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex: texture_2d_array<f32>;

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

fn mask_of(i: u32) -> u32 {
    let v = frame.masks[i / 4u];
    let k = i % 4u;
    var m = v.x;
    if (k == 1u) { m = v.y; }
    if (k == 2u) { m = v.z; }
    if (k == 3u) { m = v.w; }
    return m;
}

@fragment
fn fs_scene(in: VsOut) -> @location(0) vec4<f32> {
    let to_eye = frame.cam.xyz - in.world;
    let dist = length(to_eye);
    let v = to_eye / max(dist, 0.0001);
    var n = normalize(in.normal);
    if (dot(n, v) < 0.0) {
        n = -n;
    }
    let albedo = textureSampleLevel(tex, samp, in.uv, in.layer, 0.0).rgb * in.tint;
    let bit = 1u << min(in.room, 31u);
    var light = vec3<f32>(frame.params.x);
    let nl = frame.counts.x;
    for (var i = 0u; i < nl; i = i + 1u) {
        if ((mask_of(i) & bit) == 0u) {
            continue;
        }
        let l = frame.lights[i];
        let d = l.pos.xyz - in.world;
        let len = length(d);
        let att = clamp(1.0 - len / l.pos.w, 0.0, 1.0);
        let ndl = max(dot(n, d / max(len, 0.0001)), 0.0) * 0.8 + 0.2;
        light = light + l.col.rgb * att * att * ndl;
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
        let cone = smoothstep(edge, edge + 0.06, c);
        // A brighter core and a faint ring, as an old torch throws.
        let core = smoothstep(edge + 0.07, 1.0, c);
        let spill = smoothstep(edge - 0.25, edge, c) * 0.08;
        let att = clamp(1.0 - len / 16.0, 0.0, 1.0) / (1.0 + 0.3 * len * len);
        let ndl = max(dot(n, l), 0.0) * 0.85 + 0.15;
        light = light + vec3<f32>(1.0, 0.9, 0.72) * s.pos.w * (cone * (0.75 + core * 0.6) + spill) * att * ndl;
        // Light bouncing back off whatever is close in front.
        light = light + vec3<f32>(0.6, 0.55, 0.45) * s.pos.w * 0.025 * clamp(1.0 - len / 3.0, 0.0, 1.0);
    }
    var c = albedo * light * frame.params.z + albedo * in.glow * in.tint;
    // Distance swallows everything into near-black.
    let fog = exp(-dist * frame.params.y);
    c = mix(vec3<f32>(0.004, 0.005, 0.009), c, fog);
    return vec4<f32>(c, 1.0);
}
