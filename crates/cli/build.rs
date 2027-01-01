use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rustc-env=KRATE_SDK_RUST_VERSION={SDK_RUST_VERSION}");
    watch_git_head();

    let rustc = command_output("rustc", &["-V"]).unwrap_or_else(|| "unknown".to_owned());
    let git_sha = git_build_identity();

    println!("cargo:rustc-env=KRATE_RUSTC_VERSION={rustc}");
    println!("cargo:rustc-env=KRATE_GIT_SHA={git_sha}");
    // The commit's time, so any two engines order (IC-984): every 0.5.5
    // release candidate reports one version. 0 when git cannot say.
    let commit_time = command_output("git", &["log", "-1", "--format=%ct", "HEAD"])
        .and_then(|t| t.trim().parse::<u64>().ok())
        .unwrap_or(0);
    println!("cargo:rustc-env=KRATE_COMMIT_TIME={commit_time}");
    // The exact query that decided `-dirty`, tab-joined, so the test that
    // checks the stamp against the tree asks git the same question.
    println!(
        "cargo:rustc-env=KRATE_DIRTY_TREE_QUERY={}",
        DIRTY_TREE_QUERY.join("\t")
    );

    embed_icon();
    embed_sdk();
    stage_installer_payload();
}

/// Stage the binaries `krate-setup.exe` carries.
///
/// The Windows Player installer embeds the runtime it installs, so the bytes
/// have to exist at compile time. They come from `KRATE_SETUP_PAYLOAD`, a
/// directory the release job fills with an already-built `krate.exe`,
/// `krate-open.exe` and `KrateDoc.ico`.
///
/// When that variable is unset -- every ordinary `cargo build`, on any
/// platform -- empty files are written instead. `include_bytes!` needs its
/// path to exist whatever happens, and an installer with an empty payload
/// refuses to run and says why. The alternative, failing the build, would mean
/// nobody could compile the workspace without first building it, which is
/// circular.
fn stage_installer_payload() {
    println!("cargo:rerun-if-env-changed=KRATE_SETUP_PAYLOAD");

    let out = PathBuf::from(env("OUT_DIR")).join("payload");
    fs::create_dir_all(&out).expect("create payload dir");

    let source = std::env::var_os("KRATE_SETUP_PAYLOAD").map(PathBuf::from);
    for name in ["krate.exe", "krate-open.exe", "KrateDoc.ico"] {
        let bytes = source
            .as_ref()
            .map(|dir| dir.join(name))
            .and_then(|path| {
                println!("cargo:rerun-if-changed={}", path.display());
                fs::read(&path).ok()
            })
            .unwrap_or_default();
        fs::write(out.join(name), bytes).unwrap_or_else(|e| panic!("stage {name}: {e}"));
    }
}

/// Give krate.exe the Krate icon. Without a resource section the binary
/// shows Windows' blank-executable glyph everywhere it appears.
fn embed_icon() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = "../../studio/icons/icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon);
        if let Err(err) = res.compile() {
            // An icon must never fail a build; say why and move on.
            println!("cargo:warning=exe icon not embedded: {err}");
        }
    }
}

