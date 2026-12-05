//! The GPU backend for `gfx.scene3d`.
//!
//! Plan/GPU-Scene3d-2026-09-17.md. A wgpu render pass with a depth buffer,
//! rendered to a texture and read back as the same [`ImagePixels`] the CPU
//! rasterizer produces.
//!
//! Reading back rather than presenting the texture directly is a deliberate
//! first step, not the end state. It keeps the seam exactly where it already
//! is -- `render_image()` returns an image and everything downstream takes one
//! -- so nothing above it has to change: not the host, not the three adapters,
//! not `krate run --shoot`. It also costs a stall on every frame, which is why
//! G1 measured rather than assumed. It wins anyway: 250,000 triangles at
//! 1280x720 in 13.9 ms, readback included.
//!
//! The CPU rasterizer stays. It is the fallback where no adapter exists, the
//! reference an image diff compares against, and what CI proves, since CI has
//! no GPU.
//!
//! **The method names and behaviour mirror `krate_runtime::scene3d::Scene`
//! deliberately**, so the host can hold either one behind the same calls.
//! Where this file makes a different choice -- the tint riding the vertex,
//! textures living in an array rather than being bound one at a time -- the
//! comment says why.
//!
//! What is not the GPU -- the vertices, the lighting, the uniform block and the
//! shaders -- lives in `krate-scene3d-frame`, which the browser Player
//! compiles too, so a scene in a tab is drawn by these same rules.

use krate_adapter_common::ui::{ImagePixels, UiAdapterError};
use krate_scene3d_frame::{
    CameraUniform, Frame, Vertex, LAYER_EDGE, SCENE_WGSL, SHADOW_EDGE, SHADOW_WGSL,
};
use vello::wgpu;

pub use krate_scene3d_frame::{Lighting, MAX_EDGE, MAX_TEXTURE_EDGE};

/// The seam a host uses to pick up a rendered frame without a CPU round trip.
///
/// Re-exported rather than made the runtime depend on `krate-presenter-gpu`
/// itself: the scene crate is where a GPU frame comes from, so it is the
/// honest place to hand one over.
pub use krate_presenter_gpu::shared::scene_frames;

