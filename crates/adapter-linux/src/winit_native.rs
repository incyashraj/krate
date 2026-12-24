//! Real winit windowing for the Linux prototype adapter.
//!
//! The event loop is owned thread-locally and pumped non-blockingly with
//! `pump_app_events`, mirroring how the macOS crate owns its AppKit sessions.
//! Window creation is queued and performed inside the pump (winit only hands
//! out `ActiveEventLoop` inside callbacks), and native `WindowEvent`s are
//! mapped into the shared [`WinitWindowNativeEvent`] shape that the existing
//! collector and event-loop pump already drain.
//!
//! Creating the event loop requires a display server (X11 or Wayland).
//! Headless hosts — CI without `xvfb-run` — get a clean `Unsupported` error
//! at first use; everything stays compiled and unit-testable everywhere.

#[cfg(any(target_os = "linux", feature = "dev-anyos"))]
pub use real::*;

#[cfg(not(any(target_os = "linux", feature = "dev-anyos")))]
pub use stub::*;

#[cfg(any(target_os = "linux", feature = "dev-anyos"))]
use krate_adapter_common::ui::Modifiers;
use krate_adapter_common::ui::{
    RawKeySample, RawPointerSample, RawWheelSample, UiAdapterError, WidgetPlacement, WindowId,
    WindowSize, WinitWindowNativeEvent, WinitWindowSnapshot,
};

/// Native events paired with the Krate window they belong to.
pub type CollectedNativeEvents = Vec<(WindowId, WinitWindowNativeEvent)>;

// dev-anyos: the real path compiles on the dev Mac too, so this module is
// judged before CI rather than by users. Same reasoning, same shape as the
// Windows twin.
#[cfg(any(target_os = "linux", feature = "dev-anyos"))]
mod real {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::time::Duration;

    use std::num::NonZeroU32;
    use std::sync::Arc;

    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    use winit::window::{Window, WindowAttributes, WindowId as NativeWindowId};

    type DrawSurface = softbuffer::Surface<Arc<Window>, Arc<Window>>;

    thread_local! {
        static WINIT_HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    }

    struct Host {
        event_loop: EventLoop<()>,
        app: PumpApp,
    }

    /// Whether the event loop has been created on this thread.
    ///
    /// Query and pump paths must never lazily create the loop: winit
    /// panics off the main thread, and an uninitialized host simply means
    /// no native windows exist yet.
    fn host_initialized() -> bool {
        WINIT_HOST.with(|slot| slot.borrow().is_some())
    }

    #[derive(Default)]
    struct PumpApp {
        pending_creates: Vec<PendingCreate>,
        windows: BTreeMap<NativeWindowId, TrackedWindow>,
        events: CollectedNativeEvents,
        cursor: BTreeMap<NativeWindowId, (f32, f32)>,
        /// Each window's pointer for apps that ask (IC-909), by Krate id.
        pointers: BTreeMap<u64, krate_adapter_common::ui::PointerTracker>,
        /// Every finger on each window (touch-screen laptops), by Krate id.
        fingers: BTreeMap<u64, krate_adapter_common::ui::FingerTracker>,
        pointer_samples: Vec<RawPointerSample>,
        key_samples: Vec<RawKeySample>,
        /// The word an input method is composing, by Krate window (IC-1020).
        composing: std::collections::BTreeMap<u64, krate_adapter_common::composition::Composing>,
        wheel_samples: Vec<RawWheelSample>,
        modifiers: Modifiers,
    }

    struct PendingCreate {
        krate: WindowId,
        title: String,
        size: WindowSize,
        /// Above every other window (K-1358).
        on_top: bool,
    }

    struct TrackedWindow {
        krate: WindowId,
        window: Arc<Window>,
        surface: Option<DrawSurface>,
        /// The GPU presenter for this window, once it initialized.
        gpu: Option<GpuPresent>,
        /// GPU init or a present failed once: CPU for the life of the
        /// window. The fallback is the contract; flapping is not.
        gpu_dead: bool,
        /// When the most recent user input arrived (S3 latency).
        last_input: Option<std::time::Instant>,
        placements: Vec<WidgetPlacement>,
        hovered: Option<krate_adapter_common::ui::WidgetId>,
        pressed_widget: Option<krate_adapter_common::ui::WidgetId>,
        /// Full-bleed took the title bar away; the adapter owes this window
        /// its own close and minimize controls (K-168).
        undecorated: bool,
        /// The overlay sprite, cached per pixel density (key: density x100).
        overlay_cache: Option<(u32, Vec<u8>, u32, u32)>,
        /// Where the drag band was pressed, if a press is in flight. The drag
        /// starts on the first MOVE from here, never on the press itself --
        /// starting on press ate the second click of a double-press, so
        /// maximize could never fire.
        band_press_at: Option<(f32, f32)>,
        /// When the band was last clicked (press and release, no drag), for
        /// double-click maximize.
        last_band_click: Option<std::time::Instant>,
    }

    impl TrackedWindow {
        /// The overlay sprite at a pixel density, rasterized on first use.
        fn overlay_sprite(&mut self, px_per_logical: f32) -> (&[u8], u32, u32) {
            let key = (px_per_logical * 100.0).round() as u32;
            if self.overlay_cache.as_ref().map(|(k, ..)| *k) != Some(key) {
                let (rgba, w, h) = krate_adapter_common::overlay::sprite(px_per_logical);
                self.overlay_cache = Some((key, rgba, w, h));
            }
            let (_, rgba, w, h) = self.overlay_cache.as_ref().expect("cached above");
            (rgba, *w, *h)
        }
    }

    /// The shared windowed presenter, wrapped with what only the adapter
    /// knows: the winit window's size, scale, and last-input moment. One
    /// implementation lives in presenter-gpu; this and the Windows twin are
    /// wrappers that cannot drift from it.
    pub struct GpuPresent {
        inner: krate_presenter_gpu::WindowPresenter,
    }

    impl GpuPresent {
        pub fn new(window: Arc<Window>) -> Result<Self, String> {
            Ok(Self {
                inner: krate_presenter_gpu::WindowPresenter::new(window)?,
            })
        }

        pub fn render(
            &mut self,
            window: &Window,
            placements: &[WidgetPlacement],
            interaction: krate_adapter_common::painter::PaintInteraction,
            input_at: Option<std::time::Instant>,
            overlay_controls: bool,
        ) -> Result<(), String> {
            let size = window.inner_size();
            window.pre_present_notify();
            self.inner.render(
                size.width,
                size.height,
                window.scale_factor() as f32,
                placements,
                interaction,
                input_at,
                overlay_controls,
            )
        }
    }

