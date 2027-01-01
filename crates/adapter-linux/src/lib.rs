//! Linux host adapter surface for Krate Phase 2.
//!
//! This crate is the Linux ownership boundary. Shared behavior still comes from
//! `krate-adapter-common`, while Linux-specific host wiring will land here.

use krate_adapter_common::{
    locale::{language_in_locale_conf, DateStyle, HostLocale, LocaleId, NumberStyle},
    time::HostClock,
    ui::{
        DraftUiAdapter, KeyEvent, NativeWindowHandle, PointerEvent, RawPointerSample,
        TextChangedEvent, TextInputEvent, Theme, UiAdapter, UiAdapterError, UiAdapterInfo, UiEvent,
        UiEventLoopTick, WheelEvent, WidgetId, WidgetNode, WidgetPlacement, WidgetTree,
        WindowAdapter, WindowBackendKind, WindowId, WindowOptions, WindowRecord, WindowSize,
        WinitWindowEventCollector, WinitWindowEventLoopStep, WinitWindowEventLoopStepReport,
        WinitWindowNativeEvent, WinitWindowSession, WinitWindowSnapshot,
    },
};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::net::ToSocketAddrs;
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// Host family handled by this adapter crate.
pub const HOST_FAMILY: &str = "linux";

/// Linux Phase 3 UI adapter entry point.
///
/// This is still a headless draft adapter. It proves the Linux crate exposes
/// the same UI contract as macOS and Windows before the winit bridge lands.
pub mod winit_native;

mod clipboard;

/// A tray icon over D-Bus (StatusNotifierItem, IC-1003).
#[cfg(target_os = "linux")]
mod tray;

#[derive(Debug, Default)]
pub struct LinuxUiAdapter {
    draft: DraftUiAdapter,
}

impl LinuxUiAdapter {
    /// Create the current Linux UI adapter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Name the backend used by this adapter build.
    pub fn backend_name(&self) -> &'static str {
        "linux-headless-draft"
    }

    /// Return whether this build creates real native windows.
    pub fn native_windows_enabled(&self) -> bool {
        false
    }

    /// Return the native backend planned for this host.
    pub fn planned_native_window_backend(&self) -> WindowBackendKind {
        WindowBackendKind::Winit
    }

    /// Attach a future winit window handle to a Krate window id.
    ///
    /// Linux still uses the headless draft path by default. This method is the
    /// stable handoff point the first real winit backend will use once it owns
    /// an OS window.
    pub fn attach_winit_window_handle(
        &self,
        id: WindowId,
        raw_handle: u64,
    ) -> Result<NativeWindowHandle, UiAdapterError> {
        let handle = NativeWindowHandle::new(WindowBackendKind::Winit, raw_handle)?;
        WindowAdapter::attach_native_window(self, id, handle)?;
        Ok(handle)
    }
}

/// Opt-in Linux adapter boundary for the coming winit prototype.
///
/// It is separate from the default adapter on purpose. Until the real winit
/// window owner lands, it reports the planned backend without claiming native
/// window support.
#[derive(Debug, Default)]
pub struct LinuxWinitPrototypeUiAdapter {
    headless: LinuxUiAdapter,
    sessions: Mutex<BTreeMap<WindowId, WinitWindowSession>>,
    collectors: Mutex<BTreeMap<WindowId, WinitWindowEventCollector>>,
}

impl LinuxWinitPrototypeUiAdapter {
    /// Create the opt-in Linux winit prototype adapter boundary.
    pub fn new() -> Self {
        Self::default()
    }

    /// Name the prototype backend path.
    pub fn backend_name(&self) -> &'static str {
        "linux-winit-prototype"
    }

    /// Return whether this build can create native Linux windows.
    ///
    /// True in Linux builds: the winit backend is compiled in. Creating the
    /// event loop still needs a display server at call time; headless hosts
    /// get a clean `Unsupported` error from the first native call.
    pub fn native_windows_enabled(&self) -> bool {
        cfg!(target_os = "linux")
    }

    /// Return whether this build has a native event-loop driver.
    pub fn native_event_loop_enabled(&self) -> bool {
        cfg!(target_os = "linux")
    }

    /// Attach a tracked winit session to a Krate window id.
    ///
    /// This is still a prototype helper. Real winit code will call this after
    /// it creates the OS window and has a real raw handle to attach.
    pub fn attach_winit_session(
        &self,
        id: WindowId,
        raw_handle: u64,
        initial_snapshot: WinitWindowSnapshot,
    ) -> Result<NativeWindowHandle, UiAdapterError> {
        let handle = self.headless.attach_winit_window_handle(id, raw_handle)?;
        let session = WinitWindowSession::new(id, handle, initial_snapshot)?;
        self.sessions()?.insert(id, session);
        self.collectors()?
            .insert(id, WinitWindowEventCollector::new(id));
        Ok(handle)
    }

    /// Return a copy of a tracked winit session.
    pub fn winit_session(
        &self,
        id: WindowId,
    ) -> Result<Option<WinitWindowSession>, UiAdapterError> {
        Ok(self.sessions()?.get(&id).cloned())
    }

    /// Record one future winit callback for a tracked session.
    pub fn record_winit_native_event(
        &self,
        id: WindowId,
        event: WinitWindowNativeEvent,
    ) -> Result<bool, UiAdapterError> {
        if !self.sessions()?.contains_key(&id) {
            return Ok(false);
        }

        let mut collectors = self.collectors()?;
        let collector = collectors
            .entry(id)
            .or_insert_with(|| WinitWindowEventCollector::new(id));
        collector.push_event(event)?;
        Ok(true)
    }

    /// Return the number of collected callbacks waiting for this session.
    pub fn pending_winit_callbacks(&self, id: WindowId) -> Result<Option<usize>, UiAdapterError> {
        Ok(self
            .collectors()?
            .get(&id)
            .map(WinitWindowEventCollector::pending_callbacks))
    }

    /// Pump one prepared winit event-loop step through the shared event queue.
    pub fn pump_winit_event_loop_step(
        &self,
        id: WindowId,
        step: &WinitWindowEventLoopStep,
    ) -> Result<Option<WinitWindowEventLoopStepReport>, UiAdapterError> {
        let mut sessions = self.sessions()?;
        let Some(session) = sessions.get_mut(&id) else {
            return Ok(None);
        };

        session.pump_event_loop_once(&self.headless, step).map(Some)
    }

    /// Drain collected future winit callbacks and pump them through Krate.
    pub fn pump_collected_winit_events(
        &self,
        id: WindowId,
    ) -> Result<Option<WinitWindowEventLoopStepReport>, UiAdapterError> {
        let step = {
            let mut collectors = self.collectors()?;
            let Some(collector) = collectors.get_mut(&id) else {
                return Ok(None);
            };
            collector.drain_step()
        };

        self.pump_winit_event_loop_step(id, &step)
    }

    fn remove_session(&self, id: WindowId) {
        if let Ok(mut sessions) = self.sessions() {
            sessions.remove(&id);
        }
        if let Ok(mut collectors) = self.collectors() {
            collectors.remove(&id);
        }
    }

    fn sessions(
        &self,
    ) -> Result<MutexGuard<'_, BTreeMap<WindowId, WinitWindowSession>>, UiAdapterError> {
        self.sessions.lock().map_err(|_| {
            UiAdapterError::Internal("linux winit session lock is poisoned".to_string())
        })
    }

    fn collectors(
        &self,
    ) -> Result<MutexGuard<'_, BTreeMap<WindowId, WinitWindowEventCollector>>, UiAdapterError> {
        self.collectors.lock().map_err(|_| {
            UiAdapterError::Internal("linux winit callback lock is poisoned".to_string())
        })
    }
}

