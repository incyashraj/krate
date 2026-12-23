//! What a person sees when an app they double-clicked does not open (K-1116).
//!
//! A double-click, a launcher in `~/.krate/launchers`, an installed app, the
//! Windows opener and a Linux menu entry all run Krate with nobody at a
//! terminal. A refusal there used to go to stderr, which is /dev/null, so
//! the person clicked an app and nothing happened -- and a panic was a crash
//! report and nothing else. Here the refusal becomes a native dialog in
//! plain words, with the click that fixes it when there is one ("Veloren
//! needs a newer Krate" -- Update Krate).
//!
//! The words are [`for_failure`], a pure function of the error, so they are
//! tested without a screen. [`show`] is the one place a notice reaches the
//! screen, and `KRATE_TEST_NOTICE=<file>` stands in for it: the notice is
//! written to that file instead, which is how the tests prove the launcher
//! path reaches the dialog without opening a window.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::access::Door;

/// The page that gets a person the newest Krate.
pub const UPDATE_URL: &str = "https://krate.tech/open";

/// The click that fixes what the dialog says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fix {
    pub label: &'static str,
    pub url: &'static str,
}

/// Update Krate: for an app this copy of Krate is too old to open.
pub const UPDATE: Fix = Fix {
    label: "Update Krate",
    url: UPDATE_URL,
};

/// One dialog: a title that says what happened, plain words under it, and
/// the button that fixes it when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub fix: Option<Fix>,
}

/// The open that has nobody at a terminal, once one is under way: the file
/// it opens, when it names one. Set by the double-click doors (open-app,
/// `run --consent`, the Player), read when the open fails or panics.
static WINDOW_OPEN: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Mark this process as opening an app through a window door. The first
/// call wins: open-app names the file before `run_component` does.
pub fn window_open(target: Option<&Path>) {
    let _ = WINDOW_OPEN.set(target.map(Path::to_path_buf));
}

/// The window door's target, `Some(None)` for a window open that named no
/// file, `None` for a terminal run.
fn window_target() -> Option<Option<&'static Path>> {
    WINDOW_OPEN.get().map(|target| target.as_deref())
}

/// The name a person knows the app by, for the dialog's title: the
/// manifest's when it can be read, else the installed app's own folder
/// (`Veloren.app/Contents/Resources/app.krate` is Veloren), else the file's
/// name. `None` when there is nothing to go on.
pub fn app_name(target: &Path) -> Option<String> {
    if let Ok(manifest) = krate_bundle::read_manifest(target) {
        let name = manifest.app.name.trim();
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    name_from_path(target)
}

/// [`app_name`] without reading the file.
fn name_from_path(target: &Path) -> Option<String> {
    if target.file_name().and_then(|n| n.to_str()) == Some("app.krate") {
        // An installed app: <Name>.app/Contents/Resources/app.krate on a
        // Mac, <name>/app.krate elsewhere.
        let mut dir = target.parent();
        if dir.and_then(|d| d.file_name()).and_then(|n| n.to_str()) == Some("Resources") {
            dir = dir.and_then(Path::parent).and_then(Path::parent);
        }
        let folder = dir?.file_name()?.to_str()?;
        let folder = folder.strip_suffix(".app").unwrap_or(folder);
        return Some(without_launcher_tag(folder).to_string()).filter(|n| !n.is_empty());
    }
    let stem = target.file_stem()?.to_str()?.trim();
    Some(stem.to_string()).filter(|n| !n.is_empty())
}

/// "Hush (5ed2a9ce)" is Hush: the tag only tells two launchers apart.
fn without_launcher_tag(name: &str) -> &str {
    if let Some(open) = name.rfind(" (") {
        let tag = &name[open + 2..];
        if let Some(hex) = tag.strip_suffix(')') {
            if hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return &name[..open];
            }
        }
    }
    name
}

