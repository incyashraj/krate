//! A krate:gpu app's frame straight onto a window that is one surface for
//! all of it: Android's (K-1476).
//!
//! The readback path copied every frame from the GPU down to the CPU, through
//! three more full-frame passes on the CPU, and up into the window: on a
//! 1080x2316 phone screen that is ten megabytes a frame touched five times,
//! and a game that watches its frame rate (Hush) answered by drawing at a
//! third of the resolution with its bloom and most of its lights off. Here
//! the frame never leaves the GPU: one draw puts it in the window's own
//! buffer, on the app's own device.
//!
//! The canvas need not start at the top: a whole-window canvas laid out in
//! whole points can sit a row or two down, or be a pixel narrower than the
//! screen. The rows above take its first row and the columns past it its
//! last, as `copy_opaque` does on the CPU path, so the two paths show the
//! same picture.

use crate::shared::app_frames::AppFrame;
use vello::wgpu;

/// Where an app's frame sits in the window, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// The row the frame's first row lands on.
    pub top: u32,
    /// How wide and tall the frame is shown. Equal to the frame's own size
    /// for a canvas drawn at the screen's density, which is a plain copy.
    pub width: u32,
    pub height: u32,
}

const SHADER: &str = r#"
struct Place { origin: vec2<f32>, extent: vec2<f32> };
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> place: Place;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    // Clamp-to-edge does the edges: above the frame is its first row,
    // past it its last column. At one window pixel per frame pixel every
    // sample lands on a texel's centre, so the copy is exact.
    let uv = (at.xy - place.origin) / place.extent;
    let c = textureSampleLevel(src, samp, uv, 0.0);
    return vec4<f32>(c.rgb, 1.0);
}
"#;

/// The draw that puts a frame in a window-sized target. Separate from the
/// surface so it can be checked offscreen.
pub struct FrameBlit {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    place: wgpu::Buffer,
}

