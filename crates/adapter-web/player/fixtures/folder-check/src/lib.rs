//! Folder Check -- the browser Player's proof of an app's own folder and
//! the folder dialog (IC-1010, crates/adapter-web/player/folder-proof.mjs).
//!
//! Each outcome is one `fc <what>=<answer>` line on stdout, which the proof
//! reads:
//!
//! - `kept`: what the last run saved (`none` on the first run), so a second
//!   open proves the app's folder outlives the tab;
//! - its own folder: a note written through a temporary file and renamed,
//!   3 MB written in small pieces and read back in others, a seek, a list,
//!   a folder made and a non-empty one refused, and the refusals the
//!   desktop gives (`..`, a path outside its grant);
//! - the folder dialog: the chosen folder listed, a nested file and a big
//!   file read (whole and by seeking), and a write into it refused -- a
//!   folder picked in a tab is read, never written.

#![no_std]
extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use krate::bindings::krate::fs::files as fs;
use krate::fs::{FileExt, FsError, OpenMode};
use krate::io::stdio;
use krate::ui::dialog::{self, UiError};
use krate::ui::{tree, types, window};

struct Component;

/// FNV-1a, 64 bits: the proof computes the same over the bytes it gave.
fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn fs_error(e: &FsError) -> String {
    match e {
        FsError::NotFound => String::from("not-found"),
        FsError::PermissionDenied => String::from("permission-denied"),
        FsError::AlreadyExists => String::from("already-exists"),
        FsError::InvalidPath => String::from("invalid-path"),
        FsError::NotADirectory => String::from("not-a-directory"),
        FsError::IsADirectory => String::from("is-a-directory"),
        FsError::Io(_) => String::from("io"),
    }
}

fn ui_error(e: &UiError) -> String {
    match e {
        UiError::PermissionDenied => String::from("permission-denied"),
        UiError::InvalidWindow => String::from("invalid-window"),
        UiError::InvalidWidget => String::from("invalid-widget"),
        UiError::Unsupported(w) => format!("unsupported: {w}"),
        UiError::Platform(w) => format!("platform: {w}"),
    }
}

fn say(what: &str, answer: String) {
    let _ = stdio::println(&format!("fc {what}={answer}"));
}

fn read_all(path: &str) -> Result<Vec<u8>, FsError> {
    fs::open(path, OpenMode::Read)?.read_to_end()
}

/// The 3 MB pattern: every byte known, none repeating within a window.
fn pattern(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(31) ^ (i >> 9)) as u8)
        .collect()
}

fn own_folder() {
    let kept = read_all("notes/kept.txt").map(|b| String::from_utf8_lossy(&b).into_owned());
    let runs = match &kept {
        Ok(text) => text
            .trim()
            .strip_prefix("run ")
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0),
        Err(_) => 0,
    };
    say("kept", kept.unwrap_or_else(|e| fs_error(&e)));
    // Saved through a temporary file and a rename, as an editor saves.
    let note = format!("run {}", runs + 1);
    let saved = fs::open("notes/tmp.txt", OpenMode::Write)
        .and_then(|f| f.write_all(note.as_bytes()))
        .and_then(|_| fs::rename("notes/tmp.txt", "notes/kept.txt"))
        .and_then(|_| read_all("notes/kept.txt"));
    say(
        "saved",
        saved
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "tmp-gone",
        fs::stat("notes/tmp.txt")
            .map(|_| String::from("no"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    // Big: written in 100 KB pieces, read back in 70 KB pieces.
    let big = pattern(3 * 1024 * 1024);
    let wrote = fs::open("notes/data/big.bin", OpenMode::Write).and_then(|f| {
        for piece in big.chunks(100 * 1024) {
            f.write_all(piece)?;
        }
        Ok(())
    });
    say(
        "big-write",
        wrote
            .map(|_| String::from("ok"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    let back = fs::open("notes/data/big.bin", OpenMode::Read).and_then(|f| {
        let mut out = Vec::new();
        loop {
            let piece = f.read(70 * 1024)?;
            if piece.is_empty() {
                break;
            }
            out.extend_from_slice(&piece);
        }
        f.seek_set(2_000_000)?;
        let at = f.read(8)?;
        let size = f.stat()?.size;
        Ok((out, at, size))
    });
    say(
        "big-read",
        match back {
            Ok((out, at, size)) => format!(
                "size={size} same={} seek={}",
                out == big,
                at.as_slice() == &big[2_000_000..2_000_008]
            ),
            Err(e) => fs_error(&e),
        },
    );
    let mkdir = fs::mkdir("notes/sub")
        .map(|_| String::from("ok"))
        .unwrap_or_else(|e| fs_error(&e));
    say("mkdir", mkdir);
    say(
        "list",
        fs::list("notes")
            .map(|n| n.join(","))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "rmdir-full",
        fs::remove_dir("notes/data")
            .map(|_| String::from("removed"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "parent",
        fs::open("../escape.txt", OpenMode::Read)
            .map(|_| String::from("opened"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "outside",
        fs::open("other.txt", OpenMode::Write)
            .map(|_| String::from("opened"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "missing",
        fs::stat("notes/never.txt")
            .map(|_| String::from("found"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
}

fn picked_folder(win: u64) {
    let chosen = match dialog::open_folder(win, "Choose the test folder") {
        Ok(Some(c)) => c,
        Ok(None) => return say("folder", String::from("none")),
        Err(e) => return say("folder", ui_error(&e)),
    };
    let root = format!("picked/{}", chosen.token);
    say("folder", chosen.name.clone());
    say(
        "folder-list",
        fs::list(&root)
            .map(|n| n.join(","))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "folder-a",
        read_all(&format!("{root}/a.txt"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "folder-nested",
        read_all(&format!("{root}/sub/deeper/b.txt"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "folder-sub",
        fs::stat(&format!("{root}/sub"))
            .map(|s| format!("dir={}", s.is_dir))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    let big = fs::open(&format!("{root}/big.bin"), OpenMode::Read).and_then(|f| {
        let all = f.read_to_end()?;
        f.seek_set(1_500_000)?;
        let at = f.read(4)?;
        Ok((all, at))
    });
    say(
        "folder-big",
        match big {
            Ok((all, at)) => format!("len={} fnv={} at1500000={}", all.len(), fnv(&all), fnv(&at)),
            Err(e) => fs_error(&e),
        },
    );
    say(
        "folder-write",
        fs::open(&format!("{root}/new.txt"), OpenMode::Write)
            .map(|_| String::from("opened"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
    say(
        "folder-escape",
        fs::list(&format!("{root}/../.."))
            .map(|_| String::from("listed"))
            .unwrap_or_else(|e| fs_error(&e)),
    );
}

impl krate::Guest for Component {
    fn run() -> i32 {
        let Ok(win) = window::create(
            "Folder Check",
            types::WindowSize {
                width: 360,
                height: 240,
            },
        ) else {
            return 1;
        };
        let root = types::WidgetNode {
            id: 1,
            parent: None,
            kind: types::WidgetKind::Text,
            label: Some(String::from("Folder Check")),
            role: None,
            style: types::Style {
                width: None,
                height: None,
                grow: 1.0,
                padding: 16.0,
                text: None,
                place: None,
                box_: None,
            },
            checked: None,
            value: None,
            selected: None,
            text_cursor: None,
        };
        if tree::set_root(win, &root).is_err() {
            return 2;
        }
        own_folder();
        picked_folder(win);
        let _ = stdio::println("fc done=yes");
        let _ = window::close(win);
        0
    }
}

krate::export!(Component);
