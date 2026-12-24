// Two Lines: a note with a title, for typing Japanese, Chinese, Korean and
// accents (krate:ui/composition, IC-1020). The title is Krate's own text
// field, which shows the word being composed by itself. The note under it is
// drawn by the app on a canvas: it says where its caret is, asks for the
// word, and draws it underlined with the part being chosen thicker.
//
//   krate run composition-probe.krate            type in both
//   krate run composition-probe.krate -- plain   the note never says where
//                                                its caret is: Krate shows
//                                                the word at the foot
//
// A click in the note types into it; a click on the title types there.
// Enter ends a line of the note, Escape puts the keyboard away.
#![no_std]
extern crate alloc;

use alloc::format;
use alloc::string::String;
use krate::gfx::{canvas2d, types as gfx};
use krate::layout::{Field, Rect, Said, Screen};
use krate::ui::composition::{self, ComposingText};
use krate::{
    io::{args, stdio},
    ui::{
        events, text_entry, tree,
        types::{self, Event},
        window,
    },
    Guest,
};

const TITLE: u64 = 2;
const NOTE: u64 = 3;
const TEXT: f32 = 20.0;
const LINE: f32 = 32.0;

fn say(line: &str) {
    let out = stdio::stdout();
    let _ = out.write(line.as_bytes());
    let _ = out.write(b"\n");
}

fn node(id: u64, parent: Option<u64>, kind: types::WidgetKind) -> types::WidgetNode {
    types::WidgetNode {
        id,
        parent,
        kind,
        label: None,
        role: None,
        style: types::Style {
            width: None,
            height: None,
            grow: 1.0,
            padding: 0.0,
            text: None,
            place: None,
            box_: None,
        },
        checked: None,
        value: None,
        selected: None,
        text_cursor: None,
    }
}

fn show_title(win: u64, title: &str) {
    let mut field = node(TITLE, Some(1), types::WidgetKind::TextField);
    field.label = Some(String::from(title));
    field.style.height = Some(40.0);
    field.style.grow = 0.0;
    let _ = tree::upsert_node(win, &field);
}

fn plain_style() -> gfx::TextStyle {
    gfx::TextStyle {
        weight: 400,
        italic: false,
        letter_spacing: 0.0,
        family: gfx::FontFamily::Sans,
    }
}

fn width(canvas: u64, text: &str) -> f32 {
    canvas2d::measure_text_styled(canvas, text, TEXT, plain_style()).map_or(0.0, |m| m.width)
}

/// Draw the note, and say where its caret is. `word` goes in at the caret:
/// it is on screen and not in the text.
fn draw(
    win: u64,
    canvas: u64,
    note: &Field,
    typing: bool,
    word: Option<&ComposingText>,
    says_caret: bool,
) -> Result<(), gfx::GfxError> {
    let screen = Screen::of(win);
    let colors = screen.look.palette();
    let size = canvas2d::canvas_size(canvas)?;
    // Inside the canvas, which starts under the title.
    let area = Rect::new(20.0, 16.0, size.width - 40.0, size.height - 32.0);
    let top = screen.height - size.height;
    canvas2d::clear(canvas, colors.background)?;

    let before = &note.text[..note.caret];
    let row = before.matches('\n').count();
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let caret_y = area.y + row as f32 * LINE;
    let word_x = area.x + width(canvas, &before[start..]);
    let word_text = word.map_or("", |w| w.text.as_str());

    let rule = |x: f32, w: f32, thick: f32| {
        let at = gfx::Rect { x, y: caret_y + LINE - 6.0, width: w, height: thick };
        canvas2d::fill_rect(canvas, at, colors.ink)
    };
    let mut shown = String::from(before);
    shown.push_str(word_text);
    shown.push_str(&note.text[note.caret..]);
    for (i, line) in shown.split('\n').enumerate() {
        let at = gfx::Point { x: area.x, y: area.y + i as f32 * LINE + TEXT };
        canvas2d::draw_text_styled(canvas, line, at, TEXT, colors.ink, plain_style())?;
    }
    if note.text.is_empty() && word.is_none() {
        let at = gfx::Point { x: area.x, y: area.y + TEXT };
        canvas2d::draw_text_styled(canvas, "Click here and write", at, TEXT, colors.muted, plain_style())?;
    }
    let mut caret_x = word_x;
    if let Some(word) = word {
        rule(word_x, width(canvas, word_text), 1.0)?;
        let (from, to) = (word.start as usize, word.end as usize);
        let from_x = word_x + width(canvas, &word_text[..from]);
        let to_x = word_x + width(canvas, &word_text[..to]);
        if to > from {
            rule(from_x, to_x - from_x, 3.0)?;
        }
        caret_x = to_x;
    }
    if typing {
        let bar = gfx::Rect { x: caret_x, y: caret_y, width: 2.0, height: LINE - 6.0 };
        canvas2d::fill_rect(canvas, bar, colors.accent)?;
        if says_caret {
            // The list of choices opens under the word, in the window's own
            // coordinates.
            composition::set_caret(win, word_x, top + caret_y, 2.0, LINE - 6.0);
        }
    }
    canvas2d::present(canvas)?;

    let mut said = Said::new();
    said.field(Rect::new(area.x, top + area.y, area.w, area.h), "Note", &note.text);
    if let Some(word) = word {
        let line = format!("Composing {} [{}-{}]", word.text, word.start, word.end);
        said.text(Rect::new(area.x, top + area.y + area.h - 24.0, area.w, 24.0), &line);
    }
    said.send(win);
    Ok(())
}

