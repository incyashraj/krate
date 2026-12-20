// The renderer, over krate:gpu. One frame:
//   1. the torch's shadow map: the house seen from the torch, depth only
//   2. the house into a float target: lamps, moonlight, the torch with soft
//      shadows and relief from every texture, the beam in the dusty air
//   3. bloom: the bright parts halved four times and added back up
//   4. onto the window: exposure, a film curve, grain, dark corners, fear,
//      then the words and buttons
// About forty host calls a frame whatever the house holds, which a browser
// tab needs.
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
const BLOOM: &str = include_str!("shaders/bloom.wgsl");
const FINAL: &str = include_str!("shaders/final.wgsl");

pub const MAX_LIGHTS: usize = 24;
pub const MAX_SPOTS: usize = 4;
const HEAD_BYTES: u64 = 64 * 2 + 16 * 5;
const FRAME_BYTES: u64 =
    HEAD_BYTES + (MAX_LIGHTS as u64) * 32 + (MAX_SPOTS as u64) * 32 + 7 * 16 + 16;
const HDR: &str = "rgba16float";
const DEPTH: &str = "depth32float";
pub const SHADOW_SIZE: u32 = 1024;
const MAX_DYN: usize = 90_000;
const MAX_GLYPHS: usize = 6000;
const BLOOM_LEVELS: usize = 4;

pub type R<T> = Result<T, String>;

fn e(what: &str) -> impl Fn(t::GpuError) -> String + '_ {
    move |err| format!("{what}: {err:?}")
}

pub(crate) fn texture(
    device: u64,
    w: u32,
    h: u32,
    layers: u32,
    mips: u32,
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
            mip_level_count: mips,
            sample_count: 1,
            dimension: t::TextureDimension::D2,
            format: String::from(format),
            usage,
            view_formats: Vec::new(),
        },
    )
    .map_err(e("texture"))
}

