//! `krate:gfx/scene3d` in a tab.
//!
//! The scene is the desktop GPU backend's own `krate_scene3d_frame::Frame`:
//! the same camera basis, culling, `place` transform, vertex layout,
//! lighting rules and opaque-then-blended order. What differs is only where
//! the vertices go. On a computer wgpu draws them; in a tab the page's
//! WebGPU does, with the same two shaders (`SCENE_WGSL`, `SHADOW_WGSL`),
//! on a canvas laid UNDER the window's frame. The frame leaves the scene's
//! widget transparent (a hole, `paint_placements_with_holes`), so the 3D
//! shows through it and a HUD placed above the scene stays on top, as an
//! Overlay promises.
//!
//! A scene is sized to its widget at the tab's pixel density, up to the GPU
//! backend's `MAX_EDGE`, and follows the widget when the tab resizes.

use std::collections::BTreeMap;

use krate_adapter_common::ui::{WidgetId, WidgetKind, WindowId};
use krate_scene3d_frame::{Frame, Lighting, Vertex, MAX_EDGE};
use serde_json::{json, Value};

use crate::web_ui::WebUi;

fn invalid_target() -> Value {
    json!({ "tag": "invalid-target" })
}
fn unsupported(words: impl Into<String>) -> Value {
    json!({ "tag": "unsupported", "val": words.into() })
}

/// One bound scene.
struct Scene {
    window: WindowId,
    widget: WidgetId,
    frame: Frame,
    /// The last presented frame's vertices, read by the page from here.
    verts: Vec<Vertex>,
    blend_from: usize,
    /// Where the widget was at the last present, logical pixels.
    rect: (f32, f32, f32, f32),
    /// Textures uploaded and not yet handed to the page, by handle.
    textures: BTreeMap<u64, Vec<u8>>,
}

/// Every scene the app bound.
pub struct Scenes {
    scenes: BTreeMap<u64, Scene>,
    next: u64,
    /// Where the worker writes a call's vertices before a `*_scratch` call,
    /// so the commonest calls cross into this module with numbers only.
    ///
    /// Measured on drift: 2,610 `place` calls a frame cost 2.1 us each when
    /// every list crossed as its own wasm-bindgen slice (an allocation, a
    /// copy and a free per list, four lists a call), 5.5 ms of a frame.
    scratch: Vec<f32>,
    /// Canvases a `krate:gpu` surface draws under (gpu.js): holes in the
    /// frame like a scene's, kept by the surface rather than by a scene.
    surfaces: std::collections::BTreeSet<(WindowId, WidgetId)>,
}

impl Default for Scenes {
    fn default() -> Self {
        Self {
            scenes: BTreeMap::new(),
            next: 1,
            scratch: Vec::new(),
            surfaces: std::collections::BTreeSet::new(),
        }
    }
}

impl Scenes {
    /// The widgets in `window` a scene draws under.
    pub fn holes(&self, window: WindowId) -> Vec<WidgetId> {
        self.scenes
            .values()
            .filter(|s| s.window == window)
            .map(|s| s.widget)
            .chain(
                self.surfaces
                    .iter()
                    .filter(|(w, _)| *w == window)
                    .map(|(_, g)| *g),
            )
            .collect()
    }

    pub fn forget_window(&mut self, window: WindowId) {
        self.scenes.retain(|_, s| s.window != window);
        self.surfaces.retain(|(w, _)| *w != window);
    }

    fn get(&mut self, scene: u64) -> Result<&mut Scene, Value> {
        self.scenes.get_mut(&scene).ok_or_else(invalid_target)
    }

    fn frame(&mut self, scene: u64) -> Result<&mut Frame, Value> {
        self.get(scene).map(|s| &mut s.frame)
    }
}

