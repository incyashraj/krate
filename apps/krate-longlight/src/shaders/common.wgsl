// Shared by every pass: the frame's uniforms and the atmosphere model.
// Distances in the atmosphere are kilometres; everything else is metres.

struct Frame {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    shadow0: mat4x4<f32>,
    shadow1: mat4x4<f32>,
    model: mat4x4<f32>,
    cam: vec4<f32>,      // xyz camera, w seconds
    sun: vec4<f32>,      // xyz toward the sun, w sun strength
    look: vec4<f32>,     // x exposure, y srgb-needs-encoding, z frame number, w cloud cover
    clouds: vec4<f32>,   // x base, y top (m), zw wind offset (m)
    ring: vec4<f32>,     // xyz next ring, w ring flash 0..1
    fx: vec4<f32>,       // x crash fade, y world size, z heightmap side, w shadow0 half-size
    res: vec4<f32>,      // xy render size, zw cloud target size
};

const PI: f32 = 3.14159265;
const RG: f32 = 6360.0;
const RT: f32 = 6460.0;
const RAY_S: vec3<f32> = vec3<f32>(0.005802, 0.013558, 0.0331);
const MIE_S: f32 = 0.003996;
const MIE_E: f32 = 0.008396;
const OZ_A: vec3<f32> = vec3<f32>(0.00065, 0.001881, 0.000085);

fn densities(h: f32) -> vec3<f32> {
    return vec3<f32>(exp(-h / 8.0), exp(-h / 1.2), max(0.0, 1.0 - abs(h - 25.0) / 15.0));
}

fn extinction_at(h: f32) -> vec3<f32> {
    let d = densities(h);
    return RAY_S * d.x + vec3<f32>(MIE_E * d.y) + OZ_A * d.z;
}

// Distance along a ray from inside a sphere of radius r to its surface.
fn sphere_exit(ro: vec3<f32>, rd: vec3<f32>, r: f32) -> f32 {
    let b = dot(ro, rd);
    let c = dot(ro, ro) - r * r;
    let d = b * b - c;
    if (d < 0.0) {
        return -1.0;
    }
    return -b + sqrt(d);
}

// Distance to the nearest hit of a sphere in front of the ray, or -1.
fn sphere_hit(ro: vec3<f32>, rd: vec3<f32>, r: f32) -> f32 {
    let b = dot(ro, rd);
    let c = dot(ro, ro) - r * r;
    let d = b * b - c;
    if (d < 0.0) {
        return -1.0;
    }
    let t = -b - sqrt(d);
    if (t < 0.0) {
        return -1.0;
    }
    return t;
}

fn trans_uv(r: f32, mu: f32) -> vec2<f32> {
    return vec2<f32>(clamp(mu * 0.5 + 0.5, 0.0, 1.0), sqrt(clamp((r - RG) / (RT - RG), 0.0, 1.0)));
}

fn phase_rayleigh(c: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + c * c);
}

fn phase_hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

fn phase_mie(c: f32) -> f32 {
    let g = 0.8;
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    return k * (1.0 + c * c) / pow(max(1.0 + g * g - 2.0 * g * c, 1e-4), 1.5);
}

// Sky-view table mapping: u is the angle from the sun's bearing (0..pi),
// v the elevation, squeezed toward the horizon where the sky changes most.
fn sky_uv(dir: vec3<f32>, sun: vec3<f32>) -> vec2<f32> {
    let el = asin(clamp(dir.y, -1.0, 1.0));
    let flat_d = normalize(vec2<f32>(dir.x, dir.z) + vec2<f32>(1e-5, 0.0));
    let flat_s = normalize(vec2<f32>(sun.x, sun.z) + vec2<f32>(1e-5, 0.0));
    let az = acos(clamp(dot(flat_d, flat_s), -1.0, 1.0)) / PI;
    let s = sign(el) * sqrt(abs(el) / (PI * 0.5));
    return vec2<f32>(az, 0.5 + 0.5 * s);
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// Interleaved gradient noise: a cheap dither that hides banding and steps.
fn ign(p: vec2<f32>, frame_no: f32) -> f32 {
    let q = p + 5.588238 * (frame_no % 64.0);
    return fract(52.9829189 * fract(dot(q, vec2<f32>(0.06711056, 0.00583715))));
}

fn fullscreen(i: u32) -> vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// GGX specular with Smith visibility and Schlick Fresnel.
fn brdf(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, albedo: vec3<f32>, rough: f32, metal: f32) -> vec3<f32> {
    let h = normalize(v + l);
    let nl = max(dot(n, l), 0.0);
    let nv = max(dot(n, v), 1e-3);
    let nh = max(dot(n, h), 0.0);
    let vh = max(dot(v, h), 0.0);
    let a = max(rough * rough, 0.002);
    let a2 = a * a;
    let dd = nh * nh * (a2 - 1.0) + 1.0;
    let ndf = a2 / (PI * dd * dd);
    let k = a * 0.5;
    let vis = 1.0 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k) * 4.0);
    let f0 = mix(vec3<f32>(0.04), albedo, metal);
    let f = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - vh, 5.0);
    let spec = f * ndf * vis;
    let diff = (vec3<f32>(1.0) - f) * (1.0 - metal) * albedo / PI;
    return (diff + spec) * nl;
}
