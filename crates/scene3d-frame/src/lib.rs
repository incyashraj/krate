//! The half of the GPU `gfx.scene3d` backend that is not the GPU.
//!
//! Everything between an app's calls and a buffer of vertices: the camera
//! basis, the projection used to cull and drop triangles exactly as the
//! software rasterizer does, the transform `place` applies, the vertex
//! layout the shader reads, the lighting a scene asked for and its
//! sanitising, the opaque-then-blended sort, the uniform block, and the two
//! WGSL shaders themselves.
//!
//! It lives apart from `krate-scene3d-gpu` so that a browser tab draws the
//! same scene the desktop does without wgpu: the web Player compiles this
//! crate into its own module (crates/adapter-web) and hands the vertices to
//! the page's WebGPU, while the desktop hands them to wgpu. One set of rules,
//! two GPUs; a change here changes both, which is the point.
//!
//! No dependency beyond `bytemuck`, so it builds for wasm32 as it is.

use bytemuck::{Pod, Zeroable};

/// The scene's shader, for the main pass.
pub const SCENE_WGSL: &str = include_str!("scene.wgsl");
/// The shadow pass's shader: the scene from the light, depth only.
pub const SHADOW_WGSL: &str = include_str!("shadow.wgsl");

/// Largest edge of a GPU 3D surface.
///
/// Higher than the CPU rasterizer's 1920 because the cost is no longer linear
/// in pixels on this thread -- but not unbounded: the readback buffer is
/// width x height x 4 bytes and has to be mapped every frame, and a texture
/// larger than the display is pixels nobody sees.
pub const MAX_EDGE: u32 = 4_096;

/// Largest edge of an uploaded texture, matching the CPU path's limit.
///
/// The same number on both backends on purpose: an app that uploads a texture
/// must not have it accepted on one machine and refused on another.
pub const MAX_TEXTURE_EDGE: u32 = 1_024;

/// How far the depth range reaches. The CPU path compares raw camera-space z
/// with no near or far plane at all; a depth buffer needs a bounded range, and
/// this is chosen large enough that no scene a Krate app builds reaches it.
pub const FAR: f32 = 10_000.0;

/// Where triangles are clipped, in front of the eye: the CPU rasterizer's
/// `NEAR`, so the two backends cut a face in the same place. A hair beyond
/// `project`'s 0.01 so a corner a cut puts on the plane still projects.
pub const NEAR: f32 = 0.05;

/// Edge of the shadow map, in texels.
///
/// 2048 rather than 1024: the map covers a square the app sizes with
/// `shadow_radius`, so every doubling of radius halves the detail. At 2048 a
/// 40-unit plaza gets a texel every 4 cm, which is finer than an eye finds an
/// edge at that distance. It costs 16 MB of depth, once.
pub const SHADOW_EDGE: u32 = 2_048;

/// Every texture layer is this square. One size for all of them is what an
/// array texture requires, and 1024 matches `MAX_TEXTURE_EDGE` so no upload
/// the CPU path accepts has to be shrunk here.
pub const LAYER_EDGE: u32 = 1_024;

/// Bit 0 of a vertex's flags: this vertex carries a real normal.
pub const FLAG_SMOOTH: u32 = 1;
/// Bit 1: this triangle wears a real texture rather than the white fallback.
/// The two CPU shading paths clamp the tint differently and the shader has to
/// know which it is reproducing.
pub const FLAG_TEXTURED: u32 = 2;
/// Bit 2: this triangle wears a normal map, in the layer named by
/// `normal_layer`.
pub const FLAG_NORMAL_MAP: u32 = 4;
/// Bit 3: draw at exactly the tint asked for -- no shading, no fog, no tone
/// mapping. For overlays.
pub const FLAG_UNLIT: u32 = 8;

/// One vertex as the shader wants it.
///
/// Per-vertex tint rather than a uniform per draw: the CPU path takes one tint
/// per call and an app makes many calls, so folding the tint into the vertex
/// lets a whole frame become ONE draw. That is the single biggest difference
/// between the two backends -- the racing game submits four thousand calls a
/// frame, and four thousand GPU draws would be slower than the CPU path.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub tint: [f32; 4],
    /// Bits 0-2 are the smooth, textured and normal-map flags; bits 8 and up
    /// are the colour texture layer.
    pub flags: u32,
    /// The direction the texture's +u runs, in world space.
    pub tangent: [f32; 3],
    /// Which layer holds this triangle's normal map.
    pub normal_layer: u32,
}

