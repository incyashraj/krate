// Everything drawn into the main picture: the islands, the trees, the rings,
// the glider, the sea and the sky. One bind group serves them all.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var samp: sampler;          // linear, clamped
@group(0) @binding(2) var samp_wrap: sampler;     // linear, repeating
@group(0) @binding(3) var trans_lut: texture_2d<f32>;
@group(0) @binding(4) var sky_lut: texture_2d<f32>;
@group(0) @binding(5) var heights: texture_2d<f32>;   // r32float: textureLoad only
@group(0) @binding(6) var normals: texture_2d<f32>;
@group(0) @binding(7) var shadow_map: texture_depth_2d_array;
@group(0) @binding(8) var shadow_samp: sampler_comparison;
@group(0) @binding(9) var weather: texture_2d<f32>;
@group(0) @binding(10) var noise3: texture_3d<f32>;

const SUN_E: f32 = 22.0;

fn transmittance(r: f32, mu: f32) -> vec3<f32> {
    return textureSampleLevel(trans_lut, samp, trans_uv(r, mu), 0.0).rgb;
}

fn sun_light(y: f32) -> vec3<f32> {
    let r = RG + 0.002 + max(y, 0.0) * 0.001;
    // A little more sun than sky: the warm key light is the point.
    return transmittance(r, frame.sun.y) * SUN_E * 1.35;
}

fn sky_radiance(dir: vec3<f32>) -> vec3<f32> {
    return textureSampleLevel(sky_lut, samp, sky_uv(dir, frame.sun.xyz), 0.0).rgb * SUN_E;
}

// Light from the whole sky onto a surface facing n.
fn ambient(n: vec3<f32>) -> vec3<f32> {
    let up = sky_radiance(vec3<f32>(0.0, 1.0, 0.0));
    let side = sky_radiance(normalize(vec3<f32>(n.x, 0.12, n.z) + vec3<f32>(0.0, 0.0, 1e-4)));
    let t = n.y * 0.5 + 0.5;
    let bounce = sun_light(0.0) * 0.035 * max(frame.sun.y, 0.0) * (1.0 - t);
    return PI * mix(side * 0.8, up, t) * (0.55 + 0.45 * t) + bounce;
}

fn height_at(x: f32, z: f32) -> f32 {
    let n = frame.fx.z;
    let g = (vec2<f32>(x, z) / frame.fx.y + 0.5) * (n - 1.0);
    let i = clamp(vec2<i32>(floor(g)), vec2<i32>(0), vec2<i32>(i32(n) - 2));
    let f = clamp(g - vec2<f32>(i), vec2<f32>(0.0), vec2<f32>(1.0));
    let a = textureLoad(heights, i, 0).r;
    let b = textureLoad(heights, i + vec2<i32>(1, 0), 0).r;
    let c = textureLoad(heights, i + vec2<i32>(0, 1), 0).r;
    let d = textureLoad(heights, i + vec2<i32>(1, 1), 0).r;
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn shadow_tap(uvz: vec3<f32>, layer: i32, texel: f32) -> f32 {
    var s = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let o = vec2<f32>(f32(x), f32(y)) * texel;
            s = s + textureSampleCompareLevel(shadow_map, shadow_samp, uvz.xy + o, layer, uvz.z);
        }
    }
    return s / 9.0;
}

fn sun_shadow(p: vec3<f32>, n: vec3<f32>) -> f32 {
    if (frame.res.x < 0.0) {
        return 1.0;
    }
    let texel = 1.0 / 2048.0;
    let p0 = p + n * (frame.fx.w * 2.0 * texel * 1.5);
    let c0 = frame.shadow0 * vec4<f32>(p0, 1.0);
    let uv0 = vec3<f32>(c0.x * 0.5 + 0.5, 0.5 - c0.y * 0.5, c0.z);
    if (all(uv0.xy > vec2<f32>(0.02)) && all(uv0.xy < vec2<f32>(0.98)) && uv0.z < 1.0) {
        return shadow_tap(uv0 - vec3<f32>(0.0, 0.0, 0.0004), 0, texel);
    }
    let p1 = p + n * 4.0;
    let c1 = frame.shadow1 * vec4<f32>(p1, 1.0);
    let uv1 = vec3<f32>(c1.x * 0.5 + 0.5, 0.5 - c1.y * 0.5, c1.z);
    if (all(uv1.xy > vec2<f32>(0.0)) && all(uv1.xy < vec2<f32>(1.0)) && uv1.z < 1.0) {
        return shadow_tap(uv1 - vec3<f32>(0.0, 0.0, 0.0003), 1, texel);
    }
    return 1.0;
}

