//! The system's own sandbox around work on somebody else's app (IC-1038).
//!
//! Changing an app another person wrote means an AI reading their words and a
//! compiler running on their code, on this computer. An AI's own limits rest
//! on the AI tool being right about them; these do not. macOS has
//! `sandbox-exec` on every machine, Linux has `bwrap` on most. Windows has
//! neither, and [`available`] says so: what can be done without it is for the
//! caller to decide (`theirs.rs`).
//!
//! Everything is refused that is not named here: the programs a build needs
//! can be read, one private folder can be written, and nothing else of the
//! person's can be opened, their home folder included.
#![cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]

#[cfg(any(target_os = "linux", test))]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Set for everything that runs inside, so nobody tries to build a second
/// sandbox in the first (macOS refuses that).
const INSIDE: &str = "KRATE_INSIDE_WALLS";

/// What the work may touch, besides the system and the build tools.
pub(crate) struct Walls {
    /// The one folder it may change, and read.
    pub(crate) room: PathBuf,
    /// More it may read: the AI tool's own program.
    pub(crate) read: Vec<PathBuf>,
    /// Whether it may reach the internet. This computer's own servers stay
    /// out of reach either way.
    pub(crate) network: bool,
}

/// Whether this process is already inside.
pub(crate) fn inside() -> bool {
    std::env::var_os(INSIDE).is_some_and(|v| v == "1")
}

/// Whether this computer has a sandbox that works. Tried, not assumed: a
/// Linux that forbids it to ordinary users has the program all the same.
pub(crate) fn available() -> bool {
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WORKS.get_or_init(|| {
        if cfg!(not(any(target_os = "macos", target_os = "linux"))) || inside() {
            return false;
        }
        let Ok(room) = tempfile::tempdir() else {
            return false;
        };
        let Ok(room) = room.path().canonicalize() else {
            return false;
        };
        let walls = Walls {
            room: room.clone(),
            read: Vec::new(),
            network: false,
        };
        command(Path::new("/bin/sh"), &room, &walls)
            .args(["-c", "echo in > in && cat in"])
            .stderr(std::process::Stdio::null())
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout == b"in\n")
    })
}

/// `program`, to be run in `cwd` inside `walls`. Its environment starts with
/// what a build and an AI tool need and none of the person's keys; the
/// caller adds the one sign-in the work is allowed to use.
pub(crate) fn command(program: &Path, cwd: &Path, walls: &Walls) -> Command {
    let mut command = around(program, walls);
    command.current_dir(cwd).env_clear();
    for (name, value) in std::env::vars_os() {
        if passes(&name.to_string_lossy()) {
            command.env(name, value);
        }
    }
    // The folders the build tools and the AI tools install in.
    crate::agent_provider::with_tool_path(&mut command);
    let home = walls.room.join("home");
    let tmp = walls.room.join("tmp");
    // Filled once, before anything has run in the room: after that a folder
    // in it may be a link to one that isn't.
    if std::fs::create_dir(&home).is_ok() {
        private_cargo_home(&home);
        let _ = std::fs::create_dir(&tmp);
    }
    command
        .env("HOME", &home)
        .env("TMPDIR", &tmp)
        .env("CARGO_HOME", home.join(".cargo"))
        .env(INSIDE, "1")
        .env("KRATE_NO_USAGE", "1")
        .env("KRATE_NO_ACCOUNT_SYNC", "1");
    // The tools stay the person's, read only; the home above is empty.
    if let Some(dir) = rustup_home() {
        command.env("RUSTUP_HOME", dir);
    }
    command.env("KRATE_TOOLCHAINS_DIR", crate::wasi_sdk::toolchains_dir());
    if let Some(sdk) = sdk_dir() {
        command.env("KRATE_SDK_DIR", sdk);
    }
    // cargo-component is found on PATH, and cargo's own folder moved above.
    if let Some(bin) = cargo_home().map(|home| home.join("bin")) {
        let path = command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .and_then(|(_, path)| path.map(|p| p.to_os_string()))
            .unwrap_or_default();
        let dirs = std::env::split_paths(&path).chain([bin]);
        if let Ok(path) = std::env::join_paths(dirs) {
            command.env("PATH", path);
        }
    }
    command
}

/// A crate cache of the work's own. What it downloads stays in the room, and
/// nothing in it can reach the person's next build. The settings come along
/// (a mirror, a proxy), without any registry's key.
fn private_cargo_home(home: &Path) {
    let own = home.join(".cargo");
    let _ = std::fs::create_dir_all(&own);
    if let Some(mut table) = cargo_settings() {
        without_keys(&mut table);
        if let Ok(text) = toml::to_string(&table) {
            let _ = std::fs::write(own.join("config.toml"), text);
        }
    }
}

