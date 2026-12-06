// The renderer: every texture, pipeline and pass, over krate:gpu.
//
// A frame is: the sky table, two shadow cascades, the main picture (islands,
// trees, rings, glider, sea, sky) into a float target, the clouds at half
// size, clouds laid over the picture, bloom down and up, then exposure, the
// film curve and the words onto the window. About thirty host calls a frame,
// whatever the scene holds: in a browser tab each call costs microseconds.
use crate::font;
use crate::math::*;
use crate::world::*;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use krate::bindings::krate::gpu::types as t;
use krate::gpu::gpu as g;
use krate::prelude::*;

const COMMON: &str = include_str!("shaders/common.wgsl");
const LUTS: &str = include_str!("shaders/luts.wgsl");
const SCENE: &str = include_str!("shaders/scene.wgsl");
const SHADOW: &str = include_str!("shaders/shadow.wgsl");
const POST: &str = include_str!("shaders/post.wgsl");
const FINAL: &str = include_str!("shaders/final.wgsl");

pub const SHADOW_SIZE: u32 = 2048;
const FRAME_BYTES: u64 = 448;
const HDR: &str = "rgba16float";
const DEPTH: &str = "depth32float";
const BLOOM_LEVELS: usize = 5;
const MAX_GLYPHS: usize = 2400;

pub type R<T> = Result<T, String>;

fn e(what: &str) -> impl Fn(t::GpuError) -> String + '_ {
    move |err| format!("{what}: {err:?}")
}

// ---- descriptor helpers ------------------------------------------------------

fn texture(device: u64, w: u32, h: u32, layers: u32, dim: t::TextureDimension, format: &str, usage: t::TextureUsages) -> R<u64> {
    g::create_texture(
        device,
        &t::TextureDescriptor {
            label: None,
            size: t::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: dim,
            format: String::from(format),
            usage,
            view_formats: Vec::new(),
        },
    )
    .map_err(e("texture"))
}

fn view(tex: u64, dim: Option<t::TextureViewDimension>, layer: u32, layers: Option<u32>) -> R<u64> {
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
            base_array_layer: layer,
            array_layer_count: layers,
        },
    )
    .map_err(e("view"))
}

fn whole(tex: u64) -> R<u64> {
    view(tex, None, 0, None)
}

fn sampler(device: u64, filter: t::FilterMode, address: t::AddressMode, compare: Option<t::CompareFunction>) -> R<u64> {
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
            compare,
            anisotropy_clamp: 1,
            border_color: None,
        },
    )
    .map_err(e("sampler"))
}

fn buffer(device: u64, size: u64, usage: t::BufferUsages) -> R<u64> {
    g::create_buffer(device, &t::BufferDescriptor { label: None, size: size.max(16), usage, mapped_at_creation: false }).map_err(e("buffer"))
}

fn upload(device: u64, usage: t::BufferUsages, bytes: &[u8]) -> R<u64> {
    let b = buffer(device, ((bytes.len() as u64 + 3) / 4) * 4, usage | t::BufferUsages::COPY_DST)?;
    g::write_buffer(device, b, 0, bytes).map_err(e("write"))?;
    Ok(b)
}

fn write_tex(device: u64, tex: u64, data: &[u8], row_bytes: u32, w: u32, h: u32, d: u32) -> R<()> {
    g::write_texture(
        device,
        t::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: t::Origin3d { x: 0, y: 0, z: 0 }, aspect: t::TextureAspect::All },
        data,
        t::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_bytes), rows_per_image: Some(h) },
        t::Extent3d { width: w, height: h, depth_or_array_layers: d },
    )
    .map_err(e("write texture"))
}

enum B {
    Uniform,
    Filtering,
    Comparison,
    Tex(t::TextureSampleType, t::TextureViewDimension),
}

fn layout(device: u64, entries: &[(u32, B)]) -> R<u64> {
    let list = entries
        .iter()
        .map(|(binding, b)| t::BindGroupLayoutEntry {
            binding: *binding,
            visibility: t::ShaderStages::VERTEX | t::ShaderStages::FRAGMENT,
            kind: match b {
                B::Uniform => t::BindingType::Buffer(t::BufferBindingLayout { kind: t::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: 0 }),
                B::Filtering => t::BindingType::Sampler(t::SamplerBindingType::Filtering),
                B::Comparison => t::BindingType::Sampler(t::SamplerBindingType::Comparison),
                B::Tex(s, d) => t::BindingType::Texture(t::TextureBindingLayout { sample_type: *s, view_dimension: *d, multisampled: false }),
            },
            count: None,
        })
        .collect();
    g::create_bind_group_layout(device, &t::BindGroupLayoutDescriptor { label: None, entries: list }).map_err(e("bind group layout"))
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
                Res::Buf(b) => t::BindingResource::Buffer(t::BufferBinding { buffer: *b, offset: 0, size: None }),
                Res::Samp(s) => t::BindingResource::Sampler(*s),
                Res::View(v) => t::BindingResource::TextureView(*v),
            },
        })
        .collect();
    g::create_bind_group(device, &t::BindGroupDescriptor { label: None, layout, entries: list }).map_err(e("bind group"))
}

fn module(device: u64, name: &str, code: &str) -> R<u64> {
    let mut full = String::from(COMMON);
    full.push_str(code);
    g::create_shader_module(device, &t::ShaderModuleDescriptor { label: Some(String::from(name)), code: full })
        .map_err(|err| format!("shader {name} line {} column {}: {}", err.line.saturating_sub(COMMON.lines().count() as u32), err.column, err.message))
}

fn stage(module: u64, entry: &str) -> t::ProgrammableStage {
    t::ProgrammableStage { module, entry_point: Some(String::from(entry)), constants: Vec::new() }
}

fn keep() -> t::StencilFaceState {
    t::StencilFaceState { compare: t::CompareFunction::Always, fail_op: t::StencilOperation::Keep, depth_fail_op: t::StencilOperation::Keep, pass_op: t::StencilOperation::Keep }
}

fn depth_state(write: bool, compare: t::CompareFunction, bias: i32, slope: f32) -> t::DepthStencilState {
    t::DepthStencilState {
        format: String::from(DEPTH),
        depth_write_enabled: write,
        depth_compare: compare,
        stencil_front: keep(),
        stencil_back: keep(),
        stencil_read_mask: 0,
        stencil_write_mask: 0,
        depth_bias: bias,
        depth_bias_slope_scale: slope,
        depth_bias_clamp: 0.0,
    }
}