/// The vertex layout the shader reads, for both passes.
fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
        3 => Float32x4,
        4 => Uint32,
        5 => Float32x3,
        6 => Uint32,
    ];
    wgpu::VertexBufferLayout {
        array_stride: core::mem::size_of::<Vertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

struct LayerInfo {
    pixels: Vec<u8>,
}

/// One GPU-side 3D scene. Mirrors `krate_runtime::scene3d::Scene`.
pub struct GpuScene {
    device: wgpu::Device,
    queue: wgpu::Queue,
    opaque_pipeline: wgpu::RenderPipeline,
    blend_pipeline: wgpu::RenderPipeline,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,

    /// The shadow pass: the scene drawn from the light, depth only.
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_map: wgpu::Texture,
    /// A COMPARISON sampler, so the hardware does the depth test and averages
    /// several taps for free -- which is what makes a soft edge cheap.
    shadow_sampler: wgpu::Sampler,

    width: u32,
    height: u32,
    colour: wgpu::Texture,
    depth: wgpu::Texture,
    readback: wgpu::Buffer,
    padded_row_bytes: u32,

    /// Uploaded textures, as layers of one array. The CPU path holds a list
    /// and binds by index per triangle; a GPU draw cannot rebind per triangle
    /// without becoming one draw per triangle, so the layer index rides the
    /// vertex and every texture lives in one array.
    ///
    /// The cost is that every layer must be the same size, so each upload is
    /// scaled into a fixed cell. Stretching rather than padding keeps `uv`
    /// meaning the same fraction of the image it means on the CPU path.
    layers: Vec<LayerInfo>,
    atlas: Option<wgpu::Texture>,
    atlas_dirty: bool,

    /// Camera, light, lighting and the triangles queued this frame.
    frame: Frame,
}

impl GpuScene {
    /// Ask the platform for an adapter and build everything on it.
    ///
    /// Returns `None` rather than an error when there is no usable GPU: a
    /// machine without one is not a broken machine, it is a machine that runs
    /// the CPU path. CI is such a machine.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let frame = Frame::new(width, height)?;
        pollster::block_on(Self::create(frame))
    }

    async fn create(frame: Frame) -> Option<Self> {
        let (width, height) = frame.size();
        // The device comes from `krate_presenter_gpu::shared_gpu`, not from a
        // fresh adapter request.
        //
        // A texture belongs to the device that created it. When the scene made
        // its own device and the window presenter made a second, the only
        // route from one to the other was to copy the finished frame down to
        // the CPU and back up again -- 4,346us at p50 on a 1600x900 scene,
        // 26% of a frame budget (K-405). Sharing the device is what lets
        // `colour_texture()` be handed straight to the presenter.
        //
        // The software-adapter refusal moved in there with it: a CPU adapter
        // rasterizes behind a driver mask and is SLOWER than this crate's own
        // rasterizer, so accepting one would make the GPU backend a downgrade.
        // Both callers checked it separately before; one check cannot
        // disagree with itself.
        let shared = krate_presenter_gpu::shared_gpu()?;
        let device = shared.device.clone();
        let queue = shared.queue.clone();

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene3d"),
            source: wgpu::ShaderSource::Wgsl(SCENE_WGSL.into()),
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene3d layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            ..Default::default()
        });

        let make_pipeline = |blended: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if blended {
                    "scene3d blended"
                } else {
                    "scene3d opaque"
                }),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[vertex_layout()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    // Culling happens on the CPU side by the sign of the
                    // screen-space area, exactly as the software path decides
                    // it. Letting the hardware cull by winding instead would
                    // be a second rule that has to agree with the first, and
                    // the CPU path's comment records that this sign has
                    // already been got wrong once.
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    // A blended triangle must NOT write depth: the surface
                    // behind it stays visible through it, so it has to stay
                    // available for anything drawn later. Same rule as the
                    // CPU path, and the reason there are two pipelines.
                    depth_write_enabled: Some(!blended),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let opaque_pipeline = make_pipeline(false);
        let blend_pipeline = make_pipeline(true);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene3d sampler"),
            // Repeat, matching the CPU sampler's `rem_euclid` wrap, so a floor
            // that tiles a small image tiles the same way on both backends.
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // The shadow pass: its own shader, layout and pipeline. Depth only,
        // so there is no fragment stage and it costs a fraction of the main
        // pass -- no texturing, no lighting, no blending.
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene3d shadow"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_WGSL.into()),
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene3d shadow bindings"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("scene3d shadow layout"),
                bind_group_layouts: &[Some(&shadow_layout)],
                ..Default::default()
            });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene3d shadow pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                // The same vertex layout as the main pass, so one buffer
                // serves both. The shadow shader reads only position and
                // ignores the rest.
                buffers: &[vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let shadow_map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene3d shadow map"),
            size: wgpu::Extent3d {
                width: SHADOW_EDGE,
                height: SHADOW_EDGE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene3d shadow sampler"),
            // Clamp: a point outside the map is outside the radius the app
            // asked for, and repeating would wrap a shadow round the world.
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let (colour, depth) = Self::targets(&device, width, height);
        let padded_row_bytes = padded_row(width);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d readback"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Some(Self {
            device,
            queue,
            opaque_pipeline,
            blend_pipeline,
            bind_layout,
            sampler,
            shadow_pipeline,
            shadow_layout,
            shadow_map,
            shadow_sampler,
            width,
            height,
            colour,
            depth,
            readback,
            padded_row_bytes,
            layers: Vec::new(),
            atlas: None,
            atlas_dirty: true,
            frame,
        })
    }

    fn targets(device: &wgpu::Device, width: u32, height: u32) -> (wgpu::Texture, wgpu::Texture) {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        // `Rgba8Unorm`, NOT `Rgba8UnormSrgb`, here and for the texture array.
        //
        // The sRGB format makes the hardware encode linear values on write and
        // decode them on read, and the CPU rasterizer does no such conversion
        // -- it writes the bytes its arithmetic produced. With an sRGB target
        // the two backends disagreed by exactly one gamma curve: the parity
        // test measured cpu 204 against gpu 231 and cpu 16 against gpu 71,
        // which is `1.055*c^(1/2.4)-0.055` to the integer on every channel.
        //
        // Matching the CPU path matters more than being colour-correct here,
        // because the image reaches the same widget either way. If this
        // pipeline ever gains real colour management, both backends should
        // gain it together.
        let colour = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene3d colour"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene3d depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        (colour, depth)
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    // ---------------------------------------------------- the CPU path's API
    //
    // Each one is `Frame`'s, which the browser Player shares.

    /// Clear colour and depth. Call this at the start of every frame.
    pub fn clear(&mut self, sky: [f32; 4]) {
        self.frame.clear(sky);
    }

    pub fn set_camera(&mut self, eye: [f32; 3], look_at: [f32; 3], fov_degrees: f32) {
        self.frame.set_camera(eye, look_at, fov_degrees);
    }

    pub fn set_cull_back_faces(&mut self, enabled: bool) {
        self.frame.set_cull_back_faces(enabled);
    }

    /// Set how the scene is lit beyond the one directional light.
    pub fn set_lighting(&mut self, lighting: Lighting) {
        self.frame.set_lighting(lighting);
    }

    pub fn lighting(&self) -> Lighting {
        self.frame.lighting()
    }

    pub fn set_light(&mut self, direction: [f32; 3]) {
        self.frame.set_light(direction);
    }

    /// Upload an image and get a handle, one-based so zero stays invalid.
    pub fn upload_texture(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<u64, UiAdapterError> {
        let (handle, pixels) = self
            .frame
            .upload_texture(width, height, rgba)
            .map_err(UiAdapterError::Unsupported)?;
        self.layers.push(LayerInfo { pixels });
        self.atlas_dirty = true;
        Ok(handle)
    }

    /// Draw a flat list of `x,y,z` triples as triangles, one tint for all.
    pub fn triangles(&mut self, vertices: &[f32], tint: [f32; 4]) {
        self.frame.triangles(vertices, tint);
    }

    /// Draw triangles wearing a texture.
    pub fn textured(&mut self, vertices: &[f32], uvs: &[f32], texture: u64, tint: [f32; 4]) {
        self.frame.textured(vertices, uvs, texture, tint);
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
        self.frame.smooth(vertices, normals, uvs, texture, tint);
    }

    /// Draw triangles with a normal map, so a flat surface has bumps.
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
        self.frame.normal_mapped(
            vertices,
            normals,
            tangents,
            uvs,
            texture,
            normal_texture,
            tint,
        );
    }

    /// Draw triangles at exactly the tint asked for: no shading, no fog, no
    /// tone mapping.
    pub fn unlit(&mut self, vertices: &[f32], uvs: &[f32], texture: u64, tint: [f32; 4]) {
        self.frame.unlit(vertices, uvs, texture, tint);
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
        self.frame
            .place(vertices, translate, rotate_degrees, scale, tint);
    }

    /// Draw everything queued and read the frame back to the CPU.
    ///
    /// The readback costs about a quarter of a frame budget at 1600x900
    /// (K-405), so a caller that can present the texture directly should call
    /// [`Self::render_to_texture`] and [`Self::colour_texture`] instead. This
    /// stays for headless shots, for the parity tests, and for every host that
    /// has no path from a texture to its window yet.
    pub fn render_image(&mut self) -> Result<ImagePixels, UiAdapterError> {
        self.render_to_texture()?;
        self.read_back()
    }

    /// The texture the last render landed in.
    ///
    /// Made by the shared device, so a `PixelPresenter` on that device can
    /// blit it to a window without the frame touching the CPU at all.
    pub fn colour_texture(&self) -> &wgpu::Texture {
        &self.colour
    }

    /// The device and queue this scene renders on.
    ///
    /// A caller needs them to know whether its own presenter is on the same
    /// device, which is the condition for using `colour_texture`.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Draw everything queued, leaving the result in the colour texture.
    pub fn render_to_texture(&mut self) -> Result<(), UiAdapterError> {
        let mut verts: Vec<Vertex> = Vec::new();
        let blend_from = self.frame.finish(&mut verts);
        self.ensure_atlas();
        self.draw(&verts, blend_from)
    }

    /// Build or rebuild the array texture from the uploaded layers.
    fn ensure_atlas(&mut self) {
        if !self.atlas_dirty {
            return;
        }
        // At least one layer, always: a shader that samples an array with no
        // layers is invalid, and a scene that only ever calls `triangles` has
        // uploaded nothing. A white layer makes the untextured path a textured
        // one wearing white, which is exactly what the CPU path's flat-colour
        // arithmetic amounts to.
        let count = self.layers.len().max(1) as u32;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene3d atlas"),
            size: wgpu::Extent3d {
                width: LAYER_EDGE,
                height: LAYER_EDGE,
                depth_or_array_layers: count,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let white = vec![255u8; (LAYER_EDGE * LAYER_EDGE * 4) as usize];
        for layer in 0..count {
            let pixels = self
                .layers
                .get(layer as usize)
                .map(|l| l.pixels.as_slice())
                .unwrap_or(&white);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(LAYER_EDGE * 4),
                    rows_per_image: Some(LAYER_EDGE),
                },
                wgpu::Extent3d {
                    width: LAYER_EDGE,
                    height: LAYER_EDGE,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.atlas = Some(texture);
        self.atlas_dirty = false;
    }

    fn draw(&self, verts: &[Vertex], blend_from: usize) -> Result<(), UiAdapterError> {
        let uniform = self.frame.uniform();
        let clear = self.frame.clear_colour();
        let uniform_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d camera"),
            size: core::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&uniform_buffer, 0, bytemuck::bytes_of(&uniform));

        let atlas = self.atlas.as_ref().ok_or_else(|| {
            UiAdapterError::Unsupported("the texture array was not built".to_string())
        })?;
        // The layer count is stated explicitly. Left to the default the view
        // can cover a single layer, and every triangle then samples the same
        // texture whatever layer index it asks for -- which reads as "the
        // layer never reached the shader" and is not that at all.
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_array_layer: 0,
            array_layer_count: Some(self.layers.len().max(1) as u32),
            ..Default::default()
        });
        let shadow_view = self.shadow_map.create_view(&Default::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene3d bind group"),
            layout: &self.bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
            ],
        });

        let vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d vertices"),
            size: (core::mem::size_of::<Vertex>() * verts.len().max(1)) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !verts.is_empty() {
            self.queue
                .write_buffer(&vertex_buffer, 0, bytemuck::cast_slice(verts));
        }

        let colour_view = self.colour.create_view(&Default::default());
        let depth_view = self.depth.create_view(&Default::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scene3d frame"),
            });

        // The shadow pass, first: the scene from the light, depth only.
        //
        // The map is cleared and redrawn even when shadows are off, because a
        // stale map bound into the main pass would shadow the scene with
        // whatever was there last -- and a cleared one reads as "nothing in
        // the way", which is what off should look like.
        {
            let shadow_uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene3d shadow camera"),
                size: core::mem::size_of::<[[f32; 4]; 4]>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(
                &shadow_uniform,
                0,
                bytemuck::bytes_of(&uniform.light_view_proj),
            );
            let shadow_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene3d shadow bind group"),
                layout: &self.shadow_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: shadow_uniform.as_entire_binding(),
                }],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d shadow pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // Only the OPAQUE triangles cast. A pane of glass casting a solid
            // black shadow is worse than it casting none, and sorting out what
            // a transparent caster should do needs more than a depth buffer.
            if self.frame.lighting().shadow_radius > 0.0 && blend_from > 0 {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, &shadow_bind, &[]);
                pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                pass.draw(0..blend_from as u32, 0..1);
            }
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene3d pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &colour_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(clear[0]),
                            g: f64::from(clear[1]),
                            b: f64::from(clear[2]),
                            a: f64::from(clear[3]),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !verts.is_empty() {
                pass.set_bind_group(0, &bind_group, &[]);
                pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                // Two draws, not two buffers: the vertices are already sorted
                // opaque-then-blended, so the split is an index.
                if blend_from > 0 {
                    pass.set_pipeline(&self.opaque_pipeline);
                    pass.draw(0..blend_from as u32, 0..1);
                }
                if blend_from < verts.len() {
                    pass.set_pipeline(&self.blend_pipeline);
                    pass.draw(blend_from as u32..verts.len() as u32, 0..1);
                }
            }
        }

        // The copy into the mappable buffer stays in the render pass's encoder
        // rather than moving into `read_back`, because a second encoder would
        // need its own submit and a caller that never reads back would still
        // pay for one. A caller that presents the texture directly submits
        // this copy and ignores the buffer, which costs a texture-to-buffer
        // blit and no stall -- the stall is the map, and that is in
        // `read_back`.
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.colour,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row_bytes),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Map the readback buffer and unpad it into a tight RGBA image.
    ///
    /// wgpu requires each row of a texture-to-buffer copy to start on a
    /// 256-byte boundary, so the buffer is wider than the image and the rows
    /// have to be copied out one at a time. Returning the padded buffer would
    /// hand every consumer a stride they do not expect.
    /// Read the last rendered frame back to the CPU.
    pub fn read_back_image(&self) -> Result<ImagePixels, UiAdapterError> {
        self.read_back()
    }

    fn read_back(&self) -> Result<ImagePixels, UiAdapterError> {
        let slice = self.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        // Block until the GPU is done. This is the stall the plan warns about
        // and the reason G1 measured: on a small surface it can cost more than
        // the CPU rasterizer saves.
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        match rx.recv() {
            Ok(Ok(())) => {}
            _ => {
                return Err(UiAdapterError::Unsupported(
                    "the GPU frame could not be read back".to_string(),
                ))
            }
        }

        let row_bytes = (self.width * 4) as usize;
        let mut rgba = Vec::with_capacity(row_bytes * self.height as usize);
        {
            let mapped = slice.get_mapped_range();
            for row in 0..self.height as usize {
                let start = row * self.padded_row_bytes as usize;
                rgba.extend_from_slice(&mapped[start..start + row_bytes]);
            }
        }
        self.readback.unmap();
        ImagePixels::new(self.width, self.height, rgba)
    }
}