fn cargo_settings() -> Option<toml::Table> {
    let home = cargo_home()?;
    ["config.toml", "config"]
        .iter()
        .find_map(|name| std::fs::read_to_string(home.join(name)).ok())
        .and_then(|text| toml::from_str(&text).ok())
}

/// The folders those settings take crates from, where a person keeps their
/// own copy of crates.io.
fn crate_folders() -> Vec<PathBuf> {
    cargo_settings()
        .and_then(|table| table.get("source")?.as_table().cloned())
        .into_iter()
        .flat_map(|sources| sources.into_iter().map(|(_, source)| source))
        .flat_map(|source| {
            ["directory", "local-registry"].map(|key| Some(source.get(key)?.as_str()?.to_string()))
        })
        .flatten()
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .collect()
}

fn without_keys(table: &mut toml::Table) {
    table.retain(|name, _| name != "env" && !crate::looks_like_a_secret(name));
    for (_, value) in table.iter_mut() {
        if let Some(inner) = value.as_table_mut() {
            without_keys(inner);
        }
    }
}

/// The SDK an app is built against here.
pub(crate) fn sdk_dir() -> Option<PathBuf> {
    named("KRATE_SDK_ROOT").or_else(|| crate::sdk::ensure_materialized().ok())
}

/// The names a process inside starts with. A list of what is needed, so a
/// secret under a name nobody thought of stays out.
fn passes(name: &str) -> bool {
    if crate::looks_like_a_secret(name) {
        return false;
    }
    const NAMES: &[&str] = &[
        "PATH",
        "LANG",
        "TERM",
        "USER",
        "LOGNAME",
        "SHELL",
        "TZ",
        "CARGO_NET_OFFLINE",
        "CARGO_BUILD_JOBS",
        "RUSTUP_TOOLCHAIN",
        "SDKROOT",
        "DEVELOPER_DIR",
        "WASI_SDK",
        "WASI_SDK_PATH",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "NODE_EXTRA_CA_CERTS",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_MODEL",
        "OPENAI_BASE_URL",
    ];
    NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
        || name.starts_with("LC_")
        || name.starts_with("KRATE_")
}

pub(crate) fn cargo_home() -> Option<PathBuf> {
    named("CARGO_HOME").or_else(|| crate::home_dir().map(|home| home.join(".cargo")))
}

fn rustup_home() -> Option<PathBuf> {
    named("RUSTUP_HOME").or_else(|| crate::home_dir().map(|home| home.join(".rustup")))
}

fn named(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Everything readable: the system, the build tools, Krate and its SDK.
fn readable(walls: &Walls) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = system_paths().iter().map(PathBuf::from).collect();
    if let Some(home) = rustup_home() {
        out.push(home.join("toolchains"));
        out.push(home.join("settings.toml"));
    }
    if let Some(home) = cargo_home() {
        out.push(home.join("bin"));
    }
    out.push(crate::wasi_sdk::toolchains_dir());
    for name in ["WASI_SDK_PATH", "WASI_SDK"] {
        out.extend(named(name));
    }
    out.extend(sdk_dir());
    out.extend(crate_folders());
    if let Ok(exe) = std::env::current_exe() {
        out.extend(program_paths(&exe));
        // Beside it: the build tool a release ships. The folder itself may
        // be Downloads, so the folder is not opened up.
        out.push(exe.with_file_name(format!("cargo-component{}", std::env::consts::EXE_SUFFIX)));
    }
    // The tools a build starts, wherever this person's are. PATH may name a
    // folder of theirs that is none of the above, and then nothing here could
    // be built (0.6.5's own Linux check).
    for tool in ["cargo-component", "cargo", "rustc", "rustup"] {
        if let Some(program) = crate::resolve_tool(tool) {
            out.extend(program_paths(&program));
        }
    }
    out.extend(walls.read.iter().cloned());
    out
}

/// What has to be readable for `program` to start: the file, where it points,
/// and the package or app it is part of.
pub(crate) fn program_paths(program: &Path) -> Vec<PathBuf> {
    let mut out = vec![program.to_path_buf()];
    let real = program
        .canonicalize()
        .unwrap_or_else(|_| program.to_path_buf());
    let part_of = real.ancestors().find(|dir| {
        dir.extension().is_some_and(|e| e == "app")
            || dir.parent().is_some_and(|up| {
                up.ends_with("node_modules")
                    || (up.parent().is_some_and(|top| top.ends_with("node_modules"))
                        && up
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('@')))
            }) && !dir
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('@'))
    });
    out.push(part_of.map(Path::to_path_buf).unwrap_or(real));
    out
}