/// A logical size at `scale`, in device pixels no larger than `MAX_EDGE`
/// on either side, keeping its shape.
pub fn device_size(width: f32, height: f32, scale: f32) -> (u32, u32) {
    let (w, h) = ((width * scale).max(1.0), (height * scale).max(1.0));
    let shrink = (MAX_EDGE as f32 / w.max(h)).min(1.0);
    (
        ((w * shrink).round() as u32).clamp(1, MAX_EDGE),
        ((h * shrink).round() as u32).clamp(1, MAX_EDGE),
    )
}

fn three(values: &[f32]) -> [f32; 3] {
    [values[0], values[1], values[2]]
}

fn tint(c: &[f32]) -> [f32; 4] {
    let v = |i: usize| c.get(i).copied().unwrap_or(0.0);
    [v(0), v(1), v(2), v(3)]
}

impl WebUi {
    /// Where `widget` is in `window`, logical pixels, if it is a canvas.
    fn scene_rect(
        &self,
        window: WindowId,
        widget: WidgetId,
    ) -> Result<(f32, f32, f32, f32), Value> {
        let tree = self.tree_of(window).ok_or_else(invalid_target)?;
        match tree.node(widget) {
            Some(node) if node.kind == WidgetKind::Canvas => {}
            // The desktop's own refusal: a scene binds to a canvas widget.
            Some(_) | None => return Err(invalid_target()),
        }
        let (tree, layout) = self.layout_of(window).ok_or_else(invalid_target)?;
        let rect =
            krate_layout::absolute_rect(&tree, &layout, widget).ok_or_else(invalid_target)?;
        Ok((rect.x, rect.y, rect.width, rect.height))
    }

    /// Where canvas `widget` is in `window`, logical pixels: what a
    /// `krate:gpu` surface is placed and sized by. `None` for anything that
    /// is not a canvas of a live window.
    pub fn canvas_rect_of(&self, window: u64, widget: u64) -> Option<(f32, f32, f32, f32)> {
        let window = self.window_id_of(window).ok()?;
        let widget = WidgetId::new(widget).ok()?;
        self.scene_rect(window, widget).ok()
    }

    /// Make canvas `widget` a hole in its window's frame (`on`), or paint
    /// it again: a `krate:gpu` surface draws under it. False when it is not
    /// a canvas of a live window.
    pub fn surface_hole(&mut self, window: u64, widget: u64, on: bool) -> bool {
        let (Ok(window), Ok(widget)) = (self.window_id_of(window), WidgetId::new(widget)) else {
            return false;
        };
        if on && self.scene_rect(window, widget).is_err() {
            return false;
        }
        let changed = if on {
            self.scenes.surfaces.insert((window, widget))
        } else {
            self.scenes.surfaces.remove(&(window, widget))
        };
        if changed {
            self.repaint_whole(window);
        }
        true
    }

    /// `scene3d.bind`.
    pub fn scene_bind(&mut self, window: u64, widget: u64) -> Result<u64, Value> {
        let window = self.window_id_of(window).map_err(|_| invalid_target())?;
        let widget = WidgetId::new(widget).map_err(|_| invalid_target())?;
        let rect = self.scene_rect(window, widget)?;
        let (w, h) = device_size(rect.2, rect.3, self.scale());
        let frame = Frame::new(w, h).ok_or_else(|| {
            unsupported(format!(
                "a 3D surface must be between 1x1 and {MAX_EDGE}x{MAX_EDGE}"
            ))
        })?;
        let id = self.scenes.next;
        self.scenes.next += 1;
        self.scenes.scenes.insert(
            id,
            Scene {
                window,
                widget,
                frame,
                verts: Vec::new(),
                blend_from: 0,
                rect,
                textures: BTreeMap::new(),
            },
        );
        // The hole changes the frame without changing a placement.
        self.repaint_whole(window);
        Ok(id)
    }

    pub fn scene_clear(&mut self, scene: u64, sky: [f32; 4]) -> Result<(), Value> {
        self.scenes.frame(scene)?.clear(sky);
        Ok(())
    }