impl Vertex {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        position: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        tint: [f32; 4],
        smooth: bool,
        textured: bool,
        layer: u32,
        tangent: Option<[f32; 3]>,
        normal_layer: u32,
        unlit: bool,
    ) -> Self {
        Self {
            position,
            normal,
            uv,
            tint,
            flags: (if smooth { FLAG_SMOOTH } else { 0 })
                | (if textured { FLAG_TEXTURED } else { 0 })
                | (if tangent.is_some() {
                    FLAG_NORMAL_MAP
                } else {
                    0
                })
                | (if unlit { FLAG_UNLIT } else { 0 })
                | (layer << 8),
            tangent: tangent.unwrap_or([1.0, 0.0, 0.0]),
            normal_layer,
        }
    }
}

/// The camera basis and light, as the shader's uniform block.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CameraUniform {
    pub right: [f32; 4],
    pub up: [f32; 4],
    pub forward: [f32; 4],
    pub eye: [f32; 4],
    pub lens: [f32; 4],
    pub light: [f32; 4],
    pub surface: [f32; 4],
    pub fog: [f32; 4],
    pub fill_dir: [f32; 4],
    pub fill_color: [f32; 4],
    pub light_view_proj: [[f32; 4]; 4],
    pub shadow: [f32; 4],
}

impl CameraUniform {
    /// The block as the floats it is made of, in the shader's order: what a
    /// host that is not wgpu (the browser Player) writes into its buffer.
    pub fn as_floats(&self) -> &[f32] {
        bytemuck::cast_slice(bytemuck::bytes_of(self))
    }
}

/// How a scene is lit, beyond the one directional light.
///
/// The default is exactly what the software rasterizer does, so a scene that
/// never sets this is pixel-identical on both backends. Every field here is
/// something the CPU path cannot do, which is why the default has to be "as
/// though none of it exists".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// Brightness a surface facing away from the light still has, for a mesh
    /// drawn through `triangles` or `textured`.
    pub ambient_flat: f32,
    /// The same, for a mesh drawn through `smooth`.
    pub ambient_smooth: f32,
    /// How sharp a highlight the surface takes: 0 is chalk, 1 is polished.
    pub specular: f32,
    /// How tight the highlight is: 8 is a wide sheen, 128 a small hot spot.
    pub shininess: f32,
    /// How quickly distance fades into `fog_color`. Zero is off.
    pub fog_density: f32,
    pub fog_color: [f32; 3],
    /// A second directional light, or `None`.
    pub fill: Option<([f32; 3], [f32; 3])>,
    /// How far around the camera cast shadows reach, in world units. Zero is
    /// off.
    ///
    /// A radius rather than a world box because a shadow map is a fixed grid
    /// of texels spread over whatever area it covers: cover a two-kilometre
    /// circuit and each texel is metres wide, which is a shadow with stairs on
    /// it. Following the camera keeps the detail where somebody is looking.
    pub shadow_radius: f32,
    /// Shadow edge blur, in texels. Zero is a hard edge.
    pub shadow_softness: f32,
    /// How hard to roll bright values back toward white instead of clipping
    /// them. Zero keeps the old hard clamp, so a scene that never asks is
    /// unchanged.
    pub exposure: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            // The two shading floors the software rasterizer uses. Changing
            // either default would change every existing scene.
            ambient_flat: 0.35,
            ambient_smooth: 0.22,
            specular: 0.0,
            shininess: 32.0,
            fog_density: 0.0,
            fog_color: [0.6, 0.7, 0.8],
            fill: None,
            shadow_radius: 0.0,
            shadow_softness: 1.0,
            exposure: 0.0,
        }
    }
}

/// A triangle waiting to be drawn, kept so the blended pass can be sorted.
struct Queued {
    verts: [Vertex; 3],
    /// Coverage below 1 means this triangle blends and must not write depth.
    alpha: f32,
    /// Camera-space depth at the centroid, for the back-to-front sort.
    sort_z: f32,
}

/// One scene's state between frames: what it looks at, how it is lit, and
/// the triangles queued since the last clear.
///
/// The method names and behaviour mirror `krate_runtime::scene3d::Scene`, as
/// `GpuScene`'s always did; `GpuScene` now holds one of these and keeps only
/// the GPU objects itself.
pub struct Frame {
    width: u32,
    height: u32,
    /// How many textures were uploaded, so a handle can be checked.
    layers: u32,
    eye: [f32; 3],
    look_at: [f32; 3],
    fov_degrees: f32,
    light: [f32; 3],
    cull_back_faces: bool,
    clear: [f32; 4],
    lighting: Lighting,
    queued: Vec<Queued>,
}

