//! The `krate:ui` host for a browser tab (IC-956 Phase 1).
//!
//! The app runs on the browser's own WebAssembly engine (its component
//! transpiled by jco), inside a Web Worker. Every `window.*`, `tree.*` and
//! input record reaches this module, which keeps the same state a desktop
//! host keeps and draws the same frame:
//!
//! - windows, trees, focus and the event queue live in
//!   [`DraftUiAdapter`], the adapter the desktop runtime runs headless;
//! - layout, placements, scroll offsets, which presses move focus, and
//!   Enter/Space activating a focused control are `krate-lowering`, the
//!   step the desktop runtime itself calls;
//! - the pixels are `krate-adapter-common`'s painter with vector text
//!   (parley + vello_cpu) and a bundled font, at the tab's pixel density.
//!
//! Nothing here knows about JavaScript: the wasm-bindgen face is in
//! `crate::bindings`, and every method is exercised by native tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use krate_adapter_common::painter::{self, PaintInteraction};
use krate_adapter_common::ui::DraftUiAdapter;
use krate_adapter_common::ui::{
    Appearance, BoxStyle, Color, ImagePixels, KeyEvent, Modifiers, Placement, PointerButton,
    PointerEvent, TextInputEvent, TextStyle, Theme, UiAdapter, UiAdapterError, UiEvent, WheelEvent,
    WidgetId, WidgetKind, WidgetNode, WidgetPlacement, WidgetStyle, WindowAdapter, WindowId,
    WindowOptions, WindowSize,
};
use krate_layout::{hit_test, LayoutPoint, LayoutSnapshot, LayoutViewport};
use serde::Deserialize;
use serde_json::{json, Value};

/// A refusal in the WIT `ui-error` shape jco expects: `{tag}` or
/// `{tag, val}`.
pub fn ui_error(tag: &str, words: Option<String>) -> Value {
    match words {
        Some(words) => json!({ "tag": tag, "val": words }),
        None => json!({ "tag": tag }),
    }
}

fn adapter_error(err: UiAdapterError) -> Value {
    match err {
        UiAdapterError::InvalidWindow { .. } => ui_error("invalid-window", None),
        UiAdapterError::InvalidWidgetId { .. } => ui_error("invalid-widget", None),
        UiAdapterError::Unsupported(words) => ui_error("unsupported", Some(words)),
        other => ui_error("platform", Some(other.to_string())),
    }
}

/// A u64 as jco hands it over: the page's JSON carries BigInts as strings.
fn de_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Text(String),
        Number(u64),
    }
    match Raw::deserialize(d)? {
        Raw::Text(text) => text.parse().map_err(serde::de::Error::custom),
        Raw::Number(n) => Ok(n),
    }
}

fn de_opt_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    struct Wrap(#[serde(deserialize_with = "de_u64")] u64);
    Ok(Option::<Wrap>::deserialize(d)?.map(|w| w.0))
}

/// The WIT `widget-node` record as jco's JavaScript spells it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsNode {
    #[serde(deserialize_with = "de_u64")]
    id: u64,
    #[serde(default, deserialize_with = "de_opt_u64")]
    parent: Option<u64>,
    kind: String,
    label: Option<String>,
    role: Option<String>,
    style: JsStyle,
    checked: Option<bool>,
    value: Option<f32>,
    selected: Option<u32>,
    text_cursor: Option<JsCursor>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsStyle {
    width: Option<f32>,
    height: Option<f32>,
    #[serde(default)]
    grow: f32,
    #[serde(default)]
    padding: f32,
    text: Option<JsTextStyle>,
    place: Option<String>,
    #[serde(rename = "box")]
    box_: Option<JsBoxStyle>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsTextStyle {
    color: Option<JsColor>,
    outline: Option<JsColor>,
    #[serde(default)]
    outline_width: f32,
    size: Option<f32>,
    #[serde(default)]
    bold: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsBoxStyle {
    background: Option<JsColor>,
    border: Option<JsColor>,
    #[serde(default)]
    border_width: f32,
    #[serde(default)]
    corner_radius: f32,
}

#[derive(Debug, Deserialize, Clone, Copy)]
struct JsColor {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

#[derive(Debug, Deserialize)]
struct JsCursor {
    cursor: u32,
    anchor: u32,
}

fn color(c: JsColor) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// The WIT `widget-kind` case names, phase 3 and 4 alike.
fn kind_named(name: &str) -> Option<WidgetKind> {
    Some(match name {
        "stack" => WidgetKind::Stack,
        "grid" => WidgetKind::Grid,
        "scroll" => WidgetKind::Scroll,
        "tabs" => WidgetKind::Tabs,
        "button" => WidgetKind::Button,
        "checkbox" => WidgetKind::Checkbox,
        "radio" => WidgetKind::Radio,
        "switch" => WidgetKind::Switch,
        "slider" => WidgetKind::Slider,
        "progress" => WidgetKind::Progress,
        "text" => WidgetKind::Text,
        "text-field" => WidgetKind::TextField,
        "text-area" => WidgetKind::TextArea,
        "list-view" => WidgetKind::ListView,
        "tree-view" => WidgetKind::TreeView,
        "image" => WidgetKind::Image,
        "canvas" => WidgetKind::Canvas,
        "overlay" => WidgetKind::Overlay,
        _ => return None,
    })
}

fn placement_named(name: Option<&str>) -> Placement {
    match name {
        Some("top-left") => Placement::TopLeft,
        Some("top-centre") => Placement::TopCentre,
        Some("top-right") => Placement::TopRight,
        Some("centre-left") => Placement::CentreLeft,
        Some("centre") => Placement::Centre,
        Some("centre-right") => Placement::CentreRight,
        Some("bottom-left") => Placement::BottomLeft,
        Some("bottom-centre") => Placement::BottomCentre,
        Some("bottom-right") => Placement::BottomRight,
        _ => Placement::Default,
    }
}

/// Read one node the app sent and hold it to the shared rules
/// (`krate_lowering::node_from_parts`, the same function the desktop runs).
pub fn node_from_json(text: &str) -> Result<WidgetNode, Value> {
    let node: JsNode = serde_json::from_str(text)
        .map_err(|err| ui_error("platform", Some(format!("not a widget node: {err}"))))?;
    let kind = kind_named(&node.kind).ok_or_else(|| {
        ui_error(
            "unsupported",
            Some(format!("unknown widget kind {:?}", node.kind)),
        )
    })?;
    let style = WidgetStyle {
        width: node.style.width,
        height: node.style.height,
        grow: node.style.grow,
        padding: node.style.padding,
        text: node.style.text.map(|t| TextStyle {
            color: t.color.map(color),
            outline: t.outline.map(color),
            outline_width: t.outline_width,
            size: t.size,
            bold: t.bold,
        }),
        place: placement_named(node.style.place.as_deref()),
        r#box: node.style.box_.map(|b| BoxStyle {
            background: b.background.map(color),
            border: b.border.map(color),
            border_width: b.border_width,
            corner_radius: b.corner_radius,
        }),
    };
    krate_lowering::node_from_parts(
        node.id,
        node.parent,
        kind,
        node.label,
        node.role,
        style,
        node.checked,
        node.value,
        node.selected,
        node.text_cursor.map(|c| (c.cursor, c.anchor)),
    )
    .map_err(|err| match err {
        krate_lowering::NodeError::InvalidWidget => ui_error("invalid-widget", None),
        krate_lowering::NodeError::Unsupported(words) => ui_error("unsupported", Some(words)),
    })
}

/// A DOM `KeyboardEvent.key` as Krate's portable key name, the names every
/// desktop adapter reports ("Enter", "Space", "ArrowLeft", "a"). Keys
/// outside that set (media keys, dead keys, IME) are dropped, as there.
pub fn key_name(dom: &str) -> Option<String> {
    let named = [
        "Enter",
        "Backspace",
        "Delete",
        "Tab",
        "Escape",
        "ArrowLeft",
        "ArrowRight",
        "ArrowUp",
        "ArrowDown",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Shift",
        "Control",
        "Alt",
        "Meta",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
    ];
    match dom {
        " " | "Spacebar" => Some("Space".to_string()),
        "OS" => Some("Meta".to_string()),
        _ if named.contains(&dom) => Some(dom.to_string()),
        _ if dom.chars().count() == 1 && !dom.chars().any(char::is_control) => {
            Some(dom.to_string())
        }
        _ => None,
    }
}

fn button_named(button: u8) -> PointerButton {
    match button {
        0 => PointerButton::Primary,
        1 => PointerButton::Middle,
        2 => PointerButton::Secondary,
        _ => PointerButton::Other,
    }
}

fn modifiers(bits: u8) -> Modifiers {
    Modifiers {
        shift: bits & 1 != 0,
        control: bits & 2 != 0,
        alt: bits & 4 != 0,
        meta: bits & 8 != 0,
    }
}

fn mods_json(m: Modifiers) -> Value {
    json!({ "shift": m.shift, "control": m.control, "alt": m.alt, "meta": m.meta })
}

fn button_json(b: PointerButton) -> &'static str {
    match b {
        PointerButton::Primary => "primary",
        PointerButton::Secondary => "secondary",
        PointerButton::Middle => "middle",
        PointerButton::Other => "other",
    }
}

/// One adapter event in the WIT `event` shape, u64s as strings; the
/// bookkeeping events with no WIT case are not delivered, as on desktop.
fn event_json(event: UiEvent) -> Option<Value> {
    let id = |w: u64| Value::String(w.to_string());
    let opt = |w: Option<WidgetId>| w.map(|w| id(w.get())).unwrap_or(Value::Null);
    Some(match event {
        UiEvent::WindowCloseRequested(w) => json!({ "tag": "close-requested", "val": id(w.get()) }),
        UiEvent::Resized { size, .. } => json!({ "tag": "resized",
            "val": { "width": size.width, "height": size.height } }),
        UiEvent::RedrawRequested(w) => json!({ "tag": "redraw-requested", "val": id(w.get()) }),
        UiEvent::Pointer(p) => json!({ "tag": "pointer", "val": {
            "window": id(p.window.get()), "widget": opt(p.widget), "x": p.x, "y": p.y,
            "button": p.button.map(button_json), "pressed": p.pressed,
            "modifiers": mods_json(p.modifiers) } }),
        UiEvent::Wheel(w) => json!({ "tag": "wheel", "val": {
            "window": id(w.window.get()), "widget": opt(w.widget), "x": w.x, "y": w.y,
            "dx": w.dx, "dy": w.dy, "modifiers": mods_json(w.modifiers) } }),
        UiEvent::Key(k) => json!({ "tag": "key", "val": {
            "window": id(k.window.get()), "widget": opt(k.widget), "key": k.key,
            "pressed": k.pressed, "modifiers": mods_json(k.modifiers) } }),
        UiEvent::TextInput(t) => json!({ "tag": "text-input", "val": t.text }),
        UiEvent::TextChanged(c) => json!({ "tag": "text-changed", "val": {
            "window": id(c.window.get()), "widget": id(c.widget.get()), "text": c.text } }),
        UiEvent::FocusChanged { widget, .. } => {
            json!({ "tag": "focus-changed", "val": id(widget.get()) })
        }
        UiEvent::ThemeChanged { theme } => json!({ "tag": "theme-changed", "val": match theme {
            Theme::Light => "light", Theme::Dark => "dark", Theme::Unknown => "unknown" } }),
        _ => return None,
    })
}