    pub fn scene_camera(
        &mut self,
        scene: u64,
        eye: &[f32],
        look_at: &[f32],
        fov: f32,
    ) -> Result<(), Value> {
        if eye.len() != 3 || look_at.len() != 3 {
            return Err(unsupported(
                "camera takes three floats for eye and three for look-at",
            ));
        }
        self.scenes
            .frame(scene)?
            .set_camera(three(eye), three(look_at), fov);
        Ok(())
    }

    pub fn scene_light(&mut self, scene: u64, direction: &[f32]) -> Result<(), Value> {
        if direction.len() != 3 {
            return Err(unsupported("light takes three floats"));
        }
        self.scenes.frame(scene)?.set_light(three(direction));
        Ok(())
    }

    pub fn scene_triangles(&mut self, scene: u64, v: &[f32], c: &[f32]) -> Result<(), Value> {
        self.scenes.frame(scene)?.triangles(v, tint(c));
        Ok(())
    }

    pub fn scene_place(
        &mut self,
        scene: u64,
        v: &[f32],
        translate: &[f32],
        rotate: &[f32],
        scale: f32,
        c: &[f32],
    ) -> Result<(), Value> {
        if translate.len() != 3 || rotate.len() != 3 {
            return Err(unsupported(
                "place takes three floats for translate and three for rotate",
            ));
        }
        self.scenes
            .frame(scene)?
            .place(v, three(translate), three(rotate), scale, tint(c));
        Ok(())
    }

    /// Room for `len` floats of vertices, for the worker to write into.
    pub fn scene_scratch(&mut self, len: usize) -> *mut f32 {
        self.scenes.scratch.resize(len, 0.0);
        self.scenes.scratch.as_mut_ptr()
    }

    /// `place`, with the vertices already in the scratch (`scene_scratch`).
    pub fn scene_place_scratch(
        &mut self,
        scene: u64,
        translate: [f32; 3],
        rotate: [f32; 3],
        scale: f32,
        c: [f32; 4],
    ) -> Result<(), Value> {
        let v = core::mem::take(&mut self.scenes.scratch);
        let done = self
            .scenes
            .frame(scene)
            .map(|f| f.place(&v, translate, rotate, scale, c));
        self.scenes.scratch = v;
        done
    }

    /// `triangles`, with the vertices already in the scratch.
    pub fn scene_triangles_scratch(&mut self, scene: u64, c: [f32; 4]) -> Result<(), Value> {
        let v = core::mem::take(&mut self.scenes.scratch);
        let done = self.scenes.frame(scene).map(|f| f.triangles(&v, c));
        self.scenes.scratch = v;
        done
    }