fn weather_at(xz: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(weather, samp_wrap, (xz + frame.clouds.zw) / 16000.0, 0.0);
}

// How much the clouds overhead dim the sun at p.
fn cloud_shadow(p: vec3<f32>) -> f32 {
    let mid = mix(frame.clouds.x, frame.clouds.y, 0.35);
    let s = normalize(frame.sun.xyz);
    let t = max(mid - p.y, 0.0) / max(s.y, 0.05);
    let q = p + s * t;
    let w = weather_at(q.xz);
    let cov = frame.look.w;
    let c = smoothstep(1.0 - cov, 1.0 - cov + 0.25, w.r);
    return 1.0 - 0.8 * c;
}

// Air between the eye and p: light lost on the way, and sky light gained.
fn aerial(col: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    let d = p - frame.cam.xyz;
    let dist = length(d);
    let dir = d / max(dist, 1e-3);
    let hm = max(mix(frame.cam.y, p.y, 0.5), 0.0);
    let dens = exp(-hm / 900.0);
    let tr = exp(-dist * dens / 13000.0);
    let sky = sky_radiance(normalize(vec3<f32>(dir.x, max(dir.y, 0.015), dir.z)));
    return col * tr + sky * (1.0 - tr);
}

fn shade(p: vec3<f32>, n: vec3<f32>, albedo: vec3<f32>, rough: f32, metal: f32, ao: f32) -> vec3<f32> {
    let v = normalize(frame.cam.xyz - p);
    let l = normalize(frame.sun.xyz);
    let vis = sun_shadow(p, n) * cloud_shadow(p);
    let direct = brdf(n, v, l, albedo, rough, metal) * sun_light(p.y) * vis;
    let amb = ambient(n) * albedo * (1.0 - metal) * ao;
    // A touch of sky in the speculars, so wet and glossy things read.
    let r = reflect(-v, n);
    let fres = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
    let env = sky_radiance(normalize(vec3<f32>(r.x, max(r.y, 0.02), r.z))) * fres * (1.0 - rough) * ao;
    return direct + amb + env;
}

// ---- islands ------------------------------------------------------------------

struct TerrainOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

// The grid is drawn indexed: each index names a grid point, z * n + x,
// so every point is shaded once however many triangles share it.
fn grid_corner(vi: u32) -> vec2<u32> {
    let n = u32(frame.fx.z);
    return vec2<u32>(vi % n, vi / n);
}

fn grid_world(g: vec2<u32>) -> vec3<f32> {
    let n = frame.fx.z;
    let h = textureLoad(heights, vec2<i32>(g), 0).r;
    let xz = (vec2<f32>(g) / (n - 1.0) - 0.5) * frame.fx.y;
    return vec3<f32>(xz.x, h, xz.y);
}

@vertex
fn vs_terrain(@builtin(vertex_index) vi: u32) -> TerrainOut {
    let w = grid_world(grid_corner(vi));
    var out: TerrainOut;
    out.clip = frame.view_proj * vec4<f32>(w, 1.0);
    out.world = w;
    return out;
}