/// One window's frame, in physical pixels.
struct Frame {
    width: u32,
    height: u32,
    argb: Vec<u32>,
    rgba: Vec<u8>,
    dirty: bool,
    /// What the frame shows now: the placements and the pointer state it
    /// was painted from, so the next paint can redo only what changed.
    shown: Option<(Vec<WidgetPlacement>, PaintInteraction)>,
    /// The band a partial paint is drawn into, kept between frames.
    band: Vec<u32>,
    /// The rows the last paint redid, `[top, bottom)`.
    painted: (u32, u32),
}

impl Frame {
    fn new(width: u32, height: u32) -> Self {
        let len = width as usize * height as usize;
        Self {
            width,
            height,
            argb: vec![0; len],
            rgba: vec![0; len * 4],
            dirty: true,
            shown: None,
            band: Vec::new(),
            painted: (0, 0),
        }
    }
}

/// Logical pixels added above and below a changed widget: text outlines,
/// descenders and accents can reach a little past the widget's own box.
const DAMAGE_MARGIN: f32 = 8.0;

/// The physical rows `[top, bottom)` a new paint has to redo, or `None`
/// when the whole frame must be painted (IC-290: a tab paints on the CPU,
/// and a full repaint of a 13 MB frame cost 9 to 13 ms, measured, for a
/// tap that changed one button).
///
/// Whole rows, never a rectangle: a label may run past its widget's width,
/// and a full-width band cannot cut it. Anything this cannot reason about
/// asks for the whole frame -- a placement list that changed length, a
/// change that moved no placement (the theme), a band over most of the
/// frame, or a scale whose rows do not land on whole logical pixels.
fn damaged_rows(
    shown: &(Vec<WidgetPlacement>, PaintInteraction),
    placements: &[WidgetPlacement],
    interaction: PaintInteraction,
    scale: f32,
    height: u32,
) -> Option<(u32, u32)> {
    let (old, old_hot) = shown;
    if old.len() != placements.len() {
        return None;
    }
    let mut span: Option<(f32, f32)> = None;
    let mut add = |p: &WidgetPlacement| {
        let (top, bottom) = (p.y - DAMAGE_MARGIN, p.y + p.height + DAMAGE_MARGIN);
        span = Some(match span {
            Some((t, b)) => (t.min(top), b.max(bottom)),
            None => (top, bottom),
        });
    };
    for (was, now) in old.iter().zip(placements) {
        if !same_look(was, now) {
            add(was);
            add(now);
        }
    }
    if *old_hot != interaction {
        let hot = [
            old_hot.hovered,
            old_hot.pressed,
            interaction.hovered,
            interaction.pressed,
        ];
        for p in placements.iter().filter(|p| hot.contains(&Some(p.widget))) {
            add(p);
        }
    }
    let (top, bottom) = span?;
    // The band starts on a row that is a whole logical pixel AND the top of
    // one of the painter's 4-row strips, so the shifted paint is the same
    // arithmetic as a full one.
    let whole = (1..=8u32)
        .map(|q| q as f32 * scale)
        .find(|rows| (rows - rows.round()).abs() < 1e-4)?
        .round() as u32;
    let step = (1..=4u32).map(|k| whole * k).find(|rows| rows % 4 == 0)?;
    let top = (((top * scale).floor().max(0.0) as u32) / step) * step;
    let bottom = ((bottom * scale).ceil().max(0.0) as u32).min(height);
    if bottom <= top || (bottom - top) as f32 > height as f32 * 0.6 {
        return None;
    }
    Some((top, bottom))
}

/// Whether two placements paint the same pixels. Image pixels compare by
/// identity: a canvas that drew again arrives as a new buffer, and
/// comparing megabytes per frame to find that out would cost what this
/// saves.
fn same_look(a: &WidgetPlacement, b: &WidgetPlacement) -> bool {
    let pixels = match (&a.pixels, &b.pixels) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
        _ => false,
    };
    pixels
        && a.widget == b.widget
        && a.kind == b.kind
        && a.label == b.label
        && a.checked == b.checked
        && a.value == b.value
        && a.selection == b.selection
        && a.text_cursor == b.text_cursor
        && a.composing == b.composing
        && a.clip == b.clip
        && (a.x, a.y, a.width, a.height) == (b.x, b.y, b.width, b.height)
        && a.text == b.text
        && a.r#box == b.r#box
}

/// `placement` moved up by `dy` logical pixels, for painting a band whose
/// top row is `dy` down the window.
fn shifted(placement: &WidgetPlacement, dy: f32) -> WidgetPlacement {
    let mut p = placement.clone();
    p.y -= dy;
    if let Some(sel) = p.selection.as_mut() {
        sel.1 -= dy;
    }
    if let Some(clip) = p.clip.as_mut() {
        clip.1 -= dy;
    }
    p
}

/// Nothing on screen would change: the same placements, looking the same,
/// under the same pointer. Input and redraw requests mark a frame dirty
/// whether or not the app changed anything, and a canvas app repainted all
/// 13 MB of its window for each of them (measured: every paint logged in a
/// session of taps changed nothing).
fn unchanged(
    shown: &(Vec<WidgetPlacement>, PaintInteraction),
    placements: &[WidgetPlacement],
    interaction: PaintInteraction,
) -> bool {
    shown.1 == interaction
        && shown.0.len() == placements.len()
        && shown.0.iter().zip(placements).all(|(a, b)| same_look(a, b))
}

/// A window that is one opaque canvas at exactly its own pixel size: write
/// the canvas into the frame's RGBA in one pass, which is what the painter
/// would have produced after a background fill, a layer copy, an identity
/// blit and a conversion. Returns false, having written nothing that
/// matters, when the window is anything else or a pixel is not opaque;
/// translucent pixels are the painter's to sample.
fn paint_full_window_canvas(frame: &mut Frame, scale: f32, placements: &[WidgetPlacement]) -> bool {
    let [p] = placements else {
        return false;
    };
    let Some(pixels) = p.pixels.as_ref() else {
        return false;
    };
    let fits = pixels.width == frame.width
        && pixels.height == frame.height
        && p.x == 0.0
        && p.y == 0.0
        && (p.width * scale).round() as u32 == frame.width
        && (p.height * scale).round() as u32 == frame.height
        && p.clip.is_none()
        && p.r#box.is_none()
        && p.label.is_none()
        && p.selection.is_none()
        && pixels.rgba.len() == frame.rgba.len();
    if !fits || pixels.rgba.chunks_exact(4).any(|px| px[3] != 255) {
        return false;
    }
    frame.rgba.copy_from_slice(&pixels.rgba);
    true
}

/// What a paint did, so `render` converts only the rows it must.
enum Painted {
    /// Nothing changed; the frame on screen is still right.
    Nothing,
    /// These rows of `argb` were painted and need converting to RGBA.
    Rows(u32, u32),
    /// The RGBA was written directly; nothing to convert.
    Direct,
}

/// Paint `placements` into `frame`: nothing when nothing changed, a full
/// window canvas by direct copy, only the rows that changed when that is
/// safe, the whole frame otherwise.
fn repaint(
    frame: &mut Frame,
    scale: f32,
    placements: Vec<WidgetPlacement>,
    interaction: PaintInteraction,
    holes: &[WidgetId],
) -> Painted {
    let (width, height) = (frame.width, frame.height);
    if frame
        .shown
        .as_ref()
        .is_some_and(|shown| unchanged(shown, &placements, interaction))
    {
        frame.painted = (0, 0);
        return Painted::Nothing;
    }
    if paint_full_window_canvas(frame, scale, &placements) {
        frame.shown = Some((placements, interaction));
        frame.painted = (0, height);
        return Painted::Direct;
    }
    let rows = frame
        .shown
        .as_ref()
        .and_then(|shown| damaged_rows(shown, &placements, interaction, scale, height));
    match rows {
        Some((top, bottom)) => {
            let dy = top as f32 / scale;
            let (band_top, band_bottom) =
                (dy - DAMAGE_MARGIN, bottom as f32 / scale + DAMAGE_MARGIN);
            // Only what can reach the band, shifted to its top row.
            let local: Vec<WidgetPlacement> = placements
                .iter()
                .filter(|p| p.y + p.height >= band_top && p.y <= band_bottom)
                .map(|p| shifted(p, dy))
                .collect();
            let rows = bottom - top;
            frame.band.clear();
            frame.band.resize(width as usize * rows as usize, 0);
            painter::paint_placements_with_holes(
                &mut frame.band,
                width,
                rows,
                scale,
                &local,
                interaction,
                holes,
            );
            let start = top as usize * width as usize;
            frame.argb[start..start + frame.band.len()].copy_from_slice(&frame.band);
        }
        None => painter::paint_placements_with_holes(
            &mut frame.argb,
            width,
            height,
            scale,
            &placements,
            interaction,
            holes,
        ),
    }
    frame.shown = Some((placements, interaction));
    frame.painted = rows.unwrap_or((0, height));
    Painted::Rows(frame.painted.0, frame.painted.1)
}

/// Everything the `krate:ui` host holds for one app in a tab.
pub struct WebUi {
    adapter: DraftUiAdapter,
    windows: Vec<WindowId>,
    frames: BTreeMap<WindowId, Frame>,
    offsets: BTreeMap<(WindowId, WidgetId), f32>,
    images: BTreeMap<(WindowId, WidgetId), Arc<ImagePixels>>,
    scale: f32,
    held: BTreeSet<String>,
    buttons: BTreeSet<u8>,
    position: BTreeMap<WindowId, (f32, f32)>,
    hovered: Option<WidgetId>,
    pressed: Option<WidgetId>,
    /// The size each window asked for, before the tab fitted it.
    requested: BTreeMap<WindowId, (f32, f32)>,
    pub(crate) canvas: crate::web_canvas::Canvases,
    /// `gfx.scene3d` scenes, drawn by the page's WebGPU under the frame.
    pub(crate) scenes: crate::web_scene3d::Scenes,
    /// The finger being followed on a touch screen, if any.
    touch: Option<TouchGesture>,
    /// Every finger on each window, for `krate:ui/touch` (IC-1010): a game
    /// holds its stick with one thumb and looks with the other. The
    /// desktop's own tracker, so a quick tap is still seen once.
    fingers: BTreeMap<u64, krate_adapter_common::ui::FingerTracker>,
    /// An event taken off the queue while gathering scroll steps, handed
    /// out next.
    held_back: Option<UiEvent>,
    /// How many characters before the caret of the focused field are a word
    /// an input method is still composing (IC-1020): they are in the app's
    /// text already, rewritten as they change, and are shown underlined.
    composing: Option<(WindowId, usize)>,
}