    /// Normalize a winit logical key into the portable key-name shape.
    /// Characters map to themselves; a curated set of named keys map to
    /// stable names; everything else (bare modifiers, media keys) is
    /// dropped for now.
    fn key_name(key: &winit::keyboard::Key) -> Option<String> {
        use winit::keyboard::{Key, NamedKey};
        match key {
            // winit reports the spacebar as a literal " " character, not
            // NamedKey::Space; without this an app never matches
            // key_held("Space"). Same fix as the Windows adapter.
            Key::Character(text) if text.as_str() == " " => Some("Space".to_string()),
            Key::Character(text) => Some(text.to_string()),
            Key::Named(named) => {
                let name = match named {
                    NamedKey::Enter => "Enter",
                    NamedKey::Space => "Space",
                    NamedKey::Backspace => "Backspace",
                    NamedKey::Delete => "Delete",
                    NamedKey::Tab => "Tab",
                    NamedKey::Escape => "Escape",
                    NamedKey::ArrowLeft => "ArrowLeft",
                    NamedKey::ArrowRight => "ArrowRight",
                    NamedKey::ArrowUp => "ArrowUp",
                    NamedKey::ArrowDown => "ArrowDown",
                    NamedKey::Home => "Home",
                    NamedKey::End => "End",
                    NamedKey::PageUp => "PageUp",
                    NamedKey::PageDown => "PageDown",
                    // Modifiers and function keys, as keys a game binds:
                    // crouch on Control, walk on Shift, quick-save on F5.
                    NamedKey::Shift => "Shift",
                    NamedKey::Control => "Control",
                    NamedKey::Alt => "Alt",
                    NamedKey::Super => "Meta",
                    NamedKey::F1 => "F1",
                    NamedKey::F2 => "F2",
                    NamedKey::F3 => "F3",
                    NamedKey::F4 => "F4",
                    NamedKey::F5 => "F5",
                    NamedKey::F6 => "F6",
                    NamedKey::F7 => "F7",
                    NamedKey::F8 => "F8",
                    NamedKey::F9 => "F9",
                    NamedKey::F10 => "F10",
                    NamedKey::F11 => "F11",
                    NamedKey::F12 => "F12",
                    _ => return None,
                };
                Some(name.to_string())
            }
            _ => None,
        }
    }

    impl PumpApp {
        fn drain_pending_creates(&mut self, event_loop: &ActiveEventLoop) {
            for pending in self.pending_creates.drain(..) {
                #[allow(unused_mut)]
                let mut attributes = WindowAttributes::default()
                    .with_title(pending.title.clone())
                    // LOGICAL -- the same load-bearing unit decision the
                    // Windows adapter got in v0.1.25, which this twin missed:
                    // the app speaks logical units and the painter multiplies
                    // by scale, so a physical-sized window on a fractional
                    // desktop clipped the bottom of every app.
                    .with_inner_size(winit::dpi::LogicalSize::new(
                        f64::from(pending.size.width),
                        f64::from(pending.size.height),
                    ))
                    // Visible on creation, matching macOS. See the same note in
                    // the Windows adapter: hidden-until-shown assumed every app
                    // calls `window.show`, and none of the samples do. A user
                    // ran a 3D app on Windows and saw a frame count print with
                    // no window; Linux had the identical bug.
                    .with_visible(true);
                // The app's own identity on the desktop: WM_CLASS carries the
                // app name (task switchers and docks group and label by it),
                // and the window icon comes from the bundle's icon.png when
                // the engine exported one.
                #[cfg(target_os = "linux")]
                {
                    use winit::platform::x11::WindowAttributesExtX11;
                    attributes = attributes.with_name(&pending.title, &pending.title);
                }
                if let Some(icon) = window_icon_from_env() {
                    attributes = attributes.with_window_icon(Some(icon));
                }
                if pending.on_top {
                    attributes =
                        attributes.with_window_level(winit::window::WindowLevel::AlwaysOnTop);
                }
                if let Ok(window) = event_loop.create_window(attributes) {
                    // A window bigger than the screen can be created without
                    // complaint -- on Windows a 1280x840-logical request at
                    // 150% scaling produced a window whose bottom hung below
                    // a 1080p monitor (K-167), and a bare window manager
                    // here can be just as permissive. Constrain to the
                    // current monitor less a conservative allowance for
                    // decorations and panels, then tell the app what
                    // actually exists through the same Resized event a drag
                    // produces -- it already knows how to relayout.
                    let scale = window.scale_factor();
                    if let Some(monitor) = window.current_monitor() {
                        let monitor_size = monitor.size();
                        let (max_w, max_h) = (
                            ((f64::from(monitor_size.width) / scale) - 16.0).max(320.0),
                            ((f64::from(monitor_size.height) / scale) - 96.0).max(240.0),
                        );
                        let inner = window.inner_size();
                        let (cur_w, cur_h) = (
                            f64::from(inner.width) / scale,
                            f64::from(inner.height) / scale,
                        );
                        if cur_w > max_w || cur_h > max_h {
                            let _ = window.request_inner_size(winit::dpi::LogicalSize::new(
                                cur_w.min(max_w),
                                cur_h.min(max_h),
                            ));
                            window.set_outer_position(winit::dpi::LogicalPosition::new(16.0, 16.0));
                        }
                    }
                    let actual = window.inner_size();
                    let (lw, lh) = (
                        (f64::from(actual.width) / scale).round() as u32,
                        (f64::from(actual.height) / scale).round() as u32,
                    );
                    if (lw, lh) != (pending.size.width, pending.size.height) {
                        if let Ok(size) = WindowSize::new(lw.max(1), lh.max(1)) {
                            self.events
                                .push((pending.krate, WinitWindowNativeEvent::Resized(size)));
                        }
                    }
                    self.windows.insert(
                        window.id(),
                        TrackedWindow {
                            krate: pending.krate,
                            window: Arc::new(window),
                            surface: None,
                            gpu: None,
                            gpu_dead: false,
                            last_input: None,
                            placements: Vec::new(),
                            hovered: None,
                            pressed_widget: None,
                            undecorated: false,
                            overlay_cache: None,
                            band_press_at: None,
                            last_band_click: None,
                        },
                    );
                }
            }
        }

        fn krate_id(&self, native: NativeWindowId) -> Option<WindowId> {
            self.windows.get(&native).map(|tracked| tracked.krate)
        }
    }

    impl PumpApp {
        /// Feed a window's pointer tracker from its events (IC-909): every
        /// button, every move, leaving, focus loss, and Escape giving a held
        /// pointer back.
        fn track_pointer(&mut self, native: NativeWindowId, krate: WindowId, event: &WindowEvent) {
            use krate_adapter_common::ui::PointerButton;
            let scale = self
                .windows
                .get(&native)
                .map(|tracked| tracked.window.scale_factor())
                .unwrap_or(1.0);
            let mut release = false;
            {
                let tracker = self.pointers.entry(krate.get()).or_default();
                match event {
                    WindowEvent::CursorMoved { position, .. } => {
                        tracker.moved_to((position.x / scale) as f32, (position.y / scale) as f32);
                    }
                    WindowEvent::CursorLeft { .. } => tracker.left(),
                    WindowEvent::MouseInput { state, button, .. } => {
                        let button = match button {
                            winit::event::MouseButton::Left => PointerButton::Primary,
                            winit::event::MouseButton::Right => PointerButton::Secondary,
                            winit::event::MouseButton::Middle => PointerButton::Middle,
                            _ => PointerButton::Other,
                        };
                        tracker.button(button, *state == winit::event::ElementState::Pressed);
                    }
                    WindowEvent::Focused(false) => {
                        release = tracker.captured;
                        tracker.focus_lost();
                        self.fingers.remove(&krate.get());
                    }
                    WindowEvent::Touch(touch) => {
                        let fingers = self.fingers.entry(krate.get()).or_default();
                        match touch.phase {
                            winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => {
                                fingers.touch(
                                    touch.id,
                                    (touch.location.x / scale) as f32,
                                    (touch.location.y / scale) as f32,
                                );
                            }
                            _ => {
                                fingers.lift(touch.id);
                            }
                        }
                    }
                    WindowEvent::KeyboardInput { event, .. }
                        if event.state == winit::event::ElementState::Pressed
                            && event.logical_key
                                == winit::keyboard::Key::Named(
                                    winit::keyboard::NamedKey::Escape,
                                )
                            && tracker.captured =>
                    {
                        tracker.captured = false;
                        release = true;
                    }
                    _ => {}
                }
            }
            if release {
                if let Some(tracked) = self.windows.get(&native) {
                    let _ = tracked
                        .window
                        .set_cursor_grab(winit::window::CursorGrabMode::None);
                    tracked.window.set_cursor_visible(true);
                }
            }
        }

