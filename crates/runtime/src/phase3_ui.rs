//! Phase 3 UI dispatcher scaffold.
//!
//! This module is the first runtime-facing Phase 3 UI boundary. It still uses
//! the shared UI adapter trait from `adapter-common`; native AppKit, Win32, and
//! GTK windows come later.

use krate_adapter_common::ui::{
    KeyEvent, Modifiers, PointerButton, PointerEvent, TextInputEvent, Theme, UiAdapter,
    UiAdapterError, UiAdapterInfo, UiEvent, UiEventLoopTick, WheelEvent, WidgetId, WidgetNode,
    WidgetTree, WindowId, WindowOptions, WindowRecord, WindowSize,
};
use krate_layout::{hit_test, LayoutPoint, LayoutSnapshot, LayoutViewport, PreparedLayoutTree};
use thiserror::Error;

use crate::uapi::{UapiCall, UapiError, UapiGuard, UiCall};

pub type UiDispatchResult<T> = std::result::Result<T, UiDispatchError>;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum UiDispatchError {
    #[error("permission denied")]
    PermissionDenied,
    #[error("UI adapter error: {0}")]
    Adapter(#[from] UiAdapterError),
    #[error("layout error: {0}")]
    Layout(String),
    #[error("policy error: {0}")]
    Policy(String),
    #[error("operation is not implemented in the Phase 3 draft UI dispatcher yet")]
    Unsupported,
}

pub struct Phase3UiDispatcher<'a> {
    guard: &'a UapiGuard,
    adapter: &'a dyn UiAdapter,
    /// A run with no window keeps its clipboard here, never the system's
    /// ([`Phase3UiRuntime`]); `None` reaches the adapter's.
    run_clipboard: Option<&'a std::sync::Mutex<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerRouteRequest {
    pub window: WindowId,
    pub viewport: LayoutViewport,
    pub x: f32,
    pub y: f32,
    pub button: Option<PointerButton>,
    pub pressed: bool,
    pub modifiers: Modifiers,
}

/// A wheel or trackpad scroll to hit-test and deliver to the app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelRouteRequest {
    pub window: WindowId,
    pub viewport: LayoutViewport,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub modifiers: Modifiers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRouteRequest {
    pub window: WindowId,
    pub key: String,
    pub pressed: bool,
    pub modifiers: Modifiers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextInputRouteRequest {
    pub window: WindowId,
    pub text: String,
}

/// Host UI backend mode requested by the Phase 3 runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase3HostUiMode {
    /// Use the current safe host adapter. Today this is the headless draft path.
    HeadlessDraft,
    /// Use the first opt-in native prototype path when the host supports it.
    NativePrototype,
    /// Open a real window when this machine can, and fall back to headless
    /// when it cannot.
    ///
    /// The default for GUI apps, because "run this app" should show the app.
    /// It was opt-in while native windows were unproven, which meant somebody
    /// running a 3D game saw a frame count print in their terminal and
    /// reasonably concluded Krate does not draw anything -- that happened on a
    /// first install. Windows are now covered by CI on Linux and Windows and
    /// used daily on macOS.
    ///
    /// The fallback is what makes this safe to default: a server, an SSH
    /// session or a CI runner has no display, and an app that refused to start
    /// there would be worse than one that runs quietly.
    NativeWithHeadlessFallback,
}

impl Phase3HostUiMode {
    /// Whether this run could put a real window on screen.
    ///
    /// Gates epoch interruption (K-032). A headless run has no close button,
    /// so keeping the native event loop alive during guest computation buys
    /// nothing there and the epoch check is pure cost.
    pub fn can_open_a_window(self) -> bool {
        match self {
            Phase3HostUiMode::HeadlessDraft => false,
            Phase3HostUiMode::NativePrototype | Phase3HostUiMode::NativeWithHeadlessFallback => {
                true
            }
        }
    }
}

/// Owns the Phase 3 UI guard and host adapter for one runtime session.
pub struct Phase3UiRuntime {
    guard: UapiGuard,
    adapter: Box<dyn UiAdapter>,
    host_mode: Phase3HostUiMode,
    /// The clipboard of a run with no window: a check run, `--headless`,
    /// a machine with no display. Kept here, whatever the adapter does,
    /// because macOS's headless adapter is the drawn host's and reaches the
    /// real pasteboard -- a check task's paste and an app's copy wrote the
    /// person's own clipboard (K-1193).
    run_clipboard: Option<std::sync::Mutex<String>>,
}

impl Phase3UiRuntime {
    /// Build a UI runtime with an explicit adapter, mainly for tests.
    pub fn new(guard: UapiGuard, adapter: Box<dyn UiAdapter>) -> Self {
        Self::with_adapter_mode(guard, adapter, Phase3HostUiMode::HeadlessDraft)
    }

    /// Build a UI runtime with an explicit adapter and recorded host mode.
    pub fn with_adapter_mode(
        guard: UapiGuard,
        adapter: Box<dyn UiAdapter>,
        host_mode: Phase3HostUiMode,
    ) -> Self {
        // No window, no person at this clipboard: judged by the adapter
        // serving the run, as the GUI host judges `headless`.
        let windowless = adapter.info().window_backend
            == krate_adapter_common::ui::WindowBackendKind::HeadlessDraft;
        Self {
            guard,
            adapter,
            host_mode,
            run_clipboard: windowless.then(|| std::sync::Mutex::new(String::new())),
        }
    }

    /// Build a UI runtime using the current host adapter entry point.
    pub fn with_host_adapter(guard: UapiGuard) -> Self {
        Self::with_adapter_mode(
            guard,
            discover_host_ui_adapter(),
            Phase3HostUiMode::HeadlessDraft,
        )
    }

    /// Build a UI runtime using an explicitly requested host adapter mode.
    pub fn try_with_host_adapter_mode(
        guard: UapiGuard,
        host_mode: Phase3HostUiMode,
    ) -> UiDispatchResult<Self> {
        Ok(Self::with_adapter_mode(
            guard,
            discover_host_ui_adapter_for_mode(host_mode)?,
            host_mode,
        ))
    }

    /// Return a dispatcher that checks policy before each adapter call.
    pub fn dispatcher(&self) -> Phase3UiDispatcher<'_> {
        Phase3UiDispatcher {
            run_clipboard: self.run_clipboard.as_ref(),
            ..Phase3UiDispatcher::new(&self.guard, self.adapter.as_ref())
        }
    }

    /// Return the selected adapter information.
    pub fn adapter_info(&self) -> UiAdapterInfo {
        self.adapter.info()
    }

    /// Return the host UI mode requested for this runtime.
    pub fn host_mode(&self) -> Phase3HostUiMode {
        self.host_mode
    }

    /// Return the capability guard shared by every Phase 3 host interface.
    pub fn guard(&self) -> &UapiGuard {
        &self.guard
    }
}

impl<'a> Phase3UiDispatcher<'a> {
    pub fn new(guard: &'a UapiGuard, adapter: &'a dyn UiAdapter) -> Self {
        Self {
            guard,
            adapter,
            run_clipboard: None,
        }
    }

    /// Text on the clipboard this run uses: its own when it has no window,
    /// otherwise the adapter's.
    fn clip_read(&self) -> Result<String, UiAdapterError> {
        match self.run_clipboard {
            Some(clip) => Ok(clip.lock().map(|c| c.clone()).unwrap_or_default()),
            None => self.adapter.read_clipboard_text(),
        }
    }

    fn clip_write(&self, text: &str) -> Result<(), UiAdapterError> {
        match self.run_clipboard {
            Some(clip) => {
                if let Ok(mut c) = clip.lock() {
                    *c = String::from(text);
                }
                Ok(())
            }
            None => self.adapter.write_clipboard_text(text),
        }
    }

    pub fn adapter_info(&self) -> UiAdapterInfo {
        self.adapter.info()
    }

    /// Park until the display's next frame is due; false means the caller
    /// should pace itself.
    pub fn park_for_frame(&self, max: std::time::Duration) -> bool {
        self.adapter.park_for_frame(max)
    }

    /// Whether the adapter renders canvas display lists (a GPU backend).
    pub fn supports_canvas_lists(&self) -> bool {
        self.adapter.supports_canvas_lists()
    }

    /// Hand one canvas frame to the adapter as a display list.
    pub fn present_canvas_list(
        &self,
        window: WindowId,
        widget: krate_adapter_common::ui::WidgetId,
        list: krate_adapter_common::ui::CanvasListHandle,
    ) -> UiDispatchResult<bool> {
        Ok(self.adapter.present_canvas_list(window, widget, list)?)
    }