@fragment
fn fs_terrain(in: TerrainOut) -> @location(0) vec4<f32> {
    let p = in.world;
    let uv = (p.xz / frame.fx.y + 0.5) * (frame.fx.z - 1.0) / frame.fx.z + 0.5 / frame.fx.z;
    let nm = textureSampleLevel(normals, samp, uv, 0.0);
    var n = normalize(nm.xyz * 2.0 - 1.0);
    // Detail the height grid cannot carry: small bumps from the noise.
    let d1 = textureSampleLevel(noise3, samp_wrap, vec3<f32>(p.x / 41.0, 0.3, p.z / 41.0), 0.0);
    let d2 = textureSampleLevel(noise3, samp_wrap, vec3<f32>(p.x / 9.0, 0.7, p.z / 9.0), 0.0);
    let dist = distance(frame.cam.xyz, p);
    let near_k = 1.0 - smoothstep(60.0, 450.0, dist);
    let mid_k = 1.0 - smoothstep(400.0, 2500.0, dist);
    let bump = (vec2<f32>(d1.g, d1.b) - 0.5) * 0.35 * mid_k + (vec2<f32>(d2.g, d2.b) - 0.5) * 0.18 * near_k;
    n = normalize(n + vec3<f32>(bump.x, 0.0, bump.y));
    let slope = 1.0 - n.y;
    let green = nm.a;
    let var1 = mix(0.5, d1.r, mid_k);
    let var2 = mix(0.5, d2.r, near_k);
    let sand = vec3<f32>(0.58, 0.49, 0.35) * (0.85 + 0.3 * var1);
    let wet = vec3<f32>(0.36, 0.31, 0.24);
    // Meadows in patches: dry gold, fresh green, darker scrub.
    let mottle = textureSampleLevel(noise3, samp_wrap, vec3<f32>(p.x / 260.0, 0.11, p.z / 260.0), 0.0).r;
    let dry = mix(vec3<f32>(0.36, 0.30, 0.12), vec3<f32>(0.26, 0.27, 0.09), mottle);
    let lush = mix(vec3<f32>(0.11, 0.19, 0.05), vec3<f32>(0.07, 0.13, 0.04), mottle);
    let grass = mix(dry, lush, green) * (0.8 + 0.4 * var1);
    let rock = vec3<f32>(0.25, 0.21, 0.18) * (0.75 + 0.5 * var2);
    var albedo = grass;
    var rough = 0.9;
    let beach = 1.0 - smoothstep(2.5, 6.0 + 3.0 * var1, p.y);
    albedo = mix(albedo, sand, beach);
    let rocky = smoothstep(0.24, 0.42, slope + (var1 - 0.5) * 0.12) + smoothstep(360.0, 440.0, p.y);
    albedo = mix(albedo, rock, clamp(rocky, 0.0, 1.0));
    rough = mix(rough, 0.75, clamp(rocky, 0.0, 1.0));
    let wetness = 1.0 - smoothstep(0.2, 1.6, p.y);
    albedo = mix(albedo, wet, wetness);
    rough = mix(rough, 0.25, wetness);
    let ao = 0.75 + 0.25 * n.y;
    var col = shade(p, n, albedo, rough, 0.0, ao);
    col = aerial(col, p);
    return vec4<f32>(col, 1.0);
}

// ---- trees, rings and the glider -----------------------------------------------

struct MeshOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tint: vec4<f32>,
};

fn tree_world(pos: vec4<f32>, inst: vec4<f32>) -> vec3<f32> {
    var local = pos.xyz * inst.w;
    // Crowns lean a little with the wind, more at the top.
    let sway = sin(frame.cam.w * 1.3 + inst.x * 0.05 + inst.z * 0.07) * 0.06 * max(local.y - 2.0, 0.0);
    local.x = local.x + sway;
    return inst.xyz + local;
}

@vertex
fn vs_tree(@location(0) pos: vec4<f32>, @location(1) nrm: vec4<f32>, @location(2) inst: vec4<f32>) -> MeshOut {
    let w = tree_world(pos, inst);
    var out: MeshOut;
    out.clip = frame.view_proj * vec4<f32>(w, 1.0);
    out.world = w;
    out.normal = nrm.xyz;
    let h = hash12(inst.xz);
    let leaf = mix(vec3<f32>(0.05, 0.13, 0.04), vec3<f32>(0.16, 0.19, 0.05), h);
    let bark = vec3<f32>(0.20, 0.13, 0.08);
    out.tint = vec4<f32>(mix(leaf, bark, pos.w), pos.w);
    return out;
}