// ------------------------------------------------------------------- helpers

/// Round a row up to wgpu's 256-byte copy alignment.
fn padded_row(width: u32) -> u32 {
    const ALIGN: u32 = 256;
    let unpadded = width * 4;
    unpadded.div_ceil(ALIGN) * ALIGN
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every test here skips when the machine has no GPU. CI is such a
    /// machine, and a test that fails there would say "the GPU backend is
    /// broken" when it means "there is no GPU" -- so the CPU path stays the
    /// one CI proves.
    fn gpu(width: u32, height: u32) -> Option<GpuScene> {
        GpuScene::new(width, height)
    }

    fn at(image: &ImagePixels, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.width + x) * 4) as usize;
        [
            image.rgba[i],
            image.rgba[i + 1],
            image.rgba[i + 2],
            image.rgba[i + 3],
        ]
    }

    /// A quad facing the camera at a given depth, as two triangles.
    fn facing_quad(half: f32, z: f32) -> Vec<f32> {
        vec![
            -half, -half, z, half, -half, z, half, half, z, //
            -half, -half, z, half, half, z, -half, half, z,
        ]
    }

    #[test]
    fn a_triangle_reaches_the_screen_through_the_gpu() {
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_camera([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        scene.triangles(
            &[-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.5, 0.0],
            [1.0, 0.2, 0.2, 1.0],
        );
        let image = scene.render_image().expect("a frame");

        assert_eq!((image.width, image.height), (64, 64));
        let middle = at(&image, 32, 34);
        assert!(
            middle[0] > 60,
            "the triangle should be drawn in red: {middle:?}"
        );
        assert_eq!(
            at(&image, 1, 1),
            [0, 0, 0, 255],
            "a corner keeps the clear colour"
        );
    }

    #[test]
    fn the_nearer_surface_wins_the_depth_test() {
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        // The far one is queued FIRST, so only the depth test can decide this.
        scene.triangles(&facing_quad(2.0, -2.0), [1.0, 0.0, 0.0, 1.0]);
        scene.triangles(&facing_quad(2.0, 2.0), [0.0, 1.0, 0.0, 1.0]);
        let middle = at(&scene.render_image().expect("a frame"), 32, 32);
        assert!(
            middle[1] > middle[0],
            "the nearer green quad must win: {middle:?}"
        );
    }

    #[test]
    fn transparent_surfaces_blend_over_what_is_behind_them() {
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        // An opaque red wall behind, then a half-covering blue pane in front.
        scene.triangles(&facing_quad(3.0, -1.0), [1.0, 0.0, 0.0, 1.0]);
        scene.triangles(&facing_quad(2.0, 2.0), [0.0, 0.0, 1.0, 0.5]);
        let middle = at(&scene.render_image().expect("a frame"), 32, 32);
        assert!(
            middle[0] > 20 && middle[2] > 20,
            "a half-transparent pane over a wall must show BOTH: {middle:?}"
        );
    }

    #[test]
    fn back_faces_are_culled_when_the_scene_asks() {
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        // Wound clockwise as seen from the camera, which is the back face the
        // WIT says to drop.
        let away: Vec<f32> = vec![-1.0, -1.0, 0.0, 0.0, 1.5, 0.0, 1.0, -1.0, 0.0];
        scene.set_camera([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);

        scene.clear([0.0, 0.0, 0.0, 1.0]);
        scene.triangles(&away, [1.0, 0.2, 0.2, 1.0]);
        let drawn = at(&scene.render_image().expect("a frame"), 32, 34);

        scene.set_cull_back_faces(true);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        scene.triangles(&away, [1.0, 0.2, 0.2, 1.0]);
        let culled = at(&scene.render_image().expect("a frame"), 32, 34);

        assert!(drawn[0] > 60, "with culling off it draws: {drawn:?}");
        assert_eq!(
            culled,
            [0, 0, 0, 255],
            "with culling on the back face is skipped: {culled:?}"
        );
    }

    #[test]
    fn several_textures_can_be_worn_in_one_frame() {
        // The CPU path binds a texture per triangle; a GPU draw cannot, so
        // every texture lives in one array and the layer rides the vertex.
        // This is the test that the layer index actually reaches the shader.
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let red = scene
            .upload_texture(1, 1, &[255, 0, 0, 255])
            .expect("texture");
        let blue = scene
            .upload_texture(1, 1, &[0, 0, 255, 255])
            .expect("texture");
        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.clear([0.0, 0.0, 0.0, 1.0]);

        // The two halves do not touch in x AND sit at slightly different
        // depths. Sharing a z made them tie on `depth_compare: Less`, where
        // the first one drawn keeps the pixel -- so the second half vanished
        // and the test read as "the layer index never reached the shader".
        let uv: Vec<f32> = vec![0.5; 12];
        let left: Vec<f32> = vec![
            -2.0, -2.0, 0.1, -0.1, -2.0, 0.1, -0.1, 2.0, 0.1, //
            -2.0, -2.0, 0.1, -0.1, 2.0, 0.1, -2.0, 2.0, 0.1,
        ];
        let right: Vec<f32> = vec![
            0.1, -2.0, 0.0, 2.0, -2.0, 0.0, 2.0, 2.0, 0.0, //
            0.1, -2.0, 0.0, 2.0, 2.0, 0.0, 0.1, 2.0, 0.0,
        ];
        scene.textured(&left, &uv, red, [1.0, 1.0, 1.0, 1.0]);
        scene.textured(&right, &uv, blue, [1.0, 1.0, 1.0, 1.0]);

        let image = scene.render_image().expect("a frame");
        // Read by SCREEN x, and mind that it is mirrored from world x here.
        // With the camera on +Z looking at the origin, `right` is world_up x
        // forward = -X, so a quad at negative world x appears on the right of
        // the screen. The CPU path has exactly the same basis; naming these
        // halves by world x and then reading them by screen x is how this test
        // failed twice while the renderer was correct.
        let screen_left = at(&image, 22, 32);
        let screen_right = at(&image, 42, 32);
        assert!(
            screen_left[2] > screen_left[0],
            "the +x quad wears blue and lands on the screen's LEFT: \
             {screen_left:?}"
        );
        assert!(
            screen_right[0] > screen_right[2],
            "the -x quad wears red and lands on the screen's RIGHT: \
             {screen_right:?}"
        );
    }

    #[test]
    fn corner_normals_light_one_side_only() {
        // The same rule `Scene::smooth` follows: an author who supplies
        // normals has said which way is out, so the dark side can be dark.
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let white = scene
            .upload_texture(1, 1, &[255, 255, 255, 255])
            .expect("texture");
        let quad = facing_quad(2.0, 0.0);
        let uv: Vec<f32> = vec![0.5; 12];

        let mut shade_with = |normal: [f32; 3]| -> u8 {
            scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
            // Light travelling away from the camera.
            scene.set_light([0.0, 0.0, -1.0]);
            scene.clear([0.0, 0.0, 0.0, 1.0]);
            let normals: Vec<f32> = core::iter::repeat_n(normal, 6).flatten().collect();
            scene.smooth(&quad, &normals, &uv, white, [1.0, 1.0, 1.0, 1.0]);
            at(&scene.render_image().expect("a frame"), 32, 32)[1]
        };

        let lit = shade_with([0.0, 0.0, 1.0]);
        let dark = shade_with([0.0, 0.0, -1.0]);
        assert!(
            lit > dark + 30,
            "a surface facing the light must be brighter than one facing away: \
             lit {lit}, away {dark}"
        );
    }

    #[test]
    fn a_placed_mesh_lands_where_it_was_put() {
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_camera([0.0, 0.0, 8.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        // A small quad at the origin, moved well to the right.
        scene.place(
            &facing_quad(0.6, 0.0),
            [2.4, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            1.0,
            [1.0, 0.2, 0.2, 1.0],
        );
        let image = scene.render_image().expect("a frame");
        // Moved to +x in the world, which lands on the screen's LEFT: `right`
        // is world_up x forward, and from +Z looking at the origin that points
        // at -X. Same basis as the CPU path.
        let moved = at(&image, 18, 32);
        let centre = at(&image, 32, 32);
        assert!(moved[0] > 60, "the mesh moved where it was put: {moved:?}");
        assert_eq!(centre, [0, 0, 0, 255], "and left the centre empty");
    }

    /// Render one quad and read the middle pixel, with whatever lighting.
    fn lit_pixel(lighting: Lighting, normal: [f32; 3]) -> Option<[u8; 4]> {
        let mut scene = gpu(64, 64)?;
        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.set_lighting(lighting);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        let white = scene
            .upload_texture(1, 1, &[255, 255, 255, 255])
            .expect("texture");
        let quad = facing_quad(2.0, 0.0);
        let normals: Vec<f32> = core::iter::repeat_n(normal, 6).flatten().collect();
        let uvs: Vec<f32> = vec![0.5; 12];
        scene.smooth(&quad, &normals, &uvs, white, [0.5, 0.5, 0.5, 1.0]);
        Some(at(&scene.render_image().expect("a frame"), 32, 32))
    }

    #[test]
    fn specular_puts_a_highlight_where_the_eye_sees_the_light() {
        // Without this every surface in a scene is chalk however well it is
        // lit. The quad faces the camera and the light travels away from it,
        // so the reflection comes straight back and the highlight is at its
        // brightest -- which is the easiest case to tell apart from none.
        let Some(matte) = lit_pixel(Lighting::default(), [0.0, 0.0, 1.0]) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let shiny = lit_pixel(
            Lighting {
                specular: 0.8,
                shininess: 24.0,
                ..Lighting::default()
            },
            [0.0, 0.0, 1.0],
        )
        .expect("a frame");
        assert!(
            shiny[0] > matte[0] + 30,
            "a specular surface must be brighter where the highlight falls: \
             matte {matte:?}, shiny {shiny:?}"
        );
    }

    #[test]
    fn a_fill_light_lifts_the_side_the_key_light_misses() {
        // A key light alone leaves the shadow side at the ambient floor, and
        // a scene lit that way reads as a lamp in a void. The normal here
        // faces AWAY from the key light, so anything above the floor came
        // from the fill.
        let away = [0.0, 0.0, -1.0];
        let Some(unfilled) = lit_pixel(Lighting::default(), away) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let filled = lit_pixel(
            Lighting {
                // Travelling toward +Z, so it strikes the face the key misses.
                fill: Some(([0.0, 0.0, 1.0], [0.6, 0.6, 0.7])),
                ..Lighting::default()
            },
            away,
        )
        .expect("a frame");
        assert!(
            filled[2] > unfilled[2] + 10,
            "a fill light must lift the side the key misses: unfilled \
             {unfilled:?}, filled {filled:?}"
        );
    }

    #[test]
    fn fog_fades_distance_into_its_colour() {
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);
        scene.set_lighting(Lighting {
            fog_density: 0.08,
            fog_color: [1.0, 1.0, 1.0],
            ..Lighting::default()
        });
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        // Two quads of the same colour at very different depths. Fog is the
        // only thing that can tell them apart.
        scene.triangles(&facing_quad(1.0, 4.0), [0.1, 0.1, 0.1, 1.0]);
        let near = at(&scene.render_image().expect("a frame"), 32, 32);

        scene.clear([0.0, 0.0, 0.0, 1.0]);
        scene.triangles(&facing_quad(1.0, -40.0), [0.1, 0.1, 0.1, 1.0]);
        let far = at(&scene.render_image().expect("a frame"), 32, 32);

        assert!(
            far[0] > near[0] + 40,
            "distance must fade into the fog colour: near {near:?}, far {far:?}"
        );
    }

    #[test]
    fn an_object_casts_a_shadow_on_what_is_below_it() {
        // The single biggest thing missing from a lit scene: an object with no
        // shadow floats, however well it is shaded.
        //
        // A small quad above a large floor, with the light straight down. The
        // floor directly under the quad must be darker than the floor beside
        // it, and only a cast shadow can do that -- both patches have the same
        // normal, the same texture and the same tint, so shading alone cannot
        // tell them apart.
        let Some(mut scene) = gpu(128, 128) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let floor: Vec<f32> = vec![
            -20.0, 0.0, -20.0, -20.0, 0.0, 20.0, 20.0, 0.0, 20.0, //
            -20.0, 0.0, -20.0, 20.0, 0.0, 20.0, 20.0, 0.0, -20.0,
        ];
        // A blocker well above the middle of it.
        let blocker: Vec<f32> = vec![
            -2.0, 6.0, -2.0, -2.0, 6.0, 2.0, 2.0, 6.0, 2.0, //
            -2.0, 6.0, -2.0, 2.0, 6.0, 2.0, 2.0, 6.0, -2.0,
        ];

        let mut render = |radius: f32| -> ImagePixels {
            scene.set_camera([0.0, 14.0, 22.0], [0.0, 0.0, 0.0], 60.0);
            scene.set_light([0.0, -1.0, 0.0]);
            scene.set_lighting(Lighting {
                shadow_radius: radius,
                shadow_softness: 1.0,
                ..Lighting::default()
            });
            scene.clear([0.0, 0.0, 0.0, 1.0]);
            scene.triangles(&floor, [0.8, 0.8, 0.8, 1.0]);
            scene.triangles(&blocker, [0.9, 0.3, 0.3, 1.0]);
            scene.render_image().expect("a frame")
        };

        let off = render(0.0);
        let on = render(30.0);

        // Sample the floor well to one side of the blocker, and compare the
        // same pixel in both renders: with shadows off nothing changes, and
        // with them on only the shaded patch does.
        let lit_off = at(&off, 20, 100);
        let lit_on = at(&on, 20, 100);
        assert!(
            lit_on[0].abs_diff(lit_off[0]) < 20,
            "floor away from the blocker must be unchanged: {lit_off:?} vs {lit_on:?}"
        );

        // And somewhere under the blocker, the floor must have darkened. The
        // blocker itself is red and the floor grey, so a green channel that
        // dropped is floor that went into shadow.
        let mut darkened = 0;
        for y in 60..120u32 {
            for x in 40..90u32 {
                let a = at(&off, x, y);
                let b = at(&on, x, y);
                // Grey floor: red and green close together. Excludes the
                // red blocker, which is drawn over part of this region.
                let is_floor = a[0].abs_diff(a[1]) < 24 && a[1] > 30;
                if is_floor && b[1] + 25 < a[1] {
                    darkened += 1;
                }
            }
        }
        // 158 was the count when this was first written, with the 4x4 blocker
        // covering much of the region being scanned; 100 leaves room for a
        // driver that rounds an edge differently without letting a shadow that
        // has stopped working through.
        assert!(
            darkened > 100,
            "the floor under the blocker must darken: only {darkened} pixels did"
        );
    }

    #[test]
    fn tone_mapping_keeps_detail_where_a_clamp_would_flatten_it() {
        // Two surfaces, both brighter than white by different amounts. A hard
        // clamp makes them the SAME flat white and the difference between them
        // is lost; tone mapping bends the top of the range so they stay
        // distinguishable, which is the difference between a photograph and a
        // photocopy.
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let mut brightness = |tint: f32, exposure: f32| -> u8 {
            scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
            scene.set_light([0.0, 0.0, -1.0]);
            scene.set_lighting(Lighting {
                exposure,
                ..Lighting::default()
            });
            scene.clear([0.0, 0.0, 0.0, 1.0]);
            scene.triangles(&facing_quad(2.0, 0.0), [tint, tint, tint, 1.0]);
            at(&scene.render_image().expect("a frame"), 32, 32)[1]
        };

        // Clamped: 1.4 and 2.4 both saturate, so they are indistinguishable.
        let clamped_dim = brightness(1.4, 0.0);
        let clamped_bright = brightness(2.4, 0.0);
        assert_eq!(
            clamped_dim, clamped_bright,
            "a hard clamp should flatten both to the same white"
        );

        // Tone mapped: the brighter one is still brighter.
        let mapped_dim = brightness(1.4, 1.0);
        let mapped_bright = brightness(2.4, 1.0);
        assert!(
            mapped_bright > mapped_dim,
            "tone mapping must keep the two apart: {mapped_dim} vs {mapped_bright}"
        );
    }

    #[test]
    fn a_normal_map_changes_how_a_flat_surface_lights() {
        // The whole point: a surface with no geometry variation shading as
        // though it had some. The quad is flat and faces the camera, so any
        // difference in brightness across it came from the map.
        let Some(mut scene) = gpu(64, 64) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let colour = scene
            .upload_texture(1, 1, &[255, 255, 255, 255])
            .expect("texture");
        // A 2x1 normal map: the left texel tilts one way, the right the other.
        // Flat would be (128, 128, 255); these lean hard in x.
        let bumps = scene
            .upload_texture(2, 1, &[20, 128, 200, 255, 235, 128, 200, 255])
            .expect("texture");

        let quad = facing_quad(2.0, 0.0);
        let normals: Vec<f32> = core::iter::repeat_n([0.0_f32, 0.0, 1.0], 6)
            .flatten()
            .collect();
        let tangents: Vec<f32> = core::iter::repeat_n([1.0_f32, 0.0, 0.0], 6)
            .flatten()
            .collect();
        // UVs run across the quad so each half samples a different texel.
        let uvs: Vec<f32> = vec![
            0.25, 0.5, 0.75, 0.5, 0.75, 0.5, //
            0.25, 0.5, 0.75, 0.5, 0.25, 0.5,
        ];

        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        // A light from the side, so a normal tilted toward it is bright and
        // one tilted away is dark. Straight-on light would shade both halves
        // nearly the same and the test would prove nothing.
        scene.set_light([-1.0, 0.0, -0.3]);
        scene.set_lighting(Lighting::default());

        scene.clear([0.0, 0.0, 0.0, 1.0]);
        scene.smooth(&quad, &normals, &uvs, colour, [1.0, 1.0, 1.0, 1.0]);
        let flat = at(&scene.render_image().expect("a frame"), 32, 32);

        scene.clear([0.0, 0.0, 0.0, 1.0]);
        scene.normal_mapped(
            &quad,
            &normals,
            &tangents,
            &uvs,
            colour,
            bumps,
            [1.0, 1.0, 1.0, 1.0],
        );
        let bumpy = at(&scene.render_image().expect("a frame"), 32, 32);

        assert!(
            bumpy[1].abs_diff(flat[1]) > 20,
            "a normal map must change how the surface lights: flat {flat:?}, \
             mapped {bumpy:?}"
        );
    }

    #[test]
    fn a_normal_map_needs_both_textures_to_exist() {
        // A handle that was never uploaded draws nothing rather than sampling
        // whatever happens to be in that layer.
        let Some(mut scene) = gpu(32, 32) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        let real = scene
            .upload_texture(1, 1, &[255, 255, 255, 255])
            .expect("texture");
        let quad = facing_quad(2.0, 0.0);
        let nine: Vec<f32> = core::iter::repeat_n([0.0_f32, 0.0, 1.0], 6)
            .flatten()
            .collect();
        let uvs: Vec<f32> = vec![0.5; 12];
        scene.set_camera([0.0, 0.0, 6.0], [0.0, 0.0, 0.0], 60.0);
        scene.clear([0.0, 0.0, 0.0, 1.0]);
        // 99 was never uploaded.
        scene.normal_mapped(&quad, &nine, &nine, &uvs, real, 99, [1.0, 1.0, 1.0, 1.0]);
        let image = scene.render_image().expect("a frame");
        assert_eq!(
            at(&image, 16, 16),
            [0, 0, 0, 255],
            "an unknown normal-map handle must draw nothing"
        );
    }

    #[test]
    fn lighting_defaults_are_what_the_software_rasterizer_does() {
        // The whole opt-in promise in one assertion. If either floor changed,
        // every existing scene would shade differently on the GPU and the
        // parity tests would start failing for a reason nobody intended.
        let default = Lighting::default();
        assert_eq!(default.ambient_flat, 0.35);
        assert_eq!(default.ambient_smooth, 0.22);
        assert_eq!(default.specular, 0.0);
        assert_eq!(default.fog_density, 0.0);
        assert!(default.fill.is_none());
    }

    #[test]
    fn nonsense_lighting_is_sanitised_rather_than_rendered() {
        let Some(mut scene) = gpu(16, 16) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_lighting(Lighting {
            ambient_flat: f32::NAN,
            specular: f32::INFINITY,
            // Below 1 an exponent inverts the highlight into a dark patch.
            shininess: 0.2,
            fog_density: -4.0,
            ..Lighting::default()
        });
        let got = scene.lighting();
        assert_eq!(got.ambient_flat, 0.35, "NaN falls back to the default");
        assert!(got.specular.is_finite(), "infinity is clamped");
        assert!(got.shininess >= 1.0, "an inverting exponent is clamped");
        assert_eq!(got.fog_density, 0.0, "negative density is off, not inverse");
    }

    #[test]
    fn a_surface_larger_than_the_cap_is_refused() {
        assert!(GpuScene::new(0, 10).is_none());
        assert!(GpuScene::new(10, MAX_EDGE + 1).is_none());
    }

    #[test]
    fn rows_are_padded_to_the_copy_alignment() {
        // wgpu requires each row of a texture-to-buffer copy to start on a
        // 256-byte boundary. Getting this wrong reads the image back sheared,
        // which looks like a rasterizer bug and is not one.
        assert_eq!(padded_row(64), 256);
        assert_eq!(padded_row(65), 512);
        assert_eq!(padded_row(1920), 7680);
    }

    #[test]
    fn a_heavy_frame_is_measured_against_the_cpu_rasterizer() {
        // The plan's open question, answered with a number rather than a
        // guess: readback is the slow path on every GPU, and at small sizes it
        // can cost more than the software rasterizer saves.
        let Some(mut scene) = gpu(1280, 720) else {
            eprintln!("no GPU adapter on this machine; skipping");
            return;
        };
        scene.set_camera([0.0, 0.0, 14.0], [0.0, 0.0, 0.0], 60.0);
        scene.set_light([0.0, 0.0, -1.0]);

        let mut mesh: Vec<f32> = Vec::with_capacity(250_000 * 9);
        for i in 0..250_000u32 {
            let t = i as f32 * 0.000_37;
            let (x, y) = (t.sin() * 6.0, (t * 1.7).cos() * 4.0);
            let z = -((i % 90) as f32) * 0.05 - 1.0;
            mesh.extend_from_slice(&[x, y, z, x + 0.09, y, z, x, y + 0.09, z]);
        }

        let frame = |scene: &mut GpuScene| {
            scene.clear([0.05, 0.06, 0.09, 1.0]);
            scene.triangles(&mesh, [0.6, 0.7, 0.9, 1.0]);
            scene.render_image().expect("a frame")
        };
        // One warm frame: the first builds the pipeline and the atlas.
        let _ = frame(&mut scene);

        let runs = 10;
        let started = std::time::Instant::now();
        for _ in 0..runs {
            let _ = frame(&mut scene);
        }
        let per_frame = started.elapsed() / runs;
        eprintln!(
            "GPU: 250000 triangles at 1280x720 in {per_frame:?} a frame ({:.0} fps), \
             readback included",
            1.0 / per_frame.as_secs_f64()
        );
        // Not a hard threshold on frame time: this runs on whatever machine
        // happens to build it, and a slow shared runner would fail a test
        // about the renderer for a reason that is not the renderer. What IS
        // asserted is that a quarter of a million triangles render at all,
        // which the CPU path cannot do inside a frame.
        assert!(
            per_frame.as_millis() < 2_000,
            "a frame should not take seconds: {per_frame:?}"
        );
    }
}
