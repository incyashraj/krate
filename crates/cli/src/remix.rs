//! What the source of an app somebody else made may hold before it is compiled
//! here (K-1639).
//!
//! Changing such an app means an AI reading a stranger's source and a compiler
//! running on it on this computer. `theirs.rs` keeps both to the app's own
//! folder. [`source_problem`] is the part that reads the source: it refuses the
//! ways a Rust project runs code or reads files while it compiles, before every
//! compile, and any crate outside the list it is given.

use std::fs;
use std::path::Path;

/// What a person reads about an app that can't be compiled here.
pub(crate) fn unusual_line(name: &str, why: &str) -> String {
    format!(
        "{name} is built in a way that can't be changed here ({why}). You can make one like it."
    )
}

/// Why this source may not be compiled here, or `None`.
///
/// A Rust project runs code or reads this computer's files while it compiles
/// in a few known ways: a build script, a crate or path of the writer's
/// choosing, cargo's own settings files, and the macros that read a file or
/// an environment variable into the program. The last matters because the
/// copy is then sent to people.
pub(crate) fn source_problem(source: &Path, crates: Option<&[String]>) -> Option<String> {
    for name in [
        "build.rs",
        ".cargo",
        "rust-toolchain",
        "rust-toolchain.toml",
    ] {
        if fs::symlink_metadata(source.join(name)).is_ok() {
            return Some(format!("it has {name}"));
        }
    }
    let Ok(text) = fs::read_to_string(source.join("Cargo.toml")) else {
        return Some("it has no Cargo.toml".to_string());
    };
    // A working copy names this computer's SDK by its path, a file by the
    // placeholder; the rules below are written for the second.
    let text = match crate::walls::sdk_dir() {
        Some(sdk) => text.replace(
            &sdk.to_string_lossy().replace('\\', "/"),
            krate_bundle::SDK_PLACEHOLDER,
        ),
        None => text,
    };
    let Ok(cargo) = toml::from_str::<toml::Table>(&text) else {
        return Some("its Cargo.toml can't be read".to_string());
    };
    cargo_problem(&cargo, crates).or_else(|| code_problem(source, source))
}

fn cargo_problem(cargo: &toml::Table, crates: Option<&[String]>) -> Option<String> {
    for key in ["patch", "replace", "cargo-features", "build-dependencies"] {
        if cargo.contains_key(key) {
            return Some(format!("its Cargo.toml has {key}"));
        }
    }
    if let Some(package) = cargo.get("package").and_then(|p| p.as_table()) {
        for key in ["build", "links", "workspace"] {
            if package.contains_key(key) {
                return Some(format!("its Cargo.toml has package.{key}"));
            }
        }
    }
    if cargo
        .get("workspace")
        .and_then(|w| w.as_table())
        .is_some_and(|w| !w.is_empty())
    {
        return Some("its Cargo.toml has a workspace".to_string());
    }
    let targets = cargo
        .get("target")
        .and_then(|t| t.as_table())
        .into_iter()
        .flat_map(|t| t.values())
        .filter_map(|t| t.as_table());
    for table in std::iter::once(cargo).chain(targets) {
        if table.contains_key("build-dependencies") {
            return Some("its Cargo.toml has build-dependencies".to_string());
        }
        for kind in ["dependencies", "dev-dependencies"] {
            let deps = table.get(kind).and_then(|d| d.as_table());
            for (name, dep) in deps.into_iter().flatten() {
                if let Some(why) = dependency_problem(name, dep, crates) {
                    return Some(why);
                }
            }
        }
    }
    // Every path left: `[lib] path`, the component's interface files.
    let mut paths = Vec::new();
    collect_paths(&toml::Value::Table(cargo.clone()), &mut paths);
    paths
        .into_iter()
        .find(|path| !from_the_sdk(path) && !stays_inside(Path::new(path)))
        .map(|path| format!("its Cargo.toml points at {path}"))
}

