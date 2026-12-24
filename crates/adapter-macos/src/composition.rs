//! Typing through an input method in a window the app draws (IC-1020).
//!
//! AppKit composes words only for a view that answers `NSTextInputClient`.
//! A drawn window has no such view, so a Japanese keyboard typed plain
//! letters into it. While the app is typing into something, the window
//! carries one small view of this kind as its first responder: the pump
//! hands it each key press, the input method composes through it, and what
//! comes out is the same key samples as before, plus the composing word.
//!
//! A window that is typing into nothing has no such view, and its keys take
//! exactly the path they always took: a game's held keys never open a list
//! of words.

use krate_adapter_common::composition::{CaretArea, Composing, TypingSpot};
use krate_adapter_common::ui::WindowId;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, Sel};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSColor, NSEvent, NSEventModifierFlags, NSFont, NSTextField, NSTextInputClient, NSView,
    NSWindow,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSMutableAttributedString, NSNotFound,
    NSNumber, NSPoint, NSRange, NSRangePointer, NSRect, NSSize, NSString, NSUInteger,
    NSUserDefaults,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// What one key press did to the text, as the input method told the view.
#[derive(Debug, Default)]
struct Handled {
    /// Text to put in, in order.
    texts: Vec<String>,
    /// The key was also a command (Return, an arrow, Backspace).
    commanded: bool,
}

#[derive(Debug, Default)]
struct State {
    word: Option<Composing>,
    spot: TypingSpot,
    /// Set while a key press is with the input method.
    handling: Option<Handled>,
    /// Keys the input method kept: their release and their repeats are not
    /// the app's either.
    kept: BTreeSet<u16>,
    /// What each key last typed, for its repeats.
    typed: BTreeMap<u16, String>,
}

struct Ivars {
    window: WindowId,
    state: RefCell<State>,
}

/// What becomes of a key press.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum KeyRoute {
    /// Nothing is being typed into: the key goes the way it always did.
    Plain,
    /// The key reaches the app, with this text.
    Typed(Option<String>),
    /// The input method kept it.
    Taken,
}

/// Decide what a press the input method has seen becomes: text delivered on
/// its own, and what the app hears of the key.
///
/// A plain letter is a key with its text, as without an input method. A key
/// that made, changed or finished a composing word is the input method's:
/// only the finished word goes on. Except a key that also did something once
/// the word was finished -- Return after a Korean word both ends the word and
/// the line -- which the app hears after the word.
fn route(composed_before: bool, composing_now: bool, handled: Handled) -> (Vec<String>, KeyRoute) {
    let Handled { texts, commanded } = handled;
    if !composed_before && !composing_now && texts.len() <= 1 {
        let text = texts.into_iter().next();
        return (Vec::new(), KeyRoute::Typed(text));
    }
    if commanded && !composing_now {
        return (texts, KeyRoute::Typed(None));
    }
    (texts, KeyRoute::Taken)
}

define_class!(
    // SAFETY:
    // - NSView asks nothing of a subclass that overrides only these methods.
    // - The view is main-thread-only, as every NSView is.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct KrateTypingView;

    // SAFETY: NSObjectProtocol has no additional safety requirements.
    unsafe impl NSObjectProtocol for KrateTypingView {}

    impl KrateTypingView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        // The app's drawing under this view is what a person clicks.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }

    // SAFETY: the signatures are NSTextInputClient's own.
    unsafe impl NSTextInputClient for KrateTypingView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, string: &AnyObject, _replacement: NSRange) {
            self.set_word(None);
            self.put_in(plain_text(string));
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command(&self, _selector: Sel) {
            // The key itself goes on to the app, which knows what Return or
            // an arrow does in it; answering here also stops the beep.
            if let Some(handled) = self.ivars().state.borrow_mut().handling.as_mut() {
                handled.commanded = true;
            }
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, string: &AnyObject, selected: NSRange, _replacement: NSRange) {
            self.set_word(Composing::from_utf16(
                plain_text(string),
                selected.location,
                selected.length,
            ));
        }

        /// The word is accepted as it stands.
        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            let word = self.ivars().state.borrow_mut().word.take();
            if let Some(word) = word {
                self.show_word();
                self.put_in(word.text);
            }
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            match &self.ivars().state.borrow().word {
                Some(word) => {
                    let (location, length) = word.chosen_utf16();
                    NSRange::new(location, length)
                }
                None => NSRange::new(0, 0),
            }
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            match &self.ivars().state.borrow().word {
                Some(word) => NSRange::new(0, word.text.encode_utf16().count()),
                None => NSRange::new(NSNotFound as usize, 0),
            }
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            self.ivars().state.borrow().word.is_some()
        }

        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn attributed_substring(
            &self,
            _range: NSRange,
            _actual: NSRangePointer,
        ) -> Option<Retained<NSAttributedString>> {
            // The app's own text is the app's; the input method is not told.
            None
        }

        #[unsafe(method_id(validAttributesForMarkedText))]
        fn valid_attributes(&self) -> Retained<NSArray<NSAttributedStringKey>> {
            NSArray::new()
        }

        /// Where the list of choices opens, in screen coordinates.
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _range: NSRange, _actual: NSRangePointer) -> NSRect {
            let Some(window) = self.window() else {
                return NSRect::ZERO;
            };
            window.convertRectToScreen(self.caret_in_window(&window))
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn character_index(&self, _point: NSPoint) -> NSUInteger {
            NSNotFound as usize
        }
    }
);

