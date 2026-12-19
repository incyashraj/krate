// The modelled people on the GPU: every body, head of hair, pair of eyes
// and brows in one vertex buffer and one index buffer, skinned in the
// vertex shader from 67 bones a person (people.rs poses them), and lit by
// the house's own fragment shader. A frame costs one buffer write for all
// of them; each person is a bind group and a few indexed draws inside the
// house's own passes, so the torch's shadow falls from them too.
use crate::people::{self, Inst, BONES, GPU_STRIDE, SLOTS};
use crate::render::{attr, buffer, depth_state, pipeline, sampler, texture, view, Pipe, R};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use krate::bindings::krate::gpu::types as t;
use krate::gpu::gpu as g;
use krate::prelude::*;

const SCENE: &str = include_str!("shaders/scene.wgsl");
const PEOPLE: &str = include_str!("shaders/people.wgsl");
const HDR: &str = "rgba16float";
/// One person's uniform block: the bones, the colours, the look, rounded
/// up to the 256 bytes a uniform offset must sit on.
const SLOT_BYTES: u64 = ((BONES * 48 + 8 * 16 + 2 * 16) as u64).div_ceil(256) * 256;
const TEX: u32 = 512;

pub struct Gpu {
    device: u64,
    p_scene: u64,
    p_shadow: u64,
    g_scene: u64,
    /// The torch's shadow pass has only the frame (it writes the shadow).
    g_frame: u64,
    vb: u64,
    ib: u64,
    ubuf: u64,
    groups: Vec<u64>,
    /// (first index, index count, base vertex) of each part.
    parts: Vec<(u32, u32, i32)>,
    /// How many were drawn last frame.
    drawn: usize,
}

/// The house's fragment shader, made to read a person's colour from
/// people_albedo: renamed, and its one texture read swapped. If the house
/// shader changes so that either is not found, people are drawn the old way
/// rather than wrongly.
pub fn shader_source() -> R<String> {
    let read = "textureSample(tex, samp, in.uv, in.layer).rgb";
    if !SCENE.contains("fn fs_scene(in: VsOut)") || SCENE.matches(read).count() != 1 {
        return Err(String::from("people: scene.wgsl changed shape"));
    }
    let lit = SCENE
        .replace("fn fs_scene(in: VsOut)", "fn fs_people(in: VsOut)")
        .replace(read, "people_albedo(in)");
    Ok(format!("{lit}\n{PEOPLE}"))
}

fn mips(w: u32, rgba: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![rgba.to_vec()];
    let mut s = w;
    while s > 1 {
        let prev = out.last().unwrap();
        let n = s / 2;
        let mut next = vec![0u8; (n * n * 4) as usize];
        for y in 0..n {
            for x in 0..n {
                for c in 0..4 {
                    let at = |xx: u32, yy: u32| prev[((yy * s + xx) * 4 + c) as usize] as u32;
                    let v = at(2 * x, 2 * y)
                        + at(2 * x + 1, 2 * y)
                        + at(2 * x, 2 * y + 1)
                        + at(2 * x + 1, 2 * y + 1);
                    next[((y * n + x) * 4 + c) as usize] = (v / 4) as u8;
                }
            }
        }
        out.push(next);
        s = n;
    }
    out
}