/// Embed the guest SDK — the WIT interface definitions and the Rust bindings
/// crate — into the binary, so `krate create` can materialize a self-contained
/// SDK at runtime and build a generated app without a repo checkout.
///
/// A generated file in OUT_DIR lists every SDK file as (relative path, bytes),
/// each included from a blob so the payload lives in the binary's rodata rather
/// than in generated source. The Rust bindings crate's `Cargo.toml` inherits
/// fields from the workspace (`version.workspace = true`, ...), which do not
/// resolve once the crate stands alone, so that one file is rewritten to
/// concrete values before embedding.
fn embed_sdk() {
    // The cli crate is crates/cli; the repo root is two levels up.
    let repo_root = PathBuf::from(env("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf();
    let out_dir = PathBuf::from(env("OUT_DIR"));

    // (relative path under the materialized SDK root, source bytes).
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();

    // Every WIT phase, DISCOVERED rather than listed.
    //
    // This was a hard-coded ["phase2", "phase3"]. Phase 4 was created and the
    // list was not touched, so every bundle packed after that carried an SDK
    // with no phase 4 WIT in it -- and an editable phase 4 app unpacked
    // elsewhere could not rebuild: "failed to create a target world". The CP1
    // exit test's clause 4 is exactly that claim, and it had been failing on
    // it (K-419).
    //
    // A list a person has to remember to extend is a list that will be wrong
    // again at phase 5. The directory is the source of truth: every phase is
    // a directory under wit/krate with a world.wit in it, so ask.
    let wit_root = repo_root.join("wit/krate");
    println!("cargo:rerun-if-changed={}", wit_root.display());
    let mut phases: Vec<PathBuf> = fs::read_dir(&wit_root)
        .unwrap_or_else(|e| panic!("read {}: {e}", wit_root.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.join("world.wit").is_file())
        .collect();
    // Sorted, so the embedded list is the same on every machine and the SDK
    // digest does not depend on directory order.
    phases.sort();
    assert!(
        !phases.is_empty(),
        "no WIT phase found under {}",
        wit_root.display()
    );
    for phase in &phases {
        collect_dir(&repo_root, phase, &mut files);
    }

    // The Rust bindings crate. Its Cargo.toml is rewritten to stand alone.
    let bindings = repo_root.join("crates/bindings-rust");
    for rel in [
        "README.md",
        "src/lib.rs",
        "src/bindings.rs",
        "src/bindings_gui.rs",
        "src/phase3.rs",
        "src/layout.rs",
        // The byte link `modbus` and `mqtt` run over (IC-994).
        "src/link.rs",
    ] {
        let path = bindings.join(rel);
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        files.push((format!("crates/bindings-rust/{rel}"), bytes));
    }
    // Feature modules that live in their own directory (`sheets`, IC-993;
    // `modbus` and `mqtt`, IC-994), discovered so a new file there cannot be
    // left out of the shipped SDK. `tests.rs` is test-only: it reads
    // fixtures the SDK does not carry.
    for module in ["src/sheets", "src/modbus", "src/mqtt"] {
        let dir = bindings.join(module);
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read dir {}: {e}", dir.display()))
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".rs") && name != "tests.rs")
            .collect();
        names.sort();
        for name in names {
            let path = dir.join(&name);
            println!("cargo:rerun-if-changed={}", path.display());
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            files.push((format!("crates/bindings-rust/{module}/{name}"), bytes));
        }
    }
    let cargo_toml = bindings.join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", cargo_toml.display());
    let root_manifest = repo_root.join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", root_manifest.display());
    let standalone = standalone_bindings_cargo_toml(&cargo_toml, &root_manifest);
    files.push((
        "crates/bindings-rust/Cargo.toml".to_string(),
        standalone.into_bytes(),
    ));

    // Cache identity must follow SDK contents, including uncommitted local WIT
    // changes. A git SHA alone reused a stale materialized SDK while developing
    // a new interface.
    let mut sdk_hasher = DefaultHasher::new();
    for (path, bytes) in &files {
        path.hash(&mut sdk_hasher);
        bytes.hash(&mut sdk_hasher);
    }
    println!(
        "cargo:rustc-env=KRATE_SDK_FINGERPRINT={:016x}",
        sdk_hasher.finish()
    );

    // Emit the embedded-file table, one include_bytes! per file.
    let mut out = String::new();
    out.push_str("// Generated by build.rs. The embedded guest SDK.\n");
    out.push_str("pub static EMBEDDED_SDK: &[(&str, &[u8])] = &[\n");
    for (rel, bytes) in &files {
        let safe = rel.replace(['/', '.', '-'], "_");
        let blob = out_dir.join(format!("sdk_{safe}.blob"));
        fs::write(&blob, bytes).expect("write blob");
        out.push_str(&format!(
            "    ({rel:?}, include_bytes!({:?})),\n",
            blob.to_string_lossy()
        ));
    }
    out.push_str("];\n");

    fs::write(out_dir.join("embedded_sdk.rs"), out).expect("write embedded_sdk.rs");
}

/// Walk `dir`, recording every file with a path relative to `root`.
///
/// Every file is watched individually, not just the directory holding it.
/// Watching only directories misses a whole new subdirectory: adding
/// `wit/krate/phase2/deps/random/` created a path this walk had never seen, so
/// cargo saw nothing changed, skipped the rebuild, and left a materialized SDK
/// whose world imported a package its own deps tree did not contain. Every
/// build after that failed with "package 'krate:random@0.1.0' not found".
fn collect_dir(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("read dir {}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_dir(root, &path, files);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
            let rel = path
                .strip_prefix(root)
                .expect("under root")
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            files.push((rel, bytes));
        }
    }
}

