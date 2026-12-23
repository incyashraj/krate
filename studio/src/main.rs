//! The Krate Studio shell: a window around the `krate` engine.
//!
//! Every command here spawns the same binary the terminal uses and reads the
//! same output a person at a terminal would see. The studio adds no second
//! implementation of anything -- if the engine and the studio ever disagree,
//! one of them is lying, and thin wrappers make that class of bug impossible.
//!
//! The one rule of everything user-facing: **plain words out**. Raw engine
//! lines stream to the UI's collapsed details log; what the person reads at
//! eye level is written here or in the frontend, never by a compiler.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use base64::Engine as _;
use tauri::{Emitter, Manager};

#[cfg(test)]
mod command_tests;
mod ide;
mod live_ui;
mod pretend_serial;
mod updater;

/// The one build allowed at a time, by process id, so Stop can reach it.
///
/// The engine child gets its own process group (Unix) so stopping kills the
/// whole tree -- the agent CLI and cargo underneath it -- not just the
/// parent, which would leave an orphan burning the person's AI quota after
/// they pressed Stop.
struct Running(
    Mutex<Option<u32>>,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);

impl Running {
    fn fresh() -> Self {
        Running(
            Mutex::new(None),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    }
}

/// Whether the main window has been shown. The window starts hidden so that
/// a double-clicked .krate can pass through the studio without the studio
/// appearing: the person asked for their app, not for Krate.
static WINDOW_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether a document claimed this launch during the startup grace.
static DOC_CLAIMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// When this process started, for telling a cold document-open apart from a
/// document opened into a studio someone is already using.
static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// The sign-in this Studio started and is waiting for (K-909).
///
/// Any web page can open `krate://signed-in?token=...`, and this app used
/// to adopt whatever identity arrived that way -- so a link carrying the
/// ATTACKER's session signed the person's desktop into the attacker's
/// account, and every app they then made and published went there. Now the
/// Sign in button writes a random nonce here and sends it along as
/// `app_nonce`; the hub hands it back through krate.tech/login/done, and a
/// hand-off is adopted only when it matches.
///
/// A file, not memory: on Windows and Linux the krate:// URL arrives in a
/// NEW process (argv), which must be able to read what the running Studio
/// wrote. Inside ~/.krate/studio, which is private to the owner.
const PENDING_SIGN_IN: &str = "pending-sign-in";
/// Long enough to type a password or open an email; the email link itself
/// expires in fifteen minutes.
const PENDING_SIGN_IN_SECS: u64 = 60 * 60;

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A fresh 128-bit nonce, as hex. std's RandomState is keyed from the OS
/// random source once per process, which is what an unguessable-from-a-web-
/// page nonce needs; no new dependency for it.
fn sign_in_nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let state = std::collections::hash_map::RandomState::new();
    let half = |salt: u64| {
        let mut h = state.build_hasher();
        h.write_u64(salt);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.write_u32(std::process::id());
        h.finish()
    };
    format!("{:016x}{:016x}", half(1), half(2))
}

/// How many sign-ins may be waiting at once. Pressing Sign in again (from
/// the gate, onboarding, Settings or Publish) used to overwrite the one
/// waiting, so the browser tab from the first press finished into a
/// rejection and Studio sat on "Finish in your browser" (K-971). The web's
/// own sign-in keeps five for the same reason.
const PENDING_SIGN_IN_KEEP: usize = 5;

/// The sign-ins waiting in `dir`, oldest first, stale ones dropped.
fn pending_sign_ins(dir: &Path) -> Vec<(String, u64)> {
    let now = unix_now();
    std::fs::read_to_string(dir.join(PENDING_SIGN_IN))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let nonce = parts.next()?.to_string();
            let at = parts.next()?.parse::<u64>().ok()?;
            (now.saturating_sub(at) <= PENDING_SIGN_IN_SECS).then_some((nonce, at))
        })
        .collect()
}

fn write_pending_sign_ins(dir: &Path, list: &[(String, u64)]) {
    let path = dir.join(PENDING_SIGN_IN);
    if list.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let text: String = list.iter().map(|(n, at)| format!("{n} {at}\n")).collect();
    let _ = std::fs::write(path, text);
}

/// Remember a new pending sign-in in `dir` and return its nonce. Earlier
/// ones that are still fresh stay valid, up to PENDING_SIGN_IN_KEEP.
fn begin_sign_in(dir: &Path) -> String {
    let nonce = sign_in_nonce();
    let mut list = pending_sign_ins(dir);
    list.push((nonce.clone(), unix_now()));
    let skip = list.len().saturating_sub(PENDING_SIGN_IN_KEEP);
    write_pending_sign_ins(dir, &list[skip..]);
    nonce
}

/// Is `offered` the nonce of a sign-in waiting in `dir`? A match is used
/// up, so the same hand-off cannot be replayed; the others stay waiting.
fn take_sign_in(dir: &Path, offered: &str) -> bool {
    if offered.is_empty() {
        return false;
    }
    let mut list = pending_sign_ins(dir);
    let Some(i) = list.iter().position(|(n, _)| n == offered) else {
        return false;
    };
    list.remove(i);
    write_pending_sign_ins(dir, &list);
    true
}

/// Parse a krate://signed-in handoff (query or fragment) and store the
/// identity through the engine. Used by the macOS open event and by the
/// argv path Windows and Linux deliver scheme URLs through.
fn adopt_from_uri(uri: &str) -> bool {
    let Ok(url) = url::Url::parse(uri) else {
        return false;
    };
    let payload = url
        .query()
        .map(str::to_string)
        .or_else(|| url.fragment().map(str::to_string))
        .unwrap_or_default();
    let fields: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(payload.as_bytes()).collect();
    let (token, login) = (
        fields.get("token").cloned().unwrap_or_default(),
        fields.get("login").cloned().unwrap_or_default(),
    );
    if token.is_empty() || login.is_empty() {
        return false;
    }
    // Only the sign-in this Studio asked for (K-909). A hand-off with no
    // nonce, or somebody else's, is dropped without touching the account.
    let offered = fields.get("app_nonce").cloned().unwrap_or_default();
    if !take_sign_in(&studio_dir(), &offered) {
        return false;
    }
    let identity = serde_json::json!({
        "login": login,
        "name": fields.get("name").cloned().unwrap_or_default(),
        "avatar_url": fields.get("avatar_url").cloned().unwrap_or_default(),
        "token": token,
    });
    let Ok(engine) = engine() else { return false };
    silent_cmd(&engine)
        .args(["account", "adopt"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write as _;
            child
                .stdin
                .take()
                .map(|mut sin| sin.write_all(identity.to_string().as_bytes()))
                .transpose()?;
            child.wait()
        })
        .map(|status| status.success())
        .unwrap_or(false)
}

fn show_main_window(app: &tauri::AppHandle) {
    WINDOW_SHOWN.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Where the engine lives, most-deliberate first.
///
/// 1. `KRATE_STUDIO_ENGINE` -- development, and the only way to be certain
///    which binary answered (K-030: a debug build shadowing the release on
///    PATH made a fixed bug appear to come back twice).
/// 2. Beside this executable -- how a bundled Krate.app ships, engine and
///    shell in one directory, versioned together.
/// 3. `krate` on PATH -- a plain CLI install, last because it is the least
///    certain of the three.
///
/// The engine that shipped with the Studio at `me`, wherever this
/// platform's bundler put it.
fn engine_near(me: &std::path::Path, name: &str) -> Option<PathBuf> {
    let dir = me.parent()?;
    // Beside the executable: a dev build, or a Windows install where the
    // bundler puts resources alongside the binary.
    let sibling = dir.join(name);
    if sibling.exists() {
        return Some(sibling);
    }
    // A dev studio lives at <repo>/studio/target/debug/; the engine it
    // belongs with lives at <repo>/target/debug/. Resolving it by
    // construction beats hoping PATH agrees -- the bare name has picked
    // stale installed binaries before (K-180).
    if let Some(repo) = dir.ancestors().nth(3) {
        let dev_engine = repo.join("target").join("debug").join(name);
        if dev_engine.exists() {
            return Some(dev_engine);
        }
    }
    // Where each bundler puts the resources:
    //   bin                   Windows (resources beside the .exe)
    //   ../Resources/bin      macOS .app (Contents/Resources, not MacOS)
    //   ../lib/Krate/bin      Linux AppImage and .deb (usr/bin/krate-studio
    //                         with resources in usr/lib/<productName>/).
    //                         Missing, so Linux Studio fell back to a bare
    //                         `krate` on PATH and said "could not run the
    //                         Krate engine: No such file or directory" on
    //                         every machine without a separate install (K-932).
    for rel in [
        "bin",
        "../Resources/bin",
        "../Resources",
        "../lib/Krate/bin",
    ] {
        let candidate = dir.join(rel).join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn engine() -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("KRATE_STUDIO_ENGINE") {
        let path = PathBuf::from(explicit);
        if path.exists() {
            return Ok(path);
        }
        return Err(format!(
            "KRATE_STUDIO_ENGINE points at {}, which does not exist",
            path.display()
        ));
    }

    let name = if cfg!(windows) { "krate.exe" } else { "krate" };
    if let Ok(me) = std::env::current_exe() {
        if let Some(found) = engine_near(&me, name) {
            return Ok(found);
        }
    }
    Ok(PathBuf::from(name))
}

/// Does the engine beside this Studio still speak the commands this Studio
/// depends on?
///
/// Not a version comparison, deliberately. The failure this exists to catch
/// (K-180) was an engine ten days old that reported the SAME version number
/// as the current one -- Cargo.toml sat at 0.1.28 through v0.1.58 -- so
/// comparing versions would have stayed silent through the
/// exact bug it was meant to find. Worse, a released Studio is stamped
/// `0.1.58` while a released engine reports `v0.1.58`, so the honest pair
/// differs by a leading `v` and a string check would cry wolf on every
/// correct install.
///
/// What actually differed was capability: the stale engine had no `plan`
/// subcommand at all. So ask it that, the only question whose answer is not
/// a guess. clap exits 2 on an unrecognised subcommand and 0 on
/// `plan --help`, which makes this a real feature test.
///
/// Cached: this spawns a process, and the answer cannot change while the
/// Studio runs.
fn engine_speaks_plan() -> bool {
    static SPEAKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SPEAKS.get_or_init(|| match engine() {
        Ok(path) => probe_speaks_plan(&path),
        Err(_) => false,
    })
}

/// The probe itself, separated from the cache so a test can run it against a
/// real binary. A missing or unrunnable engine answers `false`: this question
/// is only ever asked to decide whether to warn, and something we cannot run
/// certainly cannot plan.
fn probe_speaks_plan(engine: &Path) -> bool {
    silent_cmd(engine)
        .arg("plan")
        .arg("--help")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Seed the agent's isolated config dir from the person's real one.
/// Remove every value that names a path inside the person's home.
///
/// Recursive and shape-agnostic: object keys, object values, and array
/// entries are all checked, because the agent's config has used all three
/// to hold paths. Anything under the home directory is dropped -- objects
/// keyed by a path lose the whole entry, strings become empty.
///
/// Deliberately blunt. A path we keep by accident is a system permission
/// dialog with Krate's name on it; a setting we drop by accident is a
/// preference the agent re-derives. The asymmetry decides the design.
fn strip_personal_paths(value: &mut serde_json::Value, home: &Path) {
    let home_prefix = home.to_string_lossy().to_string();
    let looks_personal = |s: &str| s.starts_with(&home_prefix) || s.starts_with("~/");
    match value {
        serde_json::Value::Object(map) => {
            let doomed: Vec<String> = map.keys().filter(|k| looks_personal(k)).cloned().collect();
            for key in doomed {
                map.remove(&key);
            }
            for (_, v) in map.iter_mut() {
                strip_personal_paths(v, home);
            }
        }
        serde_json::Value::Array(items) => {
            items.retain(|v| !matches!(v, serde_json::Value::String(s) if looks_personal(s)));
            for v in items.iter_mut() {
                strip_personal_paths(v, home);
            }
        }
        serde_json::Value::String(s) if looks_personal(s) => {
            s.clear();
        }
        _ => {}
    }
}

fn seed_agent_config(agent_home: &Path) {
    let home = dirs_home();
    // Settings minus EVERY path that points into the person's own folders.
    //
    // Blanking `projects` alone was not enough, and the proof was a system
    // dialog: a fresh bundle asked for Downloads AND for files managed by
    // OneDrive. The surviving culprit was `githubRepoPaths`, which still
    // listed `~/Downloads/Personal_web`; the agent stats the paths in its
    // config at startup, inside our process, so macOS names Krate. Naming
    // keys one at a time loses this game -- the agent's config format is
    // not ours and gains keys we do not control.
    //
    // So the rule is structural, not a list: walk the whole document and
    // drop any string that looks like a path into the person's home. What
    // survives is settings and flags, which is all the agent needs.
    if let Ok(text) = std::fs::read_to_string(home.join(".claude.json")) {
        if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) {
            value["projects"] = serde_json::json!({});
            strip_personal_paths(&mut value, &home);
            let _ = std::fs::write(
                agent_home.join(".claude.json"),
                serde_json::to_string(&value).unwrap_or_default(),
            );
        }
    }
    // Claude's credential is NOT copied here (K-882). This wrote the whole
    // keychain credential, refresh token included, into the agent's config
    // dir before every build: a second owner of one rotating OAuth token.
    // The agent refreshed its copy, the person's own sign-in or the copy
    // died, and builds failed in a second with "OAuth session expired and
    // could not be refreshed" while `claude` worked in a terminal. The
    // engine now hands the agent only its current access token at spawn.
    // Remove what earlier versions left, so it can never be read again.
    if agent_home != home {
        for fork in [
            agent_home.join(".credentials.json"),
            agent_home.join(".claude").join(".credentials.json"),
        ] {
            if fork.is_symlink() || fork.is_file() {
                let _ = std::fs::remove_file(&fork);
            }
        }
    }

    // Every OTHER AI's sign-in, for the same reason Claude's is here.
    //
    // The engine has its own copy of this, and it was fixed there first
    // (K-189) -- but the Studio sets HOME to the confined directory BEFORE
    // the engine runs, so the engine's seeding was already too late to
    // matter for a Studio build. A first user updated to the release
    // carrying that fix and still could not build: her report says
    // "agent codex: working" and her transcript says
    //   401 Unauthorized: Missing bearer or basic authentication in header
    // which is a Codex that found no credential at all (K-191).
    //
    // Shallow on purpose. A credential is a small file at the top of the
    // tool's config directory; the subdirectories are session history and
    // caches -- exactly the material the confined home exists to keep out
    // of the agent's reach.
    // Not .codex or .grok: the engine runs each with its own CODEX_HOME /
    // GROK_HOME (K-882); a copied auth.json is a second owner of a rotating
    // refresh token.
    if agent_home != home {
        let _ = std::fs::remove_file(agent_home.join(".codex").join("auth.json"));
        let _ = std::fs::remove_file(agent_home.join(".grok").join("auth.json"));
    }
    for dir in [".gemini", ".copilot"] {
        let from = home.join(dir);
        if from.is_dir() {
            let _ = copy_dir_shallow(&from, &agent_home.join(dir));
        }
    }
    for dir in ["gemini", "github-copilot"] {
        let from = home.join(".config").join(dir);
        if from.is_dir() {
            let _ = std::fs::create_dir_all(agent_home.join(".config"));
            let _ = copy_dir_shallow(&from, &agent_home.join(".config").join(dir));
        }
    }

    // Empty history beats absent history: nothing to stat, nothing to miss.
    let _ = std::fs::write(agent_home.join("history.jsonl"), "");
}

/// Copy the files directly inside `from` into `to`, creating `to`.
///
/// Shallow deliberately -- see the note in seed_agent_config about why the
/// subdirectories must not travel.
fn copy_dir_shallow(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            let _ = std::fs::copy(entry.path(), to.join(entry.file_name()));
        }
    }
    Ok(())
}

/// Build a Command that never flashes a console. The engine is a
/// console-subsystem binary on Windows; spawned plainly from a GUI it brings
/// a black terminal with it -- over the sign-in code, behind every opened
/// app, on every probe.
fn silent_cmd(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // Never inherit the launcher's working directory.
    //
    // A Finder-launched .app runs with cwd `/` (confirmed with lsof on the
    // running bundle: `cwd DIR ... /`). Anything spawned from here inherits
    // it, and a child that resolves a relative path then walks the real
    // filesystem root -- which is what makes macOS ask, in Krate's name, to
    // read Downloads or a mounted network volume. run_author already did
    // this for the authoring child; every other command was still starting
    // at `/` (K-219).
    let work = studio_dir().join("work");
    if work.is_absolute() && std::fs::create_dir_all(&work).is_ok() {
        cmd.current_dir(work);
    } else {
        // Never leave a child at the launcher's cwd; temp is always real.
        cmd.current_dir(std::env::temp_dir());
    }
    cmd
}

/// Open a URL in the person's browser on whatever OS this is. `/usr/bin/open`
/// is macOS-only; calling it on Windows was "The system cannot find the path
/// specified" on the sign-in button.
fn open_url(url: &str) -> Result<(), String> {
    // Only web links. Everything that reaches here is a URL Studio built,
    // but some parts come from the network (an update version, a checkout
    // link), and an opener is no place to find out one of them was a path.
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("that is not a web link".to_string());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    // Not `cmd /C start "" <url>`: cmd reads `&` as "and then run", so a
    // link with two query parameters was cut at the first `&` and whatever
    // followed it ran as a command. url.dll hands the URL straight to the
    // default browser, untouched.
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = silent_cmd("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url)
        .status()
        .map_err(|err| err.to_string())
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err("could not open the browser".to_string())
            }
        })
}

fn studio_dir() -> PathBuf {
    studio_dir_in(&dirs_home())
}

/// Studio's state folder under a given home, made if it is not there yet.
///
/// Split out from `studio_dir()` so the home is an argument rather than a
/// read of the process environment: a test can ask what a fresh home says
/// without setting HOME on the whole process, which is racy once tests run
/// side by side.
fn studio_dir_in(home: &Path) -> PathBuf {
    let dir = home.join(".krate").join("studio");
    let _ = std::fs::create_dir_all(dir.join("sessions"));
    private_dir(&dir);
    private_dir(&dir.join("sessions"));
    dir
}

/// Make a directory the owner's business only, where the platform says so.
///
/// Studio's state -- what you asked for, the code that came back, the
/// screenshots -- is nobody else's business on a shared machine, and it was
/// being created with whatever the process umask allowed (IC-311). 0700 is
/// the same rule ~/.ssh uses, for the same reason.
fn private_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Write a state file so a reader never sees a half-written one, and so
/// nobody else on the machine can read it (IC-311).
///
/// Every one of these used to be a direct `fs::write` to the final path: a
/// crash or a full disk mid-write left a truncated file, and the next read
/// got invalid JSON and silently fell back to defaults -- somebody's settings
/// or a session's history, gone, with nothing said. The bytes now land in a
/// unique sibling, get flushed to the disk, and are renamed into place, so
/// the final path only ever holds a complete file. On unix it is created
/// 0600 before anything is written to it.
fn write_private_atomic(path: &Path, body: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| "no parent directory".to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "state".to_string());
    let staging = parent.join(format!(".{name}.{}.tmp", std::process::id()));

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&staging)
        .map_err(|e| format!("could not open {}: {e}", staging.display()))?;
    if let Err(e) = file.write_all(body) {
        let _ = std::fs::remove_file(&staging);
        return Err(format!("could not write {}: {e}", staging.display()));
    }
    // Flushed before the rename, or the rename can publish a name whose
    // contents have not reached the disk yet.
    if let Err(e) = file.sync_all() {
        let _ = std::fs::remove_file(&staging);
        return Err(format!("could not flush {}: {e}", staging.display()));
    }
    drop(file);
    std::fs::rename(&staging, path).map_err(|e| {
        let _ = std::fs::remove_file(&staging);
        format!("could not save {}: {e}", path.display())
    })
}

/* ---- settings --------------------------------------------------------- */

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Settings {
    /// Where finished .krate files land. Their folder, their choice.
    out_dir: String,
    /// Which AI authors, by provider name.
    agent: String,
    /// "Keep the request with the app" (IC-954): the request goes into the
    /// app's build record, not only its fingerprint. Off unless chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keep_prompt: Option<bool>,
    /// "Make an icon for new apps" (IC-1017): the AI draws each new app's
    /// icon in the same pass. On unless turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ai_icon: Option<bool>,
}

/// Studio's mark on what it builds (IC-954): the engine's build record says
/// "krate studio", and keeps the request when the person chose to.
fn studio_build(cmd: &mut Command) {
    cmd.env("KRATE_BUILT_BY", "studio");
    let settings = settings_get();
    if settings.keep_prompt == Some(true) {
        cmd.arg("--keep-prompt");
    }
    // The engine and the AI it drives read this; a change keeps the icon
    // the app already has either way.
    if settings.ai_icon == Some(false) {
        cmd.env("KRATE_AI_ICON", "0");
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // ~/Krate Apps, not ~/Documents/Krate Apps.
            //
            // macOS guards Documents, Desktop and Downloads with TCC, so
            // writing the first app there made the system demand access to the
            // person's Documents folder -- an alarming prompt from an app that
            // only wanted to save a file it just made. The home folder itself
            // is not guarded, so the default now writes somewhere the person
            // can see without anyone being asked for anything.
            //
            // Still a setting: someone who wants it in Documents picks that,
            // and macOS asks them once, in response to their own choice.
            out_dir: dirs_home().join("Krate Apps").display().to_string(),
            agent: "claude".to_string(),
            keep_prompt: None,
            ai_icon: None,
        }
    }
}

/// Diagnostic: let the frontend write a line into the same stderr log the
/// backend uses, so the freeze can be traced across the JS/Rust boundary.
/// Temporary, for K-136.
#[tauri::command]
fn dbg_log(line: String) {
    eprintln!("[ui] {line}");
}

#[tauri::command]
fn settings_get() -> Settings {
    let mut settings: Settings = std::fs::read_to_string(studio_dir().join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();

    // Move anyone still pointing at the old default out of ~/Documents.
    //
    // Changing the default only helps new installs; a person who ran an
    // earlier build has the Documents path saved and would keep meeting the
    // TCC prompt forever. Only the exact old default is migrated -- a folder
    // someone chose themselves is their choice and is left alone, even if it
    // is inside Documents.
    let old_default = dirs_home().join("Documents").join("Krate Apps");
    if Path::new(&settings.out_dir) == old_default {
        settings.out_dir = Settings::default().out_dir;
        let _ = settings_set(settings.clone());
    }
    settings
}

#[tauri::command]
fn settings_set(settings: Settings) -> Result<(), String> {
    let mut settings = settings;
    // A screen that saves only the folder and the AI leaves the person's
    // "Keep the request with the app" choice as it was.
    let stored = std::fs::read_to_string(studio_dir().join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Settings>(&text).ok());
    if settings.keep_prompt.is_none() {
        settings.keep_prompt = stored.as_ref().and_then(|stored| stored.keep_prompt);
    }
    // And "Make an icon for new apps" the same way.
    if settings.ai_icon.is_none() {
        settings.ai_icon = stored.as_ref().and_then(|stored| stored.ai_icon);
    }
    let body = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    write_private_atomic(&studio_dir().join("settings.json"), body.as_bytes())
}

/* ---- first run: have we said hello yet? -------------------------------
 *
 * "Has this person been through onboarding" used to live in localStorage,
 * and on macOS WebKit keeps localStorage under the REAL
 * ~/Library/WebKit/dev.krate.studio whatever $HOME says. So the answer was
 * recorded somewhere that has nothing to do with the home the rest of
 * Studio's state lives in, and the two could disagree: a fresh HOME gave a
 * brand new ~/.krate with no sessions and no settings, and still skipped
 * onboarding because the browser store remembered. An agent driving Studio
 * as a new person never saw the first-run screens at all (K-808).
 *
 * It now sits beside settings.json and the sessions, under
 * ~/.krate/studio/, read through the same invoke seam as everything else.
 * One home, one answer. */

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct FirstRun {
    /// True once the person has finished or skipped the welcome.
    onboarded: bool,
}

fn first_run_path(dir: &Path) -> PathBuf {
    dir.join("first-run.json")
}

/// What the file in `dir` says. A missing or unreadable file reads as "not
/// yet" -- the welcome shown a second time is a small annoyance, and the
/// alternative is skipping it for someone who has never seen it.
fn first_run_read(dir: &Path) -> bool {
    std::fs::read_to_string(first_run_path(dir))
        .ok()
        .and_then(|text| serde_json::from_str::<FirstRun>(&text).ok())
        .map(|state| state.onboarded)
        .unwrap_or(false)
}

fn first_run_write(dir: &Path, onboarded: bool) -> Result<(), String> {
    let body = serde_json::to_string_pretty(&FirstRun { onboarded }).map_err(|e| e.to_string())?;
    write_private_atomic(&first_run_path(dir), body.as_bytes())
}

#[tauri::command]
fn onboarded_get() -> bool {
    first_run_read(&studio_dir())
}

#[tauri::command]
fn onboarded_set(done: bool) -> Result<(), String> {
    first_run_write(&studio_dir(), done)
}

/* ---- sessions: the development history -------------------------------- */

/// One conversation and the app it produced. Stored whole as JSON, one file
/// per session, so history survives anything short of deleting the folder --
/// a person who gets feedback on their app next week reopens this and says
/// what to change.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Session {
    id: String,
    title: String,
    created: u64,
    updated: u64,
    messages: Vec<serde_json::Value>,
    result: Option<serde_json::Value>,
    /// Everything else the UI records, kept losslessly. This struct used
    /// to whitelist its six fields, and every other fact the UI saved --
    /// failedRequest, buildStarted, the pending_path written value-level
    /// by the shell itself -- silently vanished on the next round trip.
    /// A failed session came back from disk with no memory of failing,
    /// re-armed its Build button, and said "waiting on you" over its own
    /// failure card (K-203, screenshots in hand).
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

#[tauri::command]
fn sessions_list() -> Vec<Session> {
    let dir = studio_dir().join("sessions");
    let mut sessions: Vec<Session> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| std::fs::read_to_string(e.path()).ok())
                .filter_map(|text| serde_json::from_str(&text).ok())
                .collect()
        })
        .unwrap_or_default();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
    sessions
}

/// Pull the account's sessions from the hub and merge them into the local
/// ones, newest write per id winning.
///
/// This is the other half of the browser hand-off: somebody makes an app at
/// krate.tech/app, downloads Studio, signs in, and the conversation is here
/// -- a real session they can carry on editing, not a receipt. Without it
/// the browser's work dies in localStorage and the desktop starts empty.
///
/// Best-effort by design. Signed out, offline, or a hub that answers badly
/// all mean "no remote sessions", never an error the person has to dismiss:
/// their local work is unaffected either way.
#[tauri::command]
async fn sessions_pull() -> Result<usize, String> {
    let Some(token) = hub_token() else {
        return Ok(0);
    };
    let url = format!("{}/sessions", hub_url());
    let pulled = tauri::async_runtime::spawn_blocking(move || {
        let response = krate_http::get(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .ok()?;
        let body: serde_json::Value = response.into_json().ok()?;
        let list = body.get("sessions")?.as_array()?.clone();
        Some(list)
    })
    .await
    .map_err(|err| err.to_string())?
    .unwrap_or_default();

    let mut merged = 0usize;
    let out_dir = PathBuf::from(settings_get().out_dir);
    for value in pulled {
        let Ok(mut remote) = serde_json::from_value::<Session>(value) else {
            continue;
        };
        let local_is_newer = sessions_list()
            .iter()
            .any(|s| s.id == remote.id && s.updated >= remote.updated);
        if local_is_newer {
            continue;
        }
        // An app made on the web arrives as a URL on the build service.
        // Fetch it into the person's apps folder now, with the same
        // sign-in, so "carry on editing in Studio" is a file on disk and
        // every button that needs a local path (open, change, send) works
        // on it. A fetch that fails leaves the session as it came: the
        // sentence and the picture are still theirs, and the next pull
        // tries again.
        if let Some(result) = remote.result.as_mut() {
            let token = hub_token().unwrap_or_default();
            let _ = import_web_result(result, &out_dir, |url| fetch_with_token(url, &token));
        }
        if session_save(remote).is_ok() {
            merged += 1;
        }
    }
    Ok(merged)
}

/// GET a URL with the hub's bearer token, the way the build service expects
/// it (a web-made app is readable only by the account that made it).
fn fetch_with_token(url: &str, token: &str) -> Result<Vec<u8>, String> {
    let response = krate_http::get(url)
        .set("Authorization", &format!("Bearer {token}"))
        .timeout(std::time::Duration::from_secs(60))
        .call()
        .map_err(|err| err.to_string())?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut bytes)
        .map_err(|err| err.to_string())?;
    Ok(bytes)
}

/// Turn a web-made result (`web: true`, `path` an https URL) into a local
/// one: the file is fetched into `out_dir` under the app's own name, `path`
/// becomes that file, `web` is cleared, and `imported_from` keeps the URL.
/// A result that is already local, or not marked web, is left alone. Only a
/// whole download lands: bytes go to a staging name and are renamed into
/// place, so a broken fetch never leaves half an app where a whole one
/// should be. Returns whether the result changed.
fn import_web_result<F>(
    result: &mut serde_json::Value,
    out_dir: &Path,
    fetch: F,
) -> Result<bool, String>
where
    F: Fn(&str) -> Result<Vec<u8>, String>,
{
    let is_web = result.get("web").and_then(|v| v.as_bool()).unwrap_or(false);
    let url = result
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !is_web || !(url.starts_with("https://") || url.starts_with("http://")) {
        return Ok(false);
    }
    let name = result
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("app.krate");
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let file_name = if safe.ends_with(".krate") {
        safe
    } else {
        format!("{safe}.krate")
    };
    std::fs::create_dir_all(out_dir).map_err(|err| err.to_string())?;
    let bytes = fetch(&url)?;
    if bytes.is_empty() {
        return Err("the build service returned an empty file".to_string());
    }
    let destination = out_dir.join(&file_name);
    let staging = out_dir.join(format!(".{file_name}.{}.partial", std::process::id()));
    std::fs::write(&staging, &bytes).map_err(|err| err.to_string())?;
    std::fs::rename(&staging, &destination).map_err(|err| {
        let _ = std::fs::remove_file(&staging);
        err.to_string()
    })?;
    if let Some(map) = result.as_object_mut() {
        map.insert(
            "path".to_string(),
            serde_json::Value::String(destination.display().to_string()),
        );
        map.insert("web".to_string(), serde_json::Value::Bool(false));
        map.insert("imported_from".to_string(), serde_json::Value::String(url));
    }
    Ok(true)
}

#[tauri::command]
fn session_save(mut session: Session) -> Result<(), String> {
    // The id is ours (a timestamp), but never trust a path component you did
    // not mint this second.
    if !session_id_ok(&session.id) {
        return Err("bad session id".to_string());
    }
    // The screenshot lives beside the JSON, never inside it. Inlined as a
    // base64 data URL it made every session file megabytes, and sessions_list
    // parses every file on every visit to the home screen -- ten apps in,
    // opening Krate was reading tens of megabytes to draw a grid. The JSON
    // keeps the marker "file"; session_shot hands the pixels over on demand.
    // Old sessions with an inline shot migrate the first time they are saved.
    if let Some(result) = session.result.as_mut() {
        if let Some(data) = result["shot"].as_str() {
            if let Some(b64) = data.strip_prefix("data:image/png;base64,") {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                    let png = studio_dir()
                        .join("sessions")
                        .join(format!("{}.shot.png", session.id));
                    if write_private_atomic(&png, &bytes).is_ok() {
                        result["shot"] = serde_json::json!("file");
                    }
                }
            }
        }
    }
    let path = studio_dir()
        .join("sessions")
        .join(format!("{}.json", session.id));
    let body = serde_json::to_string_pretty(&session).map_err(|e| e.to_string())?;
    write_private_atomic(&path, body.as_bytes())?;

    // Then push it to the account, so the same conversation is there in a
    // browser tab and on a second machine.
    //
    // Disk first and never conditional on the network: losing what somebody
    // just typed because a request did not land is the one outcome worth
    // ruling out entirely. Signed out or offline, this is simply skipped and
    // the local file is the whole truth.
    session_push(body);
    Ok(())
}