        /// Hold or let go of the pointer in a window. Locked where the system
        /// offers it, confined to the window where it does not; either way
        /// the mouse's own motion arrives through `device_event`.
        fn set_pointer_capture(
            &mut self,
            krate: WindowId,
            capture: bool,
        ) -> Result<(), UiAdapterError> {
            let Some(tracked) = self.windows.values().find(|tracked| tracked.krate == krate) else {
                return if capture {
                    Err(UiAdapterError::Unsupported(
                        "this window has no pointer to hold (it is not on screen)".to_string(),
                    ))
                } else {
                    Ok(())
                };
            };
            let window = tracked.window.clone();
            let tracker = self.pointers.entry(krate.get()).or_default();
            if !capture {
                if std::mem::replace(&mut tracker.captured, false) {
                    let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
                    window.set_cursor_visible(true);
                }
                return Ok(());
            }
            if !window.has_focus() {
                return Err(UiAdapterError::Unsupported(
                    "the pointer can be held only while the window has focus".to_string(),
                ));
            }
            if !tracker.captured {
                window
                    .set_cursor_grab(winit::window::CursorGrabMode::Locked)
                    .or_else(|_| window.set_cursor_grab(winit::window::CursorGrabMode::Confined))
                    .map_err(|err| {
                        UiAdapterError::Unsupported(format!("the pointer could not be held: {err}"))
                    })?;
                window.set_cursor_visible(false);
                tracker.captured = true;
                tracker.motion = (0.0, 0.0);
            }
            Ok(())
        }
    }

    impl ApplicationHandler for PumpApp {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.drain_pending_creates(event_loop);
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.drain_pending_creates(event_loop);
        }

        /// The mouse's own motion, which keeps coming when the cursor is held
        /// at the window's edge -- what a captured pointer turns a view with
        /// (IC-909). Counted only for windows that hold the pointer.
        fn device_event(
            &mut self,
            _event_loop: &ActiveEventLoop,
            _device: winit::event::DeviceId,
            event: winit::event::DeviceEvent,
        ) {
            if let winit::event::DeviceEvent::MouseMotion { delta } = event {
                for tracker in self.pointers.values_mut() {
                    tracker.moved_by(delta.0 as f32, delta.1 as f32);
                }
            }
        }

