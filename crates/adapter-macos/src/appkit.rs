//! Opt-in AppKit window prototype for the macOS adapter.
//!
//! The default macOS adapter still uses the headless draft backend. This module
//! is the first native path behind the checked handle handoff: it creates an
//! AppKit `NSWindow`, keeps that object alive, and binds its raw pointer to a
//! stable Krate `WindowId`.

use krate_adapter_common::ui::{
    ImagePixels, Modifiers, NativeWindowHandle, PointerButton, PointerEvent, UiAdapter,
    UiAdapterError, WidgetId, WidgetKind, WindowAdapter, WindowBackendKind, WindowId,
    WindowOptions, WindowSize,
};
use std::sync::Arc;

use crate::MacosUiAdapter;

/// Placement of one widget inside an AppKit content view.
///
/// Coordinates are logical Krate layout units with a top-left origin, exactly
/// as `LayoutSnapshot` reports them. AppKit uses a bottom-left origin, so the
/// lowering path flips Y with [`AppKitWidgetPlacement::appkit_origin_y`].
#[derive(Debug, Clone, PartialEq)]
pub struct AppKitWidgetPlacement {
    widget: WidgetId,
    kind: WidgetKind,
    label: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// A passive kind (Text) that should still be clickable, because it is a
    /// row inside a list. Lowered as a borderless button so clicks route back.
    clickable: bool,
    /// Selected state, used to tint the active list row.
    checked: Option<bool>,
    /// Semantic role from the widget node; used to pick native typography.
    role: Option<String>,
    /// Decoded picture for an image widget, shared rather than copied.
    pixels: Option<Arc<ImagePixels>>,
}

impl AppKitWidgetPlacement {
    /// Widget kinds the first AppKit lowering pass supports natively.
    /// Widget kinds this host will accept for lowering.
    ///
    /// This is the gate an app actually hits: a kind missing here is refused
    /// before the lowering match is ever reached, so it must stay in step with
    /// the arms below. `docs/book/src/reference/widget-parity.md` is generated
    /// from this list and the drawn painter's equivalent, and CI fails when the
    /// published table drifts from either.
    pub fn kind_supported(kind: WidgetKind) -> bool {
        matches!(
            kind,
            WidgetKind::Button
                | WidgetKind::Checkbox
                | WidgetKind::Radio
                | WidgetKind::Switch
                | WidgetKind::Progress
                | WidgetKind::Slider
                | WidgetKind::TextField
                | WidgetKind::Text
                | WidgetKind::TextArea
                | WidgetKind::ListView
                | WidgetKind::TreeView
                | WidgetKind::Canvas
                | WidgetKind::Image
                | WidgetKind::Scroll
                | WidgetKind::Stack
                | WidgetKind::Grid
                | WidgetKind::Tabs
                | WidgetKind::Overlay
        )
    }

    /// Create a validated widget placement for native AppKit lowering.
    pub fn new(
        widget: WidgetId,
        kind: WidgetKind,
        label: Option<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Result<Self, UiAdapterError> {
        if !Self::kind_supported(kind) {
            return Err(UiAdapterError::Unsupported(format!(
                "AppKit lowering does not support {kind:?} yet"
            )));
        }
        for (name, value) in [("x", x), ("y", y), ("width", width), ("height", height)] {
            if !value.is_finite() || value < 0.0 {
                return Err(UiAdapterError::Unsupported(format!(
                    "AppKit widget placement {name} must be finite and non-negative, got {value}"
                )));
            }
        }
        // A zero-size widget is clamped to one pixel, not refused. The winit
        // adapters already clamp (inner.width.max(1)); macOS used to error,
        // which meant the same app -- a Text laid out to zero height, say --
        // crashed on a Mac and rendered a sliver on Windows. Different
        // behaviour from the same bundle is the one thing Krate exists to
        // prevent, so all three now do the same survivable thing: show a
        // widget too small to see rather than take down the app.
        let width = width.max(1.0);
        let height = height.max(1.0);

        Ok(Self {
            widget,
            kind,
            label,
            x,
            y,
            width,
            height,
            clickable: false,
            checked: None,
            role: None,
            pixels: None,
        })
    }

    /// Return the stable widget id this placement lowers.
    pub fn widget(&self) -> WidgetId {
        self.widget
    }

    /// Return the widget kind this placement lowers.
    pub fn kind(&self) -> WidgetKind {
        self.kind
    }

    /// Return the label or text content for the native control.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Replace the label, used to carry a person's in-progress typing across
    /// a re-lower rather than reverting the control to the guest's copy.
    pub fn with_label(mut self, label: String) -> Self {
        self.label = Some(label);
        self
    }

    /// Mark a passive placement clickable (a list row) so it lowers as a button.
    pub fn with_clickable(mut self, clickable: bool) -> Self {
        self.clickable = clickable;
        self
    }

    /// Carry selected state so a lowered list row can be tinted active.
    pub fn with_checked(mut self, checked: Option<bool>) -> Self {
        self.checked = checked;
        self
    }

    /// Carry a decoded picture for an image widget.
    pub fn with_pixels(mut self, pixels: Option<Arc<ImagePixels>>) -> Self {
        self.pixels = pixels;
        self
    }

    /// The picture this placement draws, if it is an image widget.
    pub fn pixels(&self) -> Option<&ImagePixels> {
        self.pixels.as_deref()
    }

    /// Selected state for a list row, if any.
    pub fn checked(&self) -> Option<bool> {
        self.checked
    }

    /// Carry the node's semantic role so lowering can style natively.
    pub fn with_role(mut self, role: Option<String>) -> Self {
        self.role = role;
        self
    }

    /// Semantic role, if the node declared one.
    pub fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }

    /// Return the logical top-left rectangle as `(x, y, width, height)`.
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.width, self.height)
    }

    /// Convert the top-left logical Y into an AppKit bottom-left frame origin.
    pub fn appkit_origin_y(&self, content_height: f32) -> f32 {
        content_height - (self.y + self.height)
    }
}

/// Result of one native AppKit widget lowering pass.
#[derive(Debug, Clone, PartialEq)]
pub struct AppKitWidgetSurfaceSnapshot {
    /// Krate window that owns the lowered widgets.
    pub window: WindowId,
    /// Widgets lowered to native AppKit controls, in placement order.
    pub lowered: Vec<WidgetId>,
}

/// FIFO callback queue used by the real AppKit delegate object.
///
/// AppKit owns the timing of native callbacks. Krate drains this queue from
/// the Rust session object and then feeds the existing delegate bridge.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AppKitWindowDelegateQueue {
    callbacks: Vec<AppKitWindowDelegateCallback>,
}

impl AppKitWindowDelegateQueue {
    /// Create an empty delegate callback queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue one callback reported by AppKit.
    pub fn push(&mut self, callback: AppKitWindowDelegateCallback) {
        self.callbacks.push(callback);
    }

    /// Return the number of callbacks waiting to be drained.
    pub fn len(&self) -> usize {
        self.callbacks.len()
    }

    /// Return whether the queue has no pending callbacks.
    pub fn is_empty(&self) -> bool {
        self.callbacks.is_empty()
    }

    /// Drain queued callbacks in AppKit delivery order.
    pub fn drain(&mut self) -> Vec<AppKitWindowDelegateCallback> {
        self.callbacks.drain(..).collect()
    }
}

/// Small native AppKit backend used by the first Phase 3 macOS prototype.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AppKitWindowBackend;

/// Current state read from an owned AppKit window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitWindowSnapshot {
    pub visible: bool,
    pub focused: bool,
    pub size: WindowSize,
    pub scale: f32,
}

/// RGBA color used by the first AppKit draw-surface scaffold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitColor {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl AppKitColor {
    /// Default Krate blue used by early drawing-surface tests.
    pub const KRATE_BLUE: Self = Self {
        red: 0.075,
        green: 0.263,
        blue: 0.859,
        alpha: 1.0,
    };

    /// Create a validated color with channels from 0.0 to 1.0.
    pub fn new(red: f32, green: f32, blue: f32, alpha: f32) -> Result<Self, UiAdapterError> {
        validate_color_channel("red", red)?;
        validate_color_channel("green", green)?;
        validate_color_channel("blue", blue)?;
        validate_color_channel("alpha", alpha)?;
        Ok(Self {
            red,
            green,
            blue,
            alpha,
        })
    }
}

/// One frame described by the early AppKit drawing-surface state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitDrawFrame {
    pub window: WindowId,
    pub size: WindowSize,
    pub scale: f32,
    pub clear_color: AppKitColor,
    pub frame_index: u64,
}

/// State returned after an AppKit draw view is attached to a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitDrawViewSurfaceSnapshot {
    pub window: WindowId,
    pub native_view_handle: u64,
    pub frame: AppKitDrawFrame,
    pub needs_display: bool,
}

/// Small AppKit drawing-surface state used before real pixels are painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitDrawSurfaceState {
    window: WindowId,
    size: WindowSize,
    scale: f32,
    clear_color: AppKitColor,
    frame_index: u64,
    redraws_requested: u64,
}

impl AppKitDrawSurfaceState {
    /// Create drawing-surface state for one AppKit-backed Krate window.
    pub fn new(
        window: WindowId,
        size: WindowSize,
        scale: f32,
        clear_color: AppKitColor,
    ) -> Result<Self, UiAdapterError> {
        validate_scale_factor(scale)?;
        Ok(Self {
            window,
            size,
            scale,
            clear_color,
            frame_index: 0,
            redraws_requested: 0,
        })
    }

    /// Create drawing-surface state from a native AppKit snapshot.
    pub fn from_snapshot(
        window: WindowId,
        snapshot: AppKitWindowSnapshot,
        clear_color: AppKitColor,
    ) -> Result<Self, UiAdapterError> {
        Self::new(window, snapshot.size, snapshot.scale, clear_color)
    }

    /// Return the Krate window this surface belongs to.
    pub fn window(&self) -> WindowId {
        self.window
    }

    /// Return the logical surface size.
    pub fn size(&self) -> WindowSize {
        self.size
    }

    /// Return the current display scale for this surface.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Return the clear color recorded for the next frame.
    pub fn clear_color(&self) -> AppKitColor {
        self.clear_color
    }

    /// Return the last recorded frame index.
    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }

    /// Return how many redraw requests this surface has queued.
    pub fn redraws_requested(&self) -> u64 {
        self.redraws_requested
    }

    /// Update the logical surface size after a native resize event.
    pub fn resize(&mut self, size: WindowSize) {
        self.size = size;
    }

    /// Update the display scale after a native scale-change event.
    pub fn scale_changed(&mut self, scale: f32) -> Result<(), UiAdapterError> {
        validate_scale_factor(scale)?;
        self.scale = scale;
        Ok(())
    }

    /// Queue a redraw through the same AppKit delegate bridge used by native views.
    pub fn request_redraw(
        &mut self,
        bridge: &AppKitWindowDelegateBridge,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        event_state: &mut AppKitWindowEventState,
    ) -> Result<(), UiAdapterError> {
        bridge
            .handle_callback(
                backend,
                adapter,
                event_state,
                AppKitWindowDelegateCallback::ViewNeedsDisplay,
            )
            .map(|_| ())?;
        self.redraws_requested = self.redraws_requested.saturating_add(1);
        Ok(())
    }

    /// Record one frame description for the future AppKit view painter.
    pub fn record_frame(&mut self) -> AppKitDrawFrame {
        self.frame_index = self.frame_index.saturating_add(1);
        AppKitDrawFrame {
            window: self.window,
            size: self.size,
            scale: self.scale,
            clear_color: self.clear_color,
            frame_index: self.frame_index,
        }
    }
}

/// Native AppKit event shape accepted by the first callback bridge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AppKitWindowNativeEvent {
    CloseRequested,
    Resized(WindowSize),
    Focused(bool),
    ScaleChanged(f32),
    RedrawRequested,
    Snapshot(AppKitWindowSnapshot),
    WidgetActivated(WidgetId),
}

/// Delegate callback shape the real AppKit object will translate into Rust.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AppKitWindowDelegateCallback {
    WindowShouldClose,
    WindowDidResize(WindowSize),
    WindowDidBecomeKey,
    WindowDidResignKey,
    WindowDidChangeBackingScale(f32),
    ViewNeedsDisplay,
    Snapshot(AppKitWindowSnapshot),
    WidgetActivated(WidgetId),
}

/// Small Rust bridge that keeps Objective-C delegate methods thin.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AppKitWindowDelegateBridge;

impl AppKitWindowDelegateBridge {
    /// Queue one delegate callback into the tested native event state.
    pub fn handle_callback(
        &self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        state: &mut AppKitWindowEventState,
        callback: AppKitWindowDelegateCallback,
    ) -> Result<Option<AppKitWindowSnapshot>, UiAdapterError> {
        let event = match callback {
            AppKitWindowDelegateCallback::WindowShouldClose => {
                AppKitWindowNativeEvent::CloseRequested
            }
            AppKitWindowDelegateCallback::WindowDidResize(size) => {
                AppKitWindowNativeEvent::Resized(size)
            }
            AppKitWindowDelegateCallback::WindowDidBecomeKey => {
                AppKitWindowNativeEvent::Focused(true)
            }
            AppKitWindowDelegateCallback::WindowDidResignKey => {
                AppKitWindowNativeEvent::Focused(false)
            }
            AppKitWindowDelegateCallback::WindowDidChangeBackingScale(scale) => {
                AppKitWindowNativeEvent::ScaleChanged(scale)
            }
            AppKitWindowDelegateCallback::ViewNeedsDisplay => {
                AppKitWindowNativeEvent::RedrawRequested
            }
            AppKitWindowDelegateCallback::Snapshot(snapshot) => {
                AppKitWindowNativeEvent::Snapshot(snapshot)
            }
            AppKitWindowDelegateCallback::WidgetActivated(widget) => {
                AppKitWindowNativeEvent::WidgetActivated(widget)
            }
        };

        state.handle_native_event(backend, adapter, event)
    }
}

/// One non-blocking unit of AppKit event-loop work.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AppKitWindowEventLoopStep {
    snapshot: Option<AppKitWindowSnapshot>,
    callbacks: Vec<AppKitWindowDelegateCallback>,
    request_redraw: bool,
}

impl AppKitWindowEventLoopStep {
    /// Create an empty AppKit event-loop step.
    pub fn new() -> Self {
        Self::default()
    }

    /// Include a fresh native window snapshot in this event-loop step.
    pub fn with_snapshot(mut self, snapshot: AppKitWindowSnapshot) -> Self {
        self.snapshot = Some(snapshot);
        self
    }

    /// Include delegate callbacks collected by AppKit in this event-loop step.
    pub fn with_callbacks(
        mut self,
        callbacks: impl IntoIterator<Item = AppKitWindowDelegateCallback>,
    ) -> Self {
        self.callbacks.extend(callbacks);
        self
    }

    /// Ask the shared event queue for a redraw during this event-loop step.
    pub fn with_redraw_request(mut self) -> Self {
        self.request_redraw = true;
        self
    }

    /// Apply this step to one AppKit event-state object.
    pub fn apply_to_event_state(
        &self,
        bridge: &AppKitWindowDelegateBridge,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        state: &mut AppKitWindowEventState,
    ) -> Result<AppKitWindowEventLoopStepReport, UiAdapterError> {
        if let Some(snapshot) = self.snapshot {
            state.sync_snapshot(backend, adapter, snapshot)?;
        }

        let mut callbacks_handled = 0;
        for callback in self.callbacks.iter().copied() {
            bridge.handle_callback(backend, adapter, state, callback)?;
            callbacks_handled += 1;
        }

        if self.request_redraw {
            state.handle_native_event(
                backend,
                adapter,
                AppKitWindowNativeEvent::RedrawRequested,
            )?;
        }

        Ok(AppKitWindowEventLoopStepReport {
            callbacks_handled,
            snapshot: state.last_snapshot(),
            redraw_requested: self.request_redraw,
        })
    }
}

/// Result from one non-blocking AppKit event-loop step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitWindowEventLoopStepReport {
    pub callbacks_handled: usize,
    pub snapshot: Option<AppKitWindowSnapshot>,
    pub redraw_requested: bool,
}

/// Small driver for the opt-in AppKit event-loop prototype.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AppKitWindowEventLoopDriver {
    bridge: AppKitWindowDelegateBridge,
}

impl AppKitWindowEventLoopDriver {
    /// Create a driver that translates AppKit callbacks through the Rust bridge.
    pub fn new() -> Self {
        Self {
            bridge: AppKitWindowDelegateBridge,
        }
    }

    /// Run one explicit event-loop step against a testable event-state object.
    pub fn run_step_for_state(
        &self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        state: &mut AppKitWindowEventState,
        step: &AppKitWindowEventLoopStep,
    ) -> Result<AppKitWindowEventLoopStepReport, UiAdapterError> {
        step.apply_to_event_state(&self.bridge, backend, adapter, state)
    }

    /// Poll one owned AppKit session without blocking.
    pub fn pump_session_once(
        &self,
        session: &mut AppKitWindowSession,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<AppKitWindowEventLoopStepReport, UiAdapterError> {
        // Dispatch pending NSApplication events first so real mouse and
        // keyboard input reaches the native views before state is read.
        session.window().pump_app_events()?;
        session.show_waiting()?;
        session.refresh(backend, adapter)?;
        let callbacks_handled =
            session.drain_native_delegate_callbacks(&self.bridge, backend, adapter)?;

        Ok(AppKitWindowEventLoopStepReport {
            callbacks_handled,
            snapshot: session.last_snapshot(),
            redraw_requested: false,
        })
    }
}

/// Mutable native event-loop state for one AppKit-backed Krate window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitWindowEventState {
    id: WindowId,
    last_snapshot: Option<AppKitWindowSnapshot>,
}

impl AppKitWindowEventState {
    /// Create event-loop state for an AppKit-backed Krate window.
    pub fn new(id: WindowId) -> Self {
        Self {
            id,
            last_snapshot: None,
        }
    }

    /// Return the Krate window id this state belongs to.
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// Return the last native snapshot observed by this state object.
    pub fn last_snapshot(&self) -> Option<AppKitWindowSnapshot> {
        self.last_snapshot
    }

    /// Refresh this state from a full AppKit snapshot.
    pub fn sync_snapshot(
        &mut self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        snapshot: AppKitWindowSnapshot,
    ) -> Result<AppKitWindowSnapshot, UiAdapterError> {
        let snapshot =
            backend.sync_snapshot_for_id(adapter, self.id, snapshot, self.last_snapshot)?;
        self.last_snapshot = Some(snapshot);
        Ok(snapshot)
    }

