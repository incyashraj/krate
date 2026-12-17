// The renderer, over krate:gpu. One frame is three passes: the house and
// everything in it into a small target (a few hundred lines), that target
// blown up onto the window with hard pixel edges and the fear effects, then
// the words and buttons at the window's own sharpness. Under twenty host
// calls a frame whatever the house holds, which a browser tab needs.
use crate::font;
use crate::math::*;
use crate::mesh::FLOATS;
use crate::tex;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use krate::bindings::krate::gpu::types as t;
use krate::gpu::gpu as g;
use krate::prelude::*;

const SCENE: &str = include_str!("shaders/scene.wgsl");
const POST: &str = include_str!("shaders/post.wgsl");

pub const MAX_LIGHTS: usize = 24;
pub const MAX_SPOTS: usize = 4;
const FRAME_BYTES: u64 =
    64 + 16 * 4 + (MAX_LIGHTS as u64) * 32 + (MAX_SPOTS as u64) * 32 + 7 * 16 + 16;
const HDR: &str = "rgba16float";
const DEPTH: &str = "depth32float";
const MAX_DYN: usize = 60_000;
const MAX_GLYPHS: usize = 6000;

pub type R<T> = Result<T, String>;

fn e(what: &str) -> impl Fn(t::GpuError) -> String + '_ {
    move |err| format!("{what}: {err:?}")
}

fn texture(
    device: u64,
    w: u32,
    h: u32,
    layers: u32,
    format: &str,
    usage: t::TextureUsages,
) -> R<u64> {
    g::create_texture(
        device,
        &t::TextureDescriptor {
            label: None,
            size: t::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: t::TextureDimension::D2,
            format: String::from(format),
            usage,
            view_formats: Vec::new(),
        },
    )
    .map_err(e("texture"))
}

fn view(tex: u64, dim: Option<t::TextureViewDimension>) -> R<u64> {
    g::create_texture_view(
        tex,
        &t::TextureViewDescriptor {
            label: None,
            format: None,
            dimension: dim,
            usage: None,
            aspect: t::TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
        },
    )
    .map_err(e("view"))
}

fn sampler(device: u64, filter: t::FilterMode, address: t::AddressMode) -> R<u64> {
    g::create_sampler(
        device,
        &t::SamplerDescriptor {
            label: None,
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: t::FilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare: None,
            anisotropy_clamp: 1,
            border_color: None,
        },
    )
    .map_err(e("sampler"))
}

fn buffer(device: u64, size: u64, usage: t::BufferUsages) -> R<u64> {
    g::create_buffer(
        device,
        &t::BufferDescriptor {
            label: None,
            size: size.max(16),
            usage,
            mapped_at_creation: false,
        },
    )
    .map_err(e("buffer"))
}

fn write_layers(
    device: u64,
    tex: u64,
    data: &[u8],
    w: u32,
    h: u32,
    layers: u32,
    bpp: u32,
) -> R<()> {
    g::write_texture(
        device,
        t::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: t::Origin3d { x: 0, y: 0, z: 0 },
            aspect: t::TextureAspect::All,
        },
        data,
        t::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * bpp),
            rows_per_image: Some(h),
        },
        t::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: layers,
        },
    )
    .map_err(e("write texture"))
}

enum B {
    Uniform,
    Sampler,
    Tex(t::TextureSampleType, t::TextureViewDimension),
}

fn layout(device: u64, entries: &[(u32, B)]) -> R<u64> {
    let list = entries
        .iter()
        .map(|(binding, b)| t::BindGroupLayoutEntry {
            binding: *binding,
            visibility: t::ShaderStages::VERTEX | t::ShaderStages::FRAGMENT,
            kind: match b {
                B::Uniform => t::BindingType::Buffer(t::BufferBindingLayout {
                    kind: t::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: 0,
                }),
                B::Sampler => t::BindingType::Sampler(t::SamplerBindingType::Filtering),
                B::Tex(s, d) => t::BindingType::Texture(t::TextureBindingLayout {
                    sample_type: *s,
                    view_dimension: *d,
                    multisampled: false,
                }),
            },
            count: None,
        })
        .collect();
    g::create_bind_group_layout(
        device,
        &t::BindGroupLayoutDescriptor {
            label: None,
            entries: list,
        },
    )
    .map_err(e("bind group layout"))
}

enum Res {
    Buf(u64),
    Samp(u64),
    View(u64),
}