        fn window_event(
            &mut self,
            _event_loop: &ActiveEventLoop,
            native: NativeWindowId,
            event: WindowEvent,
        ) {
            // Stamp real user input on arrival; the presenter reports
            // input-to-present from this.
            if matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            ) {
                if let Some(tracked) = self.windows.get_mut(&native) {
                    tracked.last_input = Some(std::time::Instant::now());
                }
            }
            let Some(krate) = self.krate_id(native) else {
                return;
            };
            self.track_pointer(native, krate, &event);
            let mapped = match event {
                WindowEvent::CloseRequested => Some(WinitWindowNativeEvent::CloseRequested),
                // A drop IS the permission, the same way a click on the
                // open-file dialog is: somebody dragged this here on purpose.
                // The path goes no further than the runtime, which mints a
                // token for it (K-175).
                WindowEvent::DroppedFile(path) => {
                    Some(WinitWindowNativeEvent::FileDropped(path.clone()))
                }
                // A hover reveals nothing about the file. It exists so an app
                // can show a drop target, and that is all it can do.
                WindowEvent::HoveredFile(_) => Some(WinitWindowNativeEvent::FileHovering(true)),
                WindowEvent::HoveredFileCancelled => {
                    Some(WinitWindowNativeEvent::FileHovering(false))
                }
                WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                    // Logical to the app, like every pointer coordinate; the
                    // painter is the single place logical becomes physical.
                    let scale = self
                        .windows
                        .get(&native)
                        .map(|tracked| tracked.window.scale_factor())
                        .unwrap_or(1.0);
                    let (w, h) = (
                        (f64::from(size.width) / scale).round() as u32,
                        (f64::from(size.height) / scale).round() as u32,
                    );
                    // The creation-time clamp is not enough: winit's DPI
                    // settling re-applies sizes after creation, and one such
                    // pass regrew the founder's chess window past the right
                    // edge of the screen. The rule is the window's, not the
                    // moment's -- any resize that exceeds the monitor gets
                    // pulled back (guarded by the 1-unit slack so the
                    // re-request cannot ping-pong).
                    if let Some(tracked) = self.windows.get(&native) {
                        // A maximized (or fullscreen) window is the OS's own
                        // geometry and always fits the work area; clamping it
                        // UNDID every maximize one resize later -- the trace
                        // showed set_maximized land at 1920x1008 and this
                        // block immediately shove it back to 1896x936.
                        if tracked.window.is_maximized() || tracked.window.fullscreen().is_some() {
                            // Nothing to do; the size is the OS's answer.
                        } else if let Some(monitor) = tracked.window.current_monitor() {
                            let m = monitor.size();
                            let max_w = ((f64::from(m.width) / scale) - 16.0).max(320.0);
                            let max_h = ((f64::from(m.height) / scale) - 96.0).max(240.0);
                            if f64::from(w) > max_w + 1.0 || f64::from(h) > max_h + 1.0 {
                                let _ = tracked.window.request_inner_size(
                                    winit::dpi::LogicalSize::new(
                                        f64::from(w).min(max_w),
                                        f64::from(h).min(max_h),
                                    ),
                                );
                            }
                        }
                    }
                    WindowSize::new(w.max(1), h.max(1))
                        .ok()
                        .map(WinitWindowNativeEvent::Resized)
                }
                WindowEvent::Focused(focused) => Some(WinitWindowNativeEvent::Focused(focused)),
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    Some(WinitWindowNativeEvent::ScaleChanged(scale_factor as f32))
                }
                WindowEvent::RedrawRequested => Some(WinitWindowNativeEvent::RedrawRequested),
                WindowEvent::CursorMoved { position, .. } => {
                    let scale = self
                        .windows
                        .get(&native)
                        .map(|tracked| tracked.window.scale_factor())
                        .unwrap_or(1.0);
                    let (x, y) = ((position.x / scale) as f32, (position.y / scale) as f32);
                    self.cursor.insert(native, (x, y));
                    if let Some(tracked) = self.windows.get_mut(&native) {
                        // An armed drag-band press that actually moves is a
                        // drag: hand the window to the OS (K-170).
                        if let Some((px, py)) = tracked.band_press_at {
                            if (x - px).abs() > 3.0 || (y - py).abs() > 3.0 {
                                tracked.band_press_at = None;
                                tracked.last_band_click = None;
                                let _ = tracked.window.drag_window();
                            }
                        }
                        let hovered = krate_adapter_common::painter::topmost_interactive_at(
                            &tracked.placements,
                            x,
                            y,
                        );
                        if hovered != tracked.hovered {
                            tracked.hovered = hovered;
                            draw_placements(tracked);
                        }
                    }
                    None
                }
                WindowEvent::MouseInput {
                    state,
                    button: winit::event::MouseButton::Left,
                    ..
                } => {
                    if let Some((x, y)) = self.cursor.get(&native).copied() {
                        let pressed = state == winit::event::ElementState::Pressed;
                        // The overlay controls eat their clicks before the
                        // app can see them (K-168): a press in the cluster is
                        // ours, and the release is the action.
                        if let Some(tracked) = self.windows.get(&native) {
                            if tracked.undecorated {
                                let scale = tracked.window.scale_factor();
                                let lw =
                                    (f64::from(tracked.window.inner_size().width) / scale) as f32;
                                if let Some(control) = krate_adapter_common::overlay::hit(lw, x, y)
                                {
                                    if !pressed {
                                        match control {
                                            krate_adapter_common::overlay::ControlHit::Close => {
                                                self.events.push((
                                                    krate,
                                                    WinitWindowNativeEvent::CloseRequested,
                                                ));
                                            }
                                            krate_adapter_common::overlay::ControlHit::Minimize => {
                                                tracked.window.set_minimized(true);
                                            }
                                        }
                                    }
                                    return;
                                }
                            }
                        }
                        // The drag band (K-170): an undecorated window has no
                        // title bar to grab, so its top strip IS the title
                        // bar. A press only ARMS it; the drag starts on the
                        // first cursor movement (see CursorMoved), because
                        // starting on the press ate the second click of every
                        // double-press and maximize could never fire. A
                        // press-and-release with no movement is a click, and
                        // two clicks inside 400ms toggle maximize -- the same
                        // contract a real title bar honours. The overlay
                        // cluster already returned above; a consumed press
                        // swallows its own release so the app never sees
                        // half a click.
                        if let Some(tracked) = self.windows.get_mut(&native) {
                            if tracked.undecorated {
                                if pressed && y < krate_adapter_common::overlay::DRAG_BAND_H {
                                    tracked.band_press_at = Some((x, y));
                                    return;
                                }
                                if !pressed && tracked.band_press_at.take().is_some() {
                                    let now = std::time::Instant::now();
                                    let double = tracked.last_band_click.take().is_some_and(|t| {
                                        now.duration_since(t)
                                            < std::time::Duration::from_millis(400)
                                    });
                                    if std::env::var_os("KRATE_EVENT_TRACE").is_some() {
                                        eprintln!(
                                            "krate-band: click double={double} maximized={}",
                                            tracked.window.is_maximized()
                                        );
                                    }
                                    if double {
                                        let maxed = tracked.window.is_maximized();
                                        tracked.window.set_maximized(!maxed);
                                    } else {
                                        tracked.last_band_click = Some(now);
                                    }
                                    return;
                                }
                            }
                        }
                        self.pointer_samples.push(RawPointerSample {
                            window: krate,
                            x,
                            y,
                            pressed,
                        });
                        if let Some(tracked) = self.windows.get_mut(&native) {
                            let pressed_widget = if pressed { tracked.hovered } else { None };
                            if pressed_widget != tracked.pressed_widget {
                                tracked.pressed_widget = pressed_widget;
                                draw_placements(tracked);
                            }
                        }
                    }
                    None
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    if let Some((x, y)) = self.cursor.get(&native).copied() {
                        // Line deltas scale to ~20 logical px per notch;
                        // pixel deltas divide by the window scale factor.
                        // Winit's positive y scrolls content up and positive x
                        // scrolls it right; ours are positive-down and
                        // positive-right, so both are negated.
                        let (dx, dy) = match delta {
                            winit::event::MouseScrollDelta::LineDelta(columns, lines) => {
                                (-columns * 20.0, -lines * 20.0)
                            }
                            winit::event::MouseScrollDelta::PixelDelta(pos) => {
                                let scale = self
                                    .windows
                                    .get(&native)
                                    .map(|tracked| tracked.window.scale_factor())
                                    .unwrap_or(1.0);
                                (-(pos.x / scale) as f32, -(pos.y / scale) as f32)
                            }
                        };
                        if dx.abs() > f32::EPSILON || dy.abs() > f32::EPSILON {
                            self.wheel_samples.push(RawWheelSample {
                                window: krate,
                                x,
                                y,
                                dx,
                                dy,
                                modifiers: self.modifiers,
                            });
                        }
                    }
                    None
                }
                WindowEvent::ModifiersChanged(state) => {
                    let state = state.state();
                    self.modifiers = Modifiers {
                        shift: state.shift_key(),
                        control: state.control_key(),
                        alt: state.alt_key(),
                        meta: state.super_key(),
                    };
                    None
                }
                WindowEvent::Ime(ime) => {
                    take_ime(&mut self.composing, &mut self.key_samples, krate, ime);
                    None
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    let pressed = event.state == winit::event::ElementState::Pressed;
                    let kept = pressed && key_is_the_words(&self.composing, krate);
                    if let Some(key) = key_name(&event.logical_key).filter(|_| !kept) {
                        // Text comes from the platform's layout processing;
                        // only presses produce it, and control characters
                        // (Enter, Backspace) travel as key names instead.
                        let text = if pressed {
                            event
                                .text
                                .as_ref()
                                .map(|text| text.to_string())
                                .filter(|text| {
                                    !text.is_empty() && !text.chars().any(char::is_control)
                                })
                        } else {
                            None
                        };
                        self.key_samples.push(RawKeySample {
                            window: krate,
                            key,
                            pressed,
                            modifiers: self.modifiers,
                            text,
                        });
                    }
                    None
                }
                _ => None,
            };
            if let Some(event) = mapped {
                self.events.push((krate, event));
            }
        }
    }

    /// The window icon the engine exported for this run, if any.
    ///
    /// The engine writes the bundle's icon.png to a temp file and points
    /// KRATE_WINDOW_ICON at it; a missing or undecodable file simply means
    /// the default icon, never a failure.
    fn window_icon_from_env() -> Option<winit::window::Icon> {
        let path = std::env::var_os("KRATE_WINDOW_ICON")?;
        let file = std::fs::File::open(path).ok()?;
        let decoder = png::Decoder::new(std::io::BufReader::new(file));
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        if info.color_type != png::ColorType::Rgba {
            return None;
        }
        buf.truncate((info.width * info.height * 4) as usize);
        winit::window::Icon::from_rgba(buf, info.width, info.height).ok()
    }

    fn draw_placements(tracked: &mut TrackedWindow) {
        // GPU first, vsync-paced; KRATE_CPU_PRESENT=1 forces the CPU painter;
        // any GPU failure retires the path for this window.
        if !tracked.gpu_dead && std::env::var_os("KRATE_CPU_PRESENT").is_none() {
            if tracked.gpu.is_none() {
                match GpuPresent::new(tracked.window.clone()) {
                    Ok(gpu) => tracked.gpu = Some(gpu),
                    Err(why) => {
                        tracked.gpu_dead = true;
                        eprintln!("krate: GPU presenter unavailable ({why}); drawing on the CPU");
                    }
                }
            }
            if let Some(gpu) = tracked.gpu.as_mut() {
                let interaction = krate_adapter_common::painter::PaintInteraction {
                    hovered: tracked.hovered,
                    pressed: tracked.pressed_widget,
                };
                let input_at = tracked.last_input.take();
                match gpu.render(
                    &tracked.window,
                    &tracked.placements,
                    interaction,
                    input_at,
                    tracked.undecorated,
                ) {
                    Ok(()) => return,
                    Err(why) => {
                        tracked.gpu_dead = true;
                        tracked.gpu = None;
                        eprintln!("krate: GPU present failed ({why}); drawing on the CPU");
                    }
                }
            }
        }

        let size = tracked.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };
        // Rasterized before the surface borrow starts; the buffer below holds
        // a mutable borrow of the window for its whole scope.
        let cpu_scale = tracked.window.scale_factor() as f32;
        let cpu_overlay = if tracked.undecorated {
            let (rgba, w, h) = tracked.overlay_sprite(cpu_scale);
            Some((rgba.to_vec(), w, h))
        } else {
            None
        };
        if tracked.surface.is_none() {
            let context = match softbuffer::Context::new(tracked.window.clone()) {
                Ok(context) => context,
                Err(_) => return,
            };
            tracked.surface = softbuffer::Surface::new(&context, tracked.window.clone()).ok();
        }
        let Some(surface) = tracked.surface.as_mut() else {
            return;
        };
        if surface.resize(width, height).is_err() {
            return;
        }
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        krate_adapter_common::painter::paint_placements(
            &mut buffer,
            width.get(),
            height.get(),
            cpu_scale,
            &tracked.placements,
            krate_adapter_common::painter::PaintInteraction {
                hovered: tracked.hovered,
                pressed: tracked.pressed_widget,
            },
        );
        // The full-bleed window controls, blended over the frame's top-right
        // corner. softbuffer pixels are 0RGB u32s.
        if let Some((sprite, sw, sh)) = cpu_overlay {
            let (bw, bh) = (width.get(), height.get());
            let ox = bw.saturating_sub(sw);
            for y in 0..sh.min(bh) {
                for x in 0..sw.min(bw) {
                    let si = ((y * sw + x) * 4) as usize;
                    let a = u32::from(sprite[si + 3]);
                    if a == 0 {
                        continue;
                    }
                    let di = (y * bw + ox + x) as usize;
                    let under = buffer[di];
                    let blend = |over: u32, under: u32| (over * a + under * (255 - a)) / 255;
                    let r = blend(u32::from(sprite[si]), (under >> 16) & 0xff);
                    let g = blend(u32::from(sprite[si + 1]), (under >> 8) & 0xff);
                    let b = blend(u32::from(sprite[si + 2]), under & 0xff);
                    buffer[di] = (r << 16) | (g << 8) | b;
                }
            }
        }
        let _ = buffer.present();
    }

    /// Store drawn-widget placements for a window and repaint it.
    ///
    /// Pixels come from the shared CPU painter in `adapter-common`
    /// (rectangles plus bitmap-font labels); the vello renderer replaces
    /// that painter behind the same placement contract.
    pub fn set_drawn_placements(
        krate: WindowId,
        placements: &[WidgetPlacement],
    ) -> Result<usize, UiAdapterError> {
        if !host_initialized() {
            return Ok(0);
        }
        with_host(|host| {
            let mut drawn = 0;
            for tracked in host.app.windows.values_mut() {
                if tracked.krate == krate {
                    tracked.placements = placements
                        .iter()
                        .filter(|placement| {
                            krate_adapter_common::painter::drawn_kind(placement.kind)
                        })
                        .cloned()
                        .collect();
                    drawn = tracked.placements.len();
                    draw_placements(tracked);
                }
            }
            Ok(drawn)
        })
    }

    /// Repaint every tracked window from its stored placements.
    pub fn redraw_all() -> Result<(), UiAdapterError> {
        if !host_initialized() {
            return Ok(());
        }
        with_host(|host| {
            for tracked in host.app.windows.values_mut() {
                draw_placements(tracked);
            }
            Ok(())
        })
    }

    /// Repaint only the named windows; see the Windows adapter's twin for
    /// the full story (painting on every pump cost a repaint per event
    /// check, K-112 board).
    pub fn redraw_windows(targets: &[WindowId]) -> Result<(), UiAdapterError> {
        if targets.is_empty() || !host_initialized() {
            return Ok(());
        }
        with_host(|host| {
            for tracked in host.app.windows.values_mut() {
                if targets.contains(&tracked.krate) {
                    draw_placements(tracked);
                }
            }
            Ok(())
        })
    }

    /// The sonames `xkbcommon-dl` tries, in its order.
    ///
    /// Kept identical to that crate's list so this check answers the same
    /// question it will ask. If it ever loads a different name, this probe
    /// would pass and the panic would come back.
    const XKB_X11_SONAMES: [&str; 2] = ["libxkbcommon-x11.so.0", "libxkbcommon-x11.so"];

    /// `Some(message)` when this is an X11 session and the X11 keyboard
    /// bridge cannot be loaded.
    ///
    /// Ubuntu splits the two libraries: `libxkbcommon0` carries
    /// libxkbcommon.so.0 and is installed by Ubuntu Desktop, while
    /// `libxkbcommon-x11-0` carries the X11 bridge and is not. So a stock
    /// desktop has the first and not the second, and every GUI app panicked.
    ///
    /// Wayland sessions never load it, so the check is skipped there rather
    /// than refusing a machine that would have worked.
    fn missing_x11_keyboard_library() -> Option<String> {
        missing_x11_keyboard_library_for(
            std::env::var_os("DISPLAY").as_deref(),
            std::env::var_os("WAYLAND_DISPLAY").as_deref(),
        )
    }

    /// [`missing_x11_keyboard_library`] for the session these two variables
    /// describe. Taking them as arguments lets a test ask about a Wayland
    /// session without changing the process's environment, which every
    /// other test running beside it reads.
    fn missing_x11_keyboard_library_for(
        display: Option<&std::ffi::OsStr>,
        wayland: Option<&std::ffi::OsStr>,
    ) -> Option<String> {
        // Wayland-only session: winit takes the Wayland path and this
        // library is never opened.
        if display.is_none() && wayland.is_some() {
            return None;
        }
        for soname in XKB_X11_SONAMES {
            let c_name = match std::ffi::CString::new(soname) {
                Ok(name) => name,
                Err(_) => continue,
            };
            // SAFETY: a NUL-terminated name and RTLD_LAZY|RTLD_LOCAL, the
            // same call dlib makes. The handle is closed straight away; this
            // only asks whether the loader can find it.
            let handle =
                unsafe { libc::dlopen(c_name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
            if !handle.is_null() {
                unsafe { libc::dlclose(handle) };
                return None;
            }
        }
        Some(
            "this system is missing the X11 keyboard library that windows need. \
             On Ubuntu or Debian install it with:\n\
             \n    sudo apt install libxkbcommon-x11-0\n\n\
             On Fedora the package is libxkbcommon-x11, and on Arch it is part of \
             libxkbcommon."
                .to_string(),
        )
    }

    fn with_host<T>(
        f: impl FnOnce(&mut Host) -> Result<T, UiAdapterError>,
    ) -> Result<T, UiAdapterError> {
        WINIT_HOST.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.is_none() {
                // winit's Linux backend panics (rather than erring) when no
                // display server exists, so guard on the environment first.
                if std::env::var_os("DISPLAY").is_none()
                    && std::env::var_os("WAYLAND_DISPLAY").is_none()
                {
                    return Err(UiAdapterError::Unsupported(
                        "no display server: DISPLAY and WAYLAND_DISPLAY are unset".to_string(),
                    ));
                }
                // Same class of problem, one layer down. On X11 winit reaches
                // for libxkbcommon-x11, and the crate that loads it ends in
                // `.expect(...)` -- so a missing library is a Rust panic with
                // a crate path and a line number, which is precisely what a
                // person opening an app must never see (K-036).
                if let Some(missing) = missing_x11_keyboard_library() {
                    return Err(UiAdapterError::Unsupported(missing));
                }
                let mut builder = EventLoop::builder();
                // Tests run on worker threads, where winit refuses to build
                // an event loop by default. The opt-in keeps production on
                // the safe main-thread default.
                if std::env::var("KRATE_WINIT_ANY_THREAD").as_deref() == Ok("1") {
                    #[cfg(target_os = "linux")]
                    {
                        use winit::platform::x11::EventLoopBuilderExtX11;
                        builder.with_any_thread(true);
                    }
                }
                let event_loop = builder.build().map_err(|err| {
                    UiAdapterError::Unsupported(format!(
                        "winit event loop unavailable (no display server?): {err}"
                    ))
                })?;
                *slot = Some(Host {
                    event_loop,
                    app: PumpApp::default(),
                });
            }
            f(slot.as_mut().expect("winit host initialized"))
        })
    }

    fn pump(host: &mut Host) {
        let Host { event_loop, app } = host;
        let _status = event_loop.pump_app_events(Some(Duration::ZERO), app);
    }

    /// Create a real (initially hidden) winit window for a Krate window id.
    ///
    /// Returns the opaque native handle value and the first native snapshot.
    pub fn create_native_window(
        krate: WindowId,
        title: &str,
        size: WindowSize,
        on_top: bool,
    ) -> Result<(u64, WinitWindowSnapshot), UiAdapterError> {
        with_host(|host| {
            host.app.pending_creates.push(PendingCreate {
                krate,
                title: title.to_string(),
                size,
                on_top,
            });
            pump(host);

            let tracked = host
                .app
                .windows
                .values()
                .find(|tracked| tracked.krate == krate)
                .ok_or_else(|| {
                    UiAdapterError::Unsupported(
                        "winit did not create the requested window".to_string(),
                    )
                })?;

            let raw_handle = u64::from(tracked.window.id());
            let inner = tracked.window.inner_size();
            let scale = tracked.window.scale_factor();
            let (lw, lh) = (
                (f64::from(inner.width) / scale).round() as u32,
                (f64::from(inner.height) / scale).round() as u32,
            );
            let snapshot = WinitWindowSnapshot::new(
                krate,
                WindowSize::new(lw.max(1), lh.max(1))?,
                false,
                tracked.window.has_focus(),
                tracked.window.scale_factor() as f32,
            )?;
            Ok((raw_handle, snapshot))
        })
    }

    /// Whether a key pressed now belongs to a word being composed: it picks,
    /// extends or ends the word. The systems keep such keys already; this
    /// holds for one that does not.
    fn key_is_the_words(
        composing: &std::collections::BTreeMap<u64, krate_adapter_common::composition::Composing>,
        window: WindowId,
    ) -> bool {
        composing.contains_key(&window.get())
    }

    /// What an input method did: the word it is composing, or finished text.
    ///
    /// Finished text is typed like any other, in order with the keys around
    /// it, and carries no key of its own (IC-1020).
    fn take_ime(
        composing: &mut std::collections::BTreeMap<
            u64,
            krate_adapter_common::composition::Composing,
        >,
        samples: &mut Vec<RawKeySample>,
        window: WindowId,
        ime: winit::event::Ime,
    ) {
        use krate_adapter_common::composition::Composing;
        use winit::event::Ime;
        let word = match ime {
            Ime::Preedit(text, chosen) => {
                let (start, end) = chosen.unwrap_or((text.len(), text.len()));
                Composing::new(text, start, end)
            }
            Ime::Commit(text) => {
                // Control characters travel as key names, never as text.
                if !text.is_empty() && !text.chars().any(char::is_control) {
                    samples.push(RawKeySample::text_only(window, text));
                }
                None
            }
            Ime::Enabled | Ime::Disabled => None,
        };
        match word {
            Some(word) => composing.insert(window.get(), word),
            None => composing.remove(&window.get()),
        };
    }

    /// Let the input method compose in a window, with its list of choices at
    /// the caret, or stop it. Off until asked: winit gives a window's keys to
    /// the input method only while it is on.
    pub fn set_typing(
        id: WindowId,
        spot: Option<krate_adapter_common::composition::TypingSpot>,
    ) -> Result<(), UiAdapterError> {
        with_tracked(id, |tracked| {
            tracked.window.set_ime_allowed(spot.is_some());
            if let Some(caret) = spot.and_then(|spot| spot.caret) {
                tracked.window.set_ime_cursor_area(
                    winit::dpi::LogicalPosition::new(f64::from(caret.x), f64::from(caret.y)),
                    winit::dpi::LogicalSize::new(
                        f64::from(caret.width.max(1.0)),
                        f64::from(caret.height.max(1.0)),
                    ),
                );
            }
        })?;
        if spot.is_none() {
            forget_composing(id);
        }
        Ok(())
    }

    /// The word being composed in a window.
    pub fn composing(id: WindowId) -> Option<krate_adapter_common::composition::Composing> {
        WINIT_HOST.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|host| host.app.composing.get(&id.get()).cloned())
        })
    }

    /// Make the input method drop its word. Turning it off and on again is
    /// the one way winit has.
    pub fn end_composing(id: WindowId) {
        if composing(id).is_none() {
            return;
        }
        forget_composing(id);
        let _ = with_tracked(id, |tracked| {
            tracked.window.set_ime_allowed(false);
            tracked.window.set_ime_allowed(true);
        });
    }

    fn forget_composing(id: WindowId) {
        WINIT_HOST.with(|slot| {
            if let Some(host) = slot.borrow_mut().as_mut() {
                host.app.composing.remove(&id.get());
            }
        });
    }

    fn with_tracked<T>(
        krate: WindowId,
        f: impl FnOnce(&TrackedWindow) -> T,
    ) -> Result<Option<T>, UiAdapterError> {
        if !host_initialized() {
            return Ok(None);
        }
        with_host(|host| {
            Ok(host
                .app
                .windows
                .values()
                .find(|tracked| tracked.krate == krate)
                .map(f))
        })
    }

    /// Make a created native window visible.
    pub fn show_native_window(krate: WindowId) -> Result<bool, UiAdapterError> {
        with_tracked(krate, |tracked| tracked.window.set_visible(true)).map(|shown| shown.is_some())
    }

    /// Update the native window title.
    pub fn set_native_window_title(krate: WindowId, title: &str) -> Result<bool, UiAdapterError> {
        with_tracked(krate, |tracked| tracked.window.set_title(title)).map(|set| set.is_some())
    }

    /// Turn the window's decorations off (or back on) for a full-bleed app.
    ///
    /// On Linux the window manager owns the frame, so this is a request rather
    /// than a guarantee: most compositors honour it, some tiling ones ignore
    /// decorations entirely and the app was already full-bleed. Either way the
    /// app paints the same picture -- it lays out from `canvas_size`, and the
    /// size it gets back is the truth.
    ///
    /// Returns the size afterwards so the caller can report a resize: losing
    /// the frame changes the client area, and a canvas that does not refit
    /// leaves stale pixels where the decorations were.
    pub fn set_native_window_full_bleed(
        krate: WindowId,
        enabled: bool,
    ) -> Result<Option<WindowSize>, UiAdapterError> {
        if !host_initialized() {
            return Ok(None);
        }
        with_host(|host| {
            Ok(host
                .app
                .windows
                .values_mut()
                .find(|tracked| tracked.krate == krate)
                .map(|tracked| {
                    tracked.window.set_decorations(!enabled);
                    // No title bar means no close or minimize button; the
                    // draw paths overlay our own and the input path routes
                    // their clicks (K-168).
                    tracked.undecorated = enabled;
                    let size = tracked.window.inner_size();
                    let scale = tracked.window.scale_factor();
                    let logical = size.to_logical::<f64>(scale);
                    WindowSize {
                        width: logical.width.round().max(1.0) as u32,
                        height: logical.height.round().max(1.0) as u32,
                    }
                }))
        })
    }

    /// The window's display scale -- physical pixels per logical pixel.
    ///
    /// macOS, iOS and Android wired this from day one; this twin returned
    /// the trait default of 1.0, so every canvas rasterized at LOGICAL
    /// resolution and was stretched to fit a HiDPI window -- the founder
    /// compared it to the Mac as "broken low quality pixels", and that is
    /// what a 1.5x upscale of a 1x raster looks like (K-169).
    pub fn native_window_scale(krate: WindowId) -> Option<f32> {
        with_tracked(krate, |tracked| tracked.window.scale_factor() as f32)
            .ok()
            .flatten()
    }

    /// Ask the native window for a redraw.
    pub fn request_native_redraw(krate: WindowId) -> Result<bool, UiAdapterError> {
        with_tracked(krate, |tracked| tracked.window.request_redraw())
            .map(|requested| requested.is_some())
    }

    /// Drop the native window for a Krate window id.
    pub fn close_native_window(krate: WindowId) -> Result<bool, UiAdapterError> {
        if !host_initialized() {
            return Ok(false);
        }
        with_host(|host| {
            let native: Vec<NativeWindowId> = host
                .app
                .windows
                .iter()
                .filter(|(_, tracked)| tracked.krate == krate)
                .map(|(native, _)| *native)
                .collect();
            for id in &native {
                host.app.windows.remove(id);
            }
            pump(host);
            Ok(!native.is_empty())
        })
    }

    /// Pump the native event loop once and drain mapped window events.
    pub fn pump_native_events() -> Result<CollectedNativeEvents, UiAdapterError> {
        if !host_initialized() {
            return Ok(Vec::new());
        }
        with_host(|host| {
            pump(host);
            Ok(std::mem::take(&mut host.app.events))
        })
    }

    /// A window's pointer as it stands (IC-909).
    pub fn pointer_state(id: WindowId) -> krate_adapter_common::ui::PointerTracker {
        if !host_initialized() {
            return Default::default();
        }
        WINIT_HOST.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|host| host.app.pointers.get(&id.get()).copied())
                .unwrap_or_default()
        })
    }

    /// Hand over a window's pointer motion since the last call.
    pub fn take_pointer_motion(id: WindowId) -> (f32, f32) {
        if !host_initialized() {
            return (0.0, 0.0);
        }
        WINIT_HOST.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .and_then(|host| {
                    host.app
                        .pointers
                        .get_mut(&id.get())
                        .map(|t| t.take_motion())
                })
                .unwrap_or((0.0, 0.0))
        })
    }

    /// Every finger on a window now (touch-screen laptops).
    pub fn touches(id: WindowId) -> Vec<(u64, f32, f32)> {
        if !host_initialized() {
            return Vec::new();
        }
        WINIT_HOST.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .and_then(|host| host.app.fingers.get_mut(&id.get()))
                .map(|fingers| fingers.read())
                .unwrap_or_default()
        })
    }

    /// Hold or let go of a window's pointer.
    pub fn set_pointer_capture(id: WindowId, capture: bool) -> Result<(), UiAdapterError> {
        if !host_initialized() {
            return if capture {
                Err(UiAdapterError::Unsupported(
                    "no window is open to hold the pointer in".to_string(),
                ))
            } else {
                Ok(())
            };
        }
        with_host(|host| host.app.set_pointer_capture(id, capture))
    }

    /// Drain raw pointer samples captured since the last call.
    pub fn drain_pointer_samples() -> Vec<RawPointerSample> {
        if !host_initialized() {
            return Vec::new();
        }
        WINIT_HOST.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map(|host| std::mem::take(&mut host.app.pointer_samples))
                .unwrap_or_default()
        })
    }

    /// Drain raw keyboard samples captured since the last call.
    pub fn drain_key_samples() -> Vec<RawKeySample> {
        if !host_initialized() {
            return Vec::new();
        }
        WINIT_HOST.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map(|host| std::mem::take(&mut host.app.key_samples))
                .unwrap_or_default()
        })
    }

    /// Drain raw mouse-wheel samples captured since the last call.
    pub fn drain_wheel_samples() -> Vec<RawWheelSample> {
        if !host_initialized() {
            return Vec::new();
        }
        WINIT_HOST.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map(|host| std::mem::take(&mut host.app.wheel_samples))
                .unwrap_or_default()
        })
    }

    /// Whether a native window is currently tracked for the id.
    pub fn has_native_window(krate: WindowId) -> Result<bool, UiAdapterError> {
        with_tracked(krate, |_| ()).map(|found| found.is_some())
    }

    #[cfg(test)]
    mod tests {
        use super::key_name;

        /// IC-1020: a word being composed is not typed; the finished one is,
        /// once, with no key; and an emptied one is gone.
        #[test]
        fn an_input_methods_word_is_composed_then_typed() {
            use krate_adapter_common::ui::{DraftWindowRegistry, WindowOptions, WindowSize};
            use winit::event::Ime;
            let size = WindowSize::new(300, 200).expect("size");
            let options = WindowOptions::new("Typing", size).expect("options");
            let window = DraftWindowRegistry::default().create_window(options);
            let mut composing = std::collections::BTreeMap::new();
            let mut samples = Vec::new();
            let mut ime = |event| {
                super::take_ime(&mut composing, &mut samples, window, event);
                let word = composing.get(&window.get()).cloned();
                assert_eq!(super::key_is_the_words(&composing, window), word.is_some());
                (word, samples.clone())
            };
            ime(Ime::Enabled);
            let (word, typed) = ime(Ime::Preedit("にほ".into(), Some((3, 6))));
            let word = word.expect("a word");
            assert_eq!((word.text.as_str(), word.start, word.end), ("にほ", 3, 6));
            assert!(typed.is_empty(), "a word being composed is not typed");
            // winit empties the word before it gives the finished one.
            assert_eq!(ime(Ime::Preedit(String::new(), None)).0, None);
            let (word, typed) = ime(Ime::Commit("日本".into()));
            assert_eq!(word, None);
            assert_eq!(typed.len(), 1);
            assert!(typed[0].is_text_only());
            assert_eq!(typed[0].text.as_deref(), Some("日本"));
            // Losing the input method drops the word, not the text before it.
            ime(Ime::Preedit("x".into(), None));
            let (word, typed) = ime(Ime::Disabled);
            assert_eq!((word, typed.len()), (None, 1));
        }
        use super::{
            missing_x11_keyboard_library, missing_x11_keyboard_library_for, XKB_X11_SONAMES,
        };
        use winit::keyboard::{Key, NamedKey, SmolStr};

        #[test]
        fn the_probe_asks_for_the_same_libraries_the_loader_will() {
            // The whole check rests on asking the question xkbcommon-dl asks.
            // If it ever loads a different name, this probe would succeed,
            // winit would still panic, and K-036 would be back with the
            // check apparently passing.
            assert_eq!(
                XKB_X11_SONAMES,
                ["libxkbcommon-x11.so.0", "libxkbcommon-x11.so"],
                "these must stay identical to xkbcommon-dl's own soname list"
            );
        }

        #[test]
        fn the_message_names_the_package_to_install() {
            // A person who sees this has to be able to act on it without
            // knowing what xkbcommon is. If the library happens to be
            // present on the test machine there is nothing to assert, and
            // that is the correct outcome there.
            if let Some(message) = missing_x11_keyboard_library() {
                assert!(
                    message.contains("libxkbcommon-x11-0"),
                    "must name the apt package: {message}"
                );
                assert!(
                    message.contains("sudo apt install"),
                    "must give the command to run: {message}"
                );
                assert!(
                    !message.contains("panicked") && !message.contains(".rs:"),
                    "must not read like a crash: {message}"
                );
            }
        }

        #[test]
        fn a_wayland_only_session_is_not_asked_about_x11() {
            // Wayland never loads the X11 bridge, so refusing a Wayland
            // machine for a library it does not need would be a new bug.
            // Asked of the variables, not by changing them: this test once
            // removed DISPLAY for a moment, and a test on another thread
            // that read the environment then saw no display at all (K-1184).
            let verdict =
                missing_x11_keyboard_library_for(None, Some(std::ffi::OsStr::new("wayland-0")));
            assert!(
                verdict.is_none(),
                "a Wayland session must not be refused over an X11 library"
            );
        }

        #[test]
        fn the_spacebar_is_named_space_not_a_blank() {
            // winit hands the spacebar over as a " " character, and a bare
            // to_string() named the key " ", which no app matches against
            // key_held("Space"). This is the regression that made Space do
            // nothing on Linux and Windows while it worked on macOS.
            assert_eq!(
                key_name(&Key::Character(SmolStr::new(" "))).as_deref(),
                Some("Space")
            );
            assert_eq!(
                key_name(&Key::Named(NamedKey::Space)).as_deref(),
                Some("Space")
            );
            assert_eq!(
                key_name(&Key::Character(SmolStr::new("a"))).as_deref(),
                Some("a")
            );
            assert_eq!(
                key_name(&Key::Named(NamedKey::ArrowLeft)).as_deref(),
                Some("ArrowLeft")
            );
        }
    }
}