impl WindowAdapter for LinuxUiAdapter {
    fn info(&self) -> UiAdapterInfo {
        UiAdapterInfo::headless_draft(
            HOST_FAMILY,
            self.backend_name(),
            self.planned_native_window_backend(),
        )
    }

    fn create_window(&self, options: WindowOptions) -> Result<WindowId, UiAdapterError> {
        WindowAdapter::create_window(&self.draft, options)
    }

    fn show_window(&self, id: WindowId) -> Result<(), UiAdapterError> {
        WindowAdapter::show_window(&self.draft, id)
    }

    fn close_window(&self, id: WindowId) -> Result<(), UiAdapterError> {
        WindowAdapter::close_window(&self.draft, id)
    }

    fn set_title(&self, id: WindowId, title: String) -> Result<(), UiAdapterError> {
        WindowAdapter::set_title(&self.draft, id, title)
    }

    /// Delegated, not inherited. The trait default REFUSES, and inheriting it
    /// here is how every full-bleed app on this system quietly got standard
    /// chrome (K-148). The draft leg accepts, exactly as macOS does, so an app
    /// that asks is never failed for asking.
    fn set_full_bleed(&self, id: WindowId, enabled: bool) -> Result<(), UiAdapterError> {
        WindowAdapter::set_full_bleed(&self.draft, id, enabled)
    }

    fn set_size(&self, id: WindowId, size: WindowSize) -> Result<(), UiAdapterError> {
        WindowAdapter::set_size(&self.draft, id, size)
    }

    fn request_redraw(&self, id: WindowId) -> Result<(), UiAdapterError> {
        WindowAdapter::request_redraw(&self.draft, id)
    }

    fn window(&self, id: WindowId) -> Result<Option<WindowRecord>, UiAdapterError> {
        WindowAdapter::window(&self.draft, id)
    }

    fn attach_native_window(
        &self,
        id: WindowId,
        handle: NativeWindowHandle,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::attach_native_window(&self.draft, id, handle)
    }

    fn native_window(&self, id: WindowId) -> Result<Option<NativeWindowHandle>, UiAdapterError> {
        WindowAdapter::native_window(&self.draft, id)
    }

    fn detach_native_window(
        &self,
        id: WindowId,
    ) -> Result<Option<NativeWindowHandle>, UiAdapterError> {
        WindowAdapter::detach_native_window(&self.draft, id)
    }

    fn drain_events(&self) -> Result<Vec<UiEvent>, UiAdapterError> {
        WindowAdapter::drain_events(&self.draft)
    }

    fn poll_event(&self) -> Result<Option<UiEvent>, UiAdapterError> {
        WindowAdapter::poll_event(&self.draft)
    }

    fn queue_close_requested(&self, id: WindowId) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_close_requested(&self.draft, id)
    }

    fn queue_file_dropped(
        &self,
        id: WindowId,
        path: std::path::PathBuf,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_file_dropped(&self.draft, id, path)
    }

    fn queue_file_hovering(&self, id: WindowId, over: bool) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_file_hovering(&self.draft, id, over)
    }

    fn queue_host_resize(&self, id: WindowId, size: WindowSize) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_host_resize(&self.draft, id, size)
    }

    fn queue_window_focused(&self, id: WindowId, focused: bool) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_window_focused(&self.draft, id, focused)
    }

    fn queue_theme_changed(&self, theme: Theme) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_theme_changed(&self.draft, theme)
    }

    fn queue_scale_changed(&self, id: WindowId, scale: f32) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_scale_changed(&self.draft, id, scale)
    }
}

impl UiAdapter for LinuxUiAdapter {
    // A headless run (check-app, `--headless`, a machine with no display)
    // keeps its clipboard in process, as macOS's headless run does: there
    // may be no system clipboard at all, and a check task's paste must never
    // reach the person's. This adapter had none, so a check task's paste
    // step was "not implemented by this UI adapter" on Linux and Windows.
    fn read_clipboard_text(&self) -> Result<String, UiAdapterError> {
        self.draft.read_clipboard_text()
    }

    fn write_clipboard_text(&self, text: &str) -> Result<(), UiAdapterError> {
        self.draft.write_clipboard_text(text)
    }

    fn set_root(&self, window: WindowId, root: WidgetNode) -> Result<(), UiAdapterError> {
        self.draft.set_root(window, root)
    }

    fn upsert_node(&self, window: WindowId, node: WidgetNode) -> Result<(), UiAdapterError> {
        self.draft.upsert_node(window, node)
    }

    fn remove_node(&self, window: WindowId, widget: WidgetId) -> Result<(), UiAdapterError> {
        self.draft.remove_node(window, widget)
    }

    fn focus_node(&self, window: WindowId, widget: WidgetId) -> Result<(), UiAdapterError> {
        self.draft.focus_node(window, widget)
    }

    fn widget_tree(&self, window: WindowId) -> Result<Option<WidgetTree>, UiAdapterError> {
        self.draft.widget_tree(window)
    }

    fn focused_widget(&self, window: WindowId) -> Result<Option<WidgetId>, UiAdapterError> {
        self.draft.focused_widget(window)
    }

    fn queue_pointer_event(&self, event: PointerEvent) -> Result<(), UiAdapterError> {
        self.draft.queue_pointer_event(event)
    }

    fn queue_wheel_event(&self, event: WheelEvent) -> Result<(), UiAdapterError> {
        self.draft.queue_wheel_event(event)
    }

    fn queue_key_event(&self, event: KeyEvent) -> Result<(), UiAdapterError> {
        self.draft.queue_key_event(event)
    }

    fn queue_text_input(&self, event: TextInputEvent) -> Result<(), UiAdapterError> {
        self.draft.queue_text_input(event)
    }