fn attr(format: &str, offset: u64, loc: u32) -> t::VertexAttribute {
    t::VertexAttribute { format: String::from(format), offset, shader_location: loc }
}

/// Mesh vertices: position (w = material) and normal, eight floats.
fn mesh_buffers(instanced: Option<Vec<t::VertexAttribute>>, instance_stride: u64) -> Vec<t::VertexBufferLayout> {
    let mut v = vec![t::VertexBufferLayout {
        array_stride: 32,
        step_mode: t::VertexStepMode::Vertex,
        attributes: vec![attr("float32x4", 0, 0), attr("float32x4", 16, 1)],
    }];
    if let Some(a) = instanced {
        v.push(t::VertexBufferLayout { array_stride: instance_stride, step_mode: t::VertexStepMode::Instance, attributes: a });
    }
    v
}

struct Pipe<'a> {
    layouts: &'a [u64],
    module: u64,
    vs: &'a str,
    fs: Option<&'a str>,
    buffers: Vec<t::VertexBufferLayout>,
    cull: t::CullMode,
    front: t::FrontFace,
    depth: Option<t::DepthStencilState>,
    target: Option<&'a str>,
    blend: Option<t::BlendState>,
}

fn pipeline(device: u64, p: Pipe) -> R<u64> {
    let pl = g::create_pipeline_layout(
        device,
        &t::PipelineLayoutDescriptor { label: None, bind_group_layouts: p.layouts.iter().map(|l| Some(*l)).collect(), immediate_size: 0 },
    )
    .map_err(e("pipeline layout"))?;
    let fragment = match (p.fs, p.target) {
        (Some(fs), Some(fmt)) => Some(t::FragmentState {
            stage: stage(p.module, fs),
            targets: vec![Some(t::ColorTargetState { format: String::from(fmt), blend: p.blend, write_mask: t::ColorWrites::all() })],
        }),
        _ => None,
    };
    let name = String::from(p.vs);
    g::create_render_pipeline(
        device,
        &t::RenderPipelineDescriptor {
            label: Some(name.clone()),
            layout: Some(pl),
            vertex: t::VertexState { stage: stage(p.module, p.vs), buffers: p.buffers },
            primitive: t::PrimitiveState {
                topology: t::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: p.front,
                cull_mode: p.cull,
                unclipped_depth: false,
                polygon_mode: t::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: p.depth,
            multisample: t::MultisampleState { count: 1, mask: u64::MAX, alpha_to_coverage_enabled: false },
            fragment,
            multiview_mask: None,
        },
    )
    .map_err(|err| format!("pipeline {name}: {err:?}"))
}

fn additive() -> t::BlendState {
    let c = t::BlendComponent { src_factor: t::BlendFactor::One, dst_factor: t::BlendFactor::One, operation: t::BlendOperation::Add };
    t::BlendState { color: c, alpha: c }
}

fn alpha_blend() -> t::BlendState {
    t::BlendState {
        color: t::BlendComponent { src_factor: t::BlendFactor::SrcAlpha, dst_factor: t::BlendFactor::OneMinusSrcAlpha, operation: t::BlendOperation::Add },
        alpha: t::BlendComponent { src_factor: t::BlendFactor::One, dst_factor: t::BlendFactor::OneMinusSrcAlpha, operation: t::BlendOperation::Add },
    }
}

fn color_pass(view: u64, clear: Option<t::Color>, depth: Option<(u64, bool)>) -> t::RenderPassDescriptor {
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
        depth_stencil_attachment: depth.map(|(v, keep_it)| t::RenderPassDepthStencilAttachment {
            view: v,
            depth_ops: Some(t::DepthOps { load: t::DepthLoadOp::Clear(0.0), store: if keep_it { t::StoreOp::Store } else { t::StoreOp::Discard } }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }
}

fn depth_pass(view: u64) -> t::RenderPassDescriptor {
    t::RenderPassDescriptor {
        label: None,
        color_attachments: Vec::new(),
        depth_stencil_attachment: Some(t::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(t::DepthOps { load: t::DepthLoadOp::Clear(1.0), store: t::StoreOp::Store }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }
}

fn set_group(index: u32, grp: u64) -> t::RenderCommand {
    t::RenderCommand::SetBindGroup(t::SetBindGroup { index, group: Some(grp), offsets: Vec::new() })
}

fn set_vb(slot: u32, buffer: u64) -> t::RenderCommand {
    t::RenderCommand::SetVertexBuffer(t::SetVertexBuffer { slot, buffer, offset: 0, size: None })
}

fn set_ib(buffer: u64) -> t::RenderCommand {
    t::RenderCommand::SetIndexBuffer(t::SetIndexBuffer { buffer, format: t::IndexFormat::Uint32, offset: 0, size: None })
}

fn draw_indexed(count: u32) -> t::RenderCommand {
    t::RenderCommand::DrawIndexed(t::DrawIndexed { index_count: count, instance_count: 1, first_index: 0, base_vertex: 0, first_instance: 0 })
}

/// Two triangles per cell of an n x n grid, every `step` points.
fn grid_indices(n: u32, step: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut z = 0;
    while z + step < n {
        let mut x = 0;
        while x + step < n {
            let a = z * n + x;
            let b = a + step;
            let c = a + step * n + step;
            let d = a + step * n;
            for i in [a, b, c, a, c, d] {
                out.extend_from_slice(&i.to_le_bytes());
            }
            x += step;
        }
        z += step;
    }
    out
}

fn draw(vertices: u32, instances: u32) -> t::RenderCommand {
    t::RenderCommand::Draw(t::Draw { vertex_count: vertices, instance_count: instances, first_vertex: 0, first_instance: 0 })
}

// ---- meshes ---------------------------------------------------------------------

fn push_tri(out: &mut Vec<f32>, a: V3, b: V3, c: V3, na: V3, nb: V3, nc: V3, mat: f32) {
    for (p, n) in [(a, na), (b, nb), (c, nc)] {
        out.extend_from_slice(&[p.x, p.y, p.z, mat, n.x, n.y, n.z, 0.0]);
    }
}

/// A conifer: three stacked cones on a short trunk, about 9 m tall.
fn tree_mesh() -> Vec<f32> {
    let mut out = Vec::new();
    let sides = 7;
    let tiers = [(1.6, 4.4, 3.2), (4.0, 3.4, 2.4), (6.2, 2.6, 1.5)];
    for (base, height, radius) in tiers {
        let apex = v3(0.0, base + height, 0.0);
        for i in 0..sides {
            let a0 = i as f32 / sides as f32 * core::f32::consts::TAU;
            let a1 = (i + 1) as f32 / sides as f32 * core::f32::consts::TAU;
            let p0 = v3(a0.cos() * radius, base, a0.sin() * radius);
            let p1 = v3(a1.cos() * radius, base, a1.sin() * radius);
            let slope = radius / height;
            let n0 = v3(a0.cos(), slope, a0.sin()).norm();
            let n1 = v3(a1.cos(), slope, a1.sin()).norm();
            let nm = n0.add(n1).norm();
            push_tri(&mut out, p0, apex, p1, n0, nm, n1, 0.0);
            // The underside, so a low sun through the branches still casts.
            push_tri(&mut out, p0, p1, v3(0.0, base + 0.3, 0.0), v3(0.0, -1.0, 0.0), v3(0.0, -1.0, 0.0), v3(0.0, -1.0, 0.0), 0.0);
        }
    }
    let r = 0.35;
    for i in 0..4 {
        let a0 = i as f32 / 4.0 * core::f32::consts::TAU;
        let a1 = (i + 1) as f32 / 4.0 * core::f32::consts::TAU;
        let (c0, s0, c1, s1) = (a0.cos(), a0.sin(), a1.cos(), a1.sin());
        let b0 = v3(c0 * r, -0.5, s0 * r);
        let b1 = v3(c1 * r, -0.5, s1 * r);
        let t0 = v3(c0 * r * 0.7, 2.0, s0 * r * 0.7);
        let t1 = v3(c1 * r * 0.7, 2.0, s1 * r * 0.7);
        let n0 = v3(c0, 0.0, s0);
        let n1 = v3(c1, 0.0, s1);
        push_tri(&mut out, b0, t0, b1, n0, n0, n1, 1.0);
        push_tri(&mut out, b1, t0, t1, n1, n0, n1, 1.0);
    }
    out
}

/// A unit ring in the x-y plane (it faces along z), tube radius 0.07.
fn ring_mesh() -> Vec<f32> {
    let mut out = Vec::new();
    let (major, minor) = (32, 8);
    let tube = 0.07;
    let point = |i: u32, j: u32| -> (V3, V3) {
        let u = i as f32 / major as f32 * core::f32::consts::TAU;
        let v = j as f32 / minor as f32 * core::f32::consts::TAU;
        let centre = v3(u.cos(), u.sin(), 0.0);
        let n = v3(u.cos() * v.cos(), u.sin() * v.cos(), v.sin());
        (centre.add(n.scale(tube)), n)
    };
    for i in 0..major {
        for j in 0..minor {
            let (a, na) = point(i, j);
            let (b, nb) = point(i + 1, j);
            let (c, nc) = point(i + 1, j + 1);
            let (d, nd) = point(i, j + 1);
            push_tri(&mut out, a, b, c, na, nb, nc, 0.0);
            push_tri(&mut out, a, c, d, na, nc, nd, 0.0);
        }
    }
    out
}

/// A hang glider: a swept wing with red tips, a keel, and its pilot.
/// Forward is -z, up is +y; material 0 canvas, 1 stripe, 2 frame.
fn glider_mesh() -> Vec<f32> {
    let mut out = Vec::new();
    let up = v3(0.0, 1.0, 0.0);
    let nose = v3(0.0, 0.15, -2.4);
    let tail = v3(0.0, 0.25, 0.9);
    for side in [-1.0f32, 1.0] {
        let tip = v3(5.2 * side, 0.55, 1.5);
        let mid_lead = nose.lerp(tip, 0.72);
        let mid_trail = tail.lerp(tip, 0.72);
        let n = mid_lead.sub(nose).cross(tail.sub(nose)).norm();
        let n = if n.y < 0.0 { n.scale(-1.0) } else { n };
        // Inner panel, canvas.
        push_tri(&mut out, nose, mid_lead, mid_trail, n, n, n, 0.0);
        push_tri(&mut out, nose, mid_trail, tail, n, n, n, 0.0);
        // Outer panel, the red tip.
        push_tri(&mut out, mid_lead, tip, mid_trail, n, n, n, 1.0);
        let _ = up;
    }
    // Keel and the A-frame: thin dark boxes.
    let bar = |out: &mut Vec<f32>, a: V3, b: V3, w: f32| {
        let d = b.sub(a).norm();
        let side = d.cross(v3(0.0, 1.0, 0.0)).norm().scale(w);
        let lift = d.cross(side).norm().scale(w);
        for (s, l) in [(side, lift), (lift, side.scale(-1.0)), (side.scale(-1.0), lift.scale(-1.0)), (lift.scale(-1.0), side)] {
            let n = s.norm();
            let a0 = a.add(s).add(l);
            let a1 = a.add(s).sub(l);
            let b0 = b.add(s).add(l);
            let b1 = b.add(s).sub(l);
            push_tri(out, a0, b0, b1, n, n, n, 2.0);
            push_tri(out, a0, b1, a1, n, n, n, 2.0);
        }
    };
    bar(&mut out, v3(0.0, 0.1, -2.2), v3(0.0, 0.2, 1.0), 0.05);
    bar(&mut out, v3(0.0, 0.1, -0.3), v3(-0.6, -1.3, -0.5), 0.03);
    bar(&mut out, v3(0.0, 0.1, -0.3), v3(0.6, -1.3, -0.5), 0.03);
    bar(&mut out, v3(-0.6, -1.3, -0.5), v3(0.6, -1.3, -0.5), 0.03);
    // The pilot, lying prone under the wing.
    bar(&mut out, v3(0.0, -0.95, -0.9), v3(0.0, -0.95, 0.6), 0.2);
    out
}

// ---- the renderer ------------------------------------------------------------------

struct SizeDependent {
    render: (u32, u32),
    cloud: (u32, u32),
    hdr: (u64, u64),
    depth: (u64, u64),
    clouds: (u64, u64),
    hdr_c: (u64, u64),
    bloom: Vec<(u64, u64, (u32, u32))>,
    g_depth: u64,
    g_composite: u64,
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
    pub render_scale: f32,
    pub max_pixels: f32,
    terrain_n: u32,
    terrain_ib: (u64, u32),
    terrain_ib_coarse: (u64, u32),
    pub clouds_on: bool,
    pub shadows_on: bool,
    tree_count: u32,
    tree_verts: u32,
    ring_verts: u32,
    glider_verts: u32,
    frame_buf: u64,
    cascade_buf: [u64; 2],
    ring_buf: u64,
    text_buf: u64,
    tree_vb: u64,
    tree_ib: u64,
    ring_vb: u64,
    glider_vb: u64,
    trans_view: u64,
    sky_lut: (u64, u64),
    shadow_views: [u64; 2],
    samp_lin: u64,
    l_depth: u64,
    l_post: u64,
    l_final: u64,
    g_frame: u64,
    g_lut: u64,
    g_scene: u64,
    g_shadow: [u64; 2],
    g_text: u64,
    p_trans: u64,
    p_sky_lut: u64,
    p_terrain: u64,
    p_tree: u64,
    p_ring: u64,
    p_glider: u64,
    p_water: u64,
    p_sky: u64,
    p_clouds: u64,
    p_sh_terrain: u64,
    p_sh_tree: u64,
    p_sh_glider: u64,
    p_composite: u64,
    p_down: u64,
    p_up: u64,
    p_final: u64,
    p_text: u64,
    sized: Option<SizeDependent>,
    trans_done: bool,
    pub frame_no: u32,
}

/// What one frame shows, filled by the game.
pub struct View {
    pub eye: V3,
    pub at: V3,
    pub up: V3,
    pub sun: V3,
    pub time: f32,
    pub exposure: f32,
    pub cloud_cover: f32,
    pub wind: (f32, f32),
    pub model: Mat,
    pub focus: V3,
    pub rings: Vec<(V3, f32, f32)>,
    pub ring_flash: f32,
    pub crash_fade: f32,
    pub text: Vec<f32>,
}

pub fn open_device() -> R<(u64, u64)> {
    let adapter = g::request_adapter(t::AdapterOptions { power_preference: t::PowerPreference::HighPerformance, force_fallback_adapter: false, compatible_surface: None })
        .map_err(|err| format!("adapter: {err:?}"))?;
    let device = g::request_device(adapter, &t::DeviceDescriptor { label: Some(String::from("long light")), required_features: Vec::new(), required_limits: Vec::new() })
        .map_err(|err| format!("device: {err:?}"))?;
    Ok((adapter, device))
}

impl Renderer {
    /// `surface`: the window's canvas, or none for an offscreen check run
    /// (then `format` is the target the final pass draws into).
    pub fn new(device: u64, surface: Option<(u64, String)>, offscreen_format: &str, terrain: &Terrain, trees: &[f32], noise_size: u32, noise: &[u8], weather: &[u8], weather_size: u32) -> R<Renderer> {
        let (surface, format) = match surface {
            Some((s, f)) => (Some(s), f),
            None => (None, String::from(offscreen_format)),
        };
        let srgb_encode = !format.ends_with("-srgb");
        let all = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::RENDER_ATTACHMENT;
        let sampled = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::COPY_DST;
        use t::TextureDimension as Dim;
        use t::TextureSampleType as St;
        use t::TextureViewDimension as Vd;

        // Fixed textures.
        let trans = texture(device, 256, 64, 1, Dim::D2, HDR, all)?;
        let trans_view = whole(trans)?;
        let sky = texture(device, 200, 120, 1, Dim::D2, HDR, all)?;
        let sky_lut = (sky, whole(sky)?);
        let n = terrain.n as u32;
        let heights = texture(device, n, n, 1, Dim::D2, "r32float", sampled)?;
        write_tex(device, heights, &bytes_of(&terrain.heights), n * 4, n, n, 1)?;
        let heights_view = whole(heights)?;
        let normals = texture(device, n, n, 1, Dim::D2, "rgba8unorm", sampled)?;
        write_tex(device, normals, &terrain.normals, n * 4, n, n, 1)?;
        let normals_view = whole(normals)?;
        let shadow = texture(device, SHADOW_SIZE, SHADOW_SIZE, 2, Dim::D2, DEPTH, all)?;
        let shadow_array = view(shadow, Some(Vd::D2Array), 0, Some(2))?;
        let shadow_views = [view(shadow, Some(Vd::D2), 0, Some(1))?, view(shadow, Some(Vd::D2), 1, Some(1))?];
        let wtex = texture(device, weather_size, weather_size, 1, Dim::D2, "rgba8unorm", sampled)?;
        write_tex(device, wtex, weather, weather_size * 4, weather_size, weather_size, 1)?;
        let weather_view = whole(wtex)?;
        let ntex = texture(device, noise_size, noise_size, noise_size, Dim::D3, "rgba8unorm", sampled)?;
        write_tex(device, ntex, noise, noise_size * 4, noise_size, noise_size, noise_size)?;
        let noise_view = view(ntex, Some(Vd::D3), 0, None)?;
        let font_tex = texture(device, font::CELL_W * font::GLYPHS, font::CELL_H, 1, Dim::D2, "r8unorm", sampled)?;
        write_tex(device, font_tex, &font::atlas(), font::CELL_W * font::GLYPHS, font::CELL_W * font::GLYPHS, font::CELL_H, 1)?;
        let font_view = whole(font_tex)?;

        let samp_lin = sampler(device, t::FilterMode::Linear, t::AddressMode::ClampToEdge, None)?;
        let samp_wrap = sampler(device, t::FilterMode::Linear, t::AddressMode::Repeat, None)?;
        let samp_cmp = sampler(device, t::FilterMode::Linear, t::AddressMode::ClampToEdge, Some(t::CompareFunction::LessEqual))?;
        let samp_near = sampler(device, t::FilterMode::Nearest, t::AddressMode::ClampToEdge, None)?;

        let u = t::BufferUsages::UNIFORM | t::BufferUsages::COPY_DST;
        let frame_buf = buffer(device, FRAME_BYTES, u)?;
        let cascade_buf = [buffer(device, 64, u)?, buffer(device, 64, u)?];
        let vb = t::BufferUsages::VERTEX | t::BufferUsages::COPY_DST;
        let ring_buf = buffer(device, (RINGS_AHEAD * 32) as u64, vb)?;
        let text_buf = buffer(device, (MAX_GLYPHS * 6 * 32) as u64, vb)?;
        let fine = grid_indices(n, 1);
        let coarse = grid_indices(n, 2);
        let terrain_ib = (upload(device, t::BufferUsages::INDEX, &fine)?, (fine.len() / 4) as u32);
        let terrain_ib_coarse = (upload(device, t::BufferUsages::INDEX, &coarse)?, (coarse.len() / 4) as u32);
        let tree = tree_mesh();
        let tree_vb = upload(device, t::BufferUsages::VERTEX, &bytes_of(&tree))?;
        let tree_ib = upload(device, t::BufferUsages::VERTEX, &bytes_of(if trees.is_empty() { &[0.0; 4] } else { trees }))?;
        let ring = ring_mesh();
        let ring_vb = upload(device, t::BufferUsages::VERTEX, &bytes_of(&ring))?;
        let glider = glider_mesh();
        let glider_vb = upload(device, t::BufferUsages::VERTEX, &bytes_of(&glider))?;

        // Layouts.
        let l_frame = layout(device, &[(0, B::Uniform)])?;
        let l_lut = layout(device, &[(0, B::Uniform), (1, B::Filtering), (2, B::Tex(St::Float(true), Vd::D2))])?;
        let l_scene = layout(
            device,
            &[
                (0, B::Uniform),
                (1, B::Filtering),
                (2, B::Filtering),
                (3, B::Tex(St::Float(true), Vd::D2)),
                (4, B::Tex(St::Float(true), Vd::D2)),
                (5, B::Tex(St::Float(false), Vd::D2)),
                (6, B::Tex(St::Float(true), Vd::D2)),
                (7, B::Tex(St::Depth, Vd::D2Array)),
                (8, B::Comparison),
                (9, B::Tex(St::Float(true), Vd::D2)),
                (10, B::Tex(St::Float(true), Vd::D3)),
            ],
        )?;
        let l_shadow = layout(device, &[(0, B::Uniform), (1, B::Uniform), (2, B::Tex(St::Float(false), Vd::D2))])?;
        let l_depth = layout(device, &[(0, B::Tex(St::Depth, Vd::D2))])?;
        let l_post = layout(device, &[(0, B::Filtering), (1, B::Tex(St::Float(true), Vd::D2)), (2, B::Tex(St::Float(true), Vd::D2))])?;
        let l_final = layout(device, &[(0, B::Uniform), (1, B::Filtering), (2, B::Tex(St::Float(true), Vd::D2)), (3, B::Tex(St::Float(true), Vd::D2))])?;
        let l_text = layout(device, &[(0, B::Filtering), (1, B::Tex(St::Float(true), Vd::D2))])?;

        // Groups that never change.
        let g_frame = group(device, l_frame, &[(0, Res::Buf(frame_buf))])?;
        let g_lut = group(device, l_lut, &[(0, Res::Buf(frame_buf)), (1, Res::Samp(samp_lin)), (2, Res::View(trans_view))])?;
        let g_scene = group(
            device,
            l_scene,
            &[
                (0, Res::Buf(frame_buf)),
                (1, Res::Samp(samp_lin)),
                (2, Res::Samp(samp_wrap)),
                (3, Res::View(trans_view)),
                (4, Res::View(sky_lut.1)),
                (5, Res::View(heights_view)),
                (6, Res::View(normals_view)),
                (7, Res::View(shadow_array)),
                (8, Res::Samp(samp_cmp)),
                (9, Res::View(weather_view)),
                (10, Res::View(noise_view)),
            ],
        )?;
        let g_shadow = [
            group(device, l_shadow, &[(0, Res::Buf(frame_buf)), (1, Res::Buf(cascade_buf[0])), (2, Res::View(heights_view))])?,
            group(device, l_shadow, &[(0, Res::Buf(frame_buf)), (1, Res::Buf(cascade_buf[1])), (2, Res::View(heights_view))])?,
        ];
        let g_text = group(device, l_text, &[(0, Res::Samp(samp_near)), (1, Res::View(font_view))])?;

        // Shaders.
        let m_luts = module(device, "luts", LUTS)?;
        let m_scene = module(device, "scene", SCENE)?;
        let m_shadow = module(device, "shadow", SHADOW)?;
        let m_post = module(device, "post", POST)?;
        let m_final = module(device, "final", FINAL)?;

        let none = t::CullMode::None;
        let ccw = t::FrontFace::Ccw;
        let full = |layouts: &[u64], m: u64, vs: &'static str, fs: &'static str, target: &str, blend: Option<t::BlendState>| -> R<u64> {
            pipeline(device, Pipe { layouts, module: m, vs, fs: Some(fs), buffers: Vec::new(), cull: t::CullMode::None, front: t::FrontFace::Ccw, depth: None, target: Some(target), blend })
        };
        let p_trans = full(&[l_frame], m_luts, "vs_full", "fs_transmittance", HDR, None)?;
        let p_sky_lut = full(&[l_lut], m_luts, "vs_full", "fs_skyview", HDR, None)?;
        let scene_depth = || Some(depth_state(true, t::CompareFunction::Greater, 0, 0.0));
        let p_terrain = pipeline(
            device,
            Pipe { layouts: &[l_scene], module: m_scene, vs: "vs_terrain", fs: Some("fs_terrain"), buffers: Vec::new(), cull: t::CullMode::Back, front: t::FrontFace::Cw, depth: scene_depth(), target: Some(HDR), blend: None },
        )?;
        let tree_inst = || Some(vec![attr("float32x4", 0, 2)]);
        let p_tree = pipeline(
            device,
            Pipe { layouts: &[l_scene], module: m_scene, vs: "vs_tree", fs: Some("fs_tree"), buffers: mesh_buffers(tree_inst(), 16), cull: none, front: ccw, depth: scene_depth(), target: Some(HDR), blend: None },
        )?;
        let p_ring = pipeline(
            device,
            Pipe {
                layouts: &[l_scene],
                module: m_scene,
                vs: "vs_ring",
                fs: Some("fs_ring"),
                buffers: mesh_buffers(Some(vec![attr("float32x4", 0, 2), attr("float32x4", 16, 3)]), 32),
                cull: none,
                front: ccw,
                depth: scene_depth(),
                target: Some(HDR),
                blend: None,
            },
        )?;
        let p_glider = pipeline(
            device,
            Pipe { layouts: &[l_scene], module: m_scene, vs: "vs_glider", fs: Some("fs_glider"), buffers: mesh_buffers(None, 0), cull: none, front: ccw, depth: scene_depth(), target: Some(HDR), blend: None },
        )?;
        let p_water = pipeline(
            device,
            Pipe { layouts: &[l_scene], module: m_scene, vs: "vs_water", fs: Some("fs_water"), buffers: Vec::new(), cull: none, front: ccw, depth: scene_depth(), target: Some(HDR), blend: None },
        )?;
        let p_sky = pipeline(
            device,
            Pipe {
                layouts: &[l_scene],
                module: m_scene,
                vs: "vs_sky",
                fs: Some("fs_sky"),
                buffers: Vec::new(),
                cull: none,
                front: ccw,
                depth: Some(depth_state(false, t::CompareFunction::GreaterEqual, 0, 0.0)),
                target: Some(HDR),
                blend: None,
            },
        )?;
        let p_clouds = full(&[l_scene, l_depth], m_scene, "vs_full", "fs_clouds", HDR, None)?;
        let sh_depth = || Some(depth_state(true, t::CompareFunction::LessEqual, 2, 1.5));
        let p_sh_terrain = pipeline(device, Pipe { layouts: &[l_shadow], module: m_shadow, vs: "vs_shadow_terrain", fs: None, buffers: Vec::new(), cull: none, front: ccw, depth: sh_depth(), target: None, blend: None })?;
        let p_sh_tree = pipeline(device, Pipe { layouts: &[l_shadow], module: m_shadow, vs: "vs_shadow_tree", fs: None, buffers: mesh_buffers(tree_inst(), 16), cull: none, front: ccw, depth: sh_depth(), target: None, blend: None })?;
        let p_sh_glider = pipeline(device, Pipe { layouts: &[l_shadow], module: m_shadow, vs: "vs_shadow_glider", fs: None, buffers: mesh_buffers(None, 0), cull: none, front: ccw, depth: sh_depth(), target: None, blend: None })?;
        let p_composite = full(&[l_post], m_post, "vs_full", "fs_composite", HDR, None)?;
        let p_down = full(&[l_post], m_post, "vs_full", "fs_down", HDR, None)?;
        let p_up = full(&[l_post], m_post, "vs_full", "fs_up", HDR, Some(additive()))?;
        let p_final = full(&[l_final], m_final, "vs_final", "fs_final", &format, None)?;
        let p_text = pipeline(
            device,
            Pipe {
                layouts: &[l_final, l_text],
                module: m_final,
                vs: "vs_text",
                fs: Some("fs_text"),
                buffers: vec![t::VertexBufferLayout { array_stride: 32, step_mode: t::VertexStepMode::Vertex, attributes: vec![attr("float32x4", 0, 0), attr("float32x4", 16, 1)] }],
                cull: none,
                front: ccw,
                depth: None,
                target: Some(&format),
                blend: Some(alpha_blend()),
            },
        )?;

        Ok(Renderer {
            device,
            surface,
            format,
            srgb_encode,
            surface_size: (0, 0),
            render_scale: 1.0,
            max_pixels: 2_100_000.0,
            terrain_n: n,
            terrain_ib,
            terrain_ib_coarse,
            clouds_on: true,
            shadows_on: true,
            tree_count: (trees.len() / 4) as u32,
            tree_verts: (tree.len() / 8) as u32,
            ring_verts: (ring.len() / 8) as u32,
            glider_verts: (glider.len() / 8) as u32,
            frame_buf,
            cascade_buf,
            ring_buf,
            text_buf,
            tree_vb,
            tree_ib,
            ring_vb,
            glider_vb,
            trans_view,
            sky_lut,
            shadow_views,
            samp_lin,
            l_depth,
            l_post,
            l_final,
            g_frame,
            g_lut,
            g_scene,
            g_shadow,
            g_text,
            p_trans,
            p_sky_lut,
            p_terrain,
            p_tree,
            p_ring,
            p_glider,
            p_water,
            p_sky,
            p_clouds,
            p_sh_terrain,
            p_sh_tree,
            p_sh_glider,
            p_composite,
            p_down,
            p_up,
            p_final,
            p_text,
            sized: None,
            trans_done: false,
            frame_no: 0,
        })
    }

    pub fn render_size(&self) -> (u32, u32) {
        self.sized.as_ref().map(|s| s.render).unwrap_or((0, 0))
    }

    fn release_sized(&mut self) {
        if let Some(s) = self.sized.take() {
            for (tex, v) in [s.hdr, s.depth, s.clouds, s.hdr_c] {
                g::release(v);
                let _ = g::destroy_texture(tex);
            }
            for (tex, v, _) in s.bloom {
                g::release(v);
                let _ = g::destroy_texture(tex);
            }
        }
    }

    /// Make the targets that follow the window's size.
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
        let scale = if px > self.max_pixels { (self.max_pixels / px).sqrt() } else { 1.0 } * self.render_scale;
        let rw = ((w as f32 * scale) as u32).max(16);
        let rh = ((h as f32 * scale) as u32).max(16);
        let cw = (rw / 2).max(8);
        let ch = (rh / 2).max(8);
        let all = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::RENDER_ATTACHMENT;
        let mk = |w: u32, h: u32, f: &str| -> R<(u64, u64)> {
            let tex = texture(device, w, h, 1, t::TextureDimension::D2, f, all)?;
            Ok((tex, whole(tex)?))
        };
        let hdr = mk(rw, rh, HDR)?;
        let depth = mk(rw, rh, DEPTH)?;
        let clouds = mk(cw, ch, HDR)?;
        let hdr_c = mk(rw, rh, HDR)?;
        let mut bloom = Vec::new();
        let (mut bw, mut bh) = (rw, rh);
        for _ in 0..BLOOM_LEVELS {
            bw = (bw / 2).max(1);
            bh = (bh / 2).max(1);
            let (tex, v) = mk(bw, bh, HDR)?;
            bloom.push((tex, v, (bw, bh)));
        }
        let samp = self.samp_lin;
        let post = |a: u64, b: u64| group(device, self.l_post, &[(0, Res::Samp(samp)), (1, Res::View(a)), (2, Res::View(b))]);
        let g_depth = group(device, self.l_depth, &[(0, Res::View(depth.1))])?;
        let g_composite = post(hdr.1, clouds.1)?;
        let mut g_down = vec![post(hdr_c.1, hdr_c.1)?];
        for i in 1..BLOOM_LEVELS {
            g_down.push(post(bloom[i - 1].1, bloom[i - 1].1)?);
        }
        let mut g_up = Vec::new();
        for i in (1..BLOOM_LEVELS).rev() {
            g_up.push(post(bloom[i].1, bloom[i].1)?);
        }
        let g_final = group(device, self.l_final, &[(0, Res::Buf(self.frame_buf)), (1, Res::Samp(samp)), (2, Res::View(hdr_c.1)), (3, Res::View(bloom[0].1))])?;
        self.sized = Some(SizeDependent { render: (rw, rh), cloud: (cw, ch), hdr, depth, clouds, hdr_c, bloom, g_depth, g_composite, g_down, g_up, g_final });
        Ok(())
    }

    fn cascade(&self, sun: V3, centre: V3, half: f32, reach: f32) -> Mat {
        let up = if sun.y.abs() > 0.98 { v3(0.0, 0.0, 1.0) } else { v3(0.0, 1.0, 0.0) };
        let light = look_at(sun.scale(10000.0), v3(0.0, 0.0, 0.0), up);
        // Snap the box to whole shadow texels so edges do not crawl.
        let c = mul(&light, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, centre.x, centre.y, centre.z, 1.0]);
        let texel = 2.0 * half / SHADOW_SIZE as f32;
        let cx = (c[12] / texel).round() * texel;
        let cy = (c[13] / texel).round() * texel;
        let depth = -c[14];
        mul(&ortho(cx - half, cx + half, cy - half, cy + half, depth - reach, depth + reach), &light)
    }

    /// Fill the frame's uniforms. Returns the matrices for the HUD to use.
    fn write_frame(&self, v: &View) -> R<()> {
        let (rw, rh) = self.render_size();
        let (cw, ch) = self.sized.as_ref().map(|s| s.cloud).unwrap_or((1, 1));
        let aspect = self.surface_size.0 as f32 / self.surface_size.1.max(1) as f32;
        let proj = perspective_reversed(1.05, aspect, 0.3);
        let view_m = look_at(v.eye, v.at, v.up);
        let vp = mul(&proj, &view_m);
        let inv = invert(&vp);
        let s0 = self.cascade(v.sun, v.focus, 140.0, 1500.0);
        let fwd = v.at.sub(v.eye);
        let flat = v3(fwd.x, 0.0, fwd.z).norm();
        let s1 = self.cascade(v.sun, v.eye.add(flat.scale(1600.0)), 2300.0, 5000.0);
        let mut f: Vec<f32> = Vec::with_capacity(112);
        push_mat(&mut f, &vp);
        push_mat(&mut f, &inv);
        push_mat(&mut f, &s0);
        push_mat(&mut f, &s1);
        push_mat(&mut f, &v.model);
        f.extend_from_slice(&[v.eye.x, v.eye.y, v.eye.z, v.time]);
        f.extend_from_slice(&[v.sun.x, v.sun.y, v.sun.z, 1.0]);
        f.extend_from_slice(&[v.exposure, if self.srgb_encode { 1.0 } else { 0.0 }, self.frame_no as f32, v.cloud_cover]);
        f.extend_from_slice(&[950.0, 2300.0, v.wind.0, v.wind.1]);
        let next = v.rings.first().map(|r| r.0).unwrap_or(v3(0.0, -1000.0, 0.0));
        f.extend_from_slice(&[next.x, next.y, next.z, v.ring_flash]);
        f.extend_from_slice(&[v.crash_fade, WORLD, self.terrain_n as f32, 140.0]);
        let sign = if self.shadows_on { 1.0 } else { -1.0 };
        f.extend_from_slice(&[rw as f32 * sign, rh as f32, cw as f32, ch as f32]);
        g::write_buffer(self.device, self.frame_buf, 0, &bytes_of(&f)).map_err(e("frame"))?;
        g::write_buffer(self.device, self.cascade_buf[0], 0, &bytes_of(&s0)).map_err(e("cascade"))?;
        g::write_buffer(self.device, self.cascade_buf[1], 0, &bytes_of(&s1)).map_err(e("cascade"))?;
        let mut rings = Vec::with_capacity(RINGS_AHEAD * 8);
        for (i, (p, yaw, glow)) in v.rings.iter().take(RINGS_AHEAD).enumerate() {
            let _ = i;
            rings.extend_from_slice(&[p.x, p.y, p.z, *yaw, RING_RADIUS, *glow, 0.0, 0.0]);
        }
        if !rings.is_empty() {
            g::write_buffer(self.device, self.ring_buf, 0, &bytes_of(&rings)).map_err(e("rings"))?;
        }
        Ok(())
    }

    /// Draw one frame into `target` (the window's texture, or an offscreen
    /// one in a check run). Returns false when the window has no frame.
    pub fn draw(&mut self, v: &View, target_view: u64) -> R<()> {
        self.write_frame(v)?;
        let glyph_verts = (v.text.len() / 8).min(MAX_GLYPHS * 6) as u32;
        if glyph_verts > 0 {
            g::write_buffer(self.device, self.text_buf, 0, &bytes_of(&v.text[..glyph_verts as usize * 8])).map_err(e("text"))?;
        }
        let s = self.sized.as_ref().ok_or_else(|| String::from("not sized"))?;
        let enc = g::create_command_encoder(self.device, None).map_err(e("encoder"))?;
        let black = t::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let enc_pass = |desc: t::RenderPassDescriptor, cmds: Vec<t::RenderCommand>| g::encode_render_pass(enc, &desc, &cmds).map_err(e("pass"));
        if !self.trans_done {
            enc_pass(color_pass(self.trans_view, Some(black), None), vec![t::RenderCommand::SetPipeline(self.p_trans), set_group(0, self.g_frame), draw(3, 1)])?;
            self.trans_done = true;
        }
        enc_pass(color_pass(self.sky_lut.1, Some(black), None), vec![t::RenderCommand::SetPipeline(self.p_sky_lut), set_group(0, self.g_lut), draw(3, 1)])?;
        let ring_count = v.rings.len().min(RINGS_AHEAD) as u32;
        for c in 0..2 {
            let mut cmds = vec![
                t::RenderCommand::SetPipeline(self.p_sh_terrain),
                set_group(0, self.g_shadow[c]),
                set_ib(if c == 0 { self.terrain_ib.0 } else { self.terrain_ib_coarse.0 }),
                draw_indexed(if c == 0 { self.terrain_ib.1 } else { self.terrain_ib_coarse.1 }),
                t::RenderCommand::SetPipeline(self.p_sh_tree),
                set_vb(0, self.tree_vb),
                set_vb(1, self.tree_ib),
                draw(self.tree_verts, self.tree_count),
                t::RenderCommand::SetPipeline(self.p_sh_glider),
                set_vb(0, self.glider_vb),
                draw(self.glider_verts, 1),
            ];
            if self.tree_count == 0 {
                cmds.drain(4..8);
            }
            enc_pass(depth_pass(self.shadow_views[c]), cmds)?;
        }
        let mut main = vec![
            t::RenderCommand::SetPipeline(self.p_terrain),
            set_group(0, self.g_scene),
            set_ib(self.terrain_ib.0),
            draw_indexed(self.terrain_ib.1),
            t::RenderCommand::SetPipeline(self.p_glider),
            set_vb(0, self.glider_vb),
            draw(self.glider_verts, 1),
        ];
        if self.tree_count > 0 {
            main.extend([t::RenderCommand::SetPipeline(self.p_tree), set_vb(0, self.tree_vb), set_vb(1, self.tree_ib), draw(self.tree_verts, self.tree_count)]);
        }
        if ring_count > 0 {
            main.extend([t::RenderCommand::SetPipeline(self.p_ring), set_vb(0, self.ring_vb), set_vb(1, self.ring_buf), draw(self.ring_verts, ring_count)]);
        }
        main.extend([t::RenderCommand::SetPipeline(self.p_water), draw(6, 1), t::RenderCommand::SetPipeline(self.p_sky), draw(3, 1)]);
        enc_pass(color_pass(s.hdr.1, Some(black), Some((s.depth.1, true))), main)?;
        let clear = t::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let cloud_cmds = if self.clouds_on {
            vec![t::RenderCommand::SetPipeline(self.p_clouds), set_group(0, self.g_scene), set_group(1, s.g_depth), draw(3, 1)]
        } else {
            Vec::new()
        };
        enc_pass(color_pass(s.clouds.1, Some(clear), None), cloud_cmds)?;
        enc_pass(color_pass(s.hdr_c.1, Some(black), None), vec![t::RenderCommand::SetPipeline(self.p_composite), set_group(0, s.g_composite), draw(3, 1)])?;
        for i in 0..BLOOM_LEVELS {
            enc_pass(color_pass(s.bloom[i].1, Some(black), None), vec![t::RenderCommand::SetPipeline(self.p_down), set_group(0, s.g_down[i]), draw(3, 1)])?;
        }
        for (k, i) in (0..BLOOM_LEVELS - 1).rev().enumerate() {
            enc_pass(color_pass(s.bloom[i].1, None, None), vec![t::RenderCommand::SetPipeline(self.p_up), set_group(0, s.g_up[k]), draw(3, 1)])?;
        }
        let mut fin = vec![t::RenderCommand::SetPipeline(self.p_final), set_group(0, s.g_final), draw(3, 1)];
        if glyph_verts > 0 {
            fin.extend([t::RenderCommand::SetPipeline(self.p_text), set_group(0, s.g_final), set_group(1, self.g_text), set_vb(0, self.text_buf), draw(glyph_verts, 1)]);
        }
        enc_pass(color_pass(target_view, Some(black), None), fin)?;
        let commands = g::finish_encoder(enc, None).map_err(e("finish"))?;
        g::submit(self.device, &[commands]).map_err(e("submit"))?;
        self.frame_no = self.frame_no.wrapping_add(1);
        Ok(())
    }

    /// Follow the window's size. Call before laying out the words, so the
    /// very first frame already has them in the right place.
    pub fn prepare(&mut self) -> R<bool> {
        let Some(surface) = self.surface else { return Ok(false) };
        let size = g::surface_pixel_size(surface).map_err(e("surface size"))?;
        if size.0 == 0 || size.1 == 0 {
            return Ok(false);
        }
        if size != self.surface_size || self.sized.is_none() {
            self.resize(size.0, size.1)?;
        }
        Ok(true)
    }

    /// One frame onto the window. Ok(false): no frame this time (minimised).
    pub fn present(&mut self, v: &View) -> R<bool> {
        let Some(surface) = self.surface else { return Ok(false) };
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
        let target = whole(frame.texture)?;
        self.draw(v, target)?;
        g::present(surface).map_err(e("present"))?;
        g::release(target);
        if frame.suboptimal {
            self.surface_size = (0, 0);
        }
        Ok(true)
    }

    /// Read the centre of an offscreen frame back: mean colour, for checks.
    pub fn read_back(&self, tex: u64, w: u32, h: u32) -> R<[f32; 3]> {
        let row = ((w * 4 + 255) / 256) * 256;
        let size = (row * h) as u64;
        let buf = buffer(self.device, size, t::BufferUsages::COPY_DST | t::BufferUsages::MAP_READ)?;
        let enc = g::create_command_encoder(self.device, None).map_err(e("encoder"))?;
        g::copy_texture_to_buffer(
            enc,
            t::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: t::Origin3d { x: 0, y: 0, z: 0 }, aspect: t::TextureAspect::All },
            t::TexelCopyBufferInfo { buffer: buf, layout: t::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            t::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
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
        let tex = texture(self.device, w, h, 1, t::TextureDimension::D2, &self.format, t::TextureUsages::RENDER_ATTACHMENT | t::TextureUsages::COPY_SRC)?;
        Ok((tex, whole(tex)?))
    }
}