    /// Park until a native event or the deadline; false means the adapter
    /// cannot wait natively and the caller should sleep itself.
    pub fn park_for_events(&self, max: std::time::Duration) -> bool {
        self.adapter.park_for_events(max)
    }

    /// Display scale for a window; 1.0 wherever the adapter has no answer.
    pub fn window_scale(&self, id: WindowId) -> f32 {
        self.adapter.window_scale(id)
    }

    pub fn create_window(&self, options: WindowOptions) -> UiDispatchResult<WindowId> {
        // Kept out of screenshots, recordings and screen sharing where the
        // system allows it, when the organisation says so for this app (G17).
        krate_adapter_common::ui::keep_windows_from_capture(
            self.organisation_blocks_call(krate_policy::SCREEN_CAPTURE_CALL),
        );
        krate_adapter_common::ui::keep_clipboard(
            self.organisation_blocks_cap("ui.clipboard:read"),
            self.organisation_blocks_cap("ui.clipboard:write"),
        );
        self.check_window_access()?;
        let id = self.adapter.create_window(options)?;
        // A created window is a window somebody can see. Every adapter kept
        // create and show as separate steps, and no app ever called show --
        // they create a window and start drawing. macOS additionally needs the
        // process promoted out of its background activation policy, which its
        // show path does and its create path does not. The result shipped: on
        // every platform, `krate run` on a GUI app ran forever with a window
        // that existed and was never on screen.
        //
        // Shown here, at the one point every adapter sits behind, rather than
        // patched into each adapter. `show` stays available as the way to
        // re-front a window; it is no longer the price of being visible.
        if let Err(error) = self.adapter.show_window(id) {
            // A window that cannot be shown is a window that failed to open.
            // Failing loudly here is the point -- silence was the bug.
            let _ = self.adapter.close_window(id);
            return Err(error.into());
        }
        Ok(id)
    }