    fn queue_text_changed(&self, event: TextChangedEvent) -> Result<(), UiAdapterError> {
        self.draft.queue_text_changed(event)
    }
}

impl WindowAdapter for LinuxWinitPrototypeUiAdapter {
    fn info(&self) -> UiAdapterInfo {
        let native = self.native_windows_enabled();
        UiAdapterInfo::new(
            HOST_FAMILY,
            self.backend_name(),
            if native {
                WindowBackendKind::Winit
            } else {
                WindowBackendKind::HeadlessDraft
            },
            WindowBackendKind::Winit,
            native,
            self.native_event_loop_enabled(),
        )
    }

    fn create_window(&self, options: WindowOptions) -> Result<WindowId, UiAdapterError> {
        let id = WindowAdapter::create_window(&self.headless, options.clone())?;
        let (raw_handle, snapshot) =
            winit_native::create_native_window(id, &options.title, options.size, options.on_top)?;
        self.attach_winit_session(id, raw_handle, snapshot)?;
        Ok(id)
    }

    fn show_window(&self, id: WindowId) -> Result<(), UiAdapterError> {
        winit_native::show_native_window(id)?;
        WindowAdapter::show_window(&self.headless, id)
    }

    fn close_window(&self, id: WindowId) -> Result<(), UiAdapterError> {
        let _ = winit_native::close_native_window(id);
        self.remove_session(id);
        WindowAdapter::close_window(&self.headless, id)
    }

    fn set_title(&self, id: WindowId, title: String) -> Result<(), UiAdapterError> {
        if winit_native::has_native_window(id).unwrap_or(false) {
            winit_native::set_native_window_title(id, &title)?;
        }
        WindowAdapter::set_title(&self.headless, id, title)
    }

    fn set_size(&self, id: WindowId, size: WindowSize) -> Result<(), UiAdapterError> {
        WindowAdapter::set_size(&self.headless, id, size)
    }

    /// Full-bleed on Linux is an undecorated window (K-117, K-148).
    ///
    /// The window manager owns the frame here, so this is a request: most
    /// compositors honour it, and a tiling one that draws no decorations was
    /// already full-bleed. The app lays out from `canvas_size` either way, so
    /// the size it gets back is what it should trust.
    fn set_full_bleed(&self, id: WindowId, enabled: bool) -> Result<(), UiAdapterError> {
        if winit_native::has_native_window(id).unwrap_or(false) {
            if let Some(size) = winit_native::set_native_window_full_bleed(id, enabled)? {
                let _ = WindowAdapter::queue_host_resize(&self.headless, id, size);
                return Ok(());
            }
        }
        WindowAdapter::set_full_bleed(&self.headless, id, enabled)
    }

    fn request_redraw(&self, id: WindowId) -> Result<(), UiAdapterError> {
        WindowAdapter::request_redraw(&self.headless, id)
    }

    fn window(&self, id: WindowId) -> Result<Option<WindowRecord>, UiAdapterError> {
        WindowAdapter::window(&self.headless, id)
    }

    fn attach_native_window(
        &self,
        id: WindowId,
        handle: NativeWindowHandle,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::attach_native_window(&self.headless, id, handle)
    }

    fn native_window(&self, id: WindowId) -> Result<Option<NativeWindowHandle>, UiAdapterError> {
        WindowAdapter::native_window(&self.headless, id)
    }

    fn detach_native_window(
        &self,
        id: WindowId,
    ) -> Result<Option<NativeWindowHandle>, UiAdapterError> {
        WindowAdapter::detach_native_window(&self.headless, id)
    }

    fn drain_events(&self) -> Result<Vec<UiEvent>, UiAdapterError> {
        WindowAdapter::drain_events(&self.headless)
    }

    fn poll_event(&self) -> Result<Option<UiEvent>, UiAdapterError> {
        WindowAdapter::poll_event(&self.headless)
    }

    fn queue_close_requested(&self, id: WindowId) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_close_requested(&self.headless, id)
    }

    fn queue_file_dropped(
        &self,
        id: WindowId,
        path: std::path::PathBuf,
    ) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_file_dropped(&self.headless, id, path)
    }

    fn queue_file_hovering(&self, id: WindowId, over: bool) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_file_hovering(&self.headless, id, over)
    }

    fn queue_host_resize(&self, id: WindowId, size: WindowSize) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_host_resize(&self.headless, id, size)
    }

    fn queue_window_focused(&self, id: WindowId, focused: bool) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_window_focused(&self.headless, id, focused)
    }

    fn queue_theme_changed(&self, theme: Theme) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_theme_changed(&self.headless, theme)
    }

    fn queue_scale_changed(&self, id: WindowId, scale: f32) -> Result<(), UiAdapterError> {
        WindowAdapter::queue_scale_changed(&self.headless, id, scale)
    }
}

impl UiAdapter for LinuxWinitPrototypeUiAdapter {
    /// A StatusNotifier tray icon (IC-1003).
    #[cfg(target_os = "linux")]
    fn tray_show(
        &self,
        icon: &krate_adapter_common::menus::TrayIcon,
        tooltip: &str,
    ) -> Result<u64, String> {
        tray::show(icon, tooltip, tooltip)
    }

    #[cfg(target_os = "linux")]
    fn tray_set_icon(
        &self,
        id: u64,
        icon: &krate_adapter_common::menus::TrayIcon,
    ) -> Result<(), String> {
        tray::set_icon(id, icon)
    }

    #[cfg(target_os = "linux")]
    fn tray_set_tooltip(&self, id: u64, tooltip: &str) -> Result<(), String> {
        tray::set_tooltip(id, tooltip)
    }

    #[cfg(target_os = "linux")]
    fn tray_set_title(&self, id: u64, title: &str) -> Result<(), String> {
        tray::set_title(id, title)
    }

    #[cfg(target_os = "linux")]
    fn tray_set_menu(
        &self,
        id: u64,
        menu: Option<&krate_adapter_common::menus::MenuTree>,
        _app: &str,
    ) -> Result<(), String> {
        tray::set_menu(id, menu)
    }

    #[cfg(target_os = "linux")]
    fn tray_remove(&self, id: u64) {
        tray::remove(id)
    }

    /// Physical pixels per logical pixel, from the live winit window. The
    /// trait default of 1.0 stood in here for months, so every canvas
    /// rasterized at logical resolution and was stretched across a HiDPI
    /// window -- visibly soft next to the Mac's native-density raster
    /// (K-169). Same contract as the macOS/iOS/Android overrides.
    fn window_scale(&self, id: WindowId) -> f32 {
        winit_native::native_window_scale(id).unwrap_or(1.0)
    }