fn group(device: u64, layout: u64, entries: &[(u32, Res)]) -> R<u64> {
    let list = entries
        .iter()
        .map(|(binding, r)| t::BindGroupEntry {
            binding: *binding,
            resource: match r {
                Res::Buf(b) => t::BindingResource::Buffer(t::BufferBinding {
                    buffer: *b,
                    offset: 0,
                    size: None,
                }),
                Res::Samp(s) => t::BindingResource::Sampler(*s),
                Res::View(v) => t::BindingResource::TextureView(*v),
            },
        })
        .collect();
    g::create_bind_group(
        device,
        &t::BindGroupDescriptor {
            label: None,
            layout,
            entries: list,
        },
    )
    .map_err(e("bind group"))
}

fn module(device: u64, name: &str, code: &str) -> R<u64> {
    g::create_shader_module(
        device,
        &t::ShaderModuleDescriptor {
            label: Some(String::from(name)),
            code: String::from(code),
        },
    )
    .map_err(|err| {
        format!(
            "shader {name} line {} column {}: {}",
            err.line, err.column, err.message
        )
    })
}

fn stage(module: u64, entry: &str) -> t::ProgrammableStage {
    t::ProgrammableStage {
        module,
        entry_point: Some(String::from(entry)),
        constants: Vec::new(),
    }
}

fn keep() -> t::StencilFaceState {
    t::StencilFaceState {
        compare: t::CompareFunction::Always,
        fail_op: t::StencilOperation::Keep,
        depth_fail_op: t::StencilOperation::Keep,
        pass_op: t::StencilOperation::Keep,
    }
}

fn attr(format: &str, offset: u64, loc: u32) -> t::VertexAttribute {
    t::VertexAttribute {
        format: String::from(format),
        offset,
        shader_location: loc,
    }
}