    pub fn show_window(&self, id: WindowId) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.show_window(id)?;
        Ok(())
    }

    pub fn close_window(&self, id: WindowId) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.close_window(id)?;
        Ok(())
    }

    pub fn set_title(&self, id: WindowId, title: impl Into<String>) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.set_title(id, title.into())?;
        Ok(())
    }

    pub fn set_full_bleed(&self, id: WindowId, enabled: bool) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.set_full_bleed(id, enabled)?;
        Ok(())
    }

    pub fn set_size(&self, id: WindowId, size: WindowSize) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.set_size(id, size)?;
        Ok(())
    }

    pub fn request_redraw(&self, id: WindowId) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.request_redraw(id)?;
        Ok(())
    }

    pub fn set_root(&self, window: WindowId, root: WidgetNode) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.set_root(window, root)?;
        Ok(())
    }

    /// Lower widget placements to native host controls after the UI check.
    ///
    /// Returns how many widgets the host lowered natively; headless and
    /// drawn-only adapters return zero, which is a valid state.
    pub fn lower_widget_placements(
        &self,
        window: WindowId,
        placements: &[krate_adapter_common::ui::WidgetPlacement],
    ) -> UiDispatchResult<usize> {
        self.check_window_access()?;
        Ok(self.adapter.lower_widget_placements(window, placements)?)
    }

    pub fn upsert_node(&self, window: WindowId, node: WidgetNode) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.upsert_node(window, node)?;
        Ok(())
    }

    pub fn remove_node(&self, window: WindowId, widget: WidgetId) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.remove_node(window, widget)?;
        Ok(())
    }

    pub fn focus_node(&self, window: WindowId, widget: WidgetId) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.focus_node(window, widget)?;
        Ok(())
    }

    pub fn read_clipboard_text(&self) -> UiDispatchResult<String> {
        self.check(&UapiCall::Ui(UiCall::ClipboardRead))?;
        self.clip_read().map_err(Into::into)
    }

    /// Whether the machine policy's ceiling stops this host call for this
    /// app ([`krate_policy::PRINT_CALL`], [`krate_policy::SCREEN_CAPTURE_CALL`],
    /// G17).
    pub fn organisation_blocks_call(&self, call: &str) -> bool {
        self.guard.policy().organisation_blocks_call(call)
    }

    /// Whether the machine policy blocks this capability for this app.
    fn organisation_blocks_cap(&self, cap: &str) -> bool {
        cap.parse::<krate_manifest::Capability>()
            .is_ok_and(|cap| self.guard.policy().organisation_blocks(&cap).is_some())
    }

    /// What the person pasted with their own keystroke (Cmd+V on a Mac,
    /// Ctrl+V elsewhere) into the app's window, as text input (K-1109).
    ///
    /// The keystroke is the person's, as a paste into a system text field
    /// is, so it needs no `ui.clipboard:read`: the app is handed exactly
    /// what was pasted, when it was pasted, and cannot read the clipboard
    /// at any other time. An app that holds `ui.clipboard:read` reads the
    /// clipboard itself on that keystroke, so it gets nothing here and a
    /// paste is never typed twice. The organisation's ceiling still
    /// applies: where the machine policy blocks clipboard reads for this
    /// app, nothing is pasted.
    pub fn person_paste_text(&self) -> Option<String> {
        let read = krate_manifest::Capability::new("ui", "clipboard", Some("read")).ok()?;
        let policy = self.guard.policy();
        if policy.organisation_blocks(&read).is_some() || policy.allows(&read) {
            return None;
        }
        self.clip_read().ok().filter(|text| !text.is_empty())
    }

    /// A key the person pressed: when it is their paste keystroke, queue
    /// what they pasted as text input for the focused field. True when
    /// something was pasted.
    pub fn paste_for_person(
        &self,
        window: WindowId,
        widget: Option<WidgetId>,
        key: &str,
        modifiers: Modifiers,
    ) -> bool {
        if !is_paste_chord(key, modifiers) {
            return false;
        }
        let Some(text) = self.person_paste_text() else {
            return false;
        };
        let mut pasted = false;
        for piece in paste_pieces(&text) {
            if let Ok(event) = TextInputEvent::new(window, widget, piece) {
                pasted |= self.queue_text_input(event).is_ok();
            }
        }
        pasted
    }

    /// Put text on the run's clipboard for a check task's `paste` step. A
    /// check run is headless, so this is Krate's in-process clipboard.
    /// Never the system clipboard: a run with native windows puts nothing.
    pub(crate) fn put_on_run_clipboard(&self, text: &str) {
        if self.run_clipboard.is_some() || !self.adapter.info().native_windows {
            let _ = self.clip_write(text);
        }
    }

    pub fn write_clipboard_text(&self, text: &str) -> UiDispatchResult<()> {
        self.check(&UapiCall::Ui(UiCall::ClipboardWrite))?;
        self.clip_write(text).map_err(Into::into)
    }

    /// Write what the person copied or cut with their own keystroke (Cmd+C
    /// or Cmd+X on a Mac, Ctrl elsewhere) from a field the app draws, with no
    /// `ui.clipboard:write` grant (K-1190). The caller holds the keystroke:
    /// this is only reached just after one, once. It is a write, so the app
    /// learns nothing; the organisation's ceiling still applies.
    pub fn write_clipboard_for_person(&self, text: &str) -> UiDispatchResult<()> {
        if self.organisation_blocks_cap("ui.clipboard:write") {
            return Err(UiDispatchError::PermissionDenied);
        }
        self.clip_write(text).map_err(Into::into)
    }

    pub fn window(&self, id: WindowId) -> UiDispatchResult<Option<WindowRecord>> {
        Ok(self.adapter.window(id)?)
    }

    pub fn widget_tree(&self, window: WindowId) -> UiDispatchResult<Option<WidgetTree>> {
        Ok(self.adapter.widget_tree(window)?)
    }

    pub fn focused_widget(&self, window: WindowId) -> UiDispatchResult<Option<WidgetId>> {
        Ok(self.adapter.focused_widget(window)?)
    }

    pub fn compute_layout(
        &self,
        window: WindowId,
        viewport: LayoutViewport,
    ) -> UiDispatchResult<LayoutSnapshot> {
        self.check_window_access()?;
        let tree = self
            .adapter
            .widget_tree(window)?
            .ok_or(UiAdapterError::MissingWidgetTree {
                window: window.get(),
            })?;

        self.layout_inside(window, &tree, viewport)
    }

    /// Lay a window's tree out inside the edges its host keeps clear (a
    /// phone's status bar and gesture bar), offset past them (K-1060). A
    /// tree with a canvas is left full-bleed: such an app reads the covered
    /// edges from krate:ui/screen and lays itself out.
    fn layout_inside(
        &self,
        window: WindowId,
        tree: &WidgetTree,
        viewport: LayoutViewport,
    ) -> UiDispatchResult<LayoutSnapshot> {
        krate_lowering::layout_inside(tree, viewport, self.adapter.widget_insets(window))
            .map_err(|err| UiDispatchError::Layout(err.to_string()))
    }

    pub fn prepare_layout(&self, window: WindowId) -> UiDispatchResult<PreparedLayoutTree> {
        self.check_window_access()?;
        let tree = self
            .adapter
            .widget_tree(window)?
            .ok_or(UiAdapterError::MissingWidgetTree {
                window: window.get(),
            })?;

        PreparedLayoutTree::new(&tree).map_err(|err| UiDispatchError::Layout(err.to_string()))
    }

    pub fn route_pointer_event(
        &self,
        request: PointerRouteRequest,
    ) -> UiDispatchResult<Option<WidgetId>> {
        self.check_window_access()?;
        let point = LayoutPoint::new(request.x, request.y)
            .map_err(|err| UiDispatchError::Layout(err.to_string()))?;
        let tree =
            self.adapter
                .widget_tree(request.window)?
                .ok_or(UiAdapterError::MissingWidgetTree {
                    window: request.window.get(),
                })?;
        let layout = self.layout_inside(request.window, &tree, request.viewport)?;
        let widget = hit_test(&tree, &layout, point).map(|hit| hit.widget);
        if std::env::var_os("KRATE_EVENT_TRACE").is_some() {
            eprintln!(
                "krate-route: press at ({:.1},{:.1}) -> widget={:?}",
                request.x,
                request.y,
                widget.map(|w| w.get()),
            );
        }

        self.adapter.queue_pointer_event(PointerEvent {
            window: request.window,
            widget,
            x: request.x,
            y: request.y,
            button: request.button,
            pressed: request.pressed,
            modifiers: request.modifiers,
        })?;

        Ok(widget)
    }

    /// Hit-test a scroll gesture and queue the portable wheel event.
    ///
    /// Same routing as a pointer press, because a scroll targets whatever is
    /// under the cursor. The widget id is a hint for widget-tree apps; a canvas
    /// app ignores it and uses the coordinates it drew against.
    pub fn route_wheel_event(
        &self,
        request: WheelRouteRequest,
    ) -> UiDispatchResult<Option<WidgetId>> {
        self.check_window_access()?;
        let point = LayoutPoint::new(request.x, request.y)
            .map_err(|err| UiDispatchError::Layout(err.to_string()))?;
        let tree =
            self.adapter
                .widget_tree(request.window)?
                .ok_or(UiAdapterError::MissingWidgetTree {
                    window: request.window.get(),
                })?;
        let layout = self.layout_inside(request.window, &tree, request.viewport)?;
        let widget = hit_test(&tree, &layout, point).map(|hit| hit.widget);

        self.adapter.queue_wheel_event(WheelEvent {
            window: request.window,
            widget,
            x: request.x,
            y: request.y,
            dx: request.dx,
            dy: request.dy,
            modifiers: request.modifiers,
        })?;

        Ok(widget)
    }

    pub fn route_key_event(&self, request: KeyRouteRequest) -> UiDispatchResult<Option<WidgetId>> {
        self.check_window_access()?;
        let widget = self.adapter.focused_widget(request.window)?;
        let event = KeyEvent::new(
            request.window,
            widget,
            request.key,
            request.pressed,
            request.modifiers,
        )?;
        self.adapter.queue_key_event(event)?;
        Ok(widget)
    }

    pub fn route_text_input(
        &self,
        request: TextInputRouteRequest,
    ) -> UiDispatchResult<Option<WidgetId>> {
        self.check_window_access()?;
        let widget = self.adapter.focused_widget(request.window)?;
        let event = TextInputEvent::new(request.window, widget, request.text)?;
        self.adapter.queue_text_input(event)?;
        Ok(widget)
    }

    pub fn route_close_requested(&self, window: WindowId) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_close_requested(window)?;
        Ok(())
    }

    pub fn route_host_resize(&self, window: WindowId, size: WindowSize) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_host_resize(window, size)?;
        Ok(())
    }

    pub fn route_window_focused(&self, window: WindowId, focused: bool) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_window_focused(window, focused)?;
        Ok(())
    }

    pub fn route_theme_changed(&self, theme: Theme) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_theme_changed(theme)?;
        Ok(())
    }

    pub fn route_scale_changed(&self, window: WindowId, scale: f32) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_scale_changed(window, scale)?;
        Ok(())
    }

    /// Drain raw native pointer input for runtime-side hit-test routing.
    /// Drain raw keyboard samples from the native backend.
    pub fn drain_raw_key_input(&self) -> Vec<krate_adapter_common::ui::RawKeySample> {
        if self.check_window_access().is_err() {
            return Vec::new();
        }
        self.adapter.drain_raw_key_input()
    }

    /// Queue a focus-routed key event for the app.
    pub fn queue_key_event(
        &self,
        event: krate_adapter_common::ui::KeyEvent,
    ) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_key_event(event).map_err(Into::into)
    }

    /// Queue a focus-routed text input event for the app.
    pub fn queue_text_input(
        &self,
        event: krate_adapter_common::ui::TextInputEvent,
    ) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.queue_text_input(event).map_err(Into::into)
    }

    /// Queue a native control's complete text after a person edited it.
    pub fn queue_text_changed(
        &self,
        window: WindowId,
        widget: WidgetId,
        text: String,
    ) -> UiDispatchResult<()> {
        self.check_window_access()?;
        let event = krate_adapter_common::ui::TextChangedEvent::new(window, widget, text)?;
        self.adapter.queue_text_changed(event).map_err(Into::into)
    }

    /// Drain raw mouse-wheel samples from the native backend.
    pub fn drain_raw_wheel_input(&self) -> Vec<krate_adapter_common::ui::RawWheelSample> {
        if self.check_window_access().is_err() {
            return Vec::new();
        }
        self.adapter.drain_raw_wheel_input()
    }

    pub fn drain_raw_pointer_input(&self) -> Vec<krate_adapter_common::ui::RawPointerSample> {
        self.adapter.drain_raw_pointer_input()
    }

    /// A window's pointer as its tracker stands (IC-909).
    pub fn pointer(&self, id: WindowId) -> krate_adapter_common::ui::PointerTracker {
        self.adapter.pointer(id)
    }

    /// Every finger on a window now.
    pub fn touches(&self, id: WindowId) -> Vec<(u64, f32, f32)> {
        self.adapter.touches(id)
    }

    /// Whether the app about to run adapts to any screen (IC-912).
    pub fn set_adapts(&self, adapts: bool) {
        self.adapter.set_adapts(adapts)
    }

    /// Whether a finger on a canvas presses it rather than scrolling it.
    pub fn set_canvas_presses(&self, window: WindowId, widget: WidgetId, presses: bool) {
        self.adapter.set_canvas_presses(window, widget, presses)
    }

    /// The platform's own file or folder picker (phones); None when cancelled.
    pub fn choose_path(
        &self,
        id: WindowId,
        folder: bool,
        filter: &str,
    ) -> Option<std::path::PathBuf> {
        self.adapter.choose_path(id, folder, filter)
    }

    /// The platform's own message or yes-or-no dialog (phones); None where
    /// the host has none.
    pub fn ask(&self, id: WindowId, title: &str, body: &str, question: bool) -> Option<bool> {
        self.adapter.ask(id, title, body, question)
    }

    /// Whether the device can tap back (IC-917).
    pub fn haptics_available(&self) -> bool {
        self.adapter.haptics_available()
    }

    /// Tap back: a feel, or an impact at a strength when `feel` is None.
    pub fn haptic(
        &self,
        feel: Option<krate_adapter_common::ui::HapticFeel>,
        strength: f32,
    ) -> bool {
        self.adapter.haptic(feel, strength)
    }

    /// The adapter, for reminders (IC-921), which pass through as they are.
    pub fn reminders(&self) -> &dyn krate_adapter_common::ui::UiAdapter {
        self.adapter
    }

    /// The photo picker (IC-920).
    pub fn pick_photos(
        &self,
        id: WindowId,
        limit: u32,
    ) -> Option<Result<Vec<std::path::PathBuf>, String>> {
        self.adapter.pick_photos(id, limit)
    }

    /// Add a picture to the photo library (IC-920).
    pub fn save_photo(&self, data: &[u8]) -> Result<(), Option<String>> {
        self.adapter.save_photo(data)
    }

    /// Open the share sheet (IC-919).
    pub fn share(
        &self,
        id: WindowId,
        text: Option<&str>,
        url: Option<&str>,
        files: &[(String, Vec<u8>)],
    ) -> Result<bool, String> {
        self.adapter.share(id, text, url, files)
    }

    /// Tell the screen reader what a window shows (IC-926).
    pub fn describe_accessibility(
        &self,
        id: WindowId,
        elements: &[krate_adapter_common::ui::AccessElement],
    ) -> Result<(), krate_adapter_common::ui::UiAdapterError> {
        self.adapter.describe_accessibility(id, elements)
    }

    /// Whether a screen reader is on (IC-926).
    pub fn screen_reader_on(&self) -> bool {
        self.adapter.screen_reader_on()
    }

    /// How the person asked things to look (IC-925).
    pub fn appearance(&self) -> krate_adapter_common::ui::Appearance {
        self.adapter.appearance()
    }

    /// Open the sign-in sheet (IC-923).
    pub fn sign_in(
        &self,
        id: WindowId,
        authorize_url: &str,
        scheme: &str,
    ) -> Result<Option<String>, String> {
        self.adapter.sign_in(id, authorize_url, scheme)
    }

    /// The adapter, for the Bluetooth calls (IC-917), which pass through
    /// as they are.
    pub fn bluetooth(&self) -> &dyn krate_adapter_common::ui::UiAdapter {
        self.adapter
    }

    /// Whether the device can tell where it is (IC-917).
    pub fn location_available(&self) -> bool {
        self.adapter.location_available()
    }

    /// Where the device is (IC-917).
    pub fn location(&self) -> krate_adapter_common::ui::LocationAnswer {
        self.adapter.location()
    }

    /// Whether the device can tell how it is held (IC-917).
    pub fn motion_available(&self) -> bool {
        self.adapter.motion_available()
    }

    /// The latest motion reading (IC-917).
    pub fn motion(&self) -> Option<krate_adapter_common::ui::MotionReading> {
        self.adapter.motion()
    }

    /// Hand a written file to the platform's save sheet (phones).
    pub fn export_file(&self, id: WindowId, path: &std::path::Path) -> bool {
        self.adapter.export_file(id, path)
    }

    /// Touch or pointer, and the covered edges, of a window's screen.
    pub fn screen_kind(&self, id: WindowId) -> krate_adapter_common::ui::ScreenKind {
        self.adapter.screen_kind(id)
    }

    /// Show or put away the on-screen keyboard; true when one is showing.
    pub fn set_text_entry(&self, id: WindowId, on: bool) -> bool {
        self.adapter.set_text_entry(id, on)
    }

    /// Tell the host what a window types into, or that it types into nothing
    /// (IC-1020). A host that cannot compose says so once in the log.
    pub fn set_typing(
        &self,
        id: WindowId,
        spot: Option<krate_adapter_common::composition::TypingSpot>,
    ) {
        if let Err(error) = self.adapter.set_typing(id, spot) {
            tracing::warn!(?error, window = id.get(), "words cannot be composed here");
        }
    }

    /// The word an input method is composing in a window.
    pub fn composing(&self, id: WindowId) -> Option<krate_adapter_common::composition::Composing> {
        self.adapter.composing(id)
    }

    /// Make the input method forget the word it is composing.
    pub fn end_composing(&self, id: WindowId) {
        self.adapter.end_composing(id)
    }

    /// Whether text fields here are system controls that compose themselves.
    pub fn native_text_fields(&self) -> bool {
        self.adapter.native_text_fields()
    }

    /// Whether the host shows a composing word the app does not draw.
    pub fn shows_composing(&self) -> bool {
        self.adapter.shows_composing()
    }

    /// A window's pointer motion since the last call.
    pub fn take_pointer_motion(&self, id: WindowId) -> (f32, f32) {
        self.adapter.take_pointer_motion(id)
    }

    /// Hold or let go of the pointer in a window.
    pub fn set_pointer_capture(&self, id: WindowId, capture: bool) -> UiDispatchResult<()> {
        self.check_window_access()?;
        self.adapter.set_pointer_capture(id, capture)?;
        Ok(())
    }

    pub fn drain_events(&self) -> UiDispatchResult<Vec<UiEvent>> {
        Ok(self.adapter.drain_events()?)
    }

    pub fn poll_event(&self) -> UiDispatchResult<Option<UiEvent>> {
        Ok(self.adapter.poll_event()?)
    }

    pub fn pump_event_loop_once(
        &self,
        window: WindowId,
    ) -> UiDispatchResult<Option<UiEventLoopTick>> {
        self.check_window_access()?;
        Ok(self.adapter.pump_event_loop_once(window)?)
    }

    /// Widgets the host lowered to native controls a person can type into.
    pub fn native_editable_widgets(&self, window: WindowId) -> Vec<WidgetId> {
        self.adapter.native_editable_widgets(window)
    }

    /// Current text of a natively lowered editable control.
    pub fn native_widget_text(&self, window: WindowId, widget: WidgetId) -> Option<String> {
        self.adapter.native_widget_text(window, widget)
    }

    fn check_window_access(&self) -> UiDispatchResult<()> {
        self.check(&UapiCall::Ui(UiCall::WindowCreate))
    }

    fn check(&self, call: &UapiCall) -> UiDispatchResult<()> {
        self.guard.check(call).map(|_| ()).map_err(map_ui_policy)
    }
}

