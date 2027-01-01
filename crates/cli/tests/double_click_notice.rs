//! A double-clicked app that does not open says why on screen (K-1116).
//!
//! These run the real binary the way a double-click does -- a launcher with
//! no arguments, `open-app`, `run --consent` -- with `KRATE_TEST_NOTICE`
//! standing in for the dialog: the binary writes what it would have shown to
//! that file instead of opening a window. So the test proves the path
//! reaches the dialog and what the dialog says, with no screen.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn krate() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_krate"));
    command.env("KRATE_TEST_WATCHDOG_SECS", "120");
    command
}

/// A person's machine: its own home, nothing of this one's. Its stderr goes
/// nowhere, as a double-click's does: a dialog is only for when nobody can
/// read stderr, and a test reading it would rightly get none (K-240).
fn isolated(mut command: Command, home: &Path, notice: &Path) -> Command {
    command
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("APPDATA", home.join("AppData"))
        .env("KRATE_TEST_NOTICE", notice)
        .env_remove("KRATE_OPENED_BY")
        .stderr(std::process::Stdio::null());
    command
}

fn notice(path: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(serde_json::from_str(&text).expect("the notice is JSON"))
}

fn said(out: &Output) -> String {
    format!(
        "status {:?}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    )
}

/// It ended by exiting with this code, never by a signal: a SIGABRT has no
/// exit code at all.
fn exited_with(out: &Output, code: i32) {
    assert_eq!(out.status.code(), Some(code), "{}", said(out));
}

/// A file past the size this Krate opens, without the disk: sparse.
#[cfg(target_os = "macos")]
fn too_large(path: &Path) {
    let file = std::fs::File::create(path).expect("create");
    file.set_len(krate_bundle::LOCAL_LIMITS.bundle_bytes + 1)
        .expect("a sparse file");
}

fn damaged(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.krate"));
    std::fs::write(&path, b"this is not a zip archive at all").expect("write");
    path
}

/// The Veloren case: a launcher in ~/.krate/launchers, opened from the Dock
/// or Finder (no arguments), whose app is bigger than this Krate opens.
/// It says "needs a newer Krate", offers Update Krate, and exits; the
/// numbers stay on stderr, out of the dialog.
#[cfg(target_os = "macos")]
#[test]
fn a_launcher_whose_app_is_too_large_says_update_krate() {
    let dir = tempfile::tempdir().expect("temp");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let app = home.join(".krate/launchers/Veloren.app/Contents");
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    std::fs::create_dir_all(app.join("Resources")).unwrap();
    let engine = app.join("MacOS/Veloren");
    if std::fs::hard_link(env!("CARGO_BIN_EXE_krate"), &engine).is_err() {
        std::fs::copy(env!("CARGO_BIN_EXE_krate"), &engine).expect("the engine");
    }
    too_large(&app.join("Resources/app.krate"));
    let shown = dir.path().join("notice.json");

    let mut launcher = Command::new(&engine);
    launcher.env("KRATE_TEST_WATCHDOG_SECS", "120");
    let out = isolated(launcher, &home, &shown).output().expect("launch");

    exited_with(&out, 1);
    let notice = notice(&shown).unwrap_or_else(|| panic!("no dialog was shown\n{}", said(&out)));
    assert_eq!(notice["title"], "Veloren needs a newer Krate", "{notice}");
    assert_eq!(notice["fix"]["label"], "Update Krate", "{notice}");
    assert_eq!(notice["fix"]["url"], "https://krate.tech/open", "{notice}");
    let body = notice["body"].as_str().unwrap();
    assert!(
        !body.chars().any(|c| c.is_ascii_digit()),
        "no byte counts in front of a person: {body}"
    );
    // Run from a terminal, the same launcher gives the exact reason on
    // stderr, and no dialog.
    std::fs::remove_file(&shown).expect("the first notice");
    let mut watched = Command::new(&engine);
    watched.env("KRATE_TEST_WATCHDOG_SECS", "120");
    let out = isolated(watched, &home, &shown)
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("launch");
    exited_with(&out, 1);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Update Krate to open it"),
        "{}",
        said(&out)
    );
    assert!(!shown.exists(), "a read stderr got a dialog");
}

/// A damaged file double-clicked in Finder (`open-app`) says so, with no
/// update button: updating fixes nothing.
#[cfg(target_os = "macos")]
#[test]
fn a_damaged_app_opened_from_finder_says_it_is_damaged() {
    let dir = tempfile::tempdir().expect("temp");
    let bundle = damaged(dir.path(), "Notes");
    let shown = dir.path().join("notice.json");
    let out = isolated(krate(), dir.path(), &shown)
        .arg("open-app")
        .arg(&bundle)
        .output()
        .expect("open-app");
    exited_with(&out, 1);
    let notice = notice(&shown).unwrap_or_else(|| panic!("no dialog was shown\n{}", said(&out)));
    assert_eq!(notice["title"], "Notes is damaged", "{notice}");
    assert!(notice["fix"].is_null(), "{notice}");
}