#[allow(clippy::too_many_arguments)]
fn pipeline(
    device: u64,
    layouts: &[u64],
    module: u64,
    vs: &str,
    fs: &str,
    buffers: Vec<t::VertexBufferLayout>,
    depth: Option<t::DepthStencilState>,
    target: &str,
    blend: Option<t::BlendState>,
) -> R<u64> {
    let pl = g::create_pipeline_layout(
        device,
        &t::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: layouts.iter().map(|l| Some(*l)).collect(),
            immediate_size: 0,
        },
    )
    .map_err(e("pipeline layout"))?;
    g::create_render_pipeline(
        device,
        &t::RenderPipelineDescriptor {
            label: Some(String::from(vs)),
            layout: Some(pl),
            vertex: t::VertexState {
                stage: stage(module, vs),
                buffers,
            },
            primitive: t::PrimitiveState {
                topology: t::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: t::FrontFace::Ccw,
                cull_mode: t::CullMode::None,
                unclipped_depth: false,
                polygon_mode: t::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: depth,
            multisample: t::MultisampleState {
                count: 1,
                mask: u64::MAX,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(t::FragmentState {
                stage: stage(module, fs),
                targets: vec![Some(t::ColorTargetState {
                    format: String::from(target),
                    blend,
                    write_mask: t::ColorWrites::all(),
                })],
            }),
            multiview_mask: None,
        },
    )
    .map_err(|err| format!("pipeline {vs}: {err:?}"))
}

fn alpha_blend() -> t::BlendState {
    t::BlendState {
        color: t::BlendComponent {
            src_factor: t::BlendFactor::SrcAlpha,
            dst_factor: t::BlendFactor::OneMinusSrcAlpha,
            operation: t::BlendOperation::Add,
        },
        alpha: t::BlendComponent {
            src_factor: t::BlendFactor::One,
            dst_factor: t::BlendFactor::OneMinusSrcAlpha,
            operation: t::BlendOperation::Add,
        },
    }
}

fn pass(view: u64, clear: t::Color, depth: Option<u64>) -> t::RenderPassDescriptor {
    t::RenderPassDescriptor {
        label: None,
        color_attachments: vec![Some(t::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            load: t::ColorLoadOp::Clear(clear),
            store: t::StoreOp::Store,
        })],
        depth_stencil_attachment: depth.map(|v| t::RenderPassDepthStencilAttachment {
            view: v,
            depth_ops: Some(t::DepthOps {
                load: t::DepthLoadOp::Clear(0.0),
                store: t::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }
}

fn set_group(index: u32, grp: u64) -> t::RenderCommand {
    t::RenderCommand::SetBindGroup(t::SetBindGroup {
        index,
        group: Some(grp),
        offsets: Vec::new(),
    })
}

fn set_vb(buffer: u64) -> t::RenderCommand {
    t::RenderCommand::SetVertexBuffer(t::SetVertexBuffer {
        slot: 0,
        buffer,
        offset: 0,
        size: None,
    })
}

fn draw(n: u32) -> t::RenderCommand {
    t::RenderCommand::Draw(t::Draw {
        vertex_count: n,
        instance_count: 1,
        first_vertex: 0,
        first_instance: 0,
    })
}

pub struct Sized {
    pub render: (u32, u32),
    scene: (u64, u64),
    depth: (u64, u64),
    g_post: u64,
}

pub struct Renderer {
    pub device: u64,
    pub surface: Option<u64>,
    pub format: String,
    srgb_encode: bool,
    pub surface_size: (u32, u32),
    /// How many lines the house is drawn in: the pixel look.
    pub lines: u32,
    frame_buf: u64,
    static_vb: u64,
    static_verts: u32,
    dyn_vb: u64,
    text_buf: u64,
    g_scene: u64,
    g_font: u64,
    l_post: u64,
    p_scene: u64,
    p_post: u64,
    p_text: u64,
    sized: Option<Sized>,
    pub frame_no: u32,
}

pub struct Light {
    pub pos: V3,
    pub radius: f32,
    pub color: [f32; 3],
    pub mask: u32,
}

pub struct SpotLight {
    pub pos: V3,
    pub dir: V3,
    pub power: f32,
    pub cos: f32,
    pub mask: u32,
}

/// One frame, filled by the game.
pub struct View<'a> {
    pub view_proj: Mat,
    pub eye: V3,
    pub time: f32,
    pub ambient: f32,
    pub fog: f32,
    pub brightness: f32,
    /// chase red, flash, fade to black, grain
    pub fx: [f32; 4],
    pub lights: &'a [Light],
    pub spots: &'a [SpotLight],
    pub dynamic: &'a [f32],
    pub text: &'a [f32],
}

pub fn open_device() -> R<(u64, u64)> {
    let adapter = g::request_adapter(t::AdapterOptions {
        power_preference: t::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
    })
    .map_err(|err| format!("adapter: {err:?}"))?;
    let device = g::request_device(
        adapter,
        &t::DeviceDescriptor {
            label: Some(String::from("hush")),
            required_features: Vec::new(),
            required_limits: Vec::new(),
        },
    )
    .map_err(|err| format!("device: {err:?}"))?;
    Ok((adapter, device))
}

impl Renderer {
    pub fn new(
        device: u64,
        surface: Option<(u64, String)>,
        offscreen_format: &str,
        house_mesh: &[f32],
    ) -> R<Renderer> {
        let (surface, format) = match surface {
            Some((s, f)) => (Some(s), f),
            None => (None, String::from(offscreen_format)),
        };
        let srgb_encode = !format.ends_with("-srgb");
        let sampled = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::COPY_DST;
        use t::TextureSampleType as St;
        use t::TextureViewDimension as Vd;
        let layers = tex::all_layers();
        let tex_array = texture(
            device,
            tex::SIZE,
            tex::SIZE,
            tex::LAYERS,
            "rgba8unorm",
            sampled,
        )?;
        write_layers(
            device,
            tex_array,
            &layers,
            tex::SIZE,
            tex::SIZE,
            tex::LAYERS,
            4,
        )?;
        let tex_view = view(tex_array, Some(Vd::D2Array))?;
        let font_tex = texture(
            device,
            font::CELL_W * font::GLYPHS,
            font::CELL_H,
            1,
            "r8unorm",
            sampled,
        )?;
        write_layers(
            device,
            font_tex,
            &font::atlas(),
            font::CELL_W * font::GLYPHS,
            font::CELL_H,
            1,
            1,
        )?;
        let font_view = view(font_tex, None)?;
        let samp_near = sampler(device, t::FilterMode::Nearest, t::AddressMode::Repeat)?;
        let samp_font = sampler(device, t::FilterMode::Nearest, t::AddressMode::ClampToEdge)?;
        let frame_buf = buffer(
            device,
            FRAME_BYTES,
            t::BufferUsages::UNIFORM | t::BufferUsages::COPY_DST,
        )?;
        let vb = t::BufferUsages::VERTEX | t::BufferUsages::COPY_DST;
        let static_bytes = bytes_of(house_mesh);
        let static_vb = buffer(device, static_bytes.len() as u64, vb)?;
        g::write_buffer(device, static_vb, 0, &static_bytes).map_err(e("house"))?;
        let dyn_vb = buffer(device, (MAX_DYN * FLOATS * 4) as u64, vb)?;
        let text_buf = buffer(device, (MAX_GLYPHS * 6 * 32) as u64, vb)?;
        let l_scene = layout(
            device,
            &[
                (0, B::Uniform),
                (1, B::Sampler),
                (2, B::Tex(St::Float(true), Vd::D2Array)),
            ],
        )?;
        let l_post = layout(
            device,
            &[(0, B::Uniform), (1, B::Tex(St::Float(false), Vd::D2))],
        )?;
        let l_font = layout(
            device,
            &[(0, B::Sampler), (1, B::Tex(St::Float(true), Vd::D2))],
        )?;
        let g_scene = group(
            device,
            l_scene,
            &[
                (0, Res::Buf(frame_buf)),
                (1, Res::Samp(samp_near)),
                (2, Res::View(tex_view)),
            ],
        )?;
        let g_font = group(
            device,
            l_font,
            &[(0, Res::Samp(samp_font)), (1, Res::View(font_view))],
        )?;
        let m_scene = module(device, "scene", SCENE)?;
        let m_post = module(device, "post", POST)?;
        let mesh_layout = vec![t::VertexBufferLayout {
            array_stride: (FLOATS * 4) as u64,
            step_mode: t::VertexStepMode::Vertex,
            attributes: vec![
                attr("float32x4", 0, 0),
                attr("float32x4", 16, 1),
                attr("float32x4", 32, 2),
                attr("float32x4", 48, 3),
            ],
        }];
        let depth = t::DepthStencilState {
            format: String::from(DEPTH),
            depth_write_enabled: true,
            depth_compare: t::CompareFunction::Greater,
            stencil_front: keep(),
            stencil_back: keep(),
            stencil_read_mask: 0,
            stencil_write_mask: 0,
            depth_bias: 0,
            depth_bias_slope_scale: 0.0,
            depth_bias_clamp: 0.0,
        };
        let p_scene = pipeline(
            device,
            &[l_scene],
            m_scene,
            "vs_scene",
            "fs_scene",
            mesh_layout,
            Some(depth),
            HDR,
            None,
        )?;
        let p_post = pipeline(
            device,
            &[l_post],
            m_post,
            "vs_post",
            "fs_post",
            Vec::new(),
            None,
            &format,
            None,
        )?;
        let text_layout = vec![t::VertexBufferLayout {
            array_stride: 32,
            step_mode: t::VertexStepMode::Vertex,
            attributes: vec![attr("float32x4", 0, 0), attr("float32x4", 16, 1)],
        }];
        let p_text = pipeline(
            device,
            &[l_post, l_font],
            m_post,
            "vs_text",
            "fs_text",
            text_layout,
            None,
            &format,
            Some(alpha_blend()),
        )?;
        Ok(Renderer {
            device,
            surface,
            format,
            srgb_encode,
            surface_size: (0, 0),
            lines: 270,
            frame_buf,
            static_vb,
            static_verts: (house_mesh.len() / FLOATS) as u32,
            dyn_vb,
            text_buf,
            g_scene,
            g_font,
            l_post,
            p_scene,
            p_post,
            p_text,
            sized: None,
            frame_no: 0,
        })
    }

    pub fn render_size(&self) -> (u32, u32) {
        self.sized.as_ref().map(|s| s.render).unwrap_or((0, 0))
    }

    pub fn resize(&mut self, w: u32, h: u32) -> R<()> {
        let device = self.device;
        if let Some(surface) = self.surface {
            g::configure_surface(
                surface,
                device,
                &t::SurfaceConfiguration {
                    usage: t::TextureUsages::RENDER_ATTACHMENT,
                    format: self.format.clone(),
                    width: w,
                    height: h,
                    present_mode: t::PresentMode::Fifo,
                    alpha_mode: t::CompositeAlphaMode::Opaque,
                    view_formats: Vec::new(),
                    desired_maximum_frame_latency: 2,
                },
            )
            .map_err(e("configure surface"))?;
        }
        self.surface_size = (w, h);
        if let Some(s) = self.sized.take() {
            for (tex, v) in [s.scene, s.depth] {
                g::release(v);
                let _ = g::destroy_texture(tex);
            }
            g::release(s.g_post);
        }
        let lines = self.lines.min(h.max(16));
        let rh = lines.max(90);
        let rw = ((w as f32 / h.max(1) as f32) * rh as f32).round().max(16.0) as u32;
        let all = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::RENDER_ATTACHMENT;
        let st = texture(device, rw, rh, 1, HDR, all)?;
        let scene = (st, view(st, None)?);
        let dt = texture(
            device,
            rw,
            rh,
            1,
            DEPTH,
            t::TextureUsages::RENDER_ATTACHMENT,
        )?;
        let depth = (dt, view(dt, None)?);
        let g_post = group(
            device,
            self.l_post,
            &[(0, Res::Buf(self.frame_buf)), (1, Res::View(scene.1))],
        )?;
        self.sized = Some(Sized {
            render: (rw, rh),
            scene,
            depth,
            g_post,
        });
        Ok(())
    }

    fn write_frame(&self, v: &View) -> R<()> {
        let (rw, rh) = self.render_size();
        let mut f: Vec<f32> = Vec::with_capacity(FRAME_BYTES as usize / 4);
        f.extend_from_slice(&v.view_proj);
        f.extend_from_slice(&[v.eye.x, v.eye.y, v.eye.z, v.time]);
        f.extend_from_slice(&[
            v.ambient,
            v.fog,
            v.brightness,
            if self.srgb_encode { 1.0 } else { 0.0 },
        ]);
        f.extend_from_slice(&v.fx);
        f.extend_from_slice(&[
            rw as f32,
            rh as f32,
            self.surface_size.0 as f32,
            self.surface_size.1 as f32,
        ]);
        let mut bytes = bytes_of(&f);
        let nl = v.lights.len().min(MAX_LIGHTS);
        let ns = v.spots.len().min(MAX_SPOTS);
        let mut l = Vec::with_capacity(MAX_LIGHTS * 8);
        for i in 0..MAX_LIGHTS {
            match v.lights.get(i) {
                Some(x) if i < nl => l.extend_from_slice(&[
                    x.pos.x, x.pos.y, x.pos.z, x.radius, x.color[0], x.color[1], x.color[2], 0.0,
                ]),
                _ => l.extend_from_slice(&[0.0, -1000.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.0]),
            }
        }
        for i in 0..MAX_SPOTS {
            match v.spots.get(i) {
                Some(s) if i < ns => l.extend_from_slice(&[
                    s.pos.x, s.pos.y, s.pos.z, s.power, s.dir.x, s.dir.y, s.dir.z, s.cos,
                ]),
                _ => l.extend_from_slice(&[0.0, -1000.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.99]),
            }
        }
        bytes.extend_from_slice(&bytes_of(&l));
        let mut masks = [0u32; 28];
        for (i, x) in v.lights.iter().take(nl).enumerate() {
            masks[i] = x.mask;
        }
        for (i, s) in v.spots.iter().take(ns).enumerate() {
            masks[24 + i] = s.mask;
        }
        for m in masks {
            bytes.extend_from_slice(&m.to_le_bytes());
        }
        for c in [nl as u32, ns as u32, 0, 0] {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        g::write_buffer(self.device, self.frame_buf, 0, &bytes).map_err(e("frame"))
    }

    pub fn draw(&mut self, v: &View, target: u64) -> R<()> {
        self.write_frame(v)?;
        let dyn_verts = (v.dynamic.len() / FLOATS).min(MAX_DYN);
        if dyn_verts > 0 {
            g::write_buffer(
                self.device,
                self.dyn_vb,
                0,
                &bytes_of(&v.dynamic[..dyn_verts * FLOATS]),
            )
            .map_err(e("dynamic"))?;
        }
        let glyph_verts = (v.text.len() / 8).min(MAX_GLYPHS * 6);
        if glyph_verts > 0 {
            g::write_buffer(
                self.device,
                self.text_buf,
                0,
                &bytes_of(&v.text[..glyph_verts * 8]),
            )
            .map_err(e("text"))?;
        }
        let s = self
            .sized
            .as_ref()
            .ok_or_else(|| String::from("not sized"))?;
        let enc = g::create_command_encoder(self.device, None).map_err(e("encoder"))?;
        let black = t::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let mut scene = vec![
            t::RenderCommand::SetPipeline(self.p_scene),
            set_group(0, self.g_scene),
            set_vb(self.static_vb),
            draw(self.static_verts),
        ];
        if dyn_verts > 0 {
            scene.extend([set_vb(self.dyn_vb), draw(dyn_verts as u32)]);
        }
        g::encode_render_pass(
            enc,
            &pass(
                s.scene.1,
                t::Color {
                    r: 0.004,
                    g: 0.005,
                    b: 0.009,
                    a: 1.0,
                },
                Some(s.depth.1),
            ),
            &scene,
        )
        .map_err(e("scene pass"))?;
        let mut fin = vec![
            t::RenderCommand::SetPipeline(self.p_post),
            set_group(0, s.g_post),
            draw(3),
        ];
        if glyph_verts > 0 {
            fin.extend([
                t::RenderCommand::SetPipeline(self.p_text),
                set_group(0, s.g_post),
                set_group(1, self.g_font),
                set_vb(self.text_buf),
                draw(glyph_verts as u32),
            ]);
        }
        g::encode_render_pass(enc, &pass(target, black, None), &fin).map_err(e("final pass"))?;
        let commands = g::finish_encoder(enc, None).map_err(e("finish"))?;
        g::submit(self.device, &[commands]).map_err(e("submit"))?;
        self.frame_no = self.frame_no.wrapping_add(1);
        Ok(())
    }

    pub fn prepare(&mut self) -> R<bool> {
        let Some(surface) = self.surface else {
            return Ok(false);
        };
        let size = g::surface_pixel_size(surface).map_err(e("surface size"))?;
        if size.0 == 0 || size.1 == 0 {
            return Ok(false);
        }
        if size != self.surface_size || self.sized.is_none() {
            self.resize(size.0, size.1)?;
        }
        Ok(true)
    }

    /// Change the pixel look; takes effect at once.
    pub fn set_lines(&mut self, lines: u32) -> R<()> {
        if lines != self.lines {
            self.lines = lines;
            if self.surface_size.0 > 0 {
                let (w, h) = self.surface_size;
                self.resize(w, h)?;
            }
        }
        Ok(())
    }

    pub fn present(&mut self, v: &View) -> R<bool> {
        let Some(surface) = self.surface else {
            return Ok(false);
        };
        if !self.prepare()? {
            return Ok(false);
        }
        let frame = match g::current_texture(surface) {
            Ok(f) => f,
            Err(t::SurfaceError::Outdated) | Err(t::SurfaceError::Occluded) => {
                self.surface_size = (0, 0);
                return Ok(false);
            }
            Err(err) => return Err(format!("frame: {err:?}")),
        };
        let target = view(frame.texture, None)?;
        self.draw(v, target)?;
        g::present(surface).map_err(e("present"))?;
        g::release(target);
        if frame.suboptimal {
            self.surface_size = (0, 0);
        }
        Ok(true)
    }

    /// The mean colour of an offscreen frame, for the check run.
    pub fn read_back(&self, tex: u64, w: u32, h: u32) -> R<[f32; 3]> {
        let row = ((w * 4 + 255) / 256) * 256;
        let size = (row * h) as u64;
        let buf = buffer(
            self.device,
            size,
            t::BufferUsages::COPY_DST | t::BufferUsages::MAP_READ,
        )?;
        let enc = g::create_command_encoder(self.device, None).map_err(e("encoder"))?;
        g::copy_texture_to_buffer(
            enc,
            t::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: t::Origin3d { x: 0, y: 0, z: 0 },
                aspect: t::TextureAspect::All,
            },
            t::TexelCopyBufferInfo {
                buffer: buf,
                layout: t::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            t::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        )
        .map_err(e("copy"))?;
        let cmd = g::finish_encoder(enc, None).map_err(e("finish"))?;
        g::submit(self.device, &[cmd]).map_err(e("submit"))?;
        g::map_buffer(buf, t::MapMode::Read, 0, size).map_err(e("map"))?;
        let bytes = g::read_mapped(buf, 0, size).map_err(e("read"))?;
        let _ = g::unmap_buffer(buf);
        let _ = g::destroy_buffer(buf);
        let mut sum = [0.0f32; 3];
        let mut count = 0.0;
        for y in 0..h {
            for x in 0..w {
                let i = (y * row + x * 4) as usize;
                if let Some(px) = bytes.get(i..i + 3) {
                    sum[0] += px[0] as f32;
                    sum[1] += px[1] as f32;
                    sum[2] += px[2] as f32;
                    count += 1.0;
                }
            }
        }
        Ok([sum[0] / count, sum[1] / count, sum[2] / count])
    }

    pub fn offscreen_target(&self, w: u32, h: u32) -> R<(u64, u64)> {
        let tex = texture(
            self.device,
            w,
            h,
            1,
            &self.format,
            t::TextureUsages::RENDER_ATTACHMENT | t::TextureUsages::COPY_SRC,
        )?;
        Ok((tex, view(tex, None)?))
    }
}