/// Send one already-saved session to the hub, in the background.
///
/// Detached on purpose: `session_save` is called on every edit and must stay
/// instant. A failure here is not worth telling anyone about -- the next
/// successful save or pull reconciles it, and the local copy was never at
/// risk.
fn session_push(body: String) {
    let Some(token) = hub_token() else {
        return;
    };
    let url = format!("{}/sessions", hub_url());
    std::thread::spawn(move || {
        let _ = krate_http::post(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("Content-Type", "application/json")
            .timeout(std::time::Duration::from_secs(15))
            .send_string(&body);
    });
}

/// One session's screenshot as a data URL, read on demand. The grid asks for
/// these lazily, card by card, instead of every visit paying for every shot.
#[tauri::command]
fn session_shot(id: String) -> Result<String, String> {
    if !session_id_ok(&id) {
        return Err("bad session id".to_string());
    }
    let png = studio_dir().join("sessions").join(format!("{id}.shot.png"));
    let bytes = std::fs::read(png).map_err(|_| "no shot for this session".to_string())?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[tauri::command]
fn session_delete(id: String) -> Result<(), String> {
    if !session_id_ok(&id) {
        return Err("bad session id".to_string());
    }
    let _ = std::fs::remove_file(studio_dir().join("sessions").join(format!("{id}.json")));
    let _ = std::fs::remove_file(studio_dir().join("sessions").join(format!("{id}.shot.png")));
    Ok(())
}

/* ---- usage counting: the person's answer (K-1540) ---------------------
 *
 * Studio runs the engine with pipes, so the engine's first-run question
 * can never be asked here, and a run that was never asked counts nothing.
 * This is how a Studio person answers: the switch in Settings runs the
 * same `krate telemetry on|off` a terminal person runs, so the answer lands
 * in the one place every run reads it. */

/// `krate telemetry --json`: the answer on record ("yes", "no" or
/// "unasked"), whether this run counts, and whether the organisation turned
/// counting off.
#[tauri::command]
async fn usage_get() -> Result<serde_json::Value, String> {
    telemetry_json(None)
}

/// Record the person's answer, and hand back what is now on record.
#[tauri::command]
async fn usage_set(on: bool) -> Result<serde_json::Value, String> {
    telemetry_json(Some(on))
}

fn telemetry_json(answer: Option<bool>) -> Result<serde_json::Value, String> {
    let engine = engine()?;
    let state = match answer {
        Some(true) => "on",
        Some(false) => "off",
        None => "status",
    };
    let out = silent_cmd(&engine)
        .args(["telemetry", "--json", state])
        .output()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    serde_json::from_slice(&out.stdout)
        .map_err(|_| String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/* ---- account ---------------------------------------------------------- */

#[tauri::command]
async fn account_status() -> Result<serde_json::Value, String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["account", "--json"])
        .output()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    serde_json::from_slice(&out.stdout)
        .map_err(|_| String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// Sign in: the engine runs GitHub's device flow and speaks NDJSON. Each
/// step goes straight to the UI -- the code the person must type appears the
/// moment GitHub issues it, and the screen flips the moment approval lands.
#[tauri::command]
async fn account_login(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        let mut child = silent_cmd(&engine)
            // `--json` belongs to `account`, not to `login`. As
            // `account login --json` the engine answers "unexpected argument
            // '--json' found" and exits, so signing in failed instantly in
            // every shipped build -- the studio then showed a BUILD error
            // ("Something in the build went wrong") because the sign-in path
            // reused the build-error wording. Nobody could get past the gate.
            .args(["account", "--json", "login"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not start the Krate engine: {err}"))?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
        {
            if let Ok(step) = serde_json::from_str::<serde_json::Value>(&line) {
                let _ = app.emit("login-step", &step);
            }
        }
        let status = child.wait().map_err(|err| err.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("sign-in did not complete".to_string())
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn account_logout() -> Result<(), String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["account", "logout"])
        .output()
        .map_err(|err| err.to_string())?;
    if !out.status.success() {
        // Saying "signed out" while still signed in is worse than saying so.
        let why = String::from_utf8_lossy(&out.stderr);
        let why = why.trim().trim_start_matches("error: ").trim();
        return Err(if why.is_empty() {
            "could not sign out; try again".to_string()
        } else {
            why.to_string()
        });
    }
    Ok(())
}

/* ---- agents ----------------------------------------------------------- */

#[derive(serde::Serialize)]
struct AgentInfo {
    name: String,
    label: String,
    state: String,
    detail: String,
    remedy: Option<String>,
    /// The sign-in line a person types, read from the installed tool by
    /// the engine (`claude auth login`), for "Copy the command".
    sign_in_command: Option<String>,
    /// "browser" or "terminal": how Sign in will go.
    sign_in_kind: Option<String>,
}

/// Forget what we last decided about each AI, then ask again.
///
/// A readiness answer is cached for fifteen minutes, keyed on the tool's path
/// and mtime -- and signing in changes neither. So somebody who signed in to
/// Claude in a terminal and came straight back was still told it was not
/// ready, with no way to say "look again" short of waiting out the timer.
/// This is that button.
#[tauri::command]
async fn refresh_agents() -> Result<Vec<AgentInfo>, String> {
    {
        let cache = dirs_home().join(".krate").join("cache");
        if let Ok(entries) = std::fs::read_dir(&cache) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("ai-probe-") && name.ends_with(".json") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    agents().await
}

/// Whether an API key is stored, per vendor, and where it lives.
///
/// Never returns the key itself. The UI only needs to know that one is set
/// and where it is kept, and a credential that never crosses the bridge
/// cannot leak through a webview.
#[derive(serde::Serialize)]
struct ApiKeyInfo {
    vendor: String,
    label: String,
    set: bool,
    /// "in your keychain", "encrypted on this machine", "from the environment"
    where_kept: String,
    /// Set from the environment, so Studio must not offer to change it.
    from_env: bool,
}

#[tauri::command]
async fn api_keys() -> Result<Vec<ApiKeyInfo>, String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["api-key", "status"])
        .output()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut infos = Vec::new();
    for (vendor, label) in [("anthropic", "Anthropic"), ("openai", "OpenAI")] {
        let line = text
            .lines()
            .find(|l| l.trim_start().starts_with(vendor))
            .unwrap_or("");
        let set = line.contains(" set,");
        let from_env = line.contains("from the environment");
        let where_kept = if !set {
            String::new()
        } else if from_env {
            "from the environment".to_string()
        } else if line.contains("keychain") {
            "in your keychain".to_string()
        } else {
            "encrypted on this machine".to_string()
        };
        infos.push(ApiKeyInfo {
            vendor: vendor.to_string(),
            label: label.to_string(),
            set,
            where_kept,
            from_env,
        });
    }
    Ok(infos)
}

/// Save an API key. The key goes in on stdin, never as an argument: an
/// argument is visible in the process list to every other program running
/// as this user.
#[tauri::command]
async fn api_key_set(vendor: String, key: String) -> Result<String, String> {
    use std::io::Write;
    let engine = engine()?;
    let mut child = silent_cmd(&engine)
        .args(["api-key", "set", &vendor])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    child
        .stdin
        .as_mut()
        .ok_or("could not write the key")?
        .write_all(format!("{}\n", key.trim()).as_bytes())
        .map_err(|err| format!("could not write the key: {err}"))?;
    let out = child
        .wait_with_output()
        .map_err(|err| format!("the engine did not finish: {err}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .trim_start_matches("error: ")
            .to_string())
    }
}

#[tauri::command]
async fn api_key_forget(vendor: String) -> Result<(), String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["api-key", "forget", &vendor])
        .output()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Where a session's source crate is, found on demand.
///
/// create_app reports this for new builds, but every app made before that
/// has a session with no source_dir and a workspace sitting on disk all
/// the same. Deriving it from the session id means Source works for the
/// whole library rather than only for apps built from today.
/// A session id names files and folders, so it is letters, digits and
/// dashes only, and never empty: "" named `sessions/.json` and pointed at
/// the builds folder itself.
fn session_id_ok(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[tauri::command]
fn session_source_dir(session: String) -> Result<String, String> {
    if !session_id_ok(&session) {
        return Err("bad session id".to_string());
    }
    let work = studio_dir().join("builds").join(&session);
    if work.join("Cargo.toml").is_file() {
        return Ok(work.display().to_string());
    }
    let found = std::fs::read_dir(&work)
        .map_err(|_| "no build workspace for this app".to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("Cargo.toml").is_file());
    match found {
        Some(dir) => Ok(dir.display().to_string()),
        None => Err("no source folder for this app".to_string()),
    }
}

/// Which AIs this machine can author with, through `krate ai --json`.
#[tauri::command]
async fn agents() -> Result<Vec<AgentInfo>, String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["ai", "--json"])
        .output()
        .map_err(|err| {
            format!(
                "could not run the Krate engine at {}: {err}",
                engine.display()
            )
        })?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let parsed: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout)
        .map_err(|err| format!("the engine's agent list did not parse: {err}"))?;
    Ok(parsed
        .into_iter()
        .map(|a| AgentInfo {
            name: a["name"].as_str().unwrap_or("").to_string(),
            label: a["label"].as_str().unwrap_or("").to_string(),
            state: a["state"].as_str().unwrap_or("missing").to_string(),
            detail: a["detail"].as_str().unwrap_or("").to_string(),
            remedy: a["remedy"].as_str().map(str::to_string),
            sign_in_command: a["sign_in_command"].as_str().map(str::to_string),
            sign_in_kind: a["sign_in_kind"].as_str().map(str::to_string),
        })
        .collect())
}

/* ---- files ------------------------------------------------------------ */

/// A native file picker for attachments. `rfd` is the same crate the
/// runtime's own host dialogs use; macOS requires it on the main thread.
/// A paste too long for the request box, kept as a file to attach (K-902).
///
/// The box holds 2,000 characters and its own placeholder invites pasting
/// code to port -- which is routinely longer -- and `maxlength` cut the
/// paste without a word. It is written here, under the same 10 MB limit as
/// any attachment, and attached instead.
#[tauri::command]
fn stash_pasted_text(text: String) -> Result<String, String> {
    if text.len() > 10 * 1024 * 1024 {
        return Err("That paste is over the 10 MB attachment limit.".to_string());
    }
    let dir = studio_dir().join("pasted");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // Two pastes in one millisecond each get their own file.
    for n in 0..1000u32 {
        let name = if n == 0 {
            format!("pasted-{stamp}.txt")
        } else {
            format!("pasted-{stamp}-{n}.txt")
        };
        let path = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write as _;
                file.write_all(text.as_bytes())
                    .map_err(|err| err.to_string())?;
                return Ok(path.to_string_lossy().to_string());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    Err("could not keep that paste; try again".to_string())
}

#[tauri::command]
async fn pick_files(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        // Start in Krate's own folder. This comment used to say "the
        // person's Documents" while the code passed the HOME folder, whose
        // children are the very libraries macOS guards -- see
        // picker_start_dir.
        let picked = rfd::FileDialog::new()
            .set_title("Attach files for the AI to read")
            .set_directory(picker_start_dir().unwrap_or_else(dirs_home))
            .pick_files()
            .unwrap_or_default();
        let _ = tx.send(picked);
    })
    .map_err(|err| err.to_string())?;
    let picked = rx
        .recv_timeout(std::time::Duration::from_secs(300))
        .map_err(|_| "the file picker did not answer".to_string())?;
    Ok(picked.iter().map(|p| p.display().to_string()).collect())
}

/// A picked image as a data URL, so the publish sheet can preview it. Size
/// is capped at the hub's own screenshot limit; anything bigger would be
/// refused at upload anyway.
#[tauri::command]
async fn read_image(path: String) -> Result<String, String> {
    let path = existing(&path)?;
    // Plain words, not the io error. This returned exactly "Is a directory
    // (os error 21)" to the person.
    let bytes = std::fs::read(&path).map_err(|_| "that image could not be read".to_string())?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("that image is over 2 MB; pick a smaller PNG".to_string());
    }
    // It is labelled image/png below, so check that it IS one.
    //
    // Any bytes at all used to be wrapped as `data:image/png;base64,...`:
    // a hundred random bytes went through unchallenged. The picker filters
    // to .png, but the publish sheet can hold a path from a previous pick
    // whose file has since changed, and a data URL that lies about its type
    // renders as a broken image with nothing saying why (K-769).
    const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 8 || bytes[..8] != PNG_MAGIC {
        return Err("that file is not a PNG. Pick a .png image.".to_string());
    }
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/* ---- the app's icon (IC-1017) ------------------------------------------ */

/// The icon a .krate carries, as a data URL: the one its AI drew or its
/// maker chose, else the `assets/icon.png` it ships. `None` for an app with
/// none, which every surface shows as the Krate document icon.
fn bundle_icon(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    for name in ["ext/krate/icon/icon.png", "assets/icon.png"] {
        let Ok(entry) = archive.by_name(name) else {
            continue;
        };
        if entry.size() > 512 * 1024 {
            continue;
        }
        let mut bytes = Vec::new();
        if entry.take(512 * 1024).read_to_end(&mut bytes).is_ok()
            && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            return Some(format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ));
        }
    }
    None
}

/// `{own, icon}`: whether the app wears its own icon, and that icon as a
/// data URL ("" when it wears the Krate document icon).
fn icon_answer(path: &Path) -> serde_json::Value {
    let icon = bundle_icon(path).unwrap_or_default();
    serde_json::json!({ "own": !icon.is_empty(), "icon": icon })
}

/// Run `krate icon <path> <args>`: the engine changes the icon in place and
/// signs the app again; Studio only asks.
fn run_icon(path: &Path, args: &[&std::ffi::OsStr]) -> Result<serde_json::Value, String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .current_dir(studio_dir())
        .arg("icon")
        .arg(path)
        .args(args)
        .output()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        let line = said
            .lines()
            .map(|l| l.trim().trim_start_matches("Error:").trim())
            .find(|l| !l.is_empty())
            .unwrap_or("the icon could not be changed");
        return Err(line.to_string());
    }
    Ok(icon_answer(path))
}

#[tauri::command]
async fn app_icon(path: String) -> Result<serde_json::Value, String> {
    let path = existing(&path)?;
    Ok(icon_answer(&path))
}

/// "Make another": the same AI that made the app draws a new icon. One
/// small request, nothing rebuilt.
#[tauri::command]
async fn icon_remake(path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        let agent = settings_get().agent;
        run_icon(
            &path,
            &["--remake".as_ref(), "--agent".as_ref(), agent.as_ref()],
        )
    })
    .await
    .map_err(|err| err.to_string())?
}

/// "Use my own picture": the picture the person chose, cropped square in
/// the window, as a PNG data URL.
#[tauri::command]
async fn icon_use(path: String, picture: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        let b64 = picture
            .strip_prefix("data:image/png;base64,")
            .ok_or_else(|| "pick a PNG, JPG or SVG picture".to_string())?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| "that picture could not be read".to_string())?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err("that picture is too big; pick one under 8 MB".to_string());
        }
        let staged = studio_dir().join(format!(".icon-{}.png", std::process::id()));
        std::fs::write(&staged, &bytes).map_err(|err| err.to_string())?;
        let answer = run_icon(&path, &["--use".as_ref(), staged.as_os_str()]);
        let _ = std::fs::remove_file(&staged);
        answer
    })
    .await
    .map_err(|err| err.to_string())?
}

/// No icon: the app wears the Krate document icon.
#[tauri::command]
async fn icon_clear(path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        run_icon(&path, &["--clear".as_ref()])
    })
    .await
    .map_err(|err| err.to_string())?
}

/// A native picker for exactly one PNG, for the publish sheet's screenshot
/// and logo slots.
#[tauri::command]
async fn pick_image(app: tauri::AppHandle, title: String) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title(&title)
            .set_directory(picker_start_dir().unwrap_or_else(dirs_home))
            .add_filter("PNG image", &["png"])
            .pick_file();
        let _ = tx.send(picked);
    })
    .map_err(|err| err.to_string())?;
    let picked = rx
        .recv_timeout(std::time::Duration::from_secs(300))
        .map_err(|_| "the file picker did not answer".to_string())?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// One native folder picker, shown on the main thread (macOS refuses a
/// dialog from any other), with `title` and opening at `start`. None when
/// the person cancels.
fn pick_dir(
    app: &tauri::AppHandle,
    title: &'static str,
    start: PathBuf,
) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title(title)
            .set_directory(start)
            .pick_folder();
        let _ = tx.send(picked);
    })
    .map_err(|err| err.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(300))
        .map_err(|_| "the folder picker did not answer".to_string())
}

#[tauri::command]
async fn pick_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let picked = pick_dir(
        &app,
        "Where finished apps are saved",
        picker_start_dir().unwrap_or_else(dirs_home),
    )?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// The folder of an app the person already has, for porting. Its own picker
/// rather than `pick_folder`, whose title promises a place to SAVE apps.
#[tauri::command]
async fn pick_source_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let picked = pick_dir(
        &app,
        "Choose the project folder of the app to port",
        dirs_home(),
    )?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// What it would take to port the project at `source`: the engine's
/// read-only scan, as its `krate.port.plan.v1` JSON. Reads the project,
/// never builds, runs or changes it -- the page shows the verdict and the
/// findings before anything is spent.
#[tauri::command]
async fn port_plan(source: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        let out = silent_cmd(&engine)
            .args(["port", "--format", "json", "--"])
            .arg(&source)
            .stdin(Stdio::null())
            .output()
            .map_err(|err| format!("could not start the engine: {err}"))?;
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        // The engine prints the plan even when it is a refusal (exit 1 on
        // "unsupported"), so the page gets the findings either way; only a
        // run that printed no plan at all is an error.
        if text.trim_start().starts_with('{') {
            return Ok(text);
        }
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("the engine could not read that folder")
            .to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Port the project at `source` into a .krate: the engine prepares an
/// isolated workspace (the original is never changed), the AI rewrites the
/// candidate against the Krate SDK, and the result is built, import-checked,
/// packed and permission-tested before the file exists. Same runner as
/// `create_app`, so the progress, the logs and the stop button are the ones
/// the person already knows.
#[tauri::command]
async fn port_app(
    app: tauri::AppHandle,
    source: String,
    agent: String,
    out_dir: String,
    session: String,
) -> Result<CreateResult, String> {
    eprintln!("[port_app] enter: session={session} agent={agent} source={source}");
    let notify_app = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        let dir = if out_dir.is_empty() {
            PathBuf::from(Settings::default().out_dir)
        } else {
            PathBuf::from(out_dir)
        };
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        let name = Path::new(&source)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "ported-app".to_string());
        let out_path = free_path(&dir, &slugify(&name));
        remember_target(&session, &out_path);
        // A fresh workspace per attempt: the engine refuses a --prepare
        // directory that exists, and a retry must start from the plan again
        // rather than from a half-transformed candidate.
        let session_work = studio_dir().join("builds").join(&session);
        let _ = std::fs::create_dir_all(&session_work);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let workspace = session_work.join(format!("port-{stamp}"));
        let mut cmd = silent_cmd(&engine);
        cmd.arg("port")
            .args(["--prepare"])
            .arg(&workspace)
            .args(["--agent", &agent, "--yes", "--to"])
            .arg(&out_path)
            .arg("--transcript")
            .arg(session_work.join("port-transcript.json"))
            .arg("--")
            .arg(&source);
        cmd.env("KRATE_TRACE", session_work.join("trace.jsonl"));
        run_author(&app, cmd, &engine, &out_path, Some(session_work))
    })
    .await
    .map_err(|err| err.to_string())?;
    if out.is_err() {
        notify(&notify_app, "That port didn't come together. Come see why.");
    }
    out
}

/* ---- authoring -------------------------------------------------------- */

#[derive(serde::Serialize)]
struct CreateResult {
    path: String,
    name: String,
    size: String,
    asks: Vec<String>,
    shot: String,
    /// Where the app's Cargo project lives, so the UI can offer it.
    ///
    /// Every build leaves a real crate on disk -- Cargo.toml, manifest.toml,
    /// src/lib.rs -- and Studio never mentioned it existed. For a developer
    /// "show me the code" is the first thing after "it built", and the code
    /// was always right there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source_dir: String,
    /// "off-request" when the engine built a working app that does not
    /// serve the request (its exit 6); absent when the app was accepted.
    /// The web build service reports the same field, so the one done card
    /// reads both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verdict: Option<String>,
    /// The engine's own words for what fell short: its verdict line and
    /// each "asked for / but" pair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verdict_detail: Option<String>,
    /// The app's own icon as a data URL (IC-1017), empty when it has none
    /// and wears the Krate document icon.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    icon: String,
}

/// Exit 6 is the engine's own request verdict: the app built, runs, and is
/// not what was asked. `krate create` prints why and keeps the file; a
/// `revise` that falls short keeps the app it started from. Either way a
/// file exists and works, so this is a result with a verdict, not a failure:
/// the person must see the app AND the reason, never "something went wrong"
/// over an app that is right there. Since the engine started exiting 6
/// (2026-09-05) every such build showed the failure card (K-349).
fn is_off_request(code: Option<i32>, was_stopped: bool, file_exists: bool) -> bool {
    code == Some(6) && !was_stopped && file_exists
}

/// Exit 7 is `krate port`'s own honest ending: the port built, runs, and
/// refuses without its access, and nobody has yet compared it with the
/// original ("This is not a finished port yet"). A file exists and works,
/// so this is a result with a note on it, never a failure -- the runner
/// used to read every exit but 0 and 6 as "didn't come together".
fn is_port_unverified(code: Option<i32>, was_stopped: bool, file_exists: bool) -> bool {
    code == Some(7) && !was_stopped && file_exists
}

/// A stopped port's closing line, "Blocked on <requirement>: <what>.
/// Workspace: <path>", when the run printed one.
fn blocked_port_line(lines: &[String]) -> Option<&str> {
    lines
        .iter()
        .rev()
        .map(|line| line.trim())
        .find(|line| line.starts_with("Blocked on ") && line.contains(" Workspace: "))
}

/// The reason, from what the engine printed: its verdict line, then each
/// "asked for:" / "but" line with the spacing collapsed. None when nothing
/// recognisable was said, so the card falls back to the one-line verdict.
fn off_request_detail(lines: &[String]) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.contains("but it is not what you asked for")
            || t.contains("but part of what you asked for may be missing")
            || t.starts_with("The change did not do what you asked")
        {
            out.clear();
            out.push(t.to_string());
        } else if !out.is_empty() && (t.starts_with("asked for:") || t.starts_with("but ")) {
            out.push(t.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    if out.is_empty() {
        return None;
    }
    // Bounded, whatever the engine said.
    //
    // This joined every "asked for:/but" line it found, and the judge emits
    // one pair per unserved clause -- so a long brief produced a paragraph
    // that filled the card and read as gibberish (K-833). The engine side
    // now judges only the person's own request, which is the real fix; this
    // is the guard that keeps the CARD honest no matter what arrives, since
    // a box that can grow without limit will one day be filled.
    const MOST: usize = 3;
    let extra = out.len().saturating_sub(MOST);
    out.truncate(MOST);
    if extra > 0 {
        out.push(format!(
            "and {extra} other thing{}. Details has the rest.",
            if extra == 1 { "" } else { "s" }
        ));
    }
    Some(out.join("\n"))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn create_app(
    app: tauri::AppHandle,
    request: String,
    agent: String,
    attachments: Vec<String>,
    out_dir: String,
    session: String,
    plan_session: Option<String>,
    starter_shape: Option<String>,
) -> Result<CreateResult, String> {
    // Trace the create lifecycle to stderr. A build has frozen on "While I work"
    // with no workspace and no error more than once (K-136), always right after
    // a previous build finished -- so the wedge is somewhere in this command
    // before the engine spawns, and nothing said where. These eprintln lines,
    // visible when the Studio is launched from a terminal, name the last step
    // reached so the next freeze is diagnosable instead of invisible.
    eprintln!("[create_app] enter: session={session} agent={agent}");
    let notify_app = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        eprintln!("[create_app] in spawn_blocking, resolving engine");
        let engine = engine()?;
        eprintln!("[create_app] engine ok: {}", engine.display());
        let dir = if out_dir.is_empty() {
            PathBuf::from(Settings::default().out_dir)
        } else {
            PathBuf::from(out_dir)
        };
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        let out_path = free_path(&dir, &slugify(&request));
        remember_target(&session, &out_path);
        eprintln!("[create_app] target ready: {}", out_path.display());

        let mut cmd = silent_cmd(&engine);
        // The request goes LAST, after `--` (added below): a request that
        // starts with "-" -- a pasted bullet list -- was read as an option,
        // refused by plan and create alike, and Try again repeated it
        // (K-889).
        cmd.arg("create")
            .args(["--agent", &agent, "--yes", "--output"])
            .arg(&out_path);
        studio_build(&mut cmd);
        // One stable workspace per session, so a retry RESUMES from the code
        // the last attempt wrote instead of starting from an empty directory.
        // The stall message has always promised this ("it resumes from the
        // code already written") and the studio quietly broke the promise by
        // handing create a fresh temp dir every time -- three attempts at a
        // big game each began from nothing (K-129).
        let session_work = studio_dir().join("builds").join(&session);
        let _ = std::fs::create_dir_all(&session_work);
        eprintln!("[create_app] workspace: {}", session_work.display());
        cmd.args(["--work-dir"]).arg(&session_work);
        // Every Studio build writes its own trace beside its workspace, so the
        // authoring-pipeline study captures each run automatically -- no CLI
        // flag to remember. One file per session; a retry appends to it, which
        // is what we want (the whole session's history in one place). Read it
        // with `krate study-report <this file>`. Harmless when nothing reads it.
        cmd.env("KRATE_TRACE", session_work.join("trace.jsonl"));
        // The planning session, if the plan step produced one: the engine
        // seeds the workspace with it and the build resumes hot.
        if let Some(tagged) = plan_session.as_deref().filter(|s| !s.is_empty()) {
            cmd.env("KRATE_PLAN_SESSION", tagged);
        }
        // The plan's chosen shape: the model's own pick of which working
        // example the build starts FROM. The engine seeds that app as
        // src/lib.rs and asks for a transformation instead of authorship.
        if let Some(shape) = starter_shape.as_deref().filter(|s| !s.is_empty()) {
            cmd.env("KRATE_STARTER_SHAPE", shape);
        }
        for file in &attachments {
            cmd.args(["--attach", file]);
        }
        cmd.arg("--").arg(&request);
        run_author(&app, cmd, &engine, &out_path, Some(session_work))
    })
    .await
    .map_err(|err| err.to_string())?;
    if out.is_err() {
        // A failure after minutes of waiting deserves the same reach as a
        // success: the person tabbed away either way.
        notify(
            &notify_app,
            "That build didn't come together. Come see why.",
        );
    }
    out
}

/// Change an app that already exists: every studio message after the first.
///
/// The .krate carries its own source, so the engine edits the app in place --
/// "make the button blue" is a few lines' diff, never a from-scratch rebuild.
/// The engine also owns the fallback for old bundles with no source inside.
#[tauri::command]
async fn revise_app(
    app: tauri::AppHandle,
    path: String,
    change: String,
    agent: String,
    attachments: Vec<String>,
) -> Result<CreateResult, String> {
    eprintln!("[revise_app] enter: path={path} agent={agent}");
    let notify_app = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        // Fail before spending anyone's AI quota on a file that is gone.
        let out_path = existing(&path)?;
        let mut cmd = silent_cmd(&engine);
        cmd.arg("revise").args(["--agent", &agent]);
        studio_build(&mut cmd);
        for file in &attachments {
            cmd.args(["--attach", file]);
        }
        // Positionals after `--`, so a change that starts with "-" is text
        // (K-889).
        cmd.arg("--").arg(&out_path).arg(&change);
        run_author(&app, cmd, &engine, &out_path, None)
    })
    .await
    .map_err(|err| err.to_string())?;
    // A change that failed reaches the person as far as a new app does: it
    // said nothing, so somebody who tabbed away never knew.
    if out.is_err() {
        notify(
            &notify_app,
            "That change didn't come together. Come see why.",
        );
    }
    out
}

/// Stop the running build: kill the engine child's whole process group so
/// the agent and cargo underneath stop too, not just the parent.
/// Is a build genuinely running -- process and all?
///
/// The UI must never take its own word for it. A spinner with no process
/// behind it is the worst failure we ship: it looks exactly like work, and
/// a first-time person waits half an hour believing their app is being
/// made (K-131). This is the ground truth the build screen polls.
#[tauri::command]
fn build_alive(state: tauri::State<Running>) -> Result<bool, String> {
    build_alive_in(state.inner())
}

/// The body of `build_alive`, on the slot itself so a test can ask it.
fn build_alive_in(state: &Running) -> Result<bool, String> {
    // Answered from the liveness flag the authoring waiter maintains, not by
    // spawning tasklist: the old form ran a process every four seconds for
    // the whole build -- about two hundred spawns per app -- to ask a
    // question the thread that owns child.wait() already knows the answer
    // to. The pid check stays as the backstop for a flag that was somehow
    // left stale.
    if state.1.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(true);
    }
    let mut guard = state
        .0
        .lock()
        .map_err(|_| "Krate lost track of that build. Try again.")?;
    match *guard {
        Some(pid) if pid_alive(pid) => Ok(true),
        Some(_) => {
            // Dead process, stale slot: clear it here too, so the next
            // request is not refused by a ghost.
            *guard = None;
            Ok(false)
        }
        None => Ok(false),
    }
}

#[tauri::command]
fn stop_build(state: tauri::State<Running>) -> Result<(), String> {
    stop_build_in(state.inner())
}

/// The body of `stop_build`, on the slot itself so a test can ask it.
fn stop_build_in(state: &Running) -> Result<(), String> {
    let pid = state
        .0
        .lock()
        .map_err(|_| "Krate lost track of that build. Try again.")?
        .take();
    if let Some(pid) = pid {
        kill_tree(pid);
    }
    Ok(())
}

/// Is this process still running?
///
/// Signal 0 asks the kernel without delivering anything; on Windows,
/// tasklist is the equivalent question. Used to tell a live build from a
/// stale pid left behind by one that died unseen.
fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // ESRCH means no such process; EPERM means it exists but is not
        // ours, which still counts as alive. io::Error reads errno
        // portably -- libc's accessor is named differently per platform.
        if unsafe { libc::kill(pid as i32, 0) } == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        // silent_cmd, not Command: the studio is a windows-subsystem app, so
        // a bare console child pops a real console window. This runs on the
        // liveness watchdog every few seconds of every build -- as a plain
        // Command it flashed a black box over the person's screen for the
        // whole time their app was being made (K-159).
        silent_cmd("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).contains(&pid.to_string()))
            .unwrap_or(true)
    }
}

/// End a build and everything under it.
///
/// The agent CLI and cargo are children of the engine, so signalling only
/// the engine leaves them running -- an invisible process still spending the
/// person's AI quota after they thought they had stopped.