/// What to tell the person when the app named `app` failed to open with
/// `err`. `None` when the words are already on screen: a refusal the
/// access gate put in an alert itself on a Mac (IC-948 H, IC-949).
pub fn for_failure(err: &anyhow::Error, app: Option<&str>) -> Option<Notice> {
    use krate_bundle::BundleError as B;
    let app = app.unwrap_or("This app");
    let newer = || Notice {
        title: format!("{app} needs a newer Krate"),
        body: "It was made with a newer Krate than the one on this computer. \
               Update Krate, then open it again."
            .to_string(),
        fix: Some(UPDATE),
    };
    let damaged = || Notice {
        title: format!("{app} is damaged"),
        body: "This file did not arrive whole, so Krate cannot open it. \
               Ask whoever sent it for a fresh copy."
            .to_string(),
        fix: None,
    };
    for cause in err.chain() {
        if cause.downcast_ref::<crate::audit::Refused>().is_some() && cfg!(target_os = "macos") {
            return None;
        }
        if let Some(bundle) = cause.downcast_ref::<B>() {
            return Some(match bundle {
                B::TooLarge { .. } => Notice {
                    body: "It is larger than this copy of Krate opens. \
                           Update Krate, then open it again."
                        .to_string(),
                    ..newer()
                },
                B::UnsupportedProfile { .. } | B::NeedsNewerKrate { .. } => newer(),
                B::Manifest(text) if text.contains("newer Krate") => newer(),
                B::Io { source, .. } if source.kind() == std::io::ErrorKind::StorageFull => {
                    Notice {
                        title: format!("Not enough room to open {app}"),
                        body: "Opening an app unpacks it, and this disk is full. \
                               Free some space, then open it again."
                            .to_string(),
                        fix: None,
                    }
                }
                B::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound => Notice {
                    title: format!("{app} could not be found"),
                    body: "The file is not where it was. If it was moved or deleted, \
                           open it from where it is now."
                        .to_string(),
                    fix: None,
                },
                B::Archive(zip::result::ZipError::UnsupportedArchive(_)) => Notice {
                    title: format!("{app} did not open"),
                    body: bundle.user_message().unwrap_or_else(|| bundle.to_string()),
                    fix: None,
                },
                B::Archive(_)
                | B::MissingEntry(_)
                | B::DamagedProfile { .. }
                | B::DuplicateEntry { .. }
                | B::Unpack { .. }
                | B::DamagedExtensions { .. }
                | B::DamagedClosure { .. } => damaged(),
                other => Notice {
                    title: format!("{app} did not open"),
                    body: other.user_message().unwrap_or_else(|| other.to_string()),
                    fix: None,
                },
            });
        }
        // The app and this engine disagree about an interface (see
        // friendly_error): usually the app is newer.
        let text = cause.to_string();
        if text.contains("matching implementation was not found")
            || (text.contains("imports instance") && text.contains("not found"))
        {
            return Some(Notice {
                title: format!("{app} and this Krate do not match"),
                body: "If somebody sent you this app recently, update Krate. \
                       If you made it a while ago, open it in Krate Studio and \
                       make a change: that rebuilds it for this Krate."
                    .to_string(),
                fix: Some(UPDATE),
            });
        }
    }
    Some(Notice {
        title: format!("{app} did not open"),
        body: crate::friendly_error(err),
        fix: None,
    })
}

/// What to tell the person when Krate itself stopped on something it did
/// not expect, opening the app named `app`. `said` is the panic's own
/// message, kept so the person can pass it on.
pub fn for_crash(app: Option<&str>, said: &str) -> Notice {
    let said = said.trim();
    let mut body = format!(
        "Krate ran into something it did not expect and had to close {}.",
        app.unwrap_or("this app")
    );
    if !said.is_empty() {
        body.push_str(&format!("\n\nWhat it said: {said}"));
    }
    body.push_str(
        "\n\nOpening it again usually works. If it keeps happening, updating \
         Krate may fix it.",
    );
    Notice {
        title: format!("{} stopped unexpectedly", app.unwrap_or("This app")),
        body,
        fix: Some(UPDATE),
    }
}

/// A failed run, from `main`: put the words where the person is looking
/// when this was a double-click nobody is reading stderr for. A terminal
/// run is untouched, and so is a test or Studio that reads stderr.
pub fn after_failure(err: &anyhow::Error) {
    let target = window_target();
    // Windows has always put any failure in a dialog when there is no
    // console and nobody reads stderr, for every command (K-178); elsewhere
    // only an app's open has nobody at a terminal.
    if (target.is_none() && !cfg!(windows)) || !nobody_reading() {
        return;
    }
    let notice = match target {
        Some(target) => for_failure(err, target.and_then(app_name).as_deref()),
        None => Some(Notice {
            title: "Krate could not open this app".to_string(),
            body: crate::friendly_error(err),
            fix: None,
        }),
    };
    if let Some(notice) = notice {
        show(&notice);
    }
}