/// A layer of any size, stretched to TEX by TEX (bilinear).
fn fit(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    if w == TEX && h == TEX {
        return rgba.to_vec();
    }
    let mut out = vec![0u8; (TEX * TEX * 4) as usize];
    for y in 0..TEX {
        for x in 0..TEX {
            let fx = (x as f32 + 0.5) * w as f32 / TEX as f32 - 0.5;
            let fy = (y as f32 + 0.5) * h as f32 / TEX as f32 - 0.5;
            let x0 = (fx.floor().max(0.0) as u32).min(w - 1);
            let y0 = (fy.floor().max(0.0) as u32).min(h - 1);
            let x1 = (x0 + 1).min(w - 1);
            let y1 = (y0 + 1).min(h - 1);
            let kx = (fx - x0 as f32).clamp(0.0, 1.0);
            let ky = (fy - y0 as f32).clamp(0.0, 1.0);
            for c in 0..4 {
                let p = |xx: u32, yy: u32| rgba[((yy * w + xx) * 4 + c) as usize] as f32;
                let v = (p(x0, y0) * (1.0 - kx) + p(x1, y0) * kx) * (1.0 - ky)
                    + (p(x0, y1) * (1.0 - kx) + p(x1, y1) * kx) * ky;
                out[((y * TEX + x) * 4 + c) as usize] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

impl Gpu {
    pub fn new(device: u64, l: [u64; 2], grp: [u64; 2]) -> R<Gpu> {
        let ([l_scene, l_frame], [g_scene, g_frame]) = (l, grp);
        let rig = people::rig().ok_or_else(|| String::from("people: no model"))?;
        let src = shader_source()?;
        let module = g::create_shader_module(
            device,
            &t::ShaderModuleDescriptor {
                label: Some(String::from("people")),
                code: src,
            },
        )
        .map_err(|err| {
            format!(
                "shader people line {} column {}: {}",
                err.line, err.column, err.message
            )
        })?;
        // The people's own texture: two skins, two hair cards, an eye.
        let layers = rig.textures.len() as u32;
        let levels = TEX.ilog2() + 1;
        let sampled = t::TextureUsages::TEXTURE_BINDING | t::TextureUsages::COPY_DST;
        let tex = texture(device, TEX, TEX, layers, levels, "rgba8unorm", sampled)?;
        let mut per_level: Vec<Vec<u8>> = vec![Vec::new(); levels as usize];
        for (w, h, rgba) in rig.textures.iter() {
            for (k, lv) in mips(TEX, &fit(*w, *h, rgba)).into_iter().enumerate() {
                per_level[k].extend_from_slice(&lv);
            }
        }
        for (k, data) in per_level.iter().enumerate() {
            let s = (TEX >> k).max(1);
            crate::render::write_layers(device, tex, k as u32, data, s, s, layers, 4)?;
        }
        // Read once: the pixels are on the GPU now.
        rig.textures = Vec::new();
        let tex_view = view(tex, Some(t::TextureViewDimension::D2Array))?;
        let samp = sampler(
            device,
            t::FilterMode::Linear,
            t::FilterMode::Linear,
            t::AddressMode::Repeat,
            None,
            4,
        )?;
        let vis = t::ShaderStages::VERTEX | t::ShaderStages::FRAGMENT;
        let l_person = g::create_bind_group_layout(
            device,
            &t::BindGroupLayoutDescriptor {
                label: None,
                entries: vec![
                    t::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: vis,
                        kind: t::BindingType::Buffer(t::BufferBindingLayout {
                            kind: t::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: 0,
                        }),
                        count: None,
                    },
                    t::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: vis,
                        kind: t::BindingType::Texture(t::TextureBindingLayout {
                            sample_type: t::TextureSampleType::Float(true),
                            view_dimension: t::TextureViewDimension::D2Array,
                            multisampled: false,
                        }),
                        count: None,
                    },
                    t::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: vis,
                        kind: t::BindingType::Sampler(t::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        )
        .map_err(|err| format!("people layout: {err:?}"))?;
        let ubuf = buffer(
            device,
            SLOT_BYTES * SLOTS as u64,
            t::BufferUsages::UNIFORM | t::BufferUsages::COPY_DST,
        )?;
        let mut groups = Vec::new();
        for i in 0..SLOTS {
            let grp = g::create_bind_group(
                device,
                &t::BindGroupDescriptor {
                    label: None,
                    layout: l_person,
                    entries: vec![
                        t::BindGroupEntry {
                            binding: 0,
                            resource: t::BindingResource::Buffer(t::BufferBinding {
                                buffer: ubuf,
                                offset: i as u64 * SLOT_BYTES,
                                size: Some(SLOT_BYTES),
                            }),
                        },
                        t::BindGroupEntry {
                            binding: 1,
                            resource: t::BindingResource::TextureView(tex_view),
                        },
                        t::BindGroupEntry {
                            binding: 2,
                            resource: t::BindingResource::Sampler(samp),
                        },
                    ],
                },
            )
            .map_err(|err| format!("people group: {err:?}"))?;
            groups.push(grp);
        }
        let vb = buffer(
            device,
            rig.vertices.len() as u64,
            t::BufferUsages::VERTEX | t::BufferUsages::COPY_DST,
        )?;
        g::write_buffer(device, vb, 0, &rig.vertices)
            .map_err(|err| format!("people vertices: {err:?}"))?;
        let mut ix = Vec::with_capacity(rig.indices.len() * 2 + 2);
        for i in rig.indices.iter() {
            ix.extend_from_slice(&i.to_le_bytes());
        }
        while ix.len() % 4 != 0 {
            ix.push(0);
        }
        let ib = buffer(
            device,
            ix.len() as u64,
            t::BufferUsages::INDEX | t::BufferUsages::COPY_DST,
        )?;
        g::write_buffer(device, ib, 0, &ix).map_err(|err| format!("people indices: {err:?}"))?;
        let layout = || {
            vec![t::VertexBufferLayout {
                array_stride: GPU_STRIDE as u64,
                step_mode: t::VertexStepMode::Vertex,
                attributes: vec![
                    attr("float32x3", 0, 0),
                    attr("float32x2", 12, 1),
                    attr("snorm8x4", 20, 2),
                    attr("uint8x4", 24, 3),
                    attr("uint8x4", 28, 4),
                    attr("unorm8x4", 32, 5),
                ],
            }]
        };
        let p_scene = pipeline(
            device,
            Pipe {
                layouts: &[l_scene, l_person],
                module,
                vs: "vs_people",
                fs: Some("fs_people"),
                buffers: layout(),
                depth: Some(depth_state(0, 0.0)),
                target: Some(HDR),
                blend: None,
            },
        )?;
        let p_shadow = pipeline(
            device,
            Pipe {
                layouts: &[l_frame, l_person],
                module,
                vs: "vs_people_shadow",
                fs: None,
                buffers: layout(),
                depth: Some(depth_state(-2, -1.5)),
                target: None,
                blend: None,
            },
        )?;
        let parts = rig
            .parts
            .iter()
            .map(|p| (p.first_index, p.indices, p.base_vertex))
            .collect();
        Ok(Gpu {
            device,
            p_scene,
            p_shadow,
            g_scene,
            g_frame,
            vb,
            ib,
            ubuf,
            groups,
            parts,
            drawn: 0,
        })
    }

    /// Everyone posed this frame, into the uniform buffer in one write.
    pub fn upload(&mut self, crowd: &[Inst]) -> R<()> {
        let n = crowd.len().min(SLOTS);
        self.drawn = n;
        if n == 0 {
            return Ok(());
        }
        let mut bytes: Vec<u8> = Vec::with_capacity(n * SLOT_BYTES as usize);
        for p in crowd.iter().take(n) {
            let start = bytes.len();
            let mut f = |v: f32| bytes.extend_from_slice(&v.to_le_bytes());
            for b in p.bones.iter() {
                for row in b.0.iter() {
                    for v in row {
                        f(*v);
                    }
                }
            }
            for c in p.colours.iter() {
                for v in c {
                    f(*v);
                }
            }
            for v in p.look.iter().chain(p.extra.iter()) {
                f(*v);
            }
            bytes.resize(start + SLOT_BYTES as usize, 0);
        }
        g::write_buffer(self.device, self.ubuf, 0, &bytes).map_err(|err| format!("people: {err:?}"))
    }

    /// The draws for everyone uploaded, inside the house's pass (or the
    /// torch's shadow pass).
    pub fn commands(&self, crowd: &[Inst], shadow: bool) -> Vec<t::RenderCommand> {
        let n = self.drawn.min(crowd.len());
        if n == 0 {
            return Vec::new();
        }
        let mut c = vec![
            t::RenderCommand::SetPipeline(if shadow { self.p_shadow } else { self.p_scene }),
            t::RenderCommand::SetBindGroup(t::SetBindGroup {
                index: 0,
                group: Some(if shadow { self.g_frame } else { self.g_scene }),
                offsets: Vec::new(),
            }),
            t::RenderCommand::SetVertexBuffer(t::SetVertexBuffer {
                slot: 0,
                buffer: self.vb,
                offset: 0,
                size: None,
            }),
            t::RenderCommand::SetIndexBuffer(t::SetIndexBuffer {
                buffer: self.ib,
                format: t::IndexFormat::Uint16,
                offset: 0,
                size: None,
            }),
        ];
        for (i, p) in crowd.iter().take(n).enumerate() {
            c.push(t::RenderCommand::SetBindGroup(t::SetBindGroup {
                index: 1,
                group: Some(self.groups[i]),
                offsets: Vec::new(),
            }));
            for &part in p.parts.iter() {
                // Eyes and brows cast no shadow worth drawing.
                let Some(&(first, count, base)) = self.parts.get(part as usize) else {
                    continue;
                };
                if shadow && count < 3000 {
                    continue;
                }
                c.push(t::RenderCommand::DrawIndexed(t::DrawIndexed {
                    index_count: count,
                    instance_count: 1,
                    first_index: first,
                    base_vertex: base,
                    first_instance: 0,
                }));
            }
        }
        c
    }
}