/// Terminate a process tree with API calls -- the same walk `taskkill /T /F`
/// does, without the external executable security software watches (K-177).
/// Best effort: an already-gone or untouchable process is skipped.
#[cfg(windows)]
fn kill_tree_native(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32First, Process32Next, PROCESSENTRY32, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

    let mut table = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot as isize == -1 {
            return;
        }
        let mut entry: PROCESSENTRY32 = core::mem::zeroed();
        entry.dwSize = core::mem::size_of::<PROCESSENTRY32>() as u32;
        if Process32First(snapshot, &mut entry) != 0 {
            loop {
                table.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32Next(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
    }
    let mut doomed = vec![pid];
    let mut index = 0;
    while index < doomed.len() {
        let parent = doomed[index];
        for (child, child_parent) in &table {
            if *child_parent == parent && !doomed.contains(child) {
                doomed.push(*child);
            }
        }
        index += 1;
    }
    for target in doomed.iter().rev() {
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, *target);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }
}

fn kill_tree(pid: u32) {
    #[cfg(unix)]
    unsafe {
        // Negative pid: the whole process group started for this build.
        libc::kill(-(pid as i32), libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        // In-process, not `taskkill`: the external exe flashed nothing
        // (K-159 was fixed with silent_cmd) but security software watches
        // system tools, and a locked-down machine answered a Stop click
        // with a dialog about taskkill.exe (K-177). API calls give a
        // watchdog nothing to flag.
        kill_tree_native(pid);
    }
}

/// Remember which app a session is producing, before the build starts.
///
/// The UI writes the result when `finishBuild` runs -- but a build can
/// finish on disk after the window is gone (quit, or a crash), and then the
/// app exists with no session pointing at it. Observed: a unit converter
/// landed at 31,735 bytes while its session still read "unfinished".
///
/// The shell knows the path before it spawns anything, so it records it up
/// front. Whatever happens to the window, the session can find its app.
fn remember_target(session: &str, path: &Path) {
    if !session_id_ok(session) {
        return;
    }
    let file = studio_dir()
        .join("sessions")
        .join(format!("{session}.json"));
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    value["pending_path"] = serde_json::json!(path.display().to_string());
    if let Ok(out) = serde_json::to_string_pretty(&value) {
        let _ = std::fs::write(file, out);
    }
}

/// Watch a build workspace for the agent's own test frames, and stream each
/// new one to the UI.
///
/// While it works, the agent renders the app headlessly (`check-app --shoot
/// frame.png`) to look at what it drew. Those PNGs land in the session
/// workspace -- which means the app's real pixels exist minutes before the
/// build finishes, and nothing showed them. Polling for them turns a
/// ten-minute opaque wait into watching the app take shape.
///
/// Poll, not a filesystem watcher: two seconds of latency is invisible next
/// to an AI's pace, and a poller cannot leak platform-specific watcher
/// handles. A frame is only sent once its size has held still for one tick,
/// so a half-written PNG never reaches the screen.
fn watch_build_shots(
    app: tauri::AppHandle,
    dir: PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut seen: std::collections::HashMap<PathBuf, (u64, u64, bool)> =
            std::collections::HashMap::new();
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            let mut pngs: Vec<PathBuf> = Vec::new();
            let mut stack = vec![dir.clone()];
            while let Some(d) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&d) else {
                    continue;
                };
                for entry in entries.filter_map(|e| e.ok()) {
                    let path = entry.path();
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if path.is_dir() {
                        // The build tree holds compile artifacts by the
                        // thousand; the frames live near the source.
                        if name != "target" && !name.starts_with('.') {
                            stack.push(path);
                        }
                    } else if name.ends_with(".png") {
                        pngs.push(path);
                    }
                }
            }
            for png in pngs {
                let Ok(meta) = std::fs::metadata(&png) else {
                    continue;
                };
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let size = meta.len();
                if size == 0 || size > 4 * 1024 * 1024 {
                    continue;
                }
                let entry = seen.entry(png.clone()).or_insert((0, 0, false));
                if entry.0 == mtime && entry.1 == size {
                    if !entry.2 {
                        // Held still for a tick: safe to read and send.
                        entry.2 = true;
                        if let Ok(bytes) = std::fs::read(&png) {
                            let url = format!(
                                "data:image/png;base64,{}",
                                base64::engine::general_purpose::STANDARD.encode(bytes)
                            );
                            let _ = app.emit("build-shot", url);
                        }
                    }
                } else {
                    *entry = (mtime, size, false);
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

/// Spawn an authoring child, stream its lines to the UI, read the result.
/// The environment that keeps the agent out of the person's home folder.
///
/// Confining the agent's working directory was half the fix; this is the
/// other half, and without it the first half leaks. The agent runs with
/// `--permission-mode bypassPermissions`, so nothing in it declines to look
/// at a path -- and on macOS a child process's file access is attributed to
/// the PARENT BUNDLE. So every `~/Downloads` the agent decided to glance at
/// became the system asking, in Krate's name, for the person's Downloads
/// folder. A stranger installing Krate met a burst of those prompts before
/// they had made anything, which reads as an app rummaging through their
/// files -- the precise opposite of what the permission wall promises
/// (K-179).
///
/// With HOME rebased, `~` inside the agent resolves to a directory holding
/// its own config and nothing of the person's. Proven by running the agent
/// under this environment and asking it to `ls ~/Downloads`: it reports the
/// path does not exist, and the system is never asked.
///
/// CARGO_HOME and RUSTUP_HOME must then be pinned to the REAL home, because
/// cargo and rustup resolve them from `$HOME` and the agent builds the app
/// it writes -- rebasing HOME without this costs the agent its compiler.
fn agent_home_env(agent_home: &Path, real_home: &Path) -> Vec<(&'static str, PathBuf)> {
    // HOME stays the person's own on macOS, and the ENGINE decides the rest.
    //
    // Measured on the founder's Mac, one variable at a time:
    //
    //   CLAUDE_CONFIG_DIR alone            -> "ok"
    //   HOME=agent-home alone              -> "ok"
    //   BOTH, which is what this set       -> "Failed to authenticate:
    //                                          OAuth session expired and
    //                                          could not be refreshed"
    //
    // With CLAUDE_CONFIG_DIR set, claude reads its credential from that
    // directory and refreshes it there; with HOME also moved, the refresh
    // has nowhere real to land and the session dies on first use. Every
    // build failed in about a second, on a machine where `claude` worked
    // perfectly in a terminal and Krate's own chip said "ready" -- because
    // the probe and the engine had already agreed on this rule and Studio
    // overrode it from outside (K-825, K-829).
    //
    // The engine already carries the rule (`keeps_real_home()` on the
    // provider) and applies it to the agent it spawns. Studio's job is to
    // not get in the way: on macOS it sets CLAUDE_CONFIG_DIR, which is what
    // isolates the history, and leaves HOME alone.
    let mut env: Vec<(&'static str, PathBuf)> = Vec::new();
    if !cfg!(target_os = "macos") {
        env.push(("HOME", agent_home.to_path_buf()));
    }
    let _ = agent_home;
    if std::env::var_os("CARGO_HOME").is_none() {
        env.push(("CARGO_HOME", real_home.join(".cargo")));
    }
    if std::env::var_os("RUSTUP_HOME").is_none() {
        env.push(("RUSTUP_HOME", real_home.join(".rustup")));
    }
    env
}

/// The confined agent environment `run_author` gives every authoring child
/// (see the notes there): the isolated config dir, the home rules above, and
/// the USER and PATH of `engine_env`. Shared with the IDE's Ask, which runs
/// the same agent through `krate revise`.
fn agent_env(cmd: &mut Command) {
    let agent_home = dirs_home().join(".krate").join("agent-home");
    let _ = std::fs::create_dir_all(&agent_home);
    seed_agent_config(&agent_home);
    cmd.env("CLAUDE_CONFIG_DIR", &agent_home);

    for (key, value) in agent_home_env(&agent_home, &dirs_home()) {
        cmd.env(key, value);
    }
    engine_env(cmd);
}

/// The USER and PATH an engine child needs when Studio was launched from
/// the Finder, which hands a GUI app neither. Anything that builds a crate
/// (create, revise, check-app) needs cargo on PATH.
fn engine_env(cmd: &mut Command) {
    // USER, when the launcher did not set it: a Finder-launched app does not
    // reliably have it, and the agent needs it to resolve its account.
    if std::env::var_os("USER").is_none() {
        if let Some(name) = dirs_home().file_name() {
            cmd.env("USER", name);
            cmd.env("LOGNAME", name);
        }
    }

    // And the PATH these tools install into, which a GUI app does not inherit.
    let existing = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&existing).collect();
    let home = dirs_home();
    dirs.push(home.join(".cargo/bin"));
    dirs.push(home.join(".local/bin"));
    dirs.push(home.join("bin"));
    dirs.push(home.join(".bun/bin"));
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        let mut found: Vec<PathBuf> = versions
            .filter_map(|e| e.ok())
            .map(|e| e.path().join("bin"))
            .filter(|p| p.is_dir())
            .collect();
        found.sort();
        found.reverse();
        dirs.extend(found);
    }
    if let Ok(joined) = std::env::join_paths(dirs) {
        cmd.env("PATH", joined);
    }
}

fn run_author(
    app: &tauri::AppHandle,
    mut cmd: Command,
    engine: &PathBuf,
    out_path: &Path,
    watch_dir: Option<PathBuf>,
) -> Result<CreateResult, String> {
    // Run the agent from a scratch directory of ours, never from whatever
    // the studio happened to inherit.
    //
    // A Finder-launched .app has `/` as its working directory, so the agent
    // started at the filesystem root and explored outward -- which is why
    // macOS asked to "access files in your Downloads folder" during a build.
    // An AI writing a tip splitter has no business anywhere near a person's
    // Downloads, and the prompt is alarming precisely because it is
    // unjustifiable.
    let work = studio_dir().join("work");
    let _ = std::fs::create_dir_all(&work);
    // The engine writes to FILES that Studio follows, not to pipes Studio
    // holds. "Keep building in the background" promised the app would be
    // waiting next time -- but quitting closed the pipes, the engine's next
    // line hit a broken pipe and it died, and no app was ever written
    // (K-900). A file outlives the window.
    let logs = studio_dir().join("logs");
    let _ = std::fs::create_dir_all(&logs);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out_log = logs.join(format!("{stamp}-{}-out.log", std::process::id()));
    let err_log = logs.join(format!("{stamp}-{}-err.log", std::process::id()));
    let out_file = std::fs::File::create(&out_log)
        .map_err(|err| format!("could not start the build log: {err}"))?;
    let err_file = std::fs::File::create(&err_log)
        .map_err(|err| format!("could not start the build log: {err}"))?;
    cmd.current_dir(&work)
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file))
        .stdin(Stdio::null());

    // The agent gets an isolated config dir that carries the person's
    // settings but NOT their history, and NOT their credential: the engine
    // hands Claude its current access token at spawn (K-882).
    //
    // This is the fix for the Downloads/Documents prompts that kept coming
    // back. The agent stats every project path in its config at startup, and
    // the person's own config lists projects under guarded folders -- inside
    // our process, so macOS names Krate in the prompt. Isolating the config
    // dir stops that, but the first two attempts broke sign-in, and now the
    // reason is measured: with CLAUDE_CONFIG_DIR set, the agent reads its
    // credential from `.credentials.json` INSIDE that dir and ignores the
    // keychain. So the seed has three parts, refreshed every spawn:
    //
    //   1. `.claude.json`: the person's own, minus `projects` -- settings and
    //      onboarding flags ride along, guarded paths do not.
    //   2. no credential: any copy earlier versions wrote is removed (K-882).
    //   3. an empty history, so there is nothing old to stat.
    // ~/.krate/agent-home, the SAME directory the engine confines to and the
    // same one the readiness probe asks about. It used to be
    // studio_dir()/agent, a third path nobody else knew, so the chip probed
    // one home while the build ran in another -- the green-dot-over-a-failing
    // -build bug (K-190) was only half fixed, and a credential seeded by the
    // engine could never help a Studio build. One directory, one rule
    // (K-191).
    agent_env(&mut cmd);

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group, so Stop can end the whole tree at once.
        cmd.process_group(0);
    }
    // The first line arrives before the engine says anything, so a working
    // event pipeline is visible within milliseconds -- and a broken one is
    // visible too, as this exact line missing from the details log. The
    // silent version of this bug shipped once: Tauri denies event.listen
    // without a capabilities grant, invokes kept working, and the build
    // screen froze on stage one while the engine worked perfectly.
    let _ = app.emit("engine-line", "==> starting the Krate engine");
    eprintln!("[run_author] entered, checking the Running slot");
    // One build at a time. Two at once would overwrite each other's pid in
    // `Running`, so Stop could only ever reach the second and the first
    // would keep burning AI quota with nothing able to end it.
    {
        let running = app.state::<Running>();
        let mut guard = running
            .0
            .lock()
            .map_err(|_| "Krate lost track of that build. Try again.")?;
        if let Some(pid) = *guard {
            eprintln!(
                "[run_author] slot holds pid {pid}, alive={}",
                pid_alive(pid)
            );
            // A recorded pid is only a live build if the process still
            // exists. A build that died without our code seeing it -- the
            // engine crashing, the machine sleeping, a kill from outside --
            // left this slot set forever, and every later request was
            // refused while the UI showed a spinner nothing could end
            // (K-128). Verify, then either refuse honestly or clear it.
            if pid_alive(pid) {
                return Err(
                    "one app is already being made -- wait for it, or press Stop".to_string(),
                );
            }
            *guard = None;
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|err| format!("could not start the Krate engine: {err}"))?;

    let running = app.state::<Running>();
    *running
        .0
        .lock()
        .map_err(|_| "Krate lost track of that build. Try again.")? = Some(child.id());
    // The liveness flag is lowered by DROP, not by reaching a particular
    // line: any exit from this function -- success, error, panic -- lowers
    // it, because a flag stuck true is the eternal-spinner bug (K-131)
    // wearing a new coat.
    struct AliveGuard(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for AliveGuard {
        fn drop(&mut self) {
            self.0.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
    running.1.store(true, std::sync::atomic::Ordering::SeqCst);
    let _alive = AliveGuard(running.1.clone());

    // The agent's own test frames, streamed to the UI as they appear.
    let shots_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Kept, because the finished result reports where the source landed.
    let workspace = watch_dir.clone();
    if let Some(dir) = watch_dir {
        watch_build_shots(app.clone(), dir, shots_stop.clone());
    }

    // Follow both logs as one story. Order between the two is best-effort,
    // which is fine: the UI folds these into a details log and a coarse
    // stage indicator, not a transcript that must be exact.
    let debug_log = std::env::var("KRATE_STUDIO_DEBUG").ok().map(PathBuf::from);
    let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let app2 = app.clone();
    let debug2 = debug_log.clone();
    let done2 = finished.clone();
    let err_path = err_log.clone();
    let err_thread = std::thread::spawn(move || {
        let mut lines = Vec::new();
        follow_lines(&err_path, &done2, |line| {
            let _ = app2.emit("engine-line", &line);
            if let Some(path) = &debug2 {
                append_line(path, &line);
            }
            lines.push(line);
        });
        lines
    });
    let app3 = app.clone();
    let done3 = finished.clone();
    let out_path_log = out_log.clone();
    let out_thread = std::thread::spawn(move || {
        let mut tail: Vec<String> = Vec::new();
        let mut asks: Vec<String> = Vec::new();
        let mut in_asks = false;
        follow_lines(&out_path_log, &done3, |line| {
            let _ = app3.emit("engine-line", &line);
            if let Some(path) = &debug_log {
                append_line(path, &line);
            }
            if line.trim_start().starts_with("requested access") {
                in_asks = true;
            } else if in_asks {
                let t = line.trim();
                if let Some(cap) = t.strip_prefix("- ") {
                    asks.push(cap.to_string());
                } else if !t.is_empty() {
                    in_asks = false;
                }
            }
            tail.push(line);
            if tail.len() > 40 {
                tail.remove(0);
            }
        });
        (tail, asks)
    });
    let status = child.wait().map_err(|err| err.to_string());
    finished.store(true, std::sync::atomic::Ordering::SeqCst);
    let err_lines = err_thread.join().unwrap_or_default();
    let (tail, asks) = out_thread.join().unwrap_or_default();
    let status = match status {
        Ok(status) => status,
        Err(err) => {
            drop_build_logs(&out_log, &err_log);
            return Err(err);
        }
    };
    shots_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    // Stop takes the pid out before killing; an empty slot on a failed exit
    // means the person asked for this outcome.
    let was_stopped = running.0.lock().map(|g| g.is_none()).unwrap_or(false);
    *running
        .0
        .lock()
        .map_err(|_| "Krate lost track of that build. Try again.")? = None;

    let off_request = is_off_request(status.code(), was_stopped, out_path.exists());
    let port_unverified = is_port_unverified(status.code(), was_stopped, out_path.exists());
    if !status.success() && !off_request && !port_unverified {
        if was_stopped {
            drop_build_logs(&out_log, &err_log);
            return Err("stopped".to_string());
        }
        // A real failure keeps its log: Details points at it, and it is the
        // only account of how far the build got. Both logs were deleted
        // whatever the ending, so Details was empty under a card that sent
        // the person there (K-962). A success still leaves nothing behind.
        keep_failed_log(&logs, &out_log, &err_log);
        // The UI turns this into plain words; give it the most recent real
        // output to classify with, stderr preferred.
        let mut why = err_lines.join("\n");
        if why.trim().is_empty() {
            why = tail.join("\n");
        }
        // A port that stopped names what stopped it on its last stdout line
        // ("Blocked on <requirement>: ...", exit 8, IC-120), and stderr only
        // has the error around it; the card reads the line to say it in
        // words (K-1237).
        if let Some(blocked) = blocked_port_line(&tail) {
            if !why.contains(blocked) {
                why.push('\n');
                why.push_str(blocked);
            }
        }
        return Err(why);
    }
    drop_build_logs(&out_log, &err_log);
    if !out_path.exists() {
        return Err("the build finished but no app file was written".to_string());
    }

    let bytes = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    // The build took minutes and the person almost certainly tabbed away;
    // a system notification is how "it's ready" reaches them.
    notify_ready(
        app,
        &out_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "your app".to_string()),
    );
    // The crate the agent wrote sits one level inside the workspace, named
    // after the app. Find it by its Cargo.toml rather than guessing at the
    // name, which the agent chooses.
    let source_dir = workspace
        .as_ref()
        .and_then(|work| {
            if work.join("Cargo.toml").is_file() {
                return Some(work.clone());
            }
            std::fs::read_dir(work).ok().and_then(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| p.join("Cargo.toml").is_file())
            })
        })
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    Ok(CreateResult {
        path: out_path.display().to_string(),
        name: out_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "app.krate".to_string()),
        size: human_size(bytes),
        asks,
        shot: shoot(engine, out_path).unwrap_or_default(),
        icon: bundle_icon(out_path).unwrap_or_default(),
        source_dir,
        verdict: if off_request {
            Some("off-request".to_string())
        } else if port_unverified {
            Some("ported".to_string())
        } else if worth_checking(&tail).is_some() {
            Some("check".to_string())
        } else {
            None
        },
        verdict_detail: if off_request {
            off_request_detail(&tail)
        } else if port_unverified {
            Some(
                "Built from your project and permission-tested. Not yet compared with the \
                 original: open it and check it does what yours did."
                    .to_string(),
            )
        } else {
            worth_checking(&tail)
        },
    })
}

/// How many failed builds keep their log. Enough to look back over a bad
/// afternoon; few enough that the folder never grows without end.
const KEPT_FAILED_LOGS: usize = 10;

/// A build that ended well, or was stopped on purpose, leaves no log behind.
fn drop_build_logs(out_log: &Path, err_log: &Path) {
    let _ = std::fs::remove_file(out_log);
    let _ = std::fs::remove_file(err_log);
}

/// Keep a failed build's two logs as one file, `<stamp>-<pid>-failed.log`
/// beside them, and prune the folder to the newest few (K-962). Details
/// shows the last lines in words and this file is the whole story behind
/// "Show the full log".
fn keep_failed_log(logs: &Path, out_log: &Path, err_log: &Path) -> Option<PathBuf> {
    let name = out_log.file_name()?.to_string_lossy().to_string();
    let kept = logs.join(name.replace("-out.log", "-failed.log"));
    let out = std::fs::read_to_string(out_log).unwrap_or_default();
    let err = std::fs::read_to_string(err_log).unwrap_or_default();
    let body = format!(
        "What the build printed:\n\n{}\n\nIts errors:\n\n{}\n",
        out.trim_end(),
        err.trim_end()
    );
    let wrote = std::fs::write(&kept, body).is_ok();
    drop_build_logs(out_log, err_log);
    let mut failed = failed_logs(logs);
    while failed.len() > KEPT_FAILED_LOGS {
        let oldest = failed.remove(0);
        let _ = std::fs::remove_file(oldest);
    }
    wrote.then_some(kept)
}

/// The kept failure logs in `logs`, oldest first by their millisecond stamp.
fn failed_logs(logs: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(u128, PathBuf)> = std::fs::read_dir(logs)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if !name.ends_with("-failed.log") {
                        return None;
                    }
                    let stamp = name.split('-').next()?.parse::<u128>().ok()?;
                    Some((stamp, e.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

/// Where the last failed build's log is, for the session to remember
/// (K-962). Asked right after a build fails; one build runs at a time, so
/// the newest kept log is that build's.
#[tauri::command]
fn failed_log() -> Option<String> {
    failed_logs(&studio_dir().join("logs"))
        .pop()
        .map(|p| p.display().to_string())
}

/// The engine's note on an app it accepted that may still miss a word of
/// the request ("Worth checking: it may be missing input."), for the card.
fn worth_checking(lines: &[String]) -> Option<String> {
    lines
        .iter()
        .map(|l| l.trim())
        .find(|l| l.starts_with("Worth checking:"))
        .map(str::to_string)
}

/// Tell the person their app is ready, through the OS itself.
/// One OS notification, through Tauri's plugin so every platform's
/// registration quirks (Windows AUMID above all) are its problem, not a
/// hand-rolled PowerShell line's. Fired only when the window is not
/// focused: a person watching the build does not need the OS to repeat it.
fn notify(app: &tauri::AppHandle, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let focused = app
        .get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false);
    if focused {
        return;
    }
    // NO permission check here, and that is not an oversight.
    //
    // An earlier cut of this called `permission_state()` and
    // `request_permission()` before showing anything, on the reasoning that
    // macOS drops notifications from an unauthorized bundle. Both calls are
    // HARDCODED on desktop in tauri-plugin-notification 2.3.3, the version
    // in studio/Cargo.lock:
    //
    //   pub fn request_permission(&self) -> crate::Result<PermissionState> {
    //       Ok(PermissionState::Granted)
    //   }
    //   pub fn permission_state(&self) -> crate::Result<PermissionState> {
    //       Ok(PermissionState::Granted)
    //   }
    //
    // They never touch UNUserNotificationCenter. So the check always said
    // Granted, no prompt was ever raised, and every arm except the happy one
    // was unreachable -- code that looked like a guard and guarded nothing,
    // under a comment claiming it solved K-761. Worse than absent: the next
    // person reads it and stops looking.
    //
    // The honest position: on desktop we cannot ask, so we show and report
    // what happens. `show()` does return a real Result from notify-rust,
    // which is the one signal that is actually live here.
    //
    // A dropped notification is said out loud.
    //
    // This was `let _ =`, so every delivery failure -- no permission, Do Not
    // Disturb, a platform registration problem -- looked exactly like a
    // delivered one. The whole point of this function is telling somebody
    // something; failing at that silently is the one outcome worth printing.
    if let Err(err) = app
        .notification()
        .builder()
        .title("Krate")
        .body(body)
        .show()
    {
        eprintln!("note: a notification could not be shown ({err}): {body}");
    }
}

fn notify_ready(app: &tauri::AppHandle, name: &str) {
    notify(
        app,
        &format!("{name} is ready. Open it, or tell Krate what to change."),
    );
}

/// Render the finished app's real first frame, as a data URL.
///
/// This is the moment the person decides the thing is real, so it must be
/// the app's own pixels -- `krate run --shoot` renders headlessly through
/// the same runtime that will draw the window.
fn shoot(engine: &PathBuf, krate_path: &Path) -> Option<String> {
    let png = std::env::temp_dir().join(format!("krate-studio-shot-{}.png", std::process::id()));
    let work = studio_dir().join("work");
    let _ = std::fs::create_dir_all(&work);
    // silent_cmd: the engine is a console-subsystem binary, and this runs at
    // the end of every build to photograph the finished app -- as a plain
    // Command it flashed a console right at the moment of success (K-159).
    //
    // --for-screenshot, not --auto-grant. This is Krate looking at the app,
    // not a person running it, and taking a picture is not consent (IC-841,
    // the same rule the CLI's card and publish previews already follow). An
    // AI-authored app declaring the microphone or a network destination was
    // being granted both here, at the end of every Studio build, purely so
    // the timeline could show a thumbnail. Under the screenshot profile it
    // gets only what painting needs; an app that cannot draw without real
    // authority gets no picture, and the caller already handles None.
    let ok = silent_cmd(engine)
        .current_dir(&work)
        .arg("run")
        .arg(krate_path)
        .args(["--shoot"])
        .arg(&png)
        .args(["--for-screenshot", "--", "quick"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return None;
    }
    let bytes = std::fs::read(&png).ok()?;
    let _ = std::fs::remove_file(&png);
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// The app file, if it is still there.
///
/// A .krate can be moved, renamed or deleted between making it and pressing
/// a button -- especially a session reopened days later. Every action that
/// touches the file checks first, so the answer is a sentence rather than a
/// silent no-op or an OS error dialog.
fn existing(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if p.exists() {
        return Ok(p);
    }
    Err(format!(
        "{} is not there any more -- it may have been moved or deleted.",
        p.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string())
    ))
}

/// Open the finished app the way a double-click would.
#[tauri::command]
fn open_app(path: String) -> Result<(), String> {
    let path = existing(&path)?;
    let path = path.display().to_string();
    #[cfg(target_os = "macos")]
    let ok = Command::new("open").arg(&path).status();
    #[cfg(target_os = "windows")]
    return {
        let engine = engine().map_err(|e| e)?;
        // Capture the engine's own words instead of a bare "could not open
        // the app" -- the person debugging from a screenshot needs the
        // reason on the screen.
        let out = silent_cmd(&engine)
            .current_dir(studio_dir())
            .arg("launch")
            .arg(&path)
            .output()
            .map_err(|err| err.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let why = String::from_utf8_lossy(&out.stderr);
            let why = why.trim();
            let tail: String = why
                .chars()
                .skip(why.chars().count().saturating_sub(300))
                .collect();
            Err(if tail.is_empty() {
                "could not open the app".to_string()
            } else {
                format!("could not open the app: {tail}")
            })
        }
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let ok = Command::new("xdg-open").arg(&path).status();
    #[cfg(not(target_os = "windows"))]
    ok.map_err(|err| err.to_string()).and_then(|s| {
        if s.success() {
            Ok(())
        } else {
            Err("could not open the app".to_string())
        }
    })
}

/// Collect a session's evidence into one file and hand back its path plus
/// what is inside, so the consent dialog can name real contents rather than
/// a promise (K-128).
#[tauri::command]
async fn report_collect(session: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        let out = silent_cmd(&engine)
            .arg("support-report")
            .arg(&session)
            .output()
            .map_err(|err| err.to_string())?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(if stderr.trim().is_empty() {
                "could not gather this session".to_string()
            } else {
                stderr.trim().to_string()
            });
        }
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        // What is actually in the zip, listed for the dialog.
        let mut names: Vec<String> = Vec::new();
        if let Ok(file) = std::fs::File::open(&path) {
            if let Ok(mut zip) = zip::ZipArchive::new(file) {
                for i in 0..zip.len() {
                    if let Ok(entry) = zip.by_index(i) {
                        if let Ok(name) = entry.name() {
                            names.push(name.to_string());
                        }
                    }
                }
            }
        }
        Ok(serde_json::json!({ "path": path, "size": size, "files": names }))
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Send a collected report to support. Only ever called after the person
/// has read what is in it and pressed send.
#[tauri::command]
async fn report_send(path: String, session: String, note: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        // The engine owns the upload: it already holds the sign-in and the
        // hub URL, and the studio should not learn either.
        let out = silent_cmd(&engine)
            .arg("support-send")
            .arg(&path)
            .args(["--session", &session])
            .args(["--note", &note])
            .output()
            .map_err(|err| err.to_string())?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if out.status.success() {
            Ok(text.trim().to_string())
        } else {
            Err(text.trim().to_string())
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Run an app headless and hand back what the runtime actually said.
/// The studio's answer to "it won't open" -- check, don't guess.
#[tauri::command]
async fn diagnose_app(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        let engine = engine()?;
        let shot = std::env::temp_dir().join(format!("krate-diagnose-{}.png", std::process::id()));
        // --for-screenshot, not --auto-grant: a diagnosis is an automated run,
        // and an automated run is not consent (IC-841). This used to grant a
        // file someone could not open every capability it declared -- mic,
        // camera, network -- just to ask it why. Under the screenshot profile
        // an app that needs real authority refuses with the permission
        // message, and "it needs permissions you have not granted" is a
        // correct diagnosis of "it won't open", not a worse one.
        let out = silent_cmd(&engine)
            .arg("run")
            .arg(&path)
            .arg("--shoot")
            .arg(&shot)
            .args(["--for-screenshot", "--", "quick"])
            .output()
            .map_err(|err| err.to_string())?;
        let _ = std::fs::remove_file(&shot);
        let text = format!(
            "{}
{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if out.status.success() {
            Ok("ok".to_string())
        } else {
            // The tail is where runtimes put the reason.
            let tail: Vec<&str> = text
                .lines()
                .rev()
                .filter(|l| !l.trim().is_empty())
                .take(6)
                .collect();
            Ok(tail.into_iter().rev().collect::<Vec<_>>().join(
                "
",
            ))
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

/// The conversation gate (K-123): ask the engine to look at a request
/// before anything builds. Returns the engine's one JSON object -- ask or
/// plan -- exactly as printed.
#[tauri::command]
async fn plan_request(
    app: tauri::AppHandle,
    request: String,
    attachments: Vec<String>,
    agent: Option<String>,
) -> Result<String, String> {
    let out = tauri::async_runtime::spawn_blocking(move || {
        plan_request_blocking(request, attachments, agent)
    })
    .await
    .map_err(|err| err.to_string())?;
    if let Ok(answer) = &out {
        // The plan step can take half a minute and people tab away; a
        // question that nobody sees is a build that never starts.
        if answer.contains("\"ask\"") {
            notify(&app, "Krate has a question about your app.");
            // Bounce the dock as well, which `notify` cannot do.
            //
            // `notify` stays quiet when the window is focused, and that is
            // right for "your build finished" -- somebody watching does not
            // need the OS to repeat it. A QUESTION is different: the build
            // is stopped until it is answered, and a person can sit with
            // Studio frontmost while looking somewhere else entirely. Then
            // the notification is suppressed for being focused and nothing
            // else asks for them, which is how a real user came back to a
            // question he never knew was waiting (K-761).
            if let Some(window) = app.get_webview_window("main") {
                let _ =
                    window.request_user_attention(Some(tauri::UserAttentionType::Informational));
            }
        }
    }
    out
}

/// The engine half of `plan_request`, with no window in it, so a test can
/// run it against a stub engine.
fn plan_request_blocking(
    request: String,
    attachments: Vec<String>,
    agent: Option<String>,
) -> Result<String, String> {
    {
        let engine = engine()?;
        // Say WHICH thing is wrong. An engine too old to plan used to fail
        // here as an ordinary error, and the UI turned that into "I'll skip
        // the questions this time and build right away" -- a sentence that
        // describes a choice, for something that was a fault. The person
        // sees a product that stopped asking questions, and there is nothing
        // on screen to connect that to a stale binary (K-180).
        if !engine_speaks_plan() {
            return Err(format!(
                "STALE_ENGINE: the Krate engine at {} is too old for this \
                 Studio -- it has no `plan` step, so it cannot talk through \
                 an app before building it.",
                engine.display()
            ));
        }
        let mut cmd = silent_cmd(&engine);
        cmd.arg("plan");
        for file in &attachments {
            cmd.args(["--attach", file]);
        }
        if let Some(agent) = agent.as_deref().filter(|a| !a.is_empty()) {
            cmd.args(["--agent", agent]);
        }
        cmd.arg("--").arg(&request);
        let out = cmd.output().map_err(|err| err.to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || stdout.is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(if stderr.trim().is_empty() {
                "the plan step failed".to_string()
            } else {
                stderr.trim().to_string()
            });
        }
        Ok(stdout)
    }
}

/// Publish to the hub and hand back the app's link and which version this
/// publish became (see `publish_result`).
#[tauri::command]
async fn publish(
    path: String,
    description: Option<String>,
    name: Option<String>,
    shot: Option<String>,
    icon: Option<String>,
    unlisted: Option<bool>,
    listing: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        let engine = engine()?;
        let mut cmd = silent_cmd(&engine);
        cmd.arg("publish").arg(&path);
        // The declaration the person confirmed on the sheet (IC-1015).
        if let Some(listing) = listing.filter(|l| l.is_object()) {
            cmd.arg("--listing").arg(listing.to_string());
        }
        // What the person asked for IS the app's description; the store
        // card stays blank without it.
        let flag = |cmd: &mut std::process::Command, name: &str, value: &Option<String>| {
            if let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                cmd.arg(name).arg(value);
            }
        };
        flag(&mut cmd, "--description", &description);
        flag(&mut cmd, "--name", &name);
        flag(&mut cmd, "--shot", &shot);
        flag(&mut cmd, "--icon", &icon);
        if unlisted.unwrap_or(false) {
            cmd.arg("--unlisted");
        }
        let out = cmd.output().map_err(|err| err.to_string())?;
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if !out.status.success() {
            return Err(text.trim().to_string());
        }
        publish_result(&text)
    })
    .await
    .map_err(|err| err.to_string())?
}

/// The declaration the publish sheet shows prefilled (IC-1015), read
/// through the engine: `krate publish --declaration`, which sends nothing.
#[tauri::command]
async fn publish_declaration(path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        let engine = engine()?;
        let out = silent_cmd(&engine)
            .arg("publish")
            .arg("--declaration")
            .arg(&path)
            .output()
            .map_err(|err| format!("could not run the Krate engine: {err}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        serde_json::from_slice(&out.stdout).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// What the engine said after a publish, as the UI wants it (IC-976):
/// `url` is the app's own link, the one to share, which always opens the
/// current version; `version` is the number this publish became, and
/// `updated` says whether it replaced an earlier one; `version_url` opens
/// this build alone. An engine from before versions prints only the link,
/// and that still works: `url` is then the first link it printed.
fn publish_result(text: &str) -> Result<serde_json::Value, String> {
    let link = |w: &str| w.starts_with("https://") || w.starts_with("http://");
    // The link to share is the one after `krate run`, never a link inside a
    // note above it.
    let url = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("krate run ").map(str::trim))
        .filter(|w| link(w))
        .or_else(|| text.split_whitespace().find(|w| w.starts_with("https://")))
        .map(str::to_string)
        .ok_or_else(|| "published, but no link came back".to_string())?;
    let number = |rest: &str| -> Option<u64> {
        rest.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .ok()
    };
    let mut version = None;
    let mut updated = false;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Updated to v") {
            version = number(rest);
            updated = version.is_some();
        } else if let Some(rest) = line.strip_prefix("Published (v") {
            version = number(rest);
        }
    }
    let version_url = text.lines().find_map(|l| {
        let (_, after) = l.split_once("this version alone")?;
        after
            .split_whitespace()
            .find(|w| link(w))
            .map(str::to_string)
    });
    Ok(serde_json::json!({
        "url": url,
        "version": version,
        "updated": updated,
        "version_url": version_url,
    }))
}

/// The `[app]` table's `id` in a manifest: the id a published app's
/// versions are kept under. Only the `[app]` table's own line counts; an
/// id-looking line in another table is somebody else's.
fn manifest_app_id(manifest: &str) -> Option<String> {
    let mut in_app = false;
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_app = t == "[app]";
            continue;
        }
        if !in_app {
            continue;
        }
        let Some((key, value)) = t.split_once('=') else {
            continue;
        };
        if key.trim() != "id" {
            continue;
        }
        let value = value
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

/// The app's id and the file's own sha256 -- the number the hub files a
/// version under -- read from a .krate on disk.
fn krate_id_and_hash(path: &Path) -> Result<(String, String), String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    const NOT_READABLE: &str = "that file could not be read as a Krate app";
    let bytes = std::fs::read(path).map_err(|_| NOT_READABLE.to_string())?;
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|_| NOT_READABLE.to_string())?;
    let mut manifest = String::new();
    archive
        .by_name("manifest.toml")
        .map_err(|_| NOT_READABLE.to_string())?
        .read_to_string(&mut manifest)
        .map_err(|_| NOT_READABLE.to_string())?;
    let id = manifest_app_id(&manifest)
        .ok_or_else(|| "this app has no id in its manifest".to_string())?;
    let hash = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((id, hash))
}

/// The hub's view of one of this person's apps, with which of its versions
/// this very file is (`this_version`, null when it is not published yet)
/// and the number it would become (`next`).
fn with_this_version(mut view: serde_json::Value, hash: &str) -> serde_json::Value {
    let history = view["history"].as_array().cloned().unwrap_or_default();
    let this = history
        .iter()
        .find(|v| v["hash"].as_str() == Some(hash))
        .and_then(|v| v["n"].as_u64());
    let last = history
        .iter()
        .filter_map(|v| v["n"].as_u64())
        .max()
        .unwrap_or(0);
    view["this_version"] = this.map_or(serde_json::Value::Null, Into::into);
    view["next"] = (last + 1).into();
    view
}

/// The words in a hub refusal: its `error` field, or the body itself.
fn hub_words(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| body.trim().to_string())
}

/// An app's published versions, when this person has published it (IC-976):
/// the hub's view of it, or null when it is not published yet or nobody is
/// signed in -- so Studio can say "Publish update (v3)" before it publishes,
/// and list the versions in Details.
#[tauri::command]
async fn app_versions(path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = existing(&path)?;
        let (id, hash) = krate_id_and_hash(&path)?;
        let Some(token) = hub_token() else {
            return Ok(serde_json::Value::Null);
        };
        let q: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        match krate_http::get(&format!("{}/lines?app={q}", hub_url()))
            .set("authorization", &format!("Bearer {token}"))
            .timeout(std::time::Duration::from_secs(10))
            .call()
        {
            Ok(resp) => {
                let view: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
                Ok(with_this_version(view, &hash))
            }
            // Not published yet, or the sign-in is not one the hub knows:
            // either way there is no update to offer.
            Err(ureq::Error::Status(401 | 404, _)) => Ok(serde_json::Value::Null),
            Err(ureq::Error::Status(_, resp)) => {
                Err(hub_words(&resp.into_string().unwrap_or_default()))
            }
            Err(_) => Err("could not reach krate.tech - check your connection".into()),
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Make one of an app's versions the one its link opens (IC-976). Only the
/// app's publisher may; the hub says so in words when someone else asks.
#[tauri::command]
async fn app_make_current(line: String, version: u64) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ok = line.len() == 12
            && line.starts_with('v')
            && line[1..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !ok {
            return Err("that is not one of your apps".to_string());
        }
        let token = hub_token().ok_or("Sign in first.")?;
        hub_post(
            &format!("/lines/{line}/current"),
            Some(&token),
            serde_json::json!({ "version": version }),
        )
        .map_err(|body| hub_words(&body))
    })
    .await
    .map_err(|err| err.to_string())?
}

/// The organisations this person can send an app to for approval: the
/// ones where their role may publish (owner, developer), from the engine's
/// `krate org list --json` (the hub's `GET /orgs`). Signed out, or with a
/// hub that has no organisations, the list is empty and the Send menu
/// simply has no organisation rows (IC-948 I).
#[tauri::command]
async fn org_targets() -> Result<Vec<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(org_targets_blocking)
        .await
        .map_err(|err| err.to_string())?
}

fn org_targets_blocking() -> Result<Vec<serde_json::Value>, String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["org", "list", "--json"])
        .output()
        .map_err(|err| err.to_string())?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let list: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
    Ok(list
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|org| matches!(org["role"].as_str(), Some("owner" | "developer")))
        .collect())
}

