// The last pass onto the window: exposure, bloom, the film curve, a soft
// vignette, then the words.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var hdr: texture_2d<f32>;
@group(0) @binding(3) var bloom: texture_2d<f32>;

@group(1) @binding(0) var font_samp: sampler;
@group(1) @binding(1) var font: texture_2d<f32>;

struct FinalOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_final(@builtin(vertex_index) i: u32) -> FinalOut {
    let p = fullscreen(i);
    var out: FinalOut;
    out.clip = p;
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

// A filmic curve (Hill's fit of ACES): rich mid-tones, bright highlights
// that roll off instead of clipping to flat white.
fn aces(x: vec3<f32>) -> vec3<f32> {
    let m1 = mat3x3<f32>(vec3<f32>(0.59719, 0.07600, 0.02840), vec3<f32>(0.35458, 0.90834, 0.13383), vec3<f32>(0.04823, 0.01566, 0.83777));
    let m2 = mat3x3<f32>(vec3<f32>(1.60475, -0.10208, -0.00327), vec3<f32>(-0.53108, 1.10813, -0.07276), vec3<f32>(-0.07367, -0.00605, 1.07602));
    let v = m1 * x;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(m2 * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_final(in: FinalOut) -> @location(0) vec4<f32> {
    var c = textureSampleLevel(hdr, samp, in.uv, 0.0).rgb;
    let b = textureSampleLevel(bloom, samp, in.uv, 0.0).rgb;
    c = mix(c, b, 0.045);
    c = c * frame.look.x;
    let d = in.uv - 0.5;
    c = c * (1.0 - dot(d, d) * 0.55);
    var o = aces(c);
    // Passing a ring: a warm breath of light. Crashing: fade to white.
    o = o + vec3<f32>(1.0, 0.7, 0.35) * frame.ring.w * 0.08;
    o = mix(o, vec3<f32>(0.95, 0.93, 0.9), frame.fx.x);
    if (frame.look.y > 0.5) {
        o = to_srgb(o);
    }
    let dither = (ign(in.clip.xy, frame.look.z) - 0.5) / 255.0;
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
    let a = textureSampleLevel(font, font_samp, in.uv, 0.0).r;
    var c = in.col.rgb;
    if (frame.look.y > 0.5) {
        c = to_srgb(c);
    }
    return vec4<f32>(c, a * in.col.a);
}