    pub fn scene_upload(
        &mut self,
        scene: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<u64, Value> {
        let s = self.scenes.get(scene)?;
        let (handle, pixels) = s
            .frame
            .upload_texture(width, height, rgba)
            .map_err(unsupported)?;
        s.textures.insert(handle, pixels);
        Ok(handle)
    }

    /// The pixels of texture `handle`, scaled into its layer, once: the page
    /// uploads them and the module lets them go.
    pub fn scene_take_texture(&mut self, scene: u64, handle: u64) -> Option<Vec<u8>> {
        self.scenes.get(scene).ok()?.textures.remove(&handle)
    }

    pub fn scene_textured(
        &mut self,
        scene: u64,
        v: &[f32],
        uv: &[f32],
        texture: u64,
        c: &[f32],
    ) -> Result<(), Value> {
        self.scenes.frame(scene)?.textured(v, uv, texture, tint(c));
        Ok(())
    }

    pub fn scene_smooth(
        &mut self,
        scene: u64,
        v: &[f32],
        n: &[f32],
        uv: &[f32],
        texture: u64,
        c: &[f32],
    ) -> Result<(), Value> {
        self.scenes.frame(scene)?.smooth(v, n, uv, texture, tint(c));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn scene_normal_mapped(
        &mut self,
        scene: u64,
        v: &[f32],
        n: &[f32],
        t: &[f32],
        uv: &[f32],
        texture: u64,
        normal_texture: u64,
        c: &[f32],
    ) -> Result<(), Value> {
        self.scenes
            .frame(scene)?
            .normal_mapped(v, n, t, uv, texture, normal_texture, tint(c));
        Ok(())
    }

    pub fn scene_unlit(
        &mut self,
        scene: u64,
        v: &[f32],
        uv: &[f32],
        texture: u64,
        c: &[f32],
    ) -> Result<(), Value> {
        self.scenes.frame(scene)?.unlit(v, uv, texture, tint(c));
        Ok(())
    }

    pub fn scene_cull(&mut self, scene: u64, enabled: bool) -> Result<(), Value> {
        self.scenes.frame(scene)?.set_cull_back_faces(enabled);
        Ok(())
    }

    /// `scene3d.set-lighting`, mapped as the desktop host maps it
    /// (crates/runtime/src/phase3_gui_host.rs): `ambient` is both floors, an
    /// empty fill direction is no fill light.
    #[allow(clippy::too_many_arguments)]
    pub fn scene_lighting(
        &mut self,
        scene: u64,
        ambient: f32,
        specular: f32,
        shininess: f32,
        fog_density: f32,
        fog_color: &[f32],
        fill_direction: &[f32],
        fill_color: &[f32],
        shadow_radius: f32,
        shadow_softness: f32,
        exposure: f32,
    ) -> Result<(), Value> {
        if !fill_direction.is_empty() && fill_direction.len() != 3 {
            return Err(unsupported(
                "a fill light takes three floats for its direction, or none at all",
            ));
        }
        let rgb = |c: &[f32]| {
            let c = tint(c);
            [c[0], c[1], c[2]]
        };
        let fill = (fill_direction.len() == 3).then(|| (three(fill_direction), rgb(fill_color)));
        self.scenes.frame(scene)?.set_lighting(Lighting {
            ambient_flat: ambient,
            ambient_smooth: ambient,
            specular,
            shininess,
            fog_density,
            fog_color: rgb(fog_color),
            fill,
            shadow_radius,
            shadow_softness,
            exposure,
        });
        Ok(())
    }

    /// `scene3d.present`: fit the scene to its widget as it is now, and
    /// make this frame's vertices ready for the page.
    pub fn scene_present(&mut self, scene: u64) -> Result<(), Value> {
        let (window, widget) = {
            let s = self.scenes.get(scene)?;
            (s.window, s.widget)
        };
        let rect = self.scene_rect(window, widget)?;
        let (w, h) = device_size(rect.2, rect.3, self.scale());
        let s = self.scenes.get(scene)?;
        if s.frame.size() != (w, h) {
            s.frame.set_size(w, h);
        }
        s.rect = rect;
        s.blend_from = s.frame.finish(&mut s.verts);
        Ok(())
    }

    /// The presented frame, for the page: the widget's rect (logical
    /// pixels), the device size, the vertex count and where the blended
    /// ones start, the clear colour, then the uniform block's 60 floats.
    pub fn scene_frame(&mut self, scene: u64) -> Vec<f32> {
        let Ok(s) = self.scenes.get(scene) else {
            return Vec::new();
        };
        let (w, h) = s.frame.size();
        let mut out = vec![
            s.rect.0,
            s.rect.1,
            s.rect.2,
            s.rect.3,
            w as f32,
            h as f32,
            s.verts.len() as f32,
            s.blend_from as f32,
        ];
        out.extend_from_slice(&s.frame.clear_colour());
        out.extend_from_slice(s.frame.uniform().as_floats());
        out
    }

    /// The presented vertices, as bytes in the module's memory.
    pub fn scene_vertices(&mut self, scene: u64) -> (*const u8, usize) {
        match self.scenes.get(scene) {
            Ok(s) => (
                s.verts.as_ptr().cast::<u8>(),
                s.verts.len() * core::mem::size_of::<Vertex>(),
            ),
            Err(_) => (core::ptr::null(), 0),
        }
    }

    /// The window and widget a scene draws into.
    pub fn scene_target(&mut self, scene: u64) -> Option<(u64, u64)> {
        let s = self.scenes.get(scene).ok()?;
        Some((s.window.get(), s.widget.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_never_outgrows_the_gpu_cap_and_keeps_its_shape() {
        assert_eq!(device_size(400.0, 300.0, 2.0), (800, 600));
        // A 4K-wide phone landscape at 3x would be 7680 wide: shrunk to fit.
        let (w, h) = device_size(2560.0, 1440.0, 3.0);
        assert_eq!(w, MAX_EDGE);
        assert!((w as f32 / h as f32 - 2560.0 / 1440.0).abs() < 0.01);
        assert_eq!(device_size(0.0, 0.0, 2.0), (1, 1));
    }

    fn race_window(ui: &mut WebUi) -> u64 {
        let win = ui.create_window("Race", 320, 200, (320, 200)).unwrap();
        ui.show_window(win).unwrap();
        let node = |id: u64, parent: Option<u64>, kind: &str| {
            let mut v = json!({ "id": id.to_string(), "kind": kind, "label": "go",
                "style": { "grow": 1.0, "padding": 0.0 } });
            if let Some(p) = parent {
                v["parent"] = Value::String(p.to_string());
            }
            v.to_string()
        };
        ui.set_root(win, &node(1, None, "overlay")).unwrap();
        ui.upsert(win, &node(2, Some(1), "canvas")).unwrap();
        ui.upsert(win, &node(3, Some(1), "button")).unwrap();
        win
    }

    #[test]
    fn a_scene_binds_to_a_canvas_and_hands_the_page_a_finished_frame() {
        let mut ui = WebUi::new(2.0, false);
        let win = race_window(&mut ui);
        assert_eq!(
            ui.scene_bind(win, 3).unwrap_err(),
            invalid_target(),
            "a button is not a canvas"
        );
        assert_eq!(ui.scene_bind(win, 99).unwrap_err(), invalid_target());
        let s = ui.scene_bind(win, 2).unwrap();
        // The desktop host's refusals, word for word.
        assert!(ui.scene_camera(s, &[0.0, 0.0], &[0.0; 3], 60.0).is_err());
        assert!(ui
            .scene_place(s, &[], &[0.0; 3], &[0.0], 1.0, &[1.0; 4])
            .is_err());
        assert!(ui
            .scene_lighting(
                s,
                0.3,
                0.0,
                32.0,
                0.0,
                &[0.0; 3],
                &[1.0, 0.0],
                &[1.0; 3],
                0.0,
                1.0,
                0.0
            )
            .is_err());
        ui.scene_camera(s, &[0.0, 0.0, 5.0], &[0.0; 3], 60.0)
            .unwrap();
        ui.scene_clear(s, [0.1, 0.2, 0.3, 1.0]).unwrap();
        // One triangle facing the camera, one behind it (dropped, as on desktop).
        ui.scene_triangles(
            s,
            &[-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0],
            &[1.0, 0.0, 0.0, 1.0],
        )
        .unwrap();
        ui.scene_triangles(
            s,
            &[-1.0, -1.0, 9.0, 1.0, -1.0, 9.0, 0.0, 1.0, 9.0],
            &[1.0; 4],
        )
        .unwrap();
        ui.scene_present(s).unwrap();
        let f = ui.scene_frame(s);
        assert_eq!(f.len(), 12 + 60);
        assert_eq!(
            &f[0..4],
            &[0.0, 0.0, 320.0, 200.0],
            "the widget's rect, logical"
        );
        assert_eq!(&f[4..6], &[640.0, 400.0], "drawn at the tab's density");
        assert_eq!(f[6], 3.0, "one triangle survived");
        assert_eq!(&f[8..12], &[0.1, 0.2, 0.3, 1.0]);
        let (ptr, len) = ui.scene_vertices(s);
        assert!(!ptr.is_null());
        assert_eq!(len, 3 * core::mem::size_of::<Vertex>());
        assert_eq!(
            ui.scenes.holes(ui.window_id_of(win).unwrap()),
            vec![WidgetId::new(2).unwrap()]
        );
    }

    #[test]
    fn a_call_through_the_scratch_is_the_call_with_a_list() {
        let tri = [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0];
        let frames: Vec<Vec<f32>> = [false, true]
            .into_iter()
            .map(|scratch| {
                let mut ui = WebUi::new(1.0, false);
                let win = race_window(&mut ui);
                let s = ui.scene_bind(win, 2).unwrap();
                ui.scene_camera(s, &[0.0, 0.0, 5.0], &[0.0; 3], 60.0)
                    .unwrap();
                if scratch {
                    let ptr = ui.scene_scratch(tri.len());
                    // SAFETY: `scene_scratch` made room for `tri.len()` floats.
                    unsafe { core::ptr::copy_nonoverlapping(tri.as_ptr(), ptr, tri.len()) };
                    ui.scene_place_scratch(s, [0.5, 0.0, 0.0], [0.0, 0.0, 30.0], 1.0, [1.0; 4])
                        .unwrap();
                    ui.scene_scratch(tri.len());
                    unsafe { core::ptr::copy_nonoverlapping(tri.as_ptr(), ptr, tri.len()) };
                    ui.scene_triangles_scratch(s, [0.0, 1.0, 0.0, 1.0]).unwrap();
                    assert!(ui
                        .scene_place_scratch(99, [0.0; 3], [0.0; 3], 1.0, [1.0; 4])
                        .is_err());
                } else {
                    ui.scene_place(s, &tri, &[0.5, 0.0, 0.0], &[0.0, 0.0, 30.0], 1.0, &[1.0; 4])
                        .unwrap();
                    ui.scene_triangles(s, &tri, &[0.0, 1.0, 0.0, 1.0]).unwrap();
                }
                ui.scene_present(s).unwrap();
                let (ptr, len) = ui.scene_vertices(s);
                // SAFETY: the presented vertices, `len` bytes of f32s.
                unsafe { core::slice::from_raw_parts(ptr.cast::<f32>(), len / 4) }.to_vec()
            })
            .collect();
        assert!(!frames[0].is_empty());
        assert_eq!(frames[0], frames[1]);
    }

    #[test]
    fn a_gpu_surface_s_canvas_is_a_hole_until_it_is_let_go() {
        let mut ui = WebUi::new(2.0, false);
        let win = race_window(&mut ui);
        let id = ui.window_id_of(win).unwrap();
        assert!(!ui.surface_hole(win, 3, true), "a button is not a canvas");
        assert_eq!(ui.canvas_rect_of(win, 3), None);
        assert_eq!(ui.canvas_rect_of(win, 2), Some((0.0, 0.0, 320.0, 200.0)));
        assert!(ui.surface_hole(win, 2, true));
        assert_eq!(ui.scenes.holes(id), vec![WidgetId::new(2).unwrap()]);
        assert!(ui.surface_hole(win, 2, false));
        assert!(ui.scenes.holes(id).is_empty());
    }

    #[test]
    fn a_texture_goes_to_the_page_once() {
        let mut ui = WebUi::new(1.0, false);
        let win = race_window(&mut ui);
        let s = ui.scene_bind(win, 2).unwrap();
        assert!(
            ui.scene_upload(s, 2, 2, &[0; 15]).is_err(),
            "short of its size"
        );
        let t = ui.scene_upload(s, 2, 2, &[200; 16]).unwrap();
        assert_eq!(t, 1, "handles are one-based");
        let pixels = ui.scene_take_texture(s, t).unwrap();
        assert_eq!(
            pixels.len(),
            (krate_scene3d_frame::LAYER_EDGE.pow(2) * 4) as usize
        );
        assert!(ui.scene_take_texture(s, t).is_none(), "handed over once");
    }

    #[test]
    fn the_uniform_block_is_sixty_floats() {
        // The page reads 60 floats after the frame's 12; a field added to
        // the block must be read there too.
        assert_eq!(
            core::mem::size_of::<krate_scene3d_frame::CameraUniform>(),
            60 * 4
        );
    }
}