    /// Queue a native event reported by an AppKit callback.
    pub fn handle_native_event(
        &mut self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        event: AppKitWindowNativeEvent,
    ) -> Result<Option<AppKitWindowSnapshot>, UiAdapterError> {
        match event {
            AppKitWindowNativeEvent::CloseRequested => {
                backend.report_close_requested_for_id(adapter, self.id)?;
                Ok(self.last_snapshot)
            }
            AppKitWindowNativeEvent::Resized(size) => {
                backend.report_resized_for_id(adapter, self.id, size)?;
                self.last_snapshot = self.last_snapshot.map(|mut snapshot| {
                    snapshot.size = size;
                    snapshot
                });
                Ok(self.last_snapshot)
            }
            AppKitWindowNativeEvent::Focused(focused) => {
                backend.report_focused_for_id(adapter, self.id, focused)?;
                self.last_snapshot = self.last_snapshot.map(|mut snapshot| {
                    snapshot.focused = focused;
                    snapshot
                });
                Ok(self.last_snapshot)
            }
            AppKitWindowNativeEvent::ScaleChanged(scale) => {
                backend.report_scale_changed_for_id(adapter, self.id, scale)?;
                self.last_snapshot = self.last_snapshot.map(|mut snapshot| {
                    snapshot.scale = scale;
                    snapshot
                });
                Ok(self.last_snapshot)
            }
            AppKitWindowNativeEvent::RedrawRequested => {
                backend.report_redraw_requested_for_id(adapter, self.id)?;
                Ok(self.last_snapshot)
            }
            AppKitWindowNativeEvent::Snapshot(snapshot) => {
                self.sync_snapshot(backend, adapter, snapshot).map(Some)
            }
            AppKitWindowNativeEvent::WidgetActivated(widget) => {
                backend.report_widget_activated_for_id(adapter, self.id, widget)?;
                Ok(self.last_snapshot)
            }
        }
    }
}

/// Owned AppKit window plus the last native state seen by Krate.
pub struct AppKitWindowSession {
    window: AppKitWindowPrototype,
    event_state: AppKitWindowEventState,
    native_delegate: Option<AppKitWindowNativeDelegate>,
    widget_surface: Option<AppKitWidgetSurface>,
    /// What the app last asked to show while a word was being composed in one
    /// of its text fields: shown once the word is done (IC-1020).
    waiting: Option<Vec<AppKitWidgetPlacement>>,
}

impl AppKitWindowSession {
    /// Return the stable Krate window id for this native window session.
    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Return the opaque native AppKit handle attached to this session.
    pub fn native_handle(&self) -> NativeWindowHandle {
        self.window.native_handle()
    }

    /// Return the most recent native state snapshot observed by this session.
    pub fn last_snapshot(&self) -> Option<AppKitWindowSnapshot> {
        self.event_state.last_snapshot()
    }

    /// Return the owned AppKit window prototype.
    pub fn window(&self) -> &AppKitWindowPrototype {
        &self.window
    }

    /// Return whether this session has a real AppKit delegate installed.
    pub fn has_native_delegate(&self) -> bool {
        self.native_delegate.is_some()
    }

    /// Install the real AppKit window delegate for this session.
    pub fn install_native_delegate(&mut self) -> Result<(), UiAdapterError> {
        self.native_delegate = Some(self.window.install_native_delegate()?);
        Ok(())
    }

    /// Lower validated widget placements into native AppKit controls.
    ///
    /// Requires the native delegate first, because button activations reuse
    /// the same callback queue the delegate writes to.
    pub fn lower_widget_placements(
        &mut self,
        placements: &[AppKitWidgetPlacement],
    ) -> Result<AppKitWidgetSurfaceSnapshot, UiAdapterError> {
        // Lowering makes text fields anew, and with them would go the word a
        // person is in the middle of composing. It waits for the word.
        if let Some(surface) = &self.widget_surface {
            if surface.composing().is_some() {
                self.waiting = Some(placements.to_vec());
                return Ok(surface.snapshot());
            }
        }
        self.waiting = None;
        let delegate = self.native_delegate.as_ref().ok_or_else(|| {
            UiAdapterError::Unsupported(
                "AppKit widget lowering needs the native delegate installed first".to_string(),
            )
        })?;

        // The guest owns editable text now: it receives every native edit via
        // text-changed and re-lowers with the authoritative value, so the
        // placement label always wins. An earlier "preserve the live control
        // text across a re-lower" heuristic lived here; it caused typed text to
        // ghost behind the control's own value, because both the guest label
        // and the retained live text were applied. Trusting the guest label is
        // correct precisely because text-changed keeps the guest in sync.
        // Remove the previous control set before adding the new one, or old
        // controls linger on screen under the new ones and overlap.
        // Hand the previous surface to the lowering so it can reuse matching
        // native views instead of building a fresh set every frame. A canvas
        // game re-lowers 60 times a second; recreating its full-window
        // NSImageView (and the CGImage AppKit caches for it) each time made
        // CoreAnimation retain thousands of images and drove RSS into the
        // gigabytes. Reuse turns a frame into a single setImage: call.
        let previous = self.widget_surface.take();
        let surface = self
            .window
            .lower_widget_placements(placements, delegate, previous)?;
        let snapshot = surface.snapshot();
        self.widget_surface = Some(surface);
        Ok(snapshot)
    }

    /// Return the last widget lowering result, if any.
    pub fn widget_surface_snapshot(&self) -> Option<AppKitWidgetSurfaceSnapshot> {
        self.widget_surface
            .as_ref()
            .map(AppKitWidgetSurface::snapshot)
    }

    /// Show what waited for a composed word, now that it is done. A field
    /// keeps the text it has: the app has not heard of the word yet.
    fn show_waiting(&mut self) -> Result<(), UiAdapterError> {
        let composing = |s: &AppKitWidgetSurface| s.composing().is_some();
        if self.waiting.is_none() || self.widget_surface.as_ref().is_some_and(composing) {
            return Ok(());
        }
        let mut placements = self.waiting.take().unwrap_or_default();
        for placement in &mut placements {
            if matches!(placement.kind, WidgetKind::TextField | WidgetKind::TextArea) {
                if let Ok(text) = self.widget_text(placement.widget) {
                    placement.label = Some(text);
                }
            }
        }
        self.lower_widget_placements(&placements).map(|_| ())
    }

    /// The text field a word is being composed in.
    pub fn composing_widget(&self) -> Option<WidgetId> {
        self.widget_surface.as_ref()?.composing()
    }

    fn widget_surface(&self) -> Result<&AppKitWidgetSurface, UiAdapterError> {
        self.widget_surface.as_ref().ok_or_else(|| {
            UiAdapterError::Unsupported(
                "this AppKit session has no lowered widget surface".to_string(),
            )
        })
    }

    /// Trigger a lowered native button exactly as a physical click would.
    pub fn perform_widget_click(&self, widget: WidgetId) -> Result<(), UiAdapterError> {
        self.widget_surface()?.perform_click(widget)
    }

    /// Set the text content of a lowered native text field or label.
    pub fn set_widget_text(&self, widget: WidgetId, text: &str) -> Result<(), UiAdapterError> {
        self.widget_surface()?.set_text(widget, text)
    }

    /// Read the current text content of a lowered native control.
    pub fn widget_text(&self, widget: WidgetId) -> Result<String, UiAdapterError> {
        self.widget_surface()?.text(widget)
    }

    /// Widgets lowered to controls a person can type into.
    pub fn editable_widgets(&self) -> Vec<WidgetId> {
        self.widget_surface()
            .map(|surface| surface.editable_widgets())
            .unwrap_or_default()
    }

    /// Show the native window through AppKit and the shared Krate adapter.
    pub fn show(
        &self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<(), UiAdapterError> {
        backend.show_window(adapter, &self.window)
    }

    /// Refresh native window state into the shared event queue.
    pub fn refresh(
        &mut self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<AppKitWindowSnapshot, UiAdapterError> {
        let snapshot = self.window.snapshot()?;
        self.event_state.sync_snapshot(backend, adapter, snapshot)
    }

    /// Queue a native AppKit event into the shared Krate event stream.
    pub fn handle_native_event(
        &mut self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        event: AppKitWindowNativeEvent,
    ) -> Result<Option<AppKitWindowSnapshot>, UiAdapterError> {
        self.event_state
            .handle_native_event(backend, adapter, event)
    }

    /// Queue a native AppKit delegate callback into the shared event stream.
    pub fn handle_delegate_callback(
        &mut self,
        bridge: &AppKitWindowDelegateBridge,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        callback: AppKitWindowDelegateCallback,
    ) -> Result<Option<AppKitWindowSnapshot>, UiAdapterError> {
        bridge.handle_callback(backend, adapter, &mut self.event_state, callback)
    }

    /// Queue callbacks already collected from a native AppKit delegate.
    pub fn handle_delegate_callbacks(
        &mut self,
        bridge: &AppKitWindowDelegateBridge,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
        callbacks: impl IntoIterator<Item = AppKitWindowDelegateCallback>,
    ) -> Result<usize, UiAdapterError> {
        let mut handled = 0;
        for callback in callbacks {
            self.handle_delegate_callback(bridge, backend, adapter, callback)?;
            handled += 1;
        }
        Ok(handled)
    }

    /// Drain callbacks from the installed native AppKit delegate.
    pub fn drain_native_delegate_callbacks(
        &mut self,
        bridge: &AppKitWindowDelegateBridge,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<usize, UiAdapterError> {
        let Some(delegate) = &self.native_delegate else {
            return Ok(0);
        };
        let callbacks = delegate.drain_callbacks();
        self.handle_delegate_callbacks(bridge, backend, adapter, callbacks)
    }

    /// Poll this AppKit session once without blocking.
    pub fn pump_event_loop_once(
        &mut self,
        driver: &AppKitWindowEventLoopDriver,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<AppKitWindowEventLoopStepReport, UiAdapterError> {
        driver.pump_session_once(self, backend, adapter)
    }

    /// Report a close request from native AppKit into the shared queue.
    pub fn report_close_requested(
        &mut self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<(), UiAdapterError> {
        self.handle_native_event(backend, adapter, AppKitWindowNativeEvent::CloseRequested)
            .map(|_| ())
    }

    /// Request a redraw for the native AppKit window.
    pub fn request_redraw(
        &mut self,
        backend: &AppKitWindowBackend,
        adapter: &MacosUiAdapter,
    ) -> Result<(), UiAdapterError> {
        self.handle_native_event(backend, adapter, AppKitWindowNativeEvent::RedrawRequested)
            .map(|_| ())
    }

    /// Create early draw-surface state from the last native snapshot.
    pub fn create_draw_surface_state(
        &self,
        clear_color: AppKitColor,
    ) -> Result<AppKitDrawSurfaceState, UiAdapterError> {
        let snapshot = self.last_snapshot().ok_or_else(|| {
            UiAdapterError::Unsupported(
                "AppKit draw surface state needs a native snapshot first".to_string(),
            )
        })?;
        AppKitDrawSurfaceState::from_snapshot(self.id(), snapshot, clear_color)
    }

    /// Attach a first AppKit draw view to this native window session.
    pub fn attach_draw_view_surface(
        &self,
        state: &mut AppKitDrawSurfaceState,
    ) -> Result<AppKitDrawViewSurface, UiAdapterError> {
        self.window.attach_draw_view_surface(state)
    }
}

/// Route for callers above the platform module's position in this file.
fn platform_record_scale(id: WindowId, scale: f32) {
    record_window_scale(id, scale);
}

impl AppKitWindowBackend {
    /// Return the native backend kind created by this prototype.
    pub fn backend_kind(&self) -> WindowBackendKind {
        WindowBackendKind::AppKit
    }

    /// Return whether this crate build can create AppKit windows.
    pub fn is_available(&self) -> bool {
        cfg!(target_os = "macos")
    }

    /// Create an owned native window session for the first AppKit event-loop work.
    pub fn create_session(
        &self,
        adapter: &MacosUiAdapter,
        options: WindowOptions,
    ) -> Result<AppKitWindowSession, UiAdapterError> {
        let window = self.create_window(adapter, options)?;
        let event_state = AppKitWindowEventState::new(window.id());
        Ok(AppKitWindowSession {
            window,
            event_state,
            native_delegate: None,
            widget_surface: None,
            waiting: None,
        })
    }

    /// Queue a native close request for a Krate window id.
    pub fn report_close_requested_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_close_requested(adapter, id)
    }

    /// Queue a native resize for a Krate window id.
    pub fn report_resized_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
        size: WindowSize,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_host_resize(adapter, id, size)
    }

    /// Queue a native focus change for a Krate window id.
    pub fn report_focused_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
        focused: bool,
    ) -> Result<(), UiAdapterError> {
        if !focused {
            // Another app has the person's attention: a held pointer and any
            // pressed button go back now, not when focus returns (IC-909).
            pointer_focus_lost(id);
        }
        WindowAdapter::queue_window_focused(adapter, id, focused)
    }

    /// Queue a native display scale change for a Krate window id.
    pub fn report_scale_changed_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
        scale: f32,
    ) -> Result<(), UiAdapterError> {
        platform_record_scale(id, scale);
        WindowAdapter::queue_scale_changed(adapter, id, scale)
    }

    /// Queue a native redraw request for a Krate window id.
    pub fn report_redraw_requested_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::request_redraw(adapter, id)
    }

    /// Queue a native widget activation (for example an `NSButton` click).
    ///
    /// The activation enters the shared stream as a routed pointer event that
    /// already carries the target widget id, matching the shape the runtime's
    /// hit-test route produces for drawn widgets.
    pub fn report_widget_activated_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
        widget: WidgetId,
    ) -> Result<(), UiAdapterError> {
        UiAdapter::queue_pointer_event(
            adapter,
            PointerEvent {
                window: id,
                widget: Some(widget),
                x: 0.0,
                y: 0.0,
                button: Some(PointerButton::Primary),
                pressed: true,
                modifiers: Modifiers::default(),
            },
        )
    }

    /// Queue changed native state for a Krate window id.
    pub fn sync_snapshot_for_id(
        &self,
        adapter: &MacosUiAdapter,
        id: WindowId,
        snapshot: AppKitWindowSnapshot,
        previous: Option<AppKitWindowSnapshot>,
    ) -> Result<AppKitWindowSnapshot, UiAdapterError> {
        if previous.is_none_or(|previous| previous.size != snapshot.size) {
            self.report_resized_for_id(adapter, id, snapshot.size)?;
        }
        if previous.is_none_or(|previous| previous.focused != snapshot.focused) {
            self.report_focused_for_id(adapter, id, snapshot.focused)?;
        }
        if previous.is_none_or(|previous| previous.scale != snapshot.scale) {
            self.report_scale_changed_for_id(adapter, id, snapshot.scale)?;
        }

        Ok(snapshot)
    }

    /// Queue a native close request for an owned AppKit window.
    pub fn report_close_requested(
        &self,
        adapter: &MacosUiAdapter,
        window: &AppKitWindowPrototype,
    ) -> Result<(), UiAdapterError> {
        self.report_close_requested_for_id(adapter, window.id())
    }

    /// Queue a native resize for an owned AppKit window.
    pub fn report_resized(
        &self,
        adapter: &MacosUiAdapter,
        window: &AppKitWindowPrototype,
        size: WindowSize,
    ) -> Result<(), UiAdapterError> {
        self.report_resized_for_id(adapter, window.id(), size)
    }

    /// Queue a native focus change for an owned AppKit window.
    pub fn report_focused(
        &self,
        adapter: &MacosUiAdapter,
        window: &AppKitWindowPrototype,
        focused: bool,
    ) -> Result<(), UiAdapterError> {
        self.report_focused_for_id(adapter, window.id(), focused)
    }

    /// Queue a native display scale change for an owned AppKit window.
    pub fn report_scale_changed(
        &self,
        adapter: &MacosUiAdapter,
        window: &AppKitWindowPrototype,
        scale: f32,
    ) -> Result<(), UiAdapterError> {
        self.report_scale_changed_for_id(adapter, window.id(), scale)
    }

    /// Queue a native redraw request for an owned AppKit window.
    pub fn report_redraw_requested(
        &self,
        adapter: &MacosUiAdapter,
        window: &AppKitWindowPrototype,
    ) -> Result<(), UiAdapterError> {
        self.report_redraw_requested_for_id(adapter, window.id())
    }

    /// Read an AppKit snapshot and queue changed state into the shared event stream.
    pub fn sync_window_state(
        &self,
        adapter: &MacosUiAdapter,
        window: &AppKitWindowPrototype,
        previous: Option<AppKitWindowSnapshot>,
    ) -> Result<AppKitWindowSnapshot, UiAdapterError> {
        let snapshot = window.snapshot()?;
        self.sync_snapshot_for_id(adapter, window.id(), snapshot, previous)
    }
}

/// Wear the opened app's name and icon (see `platform::set_process_identity`).
///
/// A no-op off macOS, so callers need no `cfg` of their own.
#[cfg(target_os = "macos")]
pub(crate) fn set_process_identity(name: &str, icon_png: Option<&[u8]>) {
    platform::set_process_identity(name, icon_png);
}

// Kept so callers need no cfg of their own; nothing calls it off macOS today.
#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub(crate) fn set_process_identity(_name: &str, _icon_png: Option<&[u8]>) {}

#[cfg(target_os = "macos")]
pub(crate) use platform::{content_height, push_typed_text};

#[cfg(target_os = "macos")]
mod platform {

