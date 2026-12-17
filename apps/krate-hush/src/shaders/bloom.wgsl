// A glow around every light: the bright parts of the picture halved four
// times with a 13-tap filter (Jimenez 2014), then added back up with a tent.

@group(0) @binding(0) var post_samp: sampler;
@group(0) @binding(1) var tex_a: texture_2d<f32>;

fn fullscreen(i: u32) -> vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return fullscreen(i);
}

fn down13(pos: vec2<f32>) -> vec3<f32> {
    let src = vec2<f32>(textureDimensions(tex_a));
    let px = 1.0 / src;
    let uv = pos * 2.0 / src;
    let a = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-2.0, -2.0), 0.0).rgb;
    let b = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(0.0, -2.0), 0.0).rgb;
    let c = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(2.0, -2.0), 0.0).rgb;
    let d = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-2.0, 0.0), 0.0).rgb;
    let e = textureSampleLevel(tex_a, post_samp, uv, 0.0).rgb;
    let f = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(2.0, 0.0), 0.0).rgb;
    let g = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-2.0, 2.0), 0.0).rgb;
    let h = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(0.0, 2.0), 0.0).rgb;
    let i = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(2.0, 2.0), 0.0).rgb;
    let j = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-1.0, -1.0), 0.0).rgb;
    let k = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(1.0, -1.0), 0.0).rgb;
    let l = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-1.0, 1.0), 0.0).rgb;
    let m = textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(1.0, 1.0), 0.0).rgb;
    return e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
}

// The first step keeps only what is bright: lamps, glowing glass, the hot
// centre of the torch.
@fragment
fn fs_bright(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = down13(pos.xy);
    let lum = dot(c, vec3<f32>(0.3, 0.5, 0.2));
    let k = max(lum - 0.35, 0.0) / max(lum, 0.0001);
    return vec4<f32>(min(c * k, vec3<f32>(60.0)), 1.0);
}

@fragment
fn fs_down(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(down13(pos.xy), 1.0);
}

@fragment
fn fs_up(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let src = vec2<f32>(textureDimensions(tex_a));
    let px = 1.0 / src;
    let uv = pos.xy / (src * 2.0);
    var o = textureSampleLevel(tex_a, post_samp, uv, 0.0).rgb * 4.0;
    o = o + (textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-1.0, 0.0), 0.0).rgb
        + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(1.0, 0.0), 0.0).rgb
        + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(0.0, -1.0), 0.0).rgb
        + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(0.0, 1.0), 0.0).rgb) * 2.0;
    o = o + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-1.0, -1.0), 0.0).rgb
        + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(1.0, -1.0), 0.0).rgb
        + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(-1.0, 1.0), 0.0).rgb
        + textureSampleLevel(tex_a, post_samp, uv + px * vec2<f32>(1.0, 1.0), 0.0).rgb;
    return vec4<f32>(o / 16.0, 1.0);
}