@fragment
fn fs_tree(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let p = in.world;
    let l = normalize(frame.sun.xyz);
    // Leaves let light through: wrap the lit side round the back.
    let vis = sun_shadow(p, n) * cloud_shadow(p);
    let wrap = max(dot(n, l) * 0.6 + 0.4, 0.0);
    let base = in.tint.rgb;
    var col = shade(p, n, base, 0.8, 0.0, 0.8);
    col = col + base * sun_light(p.y) * vis * wrap * 0.12 * (1.0 - in.tint.a);
    col = aerial(col, p);
    return vec4<f32>(col, 1.0);
}

@vertex
fn vs_ring(@location(0) pos: vec4<f32>, @location(1) nrm: vec4<f32>, @location(2) inst: vec4<f32>, @location(3) extra: vec4<f32>) -> MeshOut {
    let c = cos(inst.w);
    let s = sin(inst.w);
    // The ring is built facing +z; turn it to face along the path.
    let local = pos.xyz * extra.x;
    let rot = vec3<f32>(local.x * c - local.z * s, local.y, local.x * s + local.z * c);
    let w = inst.xyz + rot;
    let n = vec3<f32>(nrm.x * c - nrm.z * s, nrm.y, nrm.x * s + nrm.z * c);
    var out: MeshOut;
    out.clip = frame.view_proj * vec4<f32>(w, 1.0);
    out.world = w;
    out.normal = n;
    out.tint = extra;
    return out;
}

@fragment
fn fs_ring(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let p = in.world;
    let gold = vec3<f32>(1.0, 0.62, 0.22);
    var col = shade(p, n, gold, 0.25, 1.0, 1.0);
    // The next ring burns brightest; the rest glow less with distance.
    let v = normalize(frame.cam.xyz - p);
    let rim = pow(1.0 - abs(dot(n, v)), 2.0);
    let glow = in.tint.y * (2.5 + 6.0 * rim) * (1.0 + 2.0 * frame.ring.w);
    col = col + gold * glow;
    col = aerial(col, p);
    return vec4<f32>(col, 1.0);
}

@vertex
fn vs_glider(@location(0) pos: vec4<f32>, @location(1) nrm: vec4<f32>) -> MeshOut {
    let w = (frame.model * vec4<f32>(pos.xyz, 1.0)).xyz;
    var out: MeshOut;
    out.clip = frame.view_proj * vec4<f32>(w, 1.0);
    out.world = w;
    out.normal = normalize((frame.model * vec4<f32>(nrm.xyz, 0.0)).xyz);
    out.tint = vec4<f32>(pos.w, 0.0, 0.0, 0.0);
    return out;
}

@fragment
fn fs_glider(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(in.normal);
    if (!front) {
        n = -n;
    }
    let p = in.world;
    let canvas = vec3<f32>(0.86, 0.83, 0.76);
    let stripe = vec3<f32>(0.75, 0.12, 0.06);
    let frame_col = vec3<f32>(0.08, 0.08, 0.09);
    var albedo = canvas;
    var rough = 0.55;
    var metal = 0.0;
    if (in.tint.x > 0.5 && in.tint.x < 1.5) {
        albedo = stripe;
    }
    if (in.tint.x > 1.5) {
        albedo = frame_col;
        rough = 0.3;
        metal = 1.0;
    }
    var col = shade(p, n, albedo, rough, metal, 1.0);
    // Thin fabric glows when the sun is behind it.
    let l = normalize(frame.sun.xyz);
    let back = max(dot(-n, l), 0.0) * (1.0 - metal);
    col = col + albedo * sun_light(p.y) * back * 0.25 * sun_shadow(p, -n);
    return vec4<f32>(aerial(col, p), 1.0);
}