impl FrameBlit {
    /// A blit into targets of `format`, which should be a non-sRGB format:
    /// the frame's bytes are already sRGB and go over as they are.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("krate whole-window blit"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("krate whole-window blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("krate whole-window blit"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("krate whole-window blit"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // Linear only matters when the frame is shown at another size than
        // it was drawn; at one to one it samples texel centres.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("krate whole-window blit"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("krate whole-window blit"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            place,
        }
    }

    /// Draw `frame` into `target`, placed at `placed`.
    pub fn encode(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        target: &wgpu::TextureView,
        placed: Placed,
    ) {
        let place: [f32; 4] = [
            0.0,
            placed.top as f32,
            placed.width.max(1) as f32,
            placed.height.max(1) as f32,
        ];
        let bytes: Vec<u8> = place.iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.place, 0, &bytes);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("krate whole-window blit"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(frame),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.place.as_entire_binding(),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("krate whole-window blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A few rows of the frame read back now and then, for what only the CPU
/// can decide: on Android, whether the status bar's icons go dark or light
/// over what the app drew there. Never waited for.
struct RowProbe {
    buffer: wgpu::Buffer,
    rows: usize,
    width: u32,
    padded: u32,
    bgra: bool,
    ready: std::sync::Arc<std::sync::Mutex<Option<bool>>>,
}

/// One frame presented every so many before the next probe starts.
const PROBE_EVERY: u32 = 30;

/// Run `work` with every kind of GPU error caught: a validation, internal
/// or out-of-memory error comes back as `Err` instead of going to the
/// device's uncaptured handler.
fn scoped<T>(device: &wgpu::Device, work: impl FnOnce() -> T) -> Result<T, String> {
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let out = work();
    let errors = [
        pollster::block_on(validation.pop()),
        pollster::block_on(internal.pop()),
        pollster::block_on(memory.pop()),
    ];
    match errors.into_iter().flatten().next() {
        Some(error) => Err(error.to_string()),
        None => Ok(out),
    }
}

/// Whether a device on `backend` may present straight to an Android
/// window. Vulkan only: wgpu's GL backend makes its own EGL surface for the
/// window, which the emulator's GL answered with BadAlloc and wgpu then
/// aborted on; phones that fall back to GL are the ones with the weakest
/// drivers, and the readback path is proven there.
pub fn presents_directly_on_android(backend: wgpu::Backend) -> bool {
    backend == wgpu::Backend::Vulkan
}

/// Presents an app's frames to a whole window on the app's device.
pub struct WholeWindowPresenter {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    /// The view the blit draws into, when the window offers only sRGB
    /// formats: the same bytes under the non-sRGB format.
    view_format: Option<wgpu::TextureFormat>,
    blit: FrameBlit,
    configured: (u32, u32),
    probe: Option<RowProbe>,
    since_probe: u32,
}

impl WholeWindowPresenter {
    /// A presenter for the window behind `target`, on the device `frame`
    /// was drawn with.
    ///
    /// # Safety
    /// `target`'s window must outlive the presenter: drop it when the window
    /// goes (on Android, when the activity is suspended).
    pub unsafe fn new(target: wgpu::SurfaceTargetUnsafe, frame: &AppFrame) -> Result<Self, String> {
        let surface = unsafe { frame.instance.create_surface_unsafe(target) }
            .map_err(|e| format!("surface: {e}"))?;
        if !frame.adapter.is_surface_supported(&surface) {
            return Err("the app's GPU cannot present to this window".to_string());
        }
        let caps = surface.get_capabilities(&frame.adapter);
        let plain = caps.formats.iter().copied().find(|f| {
            matches!(
                f,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            )
        });
        let (format, view_format) = match plain {
            Some(format) => (format, None),
            None => {
                let first = caps
                    .formats
                    .first()
                    .copied()
                    .ok_or_else(|| "the window offers no formats".to_string())?;
                let plain = first.remove_srgb_suffix();
                (first, (plain != first).then_some(plain))
            }
        };
        let blit = FrameBlit::new(&frame.device, view_format.unwrap_or(format));
        Ok(Self {
            surface,
            device: frame.device.clone(),
            queue: frame.queue.clone(),
            format,
            view_format,
            blit,
            configured: (0, 0),
            probe: None,
            since_probe: PROBE_EVERY,
        })
    }

    /// Whether frames from `device` can come here.
    pub fn is_on_device(&self, device: &wgpu::Device) -> bool {
        &self.device == device
    }

    /// Put `frame` on the window, `window` pixels in size, at `placed`.
    /// An error means this window cannot show the app's frames: the caller
    /// goes back to reading them back.
    ///
    /// Nothing here may reach wgpu's fatal handler, which aborts the app: a
    /// surface whose configure failed has no error sink, and acquiring from
    /// it aborts (Android's emulator on GL: EGL answered BadAlloc for the
    /// window, then `get_current_texture` aborted). So every step runs in
    /// error scopes, and a configure that failed is never followed by an
    /// acquire.
    pub fn present(
        &mut self,
        frame: &AppFrame,
        window: (u32, u32),
        placed: Placed,
    ) -> Result<(), String> {
        if window.0 == 0 || window.1 == 0 {
            return Ok(());
        }
        if self.configured != window {
            self.configured = (0, 0);
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                width: window.0,
                height: window.1,
                present_mode: wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Auto,
                view_formats: self.view_format.into_iter().collect(),
            };
            let device = self.device.clone();
            scoped(&device, || self.surface.configure(&device, &config))
                .map_err(|e| format!("configuring the window: {e}"))?;
            self.configured = window;
        }
        let device = self.device.clone();
        scoped(&device, || self.present_configured(frame, placed))?
    }

    fn present_configured(&mut self, frame: &AppFrame, placed: Placed) -> Result<(), String> {
        use wgpu::CurrentSurfaceTexture;
        let shown = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(t) | CurrentSurfaceTexture::Suboptimal(t) => t,
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(()),
            CurrentSurfaceTexture::Validation => {
                return Err("the window refused a frame".to_string());
            }
            _ => {
                // Outdated or lost (a rotation, the window resized): configure
                // again on the next frame.
                self.configured = (0, 0);
                return Ok(());
            }
        };
        let target = shown.texture.create_view(&wgpu::TextureViewDescriptor {
            format: self.view_format,
            ..Default::default()
        });
        let source = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("krate whole-window present"),
            });
        self.blit.encode(
            &self.device,
            &self.queue,
            &mut encoder,
            &source,
            &target,
            placed,
        );
        self.queue.submit([encoder.finish()]);
        shown.present();
        Ok(())
    }

    /// Start reading `rows` of `frame` back, if none is in flight and enough
    /// frames went by since the last. The rows come back from `probed` as
    /// 0x00RRGGBB, `frame`'s width each, one after another.
    pub fn probe_rows(&mut self, frame: &AppFrame, rows: &[u32]) {
        self.since_probe = self.since_probe.saturating_add(1);
        if self.probe.is_some() || self.since_probe < PROBE_EVERY || rows.is_empty() {
            return;
        }
        let texture = &frame.texture;
        if !texture.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            return;
        }
        self.since_probe = 0;
        // Scoped like the present: a probe that fails is skipped, never
        // charged to the app as its own error.
        let device = self.device.clone();
        let probe = scoped(&device, || self.start_probe(texture, rows));
        self.probe = probe.ok().flatten();
    }

    fn start_probe(&self, texture: &wgpu::Texture, rows: &[u32]) -> Option<RowProbe> {
        let (width, height) = (texture.width(), texture.height());
        let padded = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("krate row probe"),
            size: padded as u64 * rows.len() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("krate row probe"),
            });
        for (i, row) in rows.iter().enumerate() {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: (*row).min(height - 1),
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: padded as u64 * i as u64,
                        bytes_per_row: Some(padded),
                        rows_per_image: Some(1),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.queue.submit([encoder.finish()]);
        let ready = std::sync::Arc::new(std::sync::Mutex::new(None));
        {
            let ready = std::sync::Arc::clone(&ready);
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                if let Ok(mut slot) = ready.lock() {
                    *slot = Some(r.is_ok());
                }
            });
        }
        let bgra = matches!(
            texture.format(),
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        Some(RowProbe {
            buffer,
            rows: rows.len(),
            width,
            padded,
            bgra,
            ready,
        })
    }

    /// The rows the last probe read, once they are back; `None` until then.
    pub fn probed(&mut self) -> Option<(Vec<u32>, usize)> {
        let state = {
            let probe = self.probe.as_ref()?;
            let _ = self.device.poll(wgpu::PollType::Poll);
            let state = *probe.ready.lock().ok()?;
            state
        };
        let probe = match state {
            None => return None,
            Some(_) => self.probe.take()?,
        };
        if state != Some(true) {
            return None;
        }
        let mut out = Vec::with_capacity(probe.width as usize * probe.rows);
        {
            let view = probe.buffer.slice(..).get_mapped_range();
            for i in 0..probe.rows {
                let start = i * probe.padded as usize;
                let row = &view[start..start + probe.width as usize * 4];
                out.extend(row.chunks_exact(4).map(|p| {
                    let (r, g, b) = if probe.bgra {
                        (p[2], p[1], p[0])
                    } else {
                        (p[0], p[1], p[2])
                    };
                    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
                }));
            }
        }
        probe.buffer.unmap();
        Some((out, probe.width as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(gpu: &crate::SharedGpu, texture: &wgpu::Texture) -> Vec<u8> {
        let (w, h) = (texture.width(), texture.height());
        let padded = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let view = buffer.slice(..).get_mapped_range();
        let mut out = Vec::new();
        for y in 0..h as usize {
            let start = y * padded as usize;
            out.extend_from_slice(&view[start..start + (w * 4) as usize]);
        }
        out
    }

    /// K-1476 on GL: only a Vulkan device presents straight to an Android
    /// window. On the emulator's GL, EGL refused the window (BadAlloc) and
    /// wgpu aborted the app; GL phones read their frames back as before.
    #[test]
    fn only_vulkan_presents_straight_to_an_android_window() {
        assert!(presents_directly_on_android(wgpu::Backend::Vulkan));
        for other in [
            wgpu::Backend::Gl,
            wgpu::Backend::Noop,
            wgpu::Backend::Metal,
            wgpu::Backend::Dx12,
            wgpu::Backend::BrowserWebGpu,
        ] {
            assert!(
                !presents_directly_on_android(other),
                "{other:?} frames are read back on Android"
            );
        }
    }

    /// A frame lands in the window pixel for pixel, at its row, with the
    /// rows above taking its first row and the column past it its last --
    /// the picture the CPU path's `copy_opaque` makes of the same frame.
    #[test]
    fn a_frame_lands_pixel_for_pixel_with_its_edges_extended() {
        let Some(gpu) = crate::shared_gpu() else {
            eprintln!("skipping: no usable GPU on this machine");
            return;
        };
        let (fw, fh) = (5u32, 4u32);
        let (ww, wh) = (6u32, 6u32);
        let make = |w, h, usage| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            })
        };
        let frame = make(
            fw,
            fh,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let window = make(
            ww,
            wh,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        // Every pixel different, so a half-pixel shift or a blend shows.
        let pixel = |x: u32, y: u32| [(x * 40 + 7) as u8, (y * 50 + 9) as u8, 200, 255];
        let mut bytes = Vec::new();
        for y in 0..fh {
            for x in 0..fw {
                bytes.extend_from_slice(&pixel(x, y));
            }
        }
        gpu.queue.write_texture(
            frame.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(fw * 4),
                rows_per_image: Some(fh),
            },
            wgpu::Extent3d {
                width: fw,
                height: fh,
                depth_or_array_layers: 1,
            },
        );
        let blit = FrameBlit::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        blit.encode(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &frame.create_view(&Default::default()),
            &window.create_view(&Default::default()),
            Placed {
                top: 1,
                width: fw,
                height: fh,
            },
        );
        gpu.queue.submit([encoder.finish()]);
        let out = read(&gpu, &window);
        for y in 0..wh {
            for x in 0..ww {
                let i = ((y * ww + x) * 4) as usize;
                let want = pixel(x.min(fw - 1), y.saturating_sub(1).min(fh - 1));
                assert_eq!(
                    &out[i..i + 4],
                    &want,
                    "window pixel ({x},{y}) should be frame pixel ({},{})",
                    x.min(fw - 1),
                    y.saturating_sub(1).min(fh - 1)
                );
            }
        }
    }
}