#[cfg(not(any(target_os = "linux", feature = "dev-anyos")))]
mod stub {
    use super::*;

    fn unsupported<T>() -> Result<T, UiAdapterError> {
        Err(UiAdapterError::Unsupported(
            "winit native windows are only available in Linux builds of this crate".to_string(),
        ))
    }

    /// Winit windows are only available in Linux builds.
    pub fn create_native_window(
        _krate: WindowId,
        _title: &str,
        _size: WindowSize,
        _on_top: bool,
    ) -> Result<(u64, WinitWindowSnapshot), UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn show_native_window(_krate: WindowId) -> Result<bool, UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn set_native_window_full_bleed(
        _krate: WindowId,
        _enabled: bool,
    ) -> Result<Option<WindowSize>, UiAdapterError> {
        unsupported()
    }

    pub fn set_native_window_title(_krate: WindowId, _title: &str) -> Result<bool, UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn request_native_redraw(_krate: WindowId) -> Result<bool, UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn close_native_window(_krate: WindowId) -> Result<bool, UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn pump_native_events() -> Result<CollectedNativeEvents, UiAdapterError> {
        unsupported()
    }

    /// No native window, no scale to report.
    pub fn native_window_scale(_krate: WindowId) -> Option<f32> {
        None
    }

    /// Winit windows are only available in Linux builds.
    pub fn has_native_window(_krate: WindowId) -> Result<bool, UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn set_drawn_placements(
        _krate: WindowId,
        _placements: &[WidgetPlacement],
    ) -> Result<usize, UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn redraw_all() -> Result<(), UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn redraw_windows(_targets: &[WindowId]) -> Result<(), UiAdapterError> {
        unsupported()
    }