/// The keystrokes a person copies or cuts with: Cmd+C or Cmd+X on a Mac,
/// Ctrl elsewhere, with no other modifier but Shift.
pub(crate) fn is_copy_chord(key: &str, m: Modifiers) -> bool {
    let primary = if cfg!(target_os = "macos") {
        m.meta && !m.control
    } else {
        m.control && !m.meta
    };
    primary && !m.alt && (key.eq_ignore_ascii_case("c") || key.eq_ignore_ascii_case("x"))
}

/// The keystroke a person pastes with: Cmd+V on a Mac, Ctrl+V elsewhere,
/// with no other modifier but Shift.
pub(crate) fn is_paste_chord(key: &str, m: Modifiers) -> bool {
    let primary = if cfg!(target_os = "macos") {
        m.meta && !m.control
    } else {
        m.control && !m.meta
    };
    primary && !m.alt && key.eq_ignore_ascii_case("v")
}

/// A paste as text-input events: each at most as long as one may be, cut
/// on character boundaries.
pub(crate) fn paste_pieces(text: &str) -> Vec<&str> {
    const MOST: usize = 4_096;
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut count = 0;
    for (at, _) in text.char_indices() {
        if count == MOST {
            pieces.push(&text[start..at]);
            start = at;
            count = 0;
        }
        count += 1;
    }
    if start < text.len() {
        pieces.push(&text[start..]);
    }
    pieces
}

fn discover_host_ui_adapter() -> Box<dyn UiAdapter> {
    #[cfg(target_os = "linux")]
    {
        Box::new(krate_adapter_linux::discover_ui_adapter())
    }

    #[cfg(target_os = "macos")]
    {
        Box::new(krate_adapter_macos::discover_ui_adapter())
    }

    #[cfg(target_os = "windows")]
    {
        Box::new(krate_adapter_windows::discover_ui_adapter())
    }

    #[cfg(target_os = "android")]
    {
        Box::new(krate_adapter_android::discover_ui_adapter())
    }

    #[cfg(target_os = "ios")]
    {
        Box::new(krate_adapter_ios::discover_ui_adapter())
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        Box::new(krate_adapter_common::ui::DraftUiAdapter::new())
    }
}

/// The sentence inside a dispatch error, without the layers of type names
/// wrapped around it.
///
/// An adapter's `Unsupported` already reads as a whole sentence written for a
/// person. Printing the error itself would put "UI adapter error: unsupported
/// UI feature:" in front of it, which is the stack talking about itself.
pub fn plain_reason(error: &UiDispatchError) -> String {
    match error {
        UiDispatchError::Adapter(UiAdapterError::Unsupported(message)) => message.clone(),
        other => other.to_string(),
    }
}