// ---- the sea --------------------------------------------------------------------

struct WaterOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

@vertex
fn vs_water(@builtin(vertex_index) vi: u32) -> WaterOut {
    var c = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let snap = floor(frame.cam.xz / 64.0) * 64.0;
    let xz = snap + c[vi] * 90000.0;
    let w = vec3<f32>(xz.x, 0.0, xz.y);
    var out: WaterOut;
    out.clip = frame.view_proj * vec4<f32>(w, 1.0);
    out.world = w;
    return out;
}

fn wave_normal(xz: vec2<f32>, t: f32, dist: f32) -> vec3<f32> {
    var d = vec2<f32>(0.0);
    let fade = 1.0 - smoothstep(300.0, 3000.0, dist);
    var dirs = array<vec2<f32>, 5>(vec2<f32>(0.8, 0.6), vec2<f32>(-0.4, 0.9), vec2<f32>(0.95, -0.3), vec2<f32>(-0.7, -0.7), vec2<f32>(0.2, 0.98));
    var lens = array<f32, 5>(38.0, 23.0, 13.0, 7.0, 4.1);
    for (var i = 0; i < 5; i = i + 1) {
        let k = 2.0 * PI / lens[i];
        let speed = sqrt(9.81 / k);
        let ph = dot(dirs[i], xz) * k - t * speed * k;
        let amp = lens[i] * 0.008;
        d = d + dirs[i] * cos(ph) * amp * k;
    }
    let near_k = 1.0 - smoothstep(80.0, 700.0, dist);
    let r1 = textureSampleLevel(noise3, samp_wrap, vec3<f32>(xz / 57.0 + vec2<f32>(t * 0.012, 0.0), t * 0.02), 0.0);
    let r2 = textureSampleLevel(noise3, samp_wrap, vec3<f32>(xz / 13.0 - vec2<f32>(0.0, t * 0.03), t * 0.04 + 0.5), 0.0);
    d = d + (vec2<f32>(r1.g, r1.b) - 0.5) * 0.35 * fade + (vec2<f32>(r2.g, r2.b) - 0.5) * 0.2 * near_k;
    d = d * mix(0.06, 1.0, fade);
    return normalize(vec3<f32>(-d.x, 1.0, -d.y));
}

@fragment
fn fs_water(in: WaterOut) -> @location(0) vec4<f32> {
    let p = in.world;
    let to_eye = frame.cam.xyz - p;
    let dist = length(to_eye);
    let v = to_eye / dist;
    let t = frame.cam.w;
    let n = wave_normal(p.xz, t, dist);
    let l = normalize(frame.sun.xyz);
    let ground = height_at(p.x, p.z);
    let depth = max(-ground, 0.0);
    let vis = sun_shadow(p, vec3<f32>(0.0, 1.0, 0.0)) * cloud_shadow(p);
    let sun = sun_light(0.0);
    // Below the surface: sand seen through the water, fading to deep blue.
    let absorb = exp(-vec3<f32>(0.45, 0.09, 0.06) * depth * 1.6);
    let amb = ambient(vec3<f32>(0.0, 1.0, 0.0));
    let bed = vec3<f32>(0.62, 0.55, 0.40) * (amb + sun * max(l.y, 0.0) * vis) / PI;
    let deep = vec3<f32>(0.004, 0.028, 0.040) * (amb + sun * 0.3) ;
    let under = bed * absorb + deep * (vec3<f32>(1.0) - absorb);
    // Above: the sky reflected, and the sun's own path across the waves.
    let r = reflect(-v, n);
    let fres = 0.02 + 0.98 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
    let sky = sky_radiance(normalize(vec3<f32>(r.x, max(r.y, 0.01), r.z)));
    let h = normalize(v + l);
    let a = 0.045 + 0.08 * smoothstep(200.0, 4000.0, dist);
    let a2 = a * a;
    let nh = max(dot(n, h), 0.0);
    let dd = nh * nh * (a2 - 1.0) + 1.0;
    let spec = a2 / (PI * dd * dd) * 0.25 * fres * max(dot(n, l), 0.0);
    var col = mix(under, sky, fres) + sun * spec * vis;
    // Foam where the sea meets the beach.
    let foam_band = (1.0 - smoothstep(0.0, 0.45, depth)) * step(0.01, depth + 0.6);
    let fn1 = textureSampleLevel(noise3, samp_wrap, vec3<f32>(p.xz / 6.0, t * 0.1), 0.0).g;
    let foam = foam_band * smoothstep(0.35, 0.7, fn1 + 0.4 * sin(depth * 6.0 - t * 1.7));
    col = mix(col, (amb + sun * max(l.y, 0.0) * vis) * 0.7 / PI, foam * 0.3);
    return vec4<f32>(aerial(col, p), 1.0);
}

