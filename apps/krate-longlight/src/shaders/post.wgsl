// After the scene: clouds laid over it, bloom, exposure and the film curve,
// then the words on top.

@group(0) @binding(0) var post_samp: sampler;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return fullscreen(i);
}

// Scene behind the clouds, plus the clouds' own light.
@fragment
fn fs_composite(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex_a));
    let uv = pos.xy / size;
    let scene = textureSampleLevel(tex_a, post_samp, uv, 0.0).rgb;
    let cl = textureSampleLevel(tex_b, post_samp, uv, 0.0);
    return vec4<f32>(scene * cl.a + cl.rgb, 1.0);
}

// Thirteen taps (Jimenez 2014): halves the picture without flicker.
@fragment
fn fs_down(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let src = vec2<f32>(textureDimensions(tex_a));
    let px = 1.0 / src;
    let uv = pos.xy * 2.0 / src;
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
    var o = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
    // Keep a lone blazing pixel (the sun on one wave) from strobing.
    o = min(o, vec3<f32>(4000.0));
    return vec4<f32>(o, 1.0);
}

// A 3x3 tent from the smaller level, added onto the larger one.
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
