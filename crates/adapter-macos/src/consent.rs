//! The macOS native consent window (P3-OPEN-01).
//!
//! When a `.krate` is opened without pre-supplied grants — the double-click
//! path, where there is no terminal to answer — this presents a modal window
//! naming the app and listing each requested capability with the author's
//! rationale and a per-capability checkbox. The person allows a subset and
//! presses Open, or presses Cancel and nothing runs.
//!
//! This window is macOS-only for now (founder decision, 2026-07-23). Linux and
//! Windows keep the terminal consent prompt; the CLI selects between them and
//! falls back to the terminal when [`present_consent_window`] reports the
//! platform is unsupported. The non-macOS build of this module is a stub that
//! compiles and returns that fallback signal, so the off-macOS path is exercised
//! on those CI lanes rather than left to break a later build.

use krate_adapter_common::ui::UiAdapterError;

/// One capability shown as a row in the consent window.
#[derive(Debug, Clone)]
pub struct ConsentItem {
    /// The capability string as the person should read it (e.g. the grant).
    pub display: String,
    /// The author's own reason for requesting it, from the manifest.
    pub rationale: String,
    /// Whether the app cannot run without it. Required rows start checked.
    pub required: bool,
    /// Set when the organisation that manages this computer blocks it
    /// ("blocked by Acme Labs"): the row is shown off and cannot be ticked.
    pub blocked: Option<String>,
}

/// What the person decided in the consent window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentChoice {
    /// They pressed Open; the indices are the rows they left checked, into the
    /// `items` slice passed to [`present_consent_window`].
    Open(Vec<usize>),
    /// They pressed Cancel; nothing is granted and the run is refused.
    Cancel,
}

/// Present the consent window and block until the person decides.
///
/// On macOS this runs a modal AppKit window on the main thread. On every other
/// platform it returns `Unsupported` via an error the CLI treats as "fall back
/// to the terminal prompt", so `--consent` still works there.
#[cfg(target_os = "macos")]
pub fn present_consent_window(
    app_name: &str,
    app_id: &str,
    items: &[ConsentItem],
) -> Result<ConsentChoice, UiAdapterError> {
    platform::present(app_name, app_id, items)
}

#[cfg(not(target_os = "macos"))]
pub fn present_consent_window(
    _app_name: &str,
    _app_id: &str,
    _items: &[ConsentItem],
) -> Result<ConsentChoice, UiAdapterError> {
    Err(UiAdapterError::Unsupported(
        "the native consent window is only available on macOS".to_string(),
    ))
}

/// Show a native alert explaining the app was refused because a required
/// permission was not granted. Used on the double-click path so the app does
/// not just fail silently. `denied` lists the capability strings still missing.
#[cfg(target_os = "macos")]
pub fn present_denied_alert(app_name: &str, denied: &[String]) {
    platform::denied_alert(app_name, denied);
}

#[cfg(not(target_os = "macos"))]
pub fn present_denied_alert(_app_name: &str, _denied: &[String]) {}

/// Show a native alert with a title and plain words, and an OK button. For
/// a double-clicked app that did not open (a private app refused, IC-948 H)
/// or that must say its offline terms first: there is no terminal to read.
#[cfg(target_os = "macos")]
pub fn present_message(title: &str, body: &str) {
    platform::message_alert(title, body);
}

#[cfg(not(target_os = "macos"))]
pub fn present_message(_title: &str, _body: &str) {}

/// [`present_message`] with a button that fixes what it says ("Update
/// Krate") before a "Not Now". True when the person clicked the fix; the
/// caller does it. With no `action` this is [`present_message`]. Off the
/// main thread nothing can be shown and the answer is false (K-1116).
#[cfg(target_os = "macos")]
pub fn present_message_with_action(title: &str, body: &str, action: Option<&str>) -> bool {
    platform::message_alert_with_action(title, body, action)
}