// ---- the sky ----------------------------------------------------------------------

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = fullscreen(i);
    var out: SkyOut;
    // Reversed depth: 0 is infinitely far, so the sky fills what is left.
    out.clip = vec4<f32>(p.xy, 0.0, 1.0);
    out.ndc = p.xy;
    return out;
}

fn view_dir(ndc: vec2<f32>) -> vec3<f32> {
    let w = frame.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    return normalize(w.xyz / w.w - frame.cam.xyz);
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let dir = view_dir(in.ndc);
    var col = sky_radiance(dir);
    let s = normalize(frame.sun.xyz);
    let c = dot(dir, s);
    // The sun's disc, darker at its rim.
    let disc_cos = cos(0.0047 * 1.6);
    if (c > disc_cos) {
        let k = clamp((c - disc_cos) / (1.0 - disc_cos), 0.0, 1.0);
        let limb = 0.45 + 0.55 * pow(k, 0.4);
        col = col + sun_light(frame.cam.y) * 2200.0 * limb / SUN_E;
    }
    return vec4<f32>(col, 1.0);
}

// ---- the clouds ------------------------------------------------------------------
// Ray-marched through a slab of air between clouds.x and clouds.y metres, at
// half resolution: shape from a tiling 3D noise and a 2D weather map, light
// from a short march toward the sun (Beer's law with the powder darkening),
// sky light by height. Output: light scattered toward the eye (rgb) and how
// much of what lies behind still shows (a).

@group(1) @binding(0) var scene_depth: texture_depth_2d;

fn remap(x: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    return c + (x - a) / (b - a) * (d - c);
}

fn cloud_density(p: vec3<f32>, detail: bool) -> f32 {
    let base = frame.clouds.x;
    let top = frame.clouds.y;
    let hf = (p.y - base) / (top - base);
    if (hf <= 0.0 || hf >= 1.0) {
        return 0.0;
    }
    let w = weather_at(p.xz);
    let cov = frame.look.w;
    let coverage = clamp(remap(w.r, 1.0 - cov, 1.0, 0.0, 1.0), 0.0, 1.0);
    if (coverage <= 0.001) {
        return 0.0;
    }
    // Flat bottoms, rounded tops; some towers reach higher than others.
    let tall = 0.45 + 0.55 * w.g;
    let profile = smoothstep(0.0, 0.08, hf) * (1.0 - smoothstep(tall * 0.55, tall, hf));
    let q = p + vec3<f32>(frame.clouds.z, 0.0, frame.clouds.w);
    let n = textureSampleLevel(noise3, samp_wrap, q / 3400.0, 0.0);
    let wf = n.g * 0.625 + n.b * 0.25 + n.a * 0.125;
    let shape_n = remap(n.r, wf - 1.0, 1.0, 0.0, 1.0);
    var dens = clamp(remap(shape_n * profile, 1.0 - coverage, 1.0, 0.0, 1.0), 0.0, 1.0);
    if (detail && dens > 0.0) {
        let dn = textureSampleLevel(noise3, samp_wrap, q / 430.0 + vec3<f32>(0.0, frame.cam.w * 0.004, 0.0), 0.0);
        let erode = dn.g * 0.625 + dn.b * 0.25 + dn.a * 0.125;
        let e = mix(erode, 1.0 - erode, clamp(hf * 3.0, 0.0, 1.0));
        dens = clamp(remap(dens, e * 0.5, 1.0, 0.0, 1.0), 0.0, 1.0);
    }
    return dens * coverage;
}

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return fullscreen(i);
}