/// A refusal the run decided on itself (a tampered file, a removed app):
/// shown at a window door the same way a failure is.
pub fn refused(door: Door, target: &Path, title: impl Fn(&str) -> String, body: &str) {
    if door != Door::Window || !nobody_reading() {
        return;
    }
    let app = app_name(target);
    show(&Notice {
        title: title(app.as_deref().unwrap_or("This app")),
        body: body.to_string(),
        fix: None,
    });
}

/// Show what a panic said, before the process ends, when this is a
/// double-click with nobody reading stderr. Installed once, at start; the
/// usual message still goes to stderr first.
pub fn install_crash_notice() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        let Some(target) = window_target() else {
            return;
        };
        if !nobody_reading() {
            return;
        }
        let said = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let app = target.and_then(name_from_path);
        show(&for_crash(app.as_deref(), &said));
    }));
}

/// The test stand-in for the dialog: a file to write the notice to.
fn stand_in() -> Option<PathBuf> {
    std::env::var_os("KRATE_TEST_NOTICE").map(PathBuf::from)
}

/// Nobody can read stderr, so a dialog is the only way the words are seen.
///
/// Off Windows the stand-in stands in for the screen only, never for the
/// stderr rule: a test that wants a dialog runs the binary with stderr on
/// nothing, as a double-click does, and one with stderr piped -- Studio, a
/// test, CI -- must get none, or a modal waits for a click nobody can give
/// (K-240). On Windows "no console" cannot be staged from a test, so there
/// the stand-in counts as nobody reading.
fn nobody_reading() -> bool {
    #[cfg(windows)]
    {
        stand_in().is_some() || windowless_windows()
    }
    #[cfg(not(windows))]
    {
        if crate::access::stderr_is_watched() {
            return false;
        }
        // Linux with no display has nowhere to put a dialog.
        stand_in().is_some()
            || cfg!(target_os = "macos")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
}

/// A double-click on Windows: no console, and nobody reading stderr.
/// "No console" alone is also true for a child a test harness, Studio or
/// CI spawned with stderr piped, and a modal there waits for a click that
/// never comes (K-240), so a pipe or a file on stderr rules it out.
#[cfg(windows)]
fn windowless_windows() -> bool {
    let no_console = unsafe { windows_sys::Win32::System::Console::GetConsoleWindow().is_null() };
    no_console && !crate::stderr_has_a_reader()
}

/// Put a notice on screen, and follow its fix when the person clicks it.
pub fn show(notice: &Notice) {
    if let Some(path) = stand_in() {
        let record = serde_json::json!({
            "title": notice.title,
            "body": notice.body,
            "fix": notice.fix.map(|fix| serde_json::json!({"label": fix.label, "url": fix.url})),
        });
        let _ = std::fs::write(path, record.to_string());
        return;
    }
    let clicked_fix = present(notice);
    if let (true, Some(fix)) = (clicked_fix, notice.fix) {
        open_url(fix.url);
    }
}

#[cfg(target_os = "macos")]
fn present(notice: &Notice) -> bool {
    krate_adapter_macos::present_message_with_action(
        &notice.title,
        &notice.body,
        notice.fix.map(|fix| fix.label),
    )
}

#[cfg(not(target_os = "macos"))]
fn present(notice: &Notice) -> bool {
    present_rfd(notice)
}

/// Windows and Linux. Compiled everywhere so a Mac build checks it too.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn present_rfd(notice: &Notice) -> bool {
    let buttons = match notice.fix {
        Some(fix) => rfd::MessageButtons::OkCancelCustom(fix.label.to_string(), "Not now".into()),
        None => rfd::MessageButtons::Ok,
    };
    let answer = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title(&notice.title)
        .set_description(&notice.body)
        .set_buttons(buttons)
        .show();
    // Without custom buttons a platform shows OK and Cancel in their
    // place; OK is still the first one, the fix.
    match (answer, notice.fix) {
        (rfd::MessageDialogResult::Custom(label), Some(fix)) => label == fix.label,
        (rfd::MessageDialogResult::Ok, Some(_)) => true,
        _ => false,
    }
}

fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    #[cfg(windows)]
    let mut command = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    let _ = command
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;
    use krate_bundle::BundleError as B;

    fn words(err: B) -> Notice {
        for_failure(
            &anyhow::Error::new(err).context("could not open bundle x"),
            Some("Veloren"),
        )
        .expect("a notice")
    }

    /// K-1116: the Veloren case. A file bigger than this Krate opens asks
    /// for an update, with the button, and no byte counts.
    #[test]
    fn a_bundle_too_large_asks_for_a_newer_krate() {
        let notice = words(B::TooLarge {
            size: 398_062_976,
            limit: 268_435_456,
        });
        assert_eq!(notice.title, "Veloren needs a newer Krate");
        assert_eq!(notice.fix, Some(UPDATE));
        assert_eq!(notice.fix.unwrap().url, "https://krate.tech/open");
        assert!(
            !notice.body.chars().any(|c| c.is_ascii_digit()),
            "no raw numbers in front of a person: {}",
            notice.body
        );
    }

    #[test]
    fn an_app_from_a_newer_krate_asks_for_an_update() {
        for err in [
            B::UnsupportedProfile {
                found: "9".into(),
                supported: 2,
            },
            B::NeedsNewerKrate {
                path: "component.wasm".into(),
                interfaces: vec!["krate:future/thing".into()],
            },
            B::Manifest("it may need a newer Krate".into()),
        ] {
            let notice = words(err);
            assert_eq!(notice.title, "Veloren needs a newer Krate");
            assert_eq!(notice.fix, Some(UPDATE));
        }
    }

    #[test]
    fn a_damaged_file_asks_for_a_fresh_copy_and_offers_no_update() {
        for err in [
            B::Archive(zip::result::ZipError::InvalidArchive("EOCD".into())),
            B::MissingEntry("manifest.toml"),
            B::DamagedProfile { found: "x".into() },
        ] {
            let notice = words(err);
            assert_eq!(notice.title, "Veloren is damaged");
            assert!(notice.body.contains("fresh copy"), "{}", notice.body);
            assert_eq!(notice.fix, None, "updating fixes nothing here");
        }
    }

    #[test]
    fn a_full_disk_says_free_some_space() {
        let notice = words(B::Io {
            path: "x".into(),
            source: std::io::Error::from(std::io::ErrorKind::StorageFull),
        });
        assert_eq!(notice.title, "Not enough room to open Veloren");
        assert_eq!(notice.fix, None);
    }

    #[test]
    fn an_interface_mismatch_names_both_ways_out() {
        let err = anyhow::anyhow!(
            "component imports instance `krate:x/y`, but a matching implementation was not found in the linker"
        );
        let notice = for_failure(&err, Some("Veloren")).unwrap();
        assert_eq!(notice.title, "Veloren and this Krate do not match");
        assert_eq!(notice.fix, Some(UPDATE));
    }

    #[test]
    fn anything_else_still_says_it_did_not_open() {
        let notice = for_failure(&anyhow::anyhow!("something odd"), None).unwrap();
        assert_eq!(notice.title, "This app did not open");
        assert!(notice.body.contains("something odd"));
    }

    #[test]
    fn a_refusal_already_alerted_on_a_mac_is_not_shown_twice() {
        let err = anyhow::Error::new(crate::audit::Refused::new("org", "not a member".into()));
        assert_eq!(for_failure(&err, None).is_none(), cfg!(target_os = "macos"));
    }

    #[test]
    fn the_name_comes_from_the_installed_app_when_the_file_cannot_be_read() {
        let cases = [
            (
                "/Users/a/.krate/launchers/Veloren.app/Contents/Resources/app.krate",
                "Veloren",
            ),
            (
                "/Users/a/.krate/launchers/Hush (5ed2a9ce).app/Contents/Resources/app.krate",
                "Hush",
            ),
            ("/home/a/.local/share/krate/apps/notes/app.krate", "notes"),
            ("/Users/a/Downloads/Veloren.krate", "Veloren"),
            ("/Users/a/Downloads/Odd (name).krate", "Odd (name)"),
        ];
        for (path, name) in cases {
            assert_eq!(app_name(Path::new(path)).as_deref(), Some(name), "{path}");
        }
    }

    #[test]
    fn a_crash_says_what_it_said_and_offers_an_update() {
        let notice = for_crash(Some("Veloren"), "index out of bounds");
        assert_eq!(notice.title, "Veloren stopped unexpectedly");
        assert!(notice.body.contains("index out of bounds"));
        let unnamed = for_crash(None, "");
        assert_eq!(unnamed.title, "This app stopped unexpectedly");
        assert!(!unnamed.body.contains("What it said"));
    }
}