/// The characters of an NSString or an NSAttributedString.
fn plain_text(string: &AnyObject) -> String {
    if let Some(text) = string.downcast_ref::<NSAttributedString>() {
        return text.string().to_string();
    }
    string
        .downcast_ref::<NSString>()
        .map(|text| text.to_string())
        .unwrap_or_default()
}

impl KrateTypingView {
    fn new(mtm: MainThreadMarker, window: WindowId) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            state: RefCell::new(State::default()),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        // SAFETY: NSView's designated initializer, on a fresh allocation.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setWantsLayer(true);
        // Above the app's drawing, whose views are added again every frame.
        // SAFETY: a layer-backed view has a CALayer; zPosition is a CGFloat.
        unsafe {
            let layer: Option<Retained<AnyObject>> = msg_send![&*view, layer];
            if let Some(layer) = layer {
                let _: () = msg_send![&*layer, setZPosition: 1000.0f64];
            }
        }
        view
    }

    fn set_word(&self, word: Option<Composing>) {
        self.ivars().state.borrow_mut().word = word;
        self.show_word();
    }

    /// Text for the app: held until the key press that made it is judged, or
    /// at once when no key did (the emoji picker, dictation).
    fn put_in(&self, text: String) {
        if text.is_empty() {
            return;
        }
        let mut state = self.ivars().state.borrow_mut();
        match state.handling.as_mut() {
            Some(handled) => handled.texts.push(text),
            None => {
                drop(state);
                crate::appkit::push_typed_text(self.ivars().window, text);
            }
        }
    }

    /// The caret in the window's own coordinates, which run bottom-up. An app
    /// that never said where it is gets the bottom left corner.
    fn caret_in_window(&self, window: &NSWindow) -> NSRect {
        let height = crate::appkit::content_height(window);
        let caret = self.ivars().state.borrow().spot.caret.unwrap_or(CaretArea {
            x: 12.0,
            y: height as f32 - 36.0,
            width: 1.0,
            height: 22.0,
        });
        NSRect::new(
            NSPoint::new(
                f64::from(caret.x),
                height - f64::from(caret.y) - f64::from(caret.height),
            ),
            NSSize::new(
                f64::from(caret.width.max(1.0)),
                f64::from(caret.height.max(1.0)),
            ),
        )
    }

    /// Show the word at the caret for an app that does not draw it itself, so
    /// it is never typed blind. An app that does shows its own.
    fn show_word(&self) {
        let mtm = self.mtm();
        for old in self.subviews().iter() {
            old.removeFromSuperview();
        }
        let word = {
            let state = self.ivars().state.borrow();
            if state.spot.drawn_by_app {
                None
            } else {
                state.word.as_ref().map(|word| word.text.clone())
            }
        };
        let (Some(word), Some(window)) = (word, self.window()) else {
            self.setFrameSize(NSSize::new(1.0, 1.0));
            return;
        };
        let label = NSTextField::labelWithString(&NSString::from_str(&word), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(15.0)));
        label.setDrawsBackground(true);
        label.setBackgroundColor(Some(&NSColor::textBackgroundColor()));
        label.setAttributedStringValue(&underlined(&word));
        label.sizeToFit();
        let caret = self.caret_in_window(&window);
        self.setFrameOrigin(caret.origin);
        self.setFrameSize(label.frame().size);
        self.addSubview(&label);
    }
}