/// Movement past this many logical pixels turns a touch from a tap into a
/// scroll: the slop every phone toolkit uses, and the Android adapter's.
pub const TOUCH_SLOP: f32 = 8.0;

/// One finger on the screen, as the phone adapters follow it.
#[derive(Debug, Clone, Copy)]
struct TouchGesture {
    window: u64,
    finger: u64,
    start: (f32, f32),
    last: (f32, f32),
    scrolling: bool,
    /// It landed on something that follows the finger (a canvas, a
    /// slider): pressed at once and held until it lifts.
    drags: bool,
}

impl WebUi {
    /// A host for one app, painting at `scale` physical pixels per logical
    /// pixel (the tab's `devicePixelRatio`), in the browser's light or dark.
    pub fn new(scale: f32, dark: bool) -> Self {
        krate_adapter_common::ui::set_widget_look(Appearance {
            dark,
            ..Appearance::default()
        });
        Self {
            adapter: DraftUiAdapter::new(),
            windows: Vec::new(),
            frames: BTreeMap::new(),
            offsets: BTreeMap::new(),
            images: BTreeMap::new(),
            scale: if scale.is_finite() {
                scale.clamp(1.0, 4.0)
            } else {
                1.0
            },
            held: BTreeSet::new(),
            buttons: BTreeSet::new(),
            position: BTreeMap::new(),
            hovered: None,
            pressed: None,
            requested: BTreeMap::new(),
            canvas: crate::web_canvas::Canvases::new(),
            scenes: crate::web_scene3d::Scenes::default(),
            touch: None,
            fingers: BTreeMap::new(),
            held_back: None,
            composing: None,
        }
    }

    pub(crate) fn window_id_of(&self, raw: u64) -> Result<WindowId, Value> {
        self.window_id(raw)
    }

    pub(crate) fn tree_of(&self, window: WindowId) -> Option<krate_adapter_common::ui::WidgetTree> {
        self.adapter.widget_tree(window).ok()?
    }

    pub(crate) fn layout_of(
        &self,
        window: WindowId,
    ) -> Option<(krate_adapter_common::ui::WidgetTree, LayoutSnapshot)> {
        self.layout(window)
    }

    pub(crate) fn requested_size(&self, window: WindowId) -> Option<(f32, f32)> {
        self.requested.get(&window).copied()
    }

    /// A picture for a widget, from `image.set-pixels` or a canvas's frame.
    /// Drop the picture a widget shows until the next is published.
    pub(crate) fn forget_image(&mut self, window: WindowId, widget: WidgetId) {
        self.images.remove(&(window, widget));
    }

    pub(crate) fn publish_image(
        &mut self,
        window: WindowId,
        widget: WidgetId,
        image: Arc<ImagePixels>,
    ) {
        self.images.insert((window, widget), image);
        self.mark(window);
    }

    fn window_id(&self, raw: u64) -> Result<WindowId, Value> {
        self.windows
            .iter()
            .copied()
            .find(|w| w.get() == raw)
            .ok_or_else(|| ui_error("invalid-window", None))
    }

    /// Whether `widget` is a canvas drawn at a design size: a game, whose
    /// finger presses and drags rather than scrolls.
    /// A game's canvas: drawn at a design size, or drawn by the GPU (a
    /// `gfx.scene3d` scene or the app's own `krate:gpu` surface). A 3D view
    /// is steered, not scrolled: before this, a finger dragged on a
    /// krate:gpu game in a tab scrolled and the game never saw a press.
    fn drawn_at_design(&self, window: WindowId, widget: WidgetId) -> bool {
        self.canvas
            .surfaces
            .values()
            .any(|(w, c, surface)| *w == window && *c == widget && surface.design_size().is_some())
            || self.scenes.holes(window).contains(&widget)
    }

    /// `krate:ui/touch.touches`: every finger on `window`, as (finger, x, y)
    /// in logical pixels, as the phone adapters report them (IC-1010; it
    /// was only the one finger the page follows for taps and scrolling).
    pub fn touches(&mut self, window: u64) -> Vec<(u64, f32, f32)> {
        self.fingers
            .get_mut(&window)
            .map(|f| f.read())
            .unwrap_or_default()
    }

    fn physical(&self, logical: u32) -> u32 {
        ((logical as f32) * self.scale).round().max(1.0) as u32
    }

    /// Paint all of `window` next time, even if nothing it shows changed:
    /// a scene bound to a canvas changes the frame (its hole) without
    /// changing a placement.
    pub(crate) fn repaint_whole(&mut self, window: WindowId) {
        if let Some(frame) = self.frames.get_mut(&window) {
            frame.shown = None;
            frame.dirty = true;
        }
    }

    fn mark(&mut self, window: WindowId) {
        if let Some(frame) = self.frames.get_mut(&window) {
            frame.dirty = true;
        }
    }

    fn mark_all(&mut self) {
        for frame in self.frames.values_mut() {
            frame.dirty = true;
        }
    }

    /// `window.create`: a window of `width` x `height` logical pixels (what
    /// the tab had room for), for an app that asked for `asked`.
    pub fn create_window(
        &mut self,
        title: &str,
        width: u32,
        height: u32,
        asked: (u32, u32),
    ) -> Result<u64, Value> {
        let size = WindowSize::new(width, height)
            .map_err(|e| ui_error("platform", Some(e.to_string())))?;
        let options = WindowOptions::new(title, size)
            .map_err(|e| ui_error("platform", Some(e.to_string())))?;
        // Build the font stack before the app can draw anything (K-414).
        krate_adapter_common::vector_text::warm_text_engine();
        let id = self.adapter.create_window(options).map_err(adapter_error)?;
        // A tab smaller than the window asked for fits it to the tab. The
        // app hears its real size, as it would after any resize: an app that
        // draws its own buttons maps a touch onto its picture with it, and
        // without it a phone's taps landed a window's width away.
        if (width, height) != asked {
            self.adapter
                .queue_host_resize(id, size)
                .map_err(adapter_error)?;
        }
        self.windows.push(id);
        self.requested.insert(id, (asked.0 as f32, asked.1 as f32));
        let frame = Frame::new(self.physical(width), self.physical(height));
        self.frames.insert(id, frame);
        Ok(id.get())
    }

    pub fn show_window(&mut self, window: u64) -> Result<(), Value> {
        let id = self.window_id(window)?;
        self.adapter.show_window(id).map_err(adapter_error)
    }

    pub fn close_window(&mut self, window: u64) -> Result<(), Value> {
        let id = self.window_id(window)?;
        self.adapter.close_window(id).map_err(adapter_error)?;
        self.windows.retain(|w| *w != id);
        self.frames.remove(&id);
        self.requested.remove(&id);
        self.canvas.surfaces.retain(|_, (w, _, _)| *w != id);
        self.canvas.screen_windows.remove(&id);
        self.scenes.forget_window(id);
        Ok(())
    }

    pub fn set_title(&mut self, window: u64, title: &str) -> Result<(), Value> {
        let id = self.window_id(window)?;
        self.adapter
            .set_title(id, title.to_string())
            .map_err(adapter_error)
    }

