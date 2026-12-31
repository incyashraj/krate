//! The embedded guest SDK, materialized on demand.
//!
//! `krate create` builds a generated app, and that app's `Cargo.toml` points at
//! the Krate WIT interfaces and the Rust bindings crate. Rather than require a
//! repo checkout, the binary carries the SDK inside it (see `build.rs`) and
//! writes it to a per-version cache directory the first time it is needed.
//! Later runs reuse the same directory.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

// The build script embeds `EMBEDDED_SDK: &[(&str, &[u8])]`.
include!(concat!(env!("OUT_DIR"), "/embedded_sdk.rs"));

/// The SDK version tag the cache directory is keyed on, so a new binary lays
/// down a fresh SDK rather than reusing a stale one.
fn sdk_version() -> &'static str {
    // Distinct SDK contents get a distinct cache dir, including uncommitted WIT
    // changes during development.
    option_env!("KRATE_SDK_FINGERPRINT")
        .or(option_env!("KRATE_GIT_SHA"))
        .unwrap_or("dev")
}

/// The directory the SDK is materialized into for this binary's version.
fn sdk_cache_dir() -> Result<PathBuf> {
    let base = cache_root().context("find a cache directory")?;
    Ok(base.join("krate").join("sdk").join(sdk_version()))
}

/// The platform cache root: `XDG_CACHE_HOME` or `~/.cache` on Unix,
/// `LOCALAPPDATA` on Windows, falling back to a temp dir.
fn cache_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CACHE_HOME") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(dir));
    }
    if let Some(home) = crate::home_dir() {
        return Some(home.join(".cache"));
    }
    Some(std::env::temp_dir())
}

/// Ensure the embedded SDK is present on disk and return its root directory.
///
/// This is idempotent: if the version's cache directory already holds the
/// files, it is returned as-is. Writing goes through a temp directory that is
/// renamed into place, so a concurrent or interrupted run never leaves a
/// half-written SDK behind.
pub fn ensure_materialized() -> Result<PathBuf> {
    // Inside the walls around somebody else's app the home is an empty one,
    // and the SDK is the one the app was pointed at outside (IC-1038).
    if crate::walls::inside() {
        if let Some(dir) = std::env::var_os("KRATE_SDK_DIR").map(PathBuf::from) {
            if dir.is_dir() {
                return Ok(dir);
            }
        }
    }
    let root = sdk_cache_dir()?;
    materialize_at(&root)?;
    Ok(root)
}

/// Whether the copy at `root` is whole. The marker says it was written; the
/// files are looked for as well, because a copy that lost one would otherwise
/// be trusted, and break every build, for as long as this version is here.
fn is_whole(root: &Path) -> bool {
    root.join(".complete").is_file() && EMBEDDED_SDK.iter().all(|(rel, _)| root.join(rel).is_file())
}

fn materialize_at(root: &Path) -> Result<()> {
    if is_whole(root) {
        return Ok(());
    }
    let parent = root.parent().context("sdk cache has no parent")?;
    std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;

    // Write into a sibling temp dir, then rename into place. The dir is this
    // call's alone: two calls in one process shared one named by the process,
    // and each emptied it under the other (K-1667).
    static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staging = parent.join(format!(".staging-{}-{call}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    for (rel, bytes) in EMBEDDED_SDK {
        write_file(&staging.join(rel), bytes)?;
    }
    write_file(&staging.join(".complete"), b"")?;

    // The rename fails where a copy is already there. A whole one is another
    // call's and stays; a broken one makes way.
    let mut renamed = std::fs::rename(&staging, root);
    if renamed.is_err() && !is_whole(root) {
        let _ = std::fs::remove_dir_all(root);
        renamed = std::fs::rename(&staging, root);
    }
    if renamed.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
        if is_whole(root) {
            return Ok(());
        }
    }
    renamed.with_context(|| format!("install SDK into {}", root.display()))
}