impl Frame {
    /// A scene `width` x `height` pixels, or `None` outside `1..=MAX_EDGE`.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
            return None;
        }
        Some(Self {
            width,
            height,
            layers: 0,
            eye: [0.0, 0.0, 4.0],
            look_at: [0.0, 0.0, 0.0],
            fov_degrees: 60.0,
            light: normalize([-0.4, -0.7, -0.6]),
            cull_back_faces: false,
            clear: [0.063, 0.078, 0.125, 1.0],
            lighting: Lighting::default(),
            queued: Vec::new(),
        })
    }

    /// Draw at a new size, keeping everything else. A tab resizes a scene
    /// with its widget; the projection is the only thing the size changes.
    pub fn set_size(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
            return false;
        }
        self.width = width;
        self.height = height;
        true
    }

    /// The colour a frame clears to.
    pub fn clear_colour(&self) -> [f32; 4] {
        self.clear
    }

    /// How many textures have been uploaded.
    pub fn layer_count(&self) -> u32 {
        self.layers
    }

    /// How many triangles are queued for the next frame.
    pub fn queued(&self) -> usize {
        self.queued.len()
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    // ---------------------------------------------------- the CPU path's API

    /// Clear colour and depth. Call this at the start of every frame.
    pub fn clear(&mut self, sky: [f32; 4]) {
        // Anything queued and not yet drawn belongs to the frame being
        // cleared, so it is dropped rather than drawn over the new sky.
        self.queued.clear();
        self.clear = sky;
    }

    pub fn set_camera(&mut self, eye: [f32; 3], look_at: [f32; 3], fov_degrees: f32) {
        self.eye = eye;
        self.look_at = look_at;
        // Degenerate fields of view produce a projection that divides by zero
        // or inverts the scene; clamped rather than refused, matching the CPU
        // path, because an app sweeping a zoom through a bad value should
        // distort rather than fail.
        self.fov_degrees = fov_degrees.clamp(5.0, 150.0);
    }

    pub fn set_cull_back_faces(&mut self, enabled: bool) {
        self.cull_back_faces = enabled;
    }

    /// Set how the scene is lit beyond the one directional light.
    ///
    /// Sanitised rather than refused: a NaN shininess or a negative fog
    /// density is an app bug, and the honest response is to render something
    /// sensible rather than to fail a frame the author cannot see.
    pub fn set_lighting(&mut self, lighting: Lighting) {
        let clean = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        self.lighting = Lighting {
            ambient_flat: clean(lighting.ambient_flat, 0.35).clamp(0.0, 1.0),
            ambient_smooth: clean(lighting.ambient_smooth, 0.22).clamp(0.0, 1.0),
            specular: clean(lighting.specular, 0.0).clamp(0.0, 4.0),
            // Below 1 the exponent inverts the highlight into a dark patch.
            shininess: clean(lighting.shininess, 32.0).clamp(1.0, 512.0),
            fog_density: clean(lighting.fog_density, 0.0).max(0.0),
            fog_color: lighting.fog_color,
            fill: lighting.fill.map(|(dir, colour)| (normalize(dir), colour)),
            shadow_radius: clean(lighting.shadow_radius, 0.0).max(0.0),
            shadow_softness: clean(lighting.shadow_softness, 1.0).clamp(0.0, 4.0),
            // Zero stays zero -- it means "keep the clamp" rather than "no
            // exposure" -- so only a positive value is floored at something
            // usable.
            exposure: {
                let e = clean(lighting.exposure, 0.0).clamp(0.0, 8.0);
                if e > 0.0 {
                    e.max(0.05)
                } else {
                    0.0
                }
            },
        };
    }

    pub fn lighting(&self) -> Lighting {
        self.lighting
    }

    pub fn set_light(&mut self, direction: [f32; 3]) {
        let light = normalize(direction);
        // A zero-length direction would light nothing at all and read as a
        // rendering bug; keep the previous light instead.
        if length(light) > 0.0 {
            self.light = light;
        }
    }

    /// Accept an image and give it a handle, one-based so zero stays
    /// invalid. Returns the handle and the pixels scaled into the array's
    /// fixed cell, for the backend to put in its texture array.
    pub fn upload_texture(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(u64, Vec<u8>), String> {
        let expected = width as usize * height as usize * 4;
        if width == 0 || height == 0 || rgba.len() != expected {
            return Err(format!(
                "a {width}x{height} texture needs exactly {expected} RGBA bytes, got {}",
                rgba.len()
            ));
        }
        if width > MAX_TEXTURE_EDGE || height > MAX_TEXTURE_EDGE {
            return Err(format!(
                "a texture may be at most {MAX_TEXTURE_EDGE}x{MAX_TEXTURE_EDGE}, \
                 got {width}x{height}"
            ));
        }
        // Scaled into the array's fixed cell. Every layer of an array texture
        // is the same size, and stretching rather than padding keeps `uv`
        // meaning the same fraction of the image it means on the CPU path.
        let pixels = scale_to(rgba, width, height, LAYER_EDGE);
        self.layers += 1;
        Ok((u64::from(self.layers), pixels))
    }

    /// Draw a flat list of `x,y,z` triples as triangles, one tint for all.
    pub fn triangles(&mut self, vertices: &[f32], tint: [f32; 4]) {
        for chunk in vertices.chunks_exact(9) {
            let a = [chunk[0], chunk[1], chunk[2]];
            let b = [chunk[3], chunk[4], chunk[5]];
            let c = [chunk[6], chunk[7], chunk[8]];
            self.push_face(
                a,
                b,
                c,
                None,
                [[0.0; 2]; 3],
                0,
                tint,
                false,
                false,
                None,
                0,
                false,
            );
        }
    }

    /// Draw triangles wearing a texture.
    pub fn textured(&mut self, vertices: &[f32], uvs: &[f32], texture: u64, tint: [f32; 4]) {
        let Some(layer) = self.layer_of(texture) else {
            return;
        };
        for (chunk, uv) in vertices.chunks_exact(9).zip(uvs.chunks_exact(6)) {
            let a = [chunk[0], chunk[1], chunk[2]];
            let b = [chunk[3], chunk[4], chunk[5]];
            let c = [chunk[6], chunk[7], chunk[8]];
            let uv = [[uv[0], uv[1]], [uv[2], uv[3]], [uv[4], uv[5]]];
            self.push_face(a, b, c, None, uv, layer, tint, false, true, None, 0, false);
        }
    }

    /// Draw triangles with a normal per vertex, so curvature shades smoothly.
    pub fn smooth(
        &mut self,
        vertices: &[f32],
        normals: &[f32],
        uvs: &[f32],
        texture: u64,
        tint: [f32; 4],
    ) {
        let Some(layer) = self.layer_of(texture) else {
            return;
        };
        let triples = vertices
            .chunks_exact(9)
            .zip(normals.chunks_exact(9))
            .zip(uvs.chunks_exact(6));
        for ((chunk, n), uv) in triples {
            let a = [chunk[0], chunk[1], chunk[2]];
            let b = [chunk[3], chunk[4], chunk[5]];
            let c = [chunk[6], chunk[7], chunk[8]];
            let corner = [[n[0], n[1], n[2]], [n[3], n[4], n[5]], [n[6], n[7], n[8]]];
            let uv = [[uv[0], uv[1]], [uv[2], uv[3]], [uv[4], uv[5]]];
            self.push_face(
                a,
                b,
                c,
                Some(corner),
                uv,
                layer,
                tint,
                true,
                true,
                None,
                0,
                false,
            );
        }
    }

    /// Draw triangles with a normal map, so a flat surface has bumps.
    ///
    /// `tangents` gives the direction the texture's +u runs, per vertex, in
    /// world space. The host cannot derive it: two triangles sharing a normal
    /// can have their textures laid on at different angles, and the light has
    /// to react to the one the author chose.
    #[allow(clippy::too_many_arguments)]
    pub fn normal_mapped(
        &mut self,
        vertices: &[f32],
        normals: &[f32],
        tangents: &[f32],
        uvs: &[f32],
        texture: u64,
        normal_texture: u64,
        tint: [f32; 4],
    ) {
        let (Some(layer), Some(normal_layer)) =
            (self.layer_of(texture), self.layer_of(normal_texture))
        else {
            return;
        };
        let quads = vertices
            .chunks_exact(9)
            .zip(normals.chunks_exact(9))
            .zip(tangents.chunks_exact(9))
            .zip(uvs.chunks_exact(6));
        for (((chunk, n), t), uv) in quads {
            let a = [chunk[0], chunk[1], chunk[2]];
            let b = [chunk[3], chunk[4], chunk[5]];
            let c = [chunk[6], chunk[7], chunk[8]];
            let corner = [[n[0], n[1], n[2]], [n[3], n[4], n[5]], [n[6], n[7], n[8]]];
            let tan = [[t[0], t[1], t[2]], [t[3], t[4], t[5]], [t[6], t[7], t[8]]];
            let uv = [[uv[0], uv[1]], [uv[2], uv[3]], [uv[4], uv[5]]];
            self.push_face(
                a,
                b,
                c,
                Some(corner),
                uv,
                layer,
                tint,
                true,
                true,
                Some(tan),
                normal_layer,
                false,
            );
        }
    }

    /// Draw triangles at exactly the tint asked for: no shading, no fog, no
    /// tone mapping.
    ///
    /// For overlays -- a HUD, a marker, a highlight. Such a thing is not lit
    /// by the scene's sun and is not part of the image a tone curve grades,
    /// and putting it through either gives the app a colour it did not choose.
    pub fn unlit(&mut self, vertices: &[f32], uvs: &[f32], texture: u64, tint: [f32; 4]) {
        let Some(layer) = self.layer_of(texture) else {
            return;
        };
        for (chunk, uv) in vertices.chunks_exact(9).zip(uvs.chunks_exact(6)) {
            let a = [chunk[0], chunk[1], chunk[2]];
            let b = [chunk[3], chunk[4], chunk[5]];
            let c = [chunk[6], chunk[7], chunk[8]];
            let uv = [[uv[0], uv[1]], [uv[2], uv[3]], [uv[4], uv[5]]];
            self.push_face(a, b, c, None, uv, layer, tint, false, true, None, 0, true);
        }
    }

    /// Draw triangles moved by a transform, without touching the input.
    pub fn place(
        &mut self,
        vertices: &[f32],
        translate: [f32; 3],
        rotate_degrees: [f32; 3],
        scale: f32,
        tint: [f32; 4],
    ) {
        let (sx, cx) = rotate_degrees[0].to_radians().sin_cos();
        let (sy, cy) = rotate_degrees[1].to_radians().sin_cos();
        let (sz, cz) = rotate_degrees[2].to_radians().sin_cos();
        let s = if scale.is_finite() && scale != 0.0 {
            scale
        } else {
            1.0
        };
        let transform = |v: [f32; 3]| -> [f32; 3] {
            let (x, y, z) = (v[0] * s, v[1] * s, v[2] * s);
            // X, then Y, then Z, matching the order the contract states.
            let (y, z) = (y * cx - z * sx, y * sx + z * cx);
            let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
            let (x, y) = (x * cz - y * sz, x * sz + y * cz);
            [x + translate[0], y + translate[1], z + translate[2]]
        };
        for chunk in vertices.chunks_exact(9) {
            let a = transform([chunk[0], chunk[1], chunk[2]]);
            let b = transform([chunk[3], chunk[4], chunk[5]]);
            let c = transform([chunk[6], chunk[7], chunk[8]]);
            self.push_face(
                a,
                b,
                c,
                None,
                [[0.0; 2]; 3],
                0,
                tint,
                false,
                false,
                None,
                0,
                false,
            );
        }
    }

    fn layer_of(&self, texture: u64) -> Option<u32> {
        let index = (texture as usize).checked_sub(1)?;
        if index >= self.layers as usize {
            return None;
        }
        Some(index as u32)
    }

    /// Clip one triangle against the near plane, then project, cull and
    /// queue what is left of it.
    ///
    /// A triangle with any corner behind the eye used to be dropped whole on
    /// this path, so in a first-person game the floor under the camera, the
    /// ceiling over it and every wall within reach vanished -- one big floor
    /// quad drew nothing at all (K-397, measured again on a first-person
    /// house in K-1414). The CPU rasterizer has clipped since K-397; this does
    /// the same thing the same way, Sutherland-Hodgman against one plane in
    /// WORLD space, so both backends (and the browser tab, which builds its
    /// vertices here) draw the same picture. The corners a cut makes carry
    /// their normal, texture coordinate and tangent at the same weights as
    /// their position.
    #[allow(clippy::too_many_arguments)]
    fn push_face(
        &mut self,
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        corner_normals: Option<[[f32; 3]; 3]>,
        uv: [[f32; 2]; 3],
        layer: u32,
        tint: [f32; 4],
        smooth: bool,
        textured: bool,
        tangents: Option<[[f32; 3]; 3]>,
        normal_layer: u32,
        unlit: bool,
    ) {
        let forward = self.basis().2;
        let depth = |p: [f32; 3]| dot(sub(p, self.eye), forward) - NEAR;
        let d = [depth(a), depth(b), depth(c)];
        let inside = [d[0] > 0.0, d[1] > 0.0, d[2] > 0.0];
        let count = inside.iter().filter(|i| **i).count();
        if count == 3 {
            self.queue_face(
                a,
                b,
                c,
                corner_normals,
                uv,
                layer,
                tint,
                smooth,
                textured,
                tangents,
                normal_layer,
                unlit,
            );
            return;
        }
        if count == 0 {
            return;
        }
        // Rotate the corners so the odd one out comes first. A rotation keeps
        // the winding, so the clipped pieces cull and shade as the whole did.
        let odd = if count == 1 {
            inside.iter().position(|i| *i).unwrap_or(0)
        } else {
            inside.iter().position(|i| !*i).unwrap_or(0)
        };
        let order = [odd, (odd + 1) % 3, (odd + 2) % 3];
        let pos = [a, b, c];
        let lerp3 = |x: [f32; 3], y: [f32; 3], t: f32| {
            [
                x[0] + (y[0] - x[0]) * t,
                x[1] + (y[1] - x[1]) * t,
                x[2] + (y[2] - x[2]) * t,
            ]
        };
        // One corner of a piece: an original corner, or a point `t` of the
        // way from one original corner to another.
        let corner = |from: usize, to: usize, t: f32| {
            (
                lerp3(pos[from], pos[to], t),
                corner_normals.map(|n| lerp3(n[from], n[to], t)),
                [
                    uv[from][0] + (uv[to][0] - uv[from][0]) * t,
                    uv[from][1] + (uv[to][1] - uv[from][1]) * t,
                ],
                tangents.map(|n| lerp3(n[from], n[to], t)),
            )
        };
        let [i0, i1, i2] = order;
        let t1 = d[i0] / (d[i0] - d[i1]);
        let t2 = d[i0] / (d[i0] - d[i2]);
        let p0 = corner(i0, i0, 0.0);
        let p1 = corner(i1, i1, 0.0);
        let p2 = corner(i2, i2, 0.0);
        let q1 = corner(i0, i1, t1);
        let q2 = corner(i0, i2, t2);
        let pieces = if count == 1 {
            // Only the odd corner is in front: one smaller triangle.
            [Some([p0, q1, q2]), None]
        } else {
            // Only the odd corner is behind: the rest is a quad, as two.
            [Some([q1, p1, p2]), Some([q1, p2, q2])]
        };
        for piece in pieces.into_iter().flatten() {
            let [x, y, z] = piece;
            let normals = match (x.1, y.1, z.1) {
                (Some(nx), Some(ny), Some(nz)) => Some([nx, ny, nz]),
                _ => None,
            };
            let tans = match (x.3, y.3, z.3) {
                (Some(tx), Some(ty), Some(tz)) => Some([tx, ty, tz]),
                _ => None,
            };
            self.queue_face(
                x.0,
                y.0,
                z.0,
                normals,
                [x.2, y.2, z.2],
                layer,
                tint,
                smooth,
                textured,
                tans,
                normal_layer,
                unlit,
            );
        }
    }

    /// Project, cull and queue one triangle that is wholly in front of the
    /// near plane.
    #[allow(clippy::too_many_arguments)]
    fn queue_face(
        &mut self,
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        corner_normals: Option<[[f32; 3]; 3]>,
        uv: [[f32; 2]; 3],
        layer: u32,
        tint: [f32; 4],
        smooth: bool,
        textured: bool,
        tangents: Option<[[f32; 3]; 3]>,
        normal_layer: u32,
        unlit: bool,
    ) {
        let basis = self.basis();
        let (Some(pa), Some(pb), Some(pc)) = (
            self.project(a, &basis),
            self.project(b, &basis),
            self.project(c, &basis),
        ) else {
            // push_face clipped it to the near plane, so this is only a
            // corner a hair short of it after rounding.
            return;
        };
        let area = (pb.0 - pa.0) * (pc.1 - pa.1) - (pc.0 - pa.0) * (pb.1 - pa.1);
        if area.abs() < 1e-6 {
            return;
        }
        // Negative screen area is a back face, matching the CPU path's sign
        // and the winding the WIT documents.
        if self.cull_back_faces && area < 0.0 {
            return;
        }

        let face = face_normal(a, b, c);
        let normals = corner_normals.unwrap_or([face; 3]);
        let alpha = if tint[3].is_nan() {
            1.0
        } else {
            tint[3].clamp(0.0, 1.0)
        };
        self.queued.push(Queued {
            verts: [
                Vertex::new(
                    a,
                    normals[0],
                    uv[0],
                    tint,
                    smooth,
                    textured,
                    layer,
                    tangents.map(|t| t[0]),
                    normal_layer,
                    unlit,
                ),
                Vertex::new(
                    b,
                    normals[1],
                    uv[1],
                    tint,
                    smooth,
                    textured,
                    layer,
                    tangents.map(|t| t[1]),
                    normal_layer,
                    unlit,
                ),
                Vertex::new(
                    c,
                    normals[2],
                    uv[2],
                    tint,
                    smooth,
                    textured,
                    layer,
                    tangents.map(|t| t[2]),
                    normal_layer,
                    unlit,
                ),
            ],
            alpha,
            sort_z: (pa.2 + pb.2 + pc.2) / 3.0,
        });
    }

    /// The camera basis: right, up, forward.
    ///
    /// `up x forward`, not `forward x up`. The other order points "right" at
    /// -X, which mirrors the whole scene horizontally -- the CPU path's
    /// comment records that as a racing game where pressing right went left.
    fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let forward = normalize(sub(self.look_at, self.eye));
        let world_up = [0.0, 1.0, 0.0];
        let right = normalize(cross(world_up, forward));
        let up = cross(forward, right);
        (right, up, forward)
    }

    /// Project to screen space plus camera depth, or `None` behind the eye.
    fn project(
        &self,
        point: [f32; 3],
        basis: &([f32; 3], [f32; 3], [f32; 3]),
    ) -> Option<(f32, f32, f32)> {
        let (right, up, forward) = *basis;
        let rel = sub(point, self.eye);
        let camera_z = dot(rel, forward);
        if camera_z <= 0.01 {
            return None;
        }
        let half_fov = (self.fov_degrees.to_radians() / 2.0).tan();
        let aspect = self.width as f32 / self.height as f32;
        let ndc_x = dot(rel, right) / (camera_z * half_fov * aspect);
        // Screen Y grows downward; world Y grows up.
        let ndc_y = -dot(rel, up) / (camera_z * half_fov);
        Some((
            (ndc_x + 1.0) * 0.5 * self.width as f32,
            (ndc_y + 1.0) * 0.5 * self.height as f32,
            camera_z,
        ))
    }

    /// Take everything queued since the last frame as one vertex list,
    /// opaque triangles first and blended ones after them back to front, and
    /// return where the blended ones start (in vertices).
    ///
    /// Opaque first, then blended back to front -- the same two-pass order
    /// the CPU path uses, and for the same reason: a blended triangle does
    /// not write depth, so nothing but draw order decides which of two
    /// blends lands on top.
    pub fn finish(&mut self, verts: &mut Vec<Vertex>) -> usize {
        verts.clear();
        let mut queued = core::mem::take(&mut self.queued);
        queued.sort_by(|a, b| {
            let (ab, bb) = (a.alpha < 1.0, b.alpha < 1.0);
            match (ab, bb) {
                (false, true) => core::cmp::Ordering::Less,
                (true, false) => core::cmp::Ordering::Greater,
                (true, true) => b.sort_z.total_cmp(&a.sort_z),
                (false, false) => core::cmp::Ordering::Equal,
            }
        });
        let blend_from = queued.partition_point(|q| q.alpha >= 1.0);
        verts.reserve(queued.len() * 3);
        for q in &queued {
            verts.extend_from_slice(&q.verts);
        }
        // Reuse the allocation next frame rather than growing it again.
        queued.clear();
        self.queued = queued;
        blend_from * 3
    }

    /// The shader's uniform block for this frame.
    pub fn uniform(&self) -> CameraUniform {
        let (right, up, forward) = self.basis();
        CameraUniform {
            right: [right[0], right[1], right[2], 0.0],
            up: [up[0], up[1], up[2], 0.0],
            forward: [forward[0], forward[1], forward[2], 0.0],
            eye: [self.eye[0], self.eye[1], self.eye[2], 0.0],
            lens: [
                (self.fov_degrees.to_radians() / 2.0).tan(),
                self.width as f32 / self.height as f32,
                1.0 / FAR,
                0.0,
            ],
            light: [self.light[0], self.light[1], self.light[2], 0.0],
            surface: [
                self.lighting.ambient_flat,
                self.lighting.ambient_smooth,
                self.lighting.specular,
                self.lighting.shininess,
            ],
            fog: [
                self.lighting.fog_color[0],
                self.lighting.fog_color[1],
                self.lighting.fog_color[2],
                self.lighting.fog_density,
            ],
            fill_dir: match self.lighting.fill {
                Some((dir, _)) => [dir[0], dir[1], dir[2], 1.0],
                None => [0.0, 0.0, 0.0, 0.0],
            },
            fill_color: match self.lighting.fill {
                Some((_, colour)) => [colour[0], colour[1], colour[2], 1.0],
                None => [0.0, 0.0, 0.0, 0.0],
            },
            light_view_proj: light_matrix(self.light, self.eye, self.lighting.shadow_radius),
            shadow: [
                if self.lighting.shadow_radius > 0.0 {
                    1.0
                } else {
                    0.0
                },
                self.lighting.shadow_softness,
                // One texel in light clip units, which the shader steps by to
                // blur the edge.
                2.0 / SHADOW_EDGE as f32,
                self.lighting.exposure,
            ],
        }
    }
}