/// The company's apps for the signed-in person (IC-953): the engine's
/// `krate org apps --json`, which lists each organisation's apps this
/// person may open now (their audience, nothing withdrawn), keeps a copy for
/// when there is no connection, and gets each app ready to open offline.
/// Signed out, its answer says so and names the company sign-in when the
/// machine policy names an organisation. An engine that cannot answer
/// (too old, not there) is an empty list: the Home section is not drawn.
#[tauri::command]
async fn org_apps() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(org_apps_blocking)
        .await
        .map_err(|err| err.to_string())?
}

fn org_apps_blocking() -> Result<serde_json::Value, String> {
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .args(["org", "apps", "--json"])
        .output()
        .map_err(|err| err.to_string())?;
    let answer: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
    if !out.status.success() || !answer.is_object() {
        return Ok(serde_json::json!({ "orgs": [] }));
    }
    Ok(answer)
}

/// Open one company app (IC-953): the engine's `krate org apps <slug>
/// --open <app id> --window`, the double-click door, so every check holds:
/// the machine policy, membership, audience, withdrawal, and offline only
/// on a lease that holds. The engine's own words come back when it does
/// not open.
#[tauri::command]
async fn org_app_open(slug: String, app_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || org_app_open_blocking(&slug, &app_id))
        .await
        .map_err(|err| err.to_string())?
}

fn org_app_open_blocking(slug: &str, app_id: &str) -> Result<(), String> {
    // Names, never flags or paths: an app id is letters, digits, dots and
    // dashes, a slug lower-case letters, digits and dashes.
    let named = |text: &str, extra: &[char]| {
        !text.is_empty()
            && text.len() <= 120
            && !text.starts_with('-')
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || extra.contains(&c))
    };
    if !named(slug, &[]) || !named(app_id, &['.', '_']) {
        return Err("That is not one of your company's apps.".to_string());
    }
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .current_dir(studio_dir())
        .args(["org", "apps", slug, "--open", app_id, "--window"])
        .output()
        .map_err(|err| err.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let words = String::from_utf8_lossy(&out.stderr);
    let words = words.trim().trim_start_matches("error:").trim();
    Err(if words.is_empty() {
        "The app did not open.".to_string()
    } else {
        words.to_string()
    })
}

/// The dashboard tab where an organisation's candidates wait.
fn waiting_url(slug: &str) -> String {
    let slug: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    format!("https://krate.tech/org/?o={slug}&tab=waiting")
}

/// "Publish to <org>" (IC-948 I, IC-958 D): the engine does everything --
/// gets this computer permission to publish (asked for and approved in the
/// background by an owner's computer), marks and signs the app as the
/// organisation's, uploads it, and releases it at once when its owner is
/// the only one who can approve. The engine is told not to wait for the
/// approval: Studio shows the waiting words and asks again by itself.
///
/// Answers `{org, state, words, digest?, url?, waiting_url}`, `state` one
/// of `released`, `waiting-for-approval` or `waiting-for-publisher`.
#[tauri::command]
async fn send_to_org(path: String, slug: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || send_to_org_blocking(&path, &slug))
        .await
        .map_err(|err| err.to_string())?
}

/// `krate publish --org` exits 75 while it waits for the organisation to
/// approve this person as a publisher (crates/cli/src/org/signing.rs).
const EXIT_WAITING_FOR_PUBLISHER: i32 = 75;

fn send_to_org_blocking(path: &str, slug: &str) -> Result<serde_json::Value, String> {
    let path = existing(path)?;
    let engine = engine()?;
    let out = silent_cmd(&engine)
        .arg("publish")
        .arg(&path)
        .arg("--org")
        .arg(slug)
        .env("KRATE_PUBLISH_WAIT_SECONDS", "0")
        .output()
        .map_err(|err| err.to_string())?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    publish_answer(slug, out.status.code(), &text)
}

/// What Studio says for the engine's answer to a publish.
fn publish_answer(slug: &str, code: Option<i32>, text: &str) -> Result<serde_json::Value, String> {
    let waiting_url = waiting_url(slug);
    // The engine's own "Waiting for ..." sentence, without a link after it.
    let waiting = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("Waiting for "))
        .map(|l| {
            l.split(": http")
                .next()
                .unwrap_or(l)
                .trim_end_matches(':')
                .to_string()
        });
    if code == Some(EXIT_WAITING_FOR_PUBLISHER) {
        return Ok(serde_json::json!({
            "org": slug,
            "state": "waiting-for-publisher",
            "words": waiting.unwrap_or_else(|| "Waiting for an owner's computer to approve you as a publisher.".to_string()),
            "waiting_url": waiting_url,
        }));
    }
    if code != Some(0) {
        // The engine's own sentence, without its "error:" label.
        let words = text.trim().trim_start_matches("error:").trim().to_string();
        return Err(if words.is_empty() {
            format!("{slug} did not take it")
        } else {
            words
        });
    }
    let digest = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("digest "))
        .map(|d| d.trim().to_string())
        .ok_or_else(|| "sent, but the engine named no digest".to_string())?;
    if text.lines().any(|l| l.starts_with("released ")) {
        let url = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("open it: krate run "))
            .map(|u| u.trim().to_string());
        return Ok(serde_json::json!({
            "org": slug,
            "state": "released",
            "words": format!("Released. Everyone in {slug} can use it now."),
            "digest": digest,
            "url": url,
            "waiting_url": waiting_url,
        }));
    }
    Ok(serde_json::json!({
        "org": slug,
        "state": "waiting-for-approval",
        "words": waiting.unwrap_or_else(|| format!("Waiting for a reviewer in {slug} to approve it")),
        "digest": digest,
        "waiting_url": waiting_url,
    }))
}

/// Studio's periodic check (IC-958): this computer's share for every
/// organisation -- pass keys on, approve people waiting to publish,
/// withdraw the rights of people who left. Answers what was done, in
/// sentences, empty when nothing was.
#[tauri::command]
async fn org_sync() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let engine = engine()?;
        let out = silent_cmd(&engine)
            .args(["org", "sync", "--quiet"])
            .output()
            .map_err(|err| err.to_string())?;
        // Signed out, offline, no organisations: nothing to say.
        if !out.status.success() {
            return Ok(Vec::new());
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// A krate://org/... link the dashboard opened (IC-958 B step 5):
/// `krate://org/setup?org=<slug>` makes this computer one of the
/// organisation's devices; `krate://org/apps?org=<slug>` opens Studio on
/// the organisation's apps. Answers (what, slug), or None for any other
/// krate:// link (a sign-in hand-off).
fn org_link(uri: &str) -> Option<(String, String)> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != "krate" || url.host_str() != Some("org") {
        return None;
    }
    let what = url.path().trim_matches('/').to_string();
    if what != "setup" && what != "apps" {
        return None;
    }
    let slug = url
        .query_pairs()
        .find(|(k, _)| k == "org")
        .map(|(_, v)| v.to_ascii_lowercase())?;
    let valid = slug.len() >= 2
        && slug.len() <= 39
        && slug.as_bytes()[0].is_ascii_lowercase()
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    valid.then_some((what, slug))
}

/// A krate://org/ link that arrived before the window could hear it (on
/// Windows and Linux it comes as an argument to a fresh Studio): kept here
/// until the page asks.
fn pending_org_link_path() -> PathBuf {
    studio_dir().join("pending-org-link.json")
}

#[tauri::command]
fn take_org_link() -> Option<serde_json::Value> {
    let path = pending_org_link_path();
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    serde_json::from_str(&text).ok()
}

/// `krate org setup <slug>`: this computer becomes one of the
/// organisation's devices. Answers the engine's words, and the recovery
/// code when this computer made the organisation's keys (shown once).
#[tauri::command]
async fn org_setup(slug: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        let out = silent_cmd(&engine)
            .args(["org", "setup", &slug])
            .output()
            .map_err(|err| err.to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            return Err(said.trim().trim_start_matches("error:").trim().to_string());
        }
        let code = stdout
            .lines()
            .find_map(|l| l.trim().strip_prefix("recovery code: "))
            .map(|c| c.trim().to_string());
        let words = stdout
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| l.starts_with("This computer"))
            .unwrap_or("Done.")
            .to_string();
        Ok(serde_json::json!({ "org": slug, "words": words, "recovery_code": code }))
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Everything knowable about one app, for the details screen.
///
/// Read through the engine, so the studio never parses a .krate itself and
/// cannot drift from what the runtime believes about the same file.
#[tauri::command]
async fn app_info(path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // A cloud URL is as valid a target as a local file: the engine reads
        // both, and inspecting a published app before running it is exactly
        // what the cloud detail page is for.
        let target = if path.starts_with("https://") {
            path.clone()
        } else {
            existing(&path)?.display().to_string()
        };
        let engine = engine()?;
        let out = silent_cmd(&engine)
            .current_dir(studio_dir())
            .arg("run")
            .arg("--dump-caps")
            .arg(&target)
            .output()
            .map_err(|err| format!("could not run the Krate engine: {err}"))?;
        // The STATUS, before the output.
        //
        // This read stdout and never looked at whether the engine succeeded.
        // On a damaged or non-Krate file the engine exits 1 with an empty
        // stdout and a perfectly good sentence on stderr -- and the parse
        // below turned that emptiness into `capabilities: []`, which the
        // sheet renders as "Nothing beyond drawing its own window."
        //
        // That is the worst possible failure for this particular command:
        // the sheet exists so a stranger can decide whether a file is safe
        // to open, and its failure mode was an affirmative safety claim
        // about a file it had never read. Every other engine-driven command
        // in this file checks the status; this was the one that did not
        // (K-769).
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            let line = said
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("that file could not be read as a Krate app");
            return Err(line.trim_start_matches("error: ").to_string());
        }
        let text = String::from_utf8_lossy(&out.stdout).to_string();

        // `--dump-caps` prints two sections: an identity hash, then one
        // capability per line. Parsed here rather than adding a JSON mode to
        // the engine, because the shape is small and stable.
        let mut identity = String::new();
        let mut caps: Vec<String> = Vec::new();
        // What the FILE asked for, in the engine's own plain words -- the
        // list a person should read first. Everything else is player API
        // surface, which belongs behind a fold, not on the face.
        let mut asks: Vec<serde_json::Value> = Vec::new();
        let mut section = 0u8; // 0 identity, 1 effective, 2 asked-for
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("Effective capabilities") {
                section = 1;
                continue;
            }
            if trimmed.starts_with("This app will ask for") {
                section = 2;
                continue;
            }
            if let Some(value) = trimmed.strip_prefix("- ") {
                match section {
                    1 => caps.push(value.to_string()),
                    2 => {
                        // "save its own settings and data (store.kv)":
                        // words first, the raw capability in the tail parens.
                        let (words, cap) = match value.rfind(" (") {
                            Some(i) if value.ends_with(')') => (
                                value[..i].to_string(),
                                value[i + 2..value.len() - 1].to_string(),
                            ),
                            _ => (value.to_string(), String::new()),
                        };
                        asks.push(serde_json::json!({ "words": words, "cap": cap }));
                    }
                    _ => {
                        if identity.is_empty() {
                            identity = value.to_string();
                        }
                    }
                }
            }
        }

        // A remote app has no local size; the hub already reported it.
        let size = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        Ok(serde_json::json!({
            "path": target,
            "identity": identity,
            "asks": asks,
            "capabilities": caps,
            "size": size,
        }))
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Install an AI CLI from inside the studio, streaming progress to the UI.
///
/// The alternative was printing "npm install -g @google/gemini-cli" and
/// expecting someone to find a terminal, leave the app, run it, and come
/// back. Most people making their first app do not have a terminal open and
/// should not need one.
///
/// The package name comes from the engine (`krate ai --json`), never from the
/// UI, and is checked against that list before anything runs -- so this cannot
/// be talked into installing an arbitrary package.
#[tauri::command]
async fn install_agent(app: tauri::AppHandle, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        let listed = silent_cmd(&engine)
            .args(["ai", "--json"])
            .output()
            .map_err(|err| format!("could not run the Krate engine: {err}"))?;
        let rows: serde_json::Value =
            serde_json::from_slice(&listed.stdout).map_err(|err| err.to_string())?;
        let package = rows
            .as_array()
            .and_then(|rows| {
                rows.iter().find(|row| row["name"] == serde_json::json!(name))
            })
            .and_then(|row| row["install_package"].as_str())
            .ok_or_else(|| "that tool cannot be installed automatically".to_string())?
            .to_string();

        let npm = which_npm().ok_or_else(|| {
            "Installing an AI needs Node.js, which is not on this machine. Install Node from nodejs.org, then try again."
                .to_string()
        })?;

        emit_line(&app, &format!("Installing {package}"));
        let mut child = silent_cmd(&npm);
        // npm is a Node script, so it needs `node` on PATH -- and node lives
        // beside npm. Without this the install dies with "env: node: No such
        // file or directory" whenever npm is anywhere but /usr/bin, which is
        // every version-manager install. Found by running the exact command
        // the studio runs, with the environment a GUI app actually has.
        if let Some(bin) = npm.parent() {
            let existing = std::env::var_os("PATH").unwrap_or_default();
            let mut dirs = vec![bin.to_path_buf()];
            dirs.extend(std::env::split_paths(&existing));
            if let Ok(joined) = std::env::join_paths(dirs) {
                child.env("PATH", joined);
            }
        }
        let mut child = child
            .args(["install", "-g", &package])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not start npm: {err}"))?;

        // npm writes progress to stderr, so both streams matter.
        if let Some(out) = child.stdout.take() {
            let app = app.clone();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    emit_line(&app, &line);
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            let app = app.clone();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(err).lines().map_while(Result::ok) {
                    emit_line(&app, &line);
                }
            });
        }

        // Bounded. `npm install -g` had an unbounded wait() and there is no
        // cancel path in the UI for it -- grep finds the two invoke sites
        // and the listener, and nothing that stops it. So a hung or very
        // slow npm left the sheet spinning for the life of the process,
        // with the person's only escape being to quit Studio (K-769).
        //
        // stdin is already Stdio::null(), so it cannot be waiting on a
        // prompt; what it can do is wait on the network. Ten minutes is far
        // beyond any healthy install of a single CLI and short enough that
        // somebody notices it ended.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
        let status = loop {
            match child.try_wait().map_err(|err| err.to_string())? {
                Some(status) => break status,
                None => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(
                            "that install did not finish within ten minutes, so it \
                             was stopped. Check your connection and try again."
                                .to_string(),
                        );
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
        };
        if !status.success() {
            return Err(
                "The install did not finish. Node may need permission to write its global folder."
                    .to_string(),
            );
        }
        Ok(())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// npm, found without a shell so a login-shell PATH is not required.
///
/// A GUI app on macOS does not inherit the PATH from a terminal profile, so a
/// bare `npm` often fails inside the app while working fine in a shell. These
/// are where Node actually installs.
fn which_npm() -> Option<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/opt/homebrew/bin/npm"),
        PathBuf::from("/usr/local/bin/npm"),
        PathBuf::from("/usr/bin/npm"),
    ];
    // Node version managers put it under the home directory, and nvm -- the
    // most common of them -- nests it one directory per installed version.
    // Missing this was not hypothetical: npm was under nvm on the machine
    // this was written on, and the standard three paths all missed it.
    if let Ok(home) = std::env::var("HOME") {
        let home = PathBuf::from(&home);
        roots.push(home.join(".volta/bin/npm"));
        roots.push(home.join(".local/bin/npm"));
        roots.push(home.join(".bun/bin/npm"));
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            // Newest version first, so a stale old install is not preferred.
            let mut found: Vec<PathBuf> = versions
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path().join("bin/npm"))
                .filter(|path| path.is_file())
                .collect();
            found.sort();
            found.reverse();
            roots.extend(found);
        }
        if let Ok(versions) = std::fs::read_dir(home.join(".fnm/node-versions")) {
            let mut found: Vec<PathBuf> = versions
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path().join("installation/bin/npm"))
                .filter(|path| path.is_file())
                .collect();
            found.sort();
            found.reverse();
            roots.extend(found);
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            roots.push(dir.join("npm"));
        }
    }
    roots.into_iter().find(|candidate| candidate.is_file())
}

/// One line of progress to the UI, on the same channel the build log uses.
fn emit_line(app: &tauri::AppHandle, line: &str) {
    let _ = app.emit("agent-install", line.to_string());
}

/// Pick a .krate from disk and open it -- the studio is the one Krate app,
/// so "open an app I already have" lives here, not in a separate opener.
/// The engine applies the same permission wall it applies everywhere.
#[tauri::command]
async fn open_krate(app: tauri::AppHandle) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Open a Krate app")
            .add_filter("Krate app", &["krate"])
            .set_directory(picker_start_dir().unwrap_or_else(dirs_home))
            .pick_file();
        let _ = tx.send(picked);
    })
    .map_err(|err| err.to_string())?;
    let Some(path) = rx
        .recv_timeout(std::time::Duration::from_secs(300))
        .map_err(|_| "the picker did not answer".to_string())?
    else {
        return Ok(());
    };
    launch_and_watch(&path)
}

/// `krate launch <path>`, watched just long enough to catch a refusal, and
/// the engine's own words when it refuses: a private app that is not
/// shared with this person, or a removed member's, says so and names the
/// sign-in to try (IC-948 H), rather than calling the file damaged.
fn launch_and_watch(path: &std::path::Path) -> Result<(), String> {
    let engine = engine()?;
    // `launch`, not a bare `run`: a GUI-spawned child gets no LaunchServices
    // activation, so its window is created and never shown (K-110). launch
    // wraps the app under ~/.krate and opens it properly -- which also means
    // nothing keeps touching Downloads or the volume afterwards.
    let mut child = silent_cmd(&engine)
        .current_dir(studio_dir())
        .arg("launch")
        .arg(path)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| err.to_string())?;
    // A refusal's words, read only when the child has already failed.
    let words = |child: &mut std::process::Child| -> String {
        use std::io::Read as _;
        let mut said = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = stderr.read_to_string(&mut said);
        }
        said.lines()
            .map(|line| line.trim().trim_start_matches("error:").trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Wait only long enough to catch an IMMEDIATE refusal.
    //
    // This was `.spawn().map(|_| ())`, so the child's exit was never
    // observed: a person picked a damaged .krate from the dialog and Studio
    // reported success while `krate launch` exited 1 with a perfectly good
    // sentence nobody saw (K-769).
    //
    // It cannot simply wait: `launch` runs the app for as long as the person
    // uses it, and blocking here would freeze Studio behind it. But every
    // refusal -- not a bundle, damaged, missing -- happens before anything is
    // drawn. So: a short grace period, and only a child that has ALREADY
    // failed is reported. One that is still running is the success case.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(900);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                let said = words(&mut child);
                // An organisation's refusal is the engine's own sentence,
                // with what to do next; anything else keeps the plain
                // "could not be opened" (K-769).
                let private = ["private", "removed from", "not signed in", "sign-in"]
                    .iter()
                    .any(|w| said.contains(w));
                return Err(if private {
                    said
                } else {
                    "that file could not be opened as a Krate app. It may be \
                     damaged, or not a Krate app at all."
                        .to_string()
                });
            }
            // Exited cleanly inside the grace period: an app that opened and
            // was closed at once is still an app that opened.
            Ok(Some(_)) => {
                drain(&mut child);
                return Ok(());
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    drain(&mut child);
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(err) => return Err(err.to_string()),
        }
    }
}

/// Keep reading a launched app's stderr until it closes, so a running app
/// (or the run it spawned, which inherits the pipe) never blocks on a full
/// pipe or meets a closed one.
fn drain(child: &mut std::process::Child) {
    if let Some(mut stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        });
    }
}

/// Open the krate.tech sign-in page in the person's browser.
///
/// The page hands back to this app through the krate:// URL scheme, so the
/// whole round trip is: button, browser, approve, and the window is signed
/// in when they return -- no code to type.
#[tauri::command]
fn login_browser(provider: Option<String>) -> Result<(), String> {
    // The nonce the hand-off must come back with (K-909). Plain hex, so it
    // needs no escaping in the URL. ONE parameter on purpose: on Windows
    // open_url goes through `cmd /C start`, where a bare `&` ends the
    // command and the rest of the URL is lost. The page reads `app_nonce`
    // as "from the app" by itself.
    //
    // A provider picked in Studio's sign-in popup rides in the fragment
    // (no `&` to lose), and the page goes straight on to it.
    let nonce = begin_sign_in(&studio_dir());
    let via = sign_in_fragment(provider.as_deref());
    open_url(&format!("https://krate.tech/login?app_nonce={nonce}{via}"))
}

/// The sign-in page's fragment for a provider picked in Studio: `#github`,
/// `#google`, or `#org=<slug>` for an organisation's company sign-in
/// (IC-953: the machine policy's `[org] slug`), which the page offers
/// first. Anything else is no fragment at all.
fn sign_in_fragment(provider: Option<&str>) -> String {
    match provider {
        Some("github") => "#github".to_string(),
        Some("google") => "#google".to_string(),
        Some(other) => match other.strip_prefix("org:") {
            Some(slug)
                if (2..=39).contains(&slug.len())
                    && slug.starts_with(|c: char| c.is_ascii_lowercase())
                    && slug
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') =>
            {
                format!("#org={slug}")
            }
            _ => String::new(),
        },
        None => String::new(),
    }
}

/// Email a sign-in link, asked for from Studio's sign-in popup. The link
/// finishes at krate.tech/login/done like any other sign-in and hops back
/// here through krate://, carrying the nonce started now.
#[tauri::command]
async fn login_email(email: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let email = email.trim().to_string();
        if !email.contains('@') || email.len() > 254 {
            return Err("That doesn't look like an email yet.".to_string());
        }
        let nonce = begin_sign_in(&studio_dir());
        let body = serde_json::json!({ "email": email, "from": "app", "app_nonce": nonce });
        match krate_http::post(&format!("{}/login/email", hub_url()))
            .timeout(std::time::Duration::from_secs(20))
            .send_json(body)
        {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(_, resp)) => Err(resp
                .into_string()
                .unwrap_or_else(|_| "The email could not be sent.".to_string())),
            Err(_) => Err("Krate could not be reached. Check your connection.".to_string()),
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

/// The hub the studio reads and publishes to. `KRATE_HUB_URL` overrides it,
/// the same variable the engine honours, so a local hub serves both.
fn hub_url() -> String {
    // An organisation that pins its hub decides it for Studio too (IC-949
    // `[hub] url`): the engine refuses any other, and so does what Studio
    // sends itself.
    if let Some(pinned) = org_hub_from(&org_policy_json()) {
        return pinned;
    }
    std::env::var("KRATE_HUB_URL").unwrap_or_else(|_| "https://hub.krate.tech".to_string())
}

/// The agent-session tag the engine stored for a finished bundle, so the
/// UI can chain the NEXT build onto the same warm conversation instead of
/// a cold start. The engine writes `<provider>:<id>` beside the app's
/// store entry; reading (never taking) leaves it for revise.
#[tauri::command]
fn agent_session_tag(path: String) -> Result<String, String> {
    use std::io::Read;
    // `existing()` like every other path-taking command here. This was the
    // one that skipped it, and four raw `err.to_string()` calls leaked the
    // io and zip crates' own words: "No such file or directory (os error
    // 2)" and "invalid Zip archive: Could not find EOCD" (K-769).
    //
    // Every failure here means the same thing to a person -- this file is
    // not a Krate app we can read a session out of -- so it says that once
    // rather than in four dialects.
    let path = existing(&path)?;
    const NOT_READABLE: &str = "that file could not be read as a Krate app";
    let file = std::fs::File::open(&path).map_err(|_| NOT_READABLE.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| NOT_READABLE.to_string())?;
    let mut manifest = String::new();
    archive
        .by_name("manifest.toml")
        .map_err(|_| NOT_READABLE.to_string())?
        .read_to_string(&mut manifest)
        .map_err(|_| NOT_READABLE.to_string())?;
    let id = manifest
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("id")
                .and_then(|rest| rest.trim().strip_prefix('='))
                .map(|v| v.trim().trim_matches('"').to_string())
        })
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "no app id in the bundle".to_string())?;
    let tag = std::fs::read_to_string(
        dirs_home()
            .join(".krate")
            .join("store")
            .join(format!("{id}.agent-session")),
    )
    .map_err(|_| "this app has no AI conversation kept for it".to_string())?;
    Ok(tag.trim().to_string())
}

/// Largest source file the Code tab is sent as text. Anything bigger is
/// listed with its size; a generated app's lib.rs is tens of kilobytes.
const CONTENTS_TEXT_LIMIT: u64 = 512 * 1024;

/// What a .krate holds, for the Files and Code tabs: every entry with its
/// size, and the text of each source file that is UTF-8. Read straight
/// from the zip -- nothing is run and nothing is written -- so looking
/// inside a file somebody sent is as safe as its Details. The web bridge
/// answers the same shape from the same zip.
fn contents_of(path: &std::path::Path) -> Result<Vec<serde_json::Value>, String> {
    use std::io::Read;
    const NOT_READABLE: &str = "that file could not be read as a Krate app";
    let file = std::fs::File::open(path).map_err(|_| NOT_READABLE.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| NOT_READABLE.to_string())?;
    let mut out = Vec::new();
    for i in 0..archive.len().min(4000) {
        let mut entry = archive.by_index(i).map_err(|_| NOT_READABLE.to_string())?;
        let name = entry
            .name()
            .map_err(|_| NOT_READABLE.to_string())?
            .to_string();
        let size = entry.size();
        let mut item = serde_json::json!({ "name": name, "size": size });
        if name.starts_with("source/") && !entry.is_dir() && size <= CONTENTS_TEXT_LIMIT {
            let mut bytes = Vec::with_capacity(size as usize);
            // Bounded by the declared size, so a lying header cannot make
            // this read more than the limit.
            if (&mut entry)
                .take(CONTENTS_TEXT_LIMIT + 1)
                .read_to_end(&mut bytes)
                .is_ok()
                && bytes.len() as u64 <= CONTENTS_TEXT_LIMIT
            {
                if let Ok(text) = String::from_utf8(bytes) {
                    item["text"] = serde_json::Value::String(text);
                }
            }
        }
        out.push(item);
    }
    Ok(out)
}

#[tauri::command]
async fn app_contents(path: String) -> Result<Vec<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(move || contents_of(&existing(&path)?))
        .await
        .map_err(|err| err.to_string())?
}