    fn drain_raw_pointer_input(&self) -> Vec<RawPointerSample> {
        winit_native::drain_pointer_samples()
    }

    /// The pointer the winit pump tracks for this window (IC-909).
    fn pointer(&self, window: WindowId) -> krate_adapter_common::ui::PointerTracker {
        winit_native::pointer_state(window)
    }

    fn take_pointer_motion(&self, window: WindowId) -> (f32, f32) {
        winit_native::take_pointer_motion(window)
    }

    /// Every finger on the window, for touch-screen laptops (krate:ui/touch).
    fn touches(&self, window: WindowId) -> Vec<(u64, f32, f32)> {
        winit_native::touches(window)
    }

    fn set_pointer_capture(&self, window: WindowId, capture: bool) -> Result<(), UiAdapterError> {
        winit_native::set_pointer_capture(window, capture)
    }

    fn set_typing(
        &self,
        window: WindowId,
        spot: Option<krate_adapter_common::composition::TypingSpot>,
    ) -> Result<(), UiAdapterError> {
        winit_native::set_typing(window, spot)
    }

    fn composing(&self, window: WindowId) -> Option<krate_adapter_common::composition::Composing> {
        winit_native::composing(window)
    }

    fn end_composing(&self, window: WindowId) {
        winit_native::end_composing(window)
    }

    fn drain_raw_key_input(&self) -> Vec<krate_adapter_common::ui::RawKeySample> {
        winit_native::drain_key_samples()
    }

    fn drain_raw_wheel_input(&self) -> Vec<krate_adapter_common::ui::RawWheelSample> {
        winit_native::drain_wheel_samples()
    }

    fn lower_widget_placements(
        &self,
        window: WindowId,
        placements: &[WidgetPlacement],
    ) -> Result<usize, UiAdapterError> {
        if winit_native::has_native_window(window).unwrap_or(false) {
            return winit_native::set_drawn_placements(window, placements);
        }
        Ok(0)
    }

    fn set_root(&self, window: WindowId, root: WidgetNode) -> Result<(), UiAdapterError> {
        self.headless.set_root(window, root)
    }

    fn upsert_node(&self, window: WindowId, node: WidgetNode) -> Result<(), UiAdapterError> {
        self.headless.upsert_node(window, node)
    }

    fn remove_node(&self, window: WindowId, widget: WidgetId) -> Result<(), UiAdapterError> {
        self.headless.remove_node(window, widget)
    }

    fn focus_node(&self, window: WindowId, widget: WidgetId) -> Result<(), UiAdapterError> {
        self.headless.focus_node(window, widget)
    }

    fn widget_tree(&self, window: WindowId) -> Result<Option<WidgetTree>, UiAdapterError> {
        self.headless.widget_tree(window)
    }

    fn focused_widget(&self, window: WindowId) -> Result<Option<WidgetId>, UiAdapterError> {
        self.headless.focused_widget(window)
    }

    fn queue_pointer_event(&self, event: PointerEvent) -> Result<(), UiAdapterError> {
        self.headless.queue_pointer_event(event)
    }

    fn queue_wheel_event(&self, event: WheelEvent) -> Result<(), UiAdapterError> {
        self.headless.queue_wheel_event(event)
    }

    fn queue_key_event(&self, event: KeyEvent) -> Result<(), UiAdapterError> {
        self.headless.queue_key_event(event)
    }

    fn queue_text_input(&self, event: TextInputEvent) -> Result<(), UiAdapterError> {
        self.headless.queue_text_input(event)
    }

    fn queue_text_changed(&self, event: TextChangedEvent) -> Result<(), UiAdapterError> {
        self.headless.queue_text_changed(event)
    }

    // The drawn path paints its own text, so Cut/Copy/Paste can only work if
    // the guest reaches the real OS clipboard. macOS never gets here — its
    // NSTextField owns Cut/Copy/Paste natively — so this lives on the drawn
    // adapters alone. Capability gating (`ui.clipboard:read`/`write`) happens
    // in the runtime before either call is dispatched.
    fn read_clipboard_text(&self) -> Result<String, UiAdapterError> {
        clipboard::read_text()
    }

    fn write_clipboard_text(&self, text: &str) -> Result<(), UiAdapterError> {
        clipboard::write_text(text)
    }

    fn pump_event_loop_once(
        &self,
        window: WindowId,
    ) -> Result<Option<UiEventLoopTick>, UiAdapterError> {
        if winit_native::has_native_window(window).unwrap_or(false) {
            // Only windows the OS asked to redraw get painted; painting on
            // every pump made event checks cost repaints (see the Windows
            // adapter's twin of this block and the K-112 board).
            let mut needs_draw: Vec<WindowId> = Vec::new();
            for (target, event) in winit_native::pump_native_events()? {
                if matches!(
                    event,
                    WinitWindowNativeEvent::RedrawRequested | WinitWindowNativeEvent::Resized(_)
                ) && !needs_draw.contains(&target)
                {
                    needs_draw.push(target);
                }
                self.record_winit_native_event(target, event)?;
            }
            winit_native::redraw_windows(&needs_draw)?;
        }
        Ok(self
            .pump_collected_winit_events(window)?
            .map(|report| UiEventLoopTick {
                window,
                callbacks_handled: report.callbacks_handled,
                snapshot_refreshed: report.snapshot.is_some(),
                redraw_requested: report.redraw_requested,
            }))
    }
}

/// Build the current Linux UI adapter.
pub fn discover_ui_adapter() -> LinuxUiAdapter {
    LinuxUiAdapter::new()
}

/// The sentence a person sees when this machine has no display session.
///
/// Kept here rather than at the call site because two callers need the same
/// words: the CLI prints it when somebody asked for a window outright, and the
/// telemetry classifier matches "no display" to sort the failure (K-100).
pub const NO_DISPLAY_MESSAGE: &str =
    "no display to open a window on -- run with --headless, or from a desktop session";

/// `Some(message)` when neither display server is reachable from here.
///
/// Split from the discovery call so it can be tested without touching the
/// process environment, and so the wording lives in one place.
///
/// Takes the two variables rather than reading them, because a test that sets
/// real environment variables races every other test in the binary.
fn no_display_session(display: Option<&OsStr>, wayland: Option<&OsStr>) -> Option<&'static str> {
    // Set-but-empty is unset. A shell that exports DISPLAY= leaves the
    // variable present with nothing in it, and winit cannot connect to "".
    let usable = |value: Option<&OsStr>| value.is_some_and(|value| !value.is_empty());
    if usable(display) || usable(wayland) {
        return None;
    }
    Some(NO_DISPLAY_MESSAGE)
}