fn discover_host_ui_adapter_for_mode(
    host_mode: Phase3HostUiMode,
) -> UiDispatchResult<Box<dyn UiAdapter>> {
    match host_mode {
        Phase3HostUiMode::HeadlessDraft => Ok(discover_host_ui_adapter()),
        Phase3HostUiMode::NativePrototype => discover_native_prototype_ui_adapter(),
        Phase3HostUiMode::NativeWithHeadlessFallback => {
            match discover_native_prototype_ui_adapter() {
                Ok(adapter) => Ok(adapter),
                // No display is an ordinary situation, not an error: a server,
                // an SSH session, a CI runner. Carry on headless rather than
                // refusing to run -- but say so where the person can read it.
                //
                // It used to be debug-level only, which nobody has on, so a
                // person who typed `krate run` and expected a window got a run
                // with no window and no word about why. One line on stderr, so
                // `run --json` keeps its one object on stdout, and silenced by
                // the same variable that silences the "opened window" line so
                // an embedding caller stays quiet (K-775).
                Err(error) => {
                    tracing::debug!(?error, "no native window on this machine; running headless");
                    if std::env::var_os("KRATE_QUIET_LAUNCH").is_none() {
                        eprintln!("krate: {}; running without a window", plain_reason(&error));
                    }
                    Ok(discover_host_ui_adapter())
                }
            }
        }
    }
}

fn discover_native_prototype_ui_adapter() -> UiDispatchResult<Box<dyn UiAdapter>> {
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(
            krate_adapter_linux::discover_winit_prototype_ui_adapter()?,
        ))
    }

    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(
            krate_adapter_macos::discover_appkit_prototype_ui_adapter()?,
        ))
    }

    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(
            krate_adapter_windows::discover_winit_prototype_ui_adapter()?,
        ))
    }

    #[cfg(target_os = "android")]
    {
        Ok(Box::new(
            krate_adapter_android::discover_winit_prototype_ui_adapter()?,
        ))
    }

    #[cfg(target_os = "ios")]
    {
        Ok(Box::new(
            krate_adapter_ios::discover_winit_prototype_ui_adapter()?,
        ))
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        Err(UiDispatchError::Unsupported)
    }
}

