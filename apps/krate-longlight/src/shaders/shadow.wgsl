// Depth from the sun, for the two shadow cascades. Positions are computed
// exactly as the main picture computes them, so shadows line up.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> cascade: mat4x4<f32>;
@group(0) @binding(2) var heights: texture_2d<f32>;

// The grid is drawn indexed: each index names a grid point, z * n + x,
// so every point is shaded once however many triangles share it.
fn grid_corner(vi: u32) -> vec2<u32> {
    let n = u32(frame.fx.z);
    return vec2<u32>(vi % n, vi / n);
}

@vertex
fn vs_shadow_terrain(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let g = grid_corner(vi);
    let n = frame.fx.z;
    let h = textureLoad(heights, vec2<i32>(g), 0).r;
    let xz = (vec2<f32>(g) / (n - 1.0) - 0.5) * frame.fx.y;
    return cascade * vec4<f32>(xz.x, h, xz.y, 1.0);
}

@vertex
fn vs_shadow_tree(@location(0) pos: vec4<f32>, @location(1) nrm: vec4<f32>, @location(2) inst: vec4<f32>) -> @builtin(position) vec4<f32> {
    var local = pos.xyz * inst.w;
    let sway = sin(frame.cam.w * 1.3 + inst.x * 0.05 + inst.z * 0.07) * 0.06 * max(local.y - 2.0, 0.0);
    local.x = local.x + sway;
    return cascade * vec4<f32>(inst.xyz + local, 1.0);
}

@vertex
fn vs_shadow_glider(@location(0) pos: vec4<f32>, @location(1) nrm: vec4<f32>) -> @builtin(position) vec4<f32> {
    return cascade * frame.model * vec4<f32>(pos.xyz, 1.0);
}