/// Point an app's Cargo.toml at `current` (this binary's SDK copy) where it
/// names another version's copy in the same SDK cache (K-1311).
///
/// `krate create` writes the SDK's absolute cache path into the app, keyed
/// on the version that made it. A newer Krate then built the app against
/// the OLD copy: an SDK fix never reached an existing app, and a cleared
/// cache broke its build. Only paths under `current`'s own cache directory
/// are touched; a path into a checkout or anywhere else is left alone.
/// Answers the rewritten text and the old versions it replaced, or `None`
/// when nothing pointed elsewhere.
pub fn repoint_cached_sdk(text: &str, current: &Path) -> Option<(String, Vec<String>)> {
    let version = current.file_name()?.to_string_lossy().into_owned();
    let base = current.parent()?.to_string_lossy().into_owned();
    let mut out = String::from(text);
    let mut replaced: Vec<String> = Vec::new();
    // The same cache directory as Cargo.toml may spell it: as written, with
    // the other separator, or with TOML-escaped backslashes on Windows.
    let mut spellings: Vec<(String, &str)> = vec![
        (base.clone(), "/"),
        (base.clone(), "\\"),
        (base.replace('\\', "/"), "/"),
        (base.replace('\\', "\\\\"), "\\\\"),
    ];
    spellings.dedup();
    for (prefix, sep) in spellings {
        let lead = format!("{prefix}{sep}");
        let mut from = 0;
        while let Some(at) = out[from..].find(&lead) {
            let start = from + at + lead.len();
            let end = out[start..]
                .find(['/', '\\', '"', '\''])
                .map_or(out.len(), |e| start + e);
            let pinned = out[start..end].to_string();
            if !pinned.is_empty() && pinned != version {
                out.replace_range(start..end, &version);
                if !replaced.contains(&pinned) {
                    replaced.push(pinned);
                }
                from = start + version.len();
            } else {
                from = end;
            }
        }
    }
    (!replaced.is_empty()).then_some((out, replaced))
}