/// The newest release, fetched by the shell: the webview's CSP blocks the
/// network on purpose, so the old in-page fetch to GitHub failed every
/// time and the updates row could only ever say "could not check".
#[tauri::command]
async fn latest_release() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        // `[updates] mode = "off"`: never checked (IC-949).
        if org_update_mode() == "off" {
            return Err(ORG_UPDATES_OFF.to_string());
        }
        let response = krate_http::get(&updater::latest_url())
            .set("User-Agent", "krate-studio")
            .timeout(std::time::Duration::from_secs(15))
            .call()
            .map_err(|err| err.to_string())?;
        let v: serde_json::Value = response.into_json().map_err(|err| err.to_string())?;
        Ok(serde_json::json!({ "tag": v["tag_name"], "body": v["body"] }))
    })
    .await
    .map_err(|err| err.to_string())?
}

/// The engine's stored hub sign-in, for billing and support calls. Read,
/// never written: the engine owns the sign-in lifecycle.
fn hub_token() -> Option<String> {
    let raw = std::fs::read_to_string(dirs_home().join(".krate").join("github.json")).ok()?;
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()?
        .get("token")?
        .as_str()
        .map(|s| s.to_string())
}

fn hub_post(
    path: &str,
    token: Option<&str>,
    body: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut req = krate_http::post(&format!("{}{path}", hub_url()))
        .timeout(std::time::Duration::from_secs(20));
    if let Some(t) = token {
        req = req.set("authorization", &format!("Bearer {t}"));
    }
    match req.send_json(body) {
        Ok(resp) => resp.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(_, resp)) => Err(resp
            .into_string()
            .unwrap_or_else(|_| "the hub said no".into())),
        Err(_) => Err("could not reach krate.tech - check your connection".into()),
    }
}

/// Everything the UI needs to run the paid plan: is billing live, what the
/// plans cost, and whether THIS person's plan is active. One call at boot
/// and after a checkout.
#[tauri::command]
async fn billing_info() -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(|| {
        let base = hub_url();
        let config: serde_json::Value = krate_http::get(&format!("{base}/billing/config"))
            .timeout(std::time::Duration::from_secs(10))
            .call()
            .ok()
            .and_then(|r| r.into_json().ok())
            .unwrap_or_else(|| serde_json::json!({ "live": false }));
        let mut out = config;
        if let Some(token) = hub_token() {
            if let Some(status) = krate_http::get(&format!("{base}/billing/status"))
                .set("authorization", &format!("Bearer {token}"))
                .timeout(std::time::Duration::from_secs(10))
                .call()
                .ok()
                .and_then(|r| r.into_json::<serde_json::Value>().ok())
            {
                out["plan"] = status["plan"].clone();
                out["active"] = status["active"].clone();
            }
        }
        out
    })
    .await
    .unwrap_or_else(|_| serde_json::json!({ "live": false }))
}