/// Build the opt-in Linux winit prototype UI adapter when it is ready.
///
/// **Asks whether a window is possible, not only whether the code exists.**
/// `native_windows_enabled()` is a compile-time `cfg!(target_os = "linux")`, so
/// it is true on every Linux machine including one with no display at all --
/// which meant this returned an adapter that could never make a window. The
/// caller's headless fallback is written to catch exactly that case and never
/// fired, and the refusal surfaced far later, inside the guest, as a UI error
/// the app discarded: a non-zero exit with nothing printed (K-775).
pub fn discover_winit_prototype_ui_adapter() -> Result<LinuxWinitPrototypeUiAdapter, UiAdapterError>
{
    let adapter = LinuxWinitPrototypeUiAdapter::new();
    if !adapter.native_windows_enabled() {
        return Err(UiAdapterError::Unsupported(
            "Linux winit prototype UI adapter is not enabled yet".to_string(),
        ));
    }
    if let Some(message) = no_display_session(
        std::env::var_os("DISPLAY").as_deref(),
        std::env::var_os("WAYLAND_DISPLAY").as_deref(),
    ) {
        return Err(UiAdapterError::Unsupported(message.to_string()));
    }
    Ok(adapter)
}

/// Resolve locale and timezone for Linux host runs.
pub fn discover_locale(
    locale_override: Option<&str>,
    timezone_override: Option<&str>,
) -> HostLocale {
    HostLocale::from_host(locale_override, timezone_override, system_language)
}

/// The language this computer was set up in. A desktop session exports `LANG`
/// to what it opens; where none does, it is in the file that session reads it
/// from: the person's own, then the system's, then Debian's (K-1589).
fn system_language() -> Option<String> {
    let own = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))
        .map(|dir| dir.join("locale.conf"));
    own.into_iter()
        .chain(["/etc/locale.conf", "/etc/default/locale"].map(Into::into))
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .find_map(|text| language_in_locale_conf(&text))
}

/// Build the Linux host clock surface.
pub fn discover_clock(test_time_millis: Option<u64>) -> HostClock {
    HostClock::new(test_time_millis)
}

/// Sleep through the Linux host adapter path.
pub fn sleep_millis(millis: u32) {
    HostClock::sleep_millis(millis);
}

/// Read from host stdin through the Linux adapter path.
pub fn read_stdin(buf: &mut [u8]) -> std::io::Result<usize> {
    let mut stdin = std::io::stdin();
    std::io::Read::read(&mut stdin, buf)
}

/// Write bytes to host stderr through the Linux adapter path.
pub fn write_stderr(bytes: &[u8]) -> std::io::Result<()> {
    let mut stderr = std::io::stderr();
    std::io::Write::write_all(&mut stderr, bytes)
}

/// Flush host stderr through the Linux adapter path.
pub fn flush_stderr() -> std::io::Result<()> {
    let mut stderr = std::io::stderr();
    std::io::Write::flush(&mut stderr)
}

/// Print a line to host stdout through the Linux adapter path.
pub fn print_stdout_line(msg: &str) {
    println!("{msg}");
}

/// Write bytes to host stdout through the Linux adapter path.
pub fn write_stdout(bytes: &[u8]) -> std::io::Result<()> {
    let mut stdout = std::io::stdout();
    std::io::Write::write_all(&mut stdout, bytes)
}

/// Flush host stdout through the Linux adapter path.
pub fn flush_stdout() -> std::io::Result<()> {
    let mut stdout = std::io::stdout();
    std::io::Write::flush(&mut stdout)
}

/// Open a TCP stream through the Linux adapter path.
pub fn connect_tcp(addr: SocketAddr, timeout: Option<Duration>) -> std::io::Result<TcpStream> {
    match timeout {
        Some(timeout) => TcpStream::connect_timeout(&addr, timeout),
        None => TcpStream::connect(addr),
    }
}

/// Apply read/write timeouts through the Linux adapter path.
pub fn apply_tcp_timeouts(stream: &TcpStream, timeout: Duration) -> std::io::Result<()> {
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))
}

/// Write a full request buffer through the Linux adapter TCP path.
pub fn write_all_tcp(stream: &mut TcpStream, bytes: &[u8]) -> std::io::Result<()> {
    std::io::Write::write_all(stream, bytes)
}

/// Read bytes through the Linux adapter TCP path.
pub fn read_tcp(stream: &mut TcpStream, buf: &mut [u8]) -> std::io::Result<usize> {
    std::io::Read::read(stream, buf)
}

/// Resolve socket addresses through the Linux adapter path.
pub fn resolve_socket_addrs(host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    (host, port).to_socket_addrs().map(Iterator::collect)
}