    /// Winit windows are only available in Linux builds.
    pub fn drain_pointer_samples() -> Vec<RawPointerSample> {
        Vec::new()
    }

    /// Winit windows are only available in Linux builds.
    pub fn pointer_state(_id: WindowId) -> krate_adapter_common::ui::PointerTracker {
        Default::default()
    }

    /// Winit windows are only available in Linux builds.
    pub fn touches(_id: WindowId) -> Vec<(u64, f32, f32)> {
        Vec::new()
    }

    /// Winit windows are only available in Linux builds.
    pub fn take_pointer_motion(_id: WindowId) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Winit windows are only available in Linux builds.
    pub fn set_pointer_capture(_id: WindowId, capture: bool) -> Result<(), UiAdapterError> {
        if capture {
            unsupported()
        } else {
            Ok(())
        }
    }

    /// Winit windows are only available in Linux builds.
    pub fn set_typing(
        _id: WindowId,
        _spot: Option<krate_adapter_common::composition::TypingSpot>,
    ) -> Result<(), UiAdapterError> {
        Ok(())
    }

    /// Winit windows are only available in Linux builds.
    pub fn composing(_id: WindowId) -> Option<krate_adapter_common::composition::Composing> {
        None
    }

    /// Winit windows are only available in Linux builds.
    pub fn end_composing(_id: WindowId) {}

    /// Winit windows are only available in Linux builds.
    pub fn drain_key_samples() -> Vec<RawKeySample> {
        Vec::new()
    }

    /// Winit windows are only available in Linux builds.
    pub fn drain_wheel_samples() -> Vec<RawWheelSample> {
        Vec::new()
    }
}
