// Two small tables the sky and every lit surface read: how much sunlight
// survives the air (transmittance, once), and the colour of the whole sky
// seen from the camera (sky-view, every frame). After Hillaire 2020.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var trans_lut: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return fullscreen(i);
}

@fragment
fn fs_transmittance(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy / vec2<f32>(256.0, 64.0);
    let mu = uv.x * 2.0 - 1.0;
    let r = RG + uv.y * uv.y * (RT - RG);
    let ro = vec3<f32>(0.0, r, 0.0);
    let rd = vec3<f32>(sqrt(max(1.0 - mu * mu, 0.0)), mu, 0.0);
    if (sphere_hit(ro, rd, RG) > 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let len = sphere_exit(ro, rd, RT);
    let steps = 40;
    let dt = len / f32(steps);
    var depth = vec3<f32>(0.0);
    for (var i = 0; i < steps; i = i + 1) {
        let p = ro + rd * (f32(i) + 0.5) * dt;
        depth = depth + extinction_at(length(p) - RG) * dt;
    }
    return vec4<f32>(exp(-depth), 1.0);
}

fn transmittance(r: f32, mu: f32) -> vec3<f32> {
    return textureSampleLevel(trans_lut, samp, trans_uv(r, mu), 0.0).rgb;
}

@fragment
fn fs_skyview(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy / vec2<f32>(200.0, 120.0);
    let az = uv.x * PI;
    let s = uv.y * 2.0 - 1.0;
    let el = sign(s) * s * s * PI * 0.5;
    let sun = normalize(frame.sun.xyz);
    let sun_el = asin(clamp(sun.y, -1.0, 1.0));
    // Work in a frame where the sun lies in the x-y plane.
    let rd = vec3<f32>(cos(el) * cos(az), sin(el), cos(el) * sin(az));
    let sd = vec3<f32>(cos(sun_el), sin(sun_el), 0.0);
    let r0 = RG + 0.002 + max(frame.cam.y, 0.0) * 0.001;
    let ro = vec3<f32>(0.0, r0, 0.0);
    var len = sphere_exit(ro, rd, RT);
    let ground = sphere_hit(ro, rd, RG);
    if (ground > 0.0) {
        len = ground;
    }
    let steps = 30;
    let c = dot(rd, sd);
    let pr = phase_rayleigh(c);
    let pm = phase_mie(c);
    var lum = vec3<f32>(0.0);
    var tr = vec3<f32>(1.0);
    var t = 0.0;
    for (var i = 0; i < steps; i = i + 1) {
        // Smaller steps near the eye, where the air is thickest.
        let f0 = f32(i) / f32(steps);
        let f1 = f32(i + 1) / f32(steps);
        let t1 = len * f1 * f1;
        let dt = t1 - t;
        let p = ro + rd * (t + dt * 0.5);
        t = t1;
        let r = length(p);
        let h = r - RG;
        let d = densities(h);
        let up = p / r;
        let sun_tr = transmittance(r, dot(up, sd));
        let ray = RAY_S * d.x;
        let mie = MIE_S * d.y;
        let ext = ray + vec3<f32>(MIE_E * d.y) + OZ_A * d.z;
        // Light scattered more than once, folded into an isotropic floor.
        let multi = (ray + vec3<f32>(mie)) * (sun_tr * 0.18 + vec3<f32>(0.004)) * max(dot(up, sd) + 0.25, 0.0);
        let scat = (ray * pr + vec3<f32>(mie * pm)) * sun_tr + multi;
        let st = exp(-ext * dt);
        lum = lum + tr * (scat - scat * st) / max(ext, vec3<f32>(1e-6));
        tr = tr * st;
        _ = f0;
    }
    return vec4<f32>(lum, 1.0);
}