pub(crate) fn view(tex: u64, dim: Option<t::TextureViewDimension>) -> R<u64> {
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

pub(crate) fn sampler(
    device: u64,
    filter: t::FilterMode,
    mip: t::FilterMode,
    address: t::AddressMode,
    compare: Option<t::CompareFunction>,
    aniso: u16,
) -> R<u64> {
    g::create_sampler(
        device,
        &t::SamplerDescriptor {
            label: None,
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: mip,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare,
            anisotropy_clamp: aniso,
            border_color: None,
        },
    )
    .map_err(e("sampler"))
}

pub(crate) fn buffer(device: u64, size: u64, usage: t::BufferUsages) -> R<u64> {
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_layers(
    device: u64,
    tex: u64,
    mip: u32,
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
            mip_level: mip,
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
    Compare,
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
                B::Compare => t::BindingType::Sampler(t::SamplerBindingType::Comparison),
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

pub(crate) fn depth_state(bias: i32, slope: f32) -> t::DepthStencilState {
    t::DepthStencilState {
        format: String::from(DEPTH),
        depth_write_enabled: true,
        depth_compare: t::CompareFunction::Greater,
        stencil_front: keep(),
        stencil_back: keep(),
        stencil_read_mask: 0,
        stencil_write_mask: 0,
        depth_bias: bias,
        depth_bias_slope_scale: slope,
        depth_bias_clamp: 0.0,
    }
}

pub(crate) fn attr(format: &str, offset: u64, loc: u32) -> t::VertexAttribute {
    t::VertexAttribute {
        format: String::from(format),
        offset,
        shader_location: loc,
    }
}

pub(crate) struct Pipe<'a> {
    pub layouts: &'a [u64],
    pub module: u64,
    pub vs: &'a str,
    pub fs: Option<&'a str>,
    pub buffers: Vec<t::VertexBufferLayout>,
    pub depth: Option<t::DepthStencilState>,
    pub target: Option<&'a str>,
    pub blend: Option<t::BlendState>,
}

pub(crate) fn pipeline(device: u64, p: Pipe) -> R<u64> {
    let pl = g::create_pipeline_layout(
        device,
        &t::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: p.layouts.iter().map(|l| Some(*l)).collect(),
            immediate_size: 0,
        },
    )
    .map_err(e("pipeline layout"))?;
    let fragment = match (p.fs, p.target) {
        (Some(fs), Some(fmt)) => Some(t::FragmentState {
            stage: stage(p.module, fs),
            targets: vec![Some(t::ColorTargetState {
                format: String::from(fmt),
                blend: p.blend,
                write_mask: t::ColorWrites::all(),
            })],
        }),
        _ => None,
    };
    let name = String::from(p.vs);
    g::create_render_pipeline(
        device,
        &t::RenderPipelineDescriptor {
            label: Some(name.clone()),
            layout: Some(pl),
            vertex: t::VertexState {
                stage: stage(p.module, p.vs),
                buffers: p.buffers,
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
            depth_stencil: p.depth,
            multisample: t::MultisampleState {
                count: 1,
                mask: u64::MAX,
                alpha_to_coverage_enabled: false,
            },
            fragment,
            multiview_mask: None,
        },
    )
    .map_err(|err| format!("pipeline {name}: {err:?}"))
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

fn additive() -> t::BlendState {
    let c = t::BlendComponent {
        src_factor: t::BlendFactor::One,
        dst_factor: t::BlendFactor::One,
        operation: t::BlendOperation::Add,
    };
    t::BlendState { color: c, alpha: c }
}

fn pass(view: u64, clear: Option<t::Color>, depth: Option<u64>) -> t::RenderPassDescriptor {
    t::RenderPassDescriptor {
        label: None,
        color_attachments: vec![Some(t::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            load: match clear {
                Some(c) => t::ColorLoadOp::Clear(c),
                None => t::ColorLoadOp::Load,
            },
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

fn depth_only(view: u64) -> t::RenderPassDescriptor {
    t::RenderPassDescriptor {
        label: None,
        color_attachments: Vec::new(),
        depth_stencil_attachment: Some(t::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(t::DepthOps {
                load: t::DepthLoadOp::Clear(0.0),
                store: t::StoreOp::Store,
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

fn draw_range(first: u32, n: u32) -> t::RenderCommand {
    t::RenderCommand::Draw(t::Draw {
        vertex_count: n,
        instance_count: 1,
        first_vertex: first,
        first_instance: 0,
    })
}

/// Whether a box can show on screen: some corner in front of the eye and
/// the corners not all off one side.
fn box_in_view(m: &Mat, lo: V3, hi: V3) -> bool {
    let mut out = [true; 5];
    for k in 0..8 {
        let p = [
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        ];
        let c = |r: usize| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r];
        let (x, y, w) = (c(0), c(1), c(3));
        out[0] &= x < -w;
        out[1] &= x > w;
        out[2] &= y < -w;
        out[3] &= y > w;
        out[4] &= w <= 0.0;
    }
    !out.iter().any(|o| *o)
}

fn box_dist(lo: V3, hi: V3, p: V3) -> f32 {
    let d = |a: f32, l: f32, h: f32| (l - a).max(0.0).max(a - h);
    let (x, y, z) = (d(p.x, lo.x, hi.x), d(p.y, lo.y, hi.y), d(p.z, lo.z, hi.z));
    (x * x + y * y + z * z).sqrt()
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
    hdr: (u64, u64),
    depth: (u64, u64),
    bloom: Vec<(u64, u64)>,
    g_bright: u64,
    g_down: Vec<u64>,
    g_up: Vec<u64>,
    g_final: u64,
}

pub struct Renderer {
    pub device: u64,
    pub surface: Option<u64>,
    pub format: String,
    srgb_encode: bool,
    pub surface_size: (u32, u32),
    /// The share of the window's pixels the house is drawn at (0.4..1).
    pub scale: f32,
    pub max_pixels: f32,
    /// Bloom on or off (off: the glow texture is cleared once a frame).
    pub bloom_on: bool,
    frame_buf: u64,
    static_vb: u64,
    static_verts: u32,
    /// The house's runs of triangles; empty draws it whole.
    cells: Vec<crate::mesh::Cell>,
    /// Triangles of the house drawn last frame (for the check run).
    pub drawn: u32,
    /// The parts of the manor that can be seen this frame, as bits.
    pub parts: u32,
    dyn_vb: u64,
    text_buf: u64,
    shadow_view: u64,
    samp_lin: u64,
    l_post: u64,
    l_final: u64,
    g_frame: u64,
    g_scene: u64,
    g_font: u64,
    p_shadow: u64,
    p_scene: u64,
    p_bright: u64,
    p_down: u64,
    p_up: u64,
    p_final: u64,
    p_text: u64,
    sized: Option<Sized>,
    pub frame_no: u32,
    /// The modelled people (None: they are drawn the old way).
    pub people: Option<crate::people_gpu::Gpu>,
    pub people_error: Option<String>,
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
    /// The first spot, when `torch_shadow`, is the torch that casts shadows.
    pub spots: &'a [SpotLight],
    pub torch_shadow: bool,
    pub beam: f32,
    pub pulse: f32,
    /// Vertices that move this frame: the first `casters` cast shadows (the
    /// house's things); the rest (what is in your hands) do not.
    pub dynamic: &'a [f32],
    pub casters: usize,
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

/// The torch's view and projection, for its shadow map.
pub fn torch_matrix(pos: V3, dir: V3, cos: f32) -> Mat {
    let up = if dir.y.abs() > 0.95 {
        v3(1.0, 0.0, 0.0)
    } else {
        v3(0.0, 1.0, 0.0)
    };
    let view = look_at(pos, pos.add(dir), up);
    let fov = cos.clamp(0.2, 0.99).acos() * 2.0 + 0.25;
    mul(&perspective_reversed(fov, 1.0, 0.08), &view)
}

impl Renderer {
    pub fn new(
        device: u64,
        surface: Option<(u64, String)>,
        offscreen_format: &str,
        house_mesh: &[f32],
        tex_size: u32,
    ) -> R<Renderer> {
        let (surface, format) = match surface {
            Some((s, f)) => (Some(s), f),
            None => (None, String::from(offscreen_format)),
        };
        let srgb_encode = !format.ends_with("-srgb");
        let sampled = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::COPY_DST;
        use t::TextureSampleType as St;
        use t::TextureViewDimension as Vd;
        let levels = tex::all_layers(tex_size);
        let tex_array = texture(
            device,
            tex_size,
            tex_size,
            tex::LAYERS,
            levels.len() as u32,
            "rgba8unorm",
            sampled,
        )?;
        for (k, data) in levels.iter().enumerate() {
            let size = (tex_size >> k).max(1);
            write_layers(
                device,
                tex_array,
                k as u32,
                data,
                size,
                size,
                tex::LAYERS,
                4,
            )?;
        }
        let tex_view = view(tex_array, Some(Vd::D2Array))?;
        let font_tex = texture(
            device,
            font::CELL_W * font::GLYPHS,
            font::CELL_H,
            1,
            1,
            "r8unorm",
            sampled,
        )?;
        write_layers(
            device,
            font_tex,
            0,
            &font::atlas(),
            font::CELL_W * font::GLYPHS,
            font::CELL_H,
            1,
            1,
        )?;
        let font_view = view(font_tex, None)?;
        let shadow_tex = texture(
            device,
            SHADOW_SIZE,
            SHADOW_SIZE,
            1,
            1,
            DEPTH,
            t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::RENDER_ATTACHMENT,
        )?;
        let shadow_view = view(shadow_tex, None)?;
        let samp_tex = sampler(
            device,
            t::FilterMode::Linear,
            t::FilterMode::Linear,
            t::AddressMode::Repeat,
            None,
            8,
        )?;
        let samp_lin = sampler(
            device,
            t::FilterMode::Linear,
            t::FilterMode::Nearest,
            t::AddressMode::ClampToEdge,
            None,
            1,
        )?;
        let samp_cmp = sampler(
            device,
            t::FilterMode::Linear,
            t::FilterMode::Nearest,
            t::AddressMode::ClampToEdge,
            Some(t::CompareFunction::GreaterEqual),
            1,
        )?;
        let samp_font = sampler(
            device,
            t::FilterMode::Nearest,
            t::FilterMode::Nearest,
            t::AddressMode::ClampToEdge,
            None,
            1,
        )?;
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
        let l_frame = layout(device, &[(0, B::Uniform)])?;
        let l_scene = layout(
            device,
            &[
                (0, B::Uniform),
                (1, B::Sampler),
                (2, B::Tex(St::Float(true), Vd::D2Array)),
                (3, B::Tex(St::Depth, Vd::D2)),
                (4, B::Compare),
            ],
        )?;
        let l_post = layout(
            device,
            &[(0, B::Sampler), (1, B::Tex(St::Float(true), Vd::D2))],
        )?;
        let l_final = layout(
            device,
            &[
                (0, B::Uniform),
                (1, B::Sampler),
                (2, B::Tex(St::Float(true), Vd::D2)),
                (3, B::Tex(St::Float(true), Vd::D2)),
            ],
        )?;
        let l_font = layout(
            device,
            &[(0, B::Sampler), (1, B::Tex(St::Float(true), Vd::D2))],
        )?;
        let g_frame = group(device, l_frame, &[(0, Res::Buf(frame_buf))])?;
        let g_scene = group(
            device,
            l_scene,
            &[
                (0, Res::Buf(frame_buf)),
                (1, Res::Samp(samp_tex)),
                (2, Res::View(tex_view)),
                (3, Res::View(shadow_view)),
                (4, Res::Samp(samp_cmp)),
            ],
        )?;
        let g_font = group(
            device,
            l_font,
            &[(0, Res::Samp(samp_font)), (1, Res::View(font_view))],
        )?;
        let m_scene = module(device, "scene", SCENE)?;
        let m_bloom = module(device, "bloom", BLOOM)?;
        let m_final = module(device, "final", FINAL)?;
        let mesh_layout = || {
            vec![t::VertexBufferLayout {
                array_stride: (FLOATS * 4) as u64,
                step_mode: t::VertexStepMode::Vertex,
                attributes: vec![
                    attr("float32x4", 0, 0),
                    attr("float32x4", 16, 1),
                    attr("float32x4", 32, 2),
                    attr("float32x4", 48, 3),
                ],
            }]
        };
        let p_shadow = pipeline(
            device,
            Pipe {
                layouts: &[l_frame],
                module: m_scene,
                vs: "vs_shadow",
                fs: None,
                buffers: mesh_layout(),
                depth: Some(depth_state(-2, -1.5)),
                target: None,
                blend: None,
            },
        )?;
        let p_scene = pipeline(
            device,
            Pipe {
                layouts: &[l_scene],
                module: m_scene,
                vs: "vs_scene",
                fs: Some("fs_scene"),
                buffers: mesh_layout(),
                depth: Some(depth_state(0, 0.0)),
                target: Some(HDR),
                blend: None,
            },
        )?;
        let full = |fs: &str, blend: Option<t::BlendState>| {
            pipeline(
                device,
                Pipe {
                    layouts: &[l_post],
                    module: m_bloom,
                    vs: "vs_full",
                    fs: Some(fs),
                    buffers: Vec::new(),
                    depth: None,
                    target: Some(HDR),
                    blend,
                },
            )
        };
        let p_bright = full("fs_bright", None)?;
        let p_down = full("fs_down", None)?;
        let p_up = full("fs_up", Some(additive()))?;
        let p_final = pipeline(
            device,
            Pipe {
                layouts: &[l_final],
                module: m_final,
                vs: "vs_final",
                fs: Some("fs_final"),
                buffers: Vec::new(),
                depth: None,
                target: Some(&format),
                blend: None,
            },
        )?;
        let text_layout = vec![t::VertexBufferLayout {
            array_stride: 32,
            step_mode: t::VertexStepMode::Vertex,
            attributes: vec![attr("float32x4", 0, 0), attr("float32x4", 16, 1)],
        }];
        let p_text = pipeline(
            device,
            Pipe {
                layouts: &[l_final, l_font],
                module: m_final,
                vs: "vs_text",
                fs: Some("fs_text"),
                buffers: text_layout,
                depth: None,
                target: Some(&format),
                blend: Some(alpha_blend()),
            },
        )?;
        let (people, people_error) =
            match crate::people_gpu::Gpu::new(device, [l_scene, l_frame], [g_scene, g_frame]) {
                Ok(p) => (Some(p), None),
                Err(why) => (None, Some(why)),
            };
        crate::people::set_ready(people.is_some());
        Ok(Renderer {
            device,
            surface,
            format,
            srgb_encode,
            surface_size: (0, 0),
            scale: 1.0,
            max_pixels: 1_700_000.0,
            bloom_on: true,
            frame_buf,
            static_vb,
            static_verts: (house_mesh.len() / FLOATS) as u32,
            cells: Vec::new(),
            drawn: 0,
            parts: u32::MAX,
            dyn_vb,
            text_buf,
            shadow_view,
            samp_lin,
            l_post,
            l_final,
            g_frame,
            g_scene,
            g_font,
            p_shadow,
            p_scene,
            p_bright,
            p_down,
            p_up,
            p_final,
            p_text,
            sized: None,
            frame_no: 0,
            people,
            people_error,
        })
    }

    pub fn render_size(&self) -> (u32, u32) {
        self.sized.as_ref().map(|s| s.render).unwrap_or((0, 0))
    }

    fn release_sized(&mut self) {
        if let Some(s) = self.sized.take() {
            for (tex, v) in [s.hdr, s.depth] {
                g::release(v);
                let _ = g::destroy_texture(tex);
            }
            for (tex, v) in s.bloom {
                g::release(v);
                let _ = g::destroy_texture(tex);
            }
        }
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
        self.release_sized();
        let px = (w * h) as f32;
        let fit = if px > self.max_pixels {
            (self.max_pixels / px).sqrt()
        } else {
            1.0
        };
        let k = fit * self.scale;
        let rw = ((w as f32 * k) as u32).max(32);
        let rh = ((h as f32 * k) as u32).max(32);
        let all = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::RENDER_ATTACHMENT;
        let mk = |w: u32, h: u32, f: &str| -> R<(u64, u64)> {
            let tex = texture(device, w, h, 1, 1, f, all)?;
            Ok((tex, view(tex, None)?))
        };
        let hdr = mk(rw, rh, HDR)?;
        let depth = mk(rw, rh, DEPTH)?;
        let mut bloom = Vec::new();
        let (mut bw, mut bh) = (rw, rh);
        for _ in 0..BLOOM_LEVELS {
            bw = (bw / 2).max(1);
            bh = (bh / 2).max(1);
            bloom.push(mk(bw, bh, HDR)?);
        }
        let samp = self.samp_lin;
        let post = |v: u64| {
            group(
                device,
                self.l_post,
                &[(0, Res::Samp(samp)), (1, Res::View(v))],
            )
        };
        let g_bright = post(hdr.1)?;
        let mut g_down = Vec::new();
        for i in 1..BLOOM_LEVELS {
            g_down.push(post(bloom[i - 1].1)?);
        }
        let mut g_up = Vec::new();
        for i in (1..BLOOM_LEVELS).rev() {
            g_up.push(post(bloom[i].1)?);
        }
        let g_final = group(
            device,
            self.l_final,
            &[
                (0, Res::Buf(self.frame_buf)),
                (1, Res::Samp(samp)),
                (2, Res::View(hdr.1)),
                (3, Res::View(bloom[0].1)),
            ],
        )?;
        self.sized = Some(Sized {
            render: (rw, rh),
            hdr,
            depth,
            bloom,
            g_bright,
            g_down,
            g_up,
            g_final,
        });
        Ok(())
    }

    fn write_frame(&self, v: &View) -> R<()> {
        let (rw, rh) = self.render_size();
        let light_vp = match v.spots.first() {
            Some(s) if v.torch_shadow => torch_matrix(s.pos, s.dir, s.cos),
            _ => [0.0; 16],
        };
        let mut f: Vec<f32> = Vec::with_capacity(FRAME_BYTES as usize / 4);
        f.extend_from_slice(&v.view_proj);
        f.extend_from_slice(&light_vp);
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
        f.extend_from_slice(&[
            if v.torch_shadow { 1.0 } else { 0.0 },
            v.beam,
            (self.frame_no % 64) as f32,
            v.pulse,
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

    pub fn set_cells(&mut self, cells: Vec<crate::mesh::Cell>) {
        self.cells = cells;
    }

    /// The house's draws for a pass: the runs that pass `keep`, joined
    /// where they follow one another.
    fn house_draws(
        &self,
        keep: &dyn Fn(&crate::mesh::Cell) -> bool,
    ) -> (Vec<t::RenderCommand>, u32) {
        if self.cells.is_empty() {
            return (vec![draw(self.static_verts)], self.static_verts);
        }
        let mut out = Vec::new();
        let mut run: Option<(u32, u32)> = None;
        let mut total = 0;
        for c in &self.cells {
            if !keep(c) {
                continue;
            }
            total += c.count;
            run = match run {
                Some((f, n)) if f + n == c.first => Some((f, n + c.count)),
                Some((f, n)) => {
                    out.push(draw_range(f, n));
                    Some((c.first, c.count))
                }
                None => Some((c.first, c.count)),
            };
        }
        if let Some((f, n)) = run {
            out.push(draw_range(f, n));
        }
        (out, total)
    }

    pub fn draw(&mut self, v: &View, target: u64) -> R<()> {
        self.write_frame(v)?;
        let crowd = crate::people::take();
        if let Some(p) = self.people.as_mut() {
            p.upload(&crowd)?;
        }
        // What of the house can be seen: in front, and nearer than the
        // fog swallows everything.
        let far = 6.0 / v.fog.max(0.02);
        let parts = self.parts;
        let (house_scene, drawn) = self.house_draws(&|c| {
            parts & (1 << c.part) != 0
                && box_dist(c.lo, c.hi, v.eye) < far
                && box_in_view(&v.view_proj, c.lo, c.hi)
        });
        self.drawn = drawn / 3;
        let (house_shadow, _) =
            self.house_draws(&|c| parts & (1 << c.part) != 0 && box_dist(c.lo, c.hi, v.eye) < 18.0);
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
        let run = |desc: t::RenderPassDescriptor, cmds: Vec<t::RenderCommand>| {
            g::encode_render_pass(enc, &desc, &cmds).map_err(e("pass"))
        };
        // 1. The torch's shadows.
        if v.torch_shadow {
            let casters = v.casters.min(dyn_verts) as u32;
            let mut cmds = vec![
                t::RenderCommand::SetPipeline(self.p_shadow),
                set_group(0, self.g_frame),
                set_vb(self.static_vb),
            ];
            cmds.extend(house_shadow);
            if casters > 0 {
                cmds.extend([set_vb(self.dyn_vb), draw(casters)]);
            }
            if let Some(p) = &self.people {
                cmds.extend(p.commands(&crowd, true));
            }
            run(depth_only(self.shadow_view), cmds)?;
        }
        // 2. The house.
        let mut scene = vec![
            t::RenderCommand::SetPipeline(self.p_scene),
            set_group(0, self.g_scene),
            set_vb(self.static_vb),
        ];
        scene.extend(house_scene);
        if dyn_verts > 0 {
            scene.extend([set_vb(self.dyn_vb), draw(dyn_verts as u32)]);
        }
        if let Some(p) = &self.people {
            scene.extend(p.commands(&crowd, false));
        }
        run(
            pass(
                s.hdr.1,
                Some(t::Color {
                    r: 0.004,
                    g: 0.005,
                    b: 0.008,
                    a: 1.0,
                }),
                Some(s.depth.1),
            ),
            scene,
        )?;
        // 3. Bloom, down then up (off: the glow is only cleared).
        run(
            pass(s.bloom[0].1, Some(black), None),
            if self.bloom_on {
                vec![
                    t::RenderCommand::SetPipeline(self.p_bright),
                    set_group(0, s.g_bright),
                    draw(3),
                ]
            } else {
                Vec::new()
            },
        )?;
        for i in (1..BLOOM_LEVELS).filter(|_| self.bloom_on) {
            run(
                pass(s.bloom[i].1, Some(black), None),
                vec![
                    t::RenderCommand::SetPipeline(self.p_down),
                    set_group(0, s.g_down[i - 1]),
                    draw(3),
                ],
            )?;
        }
        for (k, i) in (0..BLOOM_LEVELS - 1)
            .rev()
            .enumerate()
            .filter(|_| self.bloom_on)
        {
            run(
                pass(s.bloom[i].1, None, None),
                vec![
                    t::RenderCommand::SetPipeline(self.p_up),
                    set_group(0, s.g_up[k]),
                    draw(3),
                ],
            )?;
        }
        // 4. Onto the window, and the words.
        let mut fin = vec![
            t::RenderCommand::SetPipeline(self.p_final),
            set_group(0, s.g_final),
            draw(3),
        ];
        if glyph_verts > 0 {
            fin.extend([
                t::RenderCommand::SetPipeline(self.p_text),
                set_group(0, s.g_final),
                set_group(1, self.g_font),
                set_vb(self.text_buf),
                draw(glyph_verts as u32),
            ]);
        }
        run(pass(target, Some(black), None), fin)?;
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

    /// Change the pixel budget; takes effect at once.
    pub fn set_budget(&mut self, px: f32) -> R<()> {
        if (px - self.max_pixels).abs() > 1.0 {
            self.max_pixels = px;
            if self.surface_size.0 > 0 {
                let (w, h) = self.surface_size;
                self.resize(w, h)?;
            }
        }
        Ok(())
    }

    /// Change the drawing scale; takes effect at once.
    pub fn set_scale(&mut self, scale: f32) -> R<()> {
        if (scale - self.scale).abs() > 0.001 {
            self.scale = scale;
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
        let row = (w * 4).div_ceil(256) * 256;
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
            1,
            &self.format,
            t::TextureUsages::RENDER_ATTACHMENT | t::TextureUsages::COPY_SRC,
        )?;
        Ok((tex, view(tex, None)?))
    }
}