fn map_ui_policy(err: UapiError) -> UiDispatchError {
    if matches!(
        err,
        UapiError::Policy(krate_policy::PolicyError::Denied { .. })
    ) {
        UiDispatchError::PermissionDenied
    } else {
        UiDispatchError::Policy(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    /// K-032: the gate that decides whether a run pays for epoch
    /// interruption. Epoch roughly doubles startup (0.226s -> 0.480s measured
    /// on krate-savings), so a run that can never show a window must not
    /// carry it.
    #[test]
    fn only_a_run_that_can_open_a_window_pays_for_epoch_checks() {
        assert!(
            !Phase3HostUiMode::HeadlessDraft.can_open_a_window(),
            "a headless run has no close button, so the epoch cost buys nothing"
        );
        assert!(Phase3HostUiMode::NativePrototype.can_open_a_window());
        assert!(Phase3HostUiMode::NativeWithHeadlessFallback.can_open_a_window());
    }

    use krate_adapter_common::ui::{
        DraftUiAdapter, UiEvent, WidgetId, WidgetKind, WidgetNode, WidgetStyle, WindowBackendKind,
        WindowOptions, WindowSize,
    };
    use krate_policy::SessionPolicy;

    use super::*;

    /// K-775: the adapter's refusal has to arrive as the sentence it was
    /// written as.
    ///
    /// This is the step that decides what a person reads. `--native-window`
    /// turns this string into `RuntimeError::Instantiate`, which the CLI
    /// prints to stderr, and the default mode prints it beside "running
    /// without a window". Formatting the error itself instead would put two
    /// layers of type names in front of it -- "UI adapter error: unsupported
    /// UI feature: no display to open a window on" -- which is the stack
    /// describing itself to somebody who only wanted to open an app.
    #[test]
    fn a_no_display_refusal_reaches_the_person_as_its_own_sentence() {
        let refusal = UiDispatchError::Adapter(UiAdapterError::Unsupported(
            "no display to open a window on -- run with --headless, or from a desktop session"
                .to_string(),
        ));

        let shown = plain_reason(&refusal);

        assert_eq!(
            shown,
            "no display to open a window on -- run with --headless, or from a desktop session"
        );
        assert!(
            !shown.contains("UI adapter error"),
            "the type names must not travel with the sentence: {shown}"
        );
        assert!(
            !shown.contains("unsupported UI feature"),
            "the type names must not travel with the sentence: {shown}"
        );
        // The failure this replaced printed nothing at all, so an empty or
        // whitespace-only message is the exact regression to catch.
        assert!(
            !shown.trim().is_empty(),
            "a refusal that says nothing is the bug being fixed"
        );
    }

    /// Everything that is not a hand-written adapter sentence still has to
    /// say something. `plain_reason` unwraps one specific case; it must not
    /// swallow the rest.
    #[test]
    fn other_dispatch_errors_still_carry_their_own_words() {
        for error in [
            UiDispatchError::PermissionDenied,
            UiDispatchError::Layout("a row cannot fit".to_string()),
            UiDispatchError::Adapter(UiAdapterError::InvalidWindow { id: 7 }),
        ] {
            let shown = plain_reason(&error);
            assert!(
                !shown.trim().is_empty(),
                "{error:?} reached a person with nothing to read"
            );
        }
    }

    #[test]
    fn default_window_grant_creates_and_tracks_draft_window() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(800, 600).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let id = dispatcher
            .create_window(WindowOptions::new("Krate Notes", size).expect("options"))
            .expect("create window");
        dispatcher.show_window(id).expect("show window");
        let resized = WindowSize::new(1024, 768).expect("resized");
        dispatcher.set_size(id, resized).expect("resize window");
        dispatcher.request_redraw(id).expect("redraw");
        dispatcher.close_window(id).expect("close window");

        let window = dispatcher.window(id).expect("adapter").expect("window");
        assert_eq!(window.title, "Krate Notes");
        assert_eq!(window.size, resized);
        assert!(!window.visible);
        assert!(window.closed);
        assert_eq!(
            dispatcher.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                // Created windows are shown by the dispatcher itself now; the
                // second Shown below is this test's own explicit show call.
                UiEvent::WindowShown(id),
                UiEvent::WindowShown(id),
                UiEvent::Resized { id, size: resized },
                UiEvent::RedrawRequested(id),
                UiEvent::WindowClosed(id),
            ]
        );
    }

    #[test]
    fn poll_event_returns_fifo_runtime_events() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(800, 600).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let id = dispatcher
            .create_window(WindowOptions::new("Krate Notes", size).expect("options"))
            .expect("create window");
        dispatcher.show_window(id).expect("show window");

        assert_eq!(
            dispatcher.poll_event().expect("poll"),
            Some(UiEvent::WindowCreated(id))
        );
        assert_eq!(
            dispatcher.poll_event().expect("poll"),
            Some(UiEvent::WindowShown(id))
        );
        // The dispatcher shows on create, and this test also called show:
        // two Shown events, in FIFO order, then empty.
        assert_eq!(
            dispatcher.poll_event().expect("poll"),
            Some(UiEvent::WindowShown(id))
        );
        assert_eq!(dispatcher.poll_event().expect("poll"), None);
    }

    #[test]
    fn headless_runtime_event_loop_pump_is_noop() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let id = dispatcher
            .create_window(
                WindowOptions::new(
                    "Krate headless pump",
                    WindowSize::new(640, 480).expect("size"),
                )
                .expect("options"),
            )
            .expect("create window");

        assert_eq!(dispatcher.pump_event_loop_once(id).expect("pump"), None);
    }

    #[test]
    fn routes_host_window_events_into_queue() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(800, 600).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let id = dispatcher
            .create_window(WindowOptions::new("Krate Notes", size).expect("options"))
            .expect("create window");
        let resized = WindowSize::new(900, 700).expect("resized");

        dispatcher
            .route_window_focused(id, true)
            .expect("window focus");
        dispatcher
            .route_host_resize(id, resized)
            .expect("host resize");
        dispatcher
            .route_close_requested(id)
            .expect("close requested");

        let window = dispatcher.window(id).expect("adapter").expect("window");
        assert_eq!(window.size, resized);
        assert!(window.focused);
        assert!(!window.closed);
        assert_eq!(
            dispatcher.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::WindowShown(id),
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::Resized { id, size: resized },
                UiEvent::WindowCloseRequested(id),
            ]
        );
    }

    #[test]
    fn routes_theme_and_scale_events_into_queue() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(800, 600).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let id = dispatcher
            .create_window(WindowOptions::new("Krate Notes", size).expect("options"))
            .expect("create window");

        dispatcher
            .route_theme_changed(Theme::Dark)
            .expect("theme changed");
        dispatcher
            .route_scale_changed(id, 2.0)
            .expect("scale changed");

        assert_eq!(
            dispatcher.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::WindowShown(id),
                UiEvent::ThemeChanged { theme: Theme::Dark },
                UiEvent::ScaleChanged { id, scale: 2.0 },
            ]
        );
    }

    #[test]
    fn runtime_discovers_current_host_ui_adapter() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let runtime = Phase3UiRuntime::with_host_adapter(guard);
        let info = runtime.adapter_info();
        let dispatcher = runtime.dispatcher();
        let size = WindowSize::new(480, 320).expect("size");

        assert_eq!(runtime.host_mode(), Phase3HostUiMode::HeadlessDraft);
        assert!(info.backend.ends_with("headless-draft"));
        assert_eq!(info.window_backend, WindowBackendKind::HeadlessDraft);
        assert_ne!(info.planned_window_backend, WindowBackendKind::Unknown);
        assert!(!info.native_windows);
        assert!(!info.native_event_loop);

        let id = dispatcher
            .create_window(WindowOptions::new("Krate host adapter", size).expect("options"))
            .expect("create window through discovered adapter");
        dispatcher.show_window(id).expect("show");

        let window = dispatcher.window(id).expect("adapter").expect("window");
        assert_eq!(window.title, "Krate host adapter");
        assert_eq!(
            dispatcher.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                // Shown by the dispatcher on create, then by the explicit call.
                UiEvent::WindowShown(id),
                UiEvent::WindowShown(id),
            ]
        );
    }

    #[test]
    fn a_created_window_is_already_visible() {
        // The regression this pins: every adapter treated create and show as
        // separate steps, no app ever called show, and `krate run` on a GUI
        // app looped forever with a window that existed off screen on every
        // platform. Create alone must leave the window shown.
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(320, 240).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let id = dispatcher
            .create_window(WindowOptions::new("Visible", size).expect("options"))
            .expect("create window");

        let events = dispatcher.drain_events().expect("events");
        assert!(
            events.contains(&UiEvent::WindowShown(id)),
            "create alone must show the window; saw {events:?}"
        );
    }

    #[test]
    fn runtime_native_prototype_mode_is_explicit() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let runtime =
            Phase3UiRuntime::try_with_host_adapter_mode(guard, Phase3HostUiMode::NativePrototype);

        #[cfg(target_os = "macos")]
        {
            let runtime = runtime.expect("macOS native prototype runtime");
            let info = runtime.adapter_info();

            assert_eq!(runtime.host_mode(), Phase3HostUiMode::NativePrototype);
            assert_eq!(info.host_family, "macos");
            assert_eq!(info.backend, "macos-appkit-prototype");
            assert_eq!(info.planned_window_backend, WindowBackendKind::AppKit);
            assert!(info.native_windows);
            assert!(info.native_event_loop);
        }

        #[cfg(target_os = "linux")]
        {
            // Linux discovery asks whether a window is possible, not only
            // whether the code is compiled in (K-775), so this depends on the
            // machine: a desktop session gets the adapter, a CI runner or an
            // SSH session gets the refusal. Both are right, and asserting only
            // the first would pass on a workstation and fail on the runner --
            // which is how this test would have found CI instead of the other
            // way round.
            let has_display = ["DISPLAY", "WAYLAND_DISPLAY"]
                .iter()
                .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
            if has_display {
                let runtime = runtime.expect("Linux winit prototype runtime");
                let info = runtime.adapter_info();

                assert_eq!(runtime.host_mode(), Phase3HostUiMode::NativePrototype);
                assert_eq!(info.host_family, "linux");
                assert_eq!(info.backend, "linux-winit-prototype");
                assert_eq!(info.planned_window_backend, WindowBackendKind::Winit);
                assert!(info.native_windows);
                assert!(info.native_event_loop);
            } else {
                let error = runtime.err().expect("no display means no native window");
                let shown = plain_reason(&error);
                assert!(
                    shown.contains("no display"),
                    "a display-less machine must be told why, in words: {shown}"
                );
            }
        }

        #[cfg(target_os = "windows")]
        {
            let runtime = runtime.expect("Windows winit prototype runtime");
            let info = runtime.adapter_info();

            assert_eq!(runtime.host_mode(), Phase3HostUiMode::NativePrototype);
            assert_eq!(info.host_family, "windows");
            assert_eq!(info.backend, "windows-winit-prototype");
            assert_eq!(info.planned_window_backend, WindowBackendKind::Winit);
            assert!(info.native_windows);
            assert!(info.native_event_loop);
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            assert!(matches!(runtime, Err(UiDispatchError::Unsupported)));
        }
    }

    #[test]
    fn window_operations_reuse_adapter_validation() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(640, 480).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let id = dispatcher
            .create_window(WindowOptions::new("Notes", size).expect("options"))
            .expect("create window");
        let err = dispatcher
            .set_title(id, " ")
            .expect_err("empty title should fail");

        assert!(matches!(
            err,
            UiDispatchError::Adapter(UiAdapterError::EmptyTitle)
        ));
    }

    #[test]
    fn key_and_text_events_route_through_the_dispatcher() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(640, 480).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(WindowOptions::new("Notes", size).expect("options"))
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let field = WidgetNode::new(WidgetId::new(2).expect("field"), WidgetKind::TextField)
            .with_parent(root.id);
        dispatcher.set_root(window, root).expect("set root");
        dispatcher.upsert_node(window, field).expect("upsert field");
        let field_id = WidgetId::new(2).expect("field");
        dispatcher.focus_node(window, field_id).expect("focus");

        // No native backend: the draft adapter reports no raw samples.
        assert!(dispatcher.drain_raw_key_input().is_empty());

        let key = krate_adapter_common::ui::KeyEvent::new(
            window,
            Some(field_id),
            "a",
            true,
            krate_adapter_common::ui::Modifiers::default(),
        )
        .expect("key event");
        dispatcher.queue_key_event(key.clone()).expect("queue key");
        let text = krate_adapter_common::ui::TextInputEvent::new(window, Some(field_id), "a")
            .expect("text event");
        dispatcher
            .queue_text_input(text.clone())
            .expect("queue text");

        // Focus change from focus_node arrives first, then key, then text.
        let mut saw_key = false;
        let mut saw_text = false;
        while let Some(event) = dispatcher.poll_event().expect("poll") {
            match event {
                UiEvent::Key(event) => {
                    assert_eq!(event, key);
                    saw_key = true;
                }
                UiEvent::TextInput(event) => {
                    assert_eq!(event, text);
                    saw_text = true;
                }
                _ => {}
            }
        }
        assert!(saw_key && saw_text, "key and text events must round-trip");
    }

    #[test]
    fn widget_tree_operations_pass_through_window_policy() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(640, 480).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(WindowOptions::new("Notes", size).expect("options"))
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let button = WidgetNode::new(WidgetId::new(2).expect("button"), WidgetKind::Button)
            .with_parent(root.id)
            .with_label("Save")
            .expect("label");

        dispatcher.set_root(window, root).expect("set root");
        dispatcher
            .upsert_node(window, button)
            .expect("upsert button");
        dispatcher
            .focus_node(window, WidgetId::new(2).expect("button"))
            .expect("focus button");

        let tree = dispatcher
            .widget_tree(window)
            .expect("tree lookup")
            .expect("tree");
        assert_eq!(tree.nodes().len(), 2);
        assert_eq!(
            dispatcher.focused_widget(window).expect("focus"),
            Some(WidgetId::new(2).expect("button"))
        );
        assert_eq!(
            dispatcher.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(window),
                UiEvent::WindowShown(window),
                UiEvent::WidgetRootSet {
                    window,
                    root: WidgetId::new(1).expect("root"),
                },
                UiEvent::WidgetUpdated {
                    window,
                    widget: WidgetId::new(2).expect("button"),
                },
                UiEvent::FocusChanged {
                    window,
                    widget: WidgetId::new(2).expect("button"),
                },
            ]
        );
    }

    #[test]
    fn widget_tree_operations_reuse_adapter_validation() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let size = WindowSize::new(640, 480).expect("size");
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(WindowOptions::new("Notes", size).expect("options"))
            .expect("create window");
        // A child whose parent is not there. (A PARENTLESS node on an empty
        // window is its root since K-392, so it is no longer the example.)
        let orphan = WidgetNode::new(WidgetId::new(3).expect("orphan"), WidgetKind::Text)
            .with_parent(WidgetId::new(9).expect("absent parent"));

        let err = dispatcher
            .upsert_node(window, orphan)
            .expect_err("missing widget tree should fail");

        assert!(matches!(
            err,
            UiDispatchError::Adapter(UiAdapterError::MissingWidgetTree { .. })
        ));
    }

    #[test]
    fn computes_layout_for_stored_widget_tree() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let row = WidgetNode::new(WidgetId::new(2).expect("row"), WidgetKind::Text)
            .with_parent(root.id)
            .with_style(WidgetStyle {
                width: Some(120.0),
                height: Some(32.0),
                ..WidgetStyle::default()
            })
            .expect("style");

        dispatcher.set_root(window, root).expect("root");
        dispatcher.upsert_node(window, row).expect("row");
        let layout = dispatcher
            .compute_layout(window, LayoutViewport::new(300.0, 200.0).expect("viewport"))
            .expect("layout");

        assert_eq!(
            layout.rect(WidgetId::new(1).expect("root")),
            Some(krate_layout::ComputedRect {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 200.0,
            })
        );
        // The row is a plain widget, so it sits inside the default window
        // inset rather than flush against the frame; its size is unchanged.
        let row_rect = layout
            .rect(WidgetId::new(2).expect("row"))
            .expect("row rect");
        assert_eq!((row_rect.width, row_rect.height), (120.0, 32.0));
        assert!(
            row_rect.x > 0.0 && row_rect.y > 0.0,
            "a plain widget must be inset from the window frame, got {row_rect:?}"
        );
    }

    #[test]
    fn prepares_layout_for_repeated_window_layout_passes() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let row = WidgetNode::new(WidgetId::new(2).expect("row"), WidgetKind::Text)
            .with_parent(root.id)
            .with_style(WidgetStyle {
                grow: 1.0,
                ..WidgetStyle::default()
            })
            .expect("style");

        dispatcher.set_root(window, root).expect("root");
        dispatcher.upsert_node(window, row).expect("row");
        let mut prepared = dispatcher.prepare_layout(window).expect("prepared");
        let first = prepared
            .compute(LayoutViewport::new(300.0, 200.0).expect("viewport"))
            .expect("first layout");
        let second = prepared
            .compute(LayoutViewport::new(600.0, 400.0).expect("viewport"))
            .expect("second layout");

        assert_eq!(
            first.rect(WidgetId::new(1).expect("root")),
            Some(krate_layout::ComputedRect {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 200.0,
            })
        );
        assert_eq!(
            second.rect(WidgetId::new(1).expect("root")),
            Some(krate_layout::ComputedRect {
                x: 0.0,
                y: 0.0,
                width: 600.0,
                height: 400.0,
            })
        );
    }

    #[test]
    fn routes_pointer_events_to_deepest_layout_hit() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let button = WidgetNode::new(WidgetId::new(2).expect("button"), WidgetKind::Button)
            .with_parent(root.id)
            .with_style(WidgetStyle {
                width: Some(120.0),
                height: Some(40.0),
                ..WidgetStyle::default()
            })
            .expect("style");
        let label = WidgetNode::new(WidgetId::new(3).expect("label"), WidgetKind::Text)
            .with_parent(button.id)
            .with_style(WidgetStyle {
                width: Some(80.0),
                height: Some(20.0),
                ..WidgetStyle::default()
            })
            .expect("style");

        dispatcher.set_root(window, root).expect("root");
        dispatcher.upsert_node(window, button).expect("button");
        dispatcher.upsert_node(window, label).expect("label");
        // The button is inset from the window frame now, so click well inside
        // it (past the inset) to land on the label nested within.
        let target = dispatcher
            .route_pointer_event(PointerRouteRequest {
                window,
                viewport: LayoutViewport::new(300.0, 200.0).expect("viewport"),
                x: 30.0,
                y: 30.0,
                button: Some(PointerButton::Primary),
                pressed: true,
                modifiers: Modifiers::default(),
            })
            .expect("pointer");

        assert_eq!(target, Some(WidgetId::new(3).expect("label")));
        assert_eq!(
            dispatcher.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(window),
                UiEvent::WindowShown(window),
                UiEvent::WidgetRootSet {
                    window,
                    root: WidgetId::new(1).expect("root"),
                },
                UiEvent::WidgetUpdated {
                    window,
                    widget: WidgetId::new(2).expect("button"),
                },
                UiEvent::WidgetUpdated {
                    window,
                    widget: WidgetId::new(3).expect("label"),
                },
                UiEvent::Pointer(PointerEvent {
                    window,
                    widget: Some(WidgetId::new(3).expect("label")),
                    x: 30.0,
                    y: 30.0,
                    button: Some(PointerButton::Primary),
                    pressed: true,
                    modifiers: Modifiers::default(),
                }),
            ]
        );
    }

    /// A scroll must reach the app as an event carrying its deltas.
    ///
    /// This is the regression guard for the bug that motivated the wheel event:
    /// scroll input used to be consumed entirely host-side for `Scroll`
    /// containers, so an app that drew its own content -- every canvas app --
    /// received nothing and could not scroll at all.
    #[test]
    fn routes_wheel_events_with_deltas_to_the_app() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("List", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let canvas = WidgetNode::new(WidgetId::new(2).expect("canvas"), WidgetKind::Canvas)
            .with_parent(root.id)
            .with_style(WidgetStyle {
                width: Some(200.0),
                height: Some(150.0),
                ..WidgetStyle::default()
            })
            .expect("style");

        dispatcher.set_root(window, root).expect("root");
        dispatcher.upsert_node(window, canvas).expect("canvas");

        let target = dispatcher
            .route_wheel_event(WheelRouteRequest {
                window,
                viewport: LayoutViewport::new(300.0, 200.0).expect("viewport"),
                x: 30.0,
                y: 30.0,
                dx: 0.0,
                dy: 40.0,
                modifiers: Modifiers::default(),
            })
            .expect("wheel");

        assert_eq!(target, Some(WidgetId::new(2).expect("canvas")));
        let events = dispatcher.drain_events().expect("events");
        assert_eq!(
            events.last(),
            Some(&UiEvent::Wheel(WheelEvent {
                window,
                widget: Some(WidgetId::new(2).expect("canvas")),
                x: 30.0,
                y: 30.0,
                dx: 0.0,
                dy: 40.0,
                modifiers: Modifiers::default(),
            }))
        );
    }

    #[test]
    fn routes_pointer_events_without_widget_when_outside_layout() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(100, 100).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);

        dispatcher.set_root(window, root).expect("root");
        let target = dispatcher
            .route_pointer_event(PointerRouteRequest {
                window,
                viewport: LayoutViewport::new(100.0, 100.0).expect("viewport"),
                x: 120.0,
                y: 10.0,
                button: None,
                pressed: false,
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            })
            .expect("pointer");

        assert_eq!(target, None);
        assert_eq!(
            dispatcher.drain_events().expect("events").last(),
            Some(&UiEvent::Pointer(PointerEvent {
                window,
                widget: None,
                x: 120.0,
                y: 10.0,
                button: None,
                pressed: false,
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            }))
        );
    }

    #[test]
    fn routes_key_and_text_input_to_focused_widget() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");
        let root = WidgetNode::new(WidgetId::new(1).expect("root"), WidgetKind::Stack);
        let title = WidgetNode::new(WidgetId::new(2).expect("title"), WidgetKind::TextField)
            .with_parent(root.id)
            .with_label("Title")
            .expect("label");

        dispatcher.set_root(window, root).expect("root");
        dispatcher.upsert_node(window, title).expect("title");
        dispatcher
            .focus_node(window, WidgetId::new(2).expect("title"))
            .expect("focus");

        let key_target = dispatcher
            .route_key_event(KeyRouteRequest {
                window,
                key: "Enter".to_string(),
                pressed: true,
                modifiers: Modifiers {
                    meta: true,
                    ..Modifiers::default()
                },
            })
            .expect("key route");
        let text_target = dispatcher
            .route_text_input(TextInputRouteRequest {
                window,
                text: "hello".to_string(),
            })
            .expect("text route");

        assert_eq!(key_target, Some(WidgetId::new(2).expect("title")));
        assert_eq!(text_target, Some(WidgetId::new(2).expect("title")));
        assert_eq!(
            dispatcher.drain_events().expect("events").last_chunk::<2>(),
            Some(&[
                UiEvent::Key(
                    KeyEvent::new(
                        window,
                        Some(WidgetId::new(2).expect("title")),
                        "Enter",
                        true,
                        Modifiers {
                            meta: true,
                            ..Modifiers::default()
                        },
                    )
                    .expect("key")
                ),
                UiEvent::TextInput(
                    TextInputEvent::new(window, Some(WidgetId::new(2).expect("title")), "hello")
                        .expect("text"),
                ),
            ])
        );
    }

    #[test]
    fn routes_key_event_without_widget_when_no_focus_exists() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");

        let target = dispatcher
            .route_key_event(KeyRouteRequest {
                window,
                key: "Escape".to_string(),
                pressed: true,
                modifiers: Modifiers::default(),
            })
            .expect("key route");

        assert_eq!(target, None);
        assert_eq!(
            dispatcher.drain_events().expect("events").last(),
            Some(&UiEvent::Key(
                KeyEvent::new(window, None, "Escape", true, Modifiers::default()).expect("key")
            ))
        );
    }

    #[test]
    fn key_and_text_routes_reuse_adapter_validation() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
        let window = dispatcher
            .create_window(
                WindowOptions::new("Notes", WindowSize::new(300, 200).expect("window size"))
                    .expect("options"),
            )
            .expect("create window");

        let key_err = dispatcher
            .route_key_event(KeyRouteRequest {
                window,
                key: "\n".to_string(),
                pressed: true,
                modifiers: Modifiers::default(),
            })
            .expect_err("bad key");
        let text_err = dispatcher
            .route_text_input(TextInputRouteRequest {
                window,
                text: String::new(),
            })
            .expect_err("bad text");

        assert!(matches!(
            key_err,
            UiDispatchError::Adapter(UiAdapterError::InvalidInputEvent(_))
        ));
        assert!(matches!(
            text_err,
            UiDispatchError::Adapter(UiAdapterError::InvalidInputEvent(_))
        ));
    }

    #[test]
    fn clipboard_read_denies_before_unsupported_draft_path() {
        let guard = UapiGuard::new(SessionPolicy::default());
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        let err = dispatcher
            .read_clipboard_text()
            .expect_err("clipboard should need explicit grant");

        assert!(matches!(err, UiDispatchError::PermissionDenied));
    }

    /// K-1109: the person's own Cmd/Ctrl+V reaches a field the app draws
    /// itself as typed text, with no clipboard grant; an app that holds the
    /// grant reads it itself and gets nothing twice; the organisation's
    /// ceiling blocks it; any other key pastes nothing.
    #[test]
    fn the_persons_paste_arrives_as_text_input_without_the_clipboard_grant() {
        let primary = if cfg!(target_os = "macos") {
            Modifiers {
                meta: true,
                ..Default::default()
            }
        } else {
            Modifiers {
                control: true,
                ..Default::default()
            }
        };
        let paste_with = |policy: SessionPolicy, key: &str, m: Modifiers| {
            let guard = UapiGuard::new(policy);
            let adapter = DraftUiAdapter::default();
            adapter
                .write_clipboard_text("Twelve chairs\nstackable")
                .expect("clipboard");
            let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
            let window = dispatcher
                .create_window(
                    WindowOptions::new("Notes", WindowSize::new(400, 300).expect("size"))
                        .expect("options"),
                )
                .expect("window");
            let pasted = dispatcher.paste_for_person(window, None, key, m);
            let typed: Vec<String> = dispatcher
                .drain_events()
                .expect("events")
                .into_iter()
                .filter_map(|e| match e {
                    UiEvent::TextInput(t) => Some(t.text),
                    _ => None,
                })
                .collect();
            (pasted, typed)
        };
        let window_only =
            SessionPolicy::from_cli_grants(&["ui.window:create".to_string()]).expect("policy");
        assert_eq!(
            paste_with(window_only.clone(), "v", primary),
            (true, vec!["Twelve chairs\nstackable".to_string()])
        );
        assert_eq!(
            paste_with(window_only.clone(), "x", primary),
            (false, vec![])
        );
        assert_eq!(
            paste_with(window_only.clone(), "v", Modifiers::default()),
            (false, vec![])
        );
        let reads_itself = SessionPolicy::from_cli_grants(&[
            "ui.window:create".to_string(),
            "ui.clipboard:read".to_string(),
        ])
        .expect("policy");
        assert_eq!(paste_with(reads_itself, "v", primary), (false, vec![]));
        let blocked = window_only.with_organisation(krate_policy::OrgCeiling {
            deny: vec![krate_policy::DenyRule::parse("ui.clipboard").expect("rule")],
            network: None,
            calls: Vec::new(),
        });
        assert_eq!(paste_with(blocked, "v", primary), (false, vec![]));
        // A long paste is cut into pieces a text-input event may carry.
        let long = "é".repeat(4_097);
        let pieces = paste_pieces(&long);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces.concat(), long);
    }

    /// K-1190: the person's own copy reaches the clipboard with no grant,
    /// the organisation's ceiling still stops it, and only Cmd/Ctrl+C or X
    /// count as that keystroke.
    #[test]
    fn the_persons_copy_reaches_the_clipboard_without_the_grant() {
        let primary = if cfg!(target_os = "macos") {
            Modifiers {
                meta: true,
                ..Default::default()
            }
        } else {
            Modifiers {
                control: true,
                ..Default::default()
            }
        };
        let copy_with = |policy: SessionPolicy| {
            let guard = UapiGuard::new(policy);
            let adapter = DraftUiAdapter::default();
            let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);
            let refused = dispatcher.write_clipboard_text("Room 4").is_err();
            let written = dispatcher.write_clipboard_for_person("Room 4").is_ok();
            (
                refused,
                written,
                adapter.read_clipboard_text().unwrap_or_default(),
            )
        };
        let window_only =
            SessionPolicy::from_cli_grants(&["ui.window:create".to_string()]).expect("policy");
        assert_eq!(
            copy_with(window_only.clone()),
            (true, true, "Room 4".to_string())
        );
        let blocked = window_only.with_organisation(krate_policy::OrgCeiling {
            deny: vec![krate_policy::DenyRule::parse("ui.clipboard").expect("rule")],
            network: None,
            calls: Vec::new(),
        });
        assert_eq!(copy_with(blocked), (true, false, String::new()));
        assert!(is_copy_chord("c", primary) && is_copy_chord("X", primary));
        assert!(!is_copy_chord("c", Modifiers::default()));
        assert!(!is_copy_chord("v", primary));
        let alt = Modifiers {
            alt: true,
            ..primary
        };
        assert!(!is_copy_chord("c", alt));
    }

    /// K-1193: a run with no window keeps its clipboard in the runtime --
    /// across dispatchers, for the app, a check task's paste and the
    /// person's own paste -- and never writes the adapter's, which on a Mac
    /// is the person's pasteboard.
    #[test]
    fn a_windowless_run_never_touches_the_adapters_clipboard() {
        let policy = SessionPolicy::from_cli_grants(&[
            "ui.window:create".to_string(),
            "ui.clipboard:write".to_string(),
        ])
        .expect("policy");
        let runtime =
            Phase3UiRuntime::new(UapiGuard::new(policy), Box::new(DraftUiAdapter::default()));
        runtime
            .dispatcher()
            .write_clipboard_text("from the app")
            .expect("write");
        assert_eq!(
            runtime.dispatcher().person_paste_text().as_deref(),
            Some("from the app")
        );
        runtime.dispatcher().put_on_run_clipboard("from the task");
        assert_eq!(
            runtime.dispatcher().person_paste_text().as_deref(),
            Some("from the task")
        );
        assert_eq!(
            runtime.adapter.read_clipboard_text().expect("adapter"),
            "",
            "the adapter's clipboard is never written"
        );
    }

    #[test]
    fn clipboard_round_trips_through_draft_in_process_buffer_when_granted() {
        let policy = SessionPolicy::from_cli_grants(&[
            "ui.clipboard:read".to_string(),
            "ui.clipboard:write".to_string(),
        ])
        .expect("policy");
        let guard = UapiGuard::new(policy);
        let adapter = DraftUiAdapter::default();
        let dispatcher = Phase3UiDispatcher::new(&guard, &adapter);

        // The headless draft path now keeps an in-process clipboard, so a
        // granted round-trip succeeds instead of reporting Unsupported.
        assert_eq!(dispatcher.read_clipboard_text().expect("empty read"), "");
        dispatcher.write_clipboard_text("hello").expect("write");
        assert_eq!(dispatcher.read_clipboard_text().expect("read"), "hello");
    }
}