/// Check blocked-link metadata semantics through the Linux adapter path.
pub fn is_blocked_link_metadata(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Read filesystem metadata through the Linux adapter path.
pub fn stat_path(path: &Path) -> std::io::Result<std::fs::Metadata> {
    std::fs::metadata(path)
}

/// Read a directory iterator through the Linux adapter path.
pub fn read_dir(path: &Path) -> std::io::Result<std::fs::ReadDir> {
    std::fs::read_dir(path)
}

/// Read symlink metadata through the Linux adapter path.
pub fn symlink_metadata(path: &Path) -> std::io::Result<std::fs::Metadata> {
    std::fs::symlink_metadata(path)
}

/// Canonicalize a filesystem path through the Linux adapter path.
pub fn canonicalize_path(path: &Path) -> std::io::Result<std::path::PathBuf> {
    path.canonicalize()
}

/// Open a filesystem path through the Linux adapter path.
pub fn open_path(path: &Path, opts: &mut OpenOptions) -> std::io::Result<std::fs::File> {
    opts.open(path)
}

/// Read from an open file through the Linux adapter path.
pub fn read_file(file: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    std::io::Read::read(file, buf)
}

/// Write to an open file through the Linux adapter path.
pub fn write_file(file: &mut std::fs::File, bytes: &[u8]) -> std::io::Result<usize> {
    std::io::Write::write(file, bytes)
}

/// Seek an open file through the Linux adapter path.
pub fn seek_file(file: &mut std::fs::File, pos: std::io::SeekFrom) -> std::io::Result<u64> {
    std::io::Seek::seek(file, pos)
}

/// Read metadata for an open file through the Linux adapter path.
pub fn file_metadata(file: &std::fs::File) -> std::io::Result<std::fs::Metadata> {
    file.metadata()
}

/// Read a full filesystem path through the Linux adapter path.
pub fn read_path(path: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// Ensure a directory tree exists through the Linux adapter path.
pub fn create_dir_all(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Remove a file through the Linux adapter path.
pub fn remove_file(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

/// Remove an empty directory through the Linux adapter path.
pub fn remove_dir(path: &Path) -> std::io::Result<()> {
    std::fs::remove_dir(path)
}

/// Create a directory through the Linux adapter path.
pub fn create_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir(path)
}

/// Rename a filesystem path through the Linux adapter path.
pub fn rename_path(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

/// Read the current locale through the Linux adapter path.
pub fn current_locale(locale: &HostLocale) -> LocaleId {
    locale.current()
}

/// Read the current timezone through the Linux adapter path.
pub fn timezone(locale: &HostLocale) -> String {
    locale.timezone()
}

/// Format a date through the Linux adapter path.
pub fn format_date(millis: u64, timezone: &str, style: DateStyle, locale: &LocaleId) -> String {
    HostLocale::format_date(millis, timezone, style, locale)
}

/// Format a number through the Linux adapter path.
pub fn format_number(value: f64, style: NumberStyle, locale: &LocaleId) -> String {
    HostLocale::format_number(value, style, locale)
}

/// Apply Linux no-follow-final-symlink open behavior.
pub fn apply_no_follow_final_symlink(opts: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        opts.custom_flags(libc::O_NOFOLLOW);
    }
}

#[cfg(test)]
mod tests {

    /// An app asking for a full-bleed window must not be refused (K-148).
    ///
    /// macOS has honoured this since K-117; Windows had no implementation, so
    /// the trait default refused and every full-bleed app quietly got standard
    /// chrome. Apps ignore the error and carry on, which is why nobody noticed.
    ///
    /// This runs against the headless leg -- there is no native window in a
    /// test -- so what it pins is that the ADAPTER accepts the request rather
    /// than rejecting it as unsupported.
    #[test]
    fn a_full_bleed_request_is_accepted_rather_than_refused() {
        let adapter = discover_ui_adapter();
        let size = WindowSize::new(640, 480).expect("size");
        let id = adapter
            .create_window(WindowOptions::new("Full bleed", size).expect("options"))
            .expect("create window");
        adapter
            .set_full_bleed(id, true)
            .expect("a full-bleed request must be accepted, not refused");
        adapter
            .set_full_bleed(id, false)
            .expect("turning it back off must work too");
    }
    use super::*;

    #[test]
    fn host_family_constant_matches_linux() {
        assert_eq!(HOST_FAMILY, "linux");
    }

    #[test]
    fn locale_discovery_applies_overrides() {
        let locale = discover_locale(Some("en-US"), Some("UTC"));
        assert_eq!(locale.current().bcp47, "en-US");
        assert_eq!(locale.timezone(), "UTC");
    }

    #[test]
    fn clock_discovery_applies_fixed_time_override() {
        let clock = discover_clock(Some(1_777));
        assert_eq!(clock.now_millis().expect("fixed clock"), 1_777);
    }

    #[test]
    fn sleep_hook_accepts_zero_millis() {
        sleep_millis(0);
    }

    #[test]
    fn ui_adapter_smoke_creates_blank_draft_window() {
        let adapter = discover_ui_adapter();
        let size = WindowSize::new(640, 480).expect("size");
        let id = adapter
            .create_window(WindowOptions::new("Krate blank window", size).expect("options"))
            .expect("create window");

        adapter.show_window(id).expect("show");
        adapter.request_redraw(id).expect("redraw");

        let window = adapter.window(id).expect("lookup").expect("window");
        let info = adapter.info();
        let window_adapter: &dyn WindowAdapter = &adapter;
        let window_info = window_adapter.info();
        assert_eq!(info.host_family, HOST_FAMILY);
        assert_eq!(info.backend, "linux-headless-draft");
        assert_eq!(info.window_backend, WindowBackendKind::HeadlessDraft);
        assert_eq!(info.planned_window_backend, WindowBackendKind::Winit);
        assert!(!info.native_windows);
        assert!(!info.native_event_loop);
        assert_eq!(window_info, info);
        assert_eq!(adapter.backend_name(), "linux-headless-draft");
        assert!(!adapter.native_windows_enabled());
        assert_eq!(
            adapter.planned_native_window_backend(),
            WindowBackendKind::Winit
        );
        assert_eq!(window.title, "Krate blank window");
        assert_eq!(window.size, size);
        assert!(window.visible);
        assert_eq!(
            adapter.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::WindowShown(id),
                UiEvent::RedrawRequested(id),
            ]
        );
    }

    #[test]
    fn ui_adapter_can_bind_future_winit_handle_to_window_id() {
        let adapter = discover_ui_adapter();
        let size = WindowSize::new(640, 480).expect("size");
        let id = adapter
            .create_window(WindowOptions::new("Krate native host", size).expect("options"))
            .expect("create window");
        let handle = adapter
            .attach_winit_window_handle(id, 0xB17E)
            .expect("attach winit handle");

        assert_eq!(handle.backend, WindowBackendKind::Winit);
        assert_eq!(handle.raw_handle, 0xB17E);
        assert_eq!(adapter.native_window(id).expect("lookup"), Some(handle));
        assert_eq!(
            adapter.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::NativeWindowAttached {
                    id,
                    backend: WindowBackendKind::Winit,
                },
            ]
        );
    }

    #[test]
    fn winit_prototype_adapter_is_separate_from_default_adapter() {
        let default_adapter = discover_ui_adapter();
        let prototype_adapter = LinuxWinitPrototypeUiAdapter::new();
        let default_info = default_adapter.info();
        let prototype_info = prototype_adapter.info();

        assert_eq!(default_info.backend, "linux-headless-draft");
        assert_eq!(
            default_info.window_backend,
            WindowBackendKind::HeadlessDraft
        );
        assert!(!default_info.native_windows);
        assert!(!default_info.native_event_loop);

        assert_eq!(prototype_info.backend, "linux-winit-prototype");
        if cfg!(target_os = "linux") {
            assert_eq!(prototype_info.window_backend, WindowBackendKind::Winit);
        } else {
            assert_eq!(
                prototype_info.window_backend,
                WindowBackendKind::HeadlessDraft
            );
        }
        assert_eq!(
            prototype_info.planned_window_backend,
            WindowBackendKind::Winit
        );
        assert_eq!(prototype_info.native_windows, cfg!(target_os = "linux"));
        assert_eq!(prototype_info.native_event_loop, cfg!(target_os = "linux"));
        // Discovery now asks whether a window is actually possible, so on
        // Linux the answer depends on this machine: a desktop session gets an
        // adapter, a CI runner or an SSH session gets the no-display refusal.
        // Both are correct, and asserting only the first would make this test
        // pass on a laptop and fail on the runner. Off Linux it is always the
        // refusal, because the prototype is not enabled there at all.
        let discovered = discover_winit_prototype_ui_adapter();
        if cfg!(target_os = "linux")
            && no_display_session(
                std::env::var_os("DISPLAY").as_deref(),
                std::env::var_os("WAYLAND_DISPLAY").as_deref(),
            )
            .is_none()
        {
            assert!(discovered.is_ok());
        } else {
            assert!(matches!(discovered, Err(UiAdapterError::Unsupported(_))));
        }
    }

    #[test]
    fn a_machine_with_neither_display_variable_is_refused_by_name() {
        // The whole point of K-775: this refusal must carry words a person can
        // act on, not just an error kind. Tested through the pure helper so it
        // runs the same on every platform -- the caller is Linux-only, but the
        // decision and the sentence are not.
        let message = no_display_session(None, None).expect("no display means no window");
        assert_eq!(message, NO_DISPLAY_MESSAGE);
        assert!(
            message.contains("--headless"),
            "the refusal must name the flag that works instead: {message}"
        );
        assert!(
            message.contains("no display"),
            "usage::OpenFailure::classify sorts this run by matching \
             \"no display\"; changing the wording silently reclassifies it: {message}"
        );
    }

    #[test]
    fn either_display_variable_alone_is_enough_for_a_window() {
        assert!(no_display_session(Some(OsStr::new(":0")), None).is_none());
        assert!(no_display_session(None, Some(OsStr::new("wayland-0"))).is_none());
        assert!(
            no_display_session(Some(OsStr::new(":0")), Some(OsStr::new("wayland-0"))).is_none()
        );
    }

    #[test]
    fn a_variable_exported_empty_is_not_a_display() {
        // `export DISPLAY=` leaves the name present and the value empty, and
        // winit cannot connect to "". Treating present-as-set would send that
        // machine straight back to the silent failure.
        assert!(no_display_session(Some(OsStr::new("")), Some(OsStr::new(""))).is_some());
        assert!(no_display_session(Some(OsStr::new("")), None).is_some());
        assert!(no_display_session(None, Some(OsStr::new(""))).is_some());
    }

    #[test]
    fn winit_prototype_tracks_session_and_pumps_step() {
        let adapter = LinuxWinitPrototypeUiAdapter::new();
        let size = WindowSize::new(640, 480).expect("size");
        // Allocate the id headless: this test exercises the session and pump
        // plumbing with a fake handle, not real winit window creation (which
        // needs a display server and is covered by the ignored native smoke).
        let id = adapter
            .headless
            .create_window(WindowOptions::new("Krate winit host", size).expect("options"))
            .expect("create window");
        let snapshot =
            WinitWindowSnapshot::new(id, size, false, false, 1.0).expect("initial snapshot");
        let handle = adapter
            .attach_winit_session(id, 0xB17E, snapshot)
            .expect("attach session");
        let resized = WindowSize::new(900, 700).expect("resized");
        let step = WinitWindowEventLoopStep::new().with_callbacks([
            krate_adapter_common::ui::WinitWindowNativeEvent::Focused(true),
            krate_adapter_common::ui::WinitWindowNativeEvent::Resized(resized),
            krate_adapter_common::ui::WinitWindowNativeEvent::RedrawRequested,
        ]);

        let report = adapter
            .pump_winit_event_loop_step(id, &step)
            .expect("pump")
            .expect("session report");

        assert_eq!(handle.backend, WindowBackendKind::Winit);
        assert_eq!(report.callbacks_handled, 3);
        assert_eq!(
            report.snapshot,
            Some(WinitWindowSnapshot::new(id, resized, false, true, 1.0).expect("snapshot"))
        );
        assert!(report.redraw_requested);
        assert_eq!(
            adapter
                .winit_session(id)
                .expect("session")
                .expect("tracked session")
                .last_snapshot()
                .size,
            resized
        );
        assert_eq!(
            adapter.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::NativeWindowAttached {
                    id,
                    backend: WindowBackendKind::Winit,
                },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::Resized { id, size: resized },
                UiEvent::RedrawRequested(id),
            ]
        );

        adapter.close_window(id).expect("close");
        assert!(adapter.winit_session(id).expect("session").is_none());
    }

    /// Real winit window round trip. Needs a display server; run with
    /// `KRATE_WINIT_NATIVE_SMOKE=1 cargo test -p krate-adapter-linux -- --ignored`
    /// (under `xvfb-run` on headless hosts).
    #[test]
    #[ignore = "needs a display server; opt-in native smoke"]
    fn winit_prototype_native_window_smoke() {
        if std::env::var("KRATE_WINIT_NATIVE_SMOKE").as_deref() != Ok("1") {
            eprintln!("skipping: KRATE_WINIT_NATIVE_SMOKE not set");
            return;
        }
        let adapter = LinuxWinitPrototypeUiAdapter::new();
        let size = WindowSize::new(640, 480).expect("size");
        let id = adapter
            .create_window(WindowOptions::new("Krate winit native smoke", size).expect("options"))
            .expect("create native window");
        assert!(winit_native::has_native_window(id).expect("native window tracked"));
        adapter.show_window(id).expect("show native window");
        let tick = adapter
            .pump_event_loop_once(id)
            .expect("pump native events");
        assert!(tick.is_some());
        adapter.close_window(id).expect("close native window");
        assert!(!winit_native::has_native_window(id).unwrap_or(true));
    }

    #[test]
    fn winit_prototype_collects_callbacks_for_event_loop_pump() {
        let adapter = LinuxWinitPrototypeUiAdapter::new();
        let size = WindowSize::new(640, 480).expect("size");
        let id = adapter
            .headless
            .create_window(WindowOptions::new("Krate winit collected", size).expect("options"))
            .expect("create window");
        let snapshot =
            WinitWindowSnapshot::new(id, size, false, false, 1.0).expect("initial snapshot");
        adapter
            .attach_winit_session(id, 0xC011EC7, snapshot)
            .expect("attach session");
        let resized = WindowSize::new(1000, 720).expect("resized");

        assert_eq!(
            adapter.pending_winit_callbacks(id).expect("pending"),
            Some(0)
        );
        assert!(adapter
            .record_winit_native_event(id, WinitWindowNativeEvent::Focused(true))
            .expect("record focus"));
        assert!(adapter
            .record_winit_native_event(id, WinitWindowNativeEvent::Resized(resized))
            .expect("record resize"));
        assert!(adapter
            .record_winit_native_event(id, WinitWindowNativeEvent::RedrawRequested)
            .expect("record redraw"));
        assert_eq!(
            adapter.pending_winit_callbacks(id).expect("pending"),
            Some(3)
        );

        let tick = adapter
            .pump_event_loop_once(id)
            .expect("pump")
            .expect("native tick");

        assert_eq!(tick.window, id);
        assert_eq!(tick.callbacks_handled, 3);
        assert!(tick.snapshot_refreshed);
        assert!(tick.redraw_requested);
        assert_eq!(
            adapter.pending_winit_callbacks(id).expect("pending"),
            Some(0)
        );
        assert_eq!(
            adapter.drain_events().expect("events"),
            vec![
                UiEvent::WindowCreated(id),
                UiEvent::NativeWindowAttached {
                    id,
                    backend: WindowBackendKind::Winit,
                },
                UiEvent::WindowFocused { id, focused: true },
                UiEvent::Resized { id, size: resized },
                UiEvent::RedrawRequested(id),
            ]
        );

        adapter.close_window(id).expect("close");
        assert_eq!(adapter.pending_winit_callbacks(id).expect("pending"), None);
        assert!(!adapter
            .record_winit_native_event(id, WinitWindowNativeEvent::RedrawRequested)
            .expect("closed session"));
    }

    #[test]
    fn read_stdin_hook_is_available() {
        let hook: fn(&mut [u8]) -> std::io::Result<usize> = read_stdin;
        let _ = hook;
    }

    #[test]
    fn write_stderr_hook_is_available() {
        let hook: fn(&[u8]) -> std::io::Result<()> = write_stderr;
        let _ = hook;
    }

    #[test]
    fn flush_stderr_hook_is_available() {
        let hook: fn() -> std::io::Result<()> = flush_stderr;
        let _ = hook;
    }

    #[test]
    fn print_stdout_line_hook_is_available() {
        let hook: fn(&str) = print_stdout_line;
        let _ = hook;
    }

    #[test]
    fn write_stdout_hook_is_available() {
        let hook: fn(&[u8]) -> std::io::Result<()> = write_stdout;
        let _ = hook;
    }

    #[test]
    fn flush_stdout_hook_is_available() {
        let hook: fn() -> std::io::Result<()> = flush_stdout;
        let _ = hook;
    }

    #[test]
    fn connect_tcp_hook_is_available() {
        let hook: fn(SocketAddr, Option<Duration>) -> std::io::Result<TcpStream> = connect_tcp;
        let _ = hook;
    }

    #[test]
    fn apply_tcp_timeouts_hook_is_available() {
        let hook: fn(&TcpStream, Duration) -> std::io::Result<()> = apply_tcp_timeouts;
        let _ = hook;
    }

    #[test]
    fn write_all_tcp_hook_is_available() {
        let hook: fn(&mut TcpStream, &[u8]) -> std::io::Result<()> = write_all_tcp;
        let _ = hook;
    }

    #[test]
    fn read_tcp_hook_is_available() {
        let hook: fn(&mut TcpStream, &mut [u8]) -> std::io::Result<usize> = read_tcp;
        let _ = hook;
    }

    #[test]
    fn resolve_socket_addrs_hook_is_available() {
        let hook: fn(&str, u16) -> std::io::Result<Vec<SocketAddr>> = resolve_socket_addrs;
        let _ = hook;
    }

    #[test]
    fn blocked_link_metadata_hook_is_available() {
        let hook: fn(&std::fs::Metadata) -> bool = is_blocked_link_metadata;
        let _ = hook;
    }

    #[test]
    fn stat_path_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<std::fs::Metadata> = stat_path;
        let _ = hook;
    }

    #[test]
    fn read_dir_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<std::fs::ReadDir> = read_dir;
        let _ = hook;
    }

    #[test]
    fn symlink_metadata_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<std::fs::Metadata> = symlink_metadata;
        let _ = hook;
    }

    #[test]
    fn canonicalize_path_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<std::path::PathBuf> = canonicalize_path;
        let _ = hook;
    }

    #[test]
    fn open_path_hook_is_available() {
        let hook: fn(&Path, &mut OpenOptions) -> std::io::Result<std::fs::File> = open_path;
        let _ = hook;
    }

    #[test]
    fn read_path_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<Vec<u8>> = read_path;
        let _ = hook;
    }

    #[test]
    fn read_file_hook_is_available() {
        let hook: fn(&mut std::fs::File, &mut [u8]) -> std::io::Result<usize> = read_file;
        let _ = hook;
    }

    #[test]
    fn write_file_hook_is_available() {
        let hook: fn(&mut std::fs::File, &[u8]) -> std::io::Result<usize> = write_file;
        let _ = hook;
    }

    #[test]
    fn seek_file_hook_is_available() {
        let hook: fn(&mut std::fs::File, std::io::SeekFrom) -> std::io::Result<u64> = seek_file;
        let _ = hook;
    }

    #[test]
    fn file_metadata_hook_is_available() {
        let hook: fn(&std::fs::File) -> std::io::Result<std::fs::Metadata> = file_metadata;
        let _ = hook;
    }

    #[test]
    fn create_dir_all_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<()> = create_dir_all;
        let _ = hook;
    }

    #[test]
    fn remove_file_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<()> = remove_file;
        let _ = hook;
    }

    #[test]
    fn remove_dir_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<()> = remove_dir;
        let _ = hook;
    }

    #[test]
    fn create_dir_hook_is_available() {
        let hook: fn(&Path) -> std::io::Result<()> = create_dir;
        let _ = hook;
    }

    #[test]
    fn rename_path_hook_is_available() {
        let hook: fn(&Path, &Path) -> std::io::Result<()> = rename_path;
        let _ = hook;
    }

    #[test]
    fn locale_format_helpers_return_stable_values() {
        let locale = discover_locale(Some("en-US"), Some("UTC"));
        let current = current_locale(&locale);
        let tz = timezone(&locale);
        let date = format_date(1_234, &tz, DateStyle::Medium, &current);
        let number = format_number(42.5, NumberStyle::Decimal, &current);

        assert_eq!(current.bcp47, "en-US");
        assert_eq!(tz, "UTC");
        assert_eq!(date, "1970-01-01 00:00");
        assert_eq!(number, "42.5");
    }

    #[test]
    fn no_follow_hook_accepts_open_options() {
        let mut opts = OpenOptions::new();
        apply_no_follow_final_symlink(&mut opts);
    }
}

#[cfg(test)]
mod headless_clipboard_tests {
    use super::*;

    /// A headless run keeps its clipboard in process: what a check task's
    /// paste step puts there is what the app's paste reads back. Without it
    /// the step was "not implemented by this UI adapter" and check-app's
    /// paste tasks failed on every Ubuntu runner.
    #[test]
    fn a_headless_run_has_a_clipboard_of_its_own() {
        let adapter = LinuxUiAdapter::new();
        adapter.write_clipboard_text("2027-03-09").expect("write");
        assert_eq!(adapter.read_clipboard_text().expect("read"), "2027-03-09");
    }
}