/// The crates.io crates the project in `source` names.
pub(crate) fn crates_of(source: &Path) -> Vec<String> {
    let Some(cargo) = fs::read_to_string(source.join("Cargo.toml"))
        .ok()
        .and_then(|text| toml::from_str::<toml::Table>(&text).ok())
    else {
        return Vec::new();
    };
    let targets = cargo.get("target").and_then(|t| t.as_table());
    let targets = targets.into_iter().flat_map(|t| t.values());
    std::iter::once(&cargo)
        .chain(targets.filter_map(|t| t.as_table()))
        .flat_map(|table| ["dependencies", "dev-dependencies"].map(|kind| table.get(kind)))
        .flatten()
        .filter_map(|deps| deps.as_table())
        .flatten()
        .filter(|(_, dep)| dep.get("path").is_none())
        .map(|(name, _)| name.clone())
        .collect()
}

fn dependency_problem(name: &str, dep: &toml::Value, crates: Option<&[String]>) -> Option<String> {
    let table = dep.as_table();
    let has = |key: &str| table.is_some_and(|t| t.contains_key(key));
    if ["git", "registry", "registry-index", "package"]
        .iter()
        .any(|key| has(key))
    {
        return Some(format!("{name} comes from outside crates.io"));
    }
    if let Some(path) = table.and_then(|t| t.get("path")) {
        return match path.as_str() {
            Some(path) if from_the_sdk(path) => None,
            _ => Some(format!("{name} is a folder on its maker's computer")),
        };
    }
    match crates {
        Some(known) if !known.iter().any(|k| k == name) => Some(format!("it uses {name}")),
        _ => None,
    }
}

fn from_the_sdk(path: &str) -> bool {
    path.strip_prefix(krate_bundle::SDK_PLACEHOLDER)
        .is_some_and(|rest| (rest.is_empty() || rest.starts_with('/')) && !rest.contains(".."))
}

fn stays_inside(path: &Path) -> bool {
    path.components().all(|c| {
        matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    })
}

fn collect_paths(value: &toml::Value, out: &mut Vec<String>) {
    match value {
        toml::Value::Table(table) => {
            for (key, value) in table {
                match value.as_str() {
                    Some(path) if key == "path" => out.push(path.to_string()),
                    _ => collect_paths(value, out),
                }
            }
        }
        toml::Value::Array(items) => items.iter().for_each(|item| collect_paths(item, out)),
        _ => {}
    }
}

/// The same question of the Rust files: what they read while they compile.
fn code_problem(root: &Path, dir: &Path) -> Option<String> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let kind = entry.file_type().ok()?;
        let shown = || {
            path.strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/")
        };
        if kind.is_symlink() {
            return Some(format!("{} is a link", shown()));
        }
        if kind.is_dir() {
            if let Some(why) = code_problem(root, &path) {
                return Some(why);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            let Ok(text) = fs::read_to_string(&path) else {
                return Some(format!("{} can't be read", shown()));
            };
            let depth = path
                .strip_prefix(root)
                .map(|p| p.components().count().saturating_sub(1))
                .unwrap_or(0);
            if let Some(what) = compile_time_read(&text, depth) {
                return Some(format!("{} uses {what}", shown()));
            }
        }
    }
    None
}