/// Start a checkout for a plan; returns the Stripe URL to open in the
/// person's browser. The card never comes anywhere near Krate.
#[tauri::command]
async fn billing_checkout(plan: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let token = hub_token().ok_or("Sign in first - the plan needs an account to land on.")?;
        let out = hub_post(
            "/billing/checkout",
            Some(&token),
            serde_json::json!({ "plan": plan }),
        )?;
        out["url"]
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| "checkout did not return a link".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The account in one call: who you are, your plan, how your referrals
/// stand. The plan sheet uses it to show the referral link.
#[tauri::command]
async fn me_info() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let token = hub_token().ok_or("Sign in first.")?;
        krate_http::get(&format!("{}/me", hub_url()))
            .set("authorization", &format!("Bearer {token}"))
            .timeout(std::time::Duration::from_secs(10))
            .call()
            .map_err(|e| e.to_string())?
            .into_json()
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The account's ways to sign in (IC-996): GitHub, Google, Apple, email.
/// Adding one is the account page's job (the provider comes back there);
/// Settings lists them and removes one.
#[tauri::command]
async fn sign_ins() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let token = hub_token().ok_or("Sign in first.")?;
        match krate_http::get(&format!("{}/me/sign-ins", hub_url()))
            .set("authorization", &format!("Bearer {token}"))
            .timeout(std::time::Duration::from_secs(10))
            .call()
        {
            Ok(resp) => resp.into_json().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(_, resp)) => Err(hub_refusal_words(resp)),
            Err(_) => Err("could not reach krate.tech - check your connection".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn sign_in_remove(kind: String, id: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let token = hub_token().ok_or("Sign in first.")?;
        let id = if id.is_empty() { "-".to_string() } else { id };
        let url = format!(
            "{}/me/sign-ins/{}/{}",
            hub_url(),
            urlencoding_component(&kind),
            urlencoding_component(&id)
        );
        match krate_http::request("DELETE", &url)
            .set("authorization", &format!("Bearer {token}"))
            .timeout(std::time::Duration::from_secs(10))
            .call()
        {
            Ok(resp) => resp.into_json().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(_, resp)) => Err(hub_refusal_words(resp)),
            Err(_) => Err("could not reach krate.tech - check your connection".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The hub's own sentence from a refusal (`{"message": ...}`), or its body.
fn hub_refusal_words(resp: ureq::Response) -> String {
    let body = resp
        .into_string()
        .unwrap_or_else(|_| "the hub said no".into());
    serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or(body)
}

/// Percent-encode one path segment.
fn urlencoding_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/* ---- support: real conversations with a person ------------------------ */

#[tauri::command]
async fn support_new(
    subject: String,
    message: String,
    email: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub_post(
            "/support/new",
            hub_token().as_deref(),
            serde_json::json!({ "subject": subject, "text": message, "email": email }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn support_list(keys: serde_json::Value) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub_post(
            "/support/list",
            hub_token().as_deref(),
            serde_json::json!({ "keys": keys }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn support_reply(
    id: String,
    key: String,
    message: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub_post(
            "/support/reply",
            hub_token().as_deref(),
            serde_json::json!({ "id": id, "key": key, "text": message }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/* ---- the inbox: what Krate wrote to this person ------------------------
 *
 * The same hub doors the web Studio uses (cloud/worker/src/inbox.js), with
 * the engine's stored sign-in when there is one. Signed out, the report
 * secrets the UI kept read the replies to reports sent from here. */

#[tauri::command]
async fn inbox_list(reports: serde_json::Value, read: f64) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub_post(
            "/inbox",
            hub_token().as_deref(),
            serde_json::json!({ "reports": reports, "read": read }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn inbox_read(at: f64) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub_post(
            "/inbox/read",
            hub_token().as_deref(),
            serde_json::json!({ "at": at }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn inbox_answer(
    report: String,
    key: String,
    text: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub_post(
            "/inbox/answer",
            hub_token().as_deref(),
            serde_json::json!({ "report": report, "key": key, "text": text }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "We'll make it for you": the human fallback when a build dies. Sends
/// exactly what a person would need to build the app by hand -- the
/// request, the answers they gave the AI, and an email to return the
/// file to. Spawned blocking so a slow hub never freezes the card.
#[tauri::command]
async fn make_for_me(
    email: String,
    request: String,
    answers: String,
    agent: String,
    why: String,
) -> Result<(), String> {
    let url = format!("{}/makeit", hub_url());
    tauri::async_runtime::spawn_blocking(move || {
        krate_http::post(&url)
            .timeout(std::time::Duration::from_secs(15))
            .send_json(serde_json::json!({
                "email": email,
                "request": request,
                "answers": answers,
                "agent": agent,
                "why": why,
            }))
            .map(|_| ())
            .map_err(|err| match err {
                ureq::Error::Status(_, resp) => resp
                    .into_string()
                    .unwrap_or_else(|_| "the hub said no".to_string()),
                _ => "could not reach krate.tech - check your connection".to_string(),
            })
    })
    .await
    .map_err(|err| err.to_string())?
}

/// The gallery.
///
/// Fetched here rather than from the webview so the page keeps its locked-down
/// CSP: the UI never talks to the network itself.
///
/// `q` searches and `cat` picks one category; with neither, the hub returns
/// its landing shelves rather than every app it holds -- which is what keeps
/// this answer a few dozen rows instead of a thousand.
#[tauri::command]
async fn cloud_apps(q: Option<String>, cat: Option<String>) -> Result<String, String> {
    /// Percent-encode a query value.
    ///
    /// Hand-rolled rather than pulling in a crate for eight lines. Everything
    /// outside the unreserved set is escaped, so a search containing `&`, `=`
    /// or a space cannot become a second parameter -- the hub caps and
    /// validates its side too, but a client should not send a malformed URL
    /// and hope.
    fn esc(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(b as char)
                }
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }

    tauri::async_runtime::spawn_blocking(move || {
        let mut url = format!("{}/apps", hub_url());
        let mut parts: Vec<String> = Vec::new();
        if let Some(q) = q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(format!("q={}", esc(q)));
        }
        if let Some(cat) = cat.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(format!("cat={}", esc(cat)));
        }
        if !parts.is_empty() {
            url.push('?');
            url.push_str(&parts.join("&"));
        }
        let response = krate_http::get(&url)
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .map_err(|err| match err {
                // The only failure worth distinguishing: no connection at all
                // is a different situation from a hub that answered badly.
                ureq::Error::Transport(_) => {
                    "Krate Cloud could not be reached. Check your connection.".to_string()
                }
                other => other.to_string(),
            })?;
        response.into_string().map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Run a published app straight from the cloud, by its URL.
///
/// The engine already runs by URL, and it applies the same permission wall it
/// applies to a local file -- nothing is trusted more for having come from the
/// hub.
#[tauri::command]
async fn cloud_run(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("that is not a Krate Cloud link".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine()?;
        // `launch`, never a bare `run`: a bare spawn has no macOS activation,
        // so the consent dialog and the app window were created and never
        // shown -- "Open it" looked dead (the K-110 class, cloud edition).
        // launch downloads the URL, wraps it, and opens through the OS with
        // real activation; its stderr is the reason when it fails.
        let out = silent_cmd(&engine)
            .current_dir(studio_dir())
            .arg("launch")
            .arg(&url)
            .output()
            .map_err(|err| err.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let why = String::from_utf8_lossy(&out.stderr);
            let why = why.trim();
            let tail: String = why
                .chars()
                .skip(why.chars().count().saturating_sub(300))
                .collect();
            Err(if tail.is_empty() {
                "the app could not be opened".to_string()
            } else {
                tail
            })
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Turn the app into a card: one file that is a picture of the app AND the
/// app itself, made by the engine's own `card` verb so Studio and the
/// terminal produce byte-identical shares. Returns where the card landed.
#[tauri::command]
async fn make_card(path: String) -> Result<String, String> {
    let bundle = existing(&path)?;
    let engine = engine()?;
    let output = tauri::async_runtime::spawn_blocking(move || {
        Command::new(&engine).arg("card").arg(&bundle).output()
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "the card could not be made".to_string()
        } else {
            detail.to_string()
        });
    }
    // The engine prints `Card written: <path> (<n> KB)` and owns the naming
    // rules; read the path back rather than re-deriving it here and having
    // the two drift.
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("Card written: "))
        .and_then(|rest| rest.rsplit_once(" (").map(|(path, _)| path.to_string()))
        .ok_or_else(|| "the engine did not say where the card landed".to_string())
}

/// Wrap the app for one friend on one system: a double-clickable that
/// installs Krate once (a small verified download -- the player is planted,
/// never bundled) and then opens the app. The engine's own `wrap` verb does
/// the work; Studio reads the landing path back from its output line.
#[tauri::command]
async fn make_wrap(path: String, target: String) -> Result<String, String> {
    if !matches!(target.as_str(), "mac" | "windows" | "linux") {
        return Err("unknown system".to_string());
    }
    let bundle = existing(&path)?;
    let engine = engine()?;
    let output = tauri::async_runtime::spawn_blocking(move || {
        Command::new(&engine)
            .arg("wrap")
            .arg(&bundle)
            .arg("--for")
            .arg(&target)
            .output()
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "the wrap could not be made".to_string()
        } else {
            detail.to_string()
        });
    }
    // Two shapes, because the two platforms need different things. Windows
    // and Linux get one file -- "Wrap written: <path> (34 KB)". macOS gets a
    // disk image holding a notarized opener, the app and the player --
    // "Gift written: <path> (26 MB)" -- because a downloaded script can never
    // pass Gatekeeper (K-211); or a folder with no size, when no disk image
    // could be made.
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| {
            line.strip_prefix("Gift written: ")
                .map(|rest| {
                    let rest = rest.trim();
                    match rest.rsplit_once(" (") {
                        Some((path, size)) if size.ends_with(" MB)") || size.ends_with(" KB)") => {
                            path.to_string()
                        }
                        _ => rest.to_string(),
                    }
                })
                .or_else(|| {
                    line.strip_prefix("Wrap written: ")
                        .and_then(|rest| rest.rsplit_once(" (").map(|(path, _)| path.to_string()))
                })
        })
        .ok_or_else(|| "the engine did not say where the wrap landed".to_string())
}

/// The OS share sheet, with the file in hand: AirDrop, Mail, Messages --
/// the places "send it like a photo" actually happens. macOS only today;
/// other systems fall back to reveal, and the UI knows to.
#[tauri::command]
#[allow(clippy::needless_return)]
fn share_file(window: tauri::WebviewWindow, path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let path = existing(&path)?.display().to_string();
        let ns_window = window.ns_window().map_err(|err| err.to_string())? as usize;
        window
            .run_on_main_thread(move || {
                use objc2::rc::Retained;
                use objc2::runtime::AnyObject;
                use objc2::AllocAnyThread;
                use objc2_app_kit::{NSSharingServicePicker, NSWindow};
                use objc2_foundation::{NSArray, NSRect, NSRectEdge, NSString, NSURL};
                use std::cell::RefCell;

                // The picker dismisses itself the moment it is released, so
                // it must outlive this closure. One slot, replaced per
                // share, is exactly as long as it needs to live.
                thread_local! {
                    static HELD: RefCell<Option<Retained<NSSharingServicePicker>>> =
                        const { RefCell::new(None) };
                }

                // SAFETY: the pointer came from this window's ns_window()
                // moments ago, and this closure runs on the main thread,
                // which is where AppKit objects live.
                let ns_window: &NSWindow = unsafe { &*(ns_window as *const NSWindow) };
                let Some(content) = ns_window.contentView() else {
                    return;
                };
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
                let item: Retained<AnyObject> = Retained::into_super(Retained::into_super(url));
                let items: Retained<NSArray<AnyObject>> = NSArray::from_retained_slice(&[item]);
                let picker = unsafe {
                    NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items)
                };
                // Anchored to a small rect at the window's center-bottom:
                // the sheet needs somewhere to point, and the Send sheet
                // the person just clicked lives mid-window.
                let bounds = content.bounds();
                let rect = NSRect::new(
                    objc2_foundation::NSPoint::new(bounds.size.width / 2.0 - 2.0, 80.0),
                    objc2_foundation::NSSize::new(4.0, 4.0),
                );
                {
                    picker.showRelativeToRect_ofView_preferredEdge(
                        rect,
                        &content,
                        NSRectEdge::MaxY,
                    );
                }
                HELD.with(|slot| *slot.borrow_mut() = Some(picker));
            })
            .map_err(|err| err.to_string())?;
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        let _ = path;
        Err("the share sheet is macOS-only today".to_string())
    }
}

/// Show the file itself, for people who want to drag it into a chat.
#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    let path = existing(&path)?;
    let path = path.display().to_string();
    #[cfg(target_os = "macos")]
    let ok = Command::new("open").args(["-R", &path]).status();
    #[cfg(target_os = "windows")]
    let ok = {
        // raw_arg, not arg: std quotes an argument containing spaces as one
        // token, and explorer cannot parse `"/select,C:\...\Krate Apps\x"`
        // -- it silently opens Documents instead of revealing the file. The
        // path alone is quoted; the /select, prefix stays bare.
        use std::os::windows::process::CommandExt;
        Command::new("explorer")
            .raw_arg(format!("/select,\"{path}\""))
            .status()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let ok = Command::new("xdg-open")
        .arg(
            Path::new(&path)
                .parent()
                .unwrap_or(Path::new("."))
                .as_os_str(),
        )
        .status();
    // The STATUS, not just the spawn.
    //
    // `.map(|_| ())` threw the ExitStatus away, so only a failure to LAUNCH
    // the helper was reported -- a helper that ran and refused was success.
    // `open -R` on a path that is gone exits 1 saying so, and the UI's
    // fallback swallows the error, so the person clicked "Show in Finder"
    // and nothing whatsoever happened (K-769). `existing()` above closes
    // most of it, but the window between the check and the call is real.
    //
    // Windows is exempt: explorer.exe exits 1 on success often enough that
    // checking it would report a failure that did not happen.
    let status = ok.map_err(|err| err.to_string())?;
    #[cfg(not(target_os = "windows"))]
    if !status.success() {
        return Err("that file could not be shown in the file manager".to_string());
    }
    let _ = status;
    Ok(())
}

/// The build's progress on the dock icon (macOS) and taskbar button
/// (Windows). A build takes minutes and the person tabs away; the icon
/// carrying the bar is how the build stays visibly theirs from another app.
/// `pct` of None clears it.
#[tauri::command]
fn build_progress(app: tauri::AppHandle, pct: Option<f64>) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    if let Some(win) = app.get_webview_window("main") {
        let state = match pct {
            Some(p) => ProgressBarState {
                status: Some(ProgressBarStatus::Normal),
                progress: Some(p.clamp(0.0, 100.0) as u64),
            },
            None => ProgressBarState {
                status: Some(ProgressBarStatus::None),
                progress: None,
            },
        };
        let _ = win.set_progress_bar(state);
    }
}

/// A request to run the moment the studio opens, for driving a real
/// end-to-end build in automation without faking anyone's keyboard.
/// Development and testing only; unset for people.
#[tauri::command]
fn autorun() -> Option<String> {
    std::env::var("KRATE_STUDIO_AUTORUN")
        .ok()
        .filter(|s| !s.is_empty())
}

/// Finish the install, the first time the studio runs after being dragged in.
///
/// A .dmg gives someone one gesture: drag Krate to Applications. Everything
/// else that makes Krate work has to happen without asking them to open a
/// terminal, which is the whole promise of this app.
///
/// Three things, all idempotent, all safe to fail:
///
/// 1. **Register the runtime with Launch Services**, so double-clicking a
///    `.krate` opens it. The studio ships the engine inside itself; without
///    this the file type belongs to nobody and a shared app is a dead icon.
/// 2. **Put `krate` on PATH**, via a symlink in /usr/local/bin when that is
///    writable. The terminal tool is what the docs describe, and someone who
///    installed the studio should have it too. Skipped silently when the
///    directory needs an administrator -- asking for a password on first
///    launch is worse than not having the shortcut.
/// 3. **Record that this ran**, so it happens once rather than every launch.
///
/// Whether `krate` is reachable from a terminal, and where from.
///
/// /usr/local/bin is the first entry in /etc/paths on a stock Mac, so a
/// symlink there is on PATH for every shell without touching a dotfile.
#[cfg(target_os = "macos")]
fn krate_link_path() -> PathBuf {
    PathBuf::from("/usr/local/bin/krate")
}

/// Link the engine onto PATH without ever asking for a password.
///
/// Returns whether `krate` is now reachable. Fails quietly and often: on a
/// stock Mac /usr/local/bin is root:wheel, so this only succeeds where
/// something (Homebrew, a developer setup) has already made it writable.
/// The password-asking version lives behind a button in Settings, because
/// a prompt nobody asked for on first launch is worse than no shortcut.
#[cfg(target_os = "macos")]
fn link_krate_onto_path(engine: &Path) -> bool {
    let link = krate_link_path();
    // An existing link to the CURRENT engine is done; one pointing at an
    // engine that has moved is worse than none, because the terminal then
    // runs a version that no longer matches the app.
    if let Ok(target) = std::fs::read_link(&link) {
        if target == engine {
            return true;
        }
        let _ = std::fs::remove_file(&link);
    } else if link.exists() {
        // A real file, not our symlink -- somebody's own CLI install. Leave
        // it alone; overwriting a person's tools is never ours to do.
        return true;
    }
    let Some(dir) = link.parent() else {
        return false;
    };
    if !dir.is_dir() || !writable(dir) {
        return false;
    }
    std::os::unix::fs::symlink(engine, &link).is_ok()
}

#[cfg(target_os = "macos")]
fn writable(dir: &Path) -> bool {
    // Ask the filesystem rather than reasoning about ownership: a directory
    // can be group-writable, ACL-writable, or owned outright, and only a
    // real attempt settles it.
    let probe = dir.join(".krate-write-probe");
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(target_os = "macos")]
fn first_run_setup() {
    let marker = studio_dir().join("setup-done");
    if marker.exists() {
        return;
    }

    // Set only when the PATH link is really in place; see below.
    let mut linked = false;

    if let Ok(engine) = engine() {
        // The engine registers its own document types; running it once with
        // a no-op subcommand is enough for Launch Services to see the bundle
        // it lives in.
        let bundle = engine
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent());
        if let Some(bundle) = bundle {
            let lsregister = "/System/Library/Frameworks/CoreServices.framework/\
                              Frameworks/LaunchServices.framework/Support/lsregister";
            let _ = Command::new(lsregister)
                .arg("-f")
                .arg(bundle)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }

        // `krate` on PATH, for the terminal. Still no password on first
        // launch -- being asked for one by an app you just dragged in is
        // worse than not having the shortcut -- but the assumption that
        // /usr/local/bin is writable by an admin was simply wrong. It is
        // root:wheel on a stock Mac, so the symlink failed silently on
        // every machine, `setup-done` was written anyway, and it never
        // tried again. A first user then found `krate --version` was
        // "command not found" after a normal drag-to-Applications install,
        // which is also the first step of every support instruction we
        // give (K-188).
        //
        // And the RESULT is kept, which is the other half of that story.
        // The comment above describes a silent failure followed by
        // `setup-done` being written anyway so it never tried again -- and
        // the code still discarded the answer with `let _ =`, so the bug
        // it describes was only half fixed. A first run that could not make
        // the link now leaves no marker and tries once more next launch,
        // which is free: every step here is idempotent (K-806).
        linked = link_krate_onto_path(&engine);
    }

    // Only a setup that actually finished is remembered as finished.
    if linked {
        let _ = std::fs::write(&marker, "1");
    }
}

/// Linux: register the .krate type and the studio's launcher entry, so
/// double-click opens apps and the menu shows Krate with its own icon --
/// the same "drag it in and everything works" the .dmg promises on macOS.
/// Every step is idempotent and best-effort: a sandboxed desktop that
/// refuses one of them leaves a working studio, just with fewer
/// conveniences.
#[cfg(target_os = "linux")]
fn first_run_setup() {
    let marker = studio_dir().join("setup-done");
    if marker.exists() {
        return;
    }
    // Written at the END only if every step below succeeded. This wrote
    // `setup-done` unconditionally, so a desktop missing
    // update-desktop-database or xdg-mime got a permanent half-install: the
    // marker said done, and it never tried again. macOS had the identical
    // bug and its post-mortem is in the comment above (K-188: "failed
    // silently on every machine, setup-done was written anyway, and it
    // never tried again"); Windows re-asserts every launch for the same
    // reason. The lesson had not reached this arm.
    let mut all_ok = true;
    let home = dirs_home();
    let data = home.join(".local/share");

    // The MIME type, so files managers know what a .krate is.
    let mime_dir = data.join("mime/packages");
    all_ok &= std::fs::create_dir_all(&mime_dir).is_ok();
    all_ok &= std::fs::write(
        mime_dir.join("krate.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/vnd.krate.bundle">
    <comment>Krate app</comment>
    <alias type="application/vnd.krate"/>
    <alias type="application/x-krate"/>
    <glob pattern="*.krate"/>
  </mime-type>
</mime-info>
"#,
    )
    .is_ok();
    all_ok &= silent_cmd("update-mime-database")
        .arg(data.join("mime"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    // The studio's own icon, written from the build so no theme install is
    // needed.
    let icon_path = data.join("krate/krate.png");
    all_ok &= std::fs::create_dir_all(icon_path.parent().expect("krate data dir")).is_ok();
    all_ok &= std::fs::write(&icon_path, include_bytes!("../icons/128x128.png")).is_ok();

    // The launcher entry. For an AppImage, APPIMAGE is the real on-disk
    // path; current_exe would name the transient mount point.
    let exe = std::env::var("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|_| std::env::current_exe())
        .unwrap_or_default();
    let apps_dir = data.join("applications");
    all_ok &= std::fs::create_dir_all(&apps_dir).is_ok();
    let desktop = apps_dir.join("krate.desktop");
    all_ok &= std::fs::write(
        &desktop,
        format!(
            "[Desktop Entry]\nType=Application\nName=Krate\nComment=Describe an app. Watch it become real.\nExec=\"{}\" %f\nTerminal=false\nCategories=Development;Utility;\nIcon={}\nMimeType=application/vnd.krate.bundle;\n",
            exe.display(),
            icon_path.display(),
        ),
    ).is_ok();
    all_ok &= silent_cmd("update-desktop-database")
        .arg(&apps_dir)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    all_ok &= silent_cmd("xdg-mime")
        .args(["default", "krate.desktop", "application/vnd.krate.bundle"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if all_ok {
        let _ = std::fs::write(&marker, "1");
    }
}

/// Windows: claim .krate for the studio in the user's registry. The NSIS
/// installer registers the type, but a machine that ran the old CLI
/// installer keeps its earlier default -- an ancient console binary that
/// drags a terminal behind every app and predates the GPU presenter. HKCU
/// writes need no elevation; a per-user explicit choice (UserChoice) still
/// wins, which is the user's right.
#[cfg(target_os = "windows")]
fn first_run_setup() {
    // EVERY launch, not first-run-only. A marker used to make this a
    // one-shot, and a one-shot cannot heal: a later CLI test install
    // re-pointed .krate at a directory that was then deleted, and every
    // double-click on the founder's machine ran a dead ProgId's command
    // forever -- the studio, which knew the right answer, never re-asserted
    // it because the marker said the work was done. These are a dozen
    // registry writes of values that rarely change; asserting them each
    // launch costs milliseconds and makes association drift self-repairing.
    // A person's own explicit choice (UserChoice) still outranks everything
    // written here, which is their right.
    if let Ok(exe) = std::env::current_exe() {
        let exe = exe.display().to_string();
        let run = |args: &[&str]| {
            let _ = silent_cmd("reg").args(args).status();
        };
        // .krate belongs to the studio. The NSIS installer registers the
        // type, but a machine that ran the old CLI installer keeps its
        // earlier default -- an ancient console binary that drags a terminal
        // behind every app and predates the GPU presenter. HKCU needs no
        // elevation; an explicit per-user choice (UserChoice) still wins.
        let open_cmd = format!(r#""{exe}" "%1""#);
        let icon = format!(r#""{exe}",0"#);
        run(&[
            "add",
            r"HKCU\Software\Classes\.krate",
            "/ve",
            "/d",
            "Krate.App",
            "/f",
        ]);
        run(&[
            "add",
            r"HKCU\Software\Classes\Krate.App",
            "/ve",
            "/d",
            "Krate App Bundle",
            "/f",
        ]);
        run(&[
            "add",
            r"HKCU\Software\Classes\Krate.App\shell\open\command",
            "/ve",
            "/d",
            &open_cmd,
            "/f",
        ]);
        run(&[
            "add",
            r"HKCU\Software\Classes\Krate.App\DefaultIcon",
            "/ve",
            "/d",
            &icon,
            "/f",
        ]);
        // The krate:// scheme, so the browser sign-in can hand the identity
        // back. This was macOS-only (Info.plist), which is why Windows saw
        // "you're signed in" in the browser while the gate never noticed:
        // the hop back had no registered handler at all.
        run(&[
            "add",
            r"HKCU\Software\Classes\krate",
            "/ve",
            "/d",
            "URL:Krate",
            "/f",
        ]);
        run(&[
            "add",
            r"HKCU\Software\Classes\krate",
            "/v",
            "URL Protocol",
            "/d",
            "",
            "/f",
        ]);
        run(&[
            "add",
            r"HKCU\Software\Classes\krate\shell\open\command",
            "/ve",
            "/d",
            &open_cmd,
            "/f",
        ]);

        // `krate` on PATH, the way macOS symlinks it into /usr/local/bin.
        // Without this the terminal tool the docs describe is unreachable on
        // Windows even after installing the studio, and `krate doctor` --
        // the first thing anyone is told to run when something looks wrong --
        // is not a command (K-158).
        //
        // HKCU\Environment, so no elevation and no machine-wide change. The
        // engine lives in `bin` beside the studio executable.
        if let Some(bin) = std::path::Path::new(&exe)
            .parent()
            .map(|dir| dir.join("bin"))
            .filter(|bin| bin.is_dir())
        {
            let bin = bin.display().to_string();
            let current = silent_cmd("reg")
                .args(["query", r"HKCU\Environment", "/v", "Path"])
                .output()
                .ok()
                .map(|out| String::from_utf8_lossy(&out.stdout).to_string())
                .unwrap_or_default();
            let existing = current
                .lines()
                .find_map(|line| {
                    line.split("REG_EXPAND_SZ")
                        .nth(1)
                        .or(line.split("REG_SZ").nth(1))
                })
                .map(str::trim)
                .unwrap_or("");
            // Only append when it is not already there -- as a real
            // semicolon-delimited ELEMENT, compared case-insensitively the way
            // Windows paths are. A substring check is wrong in both
            // directions: it sees the dir inside someone else's mangled entry
            // and skips, or misses it over nothing but a case difference and
            // appends the same dir on every launch.
            let already_there = existing.split(';').any(|element| {
                element
                    .trim()
                    .trim_end_matches('\\')
                    .eq_ignore_ascii_case(&bin)
            });
            if !already_there {
                let joined = if existing.is_empty() {
                    bin.clone()
                } else {
                    format!("{};{bin}", existing.trim_end_matches(';'))
                };
                run(&[
                    "add",
                    r"HKCU\Environment",
                    "/v",
                    "Path",
                    "/t",
                    "REG_EXPAND_SZ",
                    "/d",
                    &joined,
                    "/f",
                ]);
            }
        }

        // Repair a DEAD Krate.Bundle. The CLI installer registers that
        // ProgId for its own opener; when its target binary is gone (a test
        // install's directory deleted, an uninstall that missed the key),
        // any shell still routing through it launches nothing. Only a
        // Bundle whose command points at a missing exe is touched: a live
        // CLI registration is the CLI's, per the K-166 peace treaty.
        let bundle_cmd = silent_cmd("reg")
            .args([
                "query",
                r"HKCU\Software\Classes\Krate.Bundle\shell\open\command",
                "/ve",
            ])
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).to_string())
            .unwrap_or_default();
        // The command's exe, whether the value was stored quoted or bare --
        // installers quote it, but a hand-repair or an older writer may not.
        let bundle_value = bundle_cmd
            .lines()
            .find_map(|line| line.split("REG_SZ").nth(1))
            .map(str::trim)
            .unwrap_or("");
        let target = if bundle_value.starts_with('"') {
            bundle_value.split('"').nth(1).unwrap_or("")
        } else {
            bundle_value
                .trim_end_matches("\"%1\"")
                .trim_end_matches("%1")
                .trim()
        };
        if std::env::var_os("KRATE_EVENT_TRACE").is_some() {
            eprintln!(
                "krate-setup: bundle_value={bundle_value:?} target={target:?} exists={}",
                std::path::Path::new(target).exists()
            );
        }
        if target.contains('\\') {
            if !std::path::Path::new(target).exists() {
                run(&[
                    "add",
                    r"HKCU\Software\Classes\Krate.Bundle\shell\open\command",
                    "/ve",
                    "/d",
                    &open_cmd,
                    "/f",
                ]);
            }
        }

        // Tell the running shell. Raw registry writes do not reach an
        // Explorer that has already cached the association -- the founder's
        // machine kept launching a dead command after the registry was
        // corrected, until exactly this broadcast.
        #[link(name = "shell32")]
        extern "system" {
            fn SHChangeNotify(
                event_id: i32,
                flags: u32,
                item1: *const std::ffi::c_void,
                item2: *const std::ffi::c_void,
            );
        }
        // SHCNE_ASSOCCHANGED, SHCNF_IDLIST.
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn first_run_setup() {}

/// Write one line to the KRATE_STUDIO_DEBUG log, if one was asked for.
///
/// The same channel the engine's output uses, for facts about the shell
/// itself. Silent unless the variable is set, so it costs nothing in normal
/// use and is the only way to see decisions -- like the window clamp -- that
/// happen before any UI exists to show them.
fn studio_debug(line: &str) {
    if let Some(path) = std::env::var_os("KRATE_STUDIO_DEBUG") {
        append_line(Path::new(&path), line);
    }
}

/// Read `path` as the engine appends to it, one line at a time, until
/// `finished` is set and everything written has been read (K-900).
fn follow_lines(
    path: &Path,
    finished: &std::sync::atomic::AtomicBool,
    mut on_line: impl FnMut(String),
) {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return;
    };
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut draining = false;
    loop {
        let read = file.read(&mut chunk).unwrap_or(0);
        if read > 0 {
            pending.extend_from_slice(&chunk[..read]);
            while let Some(at) = pending.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = pending.drain(..=at).collect();
                let text = String::from_utf8_lossy(&line[..line.len() - 1])
                    .trim_end_matches('\r')
                    .to_string();
                on_line(text);
            }
            continue;
        }
        // Nothing new. The story is over only once the engine has exited
        // AND a full pass after that found the file read to its end:
        // stopping at the first empty read after the flag would lose the
        // last lines written between the two.
        if draining {
            if !pending.is_empty() {
                on_line(String::from_utf8_lossy(&pending).to_string());
            }
            return;
        }
        if finished.load(std::sync::atomic::Ordering::SeqCst) {
            draining = true;
            continue;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

fn append_line(path: &Path, line: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Where a file picker should open.
///
/// NOT the home folder. macOS guards Music, Photos, Documents, Downloads and
/// Desktop with TCC, and they are all immediate children of home -- so a
/// picker that opens there makes the system demand access to each one as it
/// draws the list. The founder saw "Krate would like to access Music" while
/// making an app, which is an alarming question from a tool that wanted a
/// file the person was about to choose themselves (K-800).
///
/// `~/Krate Apps` is Krate's own folder: never protected, already where the
/// person's apps are, and created here if this is the first time. If it
/// cannot be made, the picker gets no directory at all and opens wherever
/// the system last was -- still better than walking into the guarded ones.
fn picker_start_dir() -> Option<PathBuf> {
    let dir = dirs_home().join("Krate Apps");
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir).ok()?;
    }
    Some(dir)
}

fn dirs_home() -> PathBuf {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    std::env::var(var)
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

/* ---- the free counter, bound to the device ----------------------------
 *
 * The free make belongs to the MACHINE, not to an email or a
 * browser store: a localStorage counter reset with a cache wipe, and an
 * account counter resets with a new address. The OS's own hardware
 * identity does neither. The raw id never leaves this function -- only a
 * salted hash is stored, and only locally in ~/.krate/plan.json (the
 * engine's home, so it survives a Studio reinstall and an app-data wipe).
 *
 * Honest limit of the mechanism: a determined person with a shell can
 * still edit the file. This is the strongest enforcement that exists
 * before checkout; the hub entitlement takes over when billing arrives,
 * and this same device hash is what it will join against. */

#[cfg(target_os = "macos")]
fn raw_device_id() -> Option<String> {
    let out = silent_cmd("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("IOPlatformUUID"))?;
    Some(line.split('"').nth(3)?.to_string())
}
#[cfg(target_os = "linux")]
fn raw_device_id() -> Option<String> {
    std::fs::read_to_string("/etc/machine-id")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
#[cfg(windows)]
fn raw_device_id() -> Option<String> {
    let out = silent_cmd("reg")
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Cryptography",
            "/v",
            "MachineGuid",
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace()
        .last()
        .map(|s| s.to_string())
        .filter(|s| s.len() >= 16)
}

fn device_hash() -> String {
    use sha2::{Digest, Sha256};
    let raw = raw_device_id().unwrap_or_default();
    if raw.is_empty() {
        return String::new();
    }
    let mut h = Sha256::new();
    h.update(b"krate-device-v1:");
    h.update(raw.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// `YYYY-MM` from the system clock, no chrono: Hinnant's civil-from-days.
fn month_key_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe as i64 + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}")
}

fn plan_file() -> PathBuf {
    dirs_home().join(".krate").join("plan.json")
}

fn plan_read() -> (String, String, u64) {
    let raw = std::fs::read_to_string(plan_file()).unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    (
        v["device"].as_str().unwrap_or("").to_string(),
        v["month"].as_str().unwrap_or("").to_string(),
        v["n"].as_u64().unwrap_or(0),
    )
}

fn plan_write(device: &str, month: &str, n: u64) {
    let path = plan_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        path,
        serde_json::json!({ "device": device, "month": month, "n": n }).to_string(),
    );
}

/// The month's count for THIS device. `seed` carries the UI's legacy
/// localStorage value so an upgrade cannot reset anyone to zero -- the
/// larger of the two wins for the current month, once.
#[tauri::command]
fn plan_makes(seed_month: Option<String>, seed_n: Option<u64>) -> serde_json::Value {
    let device = device_hash();
    let now = month_key_now();
    let (stored_dev, _stored_month, stored_n) = plan_read();
    // Three EVER, not three a month (IC-639). The stored month is kept in
    // the file and reported for compatibility, but it no longer resets the
    // count: the hub has always counted `mkacct:`/`mkdev:` with no month in
    // the key, so a month-resetting client disagreed with the server every
    // time a month rolled over -- the person saw three fresh makes and the
    // hub refused them. The founder decision is three ever; the client and
    // the shell were the two layers that had drifted.
    let mut n = if stored_dev == device { stored_n } else { 0 };
    // The seed from localStorage is an upgrade path, not a monthly one: take
    // the larger so nobody is reset to zero by a version change.
    let _ = seed_month;
    n = n.max(seed_n.unwrap_or(0));
    // The hub keeps a mirror keyed by the device hash, so a deleted
    // plan.json or a wiped cache does not mint three fresh makes. Best
    // effort: offline, the local count stands alone.
    let (hub_n, machine) = plan_hub_sync_full(&device, &now, n, false);
    n = n.max(hub_n);
    plan_write(&device, &now, n);
    // `machine` travels so the screen can explain a count the person did
    // not make (K-807). It is reported, never enforced -- the wall is `n`.
    serde_json::json!({ "month": now, "n": n, "machine": machine })
}

#[tauri::command]
fn plan_count_make() -> serde_json::Value {
    let device = device_hash();
    let now = month_key_now();
    let (stored_dev, stored_month, stored_n) = plan_read();
    let _ = stored_month;
    // Same rule as plan_makes: the count belongs to the device for good,
    // not to the device this month (IC-639).
    let mut n = if stored_dev == device {
        stored_n + 1
    } else {
        1
    };
    n = n.max(plan_hub_sync(&device, &now, n, true));
    plan_write(&device, &now, n);
    serde_json::json!({ "month": now, "n": n })
}

/// The hub's copy of this device's count for the month. `count` increments
/// there and returns the authoritative number; a plain sync only reads it
/// (reporting the local number so the mirror can catch up after offline
/// makes). Returns 0 on any failure so offline behaves exactly as before.
fn plan_hub_sync(device: &str, month: &str, local_n: u64, count: bool) -> u64 {
    plan_hub_sync_full(device, month, local_n, count).0
}

/// The hub's count AND how much of it belongs to this machine (K-807).
///
/// The second number is what makes a wall explicable. A fresh account on a
/// second-hand or shared Mac starts with its free app already spent, because
/// the device hash is the second key against a new-email reset -- and
/// nothing ever said so, so the person met the wall with no explanation.
/// Returns (0, 0) on any failure, so offline behaves exactly as before.
fn plan_hub_sync_full(device: &str, month: &str, local_n: u64, count: bool) -> (u64, u64) {
    if device.is_empty() {
        return (0, 0);
    }
    let path = if count { "/plan/count" } else { "/plan/get" };
    let body = serde_json::json!({ "device": device, "month": month, "n": local_n });
    let answer = krate_http::post(&format!("{}{}", hub_url(), path))
        .timeout(std::time::Duration::from_secs(4))
        .send_json(body)
        .ok()
        .and_then(|r| r.into_json::<serde_json::Value>().ok());
    answer.map(|value| plan_answer(&value)).unwrap_or((0, 0))
}

/// Read the hub's `{n, machine}` answer.
///
/// Split out so it can be tested without a hub. An older hub has no
/// `machine` field, and absent reads as zero -- "nothing to explain" --
/// so the screen says what it always said rather than inventing a reason
/// to show somebody.
fn plan_answer(value: &serde_json::Value) -> (u64, u64) {
    (
        value["n"].as_u64().unwrap_or(0),
        value["machine"].as_u64().unwrap_or(0),
    )
}

/// A path that is not already taken, by adding ` 2`, ` 3` and so on.
///
/// Two sessions from the same words -- "a habit tracker" twice, or one
/// request retried after a failure -- produced the same slug and so the same
/// path, and the second silently overwrote the first. The person's earlier
/// app simply vanished, with its session still pointing at the file and
/// showing the newer app's contents. Observed with two "a coin flip app
/// with..." sessions both holding coin-flip-app-with.krate.
fn free_path(dir: &Path, slug: &str) -> PathBuf {
    let first = dir.join(format!("{slug}.krate"));
    if !first.exists() {
        return first;
    }
    for n in 2..1000 {
        let candidate = dir.join(format!("{slug} {n}.krate"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// A file name from the person's own words: the thing they asked for,
/// kebab-case, with the asking itself stripped out.
///
/// "try making a 2d runner game, like olympic in NES" must become
/// 2d-runner-game.krate, not try-making-2d-runner.krate. The first clause
/// is the app; what follows a comma or "like" is reference material, and
/// the verbs of asking are not part of any app's name.
fn slugify(request: &str) -> String {
    let head = request
        .split([',', '.', ';', ':', '('])
        .next()
        .unwrap_or(request)
        .to_lowercase();
    let head = head.split(" like ").next().unwrap_or("").to_string();
    let mut words: Vec<String> = Vec::new();
    for w in head.split_whitespace() {
        // "...tracker THAT saves my streaks": what follows describes the
        // behavior, not the name. Stop, keep what we have.
        if !words.is_empty() && matches!(w, "that" | "which" | "with" | "where" | "so" | "for") {
            break;
        }
        if matches!(
            w,
            "a" | "an"
                | "the"
                | "make"
                | "making"
                | "makes"
                | "me"
                | "my"
                | "please"
                | "try"
                | "trying"
                | "create"
                | "creating"
                | "build"
                | "building"
                | "can"
                | "you"
                | "i"
                | "want"
                | "need"
                | "app"
                | "application"
                | "simple"
                | "little"
                | "small"
                | "new"
                | "some"
                | "this"
        ) {
            continue;
        }
        let cleaned: String = w.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        // A pasted token is one enormous "word"; as a file name it failed
        // with "File name too long" after the whole build (K-895).
        if cleaned.len() > 24 {
            continue;
        }
        if !cleaned.is_empty() {
            words.push(cleaned);
        }
        if words.len() == 4 {
            break;
        }
    }
    if words.is_empty() {
        "my-app".to_string()
    } else {
        words.join("-")
    }
}

fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The three window buttons, ours to draw on Windows.
///
/// With the native frame gone (see setup) the studio owns the whole top of
/// the window on every OS, so the bar cannot end up stacked under a second
/// title bar or misaligned against controls it does not control.
/// This studio build's own version, for the update check.
#[tauri::command]
fn studio_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// The engine this Studio is driving, and whether it is older than the
/// Studio itself (K-171).
///
/// On macOS the engine lives inside the bundle, so the two always match.
/// On Windows and Linux the Studio resolves its engine sibling-then-bin,
/// and an installer that leaves an older `bin\krate.exe` behind -- or a
/// source build somebody copied there -- gives a current Studio an ancient
/// engine with nothing saying so. Measured on the PC: a 0.1.53 Studio over
/// a `krate.exe` that answered 0.1.28. The capability probe
/// (`probe_speaks_plan`) catches an engine that lacks what the Studio
/// needs; this catches one that merely reports an older version, which is
/// the shape K-171 took. Silent when either version cannot be read: a
/// warning built on a guess is worse than none.
#[derive(serde::Serialize)]
struct EngineStatus {
    path: String,
    version: Option<String>,
    studio_version: String,
    lags: bool,
}

#[tauri::command]
fn engine_status(app: tauri::AppHandle) -> Result<EngineStatus, String> {
    let engine = engine()?;
    let studio_version = app.package_info().version.to_string();
    let version = engine_version(&engine);
    let lags = version
        .as_deref()
        .map(|v| engine_lags(&studio_version, v))
        .unwrap_or(false);
    Ok(EngineStatus {
        path: engine.display().to_string(),
        version,
        studio_version,
        lags,
    })
}

/// What `krate --version` answers, reduced to its number.
fn engine_version(engine: &Path) -> Option<String> {
    let out = silent_cmd(engine).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_engine_version(&String::from_utf8_lossy(&out.stdout))
}

/// "krate 0.4.0 (debug build -- not what a user runs)" -> "0.4.0";
/// "krate 0.1.28" -> "0.1.28"; anything else -> None.
fn parse_engine_version(text: &str) -> Option<String> {
    let first = text.lines().next()?.trim();
    let rest = first.strip_prefix("krate")?.trim_start();
    let token = rest.split_whitespace().next()?;
    let core: String = token
        .trim_start_matches('v')
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    semver_triple(&core).map(|_| core)
}

fn semver_triple(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts
        .next()?
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some((major, minor, patch))
}

/// True when the engine is OLDER than the Studio driving it. Equal or
/// newer is fine (a dev Studio at 0.1.0 drives a 0.4.0 engine all day);
/// unreadable on either side is not a lag.
fn engine_lags(studio: &str, engine: &str) -> bool {
    match (semver_triple(studio), semver_triple(engine)) {
        (Some(s), Some(e)) => e < s,
        _ => false,
    }
}

/// What the organisation that manages this computer says about updates
/// (IC-949 `[updates] mode`), as the engine reads its policy: `auto`,
/// `notify` or `off`. An engine too old to have `krate policy` has no
/// policy to report, which is `auto`; a policy that cannot be read turns
/// updates off, as the engine itself does.
fn org_update_mode() -> String {
    org_update_mode_from(&org_policy_json())
}

/// The engine's `krate policy --json`, read once per Studio run: the
/// organisation's policy is the same for every request Studio makes, and a
/// Studio left open while IT changes it picks the change up on its next run,
/// as the engine does. Empty when there is no engine, or it is too old to
/// have `krate policy`.
fn org_policy_json() -> Vec<u8> {
    fn ask() -> Vec<u8> {
        engine()
            .ok()
            .and_then(|engine| silent_cmd(&engine).args(["policy", "--json"]).output().ok())
            .map(|out| out.stdout)
            .unwrap_or_default()
    }
    // Tests swap the engine between questions; a run never does.
    if cfg!(test) {
        return ask();
    }
    static ANSWER: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    ANSWER.get_or_init(ask).clone()
}

/// The hub the organisation pins (`[hub] url`), when its policy is in
/// force and names one.
fn org_hub_from(stdout: &[u8]) -> Option<String> {
    let answer = serde_json::from_slice::<serde_json::Value>(stdout).ok()?;
    if answer["state"].as_str() != Some("in-force") {
        return None;
    }
    answer["policy"]["hub"]["url"]
        .as_str()
        .filter(|url| !url.is_empty())
        .map(|url| url.trim_end_matches('/').to_string())
}

/// The proxy the organisation names (`[network] proxy`), installed for
/// Studio's own connections the way the engine installs it for its own.
/// Studio reads the policy through `--json`, which hides a proxy password,
/// so a proxy with one is left to the engine's requests and Studio's own
/// follow the system and the environment.
fn install_org_proxy(stdout: &[u8]) {
    let Ok(answer) = serde_json::from_slice::<serde_json::Value>(stdout) else {
        return;
    };
    if answer["state"].as_str() != Some("in-force") {
        return;
    }
    let network = &answer["policy"]["network"];
    let Some(proxy) = network["proxy"].as_str() else {
        return;
    };
    if proxy.contains("***") {
        return;
    }
    krate_http::set_policy_proxy(krate_http::PolicyProxy {
        proxy: (proxy != "direct").then(|| proxy.to_string()),
        no_proxy: network["no_proxy"].as_str().map(str::to_string),
    });
}

fn org_update_mode_from(stdout: &[u8]) -> String {
    let Ok(answer) = serde_json::from_slice::<serde_json::Value>(stdout) else {
        return "auto".to_string();
    };
    match answer["state"].as_str() {
        Some("unreadable") => "off".to_string(),
        Some("in-force") => answer["policy"]["updates"]["mode"]
            .as_str()
            .unwrap_or("auto")
            .to_string(),
        _ => "auto".to_string(),
    }
}

const ORG_UPDATES_OFF: &str =
    "Your organisation manages Krate updates on this computer, so Studio does not check for them.";
const ORG_UPDATES_NOTIFY: &str =
    "Your organisation installs Krate updates on this computer, so Studio does not install this one.";

/// Download a new Studio and stage it for install.
///
/// The old flow opened a browser download and left the person to find the
/// file, mount it, and drag it over the app they were running. This does
/// the download in the app and hands the file to the platform's own
/// installer, which is the part a person cannot reasonably do wrong.
///
/// The bytes are verified against the release's SHA256SUMS before anything
/// is run: an update channel that installs whatever it downloaded is a
/// worse hole than the one it closes.
#[tauri::command]
async fn install_update(app: tauri::AppHandle, version: String) -> Result<String, String> {
    // Off the main thread: as a plain command this ran on the window's own
    // thread, so the whole window froze for the length of the download and
    // looked stuck. Progress goes to the window as it happens.
    tauri::async_runtime::spawn_blocking(move || {
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut last_pct = u64::MAX;
        install_update_blocking(&version, &mut |phase, done, total| {
            let pct = total.map(|t| done * 100 / t.max(1)).unwrap_or(0);
            if phase != "download"
                || pct != last_pct && last.elapsed() >= std::time::Duration::from_millis(120)
            {
                last = std::time::Instant::now();
                last_pct = pct;
                let _ = app.emit(
                    "update-progress",
                    serde_json::json!({ "phase": phase, "done": done, "total": total }),
                );
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The download, checked against the release's checksums and staged.
/// `progress(phase, bytes_done, bytes_total)`: "download" as bytes arrive,
/// then "verify" while the digest is compared.
fn install_update_blocking(
    version: &str,
    progress: &mut dyn FnMut(&str, u64, Option<u64>),
) -> Result<String, String> {
    // `notify` tells and never installs; `off` never even checks (IC-949).
    match org_update_mode().as_str() {
        "auto" => {}
        "off" => return Err(ORG_UPDATES_OFF.to_string()),
        _ => return Err(ORG_UPDATES_NOTIFY.to_string()),
    }
    // The tag is ours, but it arrives from the network, so it is checked
    // rather than trusted into a URL.
    if !version
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c.is_ascii_alphanumeric())
        || version.len() > 32
    {
        return Err("that does not look like a version".to_string());
    }

    let file = updater::asset_name(version);
    let base = updater::download_base(version);

    // The checksums first: knowing what the bytes should be before fetching
    // them means a mismatch is a refusal, not a judgement call.
    let sums = krate_http::get(&format!("{base}/SHA256SUMS"))
        .call()
        .map_err(|e| format!("could not reach the update: {e}"))?
        .into_string()
        .map_err(|e| format!("could not read the checksums: {e}"))?;
    let expected = sums
        .lines()
        .find(|line| line.ends_with(&file))
        .and_then(|line| line.split_whitespace().next())
        .ok_or_else(|| "this release has no checksum for this platform".to_string())?
        .to_lowercase();

    let staged = studio_dir().join("updates");
    std::fs::create_dir_all(&staged).map_err(|e| e.to_string())?;

    // Stream under a bound into a unique temp file on the SAME volume, then
    // hash and rename into place (IC-454). The old path buffered the whole
    // installer into memory with no ceiling -- a truncated or hostile
    // response could grow it without limit -- and then wrote directly to the
    // final name, so a crash mid-write left a half-file that later looked
    // installable. A same-volume sibling means the finalizing rename is
    // atomic; a temp elsewhere would fall back to a copy and lose that.
    //
    // 400 MiB: comfortably above any real Studio installer (the DMG is tens
    // of MiB), well below anything that should be streamed to disk unasked.
    const MAX_UPDATE_BYTES: u64 = 400 * 1024 * 1024;

    let partial = staged.join(format!(".{file}.{}.partial", std::process::id()));
    let hex = {
        use sha2::{Digest, Sha256};
        use std::io::Write as _;
        let response = krate_http::get(&format!("{base}/{file}"))
            .call()
            .map_err(|e| format!("the download failed: {e}"))?;
        let length = response
            .header("content-length")
            .and_then(|v| v.parse::<u64>().ok());
        let mut reader = response.into_reader();
        progress("download", 0, length);
        let mut out = std::fs::File::create(&partial)
            .map_err(|e| format!("could not open a staging file: {e}"))?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    let _ = std::fs::remove_file(&partial);
                    return Err(format!("the download was cut short: {e}"));
                }
            };
            total += n as u64;
            if total > MAX_UPDATE_BYTES {
                let _ = std::fs::remove_file(&partial);
                return Err("the update is larger than Krate will download".to_string());
            }
            hasher.update(&buf[..n]);
            progress("download", total, length);
            if let Err(e) = out.write_all(&buf[..n]) {
                let _ = std::fs::remove_file(&partial);
                return Err(format!("could not save the update: {e}"));
            }
        }
        // Get the bytes onto the disk before the rename promotes them.
        if let Err(e) = out.sync_all() {
            let _ = std::fs::remove_file(&partial);
            return Err(format!("could not flush the update to disk: {e}"));
        }
        format!("{:x}", hasher.finalize())
    };
    let got = hex;
    progress("verify", 0, None);

    if got != expected {
        let _ = std::fs::remove_file(&partial);
        return Err("the downloaded file did not match its checksum".to_string());
    }

    let path = staged.join(&file);
    std::fs::rename(&partial, &path).map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        format!("could not finalize the update: {e}")
    })?;

    // Write down WHICH file passed, and what it hashed to (IC-866).
    //
    // The checksum above is only worth something if the thing that gets
    // opened later is the thing that passed it. `restart_for_update` used to
    // pick whichever file in this directory had the newest modification
    // time, which is not the same question -- a controlled test showed it
    // choosing an unrelated newer text file over the verified DMG. So the
    // verified name and digest are recorded here and re-checked at
    // activation, and the file being newest has nothing to do with it.
    let receipt = staged.join("verified.json");
    let record = format!(
        "{{\n  \"file\": {},\n  \"sha256\": {}\n}}\n",
        serde_json::to_string(&file).unwrap_or_default(),
        serde_json::to_string(&got).unwrap_or_default()
    );
    std::fs::write(&receipt, record)
        .map_err(|e| format!("could not record the verified update: {e}"))?;

    Ok(path.display().to_string())
}

/// The staged update that actually passed verification.
///
/// Returns the path only when the receipt written at download names a file
/// that is still present and still hashes to the digest that was accepted.
/// Anything else is a refusal: an update Studio cannot vouch for is not one
/// it should be installing.
fn verified_update(staged: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let receipt = staged.join("verified.json");
    let text = std::fs::read_to_string(&receipt)
        .map_err(|_| "nothing has been downloaded yet".to_string())?;
    let record: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| "the record of the downloaded update could not be read".to_string())?;
    let file = record
        .get("file")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "the record of the downloaded update is incomplete".to_string())?;
    let expected = record
        .get("sha256")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "the record of the downloaded update is incomplete".to_string())?;

    // A name from a file on disk must not be able to name a path elsewhere.
    if file.contains('/') || file.contains('\\') || file.contains("..") {
        return Err("the recorded update name is not a plain file name".to_string());
    }

    let path = staged.join(file);
    let bytes =
        std::fs::read(&path).map_err(|_| "the downloaded update is no longer there".to_string())?;
    let got = {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        format!("{:x}", hasher.finalize())
    };
    if got != expected {
        return Err(
            "the downloaded update has changed since it was checked, so it will not be installed"
                .to_string(),
        );
    }
    Ok(path)
}

/// Install the verified update in place and open the new Krate (IC-1001,
/// K-1369).
///
/// No disk image window, no installer wizard: `updater::hand_off` unpacks
/// and checks the new version while Studio is still open, then a helper
/// swaps it in once Studio has quit, opens it, and puts the old version back
/// if it does not start. Answers "replace" (Krate closes and opens again by
/// itself); an error says why nothing changed, and Studio stays open.
#[tauri::command]
async fn restart_for_update(app: tauri::AppHandle) -> Result<&'static str, String> {
    tauri::async_runtime::spawn_blocking(begin_update)
        .await
        .map_err(|e| e.to_string())??;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        app.exit(0);
    });
    Ok("replace")
}

/// Everything `restart_for_update` does before Studio quits.
fn begin_update() -> Result<(), String> {
    let staged = studio_dir().join("updates");

    // Install the file that was VERIFIED, not the file that is newest
    // (IC-866): the download recorded the name and digest it accepted, and
    // the bytes on disk are hashed again here, because a file that passed
    // at download time can still have been replaced since.
    let verified = verified_update(&staged)?;
    let version = verified
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(updater::installer_version)
        .ok_or("the downloaded update has no version in its name")?
        .to_string();
    updater::hand_off(&verified, &version, &staged)
}

/// An update that did not take since the last start, said once:
/// `{ "version": "0.6.2", "reason": "..." }`, or null.
#[tauri::command]
fn update_outcome() -> Option<serde_json::Value> {
    updater::take_failed(&studio_dir().join("updates"))
        .map(|(version, reason)| serde_json::json!({ "version": version, "reason": reason }))
}

/// Open a terminal running one command, for the steps a GUI cannot do.
///
/// Signing an AI tool in is interactive by nature: it prints a URL, waits
/// for a paste, or opens a browser and expects the process to still be
/// attached. Running it hidden the way `install_agent` runs npm would
/// hang forever with nobody to answer it, which is why the sheet used to
/// print an instruction and leave the person to find Terminal themselves.
///
/// The command is BUILT HERE from the agent's own name, never taken from
/// the caller: a string from the UI that reaches a shell is a hole, and
/// this one only ever assembles a bare tool name that the engine already
/// told us about.
/// Is `krate` reachable from a terminal, and can we fix it without a
/// password? Read-only: this never changes the machine.
#[tauri::command]
#[allow(clippy::needless_return)]
fn terminal_status() -> serde_json::Value {
    #[cfg(target_os = "macos")]
    {
        // Reachable if something answers to that name where the stock PATH
        // looks first. A person's own CLI install counts -- the question is
        // "does `krate` work in a terminal", not "did we put it there".
        let link = krate_link_path();
        return serde_json::json!({
            "supported": true,
            "linked": link.exists(),
            "path": link.display().to_string(),
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        serde_json::json!({ "supported": false, "linked": false, "path": "" })
    }
}

/// `krate` on PATH, asked for on purpose.
///
/// /usr/local/bin is root:wheel on a stock Mac, so this needs an
/// administrator once. It is a button rather than something first launch
/// does, because being asked for a password by an app you have just
/// dragged in is worse than not having the shortcut (K-188).
///
/// The command is BUILT HERE and takes nothing from the caller. The only
/// variable part is the engine's own path, which this process resolved
/// itself, and it is quoted before it reaches osascript.
#[cfg(target_os = "macos")]
#[tauri::command]
async fn link_terminal_tool() -> Result<String, String> {
    let engine = engine()?;
    // The cheap way first: on a machine where /usr/local/bin is already
    // writable, nobody should be asked for anything.
    if link_krate_onto_path(&engine) {
        return Ok("Ready. Open a new terminal and run `krate --version`.".to_string());
    }

    let link = krate_link_path();
    let engine_q = engine.display().to_string().replace('\'', "'\\''");
    let link_q = link.display().to_string().replace('\'', "'\\''");
    // mkdir -p, then a forced symlink: the directory may not exist at all
    // on a Mac that has never had developer tools.
    let script = format!(
        "do shell script \"mkdir -p '/usr/local/bin' && ln -sf '{engine_q}' '{link_q}'\" \
         with administrator privileges"
    );
    let out = silent_cmd("osascript")
        .arg("-e")
        .arg(&script)
        .output()
        .map_err(|err| format!("could not ask for permission: {err}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        // A cancelled password box is a decision, not a fault.
        if stderr.contains("-128") || stderr.to_lowercase().contains("cancel") {
            return Err("Cancelled -- nothing was changed.".to_string());
        }
        return Err(format!(
            "could not link krate: {}",
            stderr.trim().lines().next().unwrap_or("unknown error")
        ));
    }
    Ok("Ready. Open a new terminal and run `krate --version`.".to_string())
}

/* ---- signing an AI tool in -------------------------------------------- */

/// What Sign in started, for the row to say what happens next.
#[derive(serde::Serialize, Debug, PartialEq, Eq)]
struct SignInStarted {
    /// "browser": running in the background, finishing in the browser.
    /// "terminal": a Terminal window is open and needs typing.
    kind: String,
    /// The line a person would type, for "Copy the command".
    command: String,
}

/// Where a background sign-in has got to.
#[derive(serde::Serialize, Debug, PartialEq, Eq)]
struct SignInProgress {
    running: bool,
    /// The tool exited 0. Only meaningful once `running` is false.
    ok: bool,
    /// The first https link the tool printed: its sign-in page, for a
    /// browser that did not open by itself.
    url: Option<String>,
    /// The last few lines the tool printed, its own words for a failure.
    said: String,
}

/// One browser sign-in running in the background.
struct SignInJob {
    child: std::process::Child,
    /// Held open, never written. Claude Code offers "Paste code here if
    /// prompted" while it waits for the browser, and an EOF there would end
    /// the sign-in before the person finished it.
    _stdin: Option<std::process::ChildStdin>,
    output: std::sync::Arc<Mutex<String>>,
    started: std::time::Instant,
    opened_url: bool,
}

/// The running sign-ins, by tool name.
fn sign_in_jobs() -> &'static Mutex<std::collections::HashMap<String, SignInJob>> {
    static JOBS: std::sync::OnceLock<Mutex<std::collections::HashMap<String, SignInJob>>> =
        std::sync::OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// A browser sign-in nobody finished is stopped after this long.
const SIGN_IN_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// How to sign in to `name`, from its row in `krate ai --json`.
///
/// The engine reads the command from the installed tool's own help
/// (`claude auth login` on Claude Code 2.1, where `claude login` is not a
/// command). An engine older than that sends no `sign_in`, and the tool's
/// bare name in a terminal is the most that can be offered.
#[derive(Debug, PartialEq, Eq)]
struct SignInPlan {
    argv: Vec<String>,
    browser: bool,
    command: String,
}

impl SignInPlan {
    fn from_row(name: &str, row: &serde_json::Value) -> Result<SignInPlan, String> {
        let argv: Vec<String> = row["sign_in"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .filter(|a: &Vec<String>| !a.is_empty())
            .unwrap_or_else(|| vec![name.to_string()]);
        // The engine may only start the tool itself. Its program's file name
        // is the tool's name (`claude`, `claude.cmd`), whatever folder it is in.
        let program = Path::new(&argv[0])
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if program != name
            || argv
                .iter()
                .any(|a| a.is_empty() || a.chars().any(|c| c.is_control()))
        {
            return Err("Krate does not know how to sign in to that tool".to_string());
        }
        let browser = row["sign_in_kind"].as_str() == Some("browser");
        let command = row["sign_in_command"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| name.to_string());
        Ok(SignInPlan {
            argv,
            browser,
            command,
        })
    }
}

/// Sign `name` in: in the background when the tool finishes in the
/// browser by itself, in a Terminal window when it needs typing.
///
/// This used to type the bare tool name into Terminal through osascript,
/// and on macOS it could never work: Studio runs with the hardened runtime
/// and no Apple Events entitlement, so Terminal refused the `do script`
/// (errAEEventNotPermitted, measured 2026-12-20) after `activate` had
/// already opened an empty window -- and `.status()` threw the failure
/// away. The person got a blank Terminal and nothing else.
#[tauri::command]
async fn sign_in_agent(name: String) -> Result<SignInStarted, String> {
    // A tool name, not a command line. Anything else is refused.
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || name.len() > 24 {
        return Err("that is not a tool name".to_string());
    }
    let engine = engine()?;
    // Ask the engine which binary this agent runs and how it signs in, so
    // a rename upstream cannot leave us launching something that no longer
    // exists.
    let listed = silent_cmd(&engine)
        .args(["ai", "--json"])
        .output()
        .map_err(|err| format!("could not run the Krate engine: {err}"))?;
    let rows: serde_json::Value =
        serde_json::from_slice(&listed.stdout).map_err(|err| err.to_string())?;
    let row = rows
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["name"] == serde_json::json!(name))
        })
        .cloned()
        .ok_or_else(|| "Krate does not know that tool".to_string())?;
    let plan = SignInPlan::from_row(&name, &row)?;
    if plan.browser {
        start_browser_sign_in(&name, &plan.argv)?;
    } else {
        open_terminal_sign_in(&name, &plan)?;
    }
    Ok(SignInStarted {
        kind: if plan.browser { "browser" } else { "terminal" }.to_string(),
        command: plan.command,
    })
}

/// Run a browser sign-in with no window, keeping what it prints.
fn start_browser_sign_in(name: &str, argv: &[String]) -> Result<(), String> {
    stop_sign_in(name);
    let mut cmd = silent_cmd(&argv[0]);
    cmd.args(&argv[1..]);
    engine_env(&mut cmd);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("could not start `{}`: {err}", argv.join(" ")))?;
    let output = std::sync::Arc::new(Mutex::new(String::new()));
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    ];
    for pipe in pipes.into_iter().flatten() {
        let output = output.clone();
        std::thread::spawn(move || {
            let mut pipe = pipe;
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut out) = output.lock() {
                    // A sign-in prints a few lines; a runaway tool is capped.
                    if out.len() < 64 * 1024 {
                        out.push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                }
            }
        });
    }
    let stdin = child.stdin.take();
    if let Ok(mut jobs) = sign_in_jobs().lock() {
        jobs.insert(
            name.to_string(),
            SignInJob {
                child,
                _stdin: stdin,
                output,
                started: std::time::Instant::now(),
                opened_url: false,
            },
        );
    }
    Ok(())
}

/// Stop a background sign-in, if one is running for `name`.
fn stop_sign_in(name: &str) {
    if let Ok(mut jobs) = sign_in_jobs().lock() {
        if let Some(mut job) = jobs.remove(name) {
            let _ = job.child.kill();
            let _ = job.child.wait();
        }
    }
}

/// The first https link in what a tool printed, without the punctuation
/// a sentence puts after it.
fn first_https_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .filter_map(|word| word.find("https://").map(|at| &word[at..]))
        .map(|url| url.trim_end_matches(|c: char| ").,;'\"<>]".contains(c)))
        .find(|url| url.len() > "https://".len())
        .map(str::to_string)
}

/// Whether the tool said it could not open the browser itself, so Krate
/// should open the link it printed. A tool that did open one ("If the
/// browser didn't open, visit: ...") is left alone: a second tab of the
/// same sign-in only confuses.
fn says_browser_did_not_open(text: &str) -> bool {
    let low = text.to_lowercase();
    low.contains("browser")
        && [
            "could not open",
            "couldn't open",
            "failed to open",
            "unable to open",
            "cannot open",
        ]
        .iter()
        .any(|phrase| low.contains(phrase))
}

/// The last few lines a tool printed, for the row to show in its own words.
fn tail_lines(text: &str, keep: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(keep)..].join("\n")
}

/// Where the background sign-in for `name` has got to. Once it reports
/// finished, it is forgotten.
#[tauri::command]
async fn sign_in_progress(name: String) -> Result<SignInProgress, String> {
    let mut jobs = sign_in_jobs()
        .lock()
        .map_err(|_| "the sign-in could not be read".to_string())?;
    let Some(job) = jobs.get_mut(&name) else {
        return Err("no sign-in is running for that tool".to_string());
    };
    let said = job.output.lock().map(|o| o.clone()).unwrap_or_default();
    let url = first_https_url(&said);
    if let Some(link) = &url {
        if !job.opened_url && says_browser_did_not_open(&said) {
            job.opened_url = open_url(link).is_ok();
        }
    }
    let finished = match job.child.try_wait() {
        Ok(Some(status)) => Some(status.success()),
        Ok(None) if job.started.elapsed() > SIGN_IN_PATIENCE => {
            let _ = job.child.kill();
            let _ = job.child.wait();
            jobs.remove(&name);
            return Ok(SignInProgress {
                running: false,
                ok: false,
                url,
                said: "Nobody finished the sign-in for ten minutes, so Krate stopped \
                       waiting. Press Sign in to start again."
                    .to_string(),
            });
        }
        Ok(None) => None,
        Err(err) => return Err(format!("the sign-in could not be checked: {err}")),
    };
    if finished.is_some() {
        // The readers may still hold the last bytes; give them a moment.
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    let said = job.output.lock().map(|o| o.clone()).unwrap_or(said);
    if finished.is_some() {
        jobs.remove(&name);
    }
    Ok(SignInProgress {
        running: finished.is_none(),
        ok: finished.unwrap_or(false),
        url,
        said: tail_lines(&said, 6),
    })
}

/// Stop a background sign-in the person gave up on.
#[tauri::command]
async fn sign_in_cancel(name: String) -> Result<(), String> {
    stop_sign_in(&name);
    Ok(())
}

/// `arg` quoted for sh: inside single quotes nothing is special, and a
/// single quote itself is closed, escaped and reopened.
#[cfg(not(windows))]
fn sh_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// The PATH Studio's tool children get, as one value for a script.
#[cfg(not(windows))]
fn tool_path_value() -> std::ffi::OsString {
    let mut probe = Command::new("true");
    engine_env(&mut probe);
    probe
        .get_envs()
        .find(|(key, _)| *key == "PATH")
        .and_then(|(_, value)| value.map(|v| v.to_os_string()))
        .unwrap_or_else(|| std::env::var_os("PATH").unwrap_or_default())
}

/// The script a terminal runs to sign in: say what is happening, run the
/// tool's exact command, and keep the window up until the person is done.
#[cfg(not(windows))]
fn sign_in_script(plan: &SignInPlan) -> String {
    let run: Vec<String> = plan.argv.iter().map(|a| sh_quote(a)).collect();
    format!(
        "#!/bin/sh\n\
         export PATH={path}\n\
         printf '%s\\n\\n' {banner}\n\
         {run}\n\
         status=$?\n\
         printf '\\n%s' 'Done. Go back to Krate, then press Return to close this window.'\n\
         read -r _ || :\n\
         exit $status\n",
        path = sh_quote(&tool_path_value().to_string_lossy()),
        banner = sh_quote(&format!("Krate is signing you in: {}", plan.command)),
        run = run.join(" "),
    )
}

/// The batch file a console runs to sign in. cmd has no quoting that holds
/// `"` or `%`, so an argument carrying one is refused rather than escaped.
#[cfg(windows)]
fn sign_in_script(plan: &SignInPlan) -> Result<String, String> {
    if plan.argv.iter().any(|a| a.contains('"') || a.contains('%')) {
        return Err(format!("Run `{}` yourself to sign in.", plan.command));
    }
    let run: Vec<String> = plan.argv.iter().map(|a| format!("\"{a}\"")).collect();
    Ok(format!(
        "@echo off\r\n\
         echo Krate is signing you in: {command}\r\n\
         echo.\r\n\
         call {run}\r\n\
         echo.\r\n\
         echo Done. Go back to Krate. You can close this window.\r\n",
        command = plan
            .command
            .replace(['%', '"', '&', '|', '<', '>', '^'], ""),
        run = run.join(" "),
    ))
}

/// Open a terminal window running the tool's sign-in, in ONE window.
///
/// macOS: a `.command` file opened in Terminal. That goes through Launch
/// Services like a double-click, so it needs no Apple Events permission at
/// all, and a Terminal that was not running opens just this window.
fn open_terminal_sign_in(name: &str, plan: &SignInPlan) -> Result<(), String> {
    let work = studio_dir().join("work");
    let _ = std::fs::create_dir_all(&work);
    let refused = |why: String| {
        format!(
            "{why} Copy the command and run it in a terminal: {}",
            plan.command
        )
    };

    #[cfg(not(windows))]
    let script = {
        let ext = if cfg!(target_os = "macos") {
            "command"
        } else {
            "sh"
        };
        let script = work.join(format!("sign-in-{name}.{ext}"));
        std::fs::write(&script, sign_in_script(plan))
            .map_err(|err| refused(format!("Krate could not write the sign-in script ({err}).")))?;
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        script
    };
    #[cfg(windows)]
    let script = {
        let script = work.join(format!("sign-in-{name}.cmd"));
        std::fs::write(&script, sign_in_script(plan)?)
            .map_err(|err| refused(format!("Krate could not write the sign-in script ({err}).")))?;
        script
    };

    // Tests point this at a stand-in, so no test ever opens a window.
    if let Some(opener) = std::env::var_os("KRATE_STUDIO_TERMINAL") {
        let out = Command::new(opener)
            .arg(&script)
            .output()
            .map_err(|err| refused(format!("The terminal did not open ({err}).")))?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(refused(format!("The terminal did not open ({said}).")));
        }
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("/usr/bin/open")
            .args(["-a", "Terminal"])
            .arg(&script)
            .output()
            .map_err(|err| refused(format!("Terminal did not open ({err}).")))?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            let said = said.trim().lines().next().unwrap_or("no reason given");
            return Err(refused(format!("Terminal did not open ({said}).")));
        }
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "Krate sign-in", "cmd", "/K"])
            .arg(&script);
        cmd.current_dir(&work);
        engine_env(&mut cmd);
        let status = cmd
            .status()
            .map_err(|err| refused(format!("The console did not open ({err}).")))?;
        if !status.success() {
            return Err(refused("The console did not open.".to_string()));
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Whichever terminal this desktop actually has.
        let terms: [(&str, &[&str]); 5] = [
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("konsole", &["-e"]),
            ("xfce4-terminal", &["-x"]),
            ("xterm", &["-e"]),
        ];
        let started = terms.iter().any(|(term, args)| {
            Command::new(term)
                .args(*args)
                .arg(&script)
                .current_dir(&work)
                .spawn()
                .is_ok()
        });
        if !started {
            return Err(refused("No terminal was found.".to_string()));
        }
    }
    let _ = name;
    Ok(())
}

/// Open an https link in the person's browser -- the update banner's door.
#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https links open from here".to_string());
    }
    open_url(&url)
}

#[tauri::command]
fn win_minimize(window: tauri::Window) {
    let _ = window.minimize();
}

#[tauri::command]
fn win_toggle_max(window: tauri::Window) {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
}

#[tauri::command]
fn win_close(window: tauri::Window) {
    let _ = window.close();
}

/// `KRATE_UPDATE_SELFTEST=<log>`: start as this version would, check the
/// feed, and if a newer Krate is out download it, check it and hand off to
/// the installer step exactly as the Update button does -- with no window.
/// The relaunched version runs the same way, finds nothing newer, and stays
/// up a few seconds so the helper sees it alive.
fn update_selftest(version: &str, log: &Path) {
    let say = |line: String| {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
        {
            let _ = writeln!(f, "{} pid={} {line}", version, std::process::id());
        }
    };
    let updates = studio_dir().join("updates");
    updater::note_started(&updates, version);
    say(format!(
        "started from {}",
        std::env::current_exe().unwrap_or_default().display()
    ));
    let failed = updater::take_failed(&updates);
    if let Some((v, why)) = &failed {
        say(format!("an update to {v} did not take: {why}"));
    }
    let latest = krate_http::get(&updater::latest_url())
        .set("User-Agent", "krate-studio")
        .timeout(std::time::Duration::from_secs(15))
        .call()
        .map_err(|e| e.to_string())
        .and_then(|r| {
            r.into_json::<serde_json::Value>()
                .map_err(|e| e.to_string())
        });
    let latest = match latest {
        Ok(v) => v["tag_name"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches('v')
            .to_string(),
        Err(e) => {
            say(format!("could not check: {e}"));
            return;
        }
    };
    if updater::compare_versions(&latest, version) != std::cmp::Ordering::Greater {
        say(format!("up to date (feed says {latest})"));
        std::thread::sleep(std::time::Duration::from_secs(6));
        say("exiting".to_string());
        return;
    }
    // The version that just failed is not tried again by itself; the
    // window offers it again and the person decides.
    if failed.as_ref().is_some_and(|(v, _)| *v == latest) {
        say(format!(
            "{latest} failed last time: not trying again by itself"
        ));
        std::thread::sleep(std::time::Duration::from_secs(6));
        return;
    }
    say(format!("{latest} is newer: downloading"));
    if let Err(e) = install_update_blocking(&latest, &mut |_, _, _| {}) {
        say(format!("download refused: {e}"));
        return;
    }
    match begin_update() {
        Ok(()) => say("handed off to the installer step; quitting".to_string()),
        Err(e) => say(format!("not installed: {e}")),
    }
}

fn main() {
    let _ = STARTED.set(std::time::Instant::now());

    // Step off the filesystem root before anything else runs.
    //
    // A Finder-launched .app inherits cwd `/`. Confirmed with lsof against
    // the running bundle: `krate-stu ... cwd DIR 1,15 736 2 /`. From there
    // any relative path, any library that scans "." , and every child
    // process that does not set its own directory is walking the real root
    // -- and macOS asks the user, in Krate's name, for Downloads and for
    // mounted network volumes. An app that has built nothing yet has no
    // business near either, and the prompt is alarming precisely because it
    // is unjustifiable (K-219, and K-179 before it for the agent's half).
    //
    // Our own directory is always readable and never guarded by TCC.
    // dirs_home() falls back to "." when USERPROFILE/HOME is unset, and at
    // this moment "." IS the filesystem root -- so a naive set_current_dir
    // would resolve back to `/` and quietly undo this. Only move if the
    // directory is real and absolute, and fall back to the OS temp dir,
    // which always is.
    //
    // macOS only. On Linux the AppImage's launcher changes into the bundle
    // and its WebKit finds its helper processes RELATIVE to that directory
    // ("././/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitNetworkProcess"), so
    // moving away made the Linux Studio die at launch: "Failed to spawn
    // child process ... (No such file or directory)" (K-931). Children get
    // their own directory from silent_cmd on every OS anyway.
    #[cfg(target_os = "macos")]
    {
        let home_work = studio_dir().join("work");
        let target = if home_work.is_absolute() {
            home_work
        } else {
            std::env::temp_dir().join("krate-studio")
        };
        if std::fs::create_dir_all(&target).is_ok() {
            let _ = std::env::set_current_dir(&target);
        } else {
            let _ = std::env::set_current_dir(std::env::temp_dir());
        }
    }

    // The organisation's proxy for Studio's own connections (IC-949 N),
    // read off the main thread: it asks the engine, and a window must not
    // wait on that. A request made before it lands follows the system and
    // the environment, which is what it did before there was a policy.
    std::thread::spawn(|| install_org_proxy(&org_policy_json()));

    // Register the file type and the krate:// scheme BEFORE the early
    // returns below, not after.
    //
    // Both of those returns fire when the studio is launched WITH an argument
    // -- a double-clicked .krate, or the sign-in hop coming back. Setup used
    // to run only past them, so on a machine where the studio had only ever
    // been opened that way, nothing was ever registered: no .krate
    // association, no krate:// handler, no PATH entry (K-158). It is
    // idempotent and marker-guarded, so running it on every path costs one
    // file check.
    //
    // SYNCHRONOUS on purpose. The returns below leave `main`, which ends the
    // process -- a background thread would be cut off partway through writing
    // the registry, which is worse than not starting. It is a handful of
    // `reg add` calls and only does anything on the very first run.
    #[cfg(not(target_os = "macos"))]
    first_run_setup();

    // On Windows and Linux a double-clicked .krate arrives as argv, not as a
    // macOS open event. The person asked for their app, not for Krate: hand
    // off to the engine (silently -- no console) and never build a window.
    // The sign-in hop, delivered as an argument: Windows and Linux route
    // custom-scheme URLs through argv. Adopt the identity and leave; the
    // studio the person left open notices through the gate's own re-check.
    #[cfg(not(target_os = "macos"))]
    if let Some(uri) = std::env::args()
        .nth(1)
        .filter(|a| a.starts_with("krate://"))
    {
        // A dashboard's krate://org/ link opens Studio on it; the page
        // takes it when it loads. Every other krate:// link is a sign-in.
        if let Some((what, slug)) = org_link(&uri) {
            let _ = std::fs::create_dir_all(studio_dir());
            let _ = std::fs::write(
                pending_org_link_path(),
                serde_json::json!({ "what": what, "org": slug }).to_string(),
            );
        } else {
            adopt_from_uri(&uri);
            return;
        }
    }

    #[cfg(not(target_os = "macos"))]
    if let Some(path) = std::env::args().nth(1).map(PathBuf::from) {
        if path.extension().and_then(|e| e.to_str()) == Some("krate") && path.is_file() {
            if let Ok(engine) = engine() {
                let _ = silent_cmd(&engine)
                    .current_dir(studio_dir())
                    .arg("launch")
                    .arg(&path)
                    .spawn();
            }
            return;
        }
    }
    // Studio's interface, newer than the one compiled in when Krate has
    // shipped one (IC-998): the last checked bundle on disk serves from the
    // first paint, through Tauri's own asset seam -- same origin, same
    // policy, same commands. Anything wrong leaves the built-in interface.
    let mut context = tauri::generate_context!();
    let version = context.package_info().version.to_string();

    // What earlier updates left: our update images still mounted, old
    // downloads, half downloads (K-1369). Off the main thread: hdiutil can
    // take a moment and the window must not wait on it.
    {
        let updates = studio_dir().join("updates");
        let version = version.clone();
        if std::env::var_os(updater::SELFTEST_ENV).is_some() {
            updater::cleanup_on_launch(&updates, &version);
        } else {
            std::thread::spawn(move || updater::cleanup_on_launch(&updates, &version));
        }
    }
    // A headless update for proving one on a machine someone is using: no
    // window, every step written to the log the variable names.
    if let Some(log) = std::env::var_os(updater::SELFTEST_ENV) {
        update_selftest(&version, Path::new(&log));
        return;
    }

    // Finish the install before the window appears. On a background thread:
    // it touches Launch Services and the filesystem, and none of it should
    // ever delay the first paint. Off macOS this already ran above, before
    // the argv returns; the marker makes the second call a no-op. After the
    // self-test return: a headless check must not register file types or
    // URL handlers for whatever copy it runs from.
    #[cfg(target_os = "macos")]
    std::thread::spawn(first_run_setup);

    live_ui::load_cached(&studio_dir());
    let builtin = context.set_assets(Box::new(live_ui::LiveAssets::empty()));
    context.set_assets(Box::new(live_ui::LiveAssets::new(builtin)));

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(Running::fresh())
        .setup(move |_app| {
            // The update helper waits for this before it deletes the old
            // version (updater.rs); without it, it puts the old one back.
            updater::note_started(&studio_dir().join("updates"), &version);

            // A newer interface from the hub, checked and kept for the next
            // start; the window offers a reload to show it now.
            {
                let handle = _app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(8));
                    if live_ui::fetch_newer(&hub_url(), &studio_dir()) {
                        let _ = handle.emit("ui-update-ready", live_ui::serving_serial());
                    }
                });
            }

            // One title bar, ours. On Windows the native frame stacked a
            // second bar with its own name and buttons above the studio's;
            // remove it and let the in-app bar carry minimize, maximize and
            // close. macOS keeps its overlay traffic lights instead.
            #[cfg(windows)]
            if let Some(win) = _app.get_webview_window("main") {
                let _ = win.set_decorations(false);
            }

            // Never open bigger than the screen.
            //
            // tauri.conf asks for 1240x800 because that is a good size on a
            // large display. On anything smaller the window is created at that
            // size anyway, so its bottom and right run off the desktop: the
            // onboarding heading was cut off at the top edge and the Continue
            // button sat below the taskbar, with no way to reach either. The
            // runtime's app windows learned this (K-167); Studio's own window
            // never did, so the tool that makes the apps was the one window
            // that could not fit.
            //
            // The work area, not the full screen: on Windows that excludes the
            // taskbar, which is the difference between "fits" and "the button
            // is behind the taskbar".
            if let Some(win) = _app.get_webview_window("main") {
                if let Ok(Some(monitor)) = win.current_monitor() {
                    let scale = monitor.scale_factor();
                    let area = monitor.work_area().size.to_logical::<f64>(scale);
                    if let Ok(size) = win.outer_size() {
                        let cur = size.to_logical::<f64>(scale);
                        // A small margin so the window is visibly inside the
                        // desktop rather than flush against two edges.
                        let max_w = (area.width - 40.0).max(640.0);
                        let max_h = (area.height - 40.0).max(480.0);
                        let clamped = cur.width > max_w || cur.height > max_h;
                        if clamped {
                            let _ = win.set_size(tauri::LogicalSize::new(
                                cur.width.min(max_w),
                                cur.height.min(max_h),
                            ));
                            let _ = win.center();
                        }
                        // Say what it decided. A window that opens off-screen
                        // cannot be measured from another session -- window
                        // enumeration is per-desktop -- so the only way to
                        // check this remotely, or from a support report, is
                        // for the window to report its own geometry.
                        studio_debug(&format!(
                            "window: asked {}x{}, work area {}x{} @{}x, clamped={}",
                            cur.width as i32,
                            cur.height as i32,
                            area.width as i32,
                            area.height as i32,
                            scale,
                            clamped
                        ));
                    }
                }
            }
            Ok(())
        })
        // Closing the window mid-build must not SILENTLY do anything.
        //
        // The first version killed the engine tree unconditionally here, which
        // protected against orphaned agents (17 were once found alive after a
        // close) -- but it also meant a person twelve minutes into a
        // fourteen-minute build who closed the window to come back later lost
        // the build and the AI quota it had spent, with no warning. Both
        // failure modes are real; the person decides which one they mean.
        //
        // "Keep building" detaches the engine: the pid leaves the slot so the
        // exit handlers below do not kill it, the engine finishes writing the
        // app on its own, and the session's pending_path adopts it the next
        // time the studio opens. "Stop the build" is the old behavior. A
        // dismissed dialog cancels the close -- nobody loses a build to a
        // reflexive Escape.
        //
        // CloseRequested, not just Destroyed: on macOS closing a window does
        // not quit the app, so a Destroyed-only handler never fired.
        // Destroyed stays as the backstop for a teardown that skipped the
        // question; by then a kept build's pid has already left the slot.
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                let state = window.state::<Running>();
                let live = state
                    .0
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .filter(|pid| pid_alive(*pid));
                let Some(pid) = live else {
                    // Nothing running (or a stale pid): clear and close.
                    if let Ok(mut guard) = state.0.lock() {
                        guard.take();
                    }
                    return;
                };
                let choice = rfd::MessageDialog::new()
                    .set_title("Krate")
                    .set_description(
                        "Your app is still being made.\n\nKeep building in the \
                         background and it will be in your apps the next time \
                         you open Krate.",
                    )
                    .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                        "Keep building".to_string(),
                        "Stop the build".to_string(),
                        "Cancel".to_string(),
                    ))
                    .show();
                match choice {
                    rfd::MessageDialogResult::Custom(label) if label == "Keep building" => {
                        // Detach: out of the slot, so no later handler kills it.
                        if let Ok(mut guard) = state.0.lock() {
                            guard.take();
                        }
                    }
                    rfd::MessageDialogResult::Custom(label) if label == "Stop the build" => {
                        if let Ok(mut guard) = state.0.lock() {
                            guard.take();
                        }
                        kill_tree(pid);
                    }
                    // Cancel, Escape, or a closed dialog: stay open, keep building.
                    _ => api.prevent_close(),
                }
            }
            tauri::WindowEvent::Destroyed => {
                let state = window.state::<Running>();
                let pid = state.0.lock().ok().and_then(|mut g| g.take());
                if let Some(pid) = pid {
                    kill_tree(pid);
                }
                ide::stop_all();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            agents,
            app_contents,
            create_app,
            pick_source_folder,
            port_plan,
            port_app,
            revise_app,
            stop_build,
            build_alive,
            open_app,
            plan_request,
            diagnose_app,
            report_collect,
            report_send,
            publish,
            publish_declaration,
            app_versions,
            app_make_current,
            org_targets,
            org_apps,
            org_app_open,
            send_to_org,
            org_sync,
            org_setup,
            take_org_link,
            make_card,
            make_wrap,
            share_file,
            reveal,
            failed_log,
            settings_get,
            dbg_log,
            settings_set,
            onboarded_get,
            onboarded_set,
            plan_makes,
            plan_count_make,
            make_for_me,
            agent_session_tag,
            latest_release,
            billing_info,
            billing_checkout,
            me_info,
            sign_ins,
            sign_in_remove,
            support_new,
            support_list,
            support_reply,
            inbox_list,
            inbox_read,
            inbox_answer,
            sessions_list,
            sessions_pull,
            session_save,
            session_shot,
            session_delete,
            account_status,
            usage_get,
            usage_set,
            account_login,
            account_logout,
            app_info,
            app_icon,
            icon_remake,
            icon_use,
            icon_clear,
            login_browser,
            login_email,
            open_krate,
            install_agent,
            cloud_apps,
            cloud_run,
            pick_files,
            stash_pasted_text,
            pick_image,
            read_image,
            pick_folder,
            autorun,
            build_progress,
            studio_version,
            engine_status,
            open_external,
            sign_in_agent,
            sign_in_progress,
            sign_in_cancel,
            refresh_agents,
            session_source_dir,
            api_keys,
            api_key_set,
            api_key_forget,
            terminal_status,
            #[cfg(target_os = "macos")]
            link_terminal_tool,
            install_update,
            restart_for_update,
            update_outcome,
            win_minimize,
            win_toggle_max,
            win_close,
            ide::ide_projects,
            ide::ide_new,
            ide::ide_open_folder,
            ide::ide_tree,
            ide::ide_read,
            ide::ide_write,
            ide::ide_build,
            ide::ide_devices,
            ide::ide_asks,
            ide::ide_checks,
            ide::ide_hw_run,
            ide::ide_hw_stop,
            ide::ide_hw_jobs,
            ide::ide_serial_send,
            ide::ide_editors,
            ide::ide_open_in,
            ide::ide_pack,
            ide::ide_run,
            ide::ide_ask,
            ide::ide_apply,
            ide::ide_sdk,
            ide::ide_rename,
            ide::ide_explain,
            ide::ide_resolve,
            ide::ide_delete,
            ide::ide_stop
        ])
        .build(context)
        .expect("the studio window could not start")
        .run(|app, event| {
            // The window starts hidden and shows only if no document claims
            // the launch within the first moment. Finder delivers an opened
            // file as an event right after startup, so a double-clicked
            // .krate cold-starting the studio hands off to the app and exits
            // without a studio window ever appearing -- the person asked for
            // their app, not for Krate. Opening Krate itself: nothing claims
            // the grace, and the window shows.
            if matches!(event, tauri::RunEvent::Ready) {
                let handle = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    if !DOC_CLAIMED.load(std::sync::atomic::Ordering::SeqCst) {
                        show_main_window(&handle);
                    }
                });
            }

            // A .krate opened through the studio.
            //
            // The bundle declares the type, so Finder can route a file here --
            // and without this it would arrive and nothing would happen. Run
            // it through the engine, which applies the same permission wall it
            // applies everywhere else.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                for url in urls {
                    // The browser sign-in lands here: krate://signed-in with
                    // the identity in the fragment (fragments never appear in
                    // request logs). Hand it to the engine over STDIN -- a
                    // token on argv would be readable by every process via ps
                    // -- then tell the gate, on the same channel the device
                    // flow uses, so the window flips without a restart.
                    if url.scheme() == "krate" {
                        DOC_CLAIMED.store(true, std::sync::atomic::Ordering::SeqCst);
                        show_main_window(app);
                        // The dashboard's krate://org/ links (IC-958), before
                        // the sign-in hand-off every other krate:// link is.
                        if let Some((what, slug)) = org_link(url.as_str()) {
                            let _ = app
                                .emit("org-link", serde_json::json!({ "what": what, "org": slug }));
                            continue;
                        }
                        // A hand-off that is refused (a nonce this Studio did
                        // not start or that expired) or that the engine could
                        // not store says so: the window is waiting on it, and
                        // silence left it on "Finish in your browser" (K-971).
                        let step = if adopt_from_uri(url.as_str()) {
                            "adopted"
                        } else {
                            "handoff-failed"
                        };
                        let _ = app.emit("login-step", serde_json::json!({ "step": step }));
                        continue;
                    }
                    if let Ok(path) = url.to_file_path() {
                        if path.extension().and_then(|e| e.to_str()) == Some("krate") {
                            if let Ok(engine) = engine() {
                                // `launch`: wraps the app under ~/.krate and
                                // opens it through LaunchServices. A bare
                                // spawn -- run OR open-app -- has no
                                // activation, so the consent window and the
                                // app window were created and never shown
                                // (K-110): double-click "did nothing".
                                let handed = silent_cmd(&engine)
                                    .current_dir(studio_dir())
                                    .arg("launch")
                                    .arg(&path)
                                    .spawn()
                                    .is_ok();
                                DOC_CLAIMED.store(true, std::sync::atomic::Ordering::SeqCst);
                                // Cold-started by the double-click: the app is
                                // on its way and the studio was never wanted.
                                //
                                // Time-based, not order-based: on a slow first
                                // launch Finder's event can arrive AFTER the
                                // show-window grace fired, so "was the window
                                // shown" answers wrong. Within the first
                                // moments of the process's life a document
                                // open IS the reason we exist; hand off and
                                // leave. A studio that has been open longer is
                                // someone working -- it stays.
                                let cold = STARTED
                                    .get()
                                    .map(|t| t.elapsed() < std::time::Duration::from_secs(3))
                                    .unwrap_or(false);
                                if handed && cold {
                                    if let Some(win) = app.get_webview_window("main") {
                                        let _ = win.hide();
                                    }
                                    std::process::exit(0);
                                }
                            }
                        }
                    }
                }
            }

            // Cmd-Q and Dock > Quit close no window, so the window handler
            // above never sees them. Same question, same three answers.
            if let tauri::RunEvent::ExitRequested { api, .. } = &event {
                let state = app.state::<Running>();
                let live = state
                    .0
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .filter(|pid| pid_alive(*pid));
                if let Some(pid) = live {
                    let choice = rfd::MessageDialog::new()
                        .set_title("Krate")
                        .set_description(
                            "Your app is still being made.\n\nKeep building in \
                             the background and it will be in your apps the \
                             next time you open Krate.",
                        )
                        .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                            "Keep building".to_string(),
                            "Stop the build".to_string(),
                            "Cancel".to_string(),
                        ))
                        .show();
                    match choice {
                        rfd::MessageDialogResult::Custom(label) if label == "Keep building" => {
                            if let Ok(mut guard) = state.0.lock() {
                                guard.take();
                            }
                        }
                        rfd::MessageDialogResult::Custom(label) if label == "Stop the build" => {
                            if let Ok(mut guard) = state.0.lock() {
                                guard.take();
                            }
                            kill_tree(pid);
                        }
                        _ => api.prevent_exit(),
                    }
                }
            }
            if matches!(event, tauri::RunEvent::Exit) {
                let state = app.state::<Running>();
                let pid = state.0.lock().ok().and_then(|mut g| g.take());
                if let Some(pid) = pid {
                    kill_tree(pid);
                }
                ide::stop_all();
            }
        });
}

#[cfg(test)]
mod tests {
    /// A failed build keeps one log with both streams in it, the originals
    /// go, and only the newest few are kept (K-962: both were deleted on
    /// every ending, so Details had nothing to show).
    #[test]
    fn a_failed_build_keeps_its_log_and_the_folder_stays_small() {
        let dir = tempfile::tempdir().expect("dir");
        let logs = dir.path();
        for i in 0..(super::KEPT_FAILED_LOGS as u128 + 3) {
            let out = logs.join(format!("{}-7-out.log", 1_000 + i));
            let err = logs.join(format!("{}-7-err.log", 1_000 + i));
            std::fs::write(&out, format!("writing src/lib.rs {i}\n")).unwrap();
            std::fs::write(&err, "error: the app could not be built\n").unwrap();
            let kept = super::keep_failed_log(logs, &out, &err).expect("kept");
            assert!(
                !out.exists() && !err.exists(),
                "the two stream logs are gone"
            );
            let text = std::fs::read_to_string(&kept).unwrap();
            assert!(text.contains(&format!("writing src/lib.rs {i}")), "{text}");
            assert!(text.contains("error: the app could not be built"), "{text}");
        }
        let kept = super::failed_logs(logs);
        assert_eq!(kept.len(), super::KEPT_FAILED_LOGS);
        let newest = kept
            .last()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert_eq!(
            newest,
            format!("{}-7-failed.log", 1_000 + super::KEPT_FAILED_LOGS + 2)
        );
        // A success leaves nothing.
        let out = logs.join("5000-7-out.log");
        let err = logs.join("5000-7-err.log");
        std::fs::write(&out, "ok").unwrap();
        std::fs::write(&err, "").unwrap();
        super::drop_build_logs(&out, &err);
        assert!(!out.exists() && !err.exists());
    }

    /// A stopped port's closing line reaches the failure card (K-1237): it is
    /// on stdout, and the card is given stderr.
    #[test]
    fn a_blocked_ports_closing_line_is_found_in_its_output() {
        let tail: Vec<String> = [
            "==> comparing with the original on 2 recorded case(s)",
            "",
            "Blocked on primary-task: case `t` printed \"a\" where the original printed \"b\". Workspace: /w",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            super::blocked_port_line(&tail),
            Some("Blocked on primary-task: case `t` printed \"a\" where the original printed \"b\". Workspace: /w")
        );
        let built = vec!["Ported: /a.krate -- it matched. Workspace: /w".to_string()];
        assert_eq!(super::blocked_port_line(&built), None);
        let chat = vec!["Blocked on the weather today".to_string()];
        assert_eq!(
            super::blocked_port_line(&chat),
            None,
            "only the engine's own line"
        );
    }

    /// The Files and Code tabs read a .krate as it is: every entry listed,
    /// source files carried as text, and nothing that is not UTF-8 or is
    /// over the limit passed off as text.
    #[test]
    fn app_contents_lists_every_entry_and_carries_source_as_text() {
        use std::io::Write;
        let path =
            std::env::temp_dir().join(format!("krate-contents-{}.krate", std::process::id()));
        {
            let file = std::fs::File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("manifest.toml", opts).unwrap();
            zip.write_all(b"id = \"x\"\n").unwrap();
            zip.start_file("code.wasm", opts).unwrap();
            zip.write_all(&[0, 97, 115, 109]).unwrap();
            zip.start_file("source/src/lib.rs", opts).unwrap();
            zip.write_all(b"fn main() {}\n").unwrap();
            zip.start_file("source/assets/pic.bin", opts).unwrap();
            zip.write_all(&[0xff, 0xfe, 0x00]).unwrap();
            zip.start_file("source/big.rs", opts).unwrap();
            zip.write_all(&vec![b'a'; (super::CONTENTS_TEXT_LIMIT + 1) as usize])
                .unwrap();
            zip.finish().unwrap();
        }
        let list = super::contents_of(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let get = |n: &str| list.iter().find(|e| e["name"] == n).cloned().unwrap();
        assert_eq!(list.len(), 5, "every entry is listed");
        assert_eq!(get("source/src/lib.rs")["text"], "fn main() {}\n");
        assert_eq!(get("code.wasm")["size"], 4);
        assert!(
            get("code.wasm").get("text").is_none(),
            "only source is sent as text"
        );
        assert!(
            get("source/assets/pic.bin").get("text").is_none(),
            "not UTF-8, not text"
        );
        assert!(
            get("source/big.rs").get("text").is_none(),
            "over the limit, listed only"
        );
        assert!(super::contents_of(std::path::Path::new("/nonexistent/x.krate")).is_err());
    }

    /// K-909: a krate://signed-in hand-off is adopted only when it carries
    /// the nonce of the sign-in this Studio started, and only once.
    #[test]
    fn a_sign_in_hand_off_needs_the_nonce_this_studio_started() {
        let dir = std::env::temp_dir().join(format!("krate-signin-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::remove_file(dir.join(super::PENDING_SIGN_IN));

        // Nothing started: whatever a web page offers is refused.
        assert!(!super::take_sign_in(
            &dir,
            "0123456789abcdef0123456789abcdef"
        ));
        assert!(!super::take_sign_in(&dir, ""));

        let nonce = super::begin_sign_in(&dir);
        assert_eq!(nonce.len(), 32, "128 bits, as hex: {nonce}");
        assert_ne!(
            nonce,
            super::begin_sign_in(&dir),
            "every start gets its own"
        );
        let nonce = super::begin_sign_in(&dir);

        assert!(!super::take_sign_in(&dir, ""), "no nonce, no sign-in");
        assert!(
            !super::take_sign_in(&dir, "ffffffffffffffffffffffffffffffff"),
            "somebody else's"
        );
        assert!(super::take_sign_in(&dir, &nonce), "the one it started");
        assert!(!super::take_sign_in(&dir, &nonce), "and only once");

        // K-971: pressing Sign in twice keeps the first press's tab good.
        let first = super::begin_sign_in(&dir);
        let second = super::begin_sign_in(&dir);
        assert!(
            super::take_sign_in(&dir, &first),
            "the first press still signs in"
        );
        assert!(super::take_sign_in(&dir, &second), "and so does the second");
        // Only the last few are kept.
        let many: Vec<String> = (0..super::PENDING_SIGN_IN_KEEP + 2)
            .map(|_| super::begin_sign_in(&dir))
            .collect();
        assert!(
            !super::take_sign_in(&dir, &many[0]),
            "the oldest beyond the limit is gone"
        );
        assert!(
            super::take_sign_in(&dir, many.last().unwrap()),
            "the newest is kept"
        );

        // A stale start is not a key.
        let old = super::unix_now() - super::PENDING_SIGN_IN_SECS - 5;
        std::fs::write(dir.join(super::PENDING_SIGN_IN), format!("{nonce} {old}")).unwrap();
        assert!(
            !super::take_sign_in(&dir, &nonce),
            "an hour-old start has expired"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// K-900: the build's output is followed from a file, every line of
    /// it, including what arrives just before the engine exits and a last
    /// line with no newline.
    #[cfg(unix)]
    #[test]
    fn a_followed_log_yields_every_line_the_engine_wrote() {
        let dir = std::env::temp_dir().join(format!("krate-follow-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let log = dir.join("out.log");
        let file = std::fs::File::create(&log).expect("log");
        let mut child = std::process::Command::new("sh")
            .args([
                "-c",
                "for i in 1 2 3; do echo line$i; sleep 0.1; done; printf last",
            ])
            .stdout(std::process::Stdio::from(file))
            .spawn()
            .expect("spawn");
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = finished.clone();
        let path = log.clone();
        let reader = std::thread::spawn(move || {
            let mut lines = Vec::new();
            super::follow_lines(&path, &done, |line| lines.push(line));
            lines
        });
        child.wait().expect("wait");
        finished.store(true, std::sync::atomic::Ordering::SeqCst);
        let lines = reader.join().expect("join");
        assert_eq!(lines, vec!["line1", "line2", "line3", "last"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::{
        agent_home_env, copy_dir_shallow, engine_near, first_run_read, first_run_write,
        plan_answer, probe_speaks_plan, slugify, studio_dir_in, write_private_atomic,
    };
    use std::path::{Path, PathBuf};

    /// A count the person did not spend has to be explainable (K-807).
    ///
    /// The free app is bound to the MACHINE as well as the account, because
    /// an account is free to create and an account-only limit is an
    /// invitation to make another email. That stays. What was missing is
    /// that the hub answered with a bare number, so nothing on screen could
    /// tell somebody on a second-hand or shared Mac why their free app was
    /// gone before they made anything.
    ///
    /// The shell's job is only to carry `machine` through without losing
    /// it. Enforcing stays with the hub -- `n` is the wall.
    #[test]
    fn the_shell_carries_the_machines_share_of_the_count() {
        let full = serde_json::json!({ "n": 1, "machine": 1 });
        assert_eq!(
            plan_answer(&full),
            (1, 1),
            "the machine's share travels, or no screen can explain the wall",
        );

        // A person who spent it themselves: the count is theirs, and
        // saying a machine did it would be a lie.
        let own = serde_json::json!({ "n": 1, "machine": 0 });
        assert_eq!(plan_answer(&own), (1, 0));

        // An older hub, which has no such field. Absent reads as zero --
        // nothing to explain -- so the screen says what it always said
        // rather than inventing a reason.
        let old = serde_json::json!({ "n": 2 });
        assert_eq!(
            plan_answer(&old),
            (2, 0),
            "an older hub must not make the client invent an explanation",
        );

        // Junk in either field must not panic or invent a number.
        let junk = serde_json::json!({ "n": "two", "machine": true });
        assert_eq!(plan_answer(&junk), (0, 0));
    }

    /// First-run state follows HOME, so one home gives one answer (K-808).
    ///
    /// It used to live in localStorage, which WebKit keeps under the REAL
    /// ~/Library/WebKit/dev.krate.studio no matter what $HOME says. So
    /// "have I been set up" was recorded in a place the rest of Studio's
    /// state knew nothing about, the two could disagree, and a fresh HOME
    /// did not give a fresh first run: an agent driving Studio as a new
    /// person was silently walked past onboarding it had never seen.
    ///
    /// The rule this holds: a fresh home needs onboarding, marking it done
    /// sticks in THAT home, and a different fresh home is still fresh.
    #[test]
    fn first_run_state_follows_the_home() {
        let one = tempfile::tempdir().expect("home one");
        let two = tempfile::tempdir().expect("home two");
        let dir_one = studio_dir_in(one.path());
        let dir_two = studio_dir_in(two.path());

        assert!(
            !first_run_read(&dir_one),
            "a home with no Krate state has never been onboarded"
        );

        first_run_write(&dir_one, true).expect("mark done");
        assert!(
            first_run_read(&dir_one),
            "the home that was marked done reads as done"
        );

        assert!(
            !first_run_read(&dir_two),
            "a DIFFERENT fresh home is still a first run -- the answer must \
             live under the home, not in a store outside it"
        );

        // And the file is under that home, not somewhere shared.
        assert!(
            dir_one.starts_with(one.path()),
            "state folder must sit under its own home, got {}",
            dir_one.display()
        );
    }

    /// On macOS, Studio must not move HOME for the engine.
    ///
    /// Studio sets CLAUDE_CONFIG_DIR to isolate the agent's history. With
    /// HOME ALSO moved, claude reads its credential from the config dir,
    /// refreshes it somewhere that is not the keychain, and dies on the
    /// first API call with "OAuth session expired and could not be
    /// refreshed". Measured one variable at a time on 2026-09-21: either
    /// alone answers "ok", both together fail. Every Studio build on that
    /// machine failed in about a second while `claude` worked perfectly in
    /// a terminal and Krate's own chip said ready (K-829).
    ///
    /// The engine owns this rule -- `keeps_real_home()` on the provider --
    /// and applies it to the agent it spawns. This test is the other half:
    /// Studio must not override it from outside.
    #[test]
    fn the_engine_keeps_the_real_home_on_macos() {
        let agent_home = PathBuf::from("/tmp/krate-agent-home");
        let real_home = PathBuf::from("/Users/someone");
        let env = agent_home_env(&agent_home, &real_home);
        let home = env.iter().find(|(key, _)| *key == "HOME");
        if cfg!(target_os = "macos") {
            assert!(
                home.is_none(),
                "macOS: HOME must be left alone so claude's keychain \
                 credential still resolves -- found {home:?}"
            );
        } else {
            assert_eq!(
                home.map(|(_, value)| value.as_path()),
                Some(agent_home.as_path()),
                "elsewhere the agent home is the confinement (K-179)"
            );
        }
        // The compiler homes travel either way, or confining the agent
        // costs it its compiler.
        for key in ["CARGO_HOME", "RUSTUP_HOME"] {
            if std::env::var_os(key).is_none() {
                assert!(
                    env.iter().any(|(k, _)| *k == key),
                    "{key} must be pinned to the real home"
                );
            }
        }
    }

    /// Studio's own state is written whole, or not at all, and only the
    /// owner can read it (IC-311).
    ///
    /// Every one of these was a direct write to the final path: a crash or a
    /// full disk mid-write left a truncated file, the next read got invalid
    /// JSON, and the code silently fell back to defaults -- somebody's
    /// settings or a session's history gone with nothing said. And on a
    /// shared machine the files were whatever the umask allowed.
    #[test]
    fn state_files_are_written_whole_and_kept_private() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("settings.json");

        // A previous good file, so the replace case is the one under test.
        write_private_atomic(&path, b"{\"first\":true}").expect("first write");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "{\"first\":true}"
        );

        write_private_atomic(&path, b"{\"second\":true}").expect("second write");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "{\"second\":true}"
        );

        // The staging sibling is renamed, never left behind for the next
        // reader to trip over.
        let litter: Vec<String> = std::fs::read_dir(dir.path())
            .expect("list")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(litter.is_empty(), "staging litter left behind: {litter:?}");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(
                mode & 0o077,
                0,
                "state must not be readable by anyone else on the machine (mode {:o})",
                mode
            );
        }
    }

    /// A write that cannot land reports it instead of leaving a half-file.
    /// The old path returned the io error too, but only after the final file
    /// had already been truncated.
    #[test]
    fn a_failed_write_leaves_the_previous_file_intact() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("settings.json");
        write_private_atomic(&path, b"{\"good\":true}").expect("seed");

        // A directory where the staging file needs to go: the open fails,
        // and the good file must still be the good file.
        let blocked = dir.path().join("sub").join("settings.json");
        assert!(write_private_atomic(&blocked, b"nope").is_err());
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "{\"good\":true}"
        );
    }

    /// The Studio, the engine and the readiness probe must all mean the same
    /// directory by "the agent's home".
    ///
    /// They did not. The Studio used studio_dir()/agent, a third path the
    /// other two had never heard of, so the chip probed one home while the
    /// build ran in another, and a credential the engine seeded could not
    /// help a Studio build. Two shipped fixes looked correct on this machine
    /// and changed nothing for the people waiting (K-190, K-191).
    #[test]
    fn the_studio_and_the_engine_confine_to_the_same_home() {
        let home = super::dirs_home();
        let studio_uses = home.join(".krate").join("agent-home");
        // What crates/cli/src/main.rs::agent_home_for and
        // agent_provider::probe_home both build, spelled out here so a change
        // to either side has to change this test too.
        let engine_uses = home.join(".krate").join("agent-home");
        assert_eq!(
            studio_uses, engine_uses,
            "the Studio must confine to the same home the engine and the \
             probe use, or a credential seeded by one is invisible to the other"
        );
        assert_ne!(
            studio_uses,
            super::studio_dir().join("agent"),
            "studio_dir()/agent was the old third path; nothing may use it"
        );
    }

    /// Every AI's sign-in travels into the confined home, not only Claude's.
    ///
    /// The Studio sets HOME to that directory before the engine runs, so its
    /// seeding is the one that decides whether an agent can authenticate.
    /// While it copied Claude alone, a person signed in to Codex or Grok got
    /// a 401 with "Missing bearer or basic authentication in header" -- the
    /// tool looked, found an empty home, and said so (K-191).
    ///
    /// Shallow: the credential at the top travels, the session history in
    /// the subdirectories does not, because keeping that away from the agent
    /// is the whole point of confining the home.
    /// Each bundler's layout finds the engine it shipped (K-932): the Linux
    /// AppImage keeps it in usr/lib/Krate/bin beside usr/bin/krate-studio.
    #[test]
    fn studio_finds_its_engine_in_every_bundle_layout() {
        let base = std::env::temp_dir().join(format!("krate-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for (exe, engine) in [
            (
                "appimage/usr/bin/krate-studio",
                "appimage/usr/lib/Krate/bin/krate",
            ),
            (
                "mac/Krate.app/Contents/MacOS/krate-studio",
                "mac/Krate.app/Contents/Resources/bin/krate",
            ),
            ("win/Krate/krate-studio.exe", "win/Krate/bin/krate"),
        ] {
            let exe = base.join(exe);
            let engine = base.join(engine);
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::create_dir_all(engine.parent().unwrap()).unwrap();
            std::fs::write(&exe, "").unwrap();
            std::fs::write(&engine, "").unwrap();
            assert_eq!(
                engine_near(&exe, "krate").map(|p| std::fs::canonicalize(p).unwrap()),
                Some(std::fs::canonicalize(&engine).unwrap()),
                "no engine found for {}",
                exe.display()
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_credential_travels_but_the_history_under_it_does_not() {
        let base = std::env::temp_dir().join(format!("krate-seed-{}", std::process::id()));
        let from = base.join(".codex");
        std::fs::create_dir_all(from.join("sessions")).expect("make source");
        std::fs::write(from.join("auth.json"), "{\"token\":\"secret\"}").expect("auth");
        std::fs::write(from.join("config.toml"), "x = 1").expect("config");
        std::fs::write(from.join("sessions").join("yesterday.jsonl"), "private").expect("history");

        let to = base.join("agent-home").join(".codex");
        copy_dir_shallow(&from, &to).expect("copy");

        assert!(
            to.join("auth.json").is_file(),
            "the credential must travel, or the agent cannot authenticate"
        );
        assert!(to.join("config.toml").is_file(), "settings travel too");
        assert!(
            !to.join("sessions").exists(),
            "session history must NOT travel: the confined home exists to keep \
             the person's past work away from the agent"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// Write a runnable stub engine and hand back its path.
    #[cfg(unix)]
    fn stub_engine(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write stub");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("chmod stub");
        path
    }

    /// An app the engine built and then judged not to serve the request
    /// (exit 6, file present) is a result with a verdict; a stop, a real
    /// failure, or a missing file is not. The detail is the engine's own
    /// verdict line and its asked-for/but pairs, nothing else it printed.
    /// An accepted app that may still miss a word of the request carries
    /// the engine's note to the card, and the softer miss is recognised as
    /// a verdict like the old one (2026-11-02).
    #[test]
    fn a_note_and_a_soft_miss_reach_the_card() {
        let accepted: Vec<String> = [
            "==> packing",
            "Created /x/time.krate",
            "  Worth checking: it may be missing input.",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            super::worth_checking(&accepted).as_deref(),
            Some("Worth checking: it may be missing input.")
        );
        let soft: Vec<String> = [
            "Built /x/time.krate, but part of what you asked for may be missing.",
            "",
            "  but       it may be missing: input",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let detail = super::off_request_detail(&soft).expect("a verdict");
        assert!(detail.contains("may be missing: input"), "{detail}");
        assert!(super::worth_checking(&soft).is_none());
    }

    #[test]
    fn an_app_that_built_but_is_not_what_was_asked_is_a_result_with_a_verdict() {
        assert!(super::is_off_request(Some(6), false, true));
        assert!(
            !super::is_off_request(Some(6), true, true),
            "a stop is a stop"
        );
        assert!(
            !super::is_off_request(Some(6), false, false),
            "no file, no result"
        );
        assert!(
            !super::is_off_request(Some(1), false, true),
            "exit 1 is a failure"
        );
        assert!(
            !super::is_off_request(Some(0), false, true),
            "exit 0 is accepted"
        );
        assert!(
            !super::is_off_request(None, false, true),
            "a signal is not a verdict"
        );

        let lines: Vec<String> = [
            "reading what krate can do",
            "==> packing",
            "",
            "Built /x/timer.krate, but it is not what you asked for.",
            "",
            "  asked for: a countdown timer",
            "  but       the app shows a checklist",
            "",
            "  The file is there and it runs. Try again with more detail about",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let detail = super::off_request_detail(&lines).expect("a detail");
        assert!(
            detail.starts_with("Built /x/timer.krate, but it is not what you asked for."),
            "{detail}"
        );
        assert!(
            detail.contains("\nasked for: a countdown timer\n"),
            "{detail}"
        );
        assert!(
            detail.ends_with("but the app shows a checklist"),
            "{detail}"
        );
        assert!(
            !detail.contains("packing"),
            "only the verdict, not the log: {detail}"
        );

        assert_eq!(
            super::off_request_detail(&["Created /x/a.krate".to_string()]),
            None
        );

        let revise: Vec<String> = [
            "The change did not do what you asked, so it was not applied.",
            "",
            "  asked for: a blue button",
            "  but       the button is still red",
            "",
            "  /x/a.krate is unchanged.",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let detail = super::off_request_detail(&revise).expect("a detail");
        assert!(
            detail.starts_with("The change did not do what you asked"),
            "{detail}"
        );
        assert!(!detail.contains("unchanged"), "{detail}");
    }

    /// An app made on the web comes home as a file: the session's URL
    /// result is fetched into the apps folder under the app's own name,
    /// whole or not at all, and the session then points at the file. A
    /// local result, a result not marked web, and a failed fetch all leave
    /// the session as it was.
    #[test]
    fn a_web_made_app_is_fetched_into_the_apps_folder_when_the_session_arrives() {
        let dir = std::env::temp_dir().join(format!("krate-web-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut result = serde_json::json!({
            "path": "https://build.krate.tech/build/0123456789abcdef0123456789abcdef/file",
            "name": "Tip Calculator.krate",
            "size": "27 KB",
            "web": true,
        });
        let fetched = std::cell::Cell::new(0);
        let changed = super::import_web_result(&mut result, &dir, |url| {
            fetched.set(fetched.get() + 1);
            assert!(
                url.ends_with("/file"),
                "the URL is fetched as recorded: {url}"
            );
            Ok(b"PK\x03\x04 pretend bundle".to_vec())
        })
        .expect("import");
        assert!(changed);
        assert_eq!(fetched.get(), 1);
        let path = result["path"].as_str().unwrap().to_string();
        assert!(path.starts_with(dir.to_str().unwrap()), "{path}");
        assert!(
            path.ends_with("Tip-Calculator.krate"),
            "the app's own name, made safe: {path}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"PK\x03\x04 pretend bundle");
        assert_eq!(result["web"], false);
        assert!(result["imported_from"]
            .as_str()
            .unwrap()
            .starts_with("https://"));
        assert!(
            std::fs::read_dir(&dir).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".partial")),
            "no staging litter"
        );

        // Already local: untouched, nothing fetched.
        let mut local =
            serde_json::json!({ "path": "/Users/me/Krate Apps/notes.krate", "web": false });
        let changed =
            super::import_web_result(&mut local, &dir, |_| panic!("must not fetch")).unwrap();
        assert!(!changed);

        // A failed fetch leaves the URL in place, and no file behind.
        let mut broken = serde_json::json!({ "path": "https://build.krate.tech/build/x/file", "name": "Gone.krate", "web": true });
        let err = super::import_web_result(&mut broken, &dir, |_| Err("expired".to_string()))
            .unwrap_err();
        assert!(err.contains("expired"));
        assert_eq!(broken["path"], "https://build.krate.tech/build/x/file");
        assert!(!dir.join("Gone.krate").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Studio driving an engine older than itself says so (K-171); a
    /// dev Studio at 0.1.0 driving a 0.4.0 engine, equal versions, and an
    /// engine whose answer cannot be read, do not raise a word.
    #[test]
    fn an_engine_older_than_the_studio_is_a_lag_and_nothing_else_is() {
        assert_eq!(
            super::parse_engine_version("krate 0.4.0 (debug build -- not what a user runs)\n")
                .as_deref(),
            Some("0.4.0")
        );
        assert_eq!(
            super::parse_engine_version("krate 0.1.28\n").as_deref(),
            Some("0.1.28")
        );
        assert_eq!(
            super::parse_engine_version("krate v0.3.0-rc1").as_deref(),
            Some("0.3.0")
        );
        assert_eq!(super::parse_engine_version("error: unrecognized"), None);
        assert_eq!(super::parse_engine_version(""), None);

        assert!(
            super::engine_lags("0.1.53", "0.1.28"),
            "the PC's shape: the installer left 0.1.28 behind"
        );
        assert!(super::engine_lags("1.0.0", "0.9.9"));
        assert!(
            !super::engine_lags("0.1.0", "0.4.0"),
            "a dev Studio over a newer engine is not a lag"
        );
        assert!(!super::engine_lags("0.4.0", "0.4.0"));
        assert!(
            !super::engine_lags("0.4.0", "0.4.0-rc1"),
            "a suffix is not a lower version"
        );
        assert!(
            !super::engine_lags("0.4.0", "unknown"),
            "an unreadable engine version raises nothing"
        );
        assert!(
            !super::engine_lags("dev", "0.1.0"),
            "an unreadable studio version raises nothing"
        );
    }

    /// The version is read from the engine the way the Studio runs it.
    #[cfg(unix)]
    #[test]
    fn the_engine_version_is_what_the_engine_answers() {
        let dir = std::env::temp_dir().join(format!("krate-engine-version-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let old = stub_engine(
            &dir,
            "old",
            "#!/bin/sh\ncase \"$1\" in\n  --version) echo 'krate 0.1.28' ;;\n  *) exit 2 ;;\nesac\n",
        );
        let mute = stub_engine(&dir, "mute", "#!/bin/sh\nexit 1\n");
        assert_eq!(super::engine_version(&old).as_deref(), Some("0.1.28"));
        assert_eq!(
            super::engine_version(&mute),
            None,
            "a failing engine has no version, and no panic"
        );
        assert_eq!(super::engine_version(&dir.join("does-not-exist")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The stale-engine probe has to answer the question that actually
    /// differed, not the one that was easy to ask.
    ///
    /// K-180 was an engine ten days old driving a current Studio. It
    /// reported the SAME version string as the new one -- Cargo.toml sat
    /// at 0.1.28 through v0.1.58 -- so a version comparison would
    /// have been silent through the very bug it was written for. What
    /// differed was that it had no `plan` subcommand, and clap exits
    /// non-zero for one it does not know.
    #[cfg(unix)]
    #[test]
    fn the_probe_asks_what_the_engine_can_do_not_what_it_is_called() {
        let dir = std::env::temp_dir().join(format!("krate-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");

        // Both stubs report the identical version, which is the whole point:
        // only their capability differs.
        let current = stub_engine(
            &dir,
            "current",
            "#!/bin/sh\ncase \"$1\" in\n  plan) exit 0 ;;\n  --version) echo 'krate 0.1.28' ;;\n  *) exit 2 ;;\nesac\n",
        );
        let stale = stub_engine(
            &dir,
            "stale",
            "#!/bin/sh\ncase \"$1\" in\n  --version) echo 'krate 0.1.28' ;;\n  *) echo \"error: unrecognized subcommand '$1'\" >&2; exit 2 ;;\nesac\n",
        );

        // A script written a moment ago can fail to exec with ETXTBSY on
        // Linux when another test thread forks while the write is still
        // open (the child holds the descriptor until its own exec). That is
        // the test harness racing itself, not the probe: ask a few times.
        let current_speaks = (0..10).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            probe_speaks_plan(&current)
        });
        assert!(
            current_speaks,
            "an engine that knows `plan` must be recognised as current"
        );
        assert!(
            !probe_speaks_plan(&stale),
            "an engine with no `plan` subcommand must be caught, even though \
             it reports the same version as the current one"
        );

        // An engine that is not there at all cannot plan either, and must
        // not panic on the way to saying so.
        assert!(
            !probe_speaks_plan(&dir.join("does-not-exist")),
            "a missing engine must answer false rather than panic"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The agent's `~` must never be the person's home. This is the line
    /// between "an AI wrote you an app" and "an app asked for your
    /// Downloads folder" (K-179).
    /// The seeded config must carry no path into the person's folders.
    ///
    /// Blanking `projects` was not enough and a system dialog proved it:
    /// `githubRepoPaths` still listed a folder under ~/Downloads, the agent
    /// stats config paths at startup, and macOS put Krate's name on the
    /// request (K-179).
    #[test]
    fn the_seeded_config_carries_no_path_into_the_persons_folders() {
        let home = Path::new("/Users/someone");
        let mut config = serde_json::json!({
            "hasCompletedOnboarding": true,
            "theme": "dark",
            "projects": { "/Users/someone/Downloads/thing": { "trust": true } },
            "githubRepoPaths": {
                "me/repo": ["/Users/someone/Downloads/Personal_web"],
                "me/other": ["/Users/someone/Projects/fine"]
            },
            "recent": ["/Users/someone/Documents/x", "not-a-path"],
            "nested": { "deep": { "p": "/Users/someone/Desktop/y" } }
        });

        super::strip_personal_paths(&mut config, home);
        let text = serde_json::to_string(&config).expect("serialize");

        assert!(
            !text.contains("/Users/someone"),
            "a path into the person's home survived: {text}"
        );
        // Settings must still be there, or the agent re-onboards every run.
        assert_eq!(config["hasCompletedOnboarding"], serde_json::json!(true));
        assert_eq!(config["theme"], serde_json::json!("dark"));
        assert!(text.contains("not-a-path"), "non-path values must survive");
    }

    /// Confinement applies where it works, and macOS is the exception.
    ///
    /// This asserted `HOME` was ALWAYS the agent home, which stopped being
    /// true when K-829 landed: on macOS, `claude` resolves its credential
    /// through the login keychain, and moving HOME breaks that -- measured
    /// one variable at a time, HOME or CLAUDE_CONFIG_DIR alone answers
    /// "ok", both together fail. So on macOS HOME is deliberately left
    /// alone, and this test contradicted the fix and has been red in main
    /// ever since, with no lane running the studio crate's tests to say so
    /// (K-854).
    ///
    /// Kept rather than deleted: everywhere else the confinement is real
    /// and worth guarding, and the toolchain must resolve from the real
    /// home on every platform or the agent cannot build what it writes.
    #[test]
    fn the_agent_never_inherits_the_persons_home() {
        let agent = Path::new("/Users/someone/.krate/studio/agent");
        let real = Path::new("/Users/someone");
        let env = agent_home_env(agent, real);

        let home = env
            .iter()
            .find(|(key, _)| *key == "HOME")
            .map(|(_, value)| value.clone());
        if cfg!(target_os = "macos") {
            assert!(
                home.is_none(),
                "macOS keeps the real HOME so claude's keychain credential \
                 still resolves (K-829) -- found {home:?}",
            );
        } else {
            assert_eq!(home, Some(PathBuf::from(agent)));
            assert_ne!(home, Some(PathBuf::from(real)));
        }

        // And the toolchain still points at the real one, or the agent
        // cannot build what it writes.
        for (key, value) in &env {
            if *key == "CARGO_HOME" || *key == "RUSTUP_HOME" {
                assert!(
                    value.starts_with(real) && !value.starts_with(agent),
                    "{key} must resolve from the real home, got {}",
                    value.display()
                );
            }
        }
    }

    /// The file carries the app's name, not the sentence that asked for it.
    #[test]
    fn slugs_name_the_app_not_the_asking() {
        assert_eq!(
            slugify("try making a 2d runner game, like olympic in NES"),
            "2d-runner-game"
        );
        assert_eq!(
            slugify("A habit tracker app that saves my streaks"),
            "habit-tracker"
        );
        assert_eq!(
            slugify("please build me a pomodoro timer"),
            "pomodoro-timer"
        );
        assert_eq!(slugify("make"), "my-app");
    }
}

#[cfg(test)]
mod verified_update_tests {
    use super::verified_update;

    fn record(dir: &std::path::Path, file: &str, sha: &str) {
        std::fs::write(
            dir.join("verified.json"),
            format!("{{\"file\": \"{file}\", \"sha256\": \"{sha}\"}}"),
        )
        .expect("write receipt");
    }

    fn sha_of(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    /// IC-866. Activation used to pick whichever file in the staging
    /// directory had the newest modification time, which is a different
    /// question from "which one passed its checksum". A controlled test
    /// showed the two disagreeing: an unrelated newer text file was chosen
    /// over the verified installer.
    #[test]
    fn a_newer_unrelated_file_does_not_displace_the_verified_one() {
        let dir = tempfile::tempdir().expect("dir");
        let installer = b"the real installer bytes";
        std::fs::write(dir.path().join("Krate.dmg"), installer).expect("write");
        record(dir.path(), "Krate.dmg", &sha_of(installer));

        // Something written afterwards, so it is unambiguously newer.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.path().join("zzz-notes.txt"), b"not an installer").expect("write");

        let chosen = verified_update(dir.path()).expect("must resolve");
        assert!(
            chosen.ends_with("Krate.dmg"),
            "chose {chosen:?} instead of the verified installer"
        );
    }

    /// A file that passed at download time can still be replaced afterwards,
    /// so the bytes are hashed again rather than trusted by name.
    #[test]
    fn a_swapped_file_is_refused_even_though_it_is_named_correctly() {
        let dir = tempfile::tempdir().expect("dir");
        let original = b"the real installer bytes";
        std::fs::write(dir.path().join("Krate.dmg"), original).expect("write");
        record(dir.path(), "Krate.dmg", &sha_of(original));

        std::fs::write(dir.path().join("Krate.dmg"), b"something else entirely").expect("swap");

        let err = verified_update(dir.path()).expect_err("must refuse");
        assert!(err.contains("changed"), "unhelpful message: {err}");
    }

    /// The name comes out of a file on disk, so it must not be able to point
    /// somewhere else.
    #[test]
    fn a_recorded_name_cannot_escape_the_staging_directory() {
        let dir = tempfile::tempdir().expect("dir");
        record(dir.path(), "../../Applications/Evil.app", "00");
        assert!(verified_update(dir.path()).is_err());
    }

    /// No download yet is an ordinary state, not a fault.
    #[test]
    fn nothing_downloaded_says_so() {
        let dir = tempfile::tempdir().expect("dir");
        let err = verified_update(dir.path()).expect_err("must refuse");
        assert!(err.contains("nothing has been downloaded"), "{err}");
    }
}