    /// Build an NSImage from the guest's RGBA bytes.
    ///
    /// The plane pointer is deliberately null. Handing `NSBitmapImageRep` a
    /// pointer to our own buffer makes it *borrow* those bytes rather than copy
    /// them, and the rep outlives the frame that produced them -- AppKit would
    /// be reading freed memory the next time the window repainted. A null plane
    /// makes the rep allocate and own its buffer, which the pixels are then
    /// copied into, so nothing here depends on how long the guest's `Vec` lives.
    pub(super) fn ns_image_from_rgba(pixels: &ImagePixels) -> Option<Retained<NSImage>> {
        let width = pixels.width as isize;
        let height = pixels.height as isize;
        let stride = width * 4;

        // SAFETY: a null plane is explicitly allowed and asks the rep to own
        // its storage. The dimensions and stride are the ones `ImagePixels`
        // validated against the buffer length.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                core::ptr::null_mut(),
                width,
                height,
                8,
                4,
                true,
                false,
                objc2_app_kit::NSDeviceRGBColorSpace,
                stride,
                32,
            )
        }?;

        let dst = rep.bitmapData();
        if dst.is_null() {
            return None;
        }
        // SAFETY: `dst` is the rep's own buffer, allocated for exactly
        // height * stride bytes by the call above, and `pixels.rgba` is exactly
        // that long -- `ImagePixels::new` rejects any other length. The two
        // allocations are distinct, so the copy cannot overlap.
        unsafe {
            core::ptr::copy_nonoverlapping(pixels.rgba.as_ptr(), dst, pixels.rgba.len());
        }

        let image =
            NSImage::initWithSize(NSImage::alloc(), NSSize::new(width as f64, height as f64));
        image.addRepresentation(&rep);
        Some(image)
    }

    /// Pull the previous frame's image view for a widget out of the surface
    /// being replaced, so it can be reused rather than rebuilt.
    ///
    /// Only an image-backed view (Image or a drawn Canvas) is a candidate: it
    /// is a plain NSImageView with no target-action wiring, so setImage: is the
    /// whole update. Reusing it keeps AppKit from caching a fresh CGImage per
    /// frame. Taking it out of `controls` means it will not be torn down when
    /// the leftovers are; it stays parented in the content view throughout.
    /// Whether canvas GPU presenting is off for this process: forced off by
    /// KRATE_CPU_PRESENT=1, or retired after a failure. Thread-local rather
    /// than atomic because all lowering happens on the main thread.
    fn canvas_gpu_dead() -> bool {
        CANVAS_GPU_DEAD.with(|dead| dead.get()) || std::env::var_os("KRATE_CPU_PRESENT").is_some()
    }
    thread_local! {
        static CANVAS_GPU_DEAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Pull a canvas's GPU view and presenter out of the previous frame's
    /// surface, if that widget presented on the GPU last frame. Same
    /// contract as `reuse_image_view`: taken out so teardown spares it.
    fn reuse_canvas_gpu(
        previous: &mut Option<AppKitWidgetSurface>,
        widget: WidgetId,
    ) -> Option<(Retained<NSView>, krate_presenter_gpu::PixelPresenter)> {
        let surface = previous.as_mut()?;
        let presenter = surface.canvas_gpu.remove(&widget)?;
        let view = surface.controls.remove(&widget)?;
        surface.kinds.remove(&widget);
        Some((view, presenter))
    }

    fn reuse_image_view(
        previous: &mut Option<AppKitWidgetSurface>,
        widget: WidgetId,
    ) -> Option<Retained<NSImageView>> {
        let surface = previous.as_mut()?;
        match surface.kinds.get(&widget) {
            Some(WidgetKind::Image) | Some(WidgetKind::Canvas) => {}
            _ => return None,
        }
        // Confirm it is really an NSImageView before handing it back; a Canvas
        // that had no pixels last frame was lowered as a label, not a view we
        // can setImage: on.
        let view = surface.controls.get(&widget)?;
        let image_view = view.downcast_ref::<NSImageView>()?.retain();
        surface.kinds.remove(&widget);
        surface.controls.remove(&widget);
        Some(image_view)
    }

    /// Climb a lowered AppKit widget up to the NSView the surface map holds.
    ///
    /// The map used to hold NSControl, because every widget was one. An image
    /// is an NSImageView -- a plain NSView, since nobody clicks a photo or
    /// types into it -- so the map holds the type they all share. `AsRef`
    /// walks the whole superclass chain, unlike `into_super`'s single step.
    fn control_view<T: AsRef<NSView> + objc2::Message>(control: Retained<T>) -> Retained<NSView> {
        Retained::from(control.as_ref())
    }
    use super::*;
    use crate::composition::KeyRoute;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyObject, ProtocolObject};
    use objc2::{
        define_class, msg_send, sel, AllocAnyThread, ClassType, DefinedClass, MainThreadMarker,
        MainThreadOnly, Message,
    };
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapImageRep,
        NSButton, NSColor, NSControl, NSCursor, NSEvent, NSEventMask, NSEventModifierFlags,
        NSEventType, NSFont, NSImage, NSImageScaling, NSImageView, NSText, NSTextField, NSView,
        NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
    };
    use objc2_foundation::{
        NSDefaultRunLoopMode, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
        NSString,
    };
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    type SharedDelegateQueue = Rc<RefCell<AppKitWindowDelegateQueue>>;

    #[derive(Debug, Default)]
    struct KrateWidgetTargetIvars {
        callbacks: SharedDelegateQueue,
    }

    define_class!(
        // SAFETY:
        // - NSObject has no extra subclassing requirements for a passive
        //   target-action receiver.
        // - The target is main-thread-only because AppKit delivers control
        //   actions on the main thread.
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = KrateWidgetTargetIvars]
        struct KrateWidgetTarget;

        // SAFETY: NSObjectProtocol has no additional safety requirements.
        unsafe impl NSObjectProtocol for KrateWidgetTarget {}

        impl KrateWidgetTarget {
            // SAFETY: The action signature matches AppKit's target-action
            // convention (`-(void)action:(id)sender`), and every control that
            // uses this selector is an NSControl created by the lowering path.
            #[unsafe(method(krateWidgetActivated:))]
            fn krate_widget_activated(&self, sender: &NSControl) {
                let tag = sender.tag();
                if tag <= 0 {
                    return;
                }
                if let Ok(widget) = WidgetId::new(tag as u64) {
                    self.ivars()
                        .callbacks
                        .borrow_mut()
                        .push(AppKitWindowDelegateCallback::WidgetActivated(widget));
                }
            }
        }
    );

    impl KrateWidgetTarget {
        fn new(mtm: MainThreadMarker, callbacks: SharedDelegateQueue) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(KrateWidgetTargetIvars { callbacks });
            // SAFETY: NSObject's `init` signature is correct for a fresh allocation.
            unsafe { msg_send![super(this), init] }
        }
    }

    /// Native AppKit controls lowered from Krate widget placements.
    pub struct AppKitWidgetSurface {
        window: WindowId,
        _target: Retained<KrateWidgetTarget>,
        /// Lowered surfaces, held as NSView rather than NSControl.
        ///
        /// Every widget before the image was some kind of NSControl, so this
        /// map was typed to one. NSImageView is a plain NSView, and a photo
        /// is not a control -- nobody clicks it or types into it. The two
        /// places that genuinely need NSControl (reading and writing text)
        /// downcast, and they already check the widget kind first.
        controls: BTreeMap<WidgetId, Retained<NSView>>,
        kinds: BTreeMap<WidgetId, WidgetKind>,
        lowered: Vec<WidgetId>,
        /// GPU surfaces for canvases (S5): one vsynced Metal-backed view per
        /// canvas widget, persisted across lowers exactly like the views in
        /// `controls`, so a game's surface survives its sixty re-lowers a
        /// second. Dropped with the surface.
        canvas_gpu: BTreeMap<WidgetId, krate_presenter_gpu::PixelPresenter>,
    }

    impl AppKitWidgetSurface {
        /// Return the lowering result snapshot for this surface.
        pub fn snapshot(&self) -> AppKitWidgetSurfaceSnapshot {
            AppKitWidgetSurfaceSnapshot {
                window: self.window,
                lowered: self.lowered.clone(),
            }
        }

        /// Return how many native controls this surface owns.
        pub fn widget_count(&self) -> usize {
            self.controls.len()
        }

        /// Return the opaque native control pointer for diagnostics.
        pub fn native_control_handle(&self, widget: WidgetId) -> Option<u64> {
            self.controls
                .get(&widget)
                .map(|control| Retained::as_ptr(control) as usize as u64)
        }

        fn control(&self, widget: WidgetId) -> Result<&Retained<NSView>, UiAdapterError> {
            self.controls.get(&widget).ok_or_else(|| {
                UiAdapterError::Unsupported(format!(
                    "widget {} has no lowered AppKit control",
                    widget.get()
                ))
            })
        }

        /// Remove every lowered control from its superview.
        ///
        /// Re-lowering builds a fresh control set; without tearing the old one
        /// down first, the previous controls stay on screen underneath the new
        /// ones, so successive updates (a changing status line, a reselected
        /// row) visibly stack and overlap.
        pub fn teardown(&self) {
            for control in self.controls.values() {
                control.removeFromSuperview();
            }
        }

        /// Set the text content of a lowered text field or label.
        pub fn set_text(&self, widget: WidgetId, text: &str) -> Result<(), UiAdapterError> {
            match self.kinds.get(&widget) {
                Some(WidgetKind::TextField) | Some(WidgetKind::Text) => {
                    let view = self.control(widget)?;
                    let control = view.downcast_ref::<NSControl>().ok_or_else(|| {
                        UiAdapterError::Unsupported(format!(
                            "widget {} is not a control that holds text",
                            widget.get()
                        ))
                    })?;
                    control.setStringValue(&NSString::from_str(text));
                    Ok(())
                }
                _ => Err(UiAdapterError::Unsupported(format!(
                    "widget {} does not accept text updates",
                    widget.get()
                ))),
            }
        }

        /// Read the current text content of a lowered control.
        pub fn text(&self, widget: WidgetId) -> Result<String, UiAdapterError> {
            let view = self.control(widget)?;
            let control = view.downcast_ref::<NSControl>().ok_or_else(|| {
                UiAdapterError::Unsupported(format!(
                    "widget {} is not a control that holds text",
                    widget.get()
                ))
            })?;
            Ok(control.stringValue().to_string())
        }

        /// Widgets lowered to controls a person can type into.
        ///
        /// AppKit keeps typed text inside the control, so the gui host polls
        /// exactly these after each pump to notice what was typed.
        pub fn editable_widgets(&self) -> Vec<WidgetId> {
            self.kinds
                .iter()
                .filter(|(_, kind)| matches!(kind, WidgetKind::TextField | WidgetKind::TextArea))
                .map(|(widget, _)| *widget)
                .collect()
        }

        /// The text field an input method is composing a word in now: its
        /// editor holds text that is not typed yet.
        pub fn composing(&self) -> Option<WidgetId> {
            self.editable_widgets().into_iter().find(|widget| {
                self.controls
                    .get(widget)
                    .and_then(|view| view.downcast_ref::<NSControl>())
                    .and_then(|control| control.currentEditor())
                    // SAFETY: a field editor is an NSTextView, which answers
                    // NSTextInputClient's hasMarkedText.
                    .is_some_and(|editor| unsafe { msg_send![&*editor, hasMarkedText] })
            })
        }

        /// Trigger a lowered button exactly as a physical click would.
        ///
        /// AppKit's `performClick:` drives the same target-action path a real
        /// mouse click uses, so this proves the native round trip end to end
        /// without needing a human in the loop.
        pub fn perform_click(&self, widget: WidgetId) -> Result<(), UiAdapterError> {
            match self.kinds.get(&widget) {
                Some(WidgetKind::Button) => {
                    let control = self.control(widget)?;
                    // SAFETY: The control is a retained NSButton created by the
                    // lowering path on the main thread, and performClick takes
                    // an optional sender.
                    // Only a control can be clicked; an image is not one.
                    if let Some(control) = control.downcast_ref::<NSControl>() {
                        unsafe { control.performClick(None) };
                    }
                    Ok(())
                }
                _ => Err(UiAdapterError::Unsupported(format!(
                    "widget {} is not a clickable AppKit control",
                    widget.get()
                ))),
            }
        }
    }

    #[derive(Debug, Default)]
    struct KrateWindowDelegateIvars {
        callbacks: SharedDelegateQueue,
    }

    define_class!(
        // SAFETY:
        // - NSObject has no extra subclassing requirements for a passive delegate.
        // - The delegate is main-thread-only because AppKit delivers these callbacks
        //   on the main thread.
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = KrateWindowDelegateIvars]
        struct KrateWindowDelegate;

        // SAFETY: NSObjectProtocol has no additional safety requirements.
        unsafe impl NSObjectProtocol for KrateWindowDelegate {}

        // SAFETY: Method signatures match the generated NSWindowDelegate protocol.
        unsafe impl NSWindowDelegate for KrateWindowDelegate {
            #[unsafe(method(windowShouldClose:))]
            fn window_should_close(&self, _sender: &NSWindow) -> bool {
                self.push_callback(AppKitWindowDelegateCallback::WindowShouldClose);
                false
            }

            #[unsafe(method(windowDidResize:))]
            fn window_did_resize(&self, notification: &NSNotification) {
                if let Some(window) = notification_window(notification) {
                    if let Ok(size) = size_from_rect(effective_content_rect(&window)) {
                        self.push_callback(AppKitWindowDelegateCallback::WindowDidResize(size));
                    }
                }
            }

            #[unsafe(method(windowDidBecomeKey:))]
            fn window_did_become_key(&self, _notification: &NSNotification) {
                self.push_callback(AppKitWindowDelegateCallback::WindowDidBecomeKey);
            }

            #[unsafe(method(windowDidResignKey:))]
            fn window_did_resign_key(&self, _notification: &NSNotification) {
                self.push_callback(AppKitWindowDelegateCallback::WindowDidResignKey);
            }

            #[unsafe(method(windowDidChangeBackingProperties:))]
            fn window_did_change_backing_properties(&self, notification: &NSNotification) {
                if let Some(window) = notification_window(notification) {
                    self.push_callback(AppKitWindowDelegateCallback::WindowDidChangeBackingScale(
                        window.backingScaleFactor() as f32,
                    ));
                }
            }
        }
    );

    impl KrateWindowDelegate {
        fn new(mtm: MainThreadMarker, callbacks: SharedDelegateQueue) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(KrateWindowDelegateIvars { callbacks });
            // SAFETY: NSObject's `init` signature is correct for a fresh allocation.
            unsafe { msg_send![super(this), init] }
        }

        fn push_callback(&self, callback: AppKitWindowDelegateCallback) {
            self.ivars().callbacks.borrow_mut().push(callback);
        }
    }

    /// Owned AppKit window bound to one Krate window id.
    pub struct AppKitWindowPrototype {
        id: WindowId,
        native_handle: NativeWindowHandle,
        window: Retained<NSWindow>,
    }

    /// Owned AppKit view used by the first visible draw-surface smoke path.
    pub struct AppKitDrawViewSurface {
        view: Retained<NSView>,
        snapshot: AppKitDrawViewSurfaceSnapshot,
    }

    /// Retained AppKit window delegate plus the queue it writes into.
    pub struct AppKitWindowNativeDelegate {
        delegate: Retained<KrateWindowDelegate>,
        callbacks: SharedDelegateQueue,
    }

    impl AppKitWindowPrototype {
        /// Return the stable Krate window id.
        pub fn id(&self) -> WindowId {
            self.id
        }

        /// Take the window off the screen. Dropping Krate's reference does
        /// not: AppKit keeps an on-screen window alive, so a window an app
        /// closed while it ran on (a tray app, IC-1003) stayed up, frozen.
        pub fn order_out(&self) {
            self.window.orderOut(None);
        }

        /// Return the opaque AppKit handle attached to the shared window registry.
        pub fn native_handle(&self) -> NativeWindowHandle {
            self.native_handle
        }

        /// Let the input method compose in this window, or stop it (IC-1020).
        pub fn set_typing(&self, spot: Option<krate_adapter_common::composition::TypingSpot>) {
            crate::composition::set_typing(&self.window, self.id, spot);
        }

        /// Read current AppKit window state without draining the Krate queue.
        pub fn snapshot(&self) -> Result<AppKitWindowSnapshot, UiAdapterError> {
            let _mtm = main_thread_marker()?;
            let content_rect = effective_content_rect(&self.window);
            Ok(AppKitWindowSnapshot {
                visible: self.window.isVisible(),
                focused: self.window.isKeyWindow(),
                size: size_from_rect(content_rect)?,
                scale: self.window.backingScaleFactor() as f32,
            })
        }

        /// Attach a simple AppKit content view for the first visible frame path.
        pub fn attach_draw_view_surface(
            &self,
            state: &mut AppKitDrawSurfaceState,
        ) -> Result<AppKitDrawViewSurface, UiAdapterError> {
            let mtm = main_thread_marker()?;
            let content_rect = effective_content_rect(&self.window);
            let size = size_from_rect(content_rect)?;
            state.resize(size);
            state.scale_changed(self.window.backingScaleFactor() as f32)?;

            let view = create_draw_view(mtm, content_rect);
            let color = ns_color_from_appkit_color(state.clear_color());
            self.window.setBackgroundColor(Some(&color));
            self.window.setContentView(Some(&view));
            view.setNeedsDisplay(true);

            let frame = state.record_frame();
            let snapshot = AppKitDrawViewSurfaceSnapshot {
                window: self.id,
                native_view_handle: Retained::as_ptr(&view) as usize as u64,
                frame,
                needs_display: true,
            };

            Ok(AppKitDrawViewSurface { view, snapshot })
        }

        /// Install a real AppKit delegate on this native window.
        pub fn install_native_delegate(
            &self,
        ) -> Result<AppKitWindowNativeDelegate, UiAdapterError> {
            let mtm = main_thread_marker()?;
            let native_delegate = AppKitWindowNativeDelegate::new(mtm);
            self.window
                .setDelegate(Some(ProtocolObject::from_ref(&*native_delegate.delegate)));
            Ok(native_delegate)
        }

        /// Lower validated widget placements into real AppKit controls.
        ///
        /// Buttons become `NSButton`, text fields become editable
        /// `NSTextField`, and text labels become non-editable `NSTextField`
        /// labels. Button activations flow into the same callback queue the
        /// installed window delegate writes to, so the normal event-loop pump
        /// drains them into the shared Krate event stream.
        pub fn lower_widget_placements(
            &self,
            placements: &[AppKitWidgetPlacement],
            delegate: &AppKitWindowNativeDelegate,
            previous: Option<AppKitWidgetSurface>,
        ) -> Result<AppKitWidgetSurface, UiAdapterError> {
            // A canvas app re-lowers its whole view tree every frame, and each
            // frame allocates a fresh full-window NSBitmapImageRep (width *
            // height * 4 bytes) plus transient NSString / NSColor / NSImage
            // objects, all autoreleased. Outside a pool these pile up until the
            // next system run-loop cycle -- which, because the runtime drives
            // its own manual pump, may be a long time. A local pool drains them
            // the moment the frame is lowered. The NSView controls the surface
            // keeps are strong Retained refs, so they survive the drain.
            autoreleasepool(|_pool| {
                self.lower_widget_placements_pooled(placements, delegate, previous)
            })
        }

        fn lower_widget_placements_pooled(
            &self,
            placements: &[AppKitWidgetPlacement],
            delegate: &AppKitWindowNativeDelegate,
            previous: Option<AppKitWidgetSurface>,
        ) -> Result<AppKitWidgetSurface, UiAdapterError> {
            let mtm = main_thread_marker()?;
            let content_view = self.window.contentView().ok_or_else(|| {
                UiAdapterError::Unsupported(
                    "AppKit widget lowering needs a window content view".to_string(),
                )
            })?;
            let content_height = effective_content_rect(&self.window).size.height as f32;

            let target = KrateWidgetTarget::new(mtm, Rc::clone(&delegate.callbacks));
            let mut controls = BTreeMap::new();
            let mut kinds = BTreeMap::new();
            let mut lowered = Vec::with_capacity(placements.len());
            let mut canvas_gpu = BTreeMap::new();

            // The previous frame's native views, still parented in the content
            // view. Any that a placement reuses are moved out of here; whatever
            // is left over at the end is torn down. This is what lets a canvas
            // game keep one NSImageView for its whole run instead of minting a
            // fresh one -- and a fresh cached CGImage -- every frame.
            let mut reusable = previous;

            for placement in placements {
                let (x, _, width, height) = placement.rect();
                let frame = NSRect::new(
                    NSPoint::new(
                        f64::from(x),
                        f64::from(placement.appkit_origin_y(content_height)),
                    ),
                    NSSize::new(f64::from(width), f64::from(height)),
                );

                let control: Retained<NSView> = match placement.kind() {
                    WidgetKind::Button => {
                        let title = NSString::from_str(placement.label().unwrap_or("Button"));
                        let target_object: &AnyObject = &target;
                        // SAFETY: The target outlives the button (both are
                        // owned by the returned surface), and the selector is
                        // implemented by KrateWidgetTarget above.
                        let button = unsafe {
                            NSButton::buttonWithTitle_target_action(
                                &title,
                                Some(target_object),
                                Some(sel!(krateWidgetActivated:)),
                                mtm,
                            )
                        };
                        button.setFrame(frame);
                        button.setTag(placement.widget().get() as isize);
                        control_view(button)
                    }
                    WidgetKind::TextField => {
                        let value = NSString::from_str(placement.label().unwrap_or(""));
                        let field = NSTextField::textFieldWithString(&value, mtm);
                        field.setFrame(frame);
                        field.setTag(placement.widget().get() as isize);
                        control_view(field)
                    }
                    WidgetKind::Text if placement.clickable => {
                        // A list row: a borderless, left-aligned button that
                        // reads as a label but routes clicks through the same
                        // target-action path as a real button, so selecting a
                        // note works.
                        let title = NSString::from_str(placement.label().unwrap_or(""));
                        let target_object: &AnyObject = &target;
                        // SAFETY: the target outlives the button (both owned by
                        // the returned surface) and the selector is implemented
                        // by KrateWidgetTarget.
                        let button = unsafe {
                            NSButton::buttonWithTitle_target_action(
                                &title,
                                Some(target_object),
                                Some(sel!(krateWidgetActivated:)),
                                mtm,
                            )
                        };
                        button.setFrame(frame);
                        button.setTag(placement.widget().get() as isize);
                        button.setBordered(false);
                        // Left-align the title so a note row reads as a list
                        // item, not a centered button label.
                        button.setAlignment(objc2_app_kit::NSTextAlignment::Left);
                        button.setFont(Some(&NSFont::systemFontOfSize(13.0)));
                        // The selected row (checked) glows in the accent color
                        // so exactly one note reads as active. An action row
                        // (role "button", e.g. "+ New note") reads quieter than
                        // the content rows.
                        if placement.checked() == Some(true) {
                            let accent =
                                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.48, 1.0, 1.0);
                            button.setContentTintColor(Some(&accent));
                        } else if placement.role() == Some("button") {
                            button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
                        }
                        control_view(button)
                    }
                    WidgetKind::Text => {
                        let value = NSString::from_str(placement.label().unwrap_or(""));
                        let label = NSTextField::labelWithString(&value, mtm);
                        label.setFrame(frame);
                        label.setTag(placement.widget().get() as isize);
                        // Roles pick native typography: a heading is a bold
                        // sidebar section label, a status line is small and
                        // quiet. Styling lives here, in the host, never in
                        // the guest contract.
                        match placement.role() {
                            Some("heading") => {
                                label.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
                                label.setTextColor(Some(&NSColor::secondaryLabelColor()));
                            }
                            Some("status") => {
                                label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
                                label.setTextColor(Some(&NSColor::tertiaryLabelColor()));
                            }
                            _ => {}
                        }
                        control_view(label)
                    }
                    WidgetKind::TextArea => {
                        // A multi-line editable NSTextField rather than an
                        // NSTextView: it is an NSControl like every other
                        // lowered widget, so it fits the existing surface
                        // without a second storage path, and it is genuinely
                        // editable, which is what a note editor needs.
                        let value = NSString::from_str(placement.label().unwrap_or(""));
                        let field = NSTextField::textFieldWithString(&value, mtm);
                        field.setFrame(frame);
                        field.setTag(placement.widget().get() as isize);
                        field.setEditable(true);
                        field.setSelectable(true);
                        // Borderless but with the system text background, so
                        // it reads as a writing surface — a fully transparent
                        // empty field is invisible on a dark window, which
                        // left no cue where to type. The placeholder makes the
                        // surface discoverable before the first keystroke.
                        field.setBezeled(false);
                        field.setDrawsBackground(true);
                        field.setBackgroundColor(Some(&NSColor::textBackgroundColor()));
                        field.setFont(Some(&NSFont::systemFontOfSize(15.0)));
                        field.setPlaceholderString(Some(&NSString::from_str("Write your note…")));
                        control_view(field)
                    }
                    WidgetKind::Checkbox => {
                        // A checklist row, rendered the same reliable way as the
                        // notes list rows (which are visible on the dark window):
                        // a borderless, left-aligned NSButton whose title carries
                        // a check glyph plus the item text. A plain switch-type
                        // button's title inherits a color that is invisible on a
                        // dark window — that is why an item could add (the layout
                        // grew) yet show nothing. Clicking routes back through the
                        // same target-action path so toggling reaches the guest.
                        let done = placement.checked() == Some(true);
                        let mark = if done { "☑︎  " } else { "☐  " };
                        let mut text = String::from(mark);
                        text.push_str(placement.label().unwrap_or(""));
                        let title = NSString::from_str(&text);
                        let target_object: &AnyObject = &target;
                        // SAFETY: the target outlives the button (both owned by
                        // the returned surface) and the selector is implemented
                        // by KrateWidgetTarget.
                        let button = unsafe {
                            NSButton::buttonWithTitle_target_action(
                                &title,
                                Some(target_object),
                                Some(sel!(krateWidgetActivated:)),
                                mtm,
                            )
                        };
                        button.setFrame(frame);
                        button.setTag(placement.widget().get() as isize);
                        button.setBordered(false);
                        button.setAlignment(objc2_app_kit::NSTextAlignment::Left);
                        button.setFont(Some(&NSFont::systemFontOfSize(14.0)));
                        // A done item reads quieter (secondary), an open item in
                        // full label color — both explicit so they paint on dark.
                        let tint = if done {
                            NSColor::secondaryLabelColor()
                        } else {
                            NSColor::labelColor()
                        };
                        button.setContentTintColor(Some(&tint));
                        control_view(button)
                    }
                    WidgetKind::Radio | WidgetKind::Switch => {
                        // Same construction as the checkbox above, and for the
                        // same reason: a bordered switch-type button's title
                        // inherits a colour that disappears on a dark window, so
                        // the state lives in the title glyph where it is always
                        // legible. Only the glyph pair differs -- a radio reads
                        // as one-of-many, a switch as on/off.
                        let on = placement.checked() == Some(true);
                        let mark = match placement.kind() {
                            WidgetKind::Radio if on => "◉  ",
                            WidgetKind::Radio => "◯  ",
                            _ if on => "◼︎  ",
                            _ => "◻︎  ",
                        };
                        let mut text = String::from(mark);
                        text.push_str(placement.label().unwrap_or(""));
                        let title = NSString::from_str(&text);
                        let target_object: &AnyObject = &target;
                        // SAFETY: the target outlives the button (both owned by
                        // the returned surface) and the selector is implemented
                        // by KrateWidgetTarget.
                        let button = unsafe {
                            NSButton::buttonWithTitle_target_action(
                                &title,
                                Some(target_object),
                                Some(sel!(krateWidgetActivated:)),
                                mtm,
                            )
                        };
                        button.setFrame(frame);
                        button.setTag(placement.widget().get() as isize);
                        button.setBordered(false);
                        button.setAlignment(objc2_app_kit::NSTextAlignment::Left);
                        button.setFont(Some(&NSFont::systemFontOfSize(14.0)));
                        let tint = if on {
                            NSColor::labelColor()
                        } else {
                            NSColor::secondaryLabelColor()
                        };
                        button.setContentTintColor(Some(&tint));
                        control_view(button)
                    }
                    WidgetKind::Progress | WidgetKind::Slider => {
                        // The drawn painter renders these two through one arm as
                        // well, since both are a fraction along a groove.
                        //
                        // Lowered as a label rather than NSProgressIndicator or
                        // NSSlider: both are NSViews and cannot join this
                        // NSControl match. The fraction does not reach this layer
                        // either -- the macOS placement carries no value field --
                        // so the label shows the widget's own text, and the
                        // groove arrives once that value is plumbed through.
                        // Drawing a fixed bar would invent a number the guest
                        // never sent, which is worse than showing none.
                        let text = NSString::from_str(placement.label().unwrap_or(""));
                        let label = NSTextField::labelWithString(&text, mtm);
                        label.setFrame(frame);
                        label.setTag(placement.widget().get() as isize);
                        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
                        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
                        control_view(label)
                    }
                    WidgetKind::Image => {
                        // The one widget on this host that is not a control.
                        // NSImageView scales proportionally and centres, which
                        // is exactly what the drawn painter does on the other
                        // two hosts, so a picture lands the same way on all
                        // three rather than letterboxed here and stretched
                        // there. Reuse the prior frame's view when this id was
                        // an image before, so the CGImage AppKit caches is
                        // replaced in place rather than accumulated.
                        let view = reuse_image_view(&mut reusable, placement.widget())
                            .unwrap_or_else(|| {
                                let view = NSImageView::new(mtm);
                                view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                                view
                            });
                        view.setFrame(frame);
                        match placement.pixels().and_then(ns_image_from_rgba) {
                            Some(image) => view.setImage(Some(&image)),
                            None => view.setImage(None),
                        }
                        control_view(view)
                    }
                    // A canvas with CPU pixels, OR a 3D scene whose frame is
                    // waiting on the GPU. The second has no pixels at all --
                    // that is the point of it (K-405) -- so the guard asks
                    // whether there is anything to show rather than whether
                    // there are bytes.
                    WidgetKind::Canvas
                        if placement.pixels().is_some()
                            || krate_presenter_gpu::shared::scene_frames::has(
                                placement.widget().get(),
                            )
                            || krate_presenter_gpu::shared::app_frames::has(
                                placement.widget().get(),
                            ) =>
                    {
                        // A drawn canvas presents on a vsynced Metal surface
                        // (S5). The old path built a fresh NSImage per frame
                        // and swapped it into an NSImageView -- an unsynced
                        // CPU composite that could put a half-swapped state
                        // on the glass (K-114's vanish/reappear) and copied
                        // the full raster every frame. One persistent
                        // GPU-backed view per canvas now, reused across the
                        // sixty re-lowers a second; the NSImageView path
                        // stays as the fallback for machines without Metal.
                        let pixels = placement.pixels();
                        let mut gpu_view: Option<Retained<NSView>> = None;
                        // A krate:gpu app's frame (IC-940): presented on the
                        // app's own device, straight from its texture.
                        let drawn =
                            krate_presenter_gpu::shared::app_frames::take(placement.widget().get())
                                .filter(|_| !canvas_gpu_dead());
                        if let Some(drawn) = drawn {
                            let pair = reuse_canvas_gpu(&mut reusable, placement.widget())
                                .filter(|(_, presenter)| presenter.is_on_device(&drawn.device))
                                .or_else(|| {
                                    let view = NSView::new(mtm);
                                    view.setWantsLayer(true);
                                    view.setFrame(frame);
                                    let ptr = Retained::as_ptr(&view) as *mut AnyObject
                                        as *mut std::ffi::c_void;
                                    // SAFETY: as for the canvas presenter
                                    // below: the view outlives the presenter
                                    // and lowering runs on the main thread.
                                    match unsafe {
                                        krate_presenter_gpu::PixelPresenter::new_for_app_frame(
                                            ptr, &drawn,
                                        )
                                    } {
                                        Ok(presenter) => Some((view, presenter)),
                                        Err(why) => {
                                            eprintln!(
                                                "krate: the app's GPU frames cannot go straight to the window ({why}); reading them back"
                                            );
                                            krate_presenter_gpu::shared::app_frames::retire();
                                            None
                                        }
                                    }
                                });
                            if let Some((view, mut presenter)) = pair {
                                view.setFrame(frame);
                                let (w, h) =
                                    (drawn.texture.width().max(1), drawn.texture.height().max(1));
                                match presenter.present_texture(&drawn.texture, w, h) {
                                    Ok(()) => {
                                        canvas_gpu.insert(placement.widget(), presenter);
                                        gpu_view = Some(view);
                                    }
                                    Err(why) => {
                                        eprintln!(
                                            "krate: presenting the app's GPU frame failed ({why}); reading frames back"
                                        );
                                        krate_presenter_gpu::shared::app_frames::retire();
                                    }
                                }
                            }
                        }
                        let gpu_pair = if gpu_view.is_some() {
                            None
                        } else {
                            reuse_canvas_gpu(&mut reusable, placement.widget())
                        }
                            .or_else(|| {
                                if gpu_view.is_some() {
                                    return None;
                                }
                                if canvas_gpu_dead() {
                                    return None;
                                }
                                let view = NSView::new(mtm);
                                view.setWantsLayer(true);
                                view.setFrame(frame);
                                let ptr = Retained::as_ptr(&view) as *mut AnyObject
                                    as *mut std::ffi::c_void;
                                // SAFETY: the view is owned by this surface
                                // for at least as long as the presenter, and
                                // lowering runs on the main thread.
                                match unsafe {
                                    krate_presenter_gpu::PixelPresenter::new_from_ns_view(ptr)
                                } {
                                    Ok(presenter) => Some((view, presenter)),
                                    Err(why) => {
                                        eprintln!(
                                            "krate: canvas GPU surface unavailable ({why}); compositing on the CPU"
                                        );
                                        CANVAS_GPU_DEAD.with(|dead| dead.set(true));
                                        None
                                    }
                                }
                            });
                        if let Some((view, mut presenter)) = gpu_pair {
                            view.setFrame(frame);
                            // The direct path: a texture the scene rendered on
                            // the shared device, blitted straight to the
                            // window. Only when this presenter is ON that
                            // device -- a machine with two GPUs can put the
                            // window on the other one, and presenting a
                            // texture across devices is a validation failure
                            // that ends the process under panic=abort.
                            let direct = presenter
                                .on_shared_device()
                                .then(|| {
                                    krate_presenter_gpu::shared::scene_frames::take(
                                        placement.widget().get(),
                                    )
                                })
                                .flatten();
                            let presented = match (direct, pixels) {
                                (Some(texture), _) => {
                                    let (w, h) = (texture.width().max(1), texture.height().max(1));
                                    presenter.present_texture(&texture, w, h)
                                }
                                // Only the part the app drew since the
                                // last frame is uploaded (K-1373).
                                (None, Some(pixels)) => presenter.present_pixels_changed(
                                    &pixels.rgba,
                                    pixels.width,
                                    pixels.height,
                                    krate_adapter_common::canvas_damage::take(
                                        self.id.get(),
                                        placement.widget().get(),
                                    ),
                                ),
                                // Nothing to show this frame: leave the view
                                // as it was rather than clearing it, which
                                // would flicker.
                                (None, None) => Ok(()),
                            };
                            match presented {
                                Ok(()) => {
                                    canvas_gpu.insert(placement.widget(), presenter);
                                    gpu_view = Some(view);
                                }
                                Err(why) => {
                                    eprintln!(
                                        "krate: canvas GPU present failed ({why}); compositing on the CPU"
                                    );
                                    CANVAS_GPU_DEAD.with(|dead| dead.set(true));
                                }
                            }
                        }
                        match gpu_view {
                            Some(view) => view,
                            None => {
                                let view = reuse_image_view(&mut reusable, placement.widget())
                                    .unwrap_or_else(|| {
                                        let view = NSImageView::new(mtm);
                                        view.setImageScaling(
                                            NSImageScaling::ScaleProportionallyUpOrDown,
                                        );
                                        view
                                    });
                                view.setFrame(frame);
                                match placement.pixels().and_then(ns_image_from_rgba) {
                                    Some(image) => view.setImage(Some(&image)),
                                    None => view.setImage(None),
                                }
                                control_view(view)
                            }
                        }
                    }
                    WidgetKind::TreeView | WidgetKind::Canvas => {
                        // Containers whose children are separate placements, or
                        // whose contents the guest draws itself. Lower as an
                        // empty label so ids and hit testing stay consistent
                        // without painting a box over what is inside.
                        let empty = NSString::from_str("");
                        let label = NSTextField::labelWithString(&empty, mtm);
                        label.setFrame(frame);
                        label.setTag(placement.widget().get() as isize);
                        control_view(label)
                    }
                    WidgetKind::ListView
                    | WidgetKind::Scroll
                    | WidgetKind::Stack
                    | WidgetKind::Grid
                    | WidgetKind::Tabs
                    | WidgetKind::Overlay => {
                        // A layout container paints nothing itself on macOS: its
                        // children are separate placements. Lower it as an empty,
                        // non-editable label so ids and hit testing stay
                        // consistent without drawing a box over the children.
                        let empty = NSString::from_str("");
                        let label = NSTextField::labelWithString(&empty, mtm);
                        label.setFrame(frame);
                        label.setTag(placement.widget().get() as isize);
                        control_view(label)
                    }
                };

                content_view.addSubview(&control);
                controls.insert(placement.widget(), control);
                kinds.insert(placement.widget(), placement.kind());
                lowered.push(placement.widget());
            }

            // Tear down whatever the previous frame left that this frame did
            // not reuse -- controls for widgets that are gone, and image views
            // whose widget changed kind. Reused image views were removed from
            // this surface above, so they are not touched here.
            if let Some(previous) = reusable {
                previous.teardown();
            }

            // Focus the editor so typing works the moment the window opens —
            // without this, an untouched window sends keystrokes nowhere and
            // the app looks like it ignores input.
            let first_editor = lowered
                .iter()
                .find(|id| kinds.get(id) == Some(&WidgetKind::TextArea));
            if let Some(id) = first_editor {
                if let Some(control) = controls.get(id) {
                    let responder: &objc2_app_kit::NSResponder = control;
                    self.window.makeFirstResponder(Some(responder));
                }
            }

            Ok(AppKitWidgetSurface {
                window: self.id,
                _target: target,
                controls,
                kinds,
                lowered,
                canvas_gpu,
            })
        }
    }

    impl AppKitWindowNativeDelegate {
        fn new(mtm: MainThreadMarker) -> Self {
            let callbacks = Rc::new(RefCell::new(AppKitWindowDelegateQueue::new()));
            let delegate = KrateWindowDelegate::new(mtm, Rc::clone(&callbacks));
            Self {
                delegate,
                callbacks,
            }
        }

        /// Return the number of queued AppKit callbacks.
        pub fn pending_callbacks(&self) -> usize {
            self.callbacks.borrow().len()
        }

        /// Return whether no AppKit callbacks are waiting.
        pub fn is_empty(&self) -> bool {
            self.callbacks.borrow().is_empty()
        }

        /// Drain queued AppKit callbacks in delivery order.
        pub fn drain_callbacks(&self) -> Vec<AppKitWindowDelegateCallback> {
            self.callbacks.borrow_mut().drain()
        }
    }

    impl AppKitDrawViewSurface {
        /// Return the stable Krate window id this view belongs to.
        pub fn window(&self) -> WindowId {
            self.snapshot.window
        }

        /// Return the opaque AppKit `NSView` pointer for diagnostics.
        pub fn native_view_handle(&self) -> u64 {
            self.snapshot.native_view_handle
        }

        /// Return the first frame recorded when the view was attached.
        pub fn frame(&self) -> AppKitDrawFrame {
            self.snapshot.frame
        }

        /// Return the latest view-surface snapshot.
        pub fn snapshot(&self) -> AppKitDrawViewSurfaceSnapshot {
            self.snapshot
        }

        /// Mark the AppKit view dirty and record another draw frame.
        pub fn request_display(
            &mut self,
            state: &mut AppKitDrawSurfaceState,
        ) -> AppKitDrawViewSurfaceSnapshot {
            self.view.setNeedsDisplay(true);
            self.snapshot = AppKitDrawViewSurfaceSnapshot {
                window: state.window(),
                native_view_handle: self.native_view_handle(),
                frame: state.record_frame(),
                needs_display: true,
            };
            self.snapshot
        }
    }

    impl AppKitWindowPrototype {
        /// Hold the pointer (IC-909): hidden, detached from the mouse, so
        /// motion keeps coming however far the mouse goes. Only while this
        /// window has focus, like the web's pointer lock; Escape and focus
        /// loss hand it back (see `capture_key_event`, `pointer_focus_lost`).
        pub fn set_pointer_capture(&self, capture: bool) -> Result<(), UiAdapterError> {
            if !capture {
                release_pointer(self.id);
                return Ok(());
            }
            if !self.window.isKeyWindow() {
                return Err(UiAdapterError::Unsupported(
                    "the pointer can be held only while the window has focus".to_string(),
                ));
            }
            let already = with_pointer(self.id, |tracker| {
                std::mem::replace(&mut tracker.captured, true)
            });
            if !already {
                // SAFETY: plain CoreGraphics call with no pointers.
                unsafe { CGAssociateMouseAndMouseCursorPosition(0) };
                NSCursor::hide();
                with_pointer(self.id, |tracker| tracker.motion = (0.0, 0.0));
            }
            Ok(())
        }

        /// Extend the app's content into the title-bar band, traffic lights
        /// overlaid -- the "full-bleed" style every modern editor, terminal
        /// and browser window uses (K-117). Reversible, because the WIT call
        /// takes a bool and an app may want its standard chrome back.
        pub fn set_full_bleed(&self, enabled: bool) -> Option<WindowSize> {
            let window = &self.window;
            window.setTitlebarAppearsTransparent(enabled);
            let mask = window.styleMask();
            if enabled {
                window.setStyleMask(mask | NSWindowStyleMask::FullSizeContentView);
                window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
            } else {
                window.setStyleMask(mask & !NSWindowStyleMask::FullSizeContentView);
                window.setTitleVisibility(NSWindowTitleVisibility::Visible);
            }
            // The content the app owns just changed shape (it gained or lost
            // the title-bar band); hand the new size back so the adapter can
            // report a resize and the app refits its canvas.
            size_from_rect(effective_content_rect(window)).ok()
        }
    }

    impl AppKitWindowBackend {
        /// Create a real AppKit `NSWindow` and attach it to a Krate window id.
        pub fn create_window(
            &self,
            adapter: &MacosUiAdapter,
            options: WindowOptions,
        ) -> Result<AppKitWindowPrototype, UiAdapterError> {
            let mtm = main_thread_marker()?;
            let app = NSApplication::sharedApplication(mtm);
            let native_window = create_native_window(mtm, &options);
            let raw_handle = Retained::as_ptr(&native_window) as usize as u64;
            let id = WindowAdapter::create_window(adapter, options)?;
            let native_handle = adapter.attach_appkit_window_handle(id, raw_handle)?;

            drop(app);

            Ok(AppKitWindowPrototype {
                id,
                native_handle,
                window: native_window,
            })
        }

        /// Show the AppKit window and mark the Krate window visible.
        ///
        /// An unbundled process defaults to a background activation policy,
        /// under which the WindowServer never displays its windows. Promote
        /// the process to a regular app and activate it so the window really
        /// appears in front of the user.
        pub fn show_window(
            &self,
            adapter: &MacosUiAdapter,
            window: &AppKitWindowPrototype,
        ) -> Result<(), UiAdapterError> {
            let mtm = main_thread_marker()?;
            let app = NSApplication::sharedApplication(mtm);
            // The test suite's windowed runs (KRATE_QUIET_WINDOW): a real
            // window and presenter, but transparent, behind every other
            // window and never taking focus. Without it every gate run put
            // a test app's window in front of whatever the person was
            // doing, every few minutes, all day.
            if std::env::var_os("KRATE_QUIET_WINDOW").is_some() {
                window.window.setAlphaValue(0.0);
                // KRATE_QUIET_WINDOW=front: in front but transparent and
                // click-through, for measuring. A window behind the others is
                // covered, and macOS slows a covered window's process (its
                // sleeps ran ~50% long on this Mac), so a frame rate measured
                // there is not the one a person sees.
                if std::env::var("KRATE_QUIET_WINDOW").as_deref() == Ok("front") {
                    // A UI-element app (no Dock icon, never frontmost): with
                    // no activation policy at all the process counts as
                    // background, and its sleeps run long.
                    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
                    window.window.setIgnoresMouseEvents(true);
                    window.window.setLevel(3); // NSFloatingWindowLevel
                    window.window.orderFrontRegardless();
                } else {
                    window.window.orderBack(None);
                }
                record_window_scale(window.id, window.window.backingScaleFactor() as f32);
                return WindowAdapter::show_window(adapter, window.id);
            }
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            install_edit_menu(&app, mtm);
            // Arrive, don't pop: every modern app opens with a short fade
            // and settle, and a window that blinks into existence reads as
            // a generation older. Start transparent and slightly low, then
            // animate alpha and frame together through AppKit's own
            // animation clock -- one group, ~180ms, ease-out by default.
            // Host-level on purpose: every app gets it with zero app code.
            let final_frame = window.window.frame();
            let mut start = final_frame;
            start.origin.y -= 12.0;
            window.window.setAlphaValue(0.0);
            window.window.setFrame_display(start, false);
            window.window.makeKeyAndOrderFront(None);
            unsafe {
                use objc2::runtime::AnyObject;
                objc2_app_kit::NSAnimationContext::beginGrouping();
                objc2_app_kit::NSAnimationContext::currentContext().setDuration(0.18);
                let win: &AnyObject = &window.window;
                let proxy: *mut AnyObject = msg_send![win, animator];
                let _: () = msg_send![proxy, setAlphaValue: 1.0f64];
                let _: () = msg_send![proxy, setFrame: final_frame, display: true];
                objc2_app_kit::NSAnimationContext::endGrouping();
            }
            // Belt and braces: whatever the animation did, the resting state
            // is fully opaque at the intended frame.
            window.window.setAlphaValue(1.0);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            // The moment a window is really on a screen is the moment its
            // true pixel density is known; record it so the runtime rasters
            // at that density instead of the 1.0 the trait default answers.
            // This 1.0 was K-111: every canvas app drew at half resolution
            // on Retina displays and was stretched -- the whole "not even
            // HD" feel of Krate apps on a Mac.
            record_window_scale(window.id, window.window.backingScaleFactor() as f32);
            WindowAdapter::show_window(adapter, window.id)
        }
    }

    thread_local! {
        /// Last-known backing scale per window, recorded when a window shows
        /// and when AppKit reports a scale change (moving between displays).
        static WINDOW_SCALES: std::cell::RefCell<std::collections::BTreeMap<u64, f32>> =
            const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };

        /// Key samples captured by the pump, waiting for the runtime to drain
        /// them. Main-thread only, like every other AppKit surface here.
        static PENDING_KEY_SAMPLES: std::cell::RefCell<Vec<krate_adapter_common::ui::RawKeySample>> =
            const { std::cell::RefCell::new(Vec::new()) };

        /// Wheel and trackpad samples captured by the pump, waiting for the
        /// runtime to drain them. Same main-thread rule as the key samples.
        static PENDING_POINTER_SAMPLES: std::cell::RefCell<
            Vec<krate_adapter_common::ui::RawPointerSample>,
        > = const { std::cell::RefCell::new(Vec::new()) };

        static PENDING_WHEEL_SAMPLES: std::cell::RefCell<
            Vec<krate_adapter_common::ui::RawWheelSample>,
        > = const { std::cell::RefCell::new(Vec::new()) };

        /// Each window's pointer, for apps that ask rather than listen
        /// (IC-909). Main-thread only, like the samples above.
        static POINTERS: std::cell::RefCell<
            std::collections::BTreeMap<u64, krate_adapter_common::ui::PointerTracker>,
        > = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        /// Detach (0) or reattach (1) the cursor from the mouse. Detached,
        /// the cursor stays put and the mouse still reports its motion: the
        /// way every Mac game turns its camera.
        fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    }

    fn with_pointer<R>(
        id: WindowId,
        f: impl FnOnce(&mut krate_adapter_common::ui::PointerTracker) -> R,
    ) -> R {
        POINTERS.with(|pointers| f(pointers.borrow_mut().entry(id.get()).or_default()))
    }

    /// A window's pointer as it stands.
    pub fn pointer_state(id: WindowId) -> krate_adapter_common::ui::PointerTracker {
        with_pointer(id, |tracker| *tracker)
    }

    /// Hand over a window's pointer motion since the last call.
    pub fn take_pointer_motion(id: WindowId) -> (f32, f32) {
        with_pointer(id, |tracker| tracker.take_motion())
    }

    /// Give the pointer back: reattach the cursor and show it. Safe to call
    /// when nothing is held.
    pub fn release_pointer(id: WindowId) {
        let was = with_pointer(id, |tracker| {
            std::mem::replace(&mut tracker.captured, false)
        });
        if was {
            // SAFETY: plain CoreGraphics call with no pointers.
            unsafe { CGAssociateMouseAndMouseCursorPosition(1) };
            NSCursor::unhide();
        }
    }

    /// The window lost focus: let go of the pointer and every button.
    pub fn pointer_focus_lost(id: WindowId) {
        release_pointer(id);
        with_pointer(id, |tracker| tracker.focus_lost());
    }

    /// Hand over every wheel sample captured since the last call.
    ///
    /// The macOS half of `drain_raw_wheel_input`. AppKit delivers scroll
    /// events down the responder chain, and a drawn canvas is an NSImageView
    /// that answers nothing, so a scroll over a Krate canvas used to reach
    /// nobody. Reading them off the pump is the same trick the key path uses.
    pub fn take_raw_pointer_samples() -> Vec<krate_adapter_common::ui::RawPointerSample> {
        PENDING_POINTER_SAMPLES.with(|slot| slot.borrow_mut().drain(..).collect())
    }

    /// A press from somewhere other than the mouse -- VoiceOver pressing an
    /// element the app described (IC-926) -- queued as the mouse's would be.
    /// Main thread.
    pub fn push_raw_pointer_sample(sample: krate_adapter_common::ui::RawPointerSample) {
        PENDING_POINTER_SAMPLES.with(|slot| slot.borrow_mut().push(sample));
    }

    pub fn take_raw_wheel_samples() -> Vec<krate_adapter_common::ui::RawWheelSample> {
        PENDING_WHEEL_SAMPLES.with(|slot| slot.borrow_mut().drain(..).collect())
    }

    /// Hand over every key sample captured since the last call.
    ///
    /// This is the macOS half of `drain_raw_key_input`. The winit adapters
    /// collect keyboard input from their event loop; AppKit hands events to a
    /// responder chain instead, and a drawn canvas is not a responder -- so
    /// before this existed, every keypress into a game window was dispatched
    /// to nobody and dropped. A person could see the game and not play it.
    /// Record a window's backing scale for `window_scale` queries.
    pub fn record_window_scale(id: WindowId, scale: f32) {
        if scale > 0.0 {
            WINDOW_SCALES.with(|scales| {
                scales.borrow_mut().insert(id.get(), scale);
            });
        }
    }

    /// The last-known backing scale for a window, if it ever showed.
    pub fn lookup_window_scale(id: WindowId) -> Option<f32> {
        WINDOW_SCALES.with(|scales| scales.borrow().get(&id.get()).copied())
    }

    /// Text that came from no key press: a finished word, a picked emoji.
    pub(crate) fn push_typed_text(window: WindowId, text: String) {
        PENDING_KEY_SAMPLES.with(|slot| {
            slot.borrow_mut()
                .push(krate_adapter_common::ui::RawKeySample::text_only(
                    window, text,
                ));
        });
    }

    /// The height of the area the app draws in, for turning its top-down
    /// coordinates into the window's bottom-up ones.
    pub(crate) fn content_height(window: &NSWindow) -> f64 {
        effective_content_rect(window).size.height
    }

    pub fn take_raw_key_samples() -> Vec<krate_adapter_common::ui::RawKeySample> {
        PENDING_KEY_SAMPLES.with(|slot| slot.borrow_mut().drain(..).collect())
    }

    /// Map an AppKit key event to the portable name the host uses.
    ///
    /// The names must match the winit adapters exactly -- "Space",
    /// "ArrowLeft", "a" -- because apps hard-code them: the same bundle asking
    /// for `key-held("Space")` has to launch its ball on every platform.
    /// Arrows and editing keys go by key code, since their character forms
    /// are private-use codepoints nobody should ever see; everything else is
    /// its typed character.
    fn portable_key_name(key_code: u16, characters: Option<&str>) -> Option<String> {
        let named = match key_code {
            36 | 76 => Some("Enter"),
            48 => Some("Tab"),
            49 => Some("Space"),
            51 => Some("Backspace"),
            53 => Some("Escape"),
            115 => Some("Home"),
            116 => Some("PageUp"),
            117 => Some("Delete"),
            119 => Some("End"),
            121 => Some("PageDown"),
            123 => Some("ArrowLeft"),
            124 => Some("ArrowRight"),
            125 => Some("ArrowDown"),
            126 => Some("ArrowUp"),
            // Function keys, by key code: their characters are private-use.
            122 => Some("F1"),
            120 => Some("F2"),
            99 => Some("F3"),
            118 => Some("F4"),
            96 => Some("F5"),
            97 => Some("F6"),
            98 => Some("F7"),
            100 => Some("F8"),
            101 => Some("F9"),
            109 => Some("F10"),
            103 => Some("F11"),
            111 => Some("F12"),
            _ => None,
        };
        if let Some(name) = named {
            return Some(name.to_string());
        }
        let text = characters?;
        let ch = text.chars().next()?;
        if ch.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&ch) {
            // Function-key range and control characters carry no portable
            // meaning; dropping them beats inventing names per platform.
            return None;
        }
        Some(ch.to_string())
    }

    /// Whether a Command chord in a drawn window goes to the app.
    ///
    /// Everything does but what a Mac person expects macOS itself to answer:
    /// Quit, Close Window, Hide, Minimize and switching windows (Cmd-`), and
    /// any chord with Control or Option, where the system keeps its own
    /// (Cmd-Option-H, Cmd-Control-F, Cmd-Control-Q). Cmd-S, Cmd-C, Cmd-X,
    /// Cmd-V, Cmd-A, Cmd-Z are the app's: in a window it draws there is
    /// nothing else to answer them.
    /// Whether a responder is a web view or a view inside one.
    fn inside_web_view(responder: &objc2_app_kit::NSResponder) -> bool {
        let Some(web) = objc2::runtime::AnyClass::get(c"WKWebView") else {
            return false;
        };
        if responder.isKindOfClass(web) {
            return true;
        }
        let Some(view) = responder.downcast_ref::<NSView>() else {
            return false;
        };
        // SAFETY: an NSView's superview, on the main thread the pump runs on.
        let mut at = unsafe { view.superview() };
        for _ in 0..16 {
            match at {
                Some(v) if v.isKindOfClass(web) => return true,
                // SAFETY: as above.
                Some(v) => at = unsafe { v.superview() },
                None => return false,
            }
        }
        false
    }

    fn command_chord_is_the_apps(characters: Option<&str>, control: bool, option: bool) -> bool {
        if control || option {
            return false;
        }
        let Some(key) = characters.and_then(|c| c.chars().next()) else {
            return false;
        };
        !matches!(key.to_ascii_lowercase(), 'q' | 'w' | 'h' | 'm' | '`' | '~')
    }

    #[cfg(test)]
    mod key_name_tests {
        use super::{command_chord_is_the_apps, portable_key_name};

        #[test]
        fn command_shortcuts_reach_a_drawn_app_but_quit_stays_with_the_mac() {
            // K-1194: only Cmd-V used to get through, so Save, Copy, Cut,
            // Select All and Undo did nothing in a drawn editor.
            for key in ["s", "c", "x", "v", "a", "z", "S", "P", "o", "/", "["] {
                assert!(command_chord_is_the_apps(Some(key), false, false), "{key}");
            }
            for key in ["q", "w", "h", "m", "`", "Q", "W"] {
                assert!(!command_chord_is_the_apps(Some(key), false, false), "{key}");
            }
            assert!(!command_chord_is_the_apps(Some("h"), false, true));
            assert!(!command_chord_is_the_apps(Some("f"), true, false));
            assert!(!command_chord_is_the_apps(None, false, false));
        }

        #[test]
        fn the_keys_games_use_map_to_the_names_apps_hard_code() {
            // The exact strings bounce and cubes ask key-held for. A mapping
            // slip here is a game that works on Windows and not on a Mac,
            // which is precisely the bug this module exists to end.
            assert_eq!(portable_key_name(49, Some(" ")).as_deref(), Some("Space"));
            assert_eq!(portable_key_name(123, None).as_deref(), Some("ArrowLeft"));
            assert_eq!(portable_key_name(124, None).as_deref(), Some("ArrowRight"));
            assert_eq!(portable_key_name(126, None).as_deref(), Some("ArrowUp"));
            assert_eq!(portable_key_name(125, None).as_deref(), Some("ArrowDown"));
            assert_eq!(portable_key_name(36, Some("\r")).as_deref(), Some("Enter"));
            assert_eq!(portable_key_name(53, None).as_deref(), Some("Escape"));
            assert_eq!(portable_key_name(0, Some("a")).as_deref(), Some("a"));
            assert_eq!(
                portable_key_name(122, Some("\u{f704}")).as_deref(),
                Some("F1")
            );
            assert_eq!(
                portable_key_name(111, Some("\u{f70f}")).as_deref(),
                Some("F12")
            );
        }

        #[test]
        fn arrow_private_use_characters_never_leak_as_names() {
            // Arrows arrive with a private-use character attached; an unknown
            // key code with one must map to nothing rather than to garbage.
            assert_eq!(portable_key_name(200, Some("\u{f704}")), None);
            assert_eq!(portable_key_name(200, Some("\u{0008}")), None);
        }
    }

    impl AppKitWindowPrototype {
        /// Drain and dispatch pending NSApplication events without blocking.
        ///
        /// Real mouse and keyboard input only reaches AppKit views when the
        /// process pumps the application event queue. This is the manual,
        /// non-blocking equivalent of one `NSApplication::run` turn, called
        /// from the shared event-loop pump each tick.
        pub fn pump_app_events(&self) -> Result<usize, UiAdapterError> {
            let mtm = main_thread_marker()?;
            let app = NSApplication::sharedApplication(mtm);
            let mut dispatched = 0usize;

            // Drain autoreleased objects every frame. This runtime drives its
            // own manual pump (nextEventMatchingMask in a loop) instead of
            // running [NSApp run], so the top-level autorelease pool AppKit
            // installs never cycles. Every dequeued NSEvent -- and every
            // NSImage / NSBitmapImageRep / NSImageView a frame builds during
            // sendEvent -- is autoreleased and would otherwise accumulate for
            // the life of the process. A full-window game re-presenting at
            // 60fps reached tens of gigabytes and was force-quit. Wrapping the
            // pump in a pool that drains each call keeps a windowed app flat.
            autoreleasepool(|_pool| {
                loop {
                    // SAFETY: Called on the main thread; a nil date means "do
                    // not wait", so this never blocks the runtime.
                    let event = unsafe {
                        app.nextEventMatchingMask_untilDate_inMode_dequeue(
                            NSEventMask::Any,
                            None,
                            NSDefaultRunLoopMode,
                            true,
                        )
                    };
                    let Some(event) = event else {
                        break;
                    };
                    // Scroll is recorded and still sent on: unlike a keypress
                    // it has no beeping responder to protect against, and a
                    // lowered NSScrollView must keep scrolling itself.
                    self.capture_wheel_event(&event);
                    self.capture_mouse_event(&event);
                    if self.capture_key_event(&event) {
                        // A game key: recorded for the runtime, not dispatched.
                        // Sending it on would reach a responder chain where no
                        // drawn view listens, whose answer to every keypress is
                        // the system beep.
                        dispatched += 1;
                        continue;
                    }
                    app.sendEvent(&event);
                    dispatched += 1;
                }
                app.updateWindows();
            });

            Ok(dispatched)
        }

        /// Record a scroll wheel or trackpad gesture as a raw sample.
        ///
        /// AppKit reports two shapes through one event type. A trackpad and a
        /// Magic Mouse set `hasPreciseScrollingDeltas` and give deltas already
        /// in points; a notched mouse wheel leaves it false and gives about 1
        /// per notch, which is scaled to the same ~20 points per notch the
        /// winit adapters use, so the same gesture moves a list the same
        /// distance on every system.
        ///
        /// AppKit's positive `scrollingDeltaY` moves content down the screen,
        /// which is the opposite of a growing scroll offset, so both axes are
        /// negated. `isDirectionInvertedFromDevice` is macOS's "natural
        /// scrolling" preference already applied, and inverting again puts the
        /// person's own setting back the way they chose it.
        fn capture_wheel_event(&self, event: &NSEvent) {
            if event.r#type() != NSEventType::ScrollWheel {
                return;
            }
            // Only this session's window. An event for another window would
            // otherwise be attributed here and scroll the wrong content.
            let Ok(mtm) = main_thread_marker() else {
                return;
            };
            match event.window(mtm) {
                Some(target) if target == self.window => {}
                _ => return,
            }

            let scale = if event.hasPreciseScrollingDeltas() {
                1.0
            } else {
                20.0
            };
            let mut dx = -(event.scrollingDeltaX() as f32) * scale;
            let mut dy = -(event.scrollingDeltaY() as f32) * scale;
            if event.isDirectionInvertedFromDevice() {
                dx = -dx;
                dy = -dy;
            }
            if dx.abs() <= f32::EPSILON && dy.abs() <= f32::EPSILON {
                return;
            }

            // locationInWindow is in AppKit's bottom-up window coordinates;
            // Krate logical coordinates run top-down from the content area's
            // top-left, which is the space every app hit-tests in.
            //
            // Flipped against `effective_content_rect`, NOT `contentLayoutRect`
            // -- a full-bleed window owns the title-bar band, so its content is
            // taller than the layout rect and flipping against the short one
            // shifts every gesture by the title-bar height (K-141).
            let point = event.locationInWindow();
            let content_height = effective_content_rect(&self.window).size.height;
            let x = point.x as f32;
            let y = (content_height - point.y) as f32;

            let flags = event.modifierFlags();
            let modifiers = krate_adapter_common::ui::Modifiers {
                shift: flags.contains(NSEventModifierFlags::Shift),
                control: flags.contains(NSEventModifierFlags::Control),
                alt: flags.contains(NSEventModifierFlags::Option),
                meta: flags.contains(NSEventModifierFlags::Command),
            };

            PENDING_WHEEL_SAMPLES.with(|slot| {
                slot.borrow_mut()
                    .push(krate_adapter_common::ui::RawWheelSample {
                        window: self.id,
                        x,
                        y,
                        dx,
                        dy,
                        modifiers,
                    });
            });
        }

        /// Record a mouse press or release as a raw pointer sample.
        ///
        /// Without this a drawn app could not be clicked at all. AppKit sends
        /// mouse events down the responder chain, and a canvas app is an
        /// NSImageView that answers nothing -- so every click was delivered to
        /// a view with no handler and silently dropped. Exactly the hole that
        /// existed for scroll wheel, found the same way: an app that looked
        /// right and could not be used.
        ///
        /// The event is still sent on afterwards, so real AppKit controls in
        /// the same window keep working.
        fn capture_mouse_event(&self, event: &NSEvent) {
            use krate_adapter_common::ui::PointerButton;
            // Every button and every movement feeds the window's pointer
            // tracker (IC-909); the primary press and release also go on as
            // the raw samples widget hit-testing has always used.
            // A right-click opens the window's own menu (IC-1002): every view
            // in it must carry the menu before AppKit asks for it.
            if matches!(event.r#type(), NSEventType::RightMouseDown)
                || (event.r#type() == NSEventType::LeftMouseDown
                    && event
                        .modifierFlags()
                        .contains(NSEventModifierFlags::Control))
            {
                crate::menus::refresh_context(&self.window);
            }
            let (button, pressed, moved) = match event.r#type() {
                NSEventType::LeftMouseDown => (Some(PointerButton::Primary), true, false),
                NSEventType::LeftMouseUp => (Some(PointerButton::Primary), false, false),
                NSEventType::RightMouseDown => (Some(PointerButton::Secondary), true, false),
                NSEventType::RightMouseUp => (Some(PointerButton::Secondary), false, false),
                NSEventType::OtherMouseDown | NSEventType::OtherMouseUp => {
                    let which = if event.buttonNumber() == 2 {
                        PointerButton::Middle
                    } else {
                        PointerButton::Other
                    };
                    (
                        Some(which),
                        event.r#type() == NSEventType::OtherMouseDown,
                        false,
                    )
                }
                NSEventType::MouseMoved
                | NSEventType::LeftMouseDragged
                | NSEventType::RightMouseDragged
                | NSEventType::OtherMouseDragged => (None, false, true),
                _ => return,
            };

            // Only this session's window, for the same reason as scroll: an
            // event for another window would be attributed here and click the
            // wrong content.
            let Ok(mtm) = main_thread_marker() else {
                return;
            };
            match event.window(mtm) {
                Some(target) if target == self.window => {}
                _ => return,
            }

            // locationInWindow is bottom-up in window space; Krate logical
            // coordinates run top-down from the content area's top-left, which
            // is the space every app hit-tests in. Getting this wrong would be
            // worse than no clicks: they would land mirrored.
            //
            // `effective_content_rect`, not `contentLayoutRect`: a full-bleed
            // window's content includes the title-bar band, and flipping
            // against the shorter layout rect put every click about a title
            // bar too high. The header row of a full-bleed app -- its search
            // field, its buttons, its tabs -- is exactly what that offset
            // moves out of reach, so the app read as completely dead to
            // clicks while still animating happily (K-141).
            let point = event.locationInWindow();
            let content = effective_content_rect(&self.window).size;
            let content_height = content.height;
            let x = point.x as f32;
            let y = (content_height - point.y) as f32;

            let inside = x >= 0.0
                && y >= 0.0
                && f64::from(x) <= content.width
                && f64::from(y) <= content_height;
            with_pointer(self.id, |tracker| {
                if inside {
                    tracker.moved_to(x, y);
                } else {
                    tracker.left();
                }
                if moved {
                    // AppKit's mouse deltas already run right and down.
                    tracker.moved_by(event.deltaX() as f32, event.deltaY() as f32);
                }
                if let Some(button) = button {
                    tracker.button(button, pressed);
                }
            });
            if button != Some(PointerButton::Primary) {
                return;
            }

            PENDING_POINTER_SAMPLES.with(|slot| {
                slot.borrow_mut()
                    .push(krate_adapter_common::ui::RawPointerSample {
                        window: self.id,
                        x,
                        y,
                        pressed,
                    });
            });
        }

        /// Shift, Control, Option and Command, as keys a game can bind.
        ///
        /// AppKit reports these only as a change of modifier flags, never as
        /// key presses, so before this a game could not crouch on Control or
        /// walk on Shift on a Mac. Which key changed is in the key code;
        /// whether it is now down is in the flags.
        fn capture_modifier_event(&self, event: &NSEvent) {
            let Ok(mtm) = main_thread_marker() else {
                return;
            };
            match event.window(mtm) {
                Some(target) if target == self.window => {}
                _ => return,
            }
            let flags = event.modifierFlags();
            let (key, flag) = match event.keyCode() {
                56 | 60 => ("Shift", NSEventModifierFlags::Shift),
                59 | 62 => ("Control", NSEventModifierFlags::Control),
                58 | 61 => ("Alt", NSEventModifierFlags::Option),
                55 | 54 => ("Meta", NSEventModifierFlags::Command),
                _ => return,
            };
            let modifiers = krate_adapter_common::ui::Modifiers {
                shift: flags.contains(NSEventModifierFlags::Shift),
                control: flags.contains(NSEventModifierFlags::Control),
                alt: flags.contains(NSEventModifierFlags::Option),
                meta: flags.contains(NSEventModifierFlags::Command),
            };
            PENDING_KEY_SAMPLES.with(|slot| {
                slot.borrow_mut()
                    .push(krate_adapter_common::ui::RawKeySample {
                        window: self.id,
                        key: key.to_string(),
                        pressed: flags.contains(flag),
                        modifiers,
                        text: None,
                    });
            });
        }

        /// Record a key event as a raw sample, unless a native text control
        /// is being edited.
        ///
        /// Returns true when the event was captured and must not be sent on.
        /// When the window's first responder is a text view -- the field
        /// editor AppKit installs while an NSTextField is being edited -- the
        /// event belongs to that field and is forwarded untouched, so typing
        /// in real controls keeps working. Everything else is game input.
        fn capture_key_event(&self, event: &NSEvent) -> bool {
            let event_type = event.r#type();
            if event_type == NSEventType::FlagsChanged {
                self.capture_modifier_event(event);
                // Still sent on: menus and text fields track modifiers too.
                return false;
            }
            let pressed = match event_type {
                NSEventType::KeyDown => true,
                NSEventType::KeyUp => false,
                _ => return false,
            };

            let responder = self.window.firstResponder();
            let editing_text = responder
                .as_ref()
                .is_some_and(|responder| responder.isKindOfClass(NSText::class()));
            if editing_text {
                return false;
            }
            // A web page in the window (IC-927, IC-1004) has the keyboard:
            // its text fields, its shortcuts and its own key handling are the
            // page's, as in any browser. Kept here, every key a person typed
            // into a wrapped web app went to Krate's game-key samples and
            // the page's field stayed empty.
            if responder.as_deref().is_some_and(inside_web_view) {
                return false;
            }

            // A Command shortcut in a window the app draws itself is the
            // app's: no responder there takes the menu's copy: or paste:, so
            // Cmd-S, Cmd-C and Cmd-V did nothing in every drawn editor on a
            // Mac (K-1109, K-1194). The few macOS owns stay with the menu and
            // the system -- an app you cannot quit is a worse bug.
            let flags = event.modifierFlags();
            if flags.contains(NSEventModifierFlags::Command) {
                let chars = event.charactersIgnoringModifiers();
                if !command_chord_is_the_apps(
                    chars.as_deref().map(|c| c.to_string()).as_deref(),
                    flags.contains(NSEventModifierFlags::Control),
                    flags.contains(NSEventModifierFlags::Option),
                ) {
                    return false;
                }
            }

            // A window typing into something hands its keys to the input
            // method (IC-1020). While a word is composed they are all its
            // own, before any shortcut; otherwise a menu shortcut wins, below.
            let mut route = KeyRoute::Plain;
            let composing = crate::composition::composing(self.id).is_some();
            if composing || !pressed {
                route = crate::composition::key(&self.window, self.id, event, pressed);
                if route == KeyRoute::Taken {
                    return true;
                }
            }

            let characters = event.charactersIgnoringModifiers();
            let characters = characters.as_deref().map(|text| text.to_string());
            let key_code = event.keyCode();
            let Some(key) = portable_key_name(key_code, characters.as_deref()) else {
                // Unknown key: captured anyway so it cannot beep, but no
                // sample -- there is no portable name an app could ask for.
                // The keys that switch a Japanese keyboard are among them.
                if pressed && !composing {
                    route = crate::composition::key(&self.window, self.id, event, true);
                }
                // What a key with no name types is still typed.
                if let KeyRoute::Typed(Some(text)) = route {
                    if !text.chars().any(char::is_control) {
                        push_typed_text(self.id, text);
                    }
                }
                return true;
            };
            // A shortcut of the app's own menu bar chooses its item, as a
            // click does (IC-1002): the menu takes it, the item flashes, and
            // the app is not handed the key as well.
            if pressed {
                let chord = krate_adapter_common::ui::Modifiers {
                    shift: flags.contains(NSEventModifierFlags::Shift),
                    control: flags.contains(NSEventModifierFlags::Control),
                    alt: flags.contains(NSEventModifierFlags::Option),
                    meta: flags.contains(NSEventModifierFlags::Command),
                };
                if crate::menus::bar_has_shortcut(&key, chord)
                    && crate::menus::perform_key_equivalent(event)
                {
                    return true;
                }
            }
            // Escape always gives a held pointer back, whatever the app does
            // with the key (IC-909). The app still gets the key.
            if key == "Escape" && pressed {
                release_pointer(self.id);
            }
            if pressed && !composing {
                route = crate::composition::key(&self.window, self.id, event, true);
                if route == KeyRoute::Taken {
                    return true;
                }
            }

            let modifiers = krate_adapter_common::ui::Modifiers {
                shift: flags.contains(NSEventModifierFlags::Shift),
                control: flags.contains(NSEventModifierFlags::Control),
                alt: flags.contains(NSEventModifierFlags::Option),
                meta: flags.contains(NSEventModifierFlags::Command),
            };

            // Printable text travels with the press, the same shape the winit
            // adapters produce, so the host's text synthesis works unchanged.
            // A Command chord types nothing: Cmd-V is a paste, not a "v".
            // The input method's answer, when it was asked, is the text: an
            // Option key's character, a dead key's accent on its letter.
            let characters = match route {
                KeyRoute::Typed(text) => text,
                _ => characters,
            };
            let text = if pressed && !flags.contains(NSEventModifierFlags::Command) {
                characters.filter(|value| {
                    value.chars().next().is_some_and(|ch| {
                        !ch.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&ch)
                    })
                })
            } else {
                None
            };

            // Attributed to this session's window. The pump serves the whole
            // application queue, but every sample-driven app today is a
            // single-window game; multi-window key routing can pick the true
            // target window when an app exists to need it.
            PENDING_KEY_SAMPLES.with(|slot| {
                slot.borrow_mut()
                    .push(krate_adapter_common::ui::RawKeySample {
                        window: self.id,
                        key,
                        pressed,
                        modifiers,
                        text,
                    });
            });
            true
        }
    }

    fn main_thread_marker() -> Result<MainThreadMarker, UiAdapterError> {
        MainThreadMarker::new().ok_or_else(|| {
            UiAdapterError::Unsupported(
                "AppKit windows must be created on the macOS main thread".to_string(),
            )
        })
    }

    /// Wear the opened app's own icon in the dock.
    ///
    /// The **icon** is settable at run time: `setApplicationIconImage:` changes
    /// what the dock shows for this process, immediately.
    ///
    /// The **name** is not. It was tried here first and measured not to work:
    /// writing `CFBundleName` (and `CFBundleDisplayName`) into the running
    /// process's info dictionary succeeds -- the dictionary really is mutable
    /// and reads back the new value -- but macOS never consults it for an
    /// unbundled executable. It takes the dock name from the executable's file
    /// name, so the tile still said "krate". The name therefore has to come
    /// from a real `.app` wrapper around a per-app executable, which is what
    /// `krate install` builds; see `install_app` in the CLI.
    pub(crate) fn set_process_identity(_name: &str, icon_png: Option<&[u8]>) {
        let Ok(mtm) = main_thread_marker() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        if let Some(bytes) = icon_png {
            if let Some(image) = image_from_png(bytes, mtm) {
                unsafe { app.setApplicationIconImage(Some(&image)) };
            }
        }
    }

    /// Decode PNG bytes into an NSImage, or `None` if they are not an image.
    fn image_from_png(bytes: &[u8], _mtm: MainThreadMarker) -> Option<Retained<NSImage>> {
        use objc2_foundation::NSData;
        let data = NSData::with_bytes(bytes);
        // initWithData: is the documented NSImage decoder; it returns nil for
        // data it cannot read, which the Option checks.
        NSImage::initWithData(NSImage::alloc(), &data)
    }

    /// Give the app an Edit menu so the standard clipboard shortcuts work.
    ///
    /// macOS routes Cmd+X/C/V/A through the application's main menu to the
    /// first responder. Without a menu the keystrokes reach nothing, which is
    /// why a bare window can be typed into but not pasted into. Targeting `nil`
    /// (the default `addItemWithTitle_action_keyEquivalent` behavior) sends
    /// each item down the responder chain, where the focused NSTextField
    /// already implements `cut:`, `copy:`, `paste:`, and `selectAll:`. Idempotent:
    /// the menu is installed only once per process.
    fn install_edit_menu(app: &NSApplication, _mtm: MainThreadMarker) {
        if app.mainMenu().is_some() {
            return;
        }
        // The FIRST item of a main menu is the application menu, whatever it
        // is called. With Edit first, Edit became the app menu and nothing
        // anywhere offered Quit: Cmd+Q and Cmd+W did nothing in every Krate
        // app on a Mac, and the app's own menu held Undo and Paste (K-918).
        // The standard App, Edit and Window menus are built in one place now
        // (menus.rs), the same ones an app's own bar is put between
        // (IC-1002).
        if let Err(error) = crate::menus::install_bar(None, "") {
            tracing_free_note(&error);
        }
    }

    /// Nothing here may fail a window: a bar that could not be built leaves
    /// the window without one, which the person can still close.
    fn tracing_free_note(error: &str) {
        if std::env::var_os("KRATE_MENU_TRACE").is_some() {
            eprintln!("menus: {error}");
        }
    }

    fn create_native_window(mtm: MainThreadMarker, options: &WindowOptions) -> Retained<NSWindow> {
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(options.size.width as f64, options.size.height as f64),
        );

        // SAFETY: AppKit requires NSWindow allocation and initialization on the
        // main thread. The caller holds MainThreadMarker, and objc2 keeps the
        // returned NSWindow retained while AppKitWindowPrototype is alive.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        let title = NSString::from_str(&options.title);
        window.setTitle(&title);
        window.center();
        // Out of screenshots, recordings and screen sharing when the
        // organisation says so for this app (G17).
        if krate_adapter_common::ui::windows_kept_from_capture() {
            window.setSharingType(objc2_app_kit::NSWindowSharingType::None);
        }
        // Without this AppKit sends no movement at all, only presses: an app
        // could never know where the pointer is until it clicked (IC-909).
        window.setAcceptsMouseMovedEvents(true);
        // A floating video stays above every other window (K-1358).
        if options.on_top {
            window.setLevel(3); // NSFloatingWindowLevel
        }
        window
    }

    fn create_draw_view(mtm: MainThreadMarker, rect: NSRect) -> Retained<NSView> {
        let view = NSView::initWithFrame(NSView::alloc(mtm), rect);
        view.setWantsLayer(true);
        view
    }

    fn ns_color_from_appkit_color(color: AppKitColor) -> Retained<NSColor> {
        NSColor::colorWithSRGBRed_green_blue_alpha(
            color.red as f64,
            color.green as f64,
            color.blue as f64,
            color.alpha as f64,
        )
    }

    /// The rectangle the app's content should fill. A standard window works
    /// in `contentLayoutRect` (below the title bar); a full-bleed window owns
    /// the title-bar band as well, so its content is the whole content view
    /// (K-117). Detected from the style mask so no separate flag can drift.
    fn effective_content_rect(window: &NSWindow) -> NSRect {
        if window
            .styleMask()
            .contains(NSWindowStyleMask::FullSizeContentView)
        {
            if let Some(view) = window.contentView() {
                return view.bounds();
            }
        }
        window.contentLayoutRect()
    }

    fn notification_window(notification: &NSNotification) -> Option<Retained<NSWindow>> {
        notification.object()?.downcast::<NSWindow>().ok()
    }

    fn size_from_rect(rect: NSRect) -> Result<WindowSize, UiAdapterError> {
        let width = logical_edge_to_u32(rect.size.width);
        let height = logical_edge_to_u32(rect.size.height);
        WindowSize::new(width, height)
    }

    fn logical_edge_to_u32(value: f64) -> u32 {
        if !value.is_finite() || value < 1.0 || value > u32::MAX as f64 {
            return 0;
        }

        value.round() as u32
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use krate_adapter_common::ui::WindowSize;

        #[test]
        fn appkit_backend_reports_native_target() {
            let backend = AppKitWindowBackend;
            assert_eq!(backend.backend_kind(), WindowBackendKind::AppKit);
            assert!(backend.is_available());
        }

        #[test]
        fn appkit_main_thread_gate_is_explicit() {
            let backend = AppKitWindowBackend;
            assert!(backend.is_available());
            let options =
                WindowOptions::new("Krate AppKit prototype", WindowSize::new(640, 480).unwrap())
                    .unwrap();
            assert_eq!(options.title, "Krate AppKit prototype");
        }

        #[test]
        #[ignore = "opens a real AppKit window on the local macOS desktop"]
        fn ignored_smoke_can_create_and_show_appkit_window() {
            let adapter = MacosUiAdapter::new();
            let backend = AppKitWindowBackend;
            let options =
                WindowOptions::new("Krate AppKit prototype", WindowSize::new(640, 480).unwrap())
                    .unwrap();
            let window = backend
                .create_window(&adapter, options)
                .expect("create appkit window");
            backend
                .show_window(&adapter, &window)
                .expect("show appkit window");
            assert_eq!(window.native_handle().backend, WindowBackendKind::AppKit);
        }

        #[test]
        #[ignore = "opens a real AppKit window on the local macOS desktop"]
        fn ignored_smoke_can_snapshot_and_sync_appkit_window_state() {
            let adapter = MacosUiAdapter::new();
            let backend = AppKitWindowBackend;
            let options = WindowOptions::new(
                "Krate AppKit event bridge",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap();
            let window = backend
                .create_window(&adapter, options)
                .expect("create appkit window");
            let snapshot = backend
                .sync_window_state(&adapter, &window, None)
                .expect("sync appkit state");

            assert_eq!(snapshot.size, WindowSize::new(640, 480).unwrap());
            assert!(snapshot.scale > 0.0);
        }

        #[test]
        #[ignore = "opens a real AppKit window on the local macOS desktop"]
        fn ignored_smoke_can_refresh_appkit_window_session() {
            let adapter = MacosUiAdapter::new();
            let backend = AppKitWindowBackend;
            let options =
                WindowOptions::new("Krate AppKit session", WindowSize::new(640, 480).unwrap())
                    .unwrap();
            let mut session = backend
                .create_session(&adapter, options)
                .expect("create appkit session");

            session
                .show(&backend, &adapter)
                .expect("show appkit session");
            let snapshot = session
                .refresh(&backend, &adapter)
                .expect("refresh appkit session");

            assert_eq!(session.id(), session.window().id());
            assert_eq!(session.native_handle().backend, WindowBackendKind::AppKit);
            assert_eq!(session.last_snapshot(), Some(snapshot));
            assert!(snapshot.scale > 0.0);
        }

        #[test]
        #[ignore = "opens a real AppKit window on the local macOS desktop"]
        fn ignored_smoke_can_attach_appkit_draw_view_surface() {
            let adapter = MacosUiAdapter::new();
            let backend = AppKitWindowBackend;
            let options =
                WindowOptions::new("Krate AppKit draw view", WindowSize::new(640, 480).unwrap())
                    .unwrap();
            let mut session = backend
                .create_session(&adapter, options)
                .expect("create appkit session");
            session
                .refresh(&backend, &adapter)
                .expect("refresh appkit session");
            let mut state = session
                .create_draw_surface_state(AppKitColor::KRATE_BLUE)
                .expect("draw surface state");
            let mut view = session
                .attach_draw_view_surface(&mut state)
                .expect("attach draw view");

            assert_eq!(view.window(), session.id());
            assert_ne!(view.native_view_handle(), 0);
            assert_eq!(view.frame().frame_index, 1);

            let updated = view.request_display(&mut state);
            assert_eq!(updated.frame.frame_index, 2);
            assert!(updated.needs_display);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {

    /// Non-macOS builds have no windows and therefore no scales.
    pub fn record_window_scale(_id: WindowId, _scale: f32) {}
    pub fn lookup_window_scale(_id: WindowId) -> Option<f32> {
        None
    }
    use super::*;

    /// Key capture is a macOS-AppKit concern; off this platform the adapter is
    /// a set of placeholders and there is nothing to capture. Present so the
    /// unconditional re-export resolves on every target -- the same reason the
    /// placeholder types below exist.
    pub fn take_raw_key_samples() -> Vec<krate_adapter_common::ui::RawKeySample> {
        Vec::new()
    }

    /// Wheel capture is a macOS-AppKit concern, for the same reason as keys
    /// above. Present so the unconditional re-export resolves everywhere.
    pub fn take_raw_wheel_samples() -> Vec<krate_adapter_common::ui::RawWheelSample> {
        Vec::new()
    }

    /// Pointer capture, same reason.
    pub fn take_raw_pointer_samples() -> Vec<krate_adapter_common::ui::RawPointerSample> {
        Vec::new()
    }

    /// No pointer off macOS: nowhere, nothing held.
    pub fn pointer_state(_id: WindowId) -> krate_adapter_common::ui::PointerTracker {
        krate_adapter_common::ui::PointerTracker::default()
    }

    pub fn take_pointer_motion(_id: WindowId) -> (f32, f32) {
        (0.0, 0.0)
    }

    pub fn pointer_focus_lost(_id: WindowId) {}

    /// Placeholder returned only on macOS builds.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AppKitWindowPrototype {
        id: WindowId,
        native_handle: NativeWindowHandle,
    }

    /// Placeholder returned only on macOS builds.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct AppKitDrawViewSurface {
        snapshot: AppKitDrawViewSurfaceSnapshot,
    }

    /// Placeholder returned only on macOS builds.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AppKitWindowNativeDelegate;

    /// Placeholder returned only on macOS builds.
    #[derive(Debug, Clone, PartialEq)]
    pub struct AppKitWidgetSurface {
        snapshot: AppKitWidgetSurfaceSnapshot,
    }

    impl AppKitWidgetSurface {
        /// Return the lowering result snapshot for this surface.
        pub fn snapshot(&self) -> AppKitWidgetSurfaceSnapshot {
            self.snapshot.clone()
        }

        /// Return how many native controls this surface owns.
        pub fn widget_count(&self) -> usize {
            0
        }

        /// Native control handles are only available on macOS.
        pub fn native_control_handle(&self, _widget: WidgetId) -> Option<u64> {
            None
        }

        /// AppKit text updates are only available on macOS.
        pub fn set_text(&self, _widget: WidgetId, _text: &str) -> Result<(), UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit widget text is only available on macOS".to_string(),
            ))
        }

        /// AppKit text reads are only available on macOS.
        pub fn text(&self, _widget: WidgetId) -> Result<String, UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit widget text is only available on macOS".to_string(),
            ))
        }

        /// No native controls exist off macOS, so nothing is editable.
        pub fn editable_widgets(&self) -> Vec<WidgetId> {
            Vec::new()
        }

        /// No native controls exist off macOS, so nothing composes in one.
        pub fn composing(&self) -> Option<WidgetId> {
            None
        }

        /// No native controls exist off macOS, so there is nothing to tear down.
        pub fn teardown(&self) {}

        /// AppKit clicks are only available on macOS.
        pub fn perform_click(&self, _widget: WidgetId) -> Result<(), UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit widget clicks are only available on macOS".to_string(),
            ))
        }
    }

    impl AppKitWindowPrototype {
        /// Nothing is on screen in a build that is not for a Mac.
        pub fn order_out(&self) {}

        /// There is no input method to compose with off macOS.
        pub fn set_typing(&self, _spot: Option<krate_adapter_common::composition::TypingSpot>) {}

        /// Full-bleed windows are only available in macOS builds; the stub
        /// reports no size change so callers queue nothing (K-117).
        pub fn set_full_bleed(&self, _enabled: bool) -> Option<WindowSize> {
            None
        }

        /// Holding the pointer needs AppKit.
        pub fn set_pointer_capture(&self, capture: bool) -> Result<(), UiAdapterError> {
            if capture {
                Err(UiAdapterError::Unsupported(
                    "holding the pointer needs a macOS window".to_string(),
                ))
            } else {
                Ok(())
            }
        }

        /// AppKit widget lowering is only available in macOS builds.
        pub fn lower_widget_placements(
            &self,
            _placements: &[AppKitWidgetPlacement],
            _delegate: &AppKitWindowNativeDelegate,
            _previous: Option<AppKitWidgetSurface>,
        ) -> Result<AppKitWidgetSurface, UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit widget lowering is only available on macOS".to_string(),
            ))
        }
        /// Return the stable Krate window id.
        pub fn id(&self) -> WindowId {
            self.id
        }

        /// Return the opaque AppKit handle attached to the shared window registry.
        pub fn native_handle(&self) -> NativeWindowHandle {
            self.native_handle
        }

        /// AppKit snapshots are only available in macOS builds.
        pub fn snapshot(&self) -> Result<AppKitWindowSnapshot, UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit window snapshots are only available on macOS".to_string(),
            ))
        }

        /// AppKit draw views are only available in macOS builds.
        pub fn attach_draw_view_surface(
            &self,
            _state: &mut AppKitDrawSurfaceState,
        ) -> Result<AppKitDrawViewSurface, UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit draw views are only available on macOS".to_string(),
            ))
        }

        /// AppKit delegates are only available in macOS builds.
        pub fn install_native_delegate(
            &self,
        ) -> Result<AppKitWindowNativeDelegate, UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit window delegates are only available on macOS".to_string(),
            ))
        }

        /// AppKit event pumping is only available in macOS builds.
        pub fn pump_app_events(&self) -> Result<usize, UiAdapterError> {
            Ok(0)
        }
    }

    impl AppKitDrawViewSurface {
        /// Return the stable Krate window id this view belongs to.
        pub fn window(&self) -> WindowId {
            self.snapshot.window
        }

        /// Return the opaque native view handle.
        pub fn native_view_handle(&self) -> u64 {
            self.snapshot.native_view_handle
        }

        /// Return the last frame snapshot.
        pub fn frame(&self) -> AppKitDrawFrame {
            self.snapshot.frame
        }

        /// Return the latest view-surface snapshot.
        pub fn snapshot(&self) -> AppKitDrawViewSurfaceSnapshot {
            self.snapshot
        }

        /// Marking an AppKit view dirty is only available in macOS builds.
        pub fn request_display(
            &mut self,
            _state: &mut AppKitDrawSurfaceState,
        ) -> AppKitDrawViewSurfaceSnapshot {
            self.snapshot
        }
    }

    impl AppKitWindowNativeDelegate {
        /// Return the number of queued AppKit callbacks.
        pub fn pending_callbacks(&self) -> usize {
            0
        }

        /// Return whether no AppKit callbacks are waiting.
        pub fn is_empty(&self) -> bool {
            true
        }

        /// Drain queued AppKit callbacks in delivery order.
        pub fn drain_callbacks(&self) -> Vec<AppKitWindowDelegateCallback> {
            Vec::new()
        }
    }

    impl AppKitWindowBackend {
        /// AppKit is only available in macOS builds.
        pub fn create_window(
            &self,
            _adapter: &MacosUiAdapter,
            _options: WindowOptions,
        ) -> Result<AppKitWindowPrototype, UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit windows are only available on macOS".to_string(),
            ))
        }

        /// AppKit is only available in macOS builds.
        pub fn show_window(
            &self,
            _adapter: &MacosUiAdapter,
            _window: &AppKitWindowPrototype,
        ) -> Result<(), UiAdapterError> {
            Err(UiAdapterError::Unsupported(
                "AppKit windows are only available on macOS".to_string(),
            ))
        }
    }
}