// ------------------------------------------------------------------- helpers

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = length(v);
    if l <= f32::EPSILON {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

/// World-to-light-clip for a directional light, orthographic.
///
/// ORTHOGRAPHIC, not perspective: a directional light has no position, its
/// rays are parallel, and a perspective divide would bend them into a point
/// source. The box is centred on `focus` -- the camera, so the detail follows
/// whoever is looking -- and sized by `radius`.
///
/// Returned column-major, which is what WGSL's `mat4x4` reads.
fn light_matrix(direction: [f32; 3], focus: [f32; 3], radius: f32) -> [[f32; 4]; 4] {
    let forward = normalize(direction);
    // Any axis not parallel to the light will do for the cross product; the
    // usual +Y fails for a light pointing straight down, which is exactly
    // where a sun ends up at noon.
    let reference = if forward[1].abs() > 0.95 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let right = normalize(cross(reference, forward));
    let up = cross(forward, right);

    // Stand the light back far enough that everything inside the radius is in
    // front of it, and reach twice that far, so a tall object outside the
    // radius still casts into it.
    let back = radius * 2.0;
    let eye = [
        focus[0] - forward[0] * back,
        focus[1] - forward[1] * back,
        focus[2] - forward[2] * back,
    ];
    let depth = back * 2.0;
    let inv_r = 1.0 / radius.max(0.001);
    let inv_d = 1.0 / depth.max(0.001);

    // Rows of the view matrix scaled by the orthographic extents, transposed
    // into columns.
    let tx = -dot(right, eye) * inv_r;
    let ty = -dot(up, eye) * inv_r;
    let tz = -dot(forward, eye) * inv_d;
    [
        [right[0] * inv_r, up[0] * inv_r, forward[0] * inv_d, 0.0],
        [right[1] * inv_r, up[1] * inv_r, forward[1] * inv_d, 0.0],
        [right[2] * inv_r, up[2] * inv_r, forward[2] * inv_d, 0.0],
        [tx, ty, tz, 1.0],
    ]
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    normalize(cross(sub(b, a), sub(c, a)))
}

/// Nearest-neighbour scale into a square cell.
///
/// Nearest rather than bilinear on purpose: the CPU sampler is nearest, and a
/// smoother upload here would make the two backends disagree on every texture
/// small enough to be magnified -- which is most of them, since a 2x2 test
/// texture and a 64x64 tile both end up in a 1024 cell.
pub fn scale_to(rgba: &[u8], width: u32, height: u32, edge: u32) -> Vec<u8> {
    let mut out = vec![0u8; (edge * edge * 4) as usize];
    for y in 0..edge {
        let sy =
            (u64::from(y) * u64::from(height) / u64::from(edge)).min(u64::from(height) - 1) as u32;
        for x in 0..edge {
            let sx = (u64::from(x) * u64::from(width) / u64::from(edge)).min(u64::from(width) - 1)
                as u32;
            let src = ((sy * width + sx) * 4) as usize;
            let dst = ((y * edge + x) * 4) as usize;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_a_texture_into_its_cell_keeps_the_corners() {
        // Nearest-neighbour, matching the CPU sampler. A 2x2 red/green/blue/
        // white texture must still have those four colours in those four
        // quadrants after being stretched into the array's cell.
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, //
            0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let scaled = scale_to(&rgba, 2, 2, 8);
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 8 + x) * 4) as usize;
            [scaled[i], scaled[i + 1], scaled[i + 2], scaled[i + 3]]
        };
        assert_eq!(px(1, 1), [255, 0, 0, 255], "top-left stays red");
        assert_eq!(px(6, 1), [0, 255, 0, 255], "top-right stays green");
        assert_eq!(px(1, 6), [0, 0, 255, 255], "bottom-left stays blue");
        assert_eq!(px(6, 6), [255, 255, 255, 255], "bottom-right stays white");
    }

    /// A floor that runs under the camera is cut at the near plane, not
    /// dropped (K-397, K-1414). Standing in a first-person house, the floor
    /// quad has corners behind the eye; dropped, the floor drew nothing.
    #[test]
    fn a_floor_under_the_camera_is_clipped_and_drawn() {
        let mut frame = Frame::new(320, 240).expect("frame");
        frame.set_camera([0.0, 1.6, 0.0], [0.0, 1.6, -1.0], 70.0);
        let floor = [
            -10.0, 0.0, -10.0, 10.0, 0.0, -10.0, 10.0, 0.0, 10.0, //
            -10.0, 0.0, -10.0, 10.0, 0.0, 10.0, -10.0, 0.0, 10.0,
        ];
        let uvs = [0.0, 0.0, 5.0, 0.0, 5.0, 5.0, 0.0, 0.0, 5.0, 5.0, 0.0, 5.0];
        let (texture, _) = frame.upload_texture(1, 1, &[255; 4]).expect("texture");
        frame.textured(&floor, &uvs, texture, [1.0; 4]);
        assert!(
            frame.queued() >= 2,
            "the floor straddling the eye must still draw: {} triangles queued",
            frame.queued()
        );
        let mut verts = Vec::new();
        frame.finish(&mut verts);
        let (forward, eye) = ([0.0_f32, 0.0, -1.0], [0.0_f32, 1.6, 0.0]);
        for v in &verts {
            let depth = dot(sub(v.position, eye), forward);
            assert!(
                depth >= NEAR - 1e-4,
                "a corner behind the near plane was queued: {depth}"
            );
            // Every corner stays on the floor, and its texture coordinate
            // moved with it: u runs 0..5 over x -10..10.
            assert!(v.position[1].abs() < 1e-5);
            let want_u = (v.position[0] + 10.0) / 4.0;
            assert!(
                (v.uv[0] - want_u).abs() < 1e-3,
                "u {} at x {}",
                v.uv[0],
                v.position[0]
            );
        }

        // Wholly behind the eye: nothing.
        frame.clear([0.0; 4]);
        let behind = [-1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 2.0];
        frame.triangles(&behind, [1.0; 4]);
        assert_eq!(frame.queued(), 0);
    }
}
