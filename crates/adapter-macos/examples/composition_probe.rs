//! Prove words typed through an input method compose in a Krate window, and
//! that plain typing is what it was (IC-1020), without a person or a screen.
//!
//! It drives the methods AppKit calls on a text input client directly, on the
//! process main thread, which is why it is an example and not a test. Key
//! presses are posted into this process's own queue. It never changes the
//! person's keyboard. A real Japanese keyboard, and where its list of choices
//! opens, still have to be looked at by a person.
//!
//!     KRATE_QUIET_WINDOW=1 cargo run -p krate-adapter-macos --example composition_probe

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("composition_probe drives AppKit and only runs on macOS");
}

#[cfg(target_os = "macos")]
fn main() {
    let native = probe::native_field();
    let drawn = probe::drawn_window();
    if native && drawn {
        println!("COMPOSITION OK");
    } else {
        println!("COMPOSITION BROKEN");
        std::process::exit(1);
    }
}

#[cfg(target_os = "macos")]
mod probe {
    use krate_adapter_common::composition::{CaretArea, TypingSpot};
    use krate_adapter_common::ui::{
        RawKeySample, UiAdapter, WidgetId, WidgetKind, WidgetPlacement, WindowAdapter, WindowId,
        WindowOptions, WindowSize,
    };
    use krate_adapter_macos::MacosAppKitPrototypeUiAdapter as Adapter;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, MainThreadMarker};
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSTextField, NSWindow,
    };
    use objc2_foundation::{NSNotFound, NSPoint, NSRange, NSRect, NSString};

    /// Say one fact, and whether it is as it should be.
    fn check(ok: &mut bool, what: &str, held: bool, saw: &dyn std::fmt::Debug) {
        println!("{} {what}: {saw:?}", if held { "ok  " } else { "FAIL" });
        *ok &= held;
    }

    fn open() -> (Adapter, WindowId, Retained<NSWindow>) {
        let adapter =
            krate_adapter_macos::discover_appkit_prototype_ui_adapter().expect("AppKit adapter");
        let options = WindowOptions::new(
            "Composition probe",
            WindowSize::new(320, 200).expect("size"),
        )
        .expect("options");
        let id = WindowAdapter::create_window(&adapter, options).expect("create window");
        WindowAdapter::show_window(&adapter, id).expect("show window");
        let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("main thread"));
        let window = app.windows().iter().last().expect("a window");
        (adapter, id, window)
    }

    /// `setMarkedText:`, as an input method calls it while a word is composed.
    fn mark(client: &AnyObject, text: &str, chosen: (usize, usize)) {
        let text = NSString::from_str(text);
        let text: &AnyObject = &text;
        let none = NSRange::new(NSNotFound as usize, 0);
        let chosen = NSRange::new(chosen.0, chosen.1);
        // SAFETY: NSTextInputClient's own method and argument types.
        unsafe {
            msg_send![client, setMarkedText: text, selectedRange: chosen, replacementRange: none]
        }
    }

    /// `insertText:`, as an input method calls it with the finished word.
    fn insert(client: &AnyObject, text: &str) {
        let text = NSString::from_str(text);
        let text: &AnyObject = &text;
        let none = NSRange::new(NSNotFound as usize, 0);
        // SAFETY: as above.
        unsafe { msg_send![client, insertText: text, replacementRange: none] }
    }

    fn has_marked(client: &AnyObject) -> bool {
        // SAFETY: as above.
        unsafe { msg_send![client, hasMarkedText] }
    }

    /// Krate's own text field: a system control, which composes by itself as
    /// long as Krate leaves it alone while it does.
    pub fn native_field() -> bool {
        let mut ok = true;
        let (adapter, id, window) = open();
        let widget = WidgetId::new(7).expect("id");
        let field = |label: &str| WidgetPlacement {
            widget,
            kind: WidgetKind::TextField,
            label: Some(label.to_string()),
            x: 10.0,
            y: 10.0,
            width: 200.0,
            height: 24.0,
            ..WidgetPlacement::default()
        };
        let find = || {
            let content = window.contentView().expect("content");
            let found = content
                .subviews()
                .iter()
                .find_map(|view| view.downcast::<NSTextField>().ok());
            found.expect("a text field")
        };
        UiAdapter::lower_widget_placements(&adapter, id, &[field("ab")]).expect("lower");
        let shown = find();
        window.makeFirstResponder(Some(&shown));
        let editor = shown.currentEditor().expect("the field is being edited");
        editor.setSelectedRange(NSRange::new(2, 0));
        mark(&editor, "にほ", (2, 0));
        check(&mut ok, "native: a word composes", has_marked(&editor), &());
        let read = UiAdapter::native_widget_text(&adapter, id, widget);
        check(
            &mut ok,
            "native: the app is not told of it yet",
            read.is_none(),
            &read,
        );
        // The app changing anything on screen lowers every widget again.
        UiAdapter::lower_widget_placements(&adapter, id, &[field("ab")]).expect("lower");
        let editing = find().currentEditor();
        let marked = editing.as_ref().is_some_and(|editor| has_marked(editor));
        check(
            &mut ok,
            "native: the word survives the app redrawing",
            marked,
            &editing.is_some(),
        );
        if let Some(editor) = editing {
            insert(&editor, "日本");
            let read = UiAdapter::native_widget_text(&adapter, id, widget);
            check(
                &mut ok,
                "native: the finished word is the field's text",
                read.as_deref() == Some("ab日本"),
                &read,
            );
        }
        let _ = WindowAdapter::close_window(&adapter, id);
        ok
    }

    /// One key press or release, posted into this process's own queue.
    fn post(
        window: &NSWindow,
        code: u16,
        text: &str,
        plain: &str,
        flags: NSEventModifierFlags,
        down: bool,
        repeat: bool,
    ) {
        let kind = if down {
            NSEventType::KeyDown
        } else {
            NSEventType::KeyUp
        };
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::new(0.0, 0.0),
            flags,
            0.0,
            window.windowNumber(),
            None,
            &NSString::from_str(text),
            &NSString::from_str(plain),
            repeat,
            code,
        )
        .expect("a key event");
        let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("main thread"));
        app.postEvent_atStart(&event, false);
    }

    fn pump(adapter: &Adapter, id: WindowId) -> Vec<RawKeySample> {
        let mut samples = Vec::new();
        for _ in 0..6 {
            let _ = UiAdapter::pump_event_loop_once(adapter, id);
            samples.extend(adapter.drain_raw_key_input());
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        samples
    }

    /// Keys as a person types them without an input method: a letter, a
    /// letter held down, a capital, Space, the keys that edit, and shortcuts.
    fn plain_typing(adapter: &Adapter, id: WindowId, window: &NSWindow) -> Vec<RawKeySample> {
        let none = NSEventModifierFlags::empty();
        let shift = NSEventModifierFlags::Shift;
        let command = NSEventModifierFlags::Command;
        let control = NSEventModifierFlags::Control;
        let keys: [(u16, &str, &str, NSEventModifierFlags); 8] = [
            (0, "a", "a", none),
            (13, "w", "w", none),
            (0, "A", "A", shift),
            (49, " ", " ", none),
            (36, "\r", "\r", none),
            (51, "\u{7f}", "\u{7f}", none),
            (1, "s", "s", command),
            (2, "\u{4}", "d", control),
        ];
        let mut samples = Vec::new();
        for (code, text, plain, flags) in keys {
            post(window, code, text, plain, flags, true, false);
            samples.extend(pump(adapter, id));
            if code == 13 {
                // Held: a game walks, an editor types it again.
                for _ in 0..3 {
                    post(window, code, text, plain, flags, true, true);
                    samples.extend(pump(adapter, id));
                }
            }
            post(window, code, text, plain, flags, false, false);
            samples.extend(pump(adapter, id));
        }
        samples
    }

    /// A window the app draws, before and while it types into something.
    pub fn drawn_window() -> bool {
        let mut ok = true;
        let (adapter, id, window) = open();

        let before = plain_typing(&adapter, id, &window);
        check(
            &mut ok,
            "drawn: keys arrive with no typing on",
            before.len() == 19,
            &before.len(),
        );
        let caret = CaretArea {
            x: 40.0,
            y: 60.0,
            width: 1.0,
            height: 20.0,
        };
        let spot = TypingSpot {
            caret: Some(caret),
            drawn_by_app: true,
        };
        UiAdapter::set_typing(&adapter, id, Some(spot)).expect("typing");
        let during = plain_typing(&adapter, id, &window);
        check(
            &mut ok,
            "drawn: plain typing, repeat and shortcuts are the same while typing",
            before == during,
            &during
                .iter()
                .zip(&before)
                .filter(|(a, b)| a != b)
                .collect::<Vec<_>>(),
        );

        let client = window.firstResponder().expect("the typing view");
        let word = || UiAdapter::composing(&adapter, id);
        mark(&client, "にほ", (1, 1));
        let now = word();
        check(
            &mut ok,
            "drawn: the word is composed, its chosen part in bytes",
            now.as_ref()
                .is_some_and(|w| (w.text.as_str(), w.start, w.end) == ("にほ", 3, 6)),
            &now,
        );
        check(
            &mut ok,
            "drawn: nothing is typed yet",
            pump(&adapter, id).is_empty(),
            &(),
        );
        // The keys that walk the choices and take one belong to the word: an
        // app that heard this Return would send a form half typed.
        let mut heard = Vec::new();
        for (code, text) in [(125, "\u{f701}"), (123, "\u{f702}"), (36, "\r")] {
            for down in [true, false] {
                let none = NSEventModifierFlags::empty();
                post(&window, code, text, text, none, down, false);
                heard.extend(pump(&adapter, id));
            }
        }
        check(
            &mut ok,
            "drawn: while a word is composed its keys do not reach the app",
            heard.is_empty() && word().is_some(),
            &(&heard, word()),
        );
        // Where the list of choices opens: the caret, on the screen.
        // SAFETY: NSTextInputClient's own method and types; no range is read back.
        let at: NSRect = unsafe {
            msg_send![&*client, firstRectForCharacterRange: NSRange::new(0, 2),
                actualRange: std::ptr::null_mut::<NSRange>()]
        };
        let content = window.contentRectForFrameRect(window.frame());
        let top = content.origin.y + content.size.height;
        let seen = (
            at.origin.x - content.origin.x,
            top - at.origin.y - at.size.height,
        );
        check(
            &mut ok,
            "drawn: the list of choices opens at the caret",
            (seen.0 - 40.0).abs() < 1.0 && (seen.1 - 60.0).abs() < 1.0,
            &seen,
        );
        insert(&client, "日本");
        let typed = pump(&adapter, id);
        check(
            &mut ok,
            "drawn: the finished word is typed once, with no key",
            word().is_none()
                && typed.len() == 1
                && typed[0].is_text_only()
                && typed[0].text.as_deref() == Some("日本"),
            &typed,
        );
        mark(&client, "に", (1, 0));
        UiAdapter::end_composing(&adapter, id);
        check(
            &mut ok,
            "drawn: a word the app took is gone",
            word().is_none() && !has_marked(&client),
            &word(),
        );
        insert(&client, "👩‍🚀");
        let typed = pump(&adapter, id);
        check(
            &mut ok,
            "drawn: an emoji from the picker is typed",
            typed.len() == 1 && typed[0].text.as_deref() == Some("👩‍🚀"),
            &typed,
        );

        // An app that does not draw the word gets it shown for it.
        let shown = || {
            window
                .contentView()
                .expect("content")
                .subviews()
                .iter()
                .map(|view| view.subviews().len())
                .sum::<usize>()
        };
        let hidden = shown();
        let foot = TypingSpot::default();
        UiAdapter::set_typing(&adapter, id, Some(foot)).expect("typing");
        mark(&client, "にほ", (2, 0));
        check(
            &mut ok,
            "drawn: Krate shows the word when the app does not",
            shown() == hidden + 1,
            &(hidden, shown()),
        );

        UiAdapter::set_typing(&adapter, id, None).expect("typing");
        check(
            &mut ok,
            "drawn: stopping leaves no word and no view",
            word().is_none() && shown() == hidden,
            &word(),
        );
        let after = plain_typing(&adapter, id, &window);
        check(
            &mut ok,
            "drawn: keys are the same once typing stops",
            before == after,
            &after.len(),
        );
        let _ = WindowAdapter::close_window(&adapter, id);
        ok
    }
}