/// Rewrite the bindings crate's Cargo.toml so it needs no parent workspace:
/// replace each `field.workspace = true` with the concrete value.
/// The SDK crate's manifest with every `workspace = true` field filled in
/// from the workspace it came from, so the materialised SDK is the SAME
/// crate the checkout has -- same version above all. This used to hardcode
/// `version = "0.1.0-dev"` while the workspace said 0.4.0, so an app built
/// in the checkout locked `krate v0.4.0` and could never rebuild `--locked`
/// against the SDK its own bundle carried (K-340).
/// The oldest rustc the guest SDK builds with. See the note inside
/// `standalone_bindings_cargo_toml`.
const SDK_RUST_VERSION: &str = "1.91";

fn standalone_bindings_cargo_toml(path: &Path, root_manifest: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let root = fs::read_to_string(root_manifest)
        .unwrap_or_else(|e| panic!("read {}: {e}", root_manifest.display()));
    let mut out = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let replacement = trimmed.strip_suffix(".workspace = true").map(|key| {
            // The SDK's own floor, not the workspace's. The workspace moves
            // its rust-version for the runtime's sake; the guest SDK has
            // built on 1.91 throughout, and declaring the workspace's floor
            // here made `krate create` refuse on every machine whose default
            // toolchain is older than the runtime needs -- measured: "rustc
            // 1.91.1 is not supported ... krate@0.4.0 requires rustc 1.94"
            // from a default 1.91.1 toolchain outside the checkout. Raise
            // it only when the SDK itself needs more.
            if key == "rust-version" {
                return format!("rust-version = \"{SDK_RUST_VERSION}\"");
            }
            let value = workspace_package_field(&root, key).unwrap_or_else(|| {
                panic!(
                    "{key} is not set under [workspace.package] in {}",
                    root_manifest.display()
                )
            });
            format!("{key} = \"{value}\"")
        });
        match replacement {
            Some(value) => {
                out.push_str(&value);
                out.push('\n');
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// `key = "value"` under `[workspace.package]` in the root manifest.
fn workspace_package_field(root: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in root.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == "[workspace.package]";
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(rest) = line.strip_prefix(key) {
            if let Some(value) = rest.trim_start().strip_prefix('=') {
                return Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

/// Tell cargo which files make the commit stamp go stale (K-276).
///
/// This used to be one line watching `../../.git/HEAD`, and it was wrong in
/// every state except the one nobody develops in. On a branch that file
/// holds a REF, not a SHA:
///
///     $ cat .git/HEAD
///     ref: refs/heads/main
///
/// It does not change when a commit lands, so cargo never re-ran this script
/// and the binary reported a commit fourteen behind the source it was built
/// from. Measured on this checkout: `.git/HEAD` last moved in August while
/// `.git/refs/heads/main` moved the same day.
///
/// Detached HEAD was the exception -- there the file does hold a SHA -- which
/// is exactly why it survived so long.
///
/// So the paths are asked FOR rather than assumed. `git rev-parse --git-path`
/// resolves them properly, including from a worktree, where `.git` is a file
/// pointing elsewhere and the old relative path resolved to nothing.
fn watch_git_head() {
    let mut watched = Vec::new();

    if let Some(head) = command_output("git", &["rev-parse", "--git-path", "HEAD"]) {
        watched.push(head);
    }
    // The ref HEAD points at, when it points at one. This is the file that
    // actually moves as commits land.
    if let Some(reference) = command_output("git", &["symbolic-ref", "-q", "HEAD"]) {
        if let Some(path) = command_output("git", &["rev-parse", "--git-path", &reference]) {
            watched.push(path);
        }
    }
    // A packed ref has no loose file at all, so the pack itself is the thing
    // that changes.
    if let Some(packed) = command_output("git", &["rev-parse", "--git-path", "packed-refs"]) {
        watched.push(packed);
    }

    if watched.is_empty() {
        // No git at all -- a published crate, a tarball. Nothing to watch and
        // nothing to stamp; the identity below says "unknown" and that is
        // honest.
        return;
    }
    for path in watched {
        println!("cargo:rerun-if-changed={path}");
    }

    // Every tracked file as well, so the `-dirty` half of the stamp is
    // re-asked when the TREE changes and not only when a commit lands. The
    // ref files above catch commits; they do not move when a tracked file
    // is edited, so a binary built from a clean tree kept saying "clean"
    // after the tree was dirtied by an edit outside this crate -- ci.yml, a
    // script -- and the test comparing stamp to tree failed at the desk
    // (K-772). The generated bindings are left out, exactly as the dirty
    // query leaves them out: a workspace build rewrites them and that is
    // not a change to the source. About 1,450 paths; cargo stats them all
    // in a few milliseconds.
    if let Some(root) = command_output("git", &["rev-parse", "--show-toplevel"]) {
        if let Some(files) = command_output("git", &["ls-files", "-z", "--full-name", ":(top)"]) {
            for rel in files.split('\0').filter(|p| !p.is_empty()) {
                if rel.ends_with("/src/bindings.rs") {
                    continue;
                }
                println!("cargo:rerun-if-changed={root}/{rel}");
            }
        }
    }
}

/// The commit this binary was built from, and whether the tree was clean.
///
/// A bug report quotes this number, so it has to be true. A build from
/// edited, uncommitted source used to report the last commit as though it
/// were that source; it now says so (K-276).
fn git_build_identity() -> String {
    let Some(sha) = command_output("git", &["rev-parse", "--short=12", "HEAD"]) else {
        return "unknown".to_owned();
    };
    // Empty output means a clean tree. Anything else means the source that
    // produced this binary is not the source that commit names.
    // `--untracked-files=no`: a stray scratch directory beside the source is
    // not a change to the source. What matters is whether the TRACKED files
    // differ from the commit being named, because that is what the number
    // claims. Counting untracked files would mark almost every working
    // checkout dirty and the marker would stop meaning anything.
    //
    // Generated bindings are left out for the same reason. Every
    // `*/src/bindings.rs` in this repo is emitted by wit-bindgen from
    // tracked WIT, and building an app rewrites it -- so a workspace build
    // dirties the tree AFTER this crate was stamped, and CI saw a binary
    // that said "clean" beside a tree that said otherwise. A rewritten
    // binding is not a change to the source the commit names; a change to
    // the WIT it came from is, and that file still counts.
    match command_output("git", &DIRTY_TREE_QUERY) {
        Some(status) if !status.is_empty() => format!("{sha}-dirty"),
        _ => sha,
    }
}

/// The `git status` that decides `-dirty`. Handed to the test that checks
/// the stamp against the tree (as `KRATE_DIRTY_TREE_QUERY`), so the two
/// cannot drift apart: `(top)` asks from the repository root whatever the
/// current directory is, and the `(top,exclude)` pathspec drops the
/// generated bindings.
const DIRTY_TREE_QUERY: [&str; 5] = [
    "status",
    "--porcelain",
    "--untracked-files=no",
    ":(top)",
    ":(top,exclude)*/src/bindings.rs",
];

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }

    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
