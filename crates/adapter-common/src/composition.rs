//! Words an input method is still composing (IC-1020).
//!
//! Japanese, Chinese and Korean are typed in two steps: the person types the
//! sound, sees the word underlined where it will go, and picks the characters.
//! A dead key (the accent, then the letter) is the same thing in one step.
//! This module holds the shape of such a word and the arithmetic every host
//! shares; each adapter fills it from its own system.

/// A word the input method is still composing. Nothing of it is in the app's
/// text yet: the finished word arrives as typed text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Composing {
    /// The word as it stands, to draw underlined at the caret.
    pub text: String,
    /// Where the part being chosen starts, in bytes of `text`.
    pub start: u32,
    /// Where it ends. Equal to `start` when that is only a caret.
    pub end: u32,
}

impl Composing {
    /// A composing word with its chosen part in bytes, clamped to `text` and
    /// to whole characters. `None` when there is no word.
    pub fn new(text: impl Into<String>, start: usize, end: usize) -> Option<Self> {
        let text = text.into();
        if text.is_empty() {
            return None;
        }
        let start = char_floor(&text, start);
        let end = char_floor(&text, end).max(start);
        Some(Self {
            start: start as u32,
            end: end as u32,
            text,
        })
    }

    /// The same, from a system that counts in UTF-16 units (AppKit, the web,
    /// Android): where the chosen part starts and how long it is.
    pub fn from_utf16(text: impl Into<String>, location: usize, length: usize) -> Option<Self> {
        let text = text.into();
        let start = utf8_offset(&text, location);
        let end = utf8_offset(&text, location.saturating_add(length));
        Self::new(text, start, end)
    }

    /// The chosen part in UTF-16 units: where it starts and how long it is.
    pub fn chosen_utf16(&self) -> (usize, usize) {
        let units = |to: u32| {
            self.text
                .get(..to as usize)
                .unwrap_or(&self.text)
                .encode_utf16()
                .count()
        };
        let start = units(self.start);
        (start, units(self.end) - start)
    }
}

/// Where the caret is in a window, in logical pixels from the top left of its
/// content: the system's list of choices opens beside it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CaretArea {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// What a window is typing into, told to the adapter so the input method can
/// compose there.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TypingSpot {
    /// Where the caret is, when it is known.
    pub caret: Option<CaretArea>,
    /// The app draws the composing word itself (`krate:ui/composition`).
    pub drawn_by_app: bool,
}

/// The largest character boundary of `text` at or before `at` bytes.
pub fn char_floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// A UTF-16 offset into `text` as a byte offset, clamped to its end. An offset
/// inside a surrogate pair lands before the character.
pub fn utf8_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (at, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > utf16 {
            return at;
        }
    }
    text.len()
}

/// A field's text with the composing word put in at `cursor` (bytes; the end
/// when the field has no caret of its own), and where in it the word is.
pub fn splice(label: &str, cursor: Option<u32>, composing: &Composing) -> (String, (u32, u32)) {
    let at = char_floor(label, cursor.map_or(label.len(), |c| c as usize));
    let mut out = String::with_capacity(label.len() + composing.text.len());
    out.push_str(&label[..at]);
    out.push_str(&composing.text);
    out.push_str(&label[at..]);
    (out, (at as u32, (at + composing.text.len()) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_from_a_utf16_system_land_on_whole_characters() {
        // Three bytes each and one unit each; the emoji is four and two.
        let c = Composing::from_utf16("にほ😀ん", 1, 3).expect("a word");
        assert_eq!((c.start, c.end), (3, 10));
        assert_eq!(c.chosen_utf16(), (1, 3));
        // Inside the emoji's pair, and past the end.
        assert_eq!(utf8_offset("にほ😀ん", 3), 6);
        assert_eq!(utf8_offset("にほ😀ん", 99), 13);
        assert_eq!(Composing::from_utf16("", 0, 0), None);
        let past = Composing::new("にほ", 4, 99).expect("a word");
        assert_eq!((past.start, past.end), (3, 6));
    }

    #[test]
    fn the_word_goes_in_at_the_caret_or_the_end() {
        let word = Composing::new("にほ", 6, 6).expect("a word");
        assert_eq!(
            splice("ab cd", Some(3), &word),
            ("ab にほcd".into(), (3, 9))
        );
        assert_eq!(splice("ab", None, &word), ("abにほ".into(), (2, 8)));
        // A caret inside a character does not split it.
        assert_eq!(splice("本x", Some(1), &word), ("にほ本x".into(), (0, 6)));
        assert_eq!(splice("ab", Some(99), &word).1, (2, 8));
    }
}