/// The word goes into the note as it stands.
fn take(win: u64, note: &mut Field) {
    let word = composition::finish(win);
    if !word.is_empty() {
        note.insert(&word);
    }
}

/// Done typing in the note: the word goes in, then the keyboard goes away.
fn stop(win: u64, note: &mut Field) {
    take(win, note);
    text_entry::stop(win);
}

struct Component;

impl Guest for Component {
    fn run() -> i32 {
        let says_caret = !args::raw().split('\n').any(|a| a == "plain");
        let Ok(win) = window::create("Two Lines", types::WindowSize { width: 480, height: 300 })
        else {
            return 1;
        };
        let mut title = String::new();
        let mut note = Field::new(true);
        let mut typing = false;
        let mut seen = String::new();
        let _ = tree::set_root(win, &node(1, None, types::WidgetKind::Stack));
        show_title(win, &title);
        let _ = tree::upsert_node(win, &node(NOTE, Some(1), types::WidgetKind::Canvas));
        let Ok(canvas) = canvas2d::bind(win, NOTE) else {
            return 1;
        };
        let _ = window::show(win);
        loop {
            let word = if typing && says_caret { composition::composing(win) } else { None };
            let _ = draw(win, canvas, &note, typing, word.as_ref(), says_caret);
            // What the app was told, for a check that reads what it prints.
            let now = word.map_or(String::new(), |w| format!("{} [{}-{}]", w.text, w.start, w.end));
            if now != seen {
                say(&format!("composing:{now}"));
                seen = now;
            }
            // Returns none when the word changed: the loop draws it again.
            let mut next = events::wait(None);
            while let Some(event) = next {
                match event {
                    Event::CloseRequested(_) => {
                        say(&format!("title:{title}"));
                        say(&format!("note:{}", note.text.replace('\n', "|")));
                        let _ = window::close(win);
                        return 0;
                    }
                    Event::Pointer(p) if p.pressed => {
                        if p.widget == Some(TITLE) {
                            if typing {
                                stop(win, &mut note);
                                typing = false;
                            }
                        } else if typing {
                            // A click somewhere else in the text takes the
                            // word as it stands.
                            take(win, &mut note);
                            say(&format!("note:{}", note.text.replace('\n', "|")));
                        } else {
                            text_entry::start(win);
                            typing = true;
                        }
                    }
                    Event::TextInput(text) => {
                        say(&format!("typed {}:{text}", if typing { "note" } else { "title" }));
                        if typing {
                            note.insert(&text);
                        } else {
                            title.push_str(&text);
                            show_title(win, &title);
                        }
                    }
                    Event::TextChanged(change) if change.widget == TITLE => {
                        title = change.text;
                    }
                    Event::Key(k) if k.pressed => {
                        say(&format!("key:{}", k.key));
                        if !typing {
                            if k.key == "Backspace" && title.pop().is_some() {
                                show_title(win, &title);
                            }
                        } else if k.key == "Escape" {
                            stop(win, &mut note);
                            typing = false;
                        } else {
                            let m = k.modifiers;
                            note.key_with(&k.key, m.shift, m.meta || m.control);
                        }
                    }
                    _ => {}
                }
                next = events::poll();
            }
        }
    }
}

krate::export!(Component);