#[cfg(not(target_os = "linux"))]
fn system_paths() -> &'static [&'static str] {
    &[
        "/usr",
        "/bin",
        "/sbin",
        "/System",
        "/Library/Apple",
        "/Library/Developer",
        "/Library/Frameworks",
        "/Library/Keychains",
        // Whether Xcode's licence was agreed to: the linker won't run without.
        "/Library/Preferences/com.apple.dt.Xcode.plist",
        // Where an organisation's rules for this Mac are.
        "/Library/Managed Preferences",
        "/Library/Application Support/Krate",
        "/Applications/Xcode.app",
        "/opt/homebrew/bin",
        "/opt/homebrew/lib",
        "/opt/homebrew/opt",
        "/opt/homebrew/share",
        "/opt/homebrew/Cellar",
        "/private/etc",
        "/private/var/db/dyld",
        "/private/var/db/timezone",
        "/private/var/db/xcode_select_link",
        "/private/var/select",
        "/dev",
    ]
}

#[cfg(target_os = "linux")]
fn system_paths() -> &'static [&'static str] {
    &[
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib32",
        "/lib64",
        "/opt",
        "/etc",
        "/nix/store",
        "/run/systemd/resolve",
        "/sys/devices/system/cpu",
    ]
}

#[cfg(target_os = "macos")]
fn around(program: &Path, walls: &Walls) -> Command {
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.arg("-p").arg(profile(walls)).arg(program);
    command
}