@fragment
fn fs_clouds(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = frame.res.zw;
    let ndc = vec2<f32>(pos.x / size.x * 2.0 - 1.0, 1.0 - pos.y / size.y * 2.0);
    let dir = view_dir(ndc);
    let eye = frame.cam.xyz;
    // How far the solid scene is behind this pixel.
    let full = vec2<i32>(clamp(pos.xy * abs(frame.res.xy) / size, vec2<f32>(0.0), abs(frame.res.xy) - 1.0));
    let z = textureLoad(scene_depth, full, 0);
    var scene_t = 1e9;
    if (z > 0.0) {
        let wp = frame.inv_view_proj * vec4<f32>(ndc, z, 1.0);
        scene_t = length(wp.xyz / wp.w - eye);
    }
    let base = frame.clouds.x;
    let top = frame.clouds.y;
    var t0 = 0.0;
    var t1 = 0.0;
    if (abs(dir.y) < 1e-4) {
        if (eye.y > base && eye.y < top) {
            t1 = 30000.0;
        }
    } else {
        let ta = (base - eye.y) / dir.y;
        let tb = (top - eye.y) / dir.y;
        t0 = max(min(ta, tb), 0.0);
        t1 = max(ta, tb);
    }
    t1 = min(min(t1, scene_t), 30000.0);
    if (t1 <= t0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let steps = 56;
    let dt = max((t1 - t0) / f32(steps), 25.0);
    let jitter = ign(pos.xy, frame.look.z);
    let l = normalize(frame.sun.xyz);
    let c = dot(dir, l);
    let phase = mix(phase_hg(c, 0.75), phase_hg(c, -0.25), 0.3) * 4.0 * PI;
    let sun_col = sun_light(base);
    let sky_up = sky_radiance(vec3<f32>(0.0, 1.0, 0.0)) * PI;
    let sky_side = sky_radiance(normalize(vec3<f32>(dir.x, 0.1, dir.z))) * PI;
    var tr = 1.0;
    var lum = vec3<f32>(0.0);
    var first = -1.0;
    var t = t0 + dt * jitter;
    for (var i = 0; i < steps; i = i + 1) {
        if (t > t1 || tr < 0.02) {
            break;
        }
        let p = eye + dir * t;
        let d = cloud_density(p, true);
        if (d > 0.0) {
            if (first < 0.0) {
                first = t;
            }
            let sigma = d * 0.045;
            // March toward the sun through what lies above.
            var od = 0.0;
            var ls = 18.0;
            var lp = p;
            for (var k = 0; k < 5; k = k + 1) {
                lp = lp + l * ls;
                od = od + cloud_density(lp, k < 2) * ls;
                ls = ls * 1.9;
            }
            od = od * 0.045;
            let beer = exp(-od) + 0.35 * exp(-od * 0.2);
            let powder = 1.0 - exp(-sigma * 160.0);
            let hf = (p.y - base) / (top - base);
            let amb = mix(sky_side * 0.5, sky_up, hf) * (0.25 + 0.45 * hf);
            let s = sun_col * beer * phase * mix(0.6, 1.0, powder) + amb;
            let st = exp(-sigma * dt);
            lum = lum + tr * s * (1.0 - st);
            tr = tr * st;
        }
        t = t + dt;
    }
    if (first > 0.0) {
        // Far clouds sink into the haze like everything else.
        let fade = exp(-first / 26000.0);
        let haze = sky_radiance(normalize(vec3<f32>(dir.x, max(dir.y, 0.015), dir.z)));
        lum = lum * fade + haze * (1.0 - tr) * (1.0 - fade);
    }
    return vec4<f32>(lum, tr);
}
