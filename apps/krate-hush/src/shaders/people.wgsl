// The modelled people: skinned here, then lit by the house's own fragment
// shader (scene.wgsl's fs_scene, renamed fs_people, with its one texture
// read swapped for people_albedo below; people_gpu.rs joins the two).
//
// Layers a person's vertices carry, so fs_scene's surface table treats
// each part as what it is: skin 26, cloth 27 (the house's weave), flat 16
// (shoes); and three read from the people's own texture instead: hair 28
// and 29 (the two hair cards), eyes 30.

struct Person {
    bones: array<vec4<f32>, 201>,   // 67 bones, three rows each
    colours: array<vec4<f32>, 8>,   // skin, top, trousers, shoes, hair, eyes, brows, trim
    look: vec4<f32>,                // top kind, body, top thickness, trouser thickness
    extra: vec4<f32>,               // room, hair layer
};

@group(1) @binding(0) var<uniform> person: Person;
@group(1) @binding(1) var ptex: texture_2d_array<f32>;
@group(1) @binding(2) var psamp: sampler;

fn bone(i: u32, p: vec4<f32>) -> vec3<f32> {
    let b = i * 3u;
    return vec3<f32>(dot(person.bones[b], p), dot(person.bones[b + 1u], p), dot(person.bones[b + 2u], p));
}

fn skin_point(p: vec4<f32>, j: vec4<u32>, w: vec4<f32>) -> vec3<f32> {
    return bone(j.x, p) * w.x + bone(j.y, p) * w.y + bone(j.z, p) * w.z + bone(j.w, p) * w.w;
}

struct Skinned {
    world: vec3<f32>,
    normal: vec3<f32>,
};

fn skin(pos: vec3<f32>, nrm: vec4<f32>, ex: vec4<u32>, jn: vec4<u32>, wt: vec4<f32>) -> Skinned {
    let kind = ex.x;
    // Cloth stands off the body by its thickness, less at a cuff or hem.
    var thick = 0.0;
    if (kind == 1u) { thick = person.look.z; }
    if (kind == 2u) { thick = person.look.w; }
    if (kind == 3u) { thick = 0.007; }
    // Hair made for a smaller head than these: lift it off the scalp.
    if (kind == 4u) { thick = 0.0035; }
    let edge = f32(ex.z) / 255.0 * 0.1;
    var taper = clamp(edge / 0.03, 0.3, 1.0);
    // A top's bottom hangs loose over the trousers, most at its hem.
    var slack = 0.0;
    if (kind == 1u && (ex.y & 64u) != 0u) {
        taper = 1.0;
        slack = 0.012 * (1.0 - clamp(edge / 0.12, 0.0, 1.0));
    }
    let n = normalize(nrm.xyz);
    // The band round a hoodie's neck is the hood's rolled edge: fuller.
    var roll = 0.0;
    if (kind == 1u && (ex.y & 32u) != 0u) {
        let tk = u32(person.look.x + 0.5);
        // A hoodie's hood edge, a jacket's collar.
        roll = select(select(0.0, 0.008, tk == 3u), 0.013, tk == 0u);
    }
    // A coat or a jacket hangs off the chest: the stand-off measured for a
    // coat (the normal's fourth part), some of it for a hoodie.
    let top = u32(person.look.x + 0.5);
    var hang = 0.0;
    if (kind == 1u) {
        let k = select(select(select(0.15, 0.55, top == 0u), 1.0, top == 1u), 0.9, top == 3u);
        hang = max(nrm.w, 0.0) * 0.05 * k;
    }
    let p = pos + n * (thick * taper + roll + hang + slack);
    var s: Skinned;
    s.world = skin_point(vec4<f32>(p, 1.0), jn, wt);
    s.normal = normalize(skin_point(vec4<f32>(n, 0.0), jn, wt));
    return s;
}

@vertex
fn vs_people(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) nrm: vec4<f32>,
    @location(3) ex: vec4<u32>,
    @location(4) jn: vec4<u32>,
    @location(5) wt: vec4<f32>,
) -> VsOut {
    let s = skin(pos, nrm, ex, jn, wt);
    let kind = ex.x;
    let flags = ex.y;
    let edge = f32(ex.z) / 255.0 * 0.1;
    let shade = f32(ex.w) / 255.0;
    let top = u32(person.look.x + 0.5);
    var out: VsOut;
    out.clip = frame.view_proj * vec4<f32>(s.world, 1.0);
    out.world = s.world;
    out.normal = s.normal;
    out.glow = 0.0;
    out.room = u32(person.extra.x + 0.5);
    var tint = person.colours[min(kind, 7u)].rgb;
    var layer = 27;
    var tuv = uv;
    if (kind == 0u) {
        layer = 26;
    } else if (kind == 4u) {
        layer = 28 + i32(person.extra.y + 0.5);
    } else if (kind == 6u) {
        // Brows: a plain colour (the hair card's streaks read as smudges).
        layer = 16;
    } else if (kind == 5u) {
        layer = 30;
    } else {
        // Cloth: the house's weave, small on the body.
        tuv = uv * 7.0;
        tint = tint * shade;
        if (kind == 1u) {
            let hem = (flags & 16u) != 0u;
            let pocket = (flags & 2u) != 0u;
            let collar = (flags & 8u) != 0u;
            if (top == 0u && pocket) { tint = tint * 0.78; }
            if (top == 2u && hem) { tint = tint * (0.78 + 0.08 * sin(uv.x * 900.0)); }
            if (top == 0u && hem) { tint = tint * 0.85; }
            if (top == 3u && collar) { tint = tint * 0.8; }
        }
        if (kind == 2u && (flags & 16u) != 0u) { tint = tint * 0.88; }
        if (kind == 3u) {
            layer = 16;
            if ((flags & 1u) != 0u) { tint = vec3<f32>(0.03, 0.028, 0.026); }
        }
    }
    out.uv = tuv;
    out.tint = tint;
    out.layer = layer;
    return out;
}

@vertex
fn vs_people_shadow(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) nrm: vec4<f32>,
    @location(3) ex: vec4<u32>,
    @location(4) jn: vec4<u32>,
    @location(5) wt: vec4<f32>,
) -> @builtin(position) vec4<f32> {
    let s = skin(pos, nrm, ex, jn, wt);
    return frame.light_vp * vec4<f32>(s.world, 1.0);
}

// What fs_scene reads instead of the house's texture for a person.
fn people_albedo(in: VsOut) -> vec3<f32> {
    var pl = i32(person.look.y + 0.5);
    if (in.layer == 28) { pl = 2; }
    if (in.layer == 29) { pl = 3; }
    if (in.layer == 30) { pl = 4; }
    let own = textureSample(ptex, psamp, in.uv, pl).rgb;
    let house = textureSample(tex, samp, in.uv, in.layer).rgb;
    let mine = in.layer == 26 || in.layer >= 28;
    return select(house, own, mine);
}