    /// `window.set-size`, and a resize the tab itself made: the frame
    /// follows, and the app hears `resized` when `host` is true.
    pub fn set_size(
        &mut self,
        window: u64,
        width: u32,
        height: u32,
        host: bool,
    ) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let size = WindowSize::new(width, height)
            .map_err(|e| ui_error("platform", Some(e.to_string())))?;
        if host {
            self.adapter.queue_host_resize(id, size)
        } else {
            self.adapter.set_size(id, size)
        }
        .map_err(adapter_error)?;
        let frame = Frame::new(self.physical(width), self.physical(height));
        self.frames.insert(id, frame);
        Ok(())
    }

    pub fn request_redraw(&mut self, window: u64) -> Result<(), Value> {
        let id = self.window_id(window)?;
        self.mark(id);
        self.adapter.request_redraw(id).map_err(adapter_error)
    }

    pub fn set_root(&mut self, window: u64, node: &str) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let node = node_from_json(node)?;
        self.adapter.set_root(id, node).map_err(adapter_error)?;
        self.mark(id);
        Ok(())
    }

    pub fn upsert(&mut self, window: u64, node: &str) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let node = node_from_json(node)?;
        self.adapter.upsert_node(id, node).map_err(adapter_error)?;
        self.mark(id);
        Ok(())
    }

    pub fn remove(&mut self, window: u64, widget: u64) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let widget = WidgetId::new(widget).map_err(|_| ui_error("invalid-widget", None))?;
        self.adapter
            .remove_node(id, widget)
            .map_err(adapter_error)?;
        self.images.remove(&(id, widget));
        self.mark(id);
        Ok(())
    }

    pub fn focus(&mut self, window: u64, widget: u64) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let widget = WidgetId::new(widget).map_err(|_| ui_error("invalid-widget", None))?;
        self.adapter.focus_node(id, widget).map_err(adapter_error)?;
        self.mark(id);
        Ok(())
    }

    /// `image.set-pixels`: the picture an image widget shows.
    pub fn set_image(
        &mut self,
        window: u64,
        widget: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let widget = WidgetId::new(widget).map_err(|_| ui_error("invalid-widget", None))?;
        let pixels = ImagePixels::new(width, height, rgba)
            .map_err(|e| ui_error("unsupported", Some(e.to_string())))?;
        self.images.insert((id, widget), Arc::new(pixels));
        self.mark(id);
        Ok(())
    }

    pub fn clear_image(&mut self, window: u64, widget: u64) -> Result<(), Value> {
        let id = self.window_id(window)?;
        let widget = WidgetId::new(widget).map_err(|_| ui_error("invalid-widget", None))?;
        self.images.remove(&(id, widget));
        self.mark(id);
        Ok(())
    }

    fn layout(
        &self,
        window: WindowId,
    ) -> Option<(krate_adapter_common::ui::WidgetTree, LayoutSnapshot)> {
        let tree = self.adapter.widget_tree(window).ok()??;
        let record = self.adapter.window(window).ok()??;
        let viewport =
            LayoutViewport::new(record.size.width as f32, record.size.height as f32).ok()?;
        let layout = krate_lowering::layout_inside(&tree, viewport, (0.0, 0.0, 0.0, 0.0)).ok()?;
        Some((tree, layout))
    }

    fn widget_at(&self, window: WindowId, x: f32, y: f32) -> Option<WidgetId> {
        let (tree, layout) = self.layout(window)?;
        let point = LayoutPoint::new(x, y).ok()?;
        hit_test(&tree, &layout, point).map(|hit| hit.widget)
    }

    /// A press or release at (`x`, `y`) in logical pixels, routed the way
    /// the desktop routes one: hit-tested so `pointer.widget` names what was
    /// pressed, and a press on a text field moves keyboard focus there.
    pub fn pointer(&mut self, window: u64, x: f32, y: f32, button: u8, pressed: bool, mods: u8) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        self.position.insert(id, (x, y));
        if pressed {
            self.buttons.insert(button);
        } else {
            self.buttons.remove(&button);
        }
        let widget = self.widget_at(id, x, y);
        let _ = self.adapter.queue_pointer_event(PointerEvent {
            window: id,
            widget,
            x,
            y,
            button: Some(button_named(button)),
            pressed,
            modifiers: modifiers(mods),
        });
        self.pressed = if pressed { widget } else { None };
        if pressed {
            if let (Some(widget), Ok(Some(tree))) = (widget, self.adapter.widget_tree(id)) {
                let focusable = tree
                    .node(widget)
                    .is_some_and(|node| krate_lowering::press_focuses(node.kind));
                if focusable && self.adapter.focused_widget(id).ok().flatten() != Some(widget) {
                    let _ = self.adapter.focus_node(id, widget);
                }
            }
        }
        self.mark(id);
    }

    /// The pointer moved: where it is, and what it hovers, for the painter.
    /// Movement is not an app event, as on desktop.
    pub fn pointer_moved(&mut self, window: u64, x: f32, y: f32) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        self.position.insert(id, (x, y));
        let hovered = self.widget_at(id, x, y);
        if hovered != self.hovered {
            self.hovered = hovered;
            self.mark(id);
        }
    }

    pub fn pointer_left(&mut self, window: u64) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        self.position.remove(&id);
        if self.hovered.take().is_some() {
            self.mark(id);
        }
    }

    /// A wheel turn: delivered to the app always, and a scroll container
    /// under it scrolls host-side (`krate_lowering::scroll_by`).
    pub fn wheel(&mut self, window: u64, x: f32, y: f32, dx: f32, dy: f32, mods: u8) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        let widget = self.widget_at(id, x, y);
        let _ = self.adapter.queue_wheel_event(WheelEvent {
            window: id,
            widget,
            x,
            y,
            dx,
            dy,
            modifiers: modifiers(mods),
        });
        let Some((tree, layout)) = self.layout(id) else {
            return;
        };
        let offsets = &self.offsets;
        if let Some((scroll, offset)) = krate_lowering::scroll_by(&tree, &layout, x, y, dy, |s| {
            offsets.get(&(id, s)).copied().unwrap_or(0.0)
        }) {
            self.offsets.insert((id, scroll), offset);
            self.mark(id);
        }
    }

    /// A finger on a touch screen, in logical pixels, mapped the way the
    /// phone adapters map one (crates/adapter-android): a tap is one press
    /// and release where it lifted, exactly what a click delivers; a finger
    /// that moves past [`TOUCH_SLOP`] scrolls what is under it, content
    /// following the finger; one that lands on a slider, or on a game's
    /// canvas, presses it at once and the press follows the finger until it
    /// lifts. Only the first finger is followed. `phase` is start, move,
    /// end or cancel.
    ///
    /// A game's canvas is one drawn at a design size -- set by the app, or
    /// given to one that never asked its size -- because a game steers by
    /// the held finger (the pack teaches `button_held` and `position`). A
    /// canvas that lays itself out for the screen is a document, a list or
    /// a table, and a finger moving on it scrolls: every canvas used to
    /// take the drag, and Trace, Query and Diff could not be scrolled at
    /// all on a phone in a tab (measured: a finger drag drew no frame),
    /// though they scroll by the same finger in the Android Player.
    pub fn touch(&mut self, window: u64, phase: &str, finger: u64, x: f32, y: f32) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        let fingers = self.fingers.entry(window).or_default();
        match phase {
            "start" | "move" => fingers.touch(finger, x, y),
            _ => fingers.lift(finger),
        }
        match phase {
            "start" => {
                if self.touch.is_some() {
                    return;
                }
                let drags = self.widget_at(id, x, y).is_some_and(|w| {
                    self.adapter
                        .widget_tree(id)
                        .ok()
                        .flatten()
                        .and_then(|tree| tree.node(w).map(|n| n.kind))
                        .is_some_and(|kind| match kind {
                            WidgetKind::Slider => true,
                            WidgetKind::Canvas => self.drawn_at_design(id, w),
                            _ => false,
                        })
                });
                self.touch = Some(TouchGesture {
                    window,
                    finger,
                    start: (x, y),
                    last: (x, y),
                    scrolling: false,
                    drags,
                });
                // The finger is the pointer: hit tests and hover read from here.
                self.pointer_moved(window, x, y);
                if drags {
                    self.pointer(window, x, y, 0, true, 0);
                }
            }
            "move" => {
                let Some(mut g) = self
                    .touch
                    .filter(|g| g.finger == finger && g.window == window)
                else {
                    return;
                };
                if g.drags {
                    g.last = (x, y);
                    self.touch = Some(g);
                    self.pointer_moved(window, x, y);
                    return;
                }
                if !g.scrolling {
                    let (sx, sy) = (x - g.start.0, y - g.start.1);
                    g.scrolling = sx * sx + sy * sy > TOUCH_SLOP * TOUCH_SLOP;
                }
                let (dx, dy) = (x - g.last.0, y - g.last.1);
                g.last = (x, y);
                self.touch = Some(g);
                if g.scrolling && (dx.abs() > f32::EPSILON || dy.abs() > f32::EPSILON) {
                    // Content follows the finger: moving up scrolls deeper.
                    self.wheel(window, g.start.0, g.start.1, -dx, -dy, 0);
                }
            }
            "end" | "cancel" => {
                let Some(g) = self
                    .touch
                    .filter(|g| g.finger == finger && g.window == window)
                else {
                    return;
                };
                self.touch = None;
                if g.drags {
                    self.pointer(window, x, y, 0, false, 0);
                } else if phase == "end" && !g.scrolling {
                    self.pointer(window, x, y, 0, true, 0);
                    self.pointer(window, x, y, 0, false, 0);
                }
                // No hover is left behind a finger.
                self.pointer_left(window);
                self.mark(id);
            }
            _ => {}
        }
    }

    /// Where the text fields and text areas are on screen in `window`, as
    /// x, y, width, height in logical pixels, four numbers each: a tap on
    /// one raises the phone's keyboard, which a browser only does inside
    /// the tap itself.
    pub fn text_rects(&self, window: u64) -> Vec<f32> {
        let Ok(id) = self.window_id(window) else {
            return Vec::new();
        };
        let Some((tree, layout)) = self.layout(id) else {
            return Vec::new();
        };
        let offsets = &self.offsets;
        krate_lowering::placements(
            &tree,
            &layout,
            |s| offsets.get(&(id, s)).copied().unwrap_or(0.0),
            |_| None,
        )
        .iter()
        .filter(|p| matches!(p.kind, WidgetKind::TextField | WidgetKind::TextArea))
        .flat_map(|p| match p.clip {
            Some((cx, cy, cw, ch)) => {
                let (x0, y0) = (p.x.max(cx), p.y.max(cy));
                let (x1, y1) = ((p.x + p.width).min(cx + cw), (p.y + p.height).min(cy + ch));
                [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
            }
            None => [p.x, p.y, p.width, p.height],
        })
        .collect()
    }

    /// Where the caret of the focused text field is in `window`, as x, y,
    /// width, height in logical pixels, or nothing when none is focused: an
    /// input method's list of choices opens there.
    pub fn text_caret(&self, window: u64) -> Vec<f32> {
        let caret = || {
            let id = self.window_id(window).ok()?;
            let focused = self.adapter.focused_widget(id).ok().flatten()?;
            let (tree, layout) = self.layout(id)?;
            let offsets = &self.offsets;
            let placed = krate_lowering::placements(
                &tree,
                &layout,
                |s| offsets.get(&(id, s)).copied().unwrap_or(0.0),
                |_| None,
            );
            let field = placed.iter().find(|p| p.widget == focused)?;
            matches!(field.kind, WidgetKind::TextField | WidgetKind::TextArea).then(|| {
                let end = field.label.as_deref().unwrap_or("").len() as u32;
                let at = field.text_cursor.map_or(end, |(caret, _)| caret);
                let c = krate_adapter_common::vector_text::field_caret(field, at);
                vec![c.x, c.y, c.width, c.height]
            })
        };
        caret().unwrap_or_default()
    }

    /// The last `count` characters before the caret are a word still being
    /// composed; 0 when it is done.
    pub fn composing(&mut self, window: u64, count: u32) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        self.composing = (count > 0).then_some((id, count as usize));
        self.mark(id);
    }

    /// Underline the word being composed in the focused field.
    fn underline_composing(&self, id: WindowId, placements: &mut [WidgetPlacement]) {
        let Some((window, count)) = self.composing else {
            return;
        };
        let focused = self.adapter.focused_widget(id).ok().flatten();
        let Some(field) = placements.iter_mut().find(|p| Some(p.widget) == focused) else {
            return;
        };
        if window != id || !matches!(field.kind, WidgetKind::TextField | WidgetKind::TextArea) {
            return;
        }
        let label = field.label.as_deref().unwrap_or("");
        let end = krate_adapter_common::composition::char_floor(
            label,
            field.text_cursor.map_or(label.len(), |(at, _)| at as usize),
        );
        let start = label[..end]
            .char_indices()
            .rev()
            .nth(count - 1)
            .map_or(0, |(at, _)| at);
        field.composing = Some((start as u32, end as u32));
    }

    /// A rectangle an app gave in the coordinates it draws in, in the
    /// window's: the way back from [`Self::to_design`].
    pub fn window_rect(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 4] {
        // Where the design's origin and one unit of it fall in the window.
        let Some((x0, y0, k)) = self.to_design(0.0, 0.0) else {
            return [x, y, width, height];
        };
        [(x - x0) * k, (y - y0) * k, width * k, height * k]
    }

    /// A key, with the DOM's name for it. `text` is what it typed, when it
    /// typed something; it arrives as `text-input` after the key, as on
    /// desktop.
    pub fn key(&mut self, window: u64, dom_key: &str, pressed: bool, mods: u8, text: Option<&str>) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        let focused = self.adapter.focused_widget(id).ok().flatten();
        if let Some(name) = key_name(dom_key) {
            if pressed {
                self.held.insert(name.clone());
            } else {
                self.held.remove(&name);
            }
            if let Ok(event) = KeyEvent::new(id, focused, name, pressed, modifiers(mods)) {
                let _ = self.adapter.queue_key_event(event);
            }
        }
        if pressed {
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                if let Ok(event) = TextInputEvent::new(id, focused, text) {
                    let _ = self.adapter.queue_text_input(event);
                }
            }
        }
    }

    /// Text the person typed or pasted that no single key carries.
    pub fn text(&mut self, window: u64, text: &str) {
        let Ok(id) = self.window_id(window) else {
            return;
        };
        let focused = self.adapter.focused_widget(id).ok().flatten();
        if let Ok(event) = TextInputEvent::new(id, focused, text) {
            let _ = self.adapter.queue_text_input(event);
        }
    }

    /// The tab lost focus: every key and button held is let go, or an app
    /// asking `key-held` sees a key that never comes back up.
    pub fn blurred(&mut self) {
        self.held.clear();
        self.buttons.clear();
        self.pressed = None;
    }

    pub fn close_requested(&mut self, window: u64) {
        if let Ok(id) = self.window_id(window) {
            let _ = self.adapter.queue_close_requested(id);
        }
    }

    /// The browser switched light and dark: the widgets follow, and the app
    /// hears `theme-changed`.
    pub fn theme(&mut self, dark: bool) {
        krate_adapter_common::ui::set_widget_look(Appearance {
            dark,
            ..krate_adapter_common::ui::widget_look()
        });
        let _ = self
            .adapter
            .queue_theme_changed(if dark { Theme::Dark } else { Theme::Light });
        // Every colour changes and no placement does: forget what is on
        // screen, or the next paint would find nothing changed.
        for frame in self.frames.values_mut() {
            frame.shown = None;
        }
        self.mark_all();
    }

    pub fn dark(&self) -> bool {
        krate_adapter_common::ui::widget_look().dark
    }

    pub fn key_held(&self, name: &str) -> bool {
        self.held.contains(name)
    }

    pub fn button_held(&self, button: u8) -> bool {
        self.buttons.contains(&button)
    }

    pub fn position(&self, window: u64) -> Option<(f32, f32)> {
        let id = self.window_id(window).ok()?;
        let (x, y) = self.position.get(&id).copied()?;
        // In the app's own coordinates when it fixed them, as its pointer
        // events are (K-1176): a game asking where the finger is.
        Some(self.to_design(x, y).map_or((x, y), |(x, y, _)| (x, y)))
    }

    pub fn focused(&self, window: u64) -> Option<u64> {
        let id = self.window_id(window).ok()?;
        self.adapter
            .focused_widget(id)
            .ok()
            .flatten()
            .map(|w| w.get())
    }

    /// Whether the focused widget takes typing: the page raises the phone's
    /// keyboard for it.
    pub fn text_focused(&self, window: u64) -> bool {
        let Ok(id) = self.window_id(window) else {
            return false;
        };
        let Some(widget) = self.adapter.focused_widget(id).ok().flatten() else {
            return false;
        };
        self.adapter
            .widget_tree(id)
            .ok()
            .flatten()
            .and_then(|tree| {
                tree.node(widget)
                    .map(|n| krate_lowering::press_focuses(n.kind))
            })
            .unwrap_or(false)
    }

    /// The next event for the app, in the WIT shape, or `None`.
    ///
    /// Enter or Space on a focused control IS a press of it: the key comes
    /// first, then a press and release at the control's centre, exactly as
    /// the desktop delivers them (`krate_lowering::activation_point`).
    pub fn next_event(&mut self) -> Option<String> {
        while let Some(event) = self
            .held_back
            .take()
            .or_else(|| self.adapter.poll_event().ok().flatten())
        {
            // Scroll steps waiting behind this one, for the same widget,
            // arrive as one. A finger queues a wheel event per move, up to
            // 120 a second, and an app that handles one event per frame
            // then draws falls further behind for as long as the finger
            // moves -- measured on a real iPhone, "the screen falls seconds
            // behind the thumb" (the authoring pack's lesson on draining).
            // The pack teaches apps to drain; summing here keeps the ones
            // that do not from lagging, as the Android Player already does.
            let event = match event {
                UiEvent::Wheel(mut w) => {
                    while let Ok(Some(next)) = self.adapter.poll_event() {
                        match next {
                            UiEvent::Wheel(n)
                                if n.window == w.window
                                    && n.widget == w.widget
                                    && n.modifiers == w.modifiers =>
                            {
                                w.dx += n.dx;
                                w.dy += n.dy;
                                w.x = n.x;
                                w.y = n.y;
                            }
                            other => {
                                self.held_back = Some(other);
                                break;
                            }
                        }
                    }
                    UiEvent::Wheel(w)
                }
                other => other,
            };
            if let UiEvent::Key(key) = &event {
                if key.pressed {
                    if let Some(widget) = key.widget {
                        if let Some((tree, layout)) = self.layout(key.window) {
                            if let Some((x, y)) =
                                krate_lowering::activation_point(&tree, &layout, widget, &key.key)
                            {
                                for pressed in [true, false] {
                                    let hit = self.widget_at(key.window, x, y);
                                    let _ = self.adapter.queue_pointer_event(PointerEvent {
                                        window: key.window,
                                        widget: hit,
                                        x,
                                        y,
                                        button: Some(PointerButton::Primary),
                                        pressed,
                                        modifiers: key.modifiers,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            if let UiEvent::FocusChanged { window, .. } = &event {
                self.mark(*window);
            }
            // The window has its new size now: its canvases take it before
            // the app redraws (K-1455, K-1579).
            if let UiEvent::Resized { id, .. } = &event {
                self.refit_canvases(*id);
            }
            // An app that fixed its canvas's coordinate system hears the
            // pointer in that system, as on desktop.
            let event = match event {
                UiEvent::Pointer(mut p) => {
                    if let Some((x, y, _)) = self.to_design(p.x, p.y) {
                        p.x = x;
                        p.y = y;
                    }
                    UiEvent::Pointer(p)
                }
                UiEvent::Wheel(mut w) => {
                    if let Some((x, y, k)) = self.to_design(w.x, w.y) {
                        w.x = x;
                        w.y = y;
                        // Deltas are lengths, not positions: scale, do not offset.
                        w.dx /= k;
                        w.dy /= k;
                    }
                    UiEvent::Wheel(w)
                }
                other => other,
            };
            if let Some(json) = event_json(event) {
                return Some(json.to_string());
            }
        }
        None
    }

    /// Lay out and paint `window` if anything changed since its last frame.
    /// Returns whether it painted.
    pub fn render(&mut self, window: u64) -> bool {
        let Ok(id) = self.window_id(window) else {
            return false;
        };
        if !self.frames.get(&id).is_some_and(|f| f.dirty) {
            return false;
        }
        let mut placements = match self.layout(id) {
            Some((tree, layout)) => {
                let offsets = &self.offsets;
                let images = &self.images;
                krate_lowering::placements(
                    &tree,
                    &layout,
                    |s| offsets.get(&(id, s)).copied().unwrap_or(0.0),
                    |w| images.get(&(id, w)).cloned(),
                )
            }
            None => Vec::new(),
        };
        self.underline_composing(id, &mut placements);
        let interaction = PaintInteraction {
            hovered: self.hovered,
            pressed: self.pressed,
        };
        let scale = self.scale;
        let holes = self.scenes.holes(id);
        let Some(frame) = self.frames.get_mut(&id) else {
            return false;
        };
        frame.dirty = false;
        let (top, bottom) = match repaint(frame, scale, placements, interaction, &holes) {
            Painted::Nothing => return false,
            Painted::Direct => return true,
            Painted::Rows(top, bottom) => (top, bottom),
        };
        let (start, end) = (
            top as usize * frame.width as usize,
            bottom as usize * frame.width as usize,
        );
        for (chunk, word) in frame.rgba[start * 4..end * 4]
            .chunks_exact_mut(4)
            .zip(frame.argb[start..end].iter())
        {
            chunk[0] = (word >> 16) as u8;
            chunk[1] = (word >> 8) as u8;
            chunk[2] = *word as u8;
            chunk[3] = (word >> 24) as u8;
        }
        true
    }

    /// The last painted frame of `window`, RGBA, `frame_size` pixels.
    pub fn frame(&self, window: u64) -> Option<&[u8]> {
        let id = self.window_id(window).ok()?;
        self.frames.get(&id).map(|f| f.rgba.as_slice())
    }

    pub fn frame_size(&self, window: u64) -> Option<(u32, u32)> {
        let id = self.window_id(window).ok()?;
        self.frames.get(&id).map(|f| (f.width, f.height))
    }

    /// The rows `[top, bottom)` of the RGBA frame the last paint changed,
    /// so the tab copies those rows and not the whole window.
    pub fn painted_rows(&self, window: u64) -> Option<(u32, u32)> {
        let id = self.window_id(window).ok()?;
        self.frames.get(&id).map(|f| f.painted)
    }

    /// The window's size in logical pixels, as the app sees it.
    pub fn logical_size(&self, window: u64) -> Option<(u32, u32)> {
        let id = self.window_id(window).ok()?;
        let record = self.adapter.window(id).ok()??;
        Some((record.size.width, record.size.height))
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// What is on screen in `window`, as the painter was handed it: each
    /// placement's widget, kind, words, state and rectangle (logical
    /// pixels, scroll applied). The proofs click by what a person sees, and
    /// it is what a screen reader in a tab will read (Phase 2).
    pub fn on_screen(&self, window: u64) -> Value {
        let Ok(id) = self.window_id(window) else {
            return json!([]);
        };
        let Some((tree, layout)) = self.layout(id) else {
            return json!([]);
        };
        let offsets = &self.offsets;
        let placed = krate_lowering::placements(
            &tree,
            &layout,
            |s| offsets.get(&(id, s)).copied().unwrap_or(0.0),
            |_| None,
        );
        Value::Array(
            placed
                .iter()
                .map(|p| {
                    json!({
                        "id": p.widget.get().to_string(),
                        "kind": format!("{:?}", p.kind),
                        "label": p.label,
                        "checked": p.checked,
                        "value": p.value,
                        "selected": p.selection.is_some(),
                        "x": p.x, "y": p.y, "w": p.width, "h": p.height,
                        "clip": p.clip.map(|(x, y, w, h)| json!([x, y, w, h])),
                    })
                })
                .collect(),
        )
    }

    /// A widget's rectangle on screen, in logical pixels (for tests and for
    /// the page placing the phone's keyboard).
    pub fn widget_rect(&self, window: u64, widget: u64) -> Option<(f32, f32, f32, f32)> {
        let id = self.window_id(window).ok()?;
        let (tree, layout) = self.layout(id)?;
        let widget = WidgetId::new(widget).ok()?;
        let rect = krate_layout::absolute_rect(&tree, &layout, widget)?;
        let shift = krate_lowering::nearest_scroll_ancestor(&tree, widget)
            .and_then(|s| self.offsets.get(&(id, s)).copied())
            .unwrap_or(0.0);
        Some((rect.x, rect.y - shift, rect.width, rect.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u64, parent: Option<u64>, kind: &str, extra: Value) -> String {
        let mut v = json!({ "id": id.to_string(), "kind": kind,
            "style": { "grow": 0.0, "padding": 0.0 } });
        if let Some(p) = parent {
            v["parent"] = Value::String(p.to_string());
        }
        if let Value::Object(map) = extra {
            for (k, val) in map {
                v[k] = val;
            }
        }
        v.to_string()
    }

    /// The painter's look (light or dark, text size) is process-wide, so a
    /// test that switches it and a test that compares pixels must not run at
    /// once: they did, and the pixel test failed at random.
    static LOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A 3D scene draws under the frame (scene3d.js), so the frame must be
    /// see-through exactly where the scene is, and the HUD an Overlay puts
    /// above the scene must still be painted, keeping its own soft edges.
    #[test]
    fn a_scene_s_canvas_is_a_hole_the_hud_still_paints_over() {
        let _look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ui = WebUi::new(2.0, false);
        let win = ui.create_window("Race", 200, 120, (200, 120)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(
                1,
                None,
                "overlay",
                json!({ "style": { "grow": 1.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        ui.upsert(
            win,
            &node(
                2,
                Some(1),
                "canvas",
                json!({ "style": { "grow": 1.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        ui.upsert(
            win,
            &node(
                3,
                Some(1),
                "text",
                json!({ "label": "LAP 1 / 3", "style": { "grow": 0.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        assert!(ui.render(win));
        let id = ui.window_id(win).unwrap();
        let alpha =
            |ui: &WebUi| -> Vec<u8> { ui.frames[&id].rgba.chunks_exact(4).map(|p| p[3]).collect() };
        assert!(
            alpha(&ui).iter().all(|a| *a == 255),
            "before a scene, the frame is opaque"
        );

        ui.scene_bind(win, 2).unwrap();
        assert!(
            ui.render(win),
            "binding a scene repaints though no placement changed"
        );
        let a = alpha(&ui);
        let clear = a.iter().filter(|a| **a == 0).count();
        let inked = a.iter().filter(|a| **a > 0).count();
        assert!(
            clear > a.len() * 9 / 10,
            "the scene's widget is see-through: {clear} of {}",
            a.len()
        );
        assert!(
            inked > 50,
            "the HUD's text is still painted over it: {inked} pixels"
        );
        assert!(
            a.iter().any(|a| *a > 0 && *a < 255),
            "the text's soft edge keeps its own alpha rather than going opaque"
        );
        // Every inked pixel came from the text, inside its row.
        let (w, _) = ui.frame_size(win).unwrap();
        let rows: Vec<usize> = a
            .iter()
            .enumerate()
            .filter(|(_, a)| **a > 0)
            .map(|(i, _)| i / w as usize)
            .collect();
        let (top, bottom) = (*rows.iter().min().unwrap(), *rows.iter().max().unwrap());
        assert!(
            bottom - top < 80,
            "nothing but the label is drawn: rows {top}..{bottom}"
        );
    }

    /// A window of many rows, so one row's change is a small band of it.
    fn rows_window(ui: &mut WebUi) -> u64 {
        let win = ui.create_window("Rows", 360, 640, (360, 640)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(
                1,
                None,
                "stack",
                json!({ "style": { "grow": 0.0, "padding": 12.0 } }),
            ),
        )
        .unwrap();
        ui.upsert(
            win,
            &node(
                2,
                Some(1),
                "text-field",
                json!({ "label": "", "style": { "height": 32.0, "grow": 0.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        for n in 3..15u64 {
            let (kind, label) = if n % 3 == 0 {
                ("button", format!("Button {n}"))
            } else {
                ("text", format!("Row {n}: gjpqy ÀÉÎ"))
            };
            ui.upsert(win, &node(n, Some(1), kind,
                json!({ "label": label, "style": { "height": 36.0, "grow": 0.0, "padding": 0.0 } }))).unwrap();
        }
        win
    }

    /// Paint `win` again from nothing and say whether it matches what the
    /// partial paint left on screen.
    ///
    /// Matches means: no pixel off by more than 2 in any channel, and no
    /// more than one in 10,000 off at all. Not bit-exact, by measurement:
    /// the painter flattens curves from absolute coordinates, so a button's
    /// rounded corner drawn 132 rows down a band and 780 rows down the
    /// window rounds its edge coverage one step apart (3 pixels at scale 3,
    /// each off by 1). A seam, a missing widget or a stale row is thousands
    /// of pixels off by tens or hundreds, which this still fails on.
    fn matches_a_full_paint(ui: &mut WebUi, win: u64) -> Result<(), String> {
        let id = ui.window_id(win).unwrap();
        let partial = ui.frames[&id].rgba.clone();
        let frame = ui.frames.get_mut(&id).unwrap();
        frame.shown = None;
        frame.dirty = true;
        assert!(ui.render(win));
        let full = &ui.frames[&id].rgba;
        let (mut differ, mut worst) = (0usize, 0u8);
        for (a, b) in partial.chunks_exact(4).zip(full.chunks_exact(4)) {
            if a != b {
                differ += 1;
                worst = worst.max(
                    a.iter()
                        .zip(b)
                        .map(|(x, y)| x.abs_diff(*y))
                        .max()
                        .unwrap_or(0),
                );
            }
        }
        let pixels = full.len() / 4;
        if worst <= 2 && differ * 10_000 <= pixels {
            Ok(())
        } else {
            Err(format!(
                "{differ} of {pixels} pixels differ from a full paint, by up to {worst}"
            ))
        }
    }

    fn painted(ui: &WebUi, win: u64) -> (u32, u32) {
        ui.frames[&ui.window_id(win).unwrap()].painted
    }

    /// One row changing repaints a band of the window, not all of it, and
    /// the band leaves exactly the pixels a full paint would (IC-290).
    #[test]
    fn a_change_to_one_row_repaints_a_band_that_matches_a_full_paint() {
        let _look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        for scale in [1.0, 2.0, 3.0, 1.5] {
            let mut ui = WebUi::new(scale, false);
            let win = rows_window(&mut ui);
            assert!(ui.render(win));
            let (_, height) = ui.frame_size(win).unwrap();
            assert_eq!(painted(&ui, win), (0, height), "the first paint is whole");

            // A label changes in the middle of the window.
            ui.upsert(win, &node(8, Some(1), "text",
                json!({ "label": "Row 8: changed", "style": { "height": 36.0, "grow": 0.0, "padding": 0.0 } }))).unwrap();
            assert!(ui.render(win));
            let (top, bottom) = painted(&ui, win);
            assert!(top > 0 && bottom < height && (bottom - top) * 5 < height,
                "scale {scale}: one row should be a small band, painted {top}..{bottom} of {height}");
            matches_a_full_paint(&mut ui, win)
                .unwrap_or_else(|e| panic!("scale {scale}, label: {e}"));

            // The pointer comes onto a button: its hover look, a band again.
            let (x, y, w, h) = ui.widget_rect(win, 9).unwrap();
            ui.pointer_moved(win, x + w / 2.0, y + h / 2.0);
            assert!(ui.render(win));
            let (top, bottom) = painted(&ui, win);
            assert!(
                bottom - top < height,
                "scale {scale}: hover repainted the whole window"
            );
            matches_a_full_paint(&mut ui, win)
                .unwrap_or_else(|e| panic!("scale {scale}, hover: {e}"));

            // Typing into the field at the top.
            ui.focus(win, 2).unwrap();
            ui.text(win, "hello");
            if ui.render(win) {
                matches_a_full_paint(&mut ui, win)
                    .unwrap_or_else(|e| panic!("scale {scale}, typing: {e}"));
            }
        }
    }

    /// What a band cannot see is painted whole: a theme change moves no
    /// placement but changes every pixel, and a widget appearing changes
    /// the list's length.
    #[test]
    fn a_theme_change_or_a_new_widget_repaints_the_whole_window() {
        let _look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ui = WebUi::new(2.0, false);
        let win = rows_window(&mut ui);
        assert!(ui.render(win));
        let (_, height) = ui.frame_size(win).unwrap();
        ui.theme(true);
        assert!(ui.render(win));
        assert_eq!(painted(&ui, win), (0, height), "theme");
        ui.upsert(
            win,
            &node(
                40,
                Some(1),
                "text",
                json!({ "label": "new", "style": { "height": 36.0, "grow": 0.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        assert!(ui.render(win));
        assert_eq!(painted(&ui, win), (0, height), "a new widget");
    }

    /// A window that is one canvas, with `rgba` at the window's own pixels.
    fn canvas_window(ui: &mut WebUi, rgba: impl Fn(u32, u32) -> [u8; 4]) -> u64 {
        let win = ui.create_window("Canvas", 200, 100, (200, 100)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(
                1,
                None,
                "canvas",
                json!({ "style": { "grow": 1.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        let (w, h) = ui.frame_size(win).unwrap();
        let bytes: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| rgba(x, y))
            .collect();
        ui.set_image(win, 1, w, h, bytes).unwrap();
        win
    }

    /// What the painter itself makes of the frame now on screen.
    fn painter_rgba(ui: &WebUi, win: u64) -> Vec<u8> {
        let frame = &ui.frames[&ui.window_id(win).unwrap()];
        let (placements, interaction) = frame.shown.as_ref().unwrap();
        let mut argb = vec![0u32; frame.argb.len()];
        painter::paint_placements(
            &mut argb,
            frame.width,
            frame.height,
            ui.scale,
            placements,
            *interaction,
        );
        argb.iter()
            .flat_map(|w| [(w >> 16) as u8, (w >> 8) as u8, *w as u8, (w >> 24) as u8])
            .collect()
    }

    /// A window that is one opaque canvas goes to the screen by direct copy,
    /// and the copy is exactly what the painter would have made of it.
    #[test]
    fn a_full_window_canvas_is_copied_and_matches_the_painter() {
        let _look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ui = WebUi::new(2.0, false);
        let win = canvas_window(&mut ui, |x, y| [(x % 256) as u8, (y % 256) as u8, 77, 255]);
        assert!(ui.render(win));
        let id = ui.window_id(win).unwrap();
        assert!(
            ui.frames[&id].argb.iter().all(|w| *w == 0),
            "the painter ran: the copy path was not taken"
        );
        assert!(
            ui.frames[&id].rgba == painter_rgba(&ui, win),
            "the copy differs from the painter's frame"
        );

        // One translucent pixel: the painter's, because it samples those.
        let win = canvas_window(&mut ui, |x, y| {
            [10, 20, 30, if (x, y) == (5, 5) { 128 } else { 255 }]
        });
        assert!(ui.render(win));
        let id = ui.window_id(win).unwrap();
        assert!(
            ui.frames[&id].argb.iter().any(|w| *w != 0),
            "a translucent canvas skipped the painter"
        );
    }

    /// Input and redraw requests that change nothing on screen paint
    /// nothing, and a change after them still paints.
    #[test]
    fn a_frame_nothing_changed_is_not_painted_again() {
        let _look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ui = WebUi::new(2.0, false);
        let win = rows_window(&mut ui);
        assert!(ui.render(win));
        ui.request_redraw(win).unwrap();
        assert!(
            !ui.render(win),
            "a redraw with nothing changed repainted the window"
        );
        ui.wheel(win, 20.0, 600.0, 0.0, 5.0, 0);
        let _ = ui.render(win);
        ui.request_redraw(win).unwrap();
        assert!(
            !ui.render(win),
            "a second redraw with nothing changed repainted the window"
        );
        ui.upsert(win, &node(8, Some(1), "text",
            json!({ "label": "Row 8: changed", "style": { "height": 36.0, "grow": 0.0, "padding": 0.0 } }))).unwrap();
        assert!(ui.render(win), "a real change after them was not painted");
        matches_a_full_paint(&mut ui, win).unwrap();
    }

    fn drain(ui: &mut WebUi) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(e) = ui.next_event() {
            out.push(serde_json::from_str(&e).unwrap());
        }
        out
    }

    /// A phone-sized tab fits a 1280x720 window to itself; the app is told
    /// the size it got, the way a resize tells it, or a tap on a button it
    /// drew lands somewhere else (Long Light's pause button, IC-1009).
    #[test]
    fn a_window_the_tab_fits_tells_the_app_its_size() {
        let mut ui = WebUi::new(3.0, false);
        let win = ui.create_window("Glide", 812, 300, (1280, 720)).unwrap();
        ui.show_window(win).unwrap();
        let heard = drain(&mut ui);
        let resized: Vec<&Value> = heard.iter().filter(|e| e["tag"] == "resized").collect();
        assert_eq!(resized.len(), 1, "one resized event: {heard:?}");
        assert_eq!(resized[0]["val"]["width"], 812, "{:?}", resized[0]);
        assert_eq!(resized[0]["val"]["height"], 300, "{:?}", resized[0]);

        // A window that fits as asked hears nothing new.
        let mut ui = WebUi::new(2.0, false);
        let win = ui.create_window("Notes", 640, 480, (640, 480)).unwrap();
        ui.show_window(win).unwrap();
        assert!(
            drain(&mut ui).iter().all(|e| e["tag"] != "resized"),
            "no resize for a window that got its size"
        );
    }

    fn form(ui: &mut WebUi) -> u64 {
        let win = ui.create_window("Form", 320, 240, (320, 240)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(
                1,
                None,
                "stack",
                json!({ "style": { "grow": 0.0, "padding": 12.0 } }),
            ),
        )
        .unwrap();
        ui.upsert(
            win,
            &node(
                2,
                Some(1),
                "text-field",
                json!({ "label": "", "style": { "height": 32.0, "grow": 0.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        ui.upsert(
            win,
            &node(
                3,
                Some(1),
                "button",
                json!({ "label": "Add", "style": { "height": 32.0, "grow": 0.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        drain(ui);
        win
    }

    /// IC-1020: the word being composed is underlined in the focused field
    /// and nowhere else, and its caret moves along the text.
    #[test]
    fn a_word_being_composed_is_underlined_in_its_field() {
        let mut ui = WebUi::new(1.0, false);
        let win = form(&mut ui);
        let field = |label: &str| {
            node(
                2,
                Some(1),
                "text-field",
                json!({ "label": label, "style": { "height": 32.0, "grow": 0.0, "padding": 0.0 } }),
            )
        };
        assert!(ui.text_caret(win).is_empty(), "nothing is focused");
        ui.focus(win, 2).unwrap();
        let empty = ui.text_caret(win);
        ui.upsert(win, &field("aにほ")).unwrap();
        let typed = ui.text_caret(win);
        assert!(typed[0] > empty[0] && typed[3] > 4.0, "{empty:?} {typed:?}");
        assert!(ui.render(win));
        let id = ui.window_id(win).unwrap();
        let shown = |ui: &WebUi| {
            let (placements, _) = ui.frames[&id].shown.as_ref().unwrap();
            placements.iter().map(|p| p.composing).collect::<Vec<_>>()
        };
        assert!(shown(&ui).iter().all(Option::is_none));
        ui.composing(win, 2);
        assert!(ui.render(win), "the underline alone repaints");
        assert_eq!(shown(&ui).iter().flatten().collect::<Vec<_>>(), [&(1, 7)]);
        // More characters than the field holds yet: the app is still behind.
        ui.composing(win, 9);
        assert!(ui.render(win));
        assert_eq!(shown(&ui).iter().flatten().collect::<Vec<_>>(), [&(0, 7)]);
        ui.composing(win, 0);
        assert!(ui.render(win), "the underline goes");
        assert!(shown(&ui).iter().all(Option::is_none));
    }

    /// A press on the text field focuses it; typing goes to it as a key and
    /// then text; the frame paints at the tab's density.
    #[test]
    fn a_press_focuses_the_field_and_typing_reaches_it() {
        let mut ui = WebUi::new(2.0, false);
        let win = form(&mut ui);
        let (x, y, w, h) = ui.widget_rect(win, 2).expect("field");
        ui.pointer(win, x + w / 2.0, y + h / 2.0, 0, true, 0);
        ui.pointer(win, x + w / 2.0, y + h / 2.0, 0, false, 0);
        let events = drain(&mut ui);
        assert_eq!(events[0]["tag"], "pointer");
        assert_eq!(events[0]["val"]["widget"], "2");
        assert!(
            events
                .iter()
                .any(|e| e["tag"] == "focus-changed" && e["val"] == "2"),
            "{events:?}"
        );
        assert!(ui.text_focused(win));
        ui.key(win, "a", true, 0, Some("a"));
        let events = drain(&mut ui);
        assert_eq!(events[0]["tag"], "key");
        assert_eq!(events[0]["val"]["widget"], "2");
        assert_eq!(events[1], json!({ "tag": "text-input", "val": "a" }));
        assert!(ui.render(win));
        assert_eq!(ui.frame_size(win), Some((640, 480)));
        assert!(!ui.render(win), "a clean frame does not repaint");
    }

    /// A tap is a press and a release where the finger lifted; a finger
    /// that moves past the slop scrolls and presses nothing; the text
    /// field's rectangle is there for the page to raise the keyboard.
    #[test]
    fn a_tap_presses_and_a_drag_scrolls() {
        let mut ui = WebUi::new(1.0, false);
        let win = form(&mut ui);
        let (x, y, w, h) = ui.widget_rect(win, 3).expect("button");
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        ui.touch(win, "start", 7, cx, cy);
        assert!(drain(&mut ui).is_empty(), "nothing until it lifts");
        ui.touch(win, "move", 7, cx + 3.0, cy);
        ui.touch(win, "end", 7, cx + 3.0, cy);
        let events = drain(&mut ui);
        let pressed: Vec<_> = events
            .iter()
            .filter(|e| e["tag"] == "pointer")
            .map(|e| (e["val"]["widget"].clone(), e["val"]["pressed"].clone()))
            .collect();
        assert_eq!(
            pressed,
            [(json!("3"), json!(true)), (json!("3"), json!(false))],
            "{events:?}"
        );

        ui.touch(win, "start", 8, cx, cy);
        ui.touch(win, "move", 8, cx, cy - 20.0);
        ui.touch(win, "end", 8, cx, cy - 20.0);
        let events = drain(&mut ui);
        assert!(events.iter().all(|e| e["tag"] != "pointer"), "{events:?}");
        let wheel = events
            .iter()
            .find(|e| e["tag"] == "wheel")
            .expect("a scroll");
        assert_eq!(
            wheel["val"]["dy"],
            json!(20.0),
            "content follows the finger"
        );

        let rects = ui.text_rects(win);
        let (fx, fy, fw, fh) = ui.widget_rect(win, 2).unwrap();
        assert_eq!(rects, vec![fx, fy, fw, fh]);
    }

    /// On a canvas that lays itself out for the screen (a list, a table) a
    /// finger that moves scrolls, as it does in the Android Player; on a
    /// game's canvas, drawn at a design size, the same finger presses and
    /// drags, held, so the game can steer by it.
    #[test]
    fn a_finger_scrolls_a_document_canvas_and_drags_a_game_s() {
        for design in [false, true] {
            let mut ui = WebUi::new(1.0, false);
            let win = ui.create_window("Canvas", 390, 844, (390, 844)).unwrap();
            ui.show_window(win).unwrap();
            ui.set_root(
                win,
                &node(
                    1,
                    None,
                    "canvas",
                    json!({ "style": { "grow": 1.0, "padding": 0.0 } }),
                ),
            )
            .unwrap();
            let canvas = ui.canvas_bind(win, 1).unwrap();
            if design {
                ui.canvas_set_design(canvas, 480.0, 640.0).unwrap();
            } else {
                // A document asks its size and lays out for it: no design.
                ui.canvas_size(canvas).unwrap();
            }
            drain(&mut ui);
            ui.touch(win, "start", 7, 195.0, 600.0);
            for step in 1..=10 {
                ui.touch(win, "move", 7, 195.0, 600.0 - step as f32 * 30.0);
            }
            ui.touch(win, "end", 7, 195.0, 300.0);
            let events = drain(&mut ui);
            let wheel: f64 = events
                .iter()
                .filter(|e| e["tag"] == "wheel")
                .filter_map(|e| e["val"]["dy"].as_f64())
                .sum();
            let presses = events
                .iter()
                .filter(|e| e["tag"] == "pointer" && e["val"]["pressed"] == json!(true))
                .count();
            if design {
                assert_eq!(wheel, 0.0, "a game's drag scrolled: {events:?}");
                assert_eq!(presses, 1, "a game's finger presses at once: {events:?}");
                assert!(
                    ui.button_held(0)
                        || events
                            .iter()
                            .any(|e| e["tag"] == "pointer" && e["val"]["pressed"] == json!(false))
                );
            } else {
                assert!(
                    wheel > 250.0,
                    "the document did not scroll with the finger ({wheel}): {events:?}"
                );
                assert_eq!(presses, 0, "a scroll pressed the document: {events:?}");
            }
        }
    }

    /// A krate:gpu game draws its canvas through a hole in the frame and
    /// never sets a design size: the finger still presses and steers it,
    /// and `touches` says where the finger is while it is down.
    #[test]
    fn a_finger_steers_a_gpu_drawn_canvas_and_touches_reports_it() {
        let mut ui = WebUi::new(1.0, false);
        let win = ui.create_window("Glide", 390, 844, (390, 844)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(
                1,
                None,
                "canvas",
                json!({ "style": { "grow": 1.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        drain(&mut ui);
        assert!(
            ui.surface_hole(win, 1, true),
            "the canvas becomes a GPU hole"
        );
        assert!(ui.touches(win).is_empty(), "no finger yet");
        ui.touch(win, "start", 4, 195.0, 600.0);
        for step in 1..=10 {
            ui.touch(win, "move", 4, 195.0 + step as f32 * 9.0, 600.0);
        }
        assert_eq!(
            ui.touches(win),
            vec![(4, 285.0, 600.0)],
            "the finger, where it is now"
        );
        let held = ui.button_held(0);
        ui.touch(win, "end", 4, 285.0, 600.0);
        let events = drain(&mut ui);
        let wheel: f64 = events
            .iter()
            .filter(|e| e["tag"] == "wheel")
            .filter_map(|e| e["val"]["dx"].as_f64())
            .sum();
        let presses = events
            .iter()
            .filter(|e| e["tag"] == "pointer" && e["val"]["pressed"] == json!(true))
            .count();
        assert_eq!(wheel, 0.0, "a drag on a GPU canvas scrolled: {events:?}");
        assert_eq!(presses, 1, "the finger presses at once: {events:?}");
        assert!(held, "the press is held while the finger is down");
        assert!(ui.touches(win).is_empty(), "the finger lifted");
    }

    /// IC-1010: a game's stick and look are two thumbs at once. Every
    /// finger is reported, each where it is, and a second finger's tap that
    /// lands and lifts between two reads is still seen once.
    #[test]
    fn touches_reports_every_finger() {
        let mut ui = WebUi::new(1.0, false);
        let win = ui.create_window("Thumbs", 844, 390, (844, 390)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(1, None, "canvas", json!({ "style": { "grow": 1.0 } })),
        )
        .unwrap();
        drain(&mut ui);
        ui.touch(win, "start", 1, 100.0, 300.0);
        ui.touch(win, "start", 2, 700.0, 200.0);
        ui.touch(win, "move", 1, 120.0, 280.0);
        ui.touch(win, "move", 2, 650.0, 210.0);
        assert_eq!(
            ui.touches(win),
            vec![(1, 120.0, 280.0), (2, 650.0, 210.0)],
            "both thumbs, each where it is"
        );
        ui.touch(win, "start", 3, 760.0, 60.0);
        ui.touch(win, "end", 3, 760.0, 60.0);
        assert_eq!(ui.touches(win).len(), 3, "a quick tap is seen once");
        assert_eq!(ui.touches(win).len(), 2, "and then it is gone");
        ui.touch(win, "end", 2, 650.0, 210.0);
        assert_eq!(ui.touches(win), vec![(1, 120.0, 280.0)]);
    }

    /// Scroll steps queued behind each other reach the app as one, summed,
    /// and the event after them still arrives, in order.
    #[test]
    fn scroll_steps_waiting_together_arrive_as_one() {
        let mut ui = WebUi::new(1.0, false);
        let win = rows_window(&mut ui);
        drain(&mut ui);
        for _ in 0..5 {
            ui.wheel(win, 100.0, 300.0, 0.0, 12.0, 0);
        }
        ui.key(win, "a", true, 0, None);
        ui.wheel(win, 100.0, 300.0, 0.0, 7.0, 0);
        let events = drain(&mut ui);
        let tags: Vec<_> = events
            .iter()
            .map(|e| e["tag"].as_str().unwrap_or("").to_string())
            .collect();
        assert_eq!(tags, ["wheel", "key", "wheel"], "{events:?}");
        assert_eq!(
            events[0]["val"]["dy"],
            json!(60.0),
            "five steps of 12, summed"
        );
        assert_eq!(
            events[2]["val"]["dy"],
            json!(7.0),
            "a step after another event stays its own"
        );
    }

    /// A game that fixed its coordinates asks where the pointer is in those
    /// coordinates, the same numbers its pointer events carry (K-1176): a
    /// 480x640 game on a 390x844 phone is scaled by 0.8125 and centred.
    #[test]
    fn the_pointer_position_is_in_the_game_s_own_coordinates() {
        let mut ui = WebUi::new(1.0, false);
        let win = ui.create_window("Game", 390, 844, (390, 844)).unwrap();
        ui.show_window(win).unwrap();
        ui.set_root(
            win,
            &node(
                1,
                None,
                "canvas",
                json!({ "style": { "grow": 1.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        drain(&mut ui);
        let canvas = ui.canvas_bind(win, 1).unwrap();
        let (cw, ch) = ui.canvas_size(canvas).unwrap();
        assert_eq!((cw, ch), (390.0, 844.0), "the canvas fills the phone");
        ui.canvas_set_design(canvas, 480.0, 640.0).unwrap();
        let k = 390.0 / 480.0;
        let oy = (844.0 - 640.0 * k) / 2.0;
        ui.pointer_moved(win, 195.0, oy + 320.0 * k);
        let (x, y) = ui.position(win).expect("over the window");
        assert!(
            (x - 240.0).abs() < 0.01 && (y - 320.0).abs() < 0.01,
            "({x}, {y})"
        );
        // The pointer event at the same place says the same.
        ui.pointer(win, 195.0, oy + 320.0 * k, 0, true, 0);
        let pressed = drain(&mut ui)
            .into_iter()
            .find(|e| e["tag"] == "pointer")
            .expect("a press");
        assert_eq!(
            (pressed["val"]["x"].as_f64(), pressed["val"]["y"].as_f64()),
            (Some(x as f64), Some(y as f64))
        );
    }

    /// Enter on a focused button presses it, after the key.
    #[test]
    fn enter_on_a_focused_button_presses_it() {
        let mut ui = WebUi::new(1.0, false);
        let win = form(&mut ui);
        ui.focus(win, 3).unwrap();
        drain(&mut ui);
        ui.key(win, "Enter", true, 0, None);
        let events = drain(&mut ui);
        let tags: Vec<_> = events
            .iter()
            .map(|e| e["tag"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(tags, ["key", "pointer", "pointer"], "{events:?}");
        assert_eq!(events[1]["val"]["widget"], "3");
        assert_eq!(events[1]["val"]["pressed"], true);
        assert_eq!(events[2]["val"]["pressed"], false);
    }

    /// A wheel over a long list scrolls it host-side, and the app still
    /// hears the wheel.
    #[test]
    fn a_wheel_scrolls_a_long_list() {
        let mut ui = WebUi::new(1.0, false);
        let win = ui.create_window("List", 200, 200, (200, 200)).unwrap();
        ui.set_root(win, &node(1, None, "stack", json!({})))
            .unwrap();
        ui.upsert(
            win,
            &node(
                2,
                Some(1),
                "scroll",
                json!({ "style": { "height": 150.0, "grow": 0.0, "padding": 0.0 } }),
            ),
        )
        .unwrap();
        for i in 0..40u64 {
            ui.upsert(win, &node(10 + i, Some(2), "text", json!({ "label": format!("Row {i}"), "style": { "height": 20.0, "grow": 0.0, "padding": 0.0 } })))
                .unwrap();
        }
        drain(&mut ui);
        let before = ui.widget_rect(win, 10).unwrap().1;
        ui.wheel(win, 50.0, 50.0, 0.0, 60.0, 0);
        let after = ui.widget_rect(win, 10).unwrap().1;
        assert_eq!(after, before - 60.0);
        let events = drain(&mut ui);
        assert_eq!(events[0]["tag"], "wheel");
        assert!(ui.render(win));
    }

    /// Light and dark follow the browser: the background changes and the app
    /// hears `theme-changed`.
    #[test]
    fn dark_mode_follows_the_browser() {
        let _look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ui = WebUi::new(1.0, false);
        let win = form(&mut ui);
        ui.render(win);
        let light = ui.frame(win).unwrap()[..4].to_vec();
        ui.theme(true);
        assert_eq!(
            drain(&mut ui),
            vec![json!({ "tag": "theme-changed", "val": "dark" })]
        );
        assert!(ui.render(win));
        let dark = ui.frame(win).unwrap()[..4].to_vec();
        assert!(
            u32::from(dark[0]) + u32::from(dark[1]) < u32::from(light[0]) + u32::from(light[1])
        );
        ui.theme(false);
    }

    /// A node that breaks the shared rules is refused in the WIT's words.
    #[test]
    fn a_bad_node_is_refused_in_the_wit_shape() {
        let mut ui = WebUi::new(1.0, false);
        let win = ui.create_window("x", 10, 10, (10, 10)).unwrap();
        let err = ui
            .set_root(
                win,
                &node(
                    1,
                    None,
                    "button",
                    json!({ "textCursor": { "cursor": 0, "anchor": 0 } }),
                ),
            )
            .unwrap_err();
        assert_eq!(err["tag"], "unsupported");
        assert!(err["val"].as_str().unwrap().contains("caret"));
        assert_eq!(
            ui.upsert(99, &node(2, Some(1), "text", json!({})))
                .unwrap_err()["tag"],
            "invalid-window"
        );
    }

    #[test]
    fn dom_keys_become_krate_key_names() {
        assert_eq!(key_name(" ").as_deref(), Some("Space"));
        assert_eq!(key_name("Enter").as_deref(), Some("Enter"));
        assert_eq!(key_name("ArrowLeft").as_deref(), Some("ArrowLeft"));
        assert_eq!(key_name("q").as_deref(), Some("q"));
        assert_eq!(key_name("Dead"), None);
        assert_eq!(key_name("MediaPlayPause"), None);
    }
}