#[cfg(target_os = "macos")]
pub use platform::push_raw_pointer_sample;
pub use platform::take_raw_key_samples;
pub use platform::take_raw_pointer_samples;
pub use platform::take_raw_wheel_samples;
pub use platform::AppKitDrawViewSurface;
pub use platform::AppKitWidgetSurface;
pub use platform::AppKitWindowNativeDelegate;
pub use platform::AppKitWindowPrototype;
pub use platform::{lookup_window_scale, record_window_scale};
pub use platform::{pointer_focus_lost, pointer_state, take_pointer_motion};

fn validate_color_channel(name: &str, value: f32) -> Result<(), UiAdapterError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(UiAdapterError::InvalidWidgetStyle(format!(
            "AppKit color channel {name} must be finite and between 0 and 1"
        )));
    }

    Ok(())
}

fn validate_scale_factor(value: f32) -> Result<(), UiAdapterError> {
    if !value.is_finite() || value <= 0.0 || value > 8.0 {
        return Err(UiAdapterError::InvalidScaleFactor(format!(
            "{value} must be finite and between 0 and 8"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use krate_adapter_common::ui::UiEvent;

    #[test]
    fn appkit_widget_placement_validates_kind_and_geometry() {
        let widget = WidgetId::new(7).unwrap();

        assert!(AppKitWidgetPlacement::new(
            widget,
            WidgetKind::Button,
            Some("Save".to_string()),
            10.0,
            20.0,
            120.0,
            32.0,
        )
        .is_ok());

        // Slider, radio, switch, progress, grid, canvas, and tabs all lower now,
        // so the refusal case is `image` -- the one kind still genuinely
        // unimplemented on every host, because it needs decoding and drawing
        // rather than a layout rule.
        assert!(
            AppKitWidgetPlacement::new(widget, WidgetKind::Slider, None, 0.0, 0.0, 10.0, 10.0)
                .is_ok()
        );
        assert!(
            AppKitWidgetPlacement::new(widget, WidgetKind::Tabs, None, 0.0, 0.0, 10.0, 10.0)
                .is_ok()
        );
        // Image used to be refused here: the node model carried no picture, so
        // accepting one would have lowered an empty box. It carries pixels now
        // and NSImageView draws them, so the refusal is the thing that would be
        // wrong.
        assert!(
            AppKitWidgetPlacement::new(widget, WidgetKind::Image, None, 0.0, 0.0, 10.0, 10.0)
                .is_ok()
        );
        assert!(matches!(
            AppKitWidgetPlacement::new(widget, WidgetKind::Button, None, -1.0, 0.0, 10.0, 10.0),
            Err(UiAdapterError::Unsupported(_))
        ));
        // A zero-size placement is clamped, not refused. This used to error,
        // which crashed an app on a Mac that rendered fine on Windows, where
        // the winit adapter clamps. All three survive the same way now: a
        // widget too small to see beats a dead app.
        let clamped =
            AppKitWidgetPlacement::new(widget, WidgetKind::Button, None, 0.0, 0.0, 0.0, 10.0)
                .expect("zero size is clamped, not refused");
        assert!(
            clamped.width >= 1.0 && clamped.height >= 1.0,
            "a zero dimension must clamp up to at least one pixel, got {}x{}",
            clamped.width,
            clamped.height
        );

        // Negative and non-finite geometry are still refused: a clamp cannot
        // rescue a value that is not a coordinate at all, and letting it
        // through would place a widget at a nonsense location.
        assert!(matches!(
            AppKitWidgetPlacement::new(widget, WidgetKind::Button, None, -1.0, 0.0, 10.0, 10.0),
            Err(UiAdapterError::Unsupported(_))
        ));
        assert!(matches!(
            AppKitWidgetPlacement::new(widget, WidgetKind::Button, None, f32::NAN, 0.0, 10.0, 10.0),
            Err(UiAdapterError::Unsupported(_))
        ));
    }

    // `platform` is macOS-only, so this test cannot even compile elsewhere --
    // the Windows job caught it as "cannot find function ns_image_from_rgba".
    #[cfg(target_os = "macos")]
    #[test]
    fn a_picture_survives_the_buffer_it_was_built_from() {
        // The rep is asked to own its storage precisely so it does not borrow
        // the guest's Vec. If that ever regressed to a borrow, the picture
        // would read freed memory on the next repaint -- so the buffer is
        // dropped here before the image is used.
        use krate_adapter_common::ui::ImagePixels;
        let image = {
            let pixels = ImagePixels::new(2, 2, vec![255u8; 16]).expect("valid image");
            platform::ns_image_from_rgba(&pixels)
        };
        let image = image.expect("a 2x2 image should convert");
        assert_eq!(image.size().width, 2.0);
        assert_eq!(image.size().height, 2.0);
    }

    #[test]
    fn appkit_widget_placement_flips_y_for_appkit_origin() {
        let widget = WidgetId::new(3).unwrap();
        let placement = AppKitWidgetPlacement::new(
            widget,
            WidgetKind::TextField,
            None,
            16.0,
            24.0,
            200.0,
            28.0,
        )
        .unwrap();

        // Top-left logical y=24 with height 28 inside a 480-tall content view
        // must land at AppKit bottom-left origin y = 480 - (24 + 28) = 428.
        assert_eq!(placement.appkit_origin_y(480.0), 428.0);
        assert_eq!(placement.rect(), (16.0, 24.0, 200.0, 28.0));
    }

    #[test]
    fn appkit_widget_activation_queues_routed_pointer_event() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit activation",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        let widget = WidgetId::new(42).unwrap();
        UiAdapter::set_root(
            &adapter,
            id,
            krate_adapter_common::ui::WidgetNode {
                id: widget,
                parent: None,
                kind: WidgetKind::Button,
                label: Some("Save".to_string()),
                role: None,
                style: krate_adapter_common::ui::WidgetStyle::default(),
                checked: None,
                value: None,
                selected: None,
                text_cursor: None,
                pixels: None,
            },
        )
        .expect("set root widget");
        let mut state = AppKitWindowEventState::new(id);
        let bridge = AppKitWindowDelegateBridge;

        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WidgetActivated(widget),
            )
            .expect("widget activation");

        let events = WindowAdapter::drain_events(&adapter).expect("events");
        assert_eq!(
            events.last(),
            Some(&UiEvent::Pointer(PointerEvent {
                window: id,
                widget: Some(widget),
                x: 0.0,
                y: 0.0,
                button: Some(PointerButton::Primary),
                pressed: true,
                modifiers: Modifiers::default(),
            }))
        );
    }

    #[test]
    fn appkit_event_bridge_queues_shared_window_events_by_id() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new("Krate AppKit events", WindowSize::new(640, 480).unwrap()).unwrap(),
        )
        .expect("create window");
        let resized = WindowSize::new(800, 600).unwrap();

        backend
            .report_resized_for_id(&adapter, id, resized)
            .expect("resize");
        backend
            .report_focused_for_id(&adapter, id, true)
            .expect("focus");
        backend
            .report_scale_changed_for_id(&adapter, id, 2.0)
            .expect("scale");
        backend
            .report_close_requested_for_id(&adapter, id)
            .expect("close request");

        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::Resized { id, size: resized },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::ScaleChanged { id, scale: 2.0 },
                UiEvent::WindowCloseRequested(id),
            ]
        );
    }

    #[test]
    fn appkit_event_bridge_reuses_shared_scale_validation() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new("Krate AppKit scale", WindowSize::new(640, 480).unwrap()).unwrap(),
        )
        .expect("create window");

        assert!(matches!(
            backend.report_scale_changed_for_id(&adapter, id, 0.0),
            Err(UiAdapterError::InvalidScaleFactor(_))
        ));
    }

    #[test]
    fn appkit_snapshot_sync_queues_only_changed_window_state() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new("Krate AppKit snapshot", WindowSize::new(640, 480).unwrap())
                .unwrap(),
        )
        .expect("create window");
        let first = AppKitWindowSnapshot {
            visible: true,
            focused: false,
            size: WindowSize::new(640, 480).unwrap(),
            scale: 1.0,
        };

        backend
            .sync_snapshot_for_id(&adapter, id, first, None)
            .expect("sync first snapshot");

        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::Resized {
                    id,
                    size: first.size
                },
                UiEvent::WindowFocused { id, focused: false },
                UiEvent::ScaleChanged { id, scale: 1.0 },
            ]
        );

        backend
            .sync_snapshot_for_id(&adapter, id, first, Some(first))
            .expect("sync unchanged snapshot");
        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![]
        );

        let changed = AppKitWindowSnapshot {
            visible: true,
            focused: true,
            size: WindowSize::new(800, 600).unwrap(),
            scale: 2.0,
        };

        backend
            .sync_snapshot_for_id(&adapter, id, changed, Some(first))
            .expect("sync changed snapshot");

        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![
                UiEvent::Resized {
                    id,
                    size: changed.size
                },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::ScaleChanged { id, scale: 2.0 },
            ]
        );
    }

    #[test]
    fn appkit_event_state_handles_delegate_shaped_events() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new("Krate AppKit delegate", WindowSize::new(640, 480).unwrap())
                .unwrap(),
        )
        .expect("create window");
        let mut state = AppKitWindowEventState::new(id);
        let first = AppKitWindowSnapshot {
            visible: true,
            focused: false,
            size: WindowSize::new(640, 480).unwrap(),
            scale: 1.0,
        };

        state
            .handle_native_event(&backend, &adapter, AppKitWindowNativeEvent::Snapshot(first))
            .expect("initial snapshot");
        WindowAdapter::drain_events(&adapter).expect("drain initial snapshot");

        state
            .handle_native_event(
                &backend,
                &adapter,
                AppKitWindowNativeEvent::Resized(WindowSize::new(800, 600).unwrap()),
            )
            .expect("resize callback");
        state
            .handle_native_event(&backend, &adapter, AppKitWindowNativeEvent::Focused(true))
            .expect("focus callback");
        state
            .handle_native_event(
                &backend,
                &adapter,
                AppKitWindowNativeEvent::ScaleChanged(2.0),
            )
            .expect("scale callback");
        state
            .handle_native_event(&backend, &adapter, AppKitWindowNativeEvent::RedrawRequested)
            .expect("redraw callback");
        state
            .handle_native_event(&backend, &adapter, AppKitWindowNativeEvent::CloseRequested)
            .expect("close callback");

        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![
                UiEvent::Resized {
                    id,
                    size: WindowSize::new(800, 600).unwrap()
                },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::ScaleChanged { id, scale: 2.0 },
                UiEvent::RedrawRequested(id),
                UiEvent::WindowCloseRequested(id),
            ]
        );
        assert_eq!(
            state.last_snapshot(),
            Some(AppKitWindowSnapshot {
                visible: true,
                focused: true,
                size: WindowSize::new(800, 600).unwrap(),
                scale: 2.0,
            })
        );
    }

    #[test]
    fn appkit_event_state_does_not_cache_failed_scale_event() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new("Krate AppKit bad scale", WindowSize::new(640, 480).unwrap())
                .unwrap(),
        )
        .expect("create window");
        let mut state = AppKitWindowEventState::new(id);
        let first = AppKitWindowSnapshot {
            visible: true,
            focused: false,
            size: WindowSize::new(640, 480).unwrap(),
            scale: 1.0,
        };

        state
            .handle_native_event(&backend, &adapter, AppKitWindowNativeEvent::Snapshot(first))
            .expect("initial snapshot");
        WindowAdapter::drain_events(&adapter).expect("drain initial snapshot");

        assert!(matches!(
            state.handle_native_event(
                &backend,
                &adapter,
                AppKitWindowNativeEvent::ScaleChanged(0.0),
            ),
            Err(UiAdapterError::InvalidScaleFactor(_))
        ));
        assert_eq!(state.last_snapshot(), Some(first));
    }

    #[test]
    fn appkit_delegate_bridge_translates_callbacks_to_native_event_state() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let bridge = AppKitWindowDelegateBridge;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit delegate bridge",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        let mut state = AppKitWindowEventState::new(id);
        let first = AppKitWindowSnapshot {
            visible: true,
            focused: false,
            size: WindowSize::new(640, 480).unwrap(),
            scale: 1.0,
        };

        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::Snapshot(first),
            )
            .expect("initial snapshot");
        WindowAdapter::drain_events(&adapter).expect("drain initial snapshot");

        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WindowDidResize(WindowSize::new(900, 700).unwrap()),
            )
            .expect("resize callback");
        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WindowDidBecomeKey,
            )
            .expect("become key callback");
        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WindowDidResignKey,
            )
            .expect("resign key callback");
        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WindowDidChangeBackingScale(2.0),
            )
            .expect("scale callback");
        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::ViewNeedsDisplay,
            )
            .expect("display callback");
        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WindowShouldClose,
            )
            .expect("close callback");

        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![
                UiEvent::Resized {
                    id,
                    size: WindowSize::new(900, 700).unwrap()
                },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::WindowFocused { id, focused: false },
                UiEvent::ScaleChanged { id, scale: 2.0 },
                UiEvent::RedrawRequested(id),
                UiEvent::WindowCloseRequested(id),
            ]
        );
        assert_eq!(
            state.last_snapshot(),
            Some(AppKitWindowSnapshot {
                visible: true,
                focused: false,
                size: WindowSize::new(900, 700).unwrap(),
                scale: 2.0,
            })
        );
    }

    #[test]
    fn appkit_delegate_bridge_reuses_failed_scale_validation() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let bridge = AppKitWindowDelegateBridge;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit bad delegate scale",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        let mut state = AppKitWindowEventState::new(id);
        let first = AppKitWindowSnapshot {
            visible: true,
            focused: false,
            size: WindowSize::new(640, 480).unwrap(),
            scale: 1.0,
        };

        bridge
            .handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::Snapshot(first),
            )
            .expect("initial snapshot");
        WindowAdapter::drain_events(&adapter).expect("drain initial snapshot");

        assert!(matches!(
            bridge.handle_callback(
                &backend,
                &adapter,
                &mut state,
                AppKitWindowDelegateCallback::WindowDidChangeBackingScale(0.0),
            ),
            Err(UiAdapterError::InvalidScaleFactor(_))
        ));
        assert_eq!(state.last_snapshot(), Some(first));
    }

    #[test]
    fn appkit_event_loop_step_feeds_snapshot_callbacks_and_redraw() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let driver = AppKitWindowEventLoopDriver::new();
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit event-loop step",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        WindowAdapter::drain_events(&adapter).expect("drain creation");
        let mut state = AppKitWindowEventState::new(id);
        let first = AppKitWindowSnapshot {
            visible: true,
            focused: false,
            size: WindowSize::new(640, 480).unwrap(),
            scale: 1.0,
        };
        let resized = WindowSize::new(900, 700).unwrap();
        let step = AppKitWindowEventLoopStep::new()
            .with_snapshot(first)
            .with_callbacks([
                AppKitWindowDelegateCallback::WindowDidBecomeKey,
                AppKitWindowDelegateCallback::WindowDidResize(resized),
                AppKitWindowDelegateCallback::WindowDidChangeBackingScale(2.0),
            ])
            .with_redraw_request();

        let report = driver
            .run_step_for_state(&backend, &adapter, &mut state, &step)
            .expect("event-loop step");

        assert_eq!(
            report,
            AppKitWindowEventLoopStepReport {
                callbacks_handled: 3,
                snapshot: Some(AppKitWindowSnapshot {
                    visible: true,
                    focused: true,
                    size: resized,
                    scale: 2.0,
                }),
                redraw_requested: true,
            }
        );
        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![
                UiEvent::Resized {
                    id,
                    size: first.size
                },
                UiEvent::WindowFocused { id, focused: false },
                UiEvent::ScaleChanged {
                    id,
                    scale: first.scale
                },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::Resized { id, size: resized },
                UiEvent::ScaleChanged { id, scale: 2.0 },
                UiEvent::RedrawRequested(id),
            ]
        );
    }

    #[test]
    fn appkit_event_loop_empty_step_is_noop() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let driver = AppKitWindowEventLoopDriver::new();
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit empty event-loop step",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        WindowAdapter::drain_events(&adapter).expect("drain creation");
        let mut state = AppKitWindowEventState::new(id);
        let step = AppKitWindowEventLoopStep::new();

        let report = driver
            .run_step_for_state(&backend, &adapter, &mut state, &step)
            .expect("event-loop step");

        assert_eq!(
            report,
            AppKitWindowEventLoopStepReport {
                callbacks_handled: 0,
                snapshot: None,
                redraw_requested: false,
            }
        );
        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![]
        );
    }

    #[test]
    fn appkit_delegate_queue_drains_callbacks_in_order() {
        let mut queue = AppKitWindowDelegateQueue::new();
        let size = WindowSize::new(900, 700).unwrap();

        queue.push(AppKitWindowDelegateCallback::WindowDidBecomeKey);
        queue.push(AppKitWindowDelegateCallback::WindowDidResize(size));
        queue.push(AppKitWindowDelegateCallback::WindowShouldClose);

        assert_eq!(queue.len(), 3);
        assert!(!queue.is_empty());
        assert_eq!(
            queue.drain(),
            vec![
                AppKitWindowDelegateCallback::WindowDidBecomeKey,
                AppKitWindowDelegateCallback::WindowDidResize(size),
                AppKitWindowDelegateCallback::WindowShouldClose,
            ]
        );
        assert!(queue.is_empty());
    }

    #[test]
    fn appkit_redraw_bridge_queues_shared_redraw_event() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new("Krate AppKit redraw", WindowSize::new(640, 480).unwrap()).unwrap(),
        )
        .expect("create window");

        backend
            .report_redraw_requested_for_id(&adapter, id)
            .expect("redraw by id");

        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![UiEvent::WindowCreated(id), UiEvent::RedrawRequested(id)]
        );
    }

    #[test]
    fn appkit_draw_surface_records_frames() {
        let adapter = MacosUiAdapter::new();
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit draw surface",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        let mut surface = AppKitDrawSurfaceState::new(
            id,
            WindowSize::new(640, 480).unwrap(),
            2.0,
            AppKitColor::KRATE_BLUE,
        )
        .expect("surface state");

        let first = surface.record_frame();
        let resized = WindowSize::new(800, 600).unwrap();
        surface.resize(resized);
        surface.scale_changed(1.5).expect("scale changed");
        let second = surface.record_frame();

        assert_eq!(
            first,
            AppKitDrawFrame {
                window: id,
                size: WindowSize::new(640, 480).unwrap(),
                scale: 2.0,
                clear_color: AppKitColor::KRATE_BLUE,
                frame_index: 1,
            }
        );
        assert_eq!(
            second,
            AppKitDrawFrame {
                window: id,
                size: resized,
                scale: 1.5,
                clear_color: AppKitColor::KRATE_BLUE,
                frame_index: 2,
            }
        );
        assert_eq!(surface.frame_index(), 2);
        assert_eq!(surface.size(), resized);
        assert_eq!(surface.scale(), 1.5);
    }

    #[test]
    fn appkit_draw_surface_requests_redraw_through_delegate_bridge() {
        let adapter = MacosUiAdapter::new();
        let backend = AppKitWindowBackend;
        let bridge = AppKitWindowDelegateBridge;
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit draw redraw",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        let mut event_state = AppKitWindowEventState::new(id);
        let mut surface = AppKitDrawSurfaceState::new(
            id,
            WindowSize::new(640, 480).unwrap(),
            1.0,
            AppKitColor::KRATE_BLUE,
        )
        .expect("surface state");

        surface
            .request_redraw(&bridge, &backend, &adapter, &mut event_state)
            .expect("request redraw");

        assert_eq!(surface.redraws_requested(), 1);
        assert_eq!(
            WindowAdapter::drain_events(&adapter).expect("events"),
            vec![UiEvent::WindowCreated(id), UiEvent::RedrawRequested(id)]
        );
    }

    #[test]
    fn appkit_draw_surface_validates_color_and_scale() {
        assert!(AppKitColor::new(0.0, 0.5, 1.0, 1.0).is_ok());
        assert!(matches!(
            AppKitColor::new(0.0, f32::NAN, 1.0, 1.0),
            Err(UiAdapterError::InvalidWidgetStyle(_))
        ));

        let adapter = MacosUiAdapter::new();
        let id = WindowAdapter::create_window(
            &adapter,
            WindowOptions::new(
                "Krate AppKit draw validation",
                WindowSize::new(640, 480).unwrap(),
            )
            .unwrap(),
        )
        .expect("create window");
        assert!(matches!(
            AppKitDrawSurfaceState::new(
                id,
                WindowSize::new(640, 480).unwrap(),
                0.0,
                AppKitColor::KRATE_BLUE,
            ),
            Err(UiAdapterError::InvalidScaleFactor(_))
        ));
    }
}