/// `text` with the single underline macOS puts under a composing word.
fn underlined(text: &str) -> Retained<NSAttributedString> {
    let text = NSString::from_str(text);
    let whole = NSRange::new(0, text.length());
    let out = NSMutableAttributedString::from_nsstring(&text);
    // SAFETY: NSUnderlineStyleAttributeName ("NSUnderline") takes an NSNumber
    // and NSFontAttributeName ("NSFont") an NSFont, over the string's range.
    unsafe {
        out.addAttribute_value_range(
            &NSString::from_str("NSUnderline"),
            &NSNumber::new_i32(1),
            whole,
        );
        out.addAttribute_value_range(
            &NSString::from_str("NSFont"),
            &NSFont::systemFontOfSize(15.0),
            whole,
        );
    }
    Retained::into_super(out)
}

thread_local! {
    static VIEWS: RefCell<BTreeMap<u64, Retained<KrateTypingView>>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// The window's typing view. Cloned out, so nothing is borrowed while AppKit
/// calls back into it.
fn view(window: WindowId) -> Option<Retained<KrateTypingView>> {
    VIEWS.with(|views| views.borrow().get(&window.get()).cloned())
}

/// Start, move or stop typing in a window.
pub(crate) fn set_typing(native: &NSWindow, window: WindowId, spot: Option<TypingSpot>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(spot) = spot else {
        let gone = VIEWS.with(|views| views.borrow_mut().remove(&window.get()));
        if let Some(view) = gone {
            forget_word(&view);
            if is_first_responder(native, &view) {
                native.makeFirstResponder(None);
            }
            view.removeFromSuperview();
        }
        return;
    };
    let view = match view(window) {
        Some(view) => view,
        None => {
            // Holding a key repeats it here, as in every drawn window until
            // now, instead of offering accents: a person's own setting, if
            // they made one, still wins.
            keys_repeat();
            let view = KrateTypingView::new(mtm, window);
            if let Some(content) = native.contentView() {
                content.addSubview(&view);
            }
            VIEWS.with(|views| views.borrow_mut().insert(window.get(), view.clone()));
            view
        }
    };
    let moved = {
        let mut state = view.ivars().state.borrow_mut();
        std::mem::replace(&mut state.spot, spot) != spot
    };
    if moved {
        view.show_word();
        if let Some(context) = view.inputContext() {
            context.invalidateCharacterCoordinates();
        }
    }
    hold_focus(native, &view);
}

/// Hold-for-accents off by default for this process, as terminals and editors
/// that draw their own text do.
fn keys_repeat() {
    let key = NSString::from_str("ApplePressAndHoldEnabled");
    let off = NSNumber::new_bool(false);
    let defaults =
        objc2_foundation::NSDictionary::<NSString, AnyObject>::from_slices(&[&*key], &[&**off]);
    // SAFETY: a dictionary of an NSString key and an NSNumber value.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&defaults) };
}

fn is_first_responder(native: &NSWindow, view: &KrateTypingView) -> bool {
    native.firstResponder().is_some_and(|responder| {
        std::ptr::eq(
            Retained::as_ptr(&responder).cast::<AnyObject>(),
            (view as *const KrateTypingView).cast::<AnyObject>(),
        )
    })
}

/// Make the view the one the input method types into, unless a real control
/// or a web page in the window has the keyboard.
fn hold_focus(native: &NSWindow, view: &KrateTypingView) -> bool {
    if is_first_responder(native, view) {
        return true;
    }
    let free = native
        .firstResponder()
        .is_none_or(|responder| responder.downcast_ref::<NSWindow>().is_some());
    free && native.makeFirstResponder(Some(view))
}

/// Drop the word, here and in the input method.
fn forget_word(view: &KrateTypingView) {
    let had = view.ivars().state.borrow_mut().word.take().is_some();
    if had {
        if let Some(context) = view.inputContext() {
            context.discardMarkedText();
        }
        view.show_word();
    }
}

/// The word being composed in a window.
pub(crate) fn composing(window: WindowId) -> Option<Composing> {
    view(window).and_then(|view| view.ivars().state.borrow().word.clone())
}

/// The caller has the word, or wants none: the input method forgets it.
pub(crate) fn end_composing(window: WindowId) {
    if let Some(view) = view(window) {
        forget_word(&view);
    }
}

/// Hand a key event to the input method, if the window is typing.
///
/// Shortcuts never go: Command is the app's or the menu's, and Control types
/// nothing, except while a word is composed, when both of the Mac's Japanese
/// keyboards use it to choose. A key held down repeats what it typed without
/// asking again.
pub(crate) fn key(native: &NSWindow, window: WindowId, event: &NSEvent, pressed: bool) -> KeyRoute {
    let Some(view) = view(window) else {
        return KeyRoute::Plain;
    };
    let code = event.keyCode();
    if !pressed {
        return if view.ivars().state.borrow_mut().kept.remove(&code) {
            KeyRoute::Taken
        } else {
            KeyRoute::Plain
        };
    }
    let flags = event.modifierFlags();
    if flags.contains(NSEventModifierFlags::Command) {
        return KeyRoute::Plain;
    }
    let before = view.ivars().state.borrow().word.is_some();
    if !before {
        if flags.contains(NSEventModifierFlags::Control) {
            return KeyRoute::Plain;
        }
        if event.isARepeat() {
            let state = view.ivars().state.borrow();
            if state.kept.contains(&code) {
                return KeyRoute::Taken;
            }
            return match state.typed.get(&code) {
                Some(text) => KeyRoute::Typed(Some(text.clone())),
                None => KeyRoute::Plain,
            };
        }
    }
    if !hold_focus(native, &view) {
        return KeyRoute::Plain;
    }
    let Some(context) = view.inputContext() else {
        return KeyRoute::Plain;
    };
    view.ivars().state.borrow_mut().handling = Some(Handled::default());
    context.handleEvent(event);
    let (handled, now) = {
        let mut state = view.ivars().state.borrow_mut();
        (
            state.handling.take().unwrap_or_default(),
            state.word.is_some(),
        )
    };
    let (texts, outcome) = route(before, now, handled);
    {
        let mut state = view.ivars().state.borrow_mut();
        state.kept.remove(&code);
        state.typed.remove(&code);
        match &outcome {
            KeyRoute::Taken => {
                state.kept.insert(code);
            }
            KeyRoute::Typed(Some(text)) => {
                state.typed.insert(code, text.clone());
            }
            _ => {}
        }
    }
    for text in texts {
        crate::appkit::push_typed_text(window, text);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handled(texts: &[&str], commanded: bool) -> Handled {
        Handled {
            texts: texts.iter().map(|t| t.to_string()).collect(),
            commanded,
        }
    }

    #[test]
    fn a_plain_key_is_the_key_with_its_text() {
        let (alone, key) = route(false, false, handled(&["a"], false));
        assert!(alone.is_empty());
        assert_eq!(key, KeyRoute::Typed(Some("a".into())));
        // Return, Backspace, an arrow: a key with no text.
        let (alone, key) = route(false, false, handled(&[], true));
        assert!(alone.is_empty());
        assert_eq!(key, KeyRoute::Typed(None));
    }

    #[test]
    fn a_key_that_composes_is_not_the_apps() {
        // The first letter of a word, a letter inside it, the arrow that
        // walks the choices, and Return taking one.
        assert_eq!(route(false, true, handled(&[], false)).1, KeyRoute::Taken);
        assert_eq!(route(true, true, handled(&[], false)).1, KeyRoute::Taken);
        assert_eq!(route(true, true, handled(&[], true)).1, KeyRoute::Taken);
        let (alone, key) = route(true, false, handled(&["日本"], false));
        assert_eq!(alone, ["日本"]);
        assert_eq!(key, KeyRoute::Taken);
        // Escape or Backspace emptied the word.
        assert_eq!(route(true, false, handled(&[], false)).1, KeyRoute::Taken);
    }

    #[test]
    fn return_after_a_korean_word_ends_the_word_and_the_line() {
        let (alone, key) = route(true, false, handled(&["한"], true));
        assert_eq!(alone, ["한"]);
        assert_eq!(key, KeyRoute::Typed(None));
    }

    #[test]
    fn the_next_syllable_starts_as_the_last_one_lands() {
        let (alone, key) = route(true, true, handled(&["하"], false));
        assert_eq!(alone, ["하"]);
        assert_eq!(key, KeyRoute::Taken);
    }
}