/// The macOS profile. Paths go in as quoted strings with `"` and `\`
/// escaped, each also as its canonical form: `/tmp` is a link there.
#[cfg(target_os = "macos")]
fn profile(walls: &Walls) -> String {
    let quoted = |path: &Path| {
        let text = path.to_string_lossy();
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    };
    let both = |path: &Path| -> Vec<String> {
        let mut out = vec![quoted(path)];
        if let Ok(real) = path.canonicalize() {
            if real != path {
                out.push(quoted(&real));
            }
        }
        out
    };
    let mut read = String::new();
    for path in readable(walls) {
        for path in both(&path) {
            read.push_str(&format!(" (subpath {path})"));
        }
    }
    let room: String = both(&walls.room)
        .into_iter()
        .map(|path| format!(" (subpath {path})"))
        .collect();
    // `process-info*` is refused by name: `deny default` alone leaves it
    // open, and through it any program here can be asked for its whole
    // environment, the AI's own sign-in included.
    let mut text = format!(
        r#"(version 1)
(deny default)
(allow process-fork process-exec)
(allow signal (target same-sandbox))
(deny process-info*)
(allow process-info* (target self))
(deny mach-priv-task-port appleevent-send lsopen)
(allow sysctl-read
  (sysctl-name-regex #"^hw\.")
  (sysctl-name-regex #"^machdep\.")
  (sysctl-name-regex #"^vm\.")
  (sysctl-name-regex #"^security\.mac\.lockdown_mode_state$")
  (sysctl-name "kern.argmax" "kern.bootargs" "kern.boottime" "kern.hostname"
    "kern.maxfilesperproc" "kern.maxproc" "kern.ngroups" "kern.osproductversion"
    "kern.osrelease" "kern.ostype" "kern.osvariant_status" "kern.osversion"
    "kern.secure_kernel" "kern.usrstack64" "kern.version" "kern.willshutdown"
    "net.routetable.0.0.3.0" "sysctl.name2oid"))
(allow file-read-metadata)
(allow file-read* (literal "/"){read}{room})
(deny file-read* (subpath "/usr/local/var") (subpath "/usr/local/etc"))
(allow file-write*{room})
(allow file-write-data file-ioctl
  (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty") (literal "/dev/dtracehelper"))
(allow ipc-posix-sem)
(allow mach-lookup
  (global-name "com.apple.system.opendirectoryd.libinfo")
  (global-name "com.apple.system.notification_center")
  (global-name "com.apple.system.logger")
  (global-name "com.apple.logd"))
"#
    );
    if walls.network {
        text.push_str(
            r#"(allow system-socket)
(allow network-outbound (remote ip) (literal "/private/var/run/mDNSResponder"))
(deny network-outbound (remote ip "localhost:*"))
(allow mach-lookup
  (global-name "com.apple.trustd.agent")
  (global-name "com.apple.SystemConfiguration.configd")
  (global-name "com.apple.SystemConfiguration.DNSConfiguration"))
"#,
        );
        for port in own_proxy_ports() {
            text.push_str(&format!(
                "(allow network-outbound (remote ip \"localhost:{port}\"))\n"
            ));
        }
    }
    text
}

/// The ports on this computer the person's own settings send AI traffic
/// through: a proxy they run. Nothing else here is reachable.
#[cfg(target_os = "macos")]
fn own_proxy_ports() -> Vec<u16> {
    [
        "ANTHROPIC_BASE_URL",
        "OPENAI_BASE_URL",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .iter()
    .filter_map(|name| std::env::var(name).ok())
    .filter_map(|url| local_port(&url))
    .collect()
}

#[cfg(any(target_os = "macos", test))]
fn local_port(url: &str) -> Option<u16> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?']).next()?;
    let (host, port) = host.rsplit_once(':')?;
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
        .then(|| port.parse().ok())
        .flatten()
}

/// `bwrap`: a file system with only the named paths in it, and a process
/// list of its own that ends when the work does.
#[cfg(target_os = "linux")]
fn around(program: &Path, walls: &Walls) -> Command {
    let bwrap = ["/usr/bin/bwrap", "/usr/local/bin/bwrap", "/bin/bwrap"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .unwrap_or("/usr/bin/bwrap");
    let mut command = Command::new(bwrap);
    command.args(bwrap_args(program, walls));
    command
}

#[cfg(any(target_os = "linux", test))]
fn bwrap_args(program: &Path, walls: &Walls) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--die-with-parent",
        "--new-session",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    if !walls.network {
        args.push("--unshare-net".into());
    }
    let mut bind = |how: &str, from: &Path, to: &Path| {
        args.push(how.into());
        args.push(from.into());
        args.push(to.into());
    };
    for path in readable(walls) {
        bind("--ro-bind-try", &path, &path);
        // A program reached through a link needs what the link points at.
        if let Ok(real) = path.canonicalize() {
            if real != path {
                bind("--ro-bind-try", &real, &real);
            }
        }
    }
    bind("--bind", &walls.room, &walls.room);
    args.push("--".into());
    args.push(program.into());
    args
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn around(program: &Path, _walls: &Walls) -> Command {
    Command::new(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_a_build_starts_can_be_read_wherever_they_are() {
        let room = tempfile::tempdir().expect("tempdir");
        let walls = Walls {
            room: room.path().to_path_buf(),
            read: Vec::new(),
            network: false,
        };
        let args = bwrap_args(Path::new("/bin/sh"), &walls);
        let cargo = crate::resolve_tool("cargo").expect("this test was built with cargo");
        for tool in [Some(cargo), crate::resolve_tool("cargo-component")] {
            let Some(tool) = tool else { continue };
            assert!(args.contains(&tool.clone().into()), "{}", tool.display());
        }
    }

    #[test]
    fn no_key_of_the_persons_goes_in() {
        for name in [
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "KRATE_BUILDER_SECRET",
            "DATABASE_URL",
            "SSH_AUTH_SOCK",
            "ANTHROPIC_API_KEY",
        ] {
            assert!(!passes(name), "{name}");
        }
        for name in ["PATH", "LC_ALL", "https_proxy", "KRATE_APP_DIR"] {
            assert!(passes(name), "{name}");
        }
    }

    #[test]
    fn only_a_proxy_on_this_computer_opens_a_port_here() {
        assert_eq!(local_port("http://127.0.0.1:8080/v1"), Some(8080));
        assert_eq!(local_port("localhost:3128"), Some(3128));
        assert_eq!(local_port("https://api.anthropic.com:443"), None);
        assert_eq!(local_port("http://localhost.example.com:80"), None);
        assert_eq!(local_port("http://127.0.0.1"), None);
    }

    #[test]
    fn a_program_brings_its_package_and_not_the_folder_it_lies_in() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let package = root.join("lib/node_modules/@acme/tool");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        let script = package.join("bin/tool.js");
        std::fs::write(&script, "").unwrap();
        assert_eq!(program_paths(&script)[1], package);
        let loose = root.join("krate");
        std::fs::write(&loose, "").unwrap();
        assert_eq!(program_paths(&loose)[1], loose, "Downloads stays shut");
    }

    #[test]
    fn linux_sees_only_what_is_named() {
        let walls = Walls {
            room: PathBuf::from("/tmp/room"),
            read: vec![PathBuf::from("/home/me/.local/bin/claude")],
            network: false,
        };
        let args: Vec<String> = bwrap_args(Path::new("/bin/sh"), &walls)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let joined = args.join(" ");
        assert!(joined.contains("--unshare-net"));
        assert!(joined.contains("--bind /tmp/room /tmp/room"));
        assert_eq!(args.iter().filter(|a| *a == "--bind").count(), 1);
        assert!(joined.ends_with("-- /bin/sh"));
        assert!(!args
            .iter()
            .any(|a| a == "/" || a == "/home" || a == "/home/me"));
    }

    #[test]
    fn cargo_settings_come_along_without_their_keys() {
        let mut table: toml::Table = toml::from_str(
            "[source.crates-io]\nreplace-with = \"mirror\"\n[registries.mirror]\n\
             index = \"https://crates.example.com\"\ntoken = \"abc\"\n[env]\nX = \"1\"\n",
        )
        .unwrap();
        without_keys(&mut table);
        let text = toml::to_string(&table).unwrap();
        assert!(text.contains("replace-with") && text.contains("crates.example.com"));
        assert!(!text.contains("abc") && !text.contains("env"), "{text}");
    }

    /// Another process, for the test below to look at.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn waits_with_a_key() {
        std::thread::sleep(std::time::Duration::from_secs(20));
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn reads_the_key_of_another() {
        let pid: i32 = std::env::var("KRATE_LOOK_AT").unwrap().parse().unwrap();
        let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut text = vec![0u8; 1 << 20];
        let mut size = text.len();
        // SAFETY: the buffer and its size are this function's own.
        let answer = unsafe {
            libc::sysctl(
                name.as_mut_ptr(),
                3,
                text.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        let text = &text[..if answer == 0 { size } else { 0 }];
        let seen = text.windows(9).any(|w| w == b"THE-KEY-1");
        println!("{}", if seen { "SAW IT" } else { "SAW NOTHING" });
    }

    /// A crate that compiles in the room can't ask the system for the AI's
    /// environment, where its sign-in is.
    #[cfg(target_os = "macos")]
    #[test]
    fn inside_the_walls_no_other_process_gives_up_its_keys() {
        if !available() {
            return;
        }
        let me = std::env::current_exe().unwrap();
        let mut other = Command::new(&me)
            .args(["--exact", "walls::tests::waits_with_a_key", "--ignored"])
            .env("SOME_KEY", "THE-KEY-1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let room = dir.path().canonicalize().unwrap();
        let look = |mut command: Command| {
            let out = command
                .args(["--exact", "walls::tests::reads_the_key_of_another"])
                .args(["--ignored", "--nocapture"])
                .env("KRATE_LOOK_AT", other.id().to_string())
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let outside = look(Command::new(&me));
        let walls = Walls {
            room: room.clone(),
            read: Vec::new(),
            network: false,
        };
        let inside = look(command(&me, &room, &walls));
        let _ = other.kill();
        let _ = other.wait();
        assert!(
            outside.contains("SAW IT"),
            "the test looks at nothing: {outside}"
        );
        assert!(inside.contains("SAW NOTHING"), "{inside}");
    }

    /// The real thing, on a computer that has it.
    #[cfg(unix)]
    #[test]
    fn inside_the_walls_only_the_room_can_be_touched() {
        if !available() {
            eprintln!("no sandbox on this computer; nothing to try");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let room = root.join("room");
        std::fs::create_dir_all(&room).unwrap();
        std::fs::write(root.join("secret"), "SECRET-WORDS").unwrap();
        let walls = Walls {
            room: room.clone(),
            read: Vec::new(),
            network: false,
        };
        let run = |script: &str| {
            let out = command(Path::new("/bin/sh"), &room, &walls)
                .args(["-c", script])
                .output()
                .unwrap();
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        };
        assert!(run("echo fine > made; cat made").contains("fine"));
        let secret = root.join("secret");
        let secret = secret.display();
        for script in [
            format!("cat '{secret}'"),
            format!("cp '{secret}' stolen; cat stolen"),
            format!("ln '{secret}' stolen; cat stolen"),
            format!("ln -s '{secret}' linked; cat linked"),
        ] {
            assert!(!run(&script).contains("SECRET-WORDS"), "{script}");
        }
        run(&format!(
            "echo x > '{0}/outside'; echo x > '{secret}'; mv '{secret}' '{0}/gone'",
            root.display()
        ));
        assert!(!root.join("outside").exists(), "wrote outside the room");
        assert!(!room.join("stolen").exists(), "a link to it was made");
        assert_eq!(
            std::fs::read_to_string(root.join("secret")).unwrap(),
            "SECRET-WORDS"
        );
        assert!(!run(&format!("ls '{}'", root.display())).contains("secret\n"));
    }
}