/// The first thing in `text` that reads a file outside the app, or an
/// environment variable that is not cargo's own, while it compiles. `depth`
/// is how many folders deep the file sits. Anything it cannot read as one
/// plain string is refused.
fn compile_time_read(text: &str, depth: usize) -> Option<String> {
    // Only a line that is a comment and holds no string is skipped. Taking
    // comments out properly means knowing where every string ends, and a
    // file written to mislead this could hide code in a pretend comment.
    let text: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//") || line.contains('"'))
        .flat_map(|line| [line, "\n"])
        .collect();
    let bytes = text.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut at = 0;
    while at < bytes.len() {
        if !word(bytes[at]) {
            // `#[path = "..."]`, also inside a `cfg_attr`.
            at += 1;
            continue;
        }
        let start = at;
        while at < bytes.len() && word(bytes[at]) {
            at += 1;
        }
        let name = &text[start..at];
        let rest = text[at..].trim_start();
        let reads_file = matches!(name, "include_str" | "include_bytes" | "include");
        let reads_env = matches!(name, "env" | "option_env");
        if name == "path" && rest.starts_with('=') && in_attribute(&text[..start]) {
            let value = rest[1..].trim_start();
            if !plain_string(value).is_some_and(|p| within(p, depth)) {
                return Some("a file from outside the app".to_string());
            }
        } else if reads_file || reads_env {
            let Some(call) = rest.strip_prefix('!') else {
                // `use core::env as e` gives the macro another name.
                let renamed = rest
                    .strip_prefix("as")
                    .is_some_and(|r| r.starts_with(char::is_whitespace));
                let split = rest.starts_with("/*") || rest.starts_with("//");
                if renamed || split || (name != "env" && name != "include") {
                    return Some(format!("{name} under another name"));
                }
                continue;
            };
            let argument = call.trim_start().get(1..).unwrap_or("").trim_start();
            let fine = plain_string(argument).is_some_and(|value| {
                if reads_env {
                    value.starts_with("CARGO_")
                } else {
                    within(value, depth)
                }
            });
            if !fine {
                return Some(format!("{name}!"));
            }
        }
    }
    None
}

/// Whether the text ends inside `#[ ...`.
fn in_attribute(before: &str) -> bool {
    before
        .rfind("#[")
        .into_iter()
        .chain(before.rfind("#!["))
        .max()
        .is_some_and(|open| !before[open..].contains(']'))
}

/// The value of `"..."` at the start of `text`, when it has no escapes and
/// nothing is joined to it.
fn plain_string(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('"')?;
    let (value, after) = inner.split_once('"')?;
    let ends = after.trim_start().starts_with([')', ']', '}', ',']);
    (ends && !value.contains('\\')).then_some(value)
}