/// Studio opens a double-clicked file with `krate launch`, which builds the
/// launcher: a file it cannot open is shown there too, before any
/// launcher exists.
#[cfg(target_os = "macos")]
#[test]
fn a_damaged_app_handed_to_launch_says_it_is_damaged() {
    let dir = tempfile::tempdir().expect("temp");
    let bundle = damaged(dir.path(), "Notes");
    let shown = dir.path().join("notice.json");
    let out = isolated(krate(), dir.path(), &shown)
        .arg("launch")
        .arg(&bundle)
        .output()
        .expect("launch");
    exited_with(&out, 1);
    let notice = notice(&shown).unwrap_or_else(|| panic!("no dialog was shown\n{}", said(&out)));
    assert_eq!(notice["title"], "Notes is damaged", "{notice}");
    assert!(
        !dir.path()
            .join(".krate/launchers")
            .join("Notes.app")
            .exists(),
        "no launcher for a file that does not open"
    );
}

/// The Windows opener and a Linux menu entry run `krate run --consent`:
/// the same refusal reaches the same dialog there.
#[test]
fn a_window_door_run_that_is_refused_shows_a_dialog() {
    let dir = tempfile::tempdir().expect("temp");
    let bundle = damaged(dir.path(), "Notes");
    let shown = dir.path().join("notice.json");
    let out = isolated(krate(), dir.path(), &shown)
        .arg("run")
        .arg("--consent")
        .arg(&bundle)
        .output()
        .expect("run");
    exited_with(&out, 1);
    let notice = notice(&shown).unwrap_or_else(|| panic!("no dialog was shown\n{}", said(&out)));
    assert_eq!(notice["title"], "Notes is damaged", "{notice}");
}

/// The same refusal in a terminal is a line on stderr and nothing else.
/// (On Windows a run with nobody reading stderr has always had a dialog,
/// for every command; there the stand-in counts as nobody reading.)
#[cfg(not(windows))]
#[test]
fn a_terminal_run_never_shows_a_dialog() {
    let dir = tempfile::tempdir().expect("temp");
    let bundle = damaged(dir.path(), "Notes");
    let shown = dir.path().join("notice.json");
    let out = isolated(krate(), dir.path(), &shown)
        .stderr(std::process::Stdio::piped())
        .arg("run")
        .arg(&bundle)
        .output()
        .expect("run");
    exited_with(&out, 1);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("damaged"),
        "{}",
        said(&out)
    );
    assert!(
        notice(&shown).is_none(),
        "a terminal run showed a dialog: {:?}",
        notice(&shown)
    );
}

/// A panic on the double-click path used to be a crash report and nothing
/// on screen. Now what it said is shown before the process ends.
#[test]
fn a_panic_on_a_double_click_is_shown_before_the_process_ends() {
    let dir = tempfile::tempdir().expect("temp");
    let bundle = damaged(dir.path(), "Notes");
    let shown = dir.path().join("notice.json");
    let out = isolated(krate(), dir.path(), &shown)
        .env("KRATE_TEST_PANIC_ON_OPEN", "1")
        .arg("run")
        .arg("--consent")
        .arg(&bundle)
        .output()
        .expect("run");
    assert!(!out.status.success(), "{}", said(&out));
    let notice = notice(&shown).unwrap_or_else(|| panic!("no dialog was shown\n{}", said(&out)));
    assert_eq!(notice["title"], "Notes stopped unexpectedly", "{notice}");
    assert!(
        notice["body"]
            .as_str()
            .unwrap()
            .contains("a test asked this open to stop here"),
        "{notice}"
    );
}

/// A double-click's own door with somebody reading stderr -- Studio, a test
/// harness, CI -- says it on stderr and puts up no dialog: a modal there
/// waits for a click nobody can give (K-240). `open-app` is the Mac's door
/// and does not exist on Linux, whose menu entry runs `run --consent`.
#[cfg(not(windows))]
#[test]
fn a_watched_stderr_never_gets_a_dialog_even_at_a_double_click() {
    let doors: &[&[&str]] = if cfg!(target_os = "macos") {
        &[&["open-app"], &["run", "--consent"]]
    } else {
        &[&["run", "--consent"]]
    };
    for door in doors {
        let dir = tempfile::tempdir().expect("temp");
        let bundle = damaged(dir.path(), "Notes");
        let shown = dir.path().join("notice.json");
        let out = isolated(krate(), dir.path(), &shown)
            .stderr(std::process::Stdio::piped())
            .args(*door)
            .arg(&bundle)
            .output()
            .expect("run");
        exited_with(&out, 1);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("damaged"),
            "{door:?}: {}",
            said(&out)
        );
        assert!(
            notice(&shown).is_none(),
            "{door:?}: a run whose stderr is read showed a dialog: {:?}",
            notice(&shown)
        );
    }
}
