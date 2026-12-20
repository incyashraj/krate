// The picture onto the window: exposure, the bloom, a film curve, grain,
// dark corners, and what fear does to it -- then the words on top.

struct Frame {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam: vec4<f32>,
    params: vec4<f32>,
    fx: vec4<f32>,
    res: vec4<f32>,
    torch: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var fin_samp: sampler;
@group(0) @binding(2) var hdr: texture_2d<f32>;
@group(0) @binding(3) var bloom: texture_2d<f32>;

@group(1) @binding(0) var font_samp: sampler;
@group(1) @binding(1) var font: texture_2d<f32>;

fn fullscreen(i: u32) -> vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_final(@builtin(vertex_index) i: u32) -> Out {
    let p = fullscreen(i);
    var o: Out;
    o.clip = p;
    o.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return o;
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let m1 = mat3x3<f32>(vec3<f32>(0.59719, 0.07600, 0.02840), vec3<f32>(0.35458, 0.90834, 0.13383), vec3<f32>(0.04823, 0.01566, 0.83777));
    let m2 = mat3x3<f32>(vec3<f32>(1.60475, -0.10208, -0.00327), vec3<f32>(-0.53108, 1.10813, -0.07276), vec3<f32>(-0.07367, -0.00605, 1.07602));
    let v = m1 * x;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(m2 * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_final(in: Out) -> @location(0) vec4<f32> {
    var uv = in.uv;
    // A shake when something terrible happens.
    uv = uv + vec2<f32>(sin(frame.cam.w * 91.0), cos(frame.cam.w * 77.0)) * frame.fx.y * 0.012;
    // Your pulse: in a chase the picture swells and tightens with each beat.
    let beat = frame.torch.w;
    uv = (uv - 0.5) * (1.0 - beat * 0.012) + 0.5;
    let d = uv - 0.5;
    // Fear pulls the colours apart toward the edges.
    let split = (frame.fx.x * 0.006 + beat * 0.004) * length(d);
    let r = textureSampleLevel(hdr, fin_samp, uv + d * split * 4.0, 0.0).r;
    let gb = textureSampleLevel(hdr, fin_samp, uv, 0.0).gb;
    var c = vec3<f32>(r, gb.x, gb.y);
    let b = textureSampleLevel(bloom, fin_samp, uv, 0.0).rgb;
    c = c + b * 0.12;
    var o = aces(c * 1.6);
    // The curve's toe would crush the dark to black: lift only the deepest
    // shadows, so a room's shape reads in the gloom before the torch finds it.
    o = o + c * 0.3 * (1.0 - smoothstep(0.0, 0.25, dot(c, vec3<f32>(0.33))));
    // Film grain.
    let g = (hash(in.clip.xy + vec2<f32>(frame.cam.w * 61.0, frame.cam.w * 37.0)) - 0.5) * frame.fx.w;
    o = o + vec3<f32>(g) * (0.3 + dot(o, vec3<f32>(0.33)));
    // Dark corners, darker on each heartbeat.
    o = o * max(1.0 - dot(d, d) * (1.3 + beat * 0.9), 0.0);
    let edge = smoothstep(0.06, 0.32, dot(d, d));
    o = mix(o, vec3<f32>(0.35, 0.0, 0.0), frame.fx.x * edge * (0.3 + beat * 0.4));
    o = mix(o, vec3<f32>(0.9, 0.12, 0.06), clamp(frame.fx.y, 0.0, 1.0) * 0.5);
    o = o * (1.0 - clamp(frame.fx.z, 0.0, 1.0));
    o = clamp(o, vec3<f32>(0.0), vec3<f32>(1.0));
    if (frame.params.w > 0.5) {
        o = to_srgb(o);
    }
    let dither = (hash(in.clip.xy * 1.37) - 0.5) / 255.0;
    return vec4<f32>(o + dither, 1.0);
}

struct TextOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec4<f32>,
};

@vertex
fn vs_text(@location(0) pos_uv: vec4<f32>, @location(1) col: vec4<f32>) -> TextOut {
    var out: TextOut;
    out.clip = vec4<f32>(pos_uv.xy, 0.0, 1.0);
    out.uv = pos_uv.zw;
    out.col = col;
    return out;
}

@fragment
fn fs_text(in: TextOut) -> @location(0) vec4<f32> {
    var a = 0.0;
    // Glyphs sample the font; v below -5 is a disc, below -15 a ring, in
    // the quad's own -1..1 space.
    let glyph = textureSampleLevel(font, font_samp, in.uv, 0.0).r;
    if (in.uv.y < -15.0) {
        let r = length(vec2<f32>(in.uv.x, in.uv.y + 20.0));
        a = (1.0 - smoothstep(0.93, 1.0, r)) * smoothstep(0.8, 0.87, r);
    } else if (in.uv.y < -5.0) {
        let r = length(vec2<f32>(in.uv.x, in.uv.y + 10.0));
        a = 1.0 - smoothstep(0.93, 1.0, r);
    } else {
        a = glyph;
    }
    var c = in.col.rgb;
    if (frame.params.w > 0.5) {
        c = to_srgb(c);
    }
    return vec4<f32>(c, a * in.col.a);
}
