// The small picture onto the window: hard pixel edges, a few colour steps
// with an ordered dither, grain, a dark edge, and what fear does to it.

struct Frame {
    view_proj: mat4x4<f32>,
    cam: vec4<f32>,
    params: vec4<f32>,
    fx: vec4<f32>,
    res: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var scene: texture_2d<f32>;

@group(1) @binding(0) var font_samp: sampler;
@group(1) @binding(1) var font: texture_2d<f32>;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) i: u32) -> Out {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: Out;
    o.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

fn bayer(p: vec2<u32>) -> f32 {
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return m[(p.y % 4u) * 4u + (p.x % 4u)] / 16.0 - 0.5;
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
fn fs_post(in: Out) -> @location(0) vec4<f32> {
    let size = frame.res.xy;
    // A shake when something terrible happens.
    var uv = in.uv;
    let shake = frame.fx.y * 0.012;
    uv = uv + vec2<f32>(sin(frame.cam.w * 91.0), cos(frame.cam.w * 77.0)) * shake;
    let px = vec2<i32>(clamp(uv * size, vec2<f32>(0.0), size - 1.0));
    var c = textureLoad(scene, px, 0).rgb;
    // Gamma-ish lift, then the colour steps of an old console.
    c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(0.9));
    let levels = 48.0;
    c = floor(c * levels + 0.5 + bayer(vec2<u32>(px)) * 0.4) / levels;
    // Grain, per screen frame.
    let lum = dot(c, vec3<f32>(0.3, 0.5, 0.2));
    let g = (hash(vec2<f32>(px) + vec2<f32>(frame.cam.w * 13.0, frame.cam.w * 7.0)) - 0.5) * frame.fx.w * (0.25 + lum * 2.0);
    c = c + vec3<f32>(g);
    // Dark corners.
    let d = in.uv - 0.5;
    c = c * (1.0 - dot(d, d) * 1.5);
    // Fear: a red pulse at the edges while he is chasing.
    let edge = clamp(dot(d, d) * 3.0, 0.0, 1.0);
    let pulse = 0.6 + 0.4 * sin(frame.cam.w * 9.0);
    c = mix(c, vec3<f32>(0.5, 0.02, 0.02), frame.fx.x * edge * pulse * 0.55);
    // A white-red flash on a catch, then the dark.
    c = mix(c, vec3<f32>(0.9, 0.1, 0.05), clamp(frame.fx.y, 0.0, 1.0) * 0.5);
    c = c * (1.0 - clamp(frame.fx.z, 0.0, 1.0));
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    if (frame.params.w > 0.5) {
        c = to_srgb(c);
    }
    return vec4<f32>(c, 1.0);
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