#[cfg(not(target_os = "macos"))]
pub fn present_message_with_action(_title: &str, _body: &str, _action: Option<&str>) -> bool {
    false
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{ConsentChoice, ConsentItem};
    use krate_adapter_common::ui::UiAdapterError;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSAlert, NSAlertStyle, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType,
        NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSFont, NSTextField,
        NSView, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use std::cell::Cell;
    use std::rc::Rc;

    /// A native alert shown when the app is refused for missing permissions.
    pub(super) fn denied_alert(app_name: &str, denied: &[String]) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let list = denied
            .iter()
            .map(|cap| format!("• {cap}"))
            .collect::<Vec<_>>()
            .join("\n");
        let body = if list.is_empty() {
            format!("{app_name} needs a permission you did not grant, so it will not run.")
        } else {
            format!(
                "{app_name} will not run because it was not allowed to:\n\n{list}\n\n\
                 Open it again and allow it to continue."
            )
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str("Permission needed"));
        alert.setInformativeText(&NSString::from_str(&body));
        alert.addButtonWithTitle(&NSString::from_str("OK"));
        let app = NSApplication::sharedApplication(mtm);
        // The alert says why the app did not open; it must not hide
        // behind the app that opened it either (K-947). runModal lays it
        // out and orders it front; it only needs the level and the ask.
        raise(&app, &alert.window());
        alert.runModal();
    }

    /// A native alert with the caller's own title and words, and the fix
    /// first when there is one. True when the fix was clicked.
    pub(super) fn message_alert_with_action(title: &str, body: &str, action: Option<&str>) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(body));
        match action {
            Some(action) => {
                alert.addButtonWithTitle(&NSString::from_str(action));
                alert.addButtonWithTitle(&NSString::from_str("Not Now"));
            }
            None => {
                alert.addButtonWithTitle(&NSString::from_str("OK"));
            }
        }
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let answer = alert.runModal();
        action.is_some() && answer == objc2_app_kit::NSAlertFirstButtonReturn
    }

    /// A native alert with the caller's own title and words.
    pub(super) fn message_alert(title: &str, body: &str) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Informational);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(body));
        alert.addButtonWithTitle(&NSString::from_str("OK"));
        let app = NSApplication::sharedApplication(mtm);
        // The alert says why the app did not open; it must not hide
        // behind the app that opened it either (K-947). runModal lays it
        // out and orders it front; it only needs the level and the ask.
        raise(&app, &alert.window());
        alert.runModal();
    }

    /// The level the consent window sits at: AppKit's modal-panel level
    /// (NSModalPanelWindowLevel), above every app's ordinary windows.
    pub(super) const CONSENT_WINDOW_LEVEL: isize = 8;

    /// Bring a window that needs an answer in front of whatever the person
    /// is looking at (K-947).
    ///
    /// Opened from Studio, the app's "Open with Krate" window came up behind
    /// Studio and the person saw nothing happen. Asking to be activated is
    /// not enough: since macOS 14 activation is cooperative, and a process
    /// started through `open` by another app is often refused it, so the
    /// window stayed under the app that was in front. So the window does not
    /// rely on activation: it is put at the modal-panel level, above every
    /// app's ordinary windows, and ordered front whether or not this app
    /// became active. A process that has not said what kind of app it is
    /// yet becomes a regular one first, or its window is never shown.
    fn come_to_front(app: &NSApplication, window: &NSWindow) {
        raise(app, window);
        window.orderFrontRegardless();
        window.makeKeyAndOrderFront(None);
    }

    /// Everything [`come_to_front`] does short of ordering the window: a
    /// regular app, the modal-panel level, and the ask to be active.
    fn raise(app: &NSApplication, window: &NSWindow) {
        if app.activationPolicy() == NSApplicationActivationPolicy::Prohibited {
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        }
        window.setLevel(CONSENT_WINDOW_LEVEL);
        // Still ask: when macOS allows it, the window also takes the keys,
        // so Return opens and Escape cancels straight away. The replacement
        // NSApp.activate is macOS 14 only; this one works on every macOS
        // Krate supports.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }

    /// Modal return codes. Distinct so the caller can tell Open from Cancel;
    /// AppKit reserves nothing in this range for its own responses here.
    const RESPONSE_OPEN: isize = 1000;
    const RESPONSE_CANCEL: isize = 1001;

    // Window geometry. Fixed width, height grows with the row count up to a cap.
    const WINDOW_WIDTH: f64 = 500.0;
    // Room for a reason on two lines: one line cut a sentence mid-word at
    // the window's edge ("so closing th", K-1317).
    const ROW_HEIGHT: f64 = 66.0;
    const HEADER_HEIGHT: f64 = 72.0;
    const FOOTER_HEIGHT: f64 = 64.0;
    const MAX_LIST_HEIGHT: f64 = 360.0;

    struct ButtonTargetIvars {
        // Which button was pressed, written by the action and read after the
        // modal loop ends.
        response: Rc<Cell<isize>>,
    }

    define_class!(
        // A tiny target object for the Open and Cancel buttons: it records the
        // response code and stops the modal loop so control returns to `present`.
        #[unsafe(super(objc2::runtime::NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = ButtonTargetIvars]
        struct ConsentButtonTarget;

        impl ConsentButtonTarget {
            #[unsafe(method(open:))]
            fn open(&self, _sender: Option<&AnyObject>) {
                self.ivars().response.set(RESPONSE_OPEN);
                stop_modal(self.mtm(), RESPONSE_OPEN);
            }

            #[unsafe(method(cancel:))]
            fn cancel(&self, _sender: Option<&AnyObject>) {
                self.ivars().response.set(RESPONSE_CANCEL);
                stop_modal(self.mtm(), RESPONSE_CANCEL);
            }
        }
    );

    impl ConsentButtonTarget {
        fn new(mtm: MainThreadMarker, response: Rc<Cell<isize>>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(ButtonTargetIvars { response });
            unsafe { msg_send![super(this), init] }
        }
    }

    fn stop_modal(mtm: MainThreadMarker, code: isize) {
        let app = NSApplication::sharedApplication(mtm);
        app.stopModalWithCode(code);
    }

    pub(super) fn present(
        app_name: &str,
        app_id: &str,
        items: &[ConsentItem],
    ) -> Result<ConsentChoice, UiAdapterError> {
        let mtm = MainThreadMarker::new().ok_or_else(|| {
            UiAdapterError::Unsupported(
                "the consent window must be shown on the macOS main thread".to_string(),
            )
        })?;

        let list_height = (items.len() as f64 * ROW_HEIGHT).min(MAX_LIST_HEIGHT);
        let window_height = HEADER_HEIGHT + list_height + FOOTER_HEIGHT;

        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(WINDOW_WIDTH, window_height),
        );
        // SAFETY: NSWindow allocation and init must happen on the main thread;
        // the MainThreadMarker above proves we are on it. The window is retained
        // for the duration of the modal loop below.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setTitle(&NSString::from_str("Open with Krate"));
        window.center();

        let content = NSView::initWithFrame(NSView::alloc(mtm), rect);

        // Header: app identity and a one-line explanation of the wall.
        let header_y = window_height - HEADER_HEIGHT;
        let title = bold_label(
            mtm,
            &format!("{app_name} wants to open"),
            NSRect::new(
                NSPoint::new(20.0, header_y + 38.0),
                NSSize::new(WINDOW_WIDTH - 40.0, 22.0),
            ),
        );
        content.addSubview(&title);
        let subtitle = muted_label(
            mtm,
            &format!("{app_id} · it can only touch what you allow below"),
            NSRect::new(
                NSPoint::new(20.0, header_y + 14.0),
                NSSize::new(WINDOW_WIDTH - 40.0, 18.0),
            ),
        );
        content.addSubview(&subtitle);

        // One checkbox per capability, with its rationale beneath.
        let mut checkboxes: Vec<Retained<NSButton>> = Vec::with_capacity(items.len());
        let list_top = HEADER_HEIGHT + list_height;
        for (index, item) in items.iter().enumerate() {
            let row_top = list_top - (index as f64 * ROW_HEIGHT);
            let checkbox_rect = NSRect::new(
                NSPoint::new(20.0, row_top - 22.0),
                NSSize::new(WINDOW_WIDTH - 40.0, 20.0),
            );
            let label = match (&item.blocked, item.required) {
                (Some(blocked), _) => format!("{}  ({blocked})", item.display),
                (None, true) => format!("{}  (required)", item.display),
                // Marked, so a person sees a no is a choice and the app
                // still opens without it (K-948).
                (None, false) => format!("{}  (optional)", item.display),
            };
            // SAFETY: checkbox construction needs the main thread; held above.
            let checkbox = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(&label),
                    None,
                    None,
                    mtm,
                )
            };
            checkbox.setFrame(checkbox_rect);
            // Everything the app declared starts checked, as the browser
            // Player grants it (founder, 2026-11-21): an optional ask that
            // started off left the app's Export failing for everyone who
            // pressed Open, and nothing asked again (K-1317). The person can
            // still untick an optional one; a blocked one stays off.
            checkbox.setState(if item.blocked.is_none() {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            if item.blocked.is_some() {
                checkbox.setEnabled(false);
            }
            content.addSubview(&checkbox);
            checkboxes.push(checkbox);

            if !item.rationale.is_empty() {
                let rationale = muted_label(
                    mtm,
                    &item.rationale,
                    NSRect::new(
                        NSPoint::new(38.0, row_top - 58.0),
                        NSSize::new(WINDOW_WIDTH - 58.0, 32.0),
                    ),
                );
                content.addSubview(&rationale);
            }
        }

        // Footer: Cancel on the left, Open on the right.
        let response = Rc::new(Cell::new(RESPONSE_CANCEL));
        let target = ConsentButtonTarget::new(mtm, Rc::clone(&response));

        // SAFETY: button construction on the main thread; target outlives the
        // modal loop because it is held on the stack until `present` returns.
        let open_button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("Open"),
                Some(&target),
                Some(sel!(open:)),
                mtm,
            )
        };
        open_button.setFrame(NSRect::new(
            NSPoint::new(WINDOW_WIDTH - 120.0, 16.0),
            NSSize::new(100.0, 32.0),
        ));
        // Return activates Open, which also renders it as the default
        // (accent-filled) button — the standard macOS dialog affordance.
        open_button.setKeyEquivalent(&NSString::from_str("\r"));
        content.addSubview(&open_button);

        let cancel_button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("Cancel"),
                Some(&target),
                Some(sel!(cancel:)),
                mtm,
            )
        };
        cancel_button.setFrame(NSRect::new(
            NSPoint::new(20.0, 16.0),
            NSSize::new(100.0, 32.0),
        ));
        // Escape cancels, matching every macOS dialog.
        cancel_button.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        content.addSubview(&cancel_button);

        window.setContentView(Some(&content));

        let app = NSApplication::sharedApplication(mtm);
        come_to_front(&app, &window);

        // Block here until a button stops the modal loop. NSModalResponse is a
        // plain NSInteger, so this is the raw code the button set.
        let code = app.runModalForWindow(&window);
        window.close();

        if code != RESPONSE_OPEN {
            return Ok(ConsentChoice::Cancel);
        }

        let allowed = checkboxes
            .iter()
            .enumerate()
            .filter(|(_, checkbox)| checkbox.state() == NSControlStateValueOn)
            .map(|(index, _)| index)
            .collect();
        Ok(ConsentChoice::Open(allowed))
    }

    fn bold_label(mtm: MainThreadMarker, text: &str, frame: NSRect) -> Retained<NSTextField> {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        label.setFrame(frame);
        let size = NSFont::systemFontSize();
        label.setFont(Some(&NSFont::boldSystemFontOfSize(size)));
        label
    }

    fn muted_label(mtm: MainThreadMarker, text: &str, frame: NSRect) -> Retained<NSTextField> {
        // Wraps inside its frame and ends with an ellipsis past two lines,
        // rather than cutting a word at the window's edge.
        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
        label.setFrame(frame);
        label.setMaximumNumberOfLines(2);
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let small = NSFont::smallSystemFontSize();
        label.setFont(Some(&NSFont::systemFontOfSize(small)));
        label
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    /// The consent window sits above every app's ordinary windows (K-947):
    /// at AppKit's own modal-panel level, not at the normal level (0) where
    /// Studio's window covered it. Read against the framework's constant, so
    /// a hand-typed level that drifts from AppKit's fails here.
    #[test]
    fn the_consent_window_sits_above_ordinary_windows() {
        let modal_panel = objc2_app_kit::NSModalPanelWindowLevel;
        let normal = objc2_app_kit::NSNormalWindowLevel;
        assert_eq!(super::platform::CONSENT_WINDOW_LEVEL, modal_panel);
        assert!(super::platform::CONSENT_WINDOW_LEVEL > normal);
    }
}