/// Point an app's SDK paths that cannot resolve where the app sits at
/// `current`, this binary's SDK copy (IC-1005).
///
/// Two spellings reach a build from an app written in a chat: the authoring
/// pack's `<sdk>/crates/bindings-rust` placeholder, copied literally, and
/// the shipped examples' repository paths (`../../crates/bindings-rust`,
/// `../../wit/krate/...`), which resolve inside the Krate checkout and
/// nowhere else. A model in Claude Desktop writes the files and never sees
/// the cache path, so without this every first check failed on cargo's
/// "failed to read .../crates/bindings-rust/Cargo.toml". A relative path
/// that does resolve from `app_dir` (an app inside the checkout) is left as
/// it is.
pub fn resolve_sdk_paths(text: &str, app_dir: &Path, current: &Path) -> Option<String> {
    let sdk = current.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut rest = text;
    while let Some(at) = rest.find("path = \"") {
        let value_start = at + "path = \"".len();
        out.push_str(&rest[..value_start]);
        let tail = &rest[value_start..];
        let Some(end) = tail.find('"') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let value = &tail[..end];
        let replaced = if let Some(inner) = value.strip_prefix("<sdk>/") {
            Some(format!("{sdk}/{inner}"))
        } else {
            let mut inner = value;
            let mut ups = 0;
            while let Some(next) = inner.strip_prefix("../") {
                inner = next;
                ups += 1;
            }
            let into_sdk =
                inner.starts_with("crates/bindings-rust") || inner.starts_with("wit/krate");
            (ups > 0 && into_sdk && !app_dir.join(value).exists()).then(|| format!("{sdk}/{inner}"))
        };
        match replaced {
            Some(path) => {
                out.push_str(&path);
                changed = true;
            }
            None => out.push_str(value),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(path, bytes).with_context(|| format!("write {}", path.display()))
}

#[cfg(test)]
mod repoint_tests {
    use super::{repoint_cached_sdk, resolve_sdk_paths};
    use std::path::Path;

    /// An app a model wrote in a chat names the SDK by the pack's
    /// placeholder or by the examples' repository paths; both build against
    /// this binary's copy (IC-1005). A relative path that resolves is kept.
    #[test]
    fn a_chat_written_app_finds_the_sdk_it_was_never_told_the_path_of() {
        let dir = tempfile::tempdir().unwrap();
        let sdk = Path::new("/home/a/.cache/krate/sdk/abc");
        let text = "krate = { path = \"<sdk>/crates/bindings-rust\", features = [\"gui\"] }\n\
                    [package.metadata.component.target]\n\
                    path = \"../../wit/krate/phase4\"\n\
                    \"krate:io\" = { path = \"../../wit/krate/phase4/deps/io\" }\n\
                    other = { path = \"../mine\" }\n";
        let out = resolve_sdk_paths(text, dir.path(), sdk).expect("rewritten");
        assert!(
            out.contains("path = \"/home/a/.cache/krate/sdk/abc/crates/bindings-rust\""),
            "{out}"
        );
        assert!(
            out.contains("path = \"/home/a/.cache/krate/sdk/abc/wit/krate/phase4\""),
            "{out}"
        );
        assert!(
            out.contains("/home/a/.cache/krate/sdk/abc/wit/krate/phase4/deps/io\""),
            "{out}"
        );
        assert!(
            out.contains("path = \"../mine\""),
            "an unrelated path is kept: {out}"
        );
        assert!(!out.contains("<sdk>"));

        // Inside a checkout the relative path resolves, and is left alone.
        let app = dir.path().join("apps/x");
        std::fs::create_dir_all(dir.path().join("crates/bindings-rust")).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let checkout = "krate = { path = \"../../crates/bindings-rust\" }\n";
        assert!(resolve_sdk_paths(checkout, &app, sdk).is_none());
    }

    const OLD: &str = r#"[dependencies]
krate = { path = "/home/a/.cache/krate/sdk/22e4ac2beb5f1dbd/crates/bindings-rust", features = ["gui"] }

[package.metadata.component.target]
path = "/home/a/.cache/krate/sdk/22e4ac2beb5f1dbd/wit/krate/phase4"
"krate:io" = { path = "/home/a/.cache/krate/sdk/22e4ac2beb5f1dbd/wit/krate/phase4/deps/io" }
"#;

    /// The oven board Codex made with one Krate, rebuilt by a newer one:
    /// every pinned path moves to the running binary's copy (K-1311).
    #[test]
    fn an_app_pinned_to_an_older_sdk_builds_against_this_one() {
        let current = Path::new("/home/a/.cache/krate/sdk/29a3131cf89b1e4a");
        let (text, old) = repoint_cached_sdk(OLD, current).expect("it pointed elsewhere");
        assert_eq!(old, vec![String::from("22e4ac2beb5f1dbd")]);
        assert!(!text.contains("22e4ac2beb5f1dbd"), "{text}");
        assert_eq!(
            text.matches("/krate/sdk/29a3131cf89b1e4a/").count(),
            3,
            "{text}"
        );
        assert!(
            text.contains("features = [\"gui\"]"),
            "nothing else changes"
        );
    }

    #[test]
    fn an_app_already_on_this_sdk_or_on_a_checkout_is_left_alone() {
        let current = Path::new("/home/a/.cache/krate/sdk/22e4ac2beb5f1dbd");
        assert!(repoint_cached_sdk(OLD, current).is_none());
        let checkout = "krate = { path = \"../../crates/bindings-rust\" }\n";
        assert!(repoint_cached_sdk(checkout, Path::new("/home/a/.cache/krate/sdk/x")).is_none());
        let elsewhere =
            "krate = { path = \"/opt/krate/sdk/22e4ac2beb5f1dbd/crates/bindings-rust\" }\n";
        assert!(repoint_cached_sdk(elsewhere, Path::new("/home/a/.cache/krate/sdk/x")).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_with_escaped_backslashes_is_repointed() {
        let current = Path::new("C:\\Users\\a\\AppData\\Local\\krate\\sdk\\new1");
        let text = "krate = { path = \"C:\\\\Users\\\\a\\\\AppData\\\\Local\\\\krate\\\\sdk\\\\old1\\\\crates\\\\bindings-rust\" }\n";
        let (out, old) = repoint_cached_sdk(text, current).expect("it pointed elsewhere");
        assert_eq!(old, vec![String::from("old1")]);
        assert!(out.contains("new1") && !out.contains("old1"), "{out}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_every_wit_phase_the_checkout_has() {
        // The SDK must carry EVERY phase, not a list somebody remembered to
        // extend. This test named phase2 and phase3 by hand; phase 4 was
        // created, `build.rs` kept its two-element list, and every bundle
        // packed after that carried an SDK that could not rebuild a phase 4
        // app -- "failed to create a target world" (K-419). The test could
        // not see it, because it was asking about the two phases that were
        // there when it was written.
        //
        // So ask the CHECKOUT what phases exist and require all of them. A
        // phase 5 that nobody adds to the SDK fails here.
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("repo root");
        let wit_root = repo.join("wit/krate");
        let phases: Vec<String> = std::fs::read_dir(&wit_root)
            .expect("read wit/krate")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.join("world.wit").is_file())
            .filter_map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert!(
            !phases.is_empty(),
            "no WIT phase found under {}",
            wit_root.display()
        );

        let paths: Vec<&str> = EMBEDDED_SDK.iter().map(|(p, _)| *p).collect();
        for phase in &phases {
            let world = format!("wit/krate/{phase}/world.wit");
            assert!(
                paths.iter().any(|p| p.ends_with(&world)),
                "the SDK must carry {world}, or an app on that phase cannot \
                 rebuild from a bundle. Phases in the checkout: {phases:?}"
            );
        }

        assert!(paths.contains(&"crates/bindings-rust/Cargo.toml"));
        assert!(paths.contains(&"crates/bindings-rust/src/lib.rs"));
        // `features = ["sheets"]` needs the module's own directory (IC-993);
        // its tests read fixtures the SDK does not carry, so they stay out.
        for file in ["mod.rs", "zip.rs", "xml.rs", "xlsx.rs", "ods.rs", "csv.rs"] {
            let path = format!("crates/bindings-rust/src/sheets/{file}");
            assert!(paths.contains(&path.as_str()), "{path} is not shipped");
        }
        assert!(!paths.contains(&"crates/bindings-rust/src/sheets/tests.rs"));
        // `features = ["modbus"]` and `["mqtt"]` (IC-994): the shared link
        // and each module's own directory, without its tests.
        assert!(paths.contains(&"crates/bindings-rust/src/link.rs"));
        for file in [
            "modbus/mod.rs",
            "modbus/frame.rs",
            "mqtt/mod.rs",
            "mqtt/packet.rs",
        ] {
            let path = format!("crates/bindings-rust/src/{file}");
            assert!(paths.contains(&path.as_str()), "{path} is not shipped");
        }
        assert!(!paths.contains(&"crates/bindings-rust/src/modbus/tests.rs"));
        assert!(!paths.contains(&"crates/bindings-rust/src/mqtt/tests.rs"));
    }

    #[test]
    fn materialized_bindings_cargo_is_standalone() {
        // The embedded bindings Cargo.toml must not inherit from a workspace.
        let (_, bytes) = EMBEDDED_SDK
            .iter()
            .find(|(p, _)| *p == "crates/bindings-rust/Cargo.toml")
            .expect("bindings Cargo.toml embedded");
        let text = std::str::from_utf8(bytes).expect("utf8");
        assert!(!text.contains(".workspace = true"));
        // And it is the SAME crate the checkout has, version above all: an
        // app built in the checkout locks `krate` at the workspace version,
        // and a rebuild against the shipped SDK must resolve to it (K-340).
        // This crate inherits its version from the same workspace.
        assert!(
            text.contains(&format!("version = \"{}\"", env!("CARGO_PKG_VERSION"))),
            "{text}"
        );
        // The SDK keeps its own, lower floor: the workspace's rust-version is
        // the runtime's, and declaring it for the guest SDK made `krate
        // create` refuse on a default 1.91 toolchain.
        assert!(text.contains("rust-version = \"1.91\""), "{text}");
    }

    #[test]
    fn materialize_is_idempotent_and_complete() {
        let root = ensure_materialized().expect("materialize");
        assert!(root.join("wit/krate/phase2/world.wit").is_file());
        assert!(root.join("crates/bindings-rust/src/bindings.rs").is_file());
        // A second call returns the same directory without error.
        let again = ensure_materialized().expect("materialize again");
        assert_eq!(root, again);
    }

    /// Every caller gets a whole copy, however many ask at once (K-1667).
    #[test]
    fn many_at_once_each_get_a_whole_copy() {
        let dir = tempfile::tempdir().expect("dir");
        for round in 0..10 {
            let root = dir.path().join(format!("round-{round}"));
            let start = std::sync::Barrier::new(8);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        start.wait();
                        materialize_at(&root).expect("materialize");
                        assert!(is_whole(&root), "round {round}");
                    });
                }
            });
        }
        let left = std::fs::read_dir(dir.path()).expect("list").count();
        assert_eq!(left, 10, "a staging folder was left behind");
    }

    /// A copy that lost a file is written again, not trusted (K-1667).
    #[test]
    fn a_copy_that_lost_a_file_is_mended() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path().join("sdk");
        materialize_at(&root).expect("materialize");
        std::fs::remove_dir_all(root.join("wit")).expect("remove");
        assert!(root.join(".complete").is_file());
        materialize_at(&root).expect("mend");
        assert!(root.join("wit/krate/phase2/world.wit").is_file());
    }
}