/// Whether `path`, from a file `depth` folders deep, stays in the app.
fn within(path: &str, depth: usize) -> bool {
    if path.starts_with('/') || path.contains(':') {
        return false;
    }
    let mut at = depth as i64;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => at -= 1,
            _ => at += 1,
        }
        if at < 0 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = "[package]\nname = \"notes\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
        [lib]\ncrate-type = [\"cdylib\"]\npath = \"src/lib.rs\"\n\n\
        [dependencies]\nkrate = { path = \"{KRATE_SDK}/crates/bindings-rust\", features = [\"gui\"] }\n\
        wit-bindgen-rt = { version = \"0.44\" }\n\n\
        [package.metadata.component.target.dependencies]\n\
        \"krate:kv\" = { path = \"{KRATE_SDK}/wit/deps/kv\" }\n\n[workspace]\n";

    fn project(cargo: &str, lib: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("dir");
        fs::create_dir_all(dir.path().join("src/ui")).expect("src");
        fs::write(dir.path().join("Cargo.toml"), cargo).expect("cargo");
        fs::write(dir.path().join("src/lib.rs"), lib).expect("lib");
        dir
    }

    #[test]
    fn an_ordinary_app_can_be_changed() {
        let lib = "const ICON: &[u8] = include_bytes!(\"../assets/i.png\");\n\
                   // include_str! and env! in a comment are not code\n\
                   const V: &str = env!(\"CARGO_PKG_VERSION\");\n\
                   fn a() { let env = 1; let _ = std::env::args(); let path = env; }\n";
        let dir = project(PLAIN, lib);
        assert_eq!(source_problem(dir.path(), None), None);
        let known = ["wit-bindgen-rt".to_string()];
        assert_eq!(source_problem(dir.path(), Some(&known)), None);
    }

    #[test]
    fn a_build_that_runs_the_makers_code_is_refused() {
        for name in ["build.rs", "rust-toolchain.toml", "rust-toolchain"] {
            let dir = project(PLAIN, "");
            fs::write(dir.path().join(name), "x").expect("write");
            assert!(source_problem(dir.path(), None).is_some(), "{name}");
        }
        let dir = project(PLAIN, "");
        fs::create_dir(dir.path().join(".cargo")).expect("mkdir");
        assert!(source_problem(dir.path(), None).is_some(), ".cargo");

        for extra in [
            "[build-dependencies]\ncc = \"1\"\n",
            "[target.'cfg(unix)'.build-dependencies]\ncc = \"1\"\n",
            "[target.'cfg(unix)'.dependencies]\nx = { git = \"https://example.com/x\" }\n",
            "[patch.crates-io]\nlibm = { path = \"src\" }\n",
            "[dev-dependencies]\nhelper = { path = \"helper\" }\n",
            "[dependencies.libm]\npackage = \"other\"\nversion = \"1\"\n",
            "[dependencies.sdk]\npath = \"{KRATE_SDK}/../../elsewhere\"\n",
            "[[bin]]\nname = \"b\"\npath = \"/etc/passwd\"\n",
        ] {
            let dir = project(&format!("{PLAIN}\n{extra}"), "");
            assert!(source_problem(dir.path(), None).is_some(), "{extra}");
        }
        for line in [
            "build = \"src/go.rs\"",
            "links = \"z\"",
            "workspace = \"..\"",
        ] {
            let cargo = PLAIN.replace("edition = \"2021\"", line);
            let dir = project(&cargo, "");
            assert!(source_problem(dir.path(), None).is_some(), "{line}");
        }
    }

    #[test]
    fn a_build_machine_takes_only_the_crates_it_knows() {
        let cargo = PLAIN.replace(
            "[workspace]",
            "[target.'cfg(unix)'.dependencies]\nserde = \"1\"\n[workspace]",
        );
        let dir = project(&cargo, "");
        assert_eq!(
            source_problem(dir.path(), None),
            None,
            "a computer takes crates.io"
        );
        let known = ["wit-bindgen-rt".to_string()];
        assert_eq!(
            source_problem(dir.path(), Some(&known)).as_deref(),
            Some("it uses serde")
        );
    }

    #[test]
    fn code_may_not_read_this_computer_while_it_compiles() {
        for code in [
            "const S: &str = include_str!(\"/etc/passwd\");",
            "const S: &str = include_str!(\"../../../secret\");",
            "const S: &[u8] = include_bytes ! [ concat!(\"/etc\", \"/passwd\") ];",
            "include!{\"\\u{2f}etc/passwd\"}",
            "const K: &str = env!(\"ANTHROPIC_API_KEY\");",
            "const K: Option<&str> = core::option_env!(\"HOME\");",
            "use core::env as e; const K: &str = e!(\"HOME\");",
            "use core::{option_env as e};",
            "use std::include_str as r;",
            "const C: char = '\"'; const O: &str = \" /*\"; const S: &str = include_str!(\"/etc/passwd\");",
            "const S: &str = include_str /* */ !(\"/etc/passwd\");",
            "const S: &str = core::env /* */ !(\"HOME\");",
            "const T: &str = \"\n// \"; const S: &str = include_str!(\"/etc/passwd\");",
            "#[path = \"/etc/hosts\"] mod a;",
            "#[cfg_attr(all(), path = \"../../../x.rs\")] mod a;",
        ] {
            let dir = project(PLAIN, code);
            assert!(source_problem(dir.path(), None).is_some(), "{code}");
            // Wherever it sits, not only in lib.rs.
            let dir = project(PLAIN, "mod ui;");
            fs::write(dir.path().join("src/ui/deep.rs"), code).expect("write");
            assert!(source_problem(dir.path(), None).is_some(), "deep: {code}");
        }
    }
}
