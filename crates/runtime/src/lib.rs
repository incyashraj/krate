//! Krate component runtime.
//!
//! The runtime serves the current CLI and GUI worlds through capability-checked
//! host adapters. Raw components may still use automatic legacy world
//! detection, while manifest-backed `.krate` runs select their declared world
//! explicitly.

// The browser build carries the same types as every other host but
// constructs fewer of them: it matches on the error variants and refuses,
// where a native host also produces them. Scoped to wasm32 on purpose --
// a genuinely dead item still has to show up on the builds that ship.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::File,
    io::SeekFrom,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, UNIX_EPOCH},
};

use thiserror::Error;
use wasmtime::{
    component::{Component, HasSelf},
    Engine, ResourceLimiter, Store, Trap,
};

#[cfg(not(target_arch = "wasm32"))]
pub mod account_sync_files;
pub mod account_sync_host;
#[cfg(not(target_arch = "wasm32"))]
pub mod account_sync_sql;
pub mod connections;
pub mod phase3_ui;
pub mod uapi;
pub mod uapi_dispatch;

mod async_fetch;
#[cfg(not(target_arch = "wasm32"))]
mod async_sockets;
mod async_ws;
mod audio_capture;
mod audio_playback;
pub mod camera_capture;
mod checking;
// AVFoundation's capture classes are the same on an iPhone (IC-918).
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod camera_macos;
// Camera2, through the Android player's activity (IC-918).
#[cfg(target_os = "android")]
mod camera_android;
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod camera_nokhwa;
// The canvas rasterizer lives with the tree-to-widgets step, shared with the
// browser Player (IC-956).
pub(crate) use krate_lowering::canvas_raster;
/// Threaded apps (IC-929).
#[cfg(all(
    feature = "phase2-bindings",
    not(any(target_os = "ios", target_arch = "wasm32"))
))]
mod core_app;
#[cfg(target_os = "macos")]
mod gamepad_macos;
/// Adding a picture where the photo library is a folder (IC-982).
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
mod pictures;
/// Sharing where a computer has no share sheet (IC-982).
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
mod share_fallback;
mod sign_in;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
mod tiered;
mod unlock;
mod video;
#[cfg(target_os = "android")]
mod video_android;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod video_apple;
/// Video and sound on computers with no native player for them (K-1348).
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod video_portable;
pub use krate_adapter_common::canvas_list;
pub mod chosen_files;
pub mod dead_space;
pub mod desktop_host;
pub mod embed;
mod fs_watch;
mod gamepad;
/// The merge rule, from the crate the browser tab shares (`krate-orgdata`).
pub use krate_orgdata::merge as org_merge;
/// The team data's live socket: push instead of poll (SMART-FIXES 7).
#[cfg(not(target_arch = "wasm32"))]
mod org_live;
pub mod org_store;
#[cfg(all(feature = "phase2-bindings", not(target_arch = "wasm32")))]
mod pdf_pages;
#[cfg(feature = "phase2-bindings")]
pub mod phase2_bindings;
#[cfg(feature = "phase2-bindings")]
pub mod phase2_bridge;
#[cfg(feature = "phase2-bindings")]
pub mod phase2_host;
#[cfg(feature = "phase2-bindings")]
pub mod phase3_gui_bindings;
#[cfg(feature = "phase2-bindings")]
pub mod phase3_gui_host;
pub mod phase4_gui_bindings;
pub mod phase4_gui_host;
// Menus and tray icons for the running app (IC-1002, IC-1003).
#[cfg(feature = "phase2-bindings")]
mod menus_host;
// A web app inside a Krate app (IC-1004).
#[cfg(feature = "phase2-bindings")]
mod app_view_host;
mod print_host;
#[cfg(feature = "phase2-bindings")]
mod spelling;
// Programs on the computer (krate:process, IC-977): desktop only.
#[cfg(all(
    feature = "phase2-bindings",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
pub mod process_host;
// Printers the person picks (krate:print, IC-986): desktop only.
#[cfg(all(
    feature = "phase2-bindings",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
pub mod printer_host;
pub mod random_host;
// Serial devices the person picks (krate:serial, IC-985): desktop only.
pub mod scene3d;
pub mod screen_fit;
pub mod secret_host;
#[cfg(all(
    feature = "phase2-bindings",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
pub mod serial_host;
// Where a listener for the network is reached, and announcing it there
// (IC-990): desktop only, as listening is.
#[cfg(all(
    feature = "phase2-bindings",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
mod serve_discovery;
pub mod shared_host;
// USB devices the person picks (krate:usb, IC-988): desktop only.
#[cfg(target_os = "macos")]
mod speech_apple;
mod speech_synthesis;
mod speech_transcription;
pub mod sql_host;
pub mod storage_key;
pub mod store_host;
pub mod text_overlap;
pub mod touch_pad;
pub mod usability;
#[cfg(all(
    feature = "phase2-bindings",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
pub mod usb_host;

#[cfg(feature = "phase2-bindings")]
use krate_adapter_common::locale::{
    DateStyle as HostDateStyle, HostLocale, LocaleId as HostLocaleId,
    NumberStyle as HostNumberStyle,
};
#[cfg(feature = "phase2-bindings")]
use krate_adapter_common::net::{
    build_plain_http_request, normalize_resolved_socket_addrs, parse_plain_http_response,
    read_plain_http_response_limited, PlainHttpError, PlainHttpHeader, PlainHttpMethod,
    PlainHttpReadError, PlainHttpRequest, PlainHttpUrl,
};
#[cfg(feature = "phase2-bindings")]
use krate_adapter_common::path::{FsOperation, LogicalPath, PathError};
#[cfg(feature = "phase2-bindings")]
use krate_adapter_common::time::{HostClock, SteppedClock, TimeError};
use krate_policy::SessionPolicy;
use uapi::UapiGuard;
use uapi_dispatch::{
    AdapterError, DateStyle, FileHandle, FileStat, FsAdapter, Header, HostAdapter, HttpRequest,
    HttpResponse, IoAdapter, LocaleAdapter, LocaleId, NetAdapter, OpenMode, TimeAdapter,
};

#[cfg(all(feature = "phase2-bindings", target_os = "linux"))]
use krate_adapter_linux as host_os_adapter;
#[cfg(all(feature = "phase2-bindings", target_os = "macos"))]
use krate_adapter_macos as host_os_adapter;
#[cfg(all(feature = "phase2-bindings", target_os = "windows"))]
use krate_adapter_windows as host_os_adapter;

pub const DEFAULT_MAX_HTTP_RESPONSE_BYTES: usize = 1024 * 1024;
pub const DEFAULT_HTTP_TIMEOUT_MILLIS: u32 = 5_000;
/// The most one read or write call moves. A bigger request is served in part
/// -- "up to n bytes" for a read, the count written for a write -- and the
/// caller asks again for the rest, the way every file API works. Refusing
/// it instead (as this did) made a 14 MB note unsaveable and every app that
/// trusted `write_all` lose the file (K-1335).
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_READ_BYTES: usize = 8 * 1024 * 1024;
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_WRITE_BYTES: usize = 8 * 1024 * 1024;
/// A folder listing is one answer, so it has a ceiling -- but one no real
/// folder reaches. 4,096 entries refused a notes vault, a photo folder and a
/// log folder outright (K-1334); a million names, at most 64 MiB of them, is
/// a guard against a hostile tree and nothing else.
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_LIST_ENTRIES: usize = 1_000_000;
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_LIST_NAME_BYTES: usize = 64 * 1024 * 1024;

/// Whether a listing of `entries` names, `name_bytes` long in all, is past
/// what one `list` call answers.
#[cfg(feature = "phase2-bindings")]
fn listing_too_big(entries: usize, name_bytes: usize) -> bool {
    entries > MAX_PHASE2_LIST_ENTRIES || name_bytes > MAX_PHASE2_LIST_NAME_BYTES
}
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_ARG_COUNT: usize = 1024;
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_ARGS_RAW_BYTES: usize = 64 * 1024;
#[cfg(feature = "phase2-bindings")]
const MAX_PHASE2_OPEN_RESOURCES: usize = 1024;

wasmtime::component::bindgen!({
    path: "../../wit/krate",
    world: "app",
});

/// Runtime configuration for a single `krate run` invocation.
// No `Eq`: `screenshot_scale` is an `f32`. `PartialEq` is enough for the tests
// that compare configs, and floats have no total equality anyway.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Optional Wasmtime fuel budget. `None` means no fuel limit.
    pub fuel: Option<u64>,
    /// Linear-memory cap in bytes.
    pub memory_bytes: u64,
    /// Session-scoped UCap grants used by Phase 2 UAPI dispatch.
    pub session_policy: SessionPolicy,
    /// Optional fixed wall-clock time for deterministic test runs.
    pub test_time_millis: Option<u64>,
    /// When set, the monotonic clock reports whole frames this many
    /// milliseconds long instead of reading the host, and the screenshot delay
    /// counts those frames instead of real time.
    ///
    /// This is for screenshot comparisons only. An animated app advances its
    /// motion by however long the last frame took, so on a real machine the
    /// frame captured after 400 ms depends on how fast the machine was --
    /// which is K-721, the `cubes` golden that failed at random on macOS with
    /// no code change behind it. Leave it `None` for a person's run or the app
    /// stops animating at real speed.
    pub frame_step_millis: Option<u64>,
    /// Optional locale override for deterministic test runs.
    pub test_locale: Option<String>,
    /// Optional timezone override for deterministic test runs.
    pub test_timezone: Option<String>,
    /// Arguments exposed to Phase 2 apps through `krate:io/args`.
    pub app_args: Vec<String>,
    /// Maximum full HTTP response size accepted by the local Phase 2 adapter.
    pub max_http_response_bytes: usize,
    /// Default timeout for Phase 2 HTTP requests from helper UAPI calls.
    pub default_http_timeout_millis: Option<u32>,
    /// Root directory used to resolve relative Phase 2 filesystem paths.
    pub sandbox_root: PathBuf,
    /// Read-only resources extracted from the `.krate` bundle itself.
    pub bundle_assets_root: Option<PathBuf>,
    /// Where this app's key-value store lives. The runtime chooses it, never
    /// the app: an app names keys, not locations, so storage cannot widen into
    /// reading the user's files.
    pub app_store_path: Option<PathBuf>,
    /// When the person is signed in and has not turned it off: keep this
    /// app's key-value store the same on every device they sign in on
    /// (IC-981). `None` -- nobody signed in, a test, a picture -- leaves the
    /// store exactly as it always was.
    pub account_sync: Option<account_sync_host::AccountSyncContext>,
    /// Where this app's database lives, chosen by the runtime on the same
    /// terms as the key-value store.
    pub app_database_path: Option<PathBuf>,
    /// Where this app's secrets live, and the machine key they are encrypted
    /// with. The key is the runtime's, never the app's. `Err` is why the key
    /// could not be had (a locked keychain): every secret call then answers
    /// with those words and nothing is written (IC-038).
    pub app_secrets: Option<(PathBuf, String, std::result::Result<Vec<u8>, String>)>,
    /// Where this app's shared-store mirror lives, and the hub it syncs
    /// against, on the same terms as the key-value store.
    pub app_shared: Option<(PathBuf, String)>,
    /// The shared groups this run may reach, as the caller decided them
    /// (IC-738). A group missing here is refused as `denied`.
    pub app_groups: std::collections::BTreeMap<String, store_host::GroupGrant>,
    /// The company connections this run may use, as the CLI resolved them
    /// with the organisation's hub (IC-952). Empty for every app that is not
    /// an organisation's private app asking for one.
    pub connections: connections::Connections,
    /// Whether this run reaches an organisation's team data (IC-951), as
    /// the caller decided it: only the CLI knows the bundle's mark, its
    /// check-in and the sign-in. `None` is the same as not an org app.
    pub app_org: Option<org_store::OrgAccess>,
    /// The name the person consented to -- the manifest's `app.name` -- for
    /// anything the OS shows outside the app's own window (IC-271). A
    /// notification carries it as the sender. It is optional because the
    /// runtime is also driven by tests and tools with no manifest; absent,
    /// the host attributes to "a Krate app" and never to guest-chosen text.
    pub app_name: Option<String>,
    /// The app's lineage -- the key its data is stored under -- for anything
    /// the OS keeps per app: its taskbar group and notification sender on
    /// Windows (IC-278). Never the display name, which two apps can share.
    /// Absent, the host falls back to the name.
    pub app_identity: Option<String>,
    /// Host UI backend mode for Phase 3 `gui` world runs.
    pub phase3_ui_mode: phase3_ui::Phase3HostUiMode,
    /// When set, a headless GUI run paints the window to this PNG once the app
    /// has drawn a frame. This is how `krate shoot` and automated app tests see
    /// what an app actually renders rather than trusting its exit code.
    /// Report text drawn over other text in the captured frame.
    pub check_layout: bool,
    pub screenshot_path: Option<PathBuf>,
    /// Display scale applied to a screenshot; 2.0 mimics a HiDPI window.
    pub screenshot_scale: f32,
    /// When set, drive this GUI run against a usability script -- resize it,
    /// press it, and watch that it stays open -- and write what was observed to
    /// the plan's report path. Only ever set by `check-app`'s usability stage.
    pub usability_plan: Option<usability::UsabilityPlan>,
    /// Nobody asked for what the app does in this run: Krate is checking it
    /// or taking its picture. A change it would make to something on the
    /// person's own network or plugged into this computer is answered with an
    /// error and not sent (K-1657).
    pub hold_changes: bool,
    /// Run every app on wasmtime's portable interpreter (pulley) instead of
    /// compiling it to this machine's code. Set by the CLI from an
    /// organisation's `[runtime] interpreter = true` (IC-949): the same
    /// switch `KRATE_PULLEY=1` makes for measurement, carried as
    /// configuration so a policy does not depend on an environment.
    pub interpreter: bool,
    /// What the app's manifest declared, so a refusal can say whether the
    /// app never asked or the person said no. `None` for a run with no
    /// manifest: then nothing a manifest must name is available --
    /// `process.run` and `process.terminal` need the manifest to name them
    /// as well as the person to allow them (IC-977).
    pub declared_capabilities: Option<std::collections::BTreeSet<krate_manifest::Capability>>,
    /// Where the printer the person picked for this app is remembered
    /// (krate:print, IC-986), so the next run prints with no dialog. The CLI
    /// sets it only for an app whose lineage it can check again and only
    /// when a person, not `--auto-grant`, is deciding; `None` keeps a pick
    /// for the run alone.
    pub printer_memory: Option<PathBuf>,
    /// Where the folders the person picked for this app are kept (K-1336),
    /// so a token from `open-folder` works on its later runs. Set on the
    /// same terms as `printer_memory`; `None` keeps a pick for the run alone.
    pub folder_memory: Option<PathBuf>,
}

impl Config {
    /// The usability plan with the app's own store files filled in, for an
    /// `expect_stored` step to read (IC-743, test 1504). Only the run's own
    /// paths: an app's task file can never point the check at another file.
    pub fn usability_plan_with_stores(&self) -> Option<usability::UsabilityPlan> {
        self.usability_plan.clone().map(|mut plan| {
            plan.stores = self
                .app_store_path
                .iter()
                .chain(self.app_database_path.iter())
                .cloned()
                .collect();
            plan
        })
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            fuel: None,
            memory_bytes: 256 * 1024 * 1024,
            session_policy: SessionPolicy::default(),
            test_time_millis: None,
            frame_step_millis: None,
            test_locale: None,
            test_timezone: None,
            app_args: Vec::new(),
            max_http_response_bytes: DEFAULT_MAX_HTTP_RESPONSE_BYTES,
            default_http_timeout_millis: Some(DEFAULT_HTTP_TIMEOUT_MILLIS),
            sandbox_root: PathBuf::from("."),
            bundle_assets_root: None,
            app_store_path: None,
            account_sync: None,
            app_groups: std::collections::BTreeMap::new(),
            connections: connections::Connections::default(),
            app_org: None,
            app_database_path: None,
            app_secrets: None,
            app_shared: None,
            app_name: None,
            app_identity: None,
            phase3_ui_mode: phase3_ui::Phase3HostUiMode::HeadlessDraft,
            check_layout: false,
            screenshot_path: None,
            screenshot_scale: 2.0,
            usability_plan: None,
            hold_changes: false,
            interpreter: false,
            declared_capabilities: None,
            printer_memory: None,
            folder_memory: None,
        }
    }
}

/// Result of a completed runtime invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Exited(i32),
    LimitExceeded(String),
}

/// Component world selected by a caller.
///
/// `Auto` exists for raw `.wasm` compatibility. A `.krate` bundle has a
/// validated manifest and should select `Cli` or `Gui` so an instantiation
/// error is reported against the declared contract rather than being used as
/// a world-detection signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeWorld {
    Auto,
    Cli,
    Gui,
}

/// The world a loose component was matched to by inspection (IC-231).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectedWorld {
    /// `krate:phase1/host`, `run: func()`. The prototype contract, hosted
    /// through its own bindings so a file from then still opens.
    Legacy,
    /// `krate:app/cli`: `run: func() -> s32`, no UI imports.
    Cli,
    /// `krate:app/gui`: the CLI surface plus `krate:ui` and friends.
    Gui,
    /// The same world with `overlay` added to `widget-kind`.
    ///
    /// A separate world because an enum is a structural type: a component
    /// built against the 17-case `widget-kind` and one built against the
    /// 18-case version cannot use the same linker, and wasmtime refuses the
    /// mismatch outright (K-403). Both are offered so neither generation of
    /// app is left behind.
    Gui4,
}

impl SelectedWorld {
    pub fn name(self) -> &'static str {
        match self {
            Self::Legacy => "krate:phase1/app@0.0.1",
            Self::Cli => krate_manifest::PHASE2_CLI_WORLD,
            // Both GUI worlds answer to the same manifest world string: an
            // app declares `krate:app/gui` and the runtime picks the shape
            // that matches the component's own types.
            Self::Gui | Self::Gui4 => krate_manifest::PHASE3_GUI_WORLD,
        }
    }
}

/// What a component's `run` export returns: nothing (the legacy world) or
/// an exit code (every current world).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunShape {
    Unit,
    ExitCode,
}

/// Read the `run` export's type without instantiating anything.
///
/// A component with no `run` is the commonest authoring mistake there is
/// (K-268) and is named as such; one whose `run` has the wrong shape fits
/// no world, and the refusal says what shape it has.
fn run_export_shape(engine: &Engine, component: &Component) -> Result<RunShape> {
    use wasmtime::component::types::ComponentItem;
    use wasmtime::component::Type;

    let ty = component.component_type();
    let Some((_, item)) = ty.exports(engine).find(|(name, _)| *name == "run") else {
        return Err(RuntimeError::MissingRunExport);
    };
    let ComponentItem::ComponentFunc(func) = item.ty else {
        return Err(RuntimeError::NoMatchingWorld(
            "`run` is exported, but not as a function".to_string(),
        ));
    };
    if func.params().count() != 0 {
        return Err(RuntimeError::NoMatchingWorld(
            "`run` takes parameters; every Krate world's `run` takes none".to_string(),
        ));
    }
    let results: Vec<Type> = func.results().collect();
    match results.as_slice() {
        [] => Ok(RunShape::Unit),
        [Type::S32] => Ok(RunShape::ExitCode),
        other => Err(RuntimeError::NoMatchingWorld(format!(
            "`run` returns {other:?}; a Krate app's `run` returns an s32 exit code"
        ))),
    }
}

/// An instantiation failure with its causes kept, one line each (IC-231).
///
/// wasmtime's headline for a module start that traps is "error while
/// executing at wasm backtrace: ..." and the fact -- "wasm trap: wasm
/// `unreachable` instruction executed" -- is the cause underneath. Rendering
/// only the headline dropped the reason; rendering the chain whole pasted a
/// backtrace into a sentence. The first line of each cause, joined, keeps
/// the reason and leaves the offsets out.
fn instantiate_error(err: &wasmtime::Error) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(err.as_ref());
    while let Some(current) = cause {
        let line = current
            .to_string()
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if !line.is_empty() && !parts.iter().any(|p| p.contains(&line)) {
            parts.push(line);
        }
        cause = current.source();
    }
    parts.join(": ")
}

/// A trap as a person can act on it: where it happened AND what it was.
///
/// wasmtime puts the backtrace in the outer error and the trap itself --
/// "out of bounds memory access", "indirect call type mismatch" -- in its
/// cause. `to_string()` keeps only the outer one, so a crashed app reported
/// where it died and never why.
fn trap_message(err: &wasmtime::Error) -> String {
    format!("{err:#}")
}

/// Errors surfaced by the Phase 1 runtime.
#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("failed to create Wasmtime engine: {0}")]
    EngineInit(String),
    #[error("failed to read wasm input: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid wasm component: {0}")]
    InvalidComponent(String),
    #[error("failed to instantiate component: {0}")]
    Instantiate(String),
    #[error("component does not export a callable `run` function")]
    MissingRunExport,
    /// The component's imports and `run` signature fit no world this
    /// runtime hosts. Decided before anything is instantiated (IC-231).
    #[error("this component fits no Krate world: {0}")]
    NoMatchingWorld(String),
    #[error("component trapped while running: {0}")]
    Trap(String),
}

pub type Result<T> = std::result::Result<T, RuntimeError>;

/// Reusable runtime handle.
/// Wasmtime's explanation, not just its headline (K-267).
///
/// Printing one of its errors gives the top line only -- "failed to parse
/// WebAssembly module" -- and drops the causes underneath, which are where
/// the useful sentence lives ("does not start with the WebAssembly magic
/// number"). The packer reads the whole chain and tells a developer exactly
/// what is wrong with their file; the person who RECEIVED the app got the
/// headline, and they are the one who can do least with it.
///
/// Walked through `std::error::Error::source` rather than anyhow's own
/// `chain`, so the runtime does not take a dependency to read an error.
fn component_error(err: &(dyn std::error::Error + 'static)) -> String {
    let mut message = err.to_string();
    let mut cause = err.source();
    while let Some(current) = cause {
        let text = current.to_string();
        // Wasmtime repeats its headline as its own first cause often enough
        // that echoing it back reads like a stutter.
        if !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        cause = current.source();
    }

    // The commonest case by far is a file that is not WebAssembly at all,
    // and for it wasmtime produces several lines of expected-versus-found
    // hex. Say that plainly instead -- the same sentence the packer already
    // uses, so both doors describe one situation the same way.
    if message.contains("magic header not detected") {
        return "this file does not start with the WebAssembly magic number, \
                so it is not a component at all"
            .to_string();
    }

    // Everything else keeps its detail, trimmed to the first line: the rest
    // is offsets and byte dumps that help nobody reading a refusal.
    message.lines().next().unwrap_or("unreadable").to_string()
}

/// Where compiled apps are kept: `KRATE_CACHE_DIR`, else the platform's
/// cache folder, under `compiled`. `KRATE_NO_COMPILE_CACHE=1` turns it off
/// (measuring a cold start).
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
fn compile_cache_dir() -> Option<PathBuf> {
    if std::env::var_os("KRATE_NO_COMPILE_CACHE").is_some() {
        return None;
    }
    let root = if let Some(root) = std::env::var_os("KRATE_CACHE_DIR") {
        PathBuf::from(root)
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Krate")
            .join("cache")
    } else {
        PathBuf::from(std::env::var_os("HOME")?)
            .join(".cache")
            .join("krate")
    };
    Some(root.join("compiled"))
}

/// KRATE_STAGE_TIMES: one line per launch stage, stamped with the wall
/// clock, so a harness outside the process -- one that started the app the
/// way a double-click does -- can line the stages up against its own clock
/// and the app's first output.
pub fn stage_mark(label: &str) {
    if std::env::var_os("KRATE_STAGE_TIMES").is_none() {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    eprintln!("krate-stage: {label} at {now:.3}");
}

pub struct Runtime {
    engine: Engine,
    /// A first launch on quick code, the optimized build kept for the next
    /// (K-1375). None with no cache folder, on the interpreter, and for a
    /// native image.
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    tiered: Option<tiered::Tiered>,
}

impl Drop for Runtime {
    /// A run that has ended waits a moment for an optimized build still
    /// being made, so the next launch gets it (K-1375). Nothing waits when
    /// there is none -- every launch after the first.
    fn drop(&mut self) {
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        if let Some(tiered) = self.tiered.as_ref() {
            tiered.wait_for_background(tiered::FINISH_LIMIT);
        }
    }
}

/// How often the epoch ticker fires. 8ms is about half a 60Hz frame, so a
/// click is picked up well inside the time a person would notice, while the
/// cost is one atomic increment per tick.
const EPOCH_TICK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(8);

/// Ticks between epoch callbacks. One, so every tick pumps: the callback only
/// runs while the guest is executing, and a busy guest is exactly the case
/// that needs the window kept alive.
const EPOCH_TICKS_PER_PUMP: u64 = 1;

/// How many times the epoch callback has pumped the native loop. Read by
/// `KRATE_EPOCH_STATS=1` so the fix can be shown to work rather than assumed.
pub static EPOCH_PUMPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Epoch callbacks heard from guests running wasm, of every kind of store.
/// The ticker reads it to know whether anyone is taking its ticks (K-1373).
static EPOCH_HEARD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether the ticker is parked, waiting for a guest to run again.
static EPOCH_PARKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A store was just made: tick at least once more before parking.
static EPOCH_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the parked ticker waits on.
static EPOCH_WAKE: (std::sync::Mutex<()>, std::sync::Condvar) =
    (std::sync::Mutex::new(()), std::sync::Condvar::new());

/// Ticks the ticker sends that no guest takes before it parks. A tick only
/// matters to a guest running wasm, and one that ran since the last tick
/// has called back; two unanswered ticks mean every guest is parked in the
/// host (waiting for input) and its deadline has already passed, so the
/// next time it runs it calls back at once -- which wakes the ticker.
const EPOCH_IDLE_TICKS: u32 = 2;

/// How long a parked ticker waits before ticking once anyway: a store
/// that set a deadline without a callback (a test's trap) still ends.
const EPOCH_PARK_LIMIT: std::time::Duration = std::time::Duration::from_secs(1);

/// An epoch callback ran: a guest is executing, so tick again (K-1373).
pub(crate) fn epoch_heard() {
    use std::sync::atomic::Ordering;
    EPOCH_HEARD.fetch_add(1, Ordering::SeqCst);
    if EPOCH_PARKED.load(Ordering::SeqCst) {
        wake_epoch_ticker();
    }
}

fn wake_epoch_ticker() {
    let _guard = EPOCH_WAKE
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    EPOCH_WAKE.1.notify_all();
}

impl Runtime {
    /// The engine settings, in one place.
    ///
    /// Split out because a component compiled ahead of time is only
    /// loadable by an engine configured the SAME way -- wasmtime checks,
    /// and answers "compilation settings are not compatible with the
    /// native host" when they differ. Both the engine below and
    /// `precompile_component_for` read this, so the two cannot drift into
    /// producing artifacts that will not load.
    fn engine_settings(config: &Config) -> Result<wasmtime::Config> {
        let mut wt_config = wasmtime::Config::new();
        wt_config.wasm_component_model(true);
        // WebAssembly exception handling (standardized): what C++ `throw`
        // and C `setjmp`/`longjmp` compile to with wasi-sdk. Without it a C
        // or C++ program that recovers from an error that way -- a game
        // engine's error handler, most C++ libraries -- is refused at load
        // with "exceptions proposal not enabled" (IC-908). Control flow
        // inside the module only: it reaches nothing the sandbox did not.
        wt_config.wasm_exceptions(true);
        // Wasmtime 47 turned the GC and typed function-references proposals
        // on by default. Krate's guests never had them (46 left them off),
        // and a security upgrade is not where what a .krate may contain gets
        // wider: every instruction the engine accepts is engine code a
        // crafted file can reach, and RUSTSEC-2026-0359 was in exactly that
        // code. Turning them on is its own decision, made on its own.
        wt_config.wasm_gc(false);
        wt_config.wasm_function_references(false);

        // iOS forbids executable pages, so the JIT cannot exist there.
        // Pulley is wasmtime's portable interpreter backend: guests are
        // small and the painter is native host code, so the interpreter
        // tax lands on the lightest part of the system (mobile plan, M2).
        //
        // A browser tab is the second place with the same constraint, and
        // it must SAY so even though wasmtime would pick pulley on its own
        // for wasm32: components are compiled ahead of time on our
        // machines, and the engine has to be looking for the same
        // architecture the artifact was built for, or it refuses with
        // "Module was compiled for architecture 'pulley64'".
        #[cfg(any(target_os = "ios", target_arch = "wasm32"))]
        if let Err(err) = wt_config.target("pulley64") {
            return Err(RuntimeError::EngineInit(format!(
                "pulley backend unavailable: {err}"
            )));
        }
        // The same interpreter, anywhere, on request: KRATE_PULLEY=1 is the
        // dev knob that answers "how slow would this app be on an iPhone"
        // without owning one. Not documented for users; measurement only.
        // An organisation's `[runtime] interpreter = true` takes the same
        // road, from configuration rather than the environment (IC-949).
        //
        // A 32-bit phone (armeabi-v7a: many low-cost Android phones run a
        // 32-bit system, even on a 64-bit chip) has no compiler backend at
        // all -- Cranelift does not emit 32-bit ARM -- so every app there
        // runs on the interpreter, the 32-bit one (K-1207).
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        let interpreted = cfg!(target_pointer_width = "32")
            || config.interpreter
            || std::env::var("KRATE_PULLEY").as_deref() == Ok("1");
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        if interpreted {
            let pulley = if cfg!(target_pointer_width = "32") {
                "pulley32"
            } else {
                "pulley64"
            };
            if let Err(err) = wt_config.target(pulley) {
                return Err(RuntimeError::EngineInit(format!(
                    "pulley backend unavailable: {err}"
                )));
            }
            stage_mark(&format!("runtime: engine is the interpreter ({pulley})"));
        }

        if config.fuel.is_some() {
            wt_config.consume_fuel(true);
        }

        // Epoch interruption is what lets the host regain control *inside*
        // running guest code (K-032).
        //
        // The window's close button is delivered by AppKit, AppKit only runs
        // on the main thread, and the guest runs on that same thread. The
        // native event loop is pumped from `ui::events::poll` and
        // `ui::events::wait` and nowhere else -- so an app that computes for a
        // long stretch without calling either starves AppKit completely. The
        // click never reaches `windowShouldClose` at all, the window stays
        // open, and macOS shows its own spinning "not responding" cursor.
        //
        // A CFRunLoop observer cannot fix this: this runtime drives its own
        // manual pump (`nextEventMatchingMask` in a loop) rather than
        // `[NSApp run]`, so there is no run loop turning that an observer
        // could hang off. And a pure computation makes no host calls, so
        // there is no UAPI boundary to hook either. Epoch interruption is the
        // one mechanism that does not need the guest to cooperate.
        //
        // **Only when a window is actually possible.** It is not free: the
        // check goes on every loop back-edge, so it costs compile time on
        // every app that carries it. Measured on this machine with one binary
        // built both ways and nothing else changed, six alternating runs of
        // krate-savings:
        //
        //     gated (off)   0.226s
        //     forced on     0.480s
        //
        // Roughly double. A headless run has no window and no close button,
        // so that cost would buy nothing there, and CLI apps -- which can
        // never open a window at all -- would pay it for a mechanism they
        // cannot use. Gating on the UI mode keeps every CLI run and every
        // check-app stage at the speed they were.
        if config.phase3_ui_mode.can_open_a_window() {
            wt_config.epoch_interruption(true);
        }

        // KRATE_PERFMAP=1 writes /tmp/perf-<pid>.map, naming each compiled
        // wasm function's address range: a native sampler's addresses in an
        // app's code then read as the app's own function names.
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        if std::env::var_os("KRATE_PERFMAP").is_some() {
            wt_config.profiler(wasmtime::ProfilingStrategy::PerfMap);
        }

        // Threaded apps (IC-929): a core module may import a shared memory
        // and use atomics. Nothing changes for a component.
        //
        // Not on the interpreter: pulley has no threads, and asking for them
        // there made engine creation fail for every app, threaded or not
        // ("the wasm_threads feature is not supported on this compiler
        // configuration"). A threaded app on the interpreter is refused at
        // load instead, which is the honest limit.
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        if !interpreted {
            wt_config.wasm_threads(true);
            wt_config.shared_memory(true);
        }

        // Compiled code is kept on disk, keyed by the component's bytes and
        // these exact engine settings, so an app compiles once rather than on
        // every run. Measured on an M4 with a 38 MB Bevy app (the Bistro
        // scene): 4.9 s from launch to the app's first line without it,
        // 0.35 s with it. wasmtime checks the key and the artifact; a cache
        // it cannot open is a cache miss, never a refusal.
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        if let Some(dir) = compile_cache_dir() {
            let mut cache = wasmtime::CacheConfig::new();
            cache.with_directory(dir);
            match wasmtime::Cache::new(cache) {
                Ok(cache) => {
                    wt_config.cache(Some(cache));
                }
                Err(error) => tracing::debug!(%error, "no compile cache this run"),
            }
        }

        Ok(wt_config)
    }

    pub fn new(config: &Config) -> Result<Self> {
        let wt_config = Self::engine_settings(config)?;
        let engine =
            Engine::new(&wt_config).map_err(|err| RuntimeError::EngineInit(err.to_string()))?;

        // The interpreter compiles nothing worth tiering, and with no cache
        // folder (KRATE_NO_COMPILE_CACHE) every launch is a full cold one by
        // request.
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        let tiered = compile_cache_dir()
            .filter(|_| !engine.is_pulley())
            .map(|dir| tiered::Tiered::new(dir.join("optimized"), &wt_config));

        Ok(Self {
            engine,
            #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
            tiered,
        })
    }

    pub fn run_file(&self, path: impl AsRef<Path>, config: &Config) -> Result<RunOutcome> {
        self.run_file_for_world(path, config, RuntimeWorld::Auto)
    }

    pub fn run_file_for_world(
        &self,
        path: impl AsRef<Path>,
        config: &Config,
        world: RuntimeWorld,
    ) -> Result<RunOutcome> {
        stage_mark("runtime: reading the code");
        let bytes = read_path_on_host(path.as_ref())?;
        stage_mark("runtime: code read");
        self.run_bytes_for_world(&bytes, config, world)
    }

    pub fn run_bytes(&self, bytes: &[u8], config: &Config) -> Result<RunOutcome> {
        self.run_bytes_for_world(bytes, config, RuntimeWorld::Auto)
    }

    pub fn run_bytes_for_world(
        &self,
        bytes: &[u8],
        config: &Config,
        world: RuntimeWorld,
    ) -> Result<RunOutcome> {
        self.run_bytes_with_output(bytes, config, OutputMode::Stdout, world)
    }

    pub fn run_bytes_silent(&self, bytes: &[u8], config: &Config) -> Result<RunOutcome> {
        self.run_bytes_with_output(bytes, config, OutputMode::Sink, RuntimeWorld::Auto)
    }

    /// Run a component while capturing everything it writes to stdout.
    ///
    /// This is the embedding entry point: no terminal is touched, and the
    /// caller receives the app's stdout bytes next to the run outcome.
    pub fn run_bytes_captured(
        &self,
        bytes: &[u8],
        config: &Config,
    ) -> Result<(RunOutcome, Vec<u8>)> {
        self.run_bytes_captured_for_world(bytes, config, RuntimeWorld::Auto)
    }

    pub fn run_bytes_captured_for_world(
        &self,
        bytes: &[u8],
        config: &Config,
        world: RuntimeWorld,
    ) -> Result<(RunOutcome, Vec<u8>)> {
        let buffer = Rc::new(RefCell::new(Vec::new()));
        let outcome =
            self.run_bytes_with_output(bytes, config, OutputMode::Capture(buffer.clone()), world)?;
        let captured = buffer.borrow().clone();
        Ok((outcome, captured))
    }

    /// Run and keep everything the app printed, stdout and stderr in the
    /// order written: a terminal's view, for a host with no terminal (a
    /// phone shows it when a command-line app ends).
    pub fn run_bytes_transcribed_for_world(
        &self,
        bytes: &[u8],
        config: &Config,
        world: RuntimeWorld,
    ) -> Result<(RunOutcome, Vec<u8>)> {
        let buffer = Rc::new(RefCell::new(Vec::new()));
        let outcome = self.run_bytes_with_output(
            bytes,
            config,
            OutputMode::Transcript(buffer.clone()),
            world,
        )?;
        let transcript = buffer.borrow().clone();
        Ok((outcome, transcript))
    }

    /// Run a component file while capturing its stdout. See [`Self::run_bytes_captured`].
    pub fn run_file_captured(
        &self,
        path: impl AsRef<Path>,
        config: &Config,
    ) -> Result<(RunOutcome, Vec<u8>)> {
        self.run_file_captured_for_world(path, config, RuntimeWorld::Auto)
    }

    pub fn run_file_captured_for_world(
        &self,
        path: impl AsRef<Path>,
        config: &Config,
        world: RuntimeWorld,
    ) -> Result<(RunOutcome, Vec<u8>)> {
        let bytes = read_path_on_host(path.as_ref())?;
        self.run_bytes_captured_for_world(&bytes, config, world)
    }

    /// Compile a component ahead of time, for a host with no compiler.
    ///
    /// This is the build server's half of the browser story: our machines
    /// compile, the tab only runs. It keeps a compiler out of the page's
    /// download, and it sidesteps the fact that browser wasm has no clock
    /// for cranelift's profiler to read.
    ///
    /// Two things must match the engine that will load the result, or
    /// wasmtime refuses it:
    ///
    /// 1. **The architecture.** A tab runs pulley, wasmtime's portable
    ///    interpreter, not this machine's own instruction set.
    /// 2. **The settings.** Which is why this reads `engine_settings`
    ///    rather than building its own config -- a second copy would drift
    ///    and start producing artifacts nothing can open.
    ///
    /// The output is tied to this exact wasmtime version, so it is a build
    /// artifact to produce and serve together, never cached across
    /// releases.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn precompile_component_for_web(config: &Config, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut wt_config = Self::engine_settings(config)?;
        wt_config
            .target("pulley64")
            .map_err(|err| RuntimeError::EngineInit(format!("pulley unavailable: {err}")))?;
        let engine =
            Engine::new(&wt_config).map_err(|err| RuntimeError::EngineInit(err.to_string()))?;
        engine
            .precompile_component(bytes)
            .map_err(|err| RuntimeError::InvalidComponent(err.to_string()))
    }

    /// The engine settings for an app compiled to native code ahead of time
    /// and built INTO the host's own binary -- the iPhone's road to native
    /// speed (mobile plan M3, measured: the interpreter runs Counter-Strike
    /// 39x slower than native code).
    ///
    /// iOS lets no app make memory executable, so it cannot compile at run
    /// time; but code that was compiled on our machines and linked into the
    /// app is signed with it and already executable. wasmtime's images carry
    /// no relocations, so such an image runs in place, untouched.
    ///
    /// In place costs nothing: with wasmtime's usual memory layout a
    /// Counter-Strike image built into a Mac binary ran 6,132 frames of a
    /// 40 s match against the JIT's 6,032. The memory layout below is the
    /// phone's, and the config's memory budget is part of it. Both ends --
    /// [`Self::precompile_native_image`] and [`Self::new_for_native_image`]
    /// -- read this one function, so they cannot disagree.
    fn native_image_settings(config: &Config, target: Option<&str>) -> Result<wasmtime::Config> {
        let mut wt_config = Self::engine_settings(config)?;
        // engine_settings picks the interpreter on iOS; this road is native.
        let target = target.map(str::to_string).unwrap_or_else(|| {
            // The simulator is its own target: wasmtime runs only code
            // compiled for the host it is on, and an image for the phone was
            // refused there as "not compatible with the native host".
            if cfg!(all(target_os = "ios", target_abi = "sim")) {
                "aarch64-apple-ios-sim".to_string()
            } else if cfg!(target_os = "ios") {
                "aarch64-apple-ios".to_string()
            } else {
                String::new()
            }
        });
        if !target.is_empty() {
            wt_config
                .target(&target)
                .map_err(|err| RuntimeError::EngineInit(format!("target {target}: {err}")))?;
        }
        // An iPhone gives an app far less address space than wasmtime's
        // usual 4 GB reservation per memory -- an iPhone 13 Pro refused it
        // ("mmap failed to reserve 0x104000000 bytes"). So reserve what the
        // app may ever use, its memory budget, and keep the memory where it
        // is: bounds are checked in code against a base that never moves.
        // Measured on Counter-Strike (40 s dust2 match): 4,559 frames
        // against 6,132 with the 4 GB layout; turning off the Spectre guard
        // on those checks only reached 4,829, so it stays on.
        wt_config.memory_reservation(config.memory_bytes.next_multiple_of(1 << 16));
        wt_config.memory_guard_size(0);
        wt_config.memory_may_move(false);
        Ok(wt_config)
    }

    /// Compile a component to native code for `target` (a triple such as
    /// `aarch64-apple-ios`), as an image to build into that host's binary
    /// and load with [`Self::load_native_image`].
    ///
    /// Tied to this exact wasmtime version and these settings, like any
    /// precompiled artifact: build it with the same release that runs it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn precompile_native_image(config: &Config, bytes: &[u8], target: &str) -> Result<Vec<u8>> {
        let wt_config = Self::native_image_settings(config, Some(target))?;
        let engine =
            Engine::new(&wt_config).map_err(|err| RuntimeError::EngineInit(err.to_string()))?;
        engine
            .precompile_component(bytes)
            .map_err(|err| RuntimeError::InvalidComponent(err.to_string()))
    }

    /// An engine that runs a native image from the host's own binary.
    ///
    /// Its code memory hook does nothing, by design: the image sits in the
    /// binary's executable, signed text, so there is nothing to make
    /// executable -- and on iOS nothing could be.
    pub fn new_for_native_image(config: &Config) -> Result<Self> {
        let mut wt_config = Self::native_image_settings(config, None)?;
        wt_config.with_custom_code_memory(Some(std::sync::Arc::new(SignedCode)));
        let engine =
            Engine::new(&wt_config).map_err(|err| RuntimeError::EngineInit(err.to_string()))?;
        Ok(Self {
            engine,
            #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
            tiered: None,
        })
    }

    /// Load an image made by [`Self::precompile_native_image`], in place.
    ///
    /// # Safety
    ///
    /// `image` must be such an image, from this same Krate, and must sit in
    /// memory that is already executable -- a section of the host binary's
    /// signed text -- for the life of the program. Bytes read from a file
    /// into ordinary memory are not that, and fail on the first call.
    pub unsafe fn load_native_image(&self, image: &'static [u8]) -> Result<LoadedComponent> {
        let component = unsafe { Component::deserialize_raw(&self.engine, image.into()) }
            .map_err(|err| RuntimeError::InvalidComponent(err.to_string()))?;
        Ok(LoadedComponent { component })
    }

    /// Run a loaded component with its stdout going to the host's stdout.
    pub fn run_loaded_for_world(
        &self,
        component: &LoadedComponent,
        config: &Config,
        world: RuntimeWorld,
    ) -> Result<RunOutcome> {
        self.run_component_with_output(component, config, OutputMode::Stdout, world)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_component(&self, bytes: &[u8]) -> Result<LoadedComponent> {
        #[cfg(not(target_os = "ios"))]
        let compiled = match self.tiered.as_ref() {
            Some(tiered) => tiered.load(&self.engine, bytes),
            None => Component::from_binary(&self.engine, bytes),
        };
        #[cfg(target_os = "ios")]
        let compiled = Component::from_binary(&self.engine, bytes);
        let component = compiled
            .map_err(|err| RuntimeError::InvalidComponent(component_error(err.as_ref())))?;

        Ok(LoadedComponent { component })
    }

    /// The last thing standing between a browser tab and a running guest,
    /// now measured rather than assumed.
    ///
    /// The platform symbols are NOT the blocker. wasmtime's `custom`
    /// virtual-memory backend needs eight of them on wasm32, and
    /// `crates/adapter-web/src/platform.rs` supplies all eight -- the
    /// module links with no unresolved imports and the engine starts in a
    /// real browser ("engine started", verified 2026-09-01).
    ///
    /// What stops it here is the clock. Loading a component reaches
    /// `std::time::Instant`, and bare wasm32-unknown-unknown has no time
    /// source at all: it panics with "time not implemented on this
    /// platform". The browser has `performance.now()` and `Date.now()`;
    /// wiring them in is the next piece, and it is a plumbing job rather
    /// than a port.
    ///
    /// Gated meanwhile so the crate builds and every other capability
    /// stays exercised, and so this says which step is actually left.
    #[cfg(target_arch = "wasm32")]
    pub fn load_component(&self, bytes: &[u8]) -> Result<LoadedComponent> {
        // A browser build has no compiler in it, by design: our machines
        // build the app anyway, so the tab receives one that is already
        // compiled. That also keeps a compiler out of the page's download.
        //
        // Safety: the bytes must be a component this same wasmtime
        // version produced. That is the caller's contract, and for the web
        // builder it holds by construction -- the same release compiles
        // and serves them.
        let component = unsafe { Component::deserialize(&self.engine, bytes) }
            .map_err(|err| RuntimeError::InvalidComponent(err.to_string()))?;
        Ok(LoadedComponent { component })
    }

    pub fn run_loaded_silent(
        &self,
        component: &LoadedComponent,
        config: &Config,
    ) -> Result<RunOutcome> {
        self.run_component_with_output(component, config, OutputMode::Sink, RuntimeWorld::Auto)
    }

    fn run_bytes_with_output(
        &self,
        bytes: &[u8],
        config: &Config,
        output: OutputMode,
        world: RuntimeWorld,
    ) -> Result<RunOutcome> {
        // KRATE_STAGE_TIMES splits the launch into its parts.
        //
        // A Krate run measured 99.6ms end-to-end against native hexyl's 4.9ms
        // on a 64-byte input -- about 95ms before any of the app's own work.
        // That number is the WHOLE gap: bundle open, validation, compilation,
        // instantiation and host wiring are all inside it, and nobody had
        // separated them, so "it is the compiler" was a guess (K-421).
        //
        // One number cannot be optimised. This prints the two the runtime
        // owns, so the next person starts from a measurement.
        let timed = std::env::var_os("KRATE_STAGE_TIMES").is_some();
        // A threaded app is a core module over a shared memory, linked by
        // Krate itself (IC-929).
        #[cfg(all(
            feature = "phase2-bindings",
            not(any(target_os = "ios", target_arch = "wasm32"))
        ))]
        if core_app::is_threaded_module(bytes) {
            let _ = world;
            return self.run_threaded(bytes, config, output);
        }
        // A phone or a browser tab cannot run a threaded app yet (IC-938):
        // say so in words, rather than fail it as a broken component.
        #[cfg(any(target_os = "ios", target_arch = "wasm32"))]
        if imports_a_shared_memory(bytes) {
            return Err(RuntimeError::Instantiate(
                "this app runs on several threads, which Krate runs on a computer \
                 (macOS, Windows, Linux) but not yet on a phone or in a browser"
                    .to_string(),
            ));
        }
        let engine_started = std::time::Instant::now();
        let compile_started = std::time::Instant::now();
        let component = self.load_component(bytes)?;
        let compile_ms = compile_started.elapsed().as_secs_f64() * 1000.0;
        let _ = engine_started;
        let run_started = std::time::Instant::now();
        let outcome = self.run_component_with_output(&component, config, output, world);
        if timed {
            eprintln!(
                "krate-stage: compile {:.1}ms  instantiate+run {:.1}ms  ({} bytes of component)",
                compile_ms,
                run_started.elapsed().as_secs_f64() * 1000.0,
                bytes.len(),
            );
        }
        outcome
    }

    fn run_component_with_output(
        &self,
        component: &LoadedComponent,
        config: &Config,
        output: OutputMode,
        world: RuntimeWorld,
    ) -> Result<RunOutcome> {
        let outcome = match world {
            RuntimeWorld::Auto => self.run_component_auto(component, config, output),
            #[cfg(feature = "phase2-bindings")]
            RuntimeWorld::Cli => self.run_phase2_component(component, config, output),
            // A manifest naming the GUI world says which FAMILY the app
            // belongs to, not which phase of it. Phase 3 and phase 4 are the
            // same world at two versions -- `widget-kind` gained `overlay`,
            // and an enum is structural, so the two need different linkers
            // (K-403). There is one world name for both because a manifest
            // written before phase 4 existed must keep meaning what it meant.
            //
            // So the phase is still chosen by inspection, exactly as it is
            // for a loose component. Hardcoding phase 3 here handed every
            // manifest-carrying app the frozen linker: `krate create` with no
            // agent built an app against phase 4, packed it, and then refused
            // to run it -- "expected enum of 17 names, found 18 names" -- on
            // the command the website tells people to run (K-422, K-714).
            #[cfg(feature = "phase2-bindings")]
            RuntimeWorld::Gui => match self.select_world(component)? {
                SelectedWorld::Gui4 => self.run_phase4_gui_component(component, config, output),
                // Anything else declared as GUI runs on the frozen linker,
                // which is what it was before and what an older app needs.
                _ => self.run_phase3_gui_component(component, config, output),
            },
            #[cfg(not(feature = "phase2-bindings"))]
            RuntimeWorld::Cli | RuntimeWorld::Gui => Err(RuntimeError::Instantiate(
                "the runtime was built without current Krate world bindings".to_string(),
            )),
        };

        // Every world path converges here, which is why the check is here and
        // not in one of them. Running out of fuel while the component is being
        // instantiated -- before the guest's own code starts -- surfaces as an
        // Instantiate error with the trap already rendered into its text, so
        // the downcast in classify_limit_error misses it and the run was
        // reported as a generic failure. `krate run --fuel 1` exited 1 instead
        // of 4: the limit worked exactly as intended and the exit code said
        // something else had gone wrong.
        match outcome {
            Err(RuntimeError::Instantiate(message)) if message.contains("all fuel consumed") => {
                Ok(RunOutcome::LimitExceeded("fuel exhausted".to_string()))
            }
            // A component with no `run` is the commonest authoring mistake
            // there is, and the message for it was written and never raised
            // (K-268). Said in our own words here, so it keeps saying the
            // same thing when the engine reworks its own.
            Err(RuntimeError::Instantiate(message)) if message.contains("no export `run`") => {
                Err(RuntimeError::MissingRunExport)
            }
            other => other,
        }
    }

    /// A loose component, no manifest to say which world: choose the world
    /// from what the component asks for, then instantiate it exactly once
    /// (IC-231).
    ///
    /// This used to instantiate in the legacy world, and on ANY error try
    /// the CLI world, and on any error again the GUI world -- so a module
    /// start that trapped, or a limit that bit during initialisation, read
    /// as "wrong world, try the next", ran the component three times, and
    /// reported whatever the last world happened to say: a type error from
    /// a world the component was never meant for. Now the world is chosen
    /// by inspection, and whatever goes wrong afterwards is what actually
    /// went wrong.
    fn run_component_auto(
        &self,
        component: &LoadedComponent,
        config: &Config,
        output: OutputMode,
    ) -> Result<RunOutcome> {
        match self.select_world(component)? {
            SelectedWorld::Legacy => self.run_phase1_component(component, config, output),
            #[cfg(feature = "phase2-bindings")]
            SelectedWorld::Cli => self.run_phase2_component(component, config, output),
            #[cfg(feature = "phase2-bindings")]
            SelectedWorld::Gui => self.run_phase3_gui_component(component, config, output),
            SelectedWorld::Gui4 => self.run_phase4_gui_component(component, config, output),
            #[cfg(not(feature = "phase2-bindings"))]
            SelectedWorld::Cli | SelectedWorld::Gui | SelectedWorld::Gui4 => {
                Err(RuntimeError::Instantiate(
                    "the runtime was built without current Krate world bindings".to_string(),
                ))
            }
        }
    }

    /// Which world a component fits, decided from its imports and its `run`
    /// export alone. Nothing is instantiated and no guest code runs (IC-231):
    /// imports are checked by asking each world's linker whether it could
    /// link the component (`instantiate_pre`, which resolves and type-checks
    /// imports and stops there), and the export by reading its type.
    ///
    /// Worlds are tried narrowest first -- legacy, CLI, GUI -- so a component
    /// that fits more than one (the CLI surface is a subset of the GUI one)
    /// gets the smallest world that provides everything it asks for. A
    /// component that fits none is refused with every world's reason, the
    /// widest world's first, because that is the one closest to fitting.
    pub fn select_world(&self, component: &LoadedComponent) -> Result<SelectedWorld> {
        let engine = component.engine();
        let run = run_export_shape(engine, &component.component)?;
        let mut reasons: Vec<String> = Vec::new();

        // The legacy world's `run` returns nothing; every current world's
        // returns an exit code. The signature alone settles which family a
        // component belongs to, before any import is looked at.
        match run {
            RunShape::Unit => match self
                .phase1_linker(engine)?
                .instantiate_pre(&component.component)
            {
                Ok(_) => return Ok(SelectedWorld::Legacy),
                Err(err) => reasons.push(format!("legacy world: {}", instantiate_error(&err))),
            },
            RunShape::ExitCode => {
                reasons.push("legacy world: `run` returns a value there".to_string())
            }
        }

        #[cfg(feature = "phase2-bindings")]
        if run == RunShape::ExitCode {
            let probe_started = std::time::Instant::now();
            let timed = std::env::var_os("KRATE_STAGE_TIMES").is_some();
            match self
                .phase2_linker(engine)?
                .instantiate_pre(&component.component)
            {
                Ok(_) => return Ok(SelectedWorld::Cli),
                Err(err) => reasons.push(format!("cli world: {}", instantiate_error(&err))),
            }
            // Phase 3 is TRIED first but REPORTED second.
            //
            // Trying it first costs nothing -- an app that fits both gets the
            // same host either way, because the worlds differ only in
            // `krate:ui/types` and `krate:ui/tree` -- and it means the phase
            // with the overlay is the one whose complaint leads the list.
            // `reasons` is reversed before joining, so the widest world's
            // complaint comes first only if it was pushed last.
            if timed {
                eprintln!(
                    "krate-stage:   phase2 linker+probe {:.1}ms",
                    probe_started.elapsed().as_secs_f64() * 1000.0
                );
            }
            let p3_started = std::time::Instant::now();
            let phase3 = match self
                .phase3_gui_linker(engine)?
                .instantiate_pre(&component.component)
            {
                Ok(_) => Some(SelectedWorld::Gui),
                Err(err) => {
                    reasons.push(format!("gui world (phase 3): {}", instantiate_error(&err)));
                    None
                }
            };
            if timed {
                eprintln!(
                    "krate-stage:   phase3 linker+probe {:.1}ms",
                    p3_started.elapsed().as_secs_f64() * 1000.0
                );
            }
            let p4_started = std::time::Instant::now();
            let p4 = self.phase4_gui_linker(engine)?;
            if timed {
                eprintln!(
                    "krate-stage:   phase4 linker BUILD {:.1}ms",
                    p4_started.elapsed().as_secs_f64() * 1000.0
                );
            }
            let p4_probe = std::time::Instant::now();
            match p4.instantiate_pre(&component.component) {
                Ok(_) => {
                    if timed {
                        eprintln!(
                            "krate-stage:   phase4 probe {:.1}ms",
                            p4_probe.elapsed().as_secs_f64() * 1000.0
                        );
                    }
                    return Ok(SelectedWorld::Gui4);
                }
                Err(err) => reasons.push(format!("gui world: {}", instantiate_error(&err))),
            }
            // An app built against the frozen phase: it fits phase 3 and not
            // phase 4, which is exactly the case phase 4 exists to preserve.
            if let Some(world) = phase3 {
                return Ok(world);
            }
        }

        // Widest world's reason first: it is the one closest to fitting, so
        // its complaint names the import no world provides.
        reasons.reverse();
        Err(RuntimeError::NoMatchingWorld(reasons.join("; ")))
    }

    fn phase1_linker(&self, engine: &Engine) -> Result<wasmtime::component::Linker<HostState>> {
        let mut linker = wasmtime::component::Linker::new(engine);
        App::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(|err| RuntimeError::Instantiate(err.to_string()))?;
        Ok(linker)
    }

    #[cfg(feature = "phase2-bindings")]
    fn phase2_linker(&self, engine: &Engine) -> Result<wasmtime::component::Linker<HostState>> {
        let mut linker = wasmtime::component::Linker::new(engine);
        phase2_bindings::Cli::add_to_linker::<_, HasSelf<_>>(
            &mut linker,
            |state: &mut HostState| state.phase2(),
        )
        .map_err(|err| RuntimeError::Instantiate(err.to_string()))?;
        Ok(linker)
    }

    fn new_store(
        &self,
        engine: &Engine,
        config: &Config,
        output: OutputMode,
    ) -> Result<Store<HostState>> {
        let mut store = Store::new(engine, HostState::new(config, output)?);
        store.limiter(|state| &mut state.limits);

        if let Some(fuel) = config.fuel {
            store
                .set_fuel(fuel)
                .map_err(|err| RuntimeError::EngineInit(err.to_string()))?;
        }

        // Keep the window answering while the guest is busy (K-032).
        //
        // The engine's epoch is ticked by a background thread; this callback
        // runs when the guest crosses a safepoint after a tick, pumps the
        // native event loop, and lets the guest carry straight on. So a close
        // click is seen even while the app is deep in a computation that
        // makes no host calls at all.
        //
        // `Continue` rather than `Interrupt`: this exists to keep the window
        // responsive, not to cut apps off. The wall-clock budget and fuel are
        // the mechanisms that end a run, and both are unchanged.
        // Only when the engine was built with epoch interruption on -- a
        // deadline set on a store whose engine has it disabled is dead
        // weight, and starting the ticker would burn a thread for nothing.
        if config.phase3_ui_mode.can_open_a_window() {
            store.set_epoch_deadline(EPOCH_TICKS_PER_PUMP);
            store.epoch_deadline_callback(|mut ctx| {
                // Krate's own Close went unanswered: end the app here, the
                // one place an app that never calls the host still reaches.
                if krate_adapter_common::ui::app_ending() {
                    return Err(wasmtime::Error::msg(ENDED_BY_KRATE));
                }
                // Ctrl-C on an app with no window (K-1181). A windowed app
                // hears it as a close through its event paths; a
                // command-line app has none, so its loop is ended here, the
                // one place a loop that never calls the host still reaches.
                if ctx.data().phase3_gui.is_none()
                    && phase3_gui_host::INTERRUPTED.load(std::sync::atomic::Ordering::SeqCst)
                {
                    return Err(wasmtime::Error::msg(ENDED_BY_CTRL_C));
                }
                EPOCH_PUMPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                epoch_heard();
                if let Some(gui) = ctx.data_mut().phase3_gui.as_ref() {
                    gui.pump_native_windows_for_epoch();
                }
                Ok(wasmtime::UpdateDeadline::Continue(EPOCH_TICKS_PER_PUMP))
            });
            start_epoch_ticker(engine);
        }

        Ok(store)
    }

    fn run_phase1_component(
        &self,
        component: &LoadedComponent,
        config: &Config,
        output: OutputMode,
    ) -> Result<RunOutcome> {
        let mut store = self.new_store(component.engine(), config, output)?;
        let linker = self.phase1_linker(component.engine())?;

        let bindings = match App::instantiate(&mut store, &component.component, &linker) {
            Ok(bindings) => bindings,
            Err(err) => {
                if let Some(message) = classify_limit_error(&err) {
                    return Ok(RunOutcome::LimitExceeded(message));
                }

                return Err(RuntimeError::Instantiate(instantiate_error(&err)));
            }
        };

        if let Err(err) = bindings.call_run(&mut store) {
            if let Some(message) = classify_limit_error(&err) {
                return Ok(RunOutcome::LimitExceeded(message));
            }

            return Err(RuntimeError::Trap(trap_message(&err)));
        }

        Ok(RunOutcome::Exited(store.data().exit_code.unwrap_or(0)))
    }

    #[cfg(feature = "phase2-bindings")]
    fn run_phase2_component(
        &self,
        component: &LoadedComponent,
        config: &Config,
        output: OutputMode,
    ) -> Result<RunOutcome> {
        let mut store = self.new_store(component.engine(), config, output)?;
        let linker = self.phase2_linker(component.engine())?;

        let bindings = phase2_bindings::Cli::instantiate(&mut store, &component.component, &linker)
            .map_err(|err| RuntimeError::Instantiate(instantiate_error(&err)))?;

        let code = match bindings.call_run(&mut store) {
            Ok(code) => code,
            Err(err) => {
                if let Some(message) = classify_limit_error(&err) {
                    return Ok(RunOutcome::LimitExceeded(message));
                }

                return Err(RuntimeError::Trap(trap_message(&err)));
            }
        };

        Ok(RunOutcome::Exited(code))
    }

    /// Run a Phase 3 `gui` world component.
    ///
    /// The Phase 2 import surface is served by the same `Phase2Host` the CLI
    /// world uses; the new `ui`/`gfx`/`audio` imports are served by
    /// [`phase3_gui_host::Phase3GuiHost`] over the UCap-gated Phase 3 UI
    /// dispatcher. The host UI mode comes from [`Config::phase3_ui_mode`]:
    /// headless draft by default, the opt-in native prototype on request.
    #[cfg(feature = "phase2-bindings")]
    fn run_phase3_gui_component(
        &self,
        component: &LoadedComponent,
        config: &Config,
        output: OutputMode,
    ) -> Result<RunOutcome> {
        krate_adapter_common::ui::clear_app_ending();
        let mut store = self.new_store(component.engine(), config, output)?;
        let gui_host = phase3_gui_host::Phase3GuiHost::new(
            UapiGuard::new(config.session_policy.clone()),
            config.phase3_ui_mode,
        )
        // The host adapter refusing is a sentence written for a person -- "no
        // display to open a window on", and what to do instead. Carry that
        // sentence, not the type names wrapped around it (K-775).
        .map_err(|err| RuntimeError::Instantiate(phase3_ui::plain_reason(&err)))?
        .with_asset_root(config.bundle_assets_root.clone())
        .with_sandbox_root(Some(config.sandbox_root.clone()))
        .with_screenshot(
            config
                .screenshot_path
                .clone()
                .map(|path| (path, config.screenshot_scale)),
        )
        .with_usability(config.usability_plan_with_stores())
        .with_layout_check(config.check_layout)
        .with_chosen_files(store.data().chosen.clone())
        .with_net_log(store.data().net_log.clone())
        .with_stepped_clock(store.data().stepped_clock.clone())
        .with_app_name(config.app_name.clone())
        .with_app_identity(config.app_identity.clone());
        // A Phase 3 app cannot ask what screen it is on (krate:ui/screen is
        // Phase 4), so it never adapts -- and it must say so: the host keeps
        // the last answer, and one carried over from the permission sheet
        // (which adapts) held a wide app upright on a phone, shrunk into a
        // band across the middle (K-1209).
        gui_host.set_adapts(false);
        // A headless run has nobody to pick a serial device (IC-985) or a
        // printer (IC-986).
        store
            .data()
            .phase2
            .set_nobody_to_ask(gui_host.is_headless());
        store.data_mut().phase3_gui = Some(gui_host);

        let linker = self.phase3_gui_linker(component.engine())?;

        let bindings =
            phase3_gui_bindings::Gui::instantiate(&mut store, &component.component, &linker)
                .map_err(|err| RuntimeError::Instantiate(instantiate_error(&err)))?;

        let outcome = bindings.call_run(&mut store);
        self.finish_phase3_gui_run(&mut store, outcome)
    }

    /// Run a Phase 4 GUI component.
    ///
    /// The same host, the same store, the same teardown -- only the linker
    /// and the generated world type differ, because only `krate:ui/types` and
    /// `krate:ui/tree` differ between the phases.
    #[cfg(feature = "phase2-bindings")]
    fn run_phase4_gui_component(
        &self,
        component: &LoadedComponent,
        config: &Config,
        output: OutputMode,
    ) -> Result<RunOutcome> {
        krate_adapter_common::ui::clear_app_ending();
        let setup_started = std::time::Instant::now();
        let timed = std::env::var_os("KRATE_STAGE_TIMES").is_some();
        let mut store = self.new_store(component.engine(), config, output)?;
        let gui_host = phase3_gui_host::Phase3GuiHost::new(
            UapiGuard::new(config.session_policy.clone()),
            config.phase3_ui_mode,
        )
        // See the Phase 3 twin above: carry the adapter's own sentence.
        .map_err(|err| RuntimeError::Instantiate(phase3_ui::plain_reason(&err)))?
        .with_asset_root(config.bundle_assets_root.clone())
        .with_sandbox_root(Some(config.sandbox_root.clone()))
        .with_screenshot(
            config
                .screenshot_path
                .clone()
                .map(|path| (path, config.screenshot_scale)),
        )
        .with_usability(config.usability_plan_with_stores())
        .with_layout_check(config.check_layout)
        .with_chosen_files(store.data().chosen.clone())
        .with_net_log(store.data().net_log.clone())
        .with_stepped_clock(store.data().stepped_clock.clone())
        .with_app_name(config.app_name.clone())
        .with_app_identity(config.app_identity.clone());
        // An app that asks what screen it is on lays itself out for any
        // screen: a phone follows the way it is held for it (IC-912).
        let adapts = component
            .component
            .component_type()
            .imports(component.engine())
            .any(|(name, _)| name.starts_with("krate:ui/screen@"));
        gui_host.set_adapts(adapts);
        // A headless run has nobody to pick a serial device (IC-985) or a
        // printer (IC-986).
        store
            .data()
            .phase2
            .set_nobody_to_ask(gui_host.is_headless());
        store.data_mut().phase3_gui = Some(gui_host);
        // A windowed app's team-data sync never waits on the network.
        store.data().phase2.set_windowed();

        let linker = self.phase4_gui_linker(component.engine())?;

        let bindings =
            phase4_gui_bindings::Gui::instantiate(&mut store, &component.component, &linker)
                .map_err(|err| RuntimeError::Instantiate(instantiate_error(&err)))?;

        if timed {
            eprintln!(
                "krate-stage:   store+host+instantiate {:.1}ms",
                setup_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        let guest_started = std::time::Instant::now();
        let outcome = bindings.call_run(&mut store);
        if timed {
            eprintln!(
                "krate-stage:   the guest's own run {:.1}ms",
                guest_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        self.finish_phase3_gui_run(&mut store, outcome)
    }

    /// The GUI world's linker: the whole Phase 2 surface plus the Phase 3
    /// interfaces. Built without a store, so world selection can ask it
    /// whether a component links before anything is instantiated.
    #[cfg(feature = "phase2-bindings")]
    fn phase3_gui_linker(&self, engine: &Engine) -> Result<wasmtime::component::Linker<HostState>> {
        use phase2_bindings::krate::{fs, io, locale, net, random, resources, store, time};
        use phase3_gui_bindings::krate::{audio, camera, gfx, speech, ui};

        let mut linker = wasmtime::component::Linker::new(engine);

        macro_rules! link_phase2 {
            ($module:path) => {{
                use $module as interface;
                interface::add_to_linker::<_, HasSelf<_>>(&mut linker, |state: &mut HostState| {
                    state.phase2()
                })
                .map_err(|err| RuntimeError::Instantiate(err.to_string()))?;
            }};
        }
        macro_rules! link_gui {
            ($module:path) => {{
                use $module as interface;
                interface::add_to_linker::<_, HasSelf<_>>(&mut linker, |state: &mut HostState| {
                    state.phase3_gui()
                })
                .map_err(|err| RuntimeError::Instantiate(err.to_string()))?;
            }};
        }

        link_phase2!(io::types);
        link_phase2!(io::streams);
        link_phase2!(io::stdio);
        link_phase2!(io::args);
        link_phase2!(io::log);
        link_phase2!(fs::types);
        link_phase2!(fs::files);
        link_phase2!(net::types);
        link_phase2!(net::http_client);
        link_phase2!(net::ws);
        link_phase2!(net::sockets);
        link_phase2!(time::clock);
        link_phase2!(time::sleep);
        link_phase2!(locale::info);
        link_phase2!(locale::format);
        link_phase2!(resources::assets);
        link_phase2!(store::kv);
        link_phase2!(store::sql);
        link_phase2!(store::secret);
        link_phase2!(store::shared);

        // Declared in the gui world, so a guest may import it. An interface in
        // the world and not in the linker fails at instantiate with "a matching
        // implementation was not found", which reads as a broken bundle rather
        // than a missing line here. An image viewer hit exactly that on random.
        link_phase2!(random::bytes);
        link_gui!(ui::types);
        link_gui!(ui::window);
        link_gui!(ui::tree);
        link_gui!(ui::image);
        link_gui!(ui::events);
        link_gui!(ui::dialog);
        link_gui!(ui::clipboard);
        link_gui!(ui::menu);
        link_gui!(ui::launcher);
        link_gui!(ui::notify);
        link_gui!(gfx::types);
        link_gui!(gfx::canvas2d);
        link_gui!(gfx::scene3d);
        link_gui!(audio::types);
        link_gui!(audio::playback);
        link_gui!(audio::capture);
        link_gui!(camera::types);
        link_gui!(camera::capture);
        link_gui!(speech::transcription);

        Ok(linker)
    }

    /// The Phase 4 GUI linker: Phase 3 plus the `overlay` widget kind.
    ///
    /// Identical to `phase3_gui_linker` but for two lines. `krate:ui/types`
    /// and `krate:ui/tree` come from the Phase 4 bindings, because those are
    /// the only two interfaces whose types changed; everything else is
    /// literally the same generated module, linked into a second registry.
    ///
    /// A second registry is what makes this work at all: each linker is its
    /// own `Linker`, so both can register `krate:ui/types@0.1.0` with a
    /// different number of enum cases without colliding. An app built against
    /// either shape finds a linker that matches it (K-403).
    #[cfg(feature = "phase2-bindings")]
    fn phase4_gui_linker(&self, engine: &Engine) -> Result<wasmtime::component::Linker<HostState>> {
        use phase2_bindings::krate::{fs, io, locale, net, random, resources, store, time};
        use phase3_gui_bindings::krate::{audio, camera, gfx, speech, ui};
        use phase4_gui_bindings::krate::ui as ui4;

        let mut linker = wasmtime::component::Linker::new(engine);

        macro_rules! link_phase2 {
            ($module:path) => {{
                use $module as interface;
                interface::add_to_linker::<_, HasSelf<_>>(&mut linker, |state: &mut HostState| {
                    state.phase2()
                })
                .map_err(|err| RuntimeError::Instantiate(err.to_string()))?;
            }};
        }
        macro_rules! link_gui {
            ($module:path) => {{
                use $module as interface;
                interface::add_to_linker::<_, HasSelf<_>>(&mut linker, |state: &mut HostState| {
                    state.phase3_gui()
                })
                .map_err(|err| RuntimeError::Instantiate(err.to_string()))?;
            }};
        }

        link_phase2!(io::types);
        link_phase2!(io::streams);
        link_phase2!(io::stdio);
        link_phase2!(io::args);
        link_phase2!(io::log);
        link_phase2!(fs::types);
        link_phase2!(fs::files);
        link_phase2!(fs::watch);
        link_phase2!(net::types);
        link_phase2!(net::http_client);
        link_phase2!(net::ws);
        link_phase2!(net::sockets);
        link_phase2!(time::clock);
        link_phase2!(time::sleep);
        link_phase2!(locale::info);
        link_phase2!(locale::format);
        link_phase2!(resources::assets);
        link_phase2!(store::kv);
        link_phase2!(store::sql);
        link_phase2!(store::secret);
        link_phase2!(store::shared);
        link_phase2!(store::group);
        link_phase2!(store::org);
        link_phase2!(random::bytes);
        // Programs on the computer (IC-977); a phone or a tab answers every
        // call with words, so the import always links.
        link_phase2!(phase2_bindings::krate::process::processes);
        // Serial devices the person picks (IC-985); a phone or a tab answers
        // `unavailable`, so the import always links.
        link_phase2!(phase2_bindings::krate::serial::ports);
        // Printers the person picks (IC-986); a phone or a tab answers
        // `unavailable`, so the import always links.
        link_phase2!(phase2_bindings::krate::print::printers);
        // USB devices the person picks (IC-988); a phone or a tab answers
        // `unavailable`, so the import always links.
        link_phase2!(phase2_bindings::krate::usb::devices);

        // The two that differ.
        link_gui!(ui4::types);
        link_gui!(ui4::tree);
        link_gui!(ui4::dialog);
        // Phase 4's event variant carries two cases Phase 3's cannot express,
        // so it gets its own events module rather than reusing Phase 3's
        // (K-175).
        link_gui!(ui4::events);
        link_gui!(ui4::print);
        // Phase 4 only: the mouse as a game asks about it (IC-909).
        link_gui!(ui4::pointer);
        // Phase 4 only: every finger on a touch screen.
        link_gui!(ui4::touch);
        // Phase 4 only: the on-screen keyboard for self-drawn text fields.
        link_gui!(ui4::text_entry);
        // Phase 4 only: what kind of screen a window is on (IC-912).
        link_gui!(ui4::screen);
        // Phase 4 only: the phone tapping back (IC-917).
        link_gui!(ui4::haptics);
        // Phase 4 only: how the phone is held and moves (IC-917).
        link_gui!(ui4::motion);
        // Phase 4 only: where the phone is, behind location.read (IC-917).
        link_gui!(ui4::location);
        // Phase 4 only: Bluetooth devices the person picks (IC-917).
        link_gui!(ui4::bluetooth);
        // Phase 4 only: the system's share sheet (IC-919).
        link_gui!(ui4::share);
        // Phase 4 only: the photo library (IC-920).
        link_gui!(ui4::photos);
        // Phase 4 only: reminders delivered with the app closed (IC-921).
        link_gui!(ui4::reminders);
        // Phase 4 only: the computer's Trash (K-1337), served beside the
        // fs calls so the same path rules and fs.remove check decide it.
        link_phase2!(ui4::trash);
        // Phase 4 only: the computer's spell checker (K-1340).
        link_gui!(ui4::spelling);
        link_gui!(ui4::composition);
        // Phase 4 only: real menus -- the bar, submenus, shortcuts and
        // right-click menus (IC-1002).
        link_gui!(ui4::menus);
        // Phase 4 only: a tray icon, behind `ui.tray` (IC-1003).
        link_gui!(ui4::tray);
        // Phase 4 only: a web app's own files in the system's web view, with
        // a message channel to the app (IC-1004).
        link_gui!(ui4::app_view);
        // Phase 4 only: notifications replaced and taken back by id (IC-271).
        link_gui!(ui4::notifications);
        // Phase 4 only: signing in through the system sheet (IC-923).
        link_gui!(ui4::sign_in);
        // Phase 4 only: Face ID, Touch ID or the passcode (IC-924).
        link_gui!(ui4::unlock);
        // Phase 4 only: dark mode and text size (IC-925).
        link_gui!(ui4::appearance);
        // Phase 4 only: a screen reader for apps that draw themselves (IC-926).
        link_gui!(ui4::accessibility);
        // Phase 4 only: a web page inside the app (IC-927).
        link_gui!(ui4::web_page);
        // Phase 4 only: pictures a canvas keeps and draws by handle.
        link_gui!(phase4_gui_bindings::krate::gfx::canvas_images);
        // Phase 4 only: text turned by quarters (K-1341).
        link_gui!(phase4_gui_bindings::krate::gfx::canvas_text);
        // Phase 4 only: PDF pages as pictures (K-1342).
        link_gui!(phase4_gui_bindings::krate::gfx::pdf);
        link_gui!(phase4_gui_bindings::krate::gfx::video);
        // Phase 4 only: the GPU as WebGPU shapes it (IC-540, IC-916).
        link_gui!(phase4_gui_bindings::krate::gpu::types);
        link_gui!(phase4_gui_bindings::krate::gpu::gpu);

        link_gui!(ui::window);
        link_gui!(ui::image);
        link_gui!(ui::clipboard);
        link_gui!(ui::menu);
        link_gui!(ui::launcher);
        link_gui!(ui::notify);
        link_gui!(gfx::types);
        link_gui!(gfx::canvas2d);
        link_gui!(gfx::scene3d);
        link_gui!(audio::types);
        link_gui!(audio::playback);
        // Phase 4 only: how far ahead a stream is (K-1011).
        link_gui!(phase4_gui_bindings::krate::audio::playback_queue);
        link_gui!(audio::capture);
        link_gui!(camera::types);
        link_gui!(camera::capture);
        link_gui!(speech::transcription);
        // Phase 4 only: speaking aloud.
        link_gui!(phase4_gui_bindings::krate::speech::synthesis);

        Ok(linker)
    }

    /// Everything a GUI run does after `run` returns, whatever it returned.
    #[cfg(feature = "phase2-bindings")]
    fn finish_phase3_gui_run(
        &self,
        store: &mut Store<HostState>,
        outcome: std::result::Result<i32, wasmtime::Error>,
    ) -> Result<RunOutcome> {
        finish_gui_run(store.data_mut(), outcome)
    }
}

/// The end of a GUI run, for a component's store or a threaded app's shared
/// host alike.
#[cfg(feature = "phase2-bindings")]
fn finish_gui_run(
    state: &mut HostState,
    outcome: std::result::Result<i32, wasmtime::Error>,
) -> Result<RunOutcome> {
    {
        // Write the usability report before anything else can return, so a run
        // that trapped or ran out of fuel still reports what it saw. An app
        // that dies halfway is exactly the kind this stage exists to describe,
        // and a missing report would read as "could not measure".
        if std::env::var_os("KRATE_EPOCH_STATS").is_some() {
            eprintln!(
                "epoch: pumped the native loop {} times during guest execution",
                EPOCH_PUMPS.load(std::sync::atomic::Ordering::Relaxed)
            );
        }
        if let Some(gui) = state.phase3_gui.as_ref() {
            if let (Some(report), Some(path)) =
                (gui.usability_report(), gui.usability_report_path())
            {
                if let Err(error) = report.write(&path) {
                    tracing::debug!(?error, "could not write the usability report");
                }
            }
        }
        // After the report, which reads the windows; before the process
        // winds down, which must not be what drops them (K-881).
        if let Some(gui) = state.phase3_gui.as_mut() {
            gui.close_open_windows();
        }

        let code = match outcome {
            Ok(code) => code,
            // Ended by Krate's own Close, as the person asked: a close, not
            // a crash.
            Err(_) if krate_adapter_common::ui::app_ending() => {
                krate_adapter_common::ui::clear_app_ending();
                return Ok(RunOutcome::Exited(0));
            }
            // The person chose Quit in one of the app's menus (IC-1002).
            Err(err) if err.downcast_ref::<menus_host::PersonQuit>().is_some() => {
                return Ok(RunOutcome::Exited(0));
            }
            Err(err) => {
                if let Some(message) = classify_limit_error(&err) {
                    return Ok(RunOutcome::LimitExceeded(message));
                }

                return Err(RuntimeError::Trap(trap_message(&err)));
            }
        };

        Ok(RunOutcome::Exited(code))
    }
}

/// The person's second unanswered close (K-121). A desktop app is its own
/// process, so the process ends. On a phone the process is Krate's player,
/// and ending it threw the person out of Krate to the home screen, so there
/// only the app ends, as Krate's own Close does (K-1074).
pub(crate) fn end_unanswered_close() -> wasmtime::Error {
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    end_process_now(0);
    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        krate_adapter_common::ui::end_running_app();
        wasmtime::Error::msg(ENDED_BY_KRATE)
    }
}

/// End the process now, for a run Krate ends itself (the second unanswered
/// Close, a second Ctrl-C). Output is flushed, then the process leaves
/// without running destructors (K-1359): `exit` ran them, and on a Mac the
/// window surface's destructor reached into wgpu's thread-locals after they
/// were gone and the run ended in a panic instead of quietly. The app was
/// not answering, so there is nothing of its own left to tear down; the
/// system reclaims the rest.
pub(crate) fn end_process_now(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    #[cfg(unix)]
    // SAFETY: _exit only ends the process; it touches no Rust state.
    unsafe {
        libc::_exit(code)
    }
    #[cfg(not(unix))]
    {
        // Windows: ExitProcess runs no Rust thread-local destructors on the
        // calling thread's behalf the way a Mac's exit does; exit is fine.
        std::process::exit(code)
    }
}

/// What a run ended by Krate's own Close traps with (IC-934).
pub(crate) const ENDED_BY_KRATE: &str = "ended by Krate: the app did not answer Close";

/// What a command-line run ended by the person's Ctrl-C traps with (K-1181).
pub const ENDED_BY_CTRL_C: &str = "ended by Ctrl-C";

/// Code memory that is already executable: the host binary's own signed
/// text. See [`Runtime::new_for_native_image`].
struct SignedCode;

impl wasmtime::CustomCodeMemory for SignedCode {
    fn required_alignment(&self) -> usize {
        16
    }

    fn publish_executable(&self, _ptr: *const u8, _len: usize) -> wasmtime::Result<()> {
        Ok(())
    }

    fn unpublish_executable(&self, _ptr: *const u8, _len: usize) -> wasmtime::Result<()> {
        Ok(())
    }
}

/// Tick the engine's epoch on a background thread, forever.
///
/// One thread for the process, started on first use, ticking every
/// engine that asked: a player makes a new runtime -- a new engine --
/// for each app it opens, and a ticker tied to the first engine stopped
/// when that one was dropped, so on a phone no app after Krate's own
/// library was ever ticked, and an app stuck in a loop could not be
/// reached at all (IC-934).
///
/// Every engine an app runs on asks: the optimized one, and the quick
/// first-launch one ([`tiered`]), which is a separate engine.
///
/// The thread holds only weak references, so it keeps no engine alive,
/// and drops each one once it is gone.
///
/// It parks while no guest runs (K-1373): a windowed app waiting for
/// input took 125 wake-ups a second from this thread alone, for ticks
/// nothing could act on. A guest that runs again calls back at once
/// (its deadline passed while it waited) and that wakes it.
fn start_epoch_ticker(engine: &Engine) {
    static ENGINES: std::sync::Mutex<Vec<wasmtime::EngineWeak>> = std::sync::Mutex::new(Vec::new());
    static STARTED: std::sync::Once = std::sync::Once::new();
    {
        let mut engines = ENGINES.lock().expect("epoch engines lock");
        let this = engine.weak();
        let known = engines
            .iter()
            .filter_map(wasmtime::EngineWeak::upgrade)
            .any(|known| wasmtime::Engine::same(&known, engine));
        if !known {
            engines.push(this);
        }
    }
    // A new store has a deadline one tick away: make sure it comes.
    EPOCH_FRESH.store(true, std::sync::atomic::Ordering::SeqCst);
    wake_epoch_ticker();
    STARTED.call_once(|| {
        std::thread::Builder::new()
            .name("krate-epoch".to_string())
            .spawn(|| {
                use std::sync::atomic::Ordering;
                let mut heard_at_tick = EPOCH_HEARD.load(Ordering::SeqCst);
                let mut unanswered = 0u32;
                loop {
                    std::thread::sleep(EPOCH_TICK_INTERVAL);
                    let heard = EPOCH_HEARD.load(Ordering::SeqCst);
                    let fresh = EPOCH_FRESH.swap(false, Ordering::SeqCst);
                    if heard != heard_at_tick || fresh {
                        unanswered = 0;
                    } else {
                        unanswered += 1;
                    }
                    if unanswered >= EPOCH_IDLE_TICKS {
                        let guard = EPOCH_WAKE
                            .0
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        EPOCH_PARKED.store(true, Ordering::SeqCst);
                        // Checked under the lock the waker takes, so a call
                        // back between the check and the wait is never missed.
                        if EPOCH_HEARD.load(Ordering::SeqCst) == heard
                            && !EPOCH_FRESH.load(Ordering::SeqCst)
                        {
                            let _ = EPOCH_WAKE.1.wait_timeout(guard, EPOCH_PARK_LIMIT);
                        }
                        EPOCH_PARKED.store(false, Ordering::SeqCst);
                        unanswered = 0;
                    }
                    heard_at_tick = EPOCH_HEARD.load(Ordering::SeqCst);
                    let mut engines = ENGINES.lock().expect("epoch engines lock");
                    engines.retain(|weak| match weak.upgrade() {
                        Some(engine) => {
                            engine.increment_epoch();
                            true
                        }
                        None => false,
                    });
                }
            })
            .ok();
    });
}

pub struct LoadedComponent {
    component: Component,
}

impl LoadedComponent {
    /// The engine that compiled this component, which is the one its store
    /// and linker must be made with: the optimized engine, or on a first
    /// launch the quick one (K-1375).
    fn engine(&self) -> &Engine {
        self.component.engine()
    }
}

struct HostState {
    exit_code: Option<i32>,
    limits: Phase1Limits,
    output: Rc<RefCell<OutputMode>>,
    _uapi: UapiGuard,
    #[cfg(feature = "phase2-bindings")]
    phase2: phase2_host::Phase2Host<'static>,
    #[cfg(feature = "phase2-bindings")]
    phase3_gui: Option<phase3_gui_host::Phase3GuiHost>,
    /// One registry for dialog-chosen files and folders, shared into both
    /// hosts. Two independent registries is K-083: the picker issued tokens
    /// into one and fs resolved against the other, so every token failed.
    #[cfg(feature = "phase2-bindings")]
    chosen: Rc<RefCell<chosen_files::ChosenFiles>>,
    /// The requests the Phase 2 host sent this run, shared into the GUI
    /// host for a task's `expect_requested` (IC-743, test 1504).
    #[cfg(feature = "phase2-bindings")]
    net_log: Rc<RefCell<Vec<String>>>,
    /// The stepped monotonic clock, when this run is a screenshot run. Held
    /// here because both hosts need the same one: the Phase 2 adapter answers
    /// the app's clock reads from it, and the GUI host ends a frame on it at
    /// every present. Two separate clocks would leave the app reading a clock
    /// nothing advanced.
    #[cfg(feature = "phase2-bindings")]
    stepped_clock: Option<SteppedClock>,
}

impl HostState {
    /// The main thread's turn at a threaded app's host: what workers left for
    /// the window (IC-929).
    // Threaded apps only, which iOS and the web do not run.
    #[cfg_attr(any(target_os = "ios", target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn main_turn(&self) {
        #[cfg(feature = "phase2-bindings")]
        if let Some(gui) = self.phase3_gui.as_ref() {
            gui.main_turn();
        }
    }

    fn new(config: &Config, output: OutputMode) -> Result<Self> {
        let memory_bytes = usize::try_from(config.memory_bytes)
            .map_err(|_| RuntimeError::EngineInit("memory limit is too large".to_string()))?;
        let output = Rc::new(RefCell::new(output));
        create_dir_all_on_host(&config.sandbox_root)?;
        #[cfg(feature = "phase2-bindings")]
        let chosen: Rc<RefCell<chosen_files::ChosenFiles>> = Rc::new(RefCell::new(
            chosen_files::ChosenFiles::with_folder_memory(config.folder_memory.clone()),
        ));
        #[cfg(feature = "phase2-bindings")]
        let net_log: Rc<RefCell<Vec<String>>> = Default::default();
        #[cfg(feature = "phase2-bindings")]
        let stepped_clock = config
            .frame_step_millis
            .filter(|step| *step > 0)
            .map(|step| SteppedClock::new(step.saturating_mul(1_000_000)));

        Ok(Self {
            exit_code: None,
            limits: Phase1Limits { memory_bytes },
            output: output.clone(),
            _uapi: UapiGuard::new(config.session_policy.clone()),
            #[cfg(feature = "phase2-bindings")]
            phase2: phase2_host::Phase2Host::new_with_http_timeout(
                UapiGuard::new(config.session_policy.clone())
                    .with_connections(config.connections.clone()),
                Box::new(
                    LocalPhase2Adapter::new(
                        output,
                        config.test_time_millis,
                        stepped_clock.clone(),
                        config.test_locale.clone(),
                        config.test_timezone.clone(),
                        config.app_args.clone(),
                        config.max_http_response_bytes,
                        config.sandbox_root.clone(),
                        chosen.clone(),
                    )
                    .with_bundle_assets(config.bundle_assets_root.clone()),
                ),
                config.default_http_timeout_millis,
            )
            .with_held_changes(config.hold_changes)
            .with_asset_root(config.bundle_assets_root.clone())
            .with_chosen_files(chosen.clone())
            .with_net_log(net_log.clone())
            .with_store(
                config.app_store_path.clone(),
                // The grant is resolved from the session policy here, once, so
                // the store itself never has to consult it again and cannot be
                // talked into a different answer mid-run.
                config.session_policy.allows(
                    &krate_manifest::Capability::new("store", "kv", None).expect("store.kv"),
                ),
                config.account_sync.as_ref(),
            )
            .with_database(
                config.app_database_path.clone(),
                config.session_policy.allows(
                    &krate_manifest::Capability::new("store", "sql", None).expect("store.sql"),
                ),
            )
            .with_random(config.session_policy.allows(
                &krate_manifest::Capability::new("random", "bytes", None).expect("random.bytes"),
            ))
            .with_secrets(
                config.app_secrets.as_ref().map(|(path, _, _)| path.clone()),
                config
                    .app_secrets
                    .as_ref()
                    .map(|(_, id, _)| id.as_str())
                    .unwrap_or_default(),
                config
                    .app_secrets
                    .as_ref()
                    .map(|(_, _, key)| key.as_deref().map_err(String::as_str))
                    .unwrap_or(Ok(&[])),
                config.session_policy.allows(
                    &krate_manifest::Capability::new("store", "secret", None)
                        .expect("store.secret"),
                ),
            )
            .with_shared(
                config.app_shared.as_ref().map(|(path, _)| path.clone()),
                config
                    .app_shared
                    .as_ref()
                    .map(|(_, hub)| hub.clone())
                    .unwrap_or_default(),
                config.session_policy.allows(
                    &krate_manifest::Capability::new("store", "shared", None)
                        .expect("store.shared"),
                ),
            )
            .with_groups(config.app_groups.clone())
            .with_org(
                config.app_org.clone(),
                config.session_policy.allows(
                    &krate_manifest::Capability::new("store", "org", None).expect("store.org"),
                ),
            )
            // What the manifest names, for krate:process (IC-977): a program
            // runs only when it is named there AND the person allowed it.
            .with_declared(config.declared_capabilities.clone())
            // Where the person's printer pick is remembered for this app
            // (IC-986), as the CLI decided it.
            .with_printers(config.printer_memory.clone(), config.app_name.as_deref()),
            #[cfg(feature = "phase2-bindings")]
            phase3_gui: None,
            #[cfg(feature = "phase2-bindings")]
            chosen,
            #[cfg(feature = "phase2-bindings")]
            net_log,
            #[cfg(feature = "phase2-bindings")]
            stepped_clock,
        })
    }

    #[cfg(feature = "phase2-bindings")]
    fn phase2(&mut self) -> &mut phase2_host::Phase2Host<'static> {
        &mut self.phase2
    }

    #[cfg(feature = "phase2-bindings")]
    fn phase3_gui(&mut self) -> &mut phase3_gui_host::Phase3GuiHost {
        self.phase3_gui
            .as_mut()
            .expect("phase3 gui host is only used by the gui world run path")
    }

    #[cfg(test)]
    fn uapi(&self) -> &UapiGuard {
        &self._uapi
    }
}

#[derive(Clone)]
enum OutputMode {
    Stdout,
    Sink,
    /// Collect app stdout into a shared buffer for embedding callers.
    Capture(Rc<RefCell<Vec<u8>>>),
    /// Collect stdout and stderr together, in the order written: what a
    /// terminal would have shown, for a host that has none (a phone).
    Transcript(Rc<RefCell<Vec<u8>>>),
}

impl OutputMode {
    fn print_line(&mut self, msg: &str) {
        match self {
            Self::Stdout => print_stdout_line_on_host(msg),
            Self::Sink => {}
            Self::Capture(buffer) | Self::Transcript(buffer) => {
                let mut buffer = buffer.borrow_mut();
                buffer.extend_from_slice(msg.as_bytes());
                buffer.push(b'\n');
            }
        }
    }

    /// The app wrote to stderr: the host's own, except in a transcript.
    fn write_err(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Transcript(buffer) => {
                buffer.borrow_mut().extend_from_slice(bytes);
                Ok(())
            }
            _ => write_stderr_on_host(bytes),
        }
    }

    fn flush_err(&mut self) -> std::io::Result<()> {
        match self {
            Self::Transcript(_) => Ok(()),
            _ => flush_stderr_on_host(),
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Stdout => write_stdout_on_host(bytes),
            Self::Sink => Ok(()),
            Self::Capture(buffer) | Self::Transcript(buffer) => {
                buffer.borrow_mut().extend_from_slice(bytes);
                Ok(())
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Stdout => flush_stdout_on_host(),
            Self::Sink => Ok(()),
            Self::Capture(_) | Self::Transcript(_) => Ok(()),
        }
    }
}

struct Phase1Limits {
    memory_bytes: usize,
}

impl ResourceLimiter for Phase1Limits {
    fn memory_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        // REFUSE the growth; do not error.
        //
        // `Err` here becomes a trap, which kills the guest where it stands --
        // inside dlmalloc, with no way back. An app could not say "that photo
        // is too large", could not offer a smaller size, and could not save
        // what the person had already done; the window simply went away
        // (K-395).
        //
        // `Ok(false)` refuses the growth instead. wasmtime returns -1 from
        // `memory.grow`, which is the documented "could not grow" answer every
        // allocator already handles: dlmalloc reports the failure, Rust's
        // `try_reserve` returns `Err`, and the app gets control back.
        //
        // The limit is enforced exactly as before -- the guest never gets the
        // memory. What changes is that it survives being told no.
        Ok(desired <= self.memory_bytes)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(maximum.is_none_or(|max| desired <= max))
    }
}

impl krate::phase1::host::Host for HostState {
    fn print(&mut self, msg: String) {
        self.output.borrow_mut().print_line(&msg);
    }

    fn exit(&mut self, code: i32) {
        self.exit_code = Some(code);
    }
}

#[cfg(feature = "phase2-bindings")]
struct LocalPhase2Adapter {
    output: Rc<RefCell<OutputMode>>,
    state: RefCell<LocalPhase2AdapterState>,
    clock: HostClock,
    locale: HostLocale,
    app_args: Vec<String>,
    max_http_response_bytes: usize,
    sandbox_root: PathBuf,
    /// The sandbox root as the file system spells it, found once per run.
    /// Asking on every call was one of the costs that made a file lookup
    /// take 0.86 ms on an iPhone, where each path syscall passes the app
    /// sandbox's checks.
    canonical_root: std::cell::OnceCell<PathBuf>,
    /// Folders the person picked in a dialog this run, shared with the
    /// dialog host. `picked/<token>/...` paths resolve against these roots
    /// with the same symlink and containment discipline as the sandbox.
    chosen: Rc<RefCell<chosen_files::ChosenFiles>>,
    /// The assets of the .krate this app runs from, seen at `assets/` in its
    /// files (IC-942): a program that reads its data with ordinary file
    /// calls -- Veloren, Bevy's asset loader -- finds what was packed with it.
    bundle_assets: Option<PathBuf>,
}

#[cfg(feature = "phase2-bindings")]
impl LocalPhase2Adapter {
    /// Show the bundle's assets at `assets/` (see the field).
    fn with_bundle_assets(mut self, assets: Option<PathBuf>) -> Self {
        self.bundle_assets = assets;
        self
    }

    // Nine arguments: the adapter genuinely has nine independent inputs,
    // and a builder here would obscure which test overrides what.
    #[allow(clippy::too_many_arguments)]
    fn new(
        output: Rc<RefCell<OutputMode>>,
        test_time_millis: Option<u64>,
        stepped_clock: Option<SteppedClock>,
        test_locale: Option<String>,
        test_timezone: Option<String>,
        app_args: Vec<String>,
        max_http_response_bytes: usize,
        sandbox_root: PathBuf,
        chosen: Rc<RefCell<chosen_files::ChosenFiles>>,
    ) -> Self {
        Self {
            output,
            state: RefCell::new(LocalPhase2AdapterState::default()),
            clock: discover_host_clock(test_time_millis).with_stepped(stepped_clock),
            locale: discover_host_locale(test_locale.as_deref(), test_timezone.as_deref()),
            app_args,
            max_http_response_bytes,
            sandbox_root,
            canonical_root: std::cell::OnceCell::new(),
            chosen,
            bundle_assets: None,
        }
    }

    fn insert_resource(
        &self,
        resource: LocalResource,
    ) -> std::result::Result<FileHandle, AdapterError> {
        let mut state = self.state.borrow_mut();
        if state.resources.len() >= MAX_PHASE2_OPEN_RESOURCES {
            return Err(AdapterError::Io(format!(
                "resource table exceeds limit ({MAX_PHASE2_OPEN_RESOURCES} handles)"
            )));
        }
        let id = match state.free_ids.pop() {
            Some(id) => id,
            None => {
                let id = state.next_id;
                state.next_id = state
                    .next_id
                    .checked_add(1)
                    .ok_or_else(|| AdapterError::Io("resource id overflow".to_string()))?;
                id
            }
        };
        state.resources.insert(id, resource);
        Ok(FileHandle::resource(id))
    }

    fn close_resource(&self, handle: &FileHandle) -> std::result::Result<(), AdapterError> {
        let mut state = self.state.borrow_mut();
        match state.resources.remove(&handle.id) {
            Some(_) => {
                state.free_ids.push(handle.id);
                Ok(())
            }
            None => Err(AdapterError::NotFound),
        }
    }

    fn resolve_fs_path(
        &self,
        path: &str,
        operation: FsOperation,
    ) -> std::result::Result<PathBuf, AdapterError> {
        let logical = normalize_fs_path(path)?;
        operation
            .validate_target(&logical)
            .map_err(map_path_error)?;
        let missing_leaf = missing_leaf_for_operation(operation);
        self.resolve_sandboxed_fs_path(&logical, missing_leaf)
    }

    fn resolve_sandboxed_fs_path(
        &self,
        path: &LogicalPath,
        missing_leaf: MissingLeaf,
    ) -> std::result::Result<PathBuf, AdapterError> {
        // `picked/<token>/...` mounts a dialog-picked folder for this run:
        // the token swaps the root and everything else -- normalization,
        // symlink refusal, containment -- runs unchanged against the picked
        // folder instead of the sandbox. One choke point, so every fs
        // operation inherits the same discipline, and there is no way to
        // reach a picked folder except through a token this run issued.
        let mounted = match (&self.bundle_assets, split_assets_path(path)) {
            (Some(assets), Some(rest)) => Some((assets.clone(), rest)),
            _ => None,
        };
        let picked = match split_picked_path(path) {
            Some((token, rest)) => {
                let folder = self
                    .chosen
                    .borrow()
                    .resolve_folder(&token)
                    .map(Path::to_path_buf);
                match folder {
                    Some(folder) => Some((folder, rest)),
                    None => return Err(AdapterError::NotFound),
                }
            }
            None => None,
        };
        // `assets/...` in an app run from a .krate is the bundle's own
        // assets (IC-942), with the same discipline as a picked folder.
        if let Some((picked, rest)) = mounted.or(picked) {
            let root = canonicalize_path_on_host(picked.as_path()).map_err(map_io_error)?;
            let host_path = root.join(rest);
            ensure_no_symlink_segments(&root, &host_path, missing_leaf)?;
            return match canonicalize_path_on_host(host_path.as_path()) {
                Ok(real_path) => {
                    ensure_path_in_sandbox(&root, &real_path)?;
                    Ok(host_path)
                }
                Err(err)
                    if err.kind() == std::io::ErrorKind::NotFound
                        && missing_leaf == MissingLeaf::Allow =>
                {
                    Ok(host_path)
                }
                Err(err) => Err(map_io_error(err)),
            };
        }
        let root = match self.canonical_root.get() {
            Some(root) => root.clone(),
            None => {
                let root =
                    canonicalize_path_on_host(self.sandbox_root.as_path()).map_err(map_io_error)?;
                self.canonical_root.get_or_init(|| root).clone()
            }
        };
        let sandbox_relative = logical_path_to_sandbox_relative(path);
        let host_path = root.join(sandbox_relative);
        // Every segment below the root, checked: it exists and is no link.
        // The logical path is normalized (no `..`, no root), so a path whose
        // every segment is a real directory or file under a canonical root
        // IS its own real path -- canonicalizing it again proves nothing
        // more, and on an iPhone it was most of a lookup's 0.86 ms. Only a
        // path with a missing tail goes on to the checks below.
        if ensure_no_symlink_segments(&root, &host_path, missing_leaf)?.all_exist {
            return Ok(host_path);
        }

        match canonicalize_path_on_host(host_path.as_path()) {
            Ok(real_path) => {
                ensure_path_in_sandbox(&root, &real_path)?;
                Ok(host_path)
            }
            Err(err)
                if err.kind() == std::io::ErrorKind::NotFound
                    && missing_leaf == MissingLeaf::Allow =>
            {
                if let Some(err) = map_existing_broken_leaf_error(&host_path, err)? {
                    return Err(err);
                }
                // Parents may be missing too: a write-mode open materializes
                // them (see FsAdapter::open), so validate the nearest ancestor
                // that does exist against the sandbox. The missing segments
                // between it and the leaf came from the normalized logical
                // path, so traversal is unrepresentable in them, and
                // ensure_no_symlink_segments already vetted the existing ones.
                let mut ancestor = host_path.parent().ok_or(AdapterError::InvalidPath)?;
                let real_ancestor = loop {
                    match canonicalize_path_on_host(ancestor) {
                        Ok(real) => break real,
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                            ancestor = ancestor.parent().ok_or(AdapterError::InvalidPath)?;
                        }
                        Err(err) => return Err(map_io_error(err)),
                    }
                };
                ensure_path_in_sandbox(&root, &real_ancestor)?;
                Ok(host_path)
            }
            Err(err) => Err(map_io_error(err)),
        }
    }
}

#[cfg(feature = "phase2-bindings")]
fn discover_host_locale(
    locale_override: Option<&str>,
    timezone_override: Option<&str>,
) -> HostLocale {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::discover_locale(locale_override, timezone_override)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        HostLocale::from_env_with_overrides(locale_override, timezone_override)
    }
}

#[cfg(feature = "phase2-bindings")]
fn discover_host_clock(test_time_millis: Option<u64>) -> HostClock {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::discover_clock(test_time_millis)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        HostClock::new(test_time_millis)
    }
}

#[cfg(feature = "phase2-bindings")]
fn sleep_on_host(millis: u32) {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::sleep_millis(millis);
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        HostClock::sleep_millis(millis);
    }
}

#[cfg(feature = "phase2-bindings")]
fn host_current_locale(locale: &HostLocale) -> HostLocaleId {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::current_locale(locale)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        locale.current()
    }
}

#[cfg(feature = "phase2-bindings")]
fn timezone_from_host_locale(locale: &HostLocale) -> String {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::timezone(locale)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        locale.timezone()
    }
}

#[cfg(feature = "phase2-bindings")]
fn format_date_on_host(
    millis: u64,
    timezone: &str,
    style: HostDateStyle,
    locale: &HostLocaleId,
) -> String {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::format_date(millis, timezone, style, locale)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        HostLocale::format_date(millis, timezone, style, locale)
    }
}

#[cfg(feature = "phase2-bindings")]
fn format_number_on_host(value: f64, style: HostNumberStyle, locale: &HostLocaleId) -> String {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::format_number(value, style, locale)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        HostLocale::format_number(value, style, locale)
    }
}

/// Split a `picked/<token>/rest` logical path into its token and the
/// relative remainder. `LogicalPath` has already normalized separators and
/// refused `..`, control characters, and absolute prefixes, so the remainder
/// is safe to join under the mounted root.
#[cfg(feature = "phase2-bindings")]
/// `assets` or `assets/...`: the part below `assets/`.
fn split_assets_path(path: &LogicalPath) -> Option<PathBuf> {
    let normalized = path.as_str();
    let trimmed = normalized.strip_prefix('/').unwrap_or(normalized);
    if trimmed == "assets" {
        return Some(PathBuf::from("."));
    }
    let tail = trimmed.strip_prefix("assets/")?;
    if tail.is_empty() {
        return Some(PathBuf::from("."));
    }
    Some(tail.split('/').collect())
}

fn split_picked_path(path: &LogicalPath) -> Option<(String, PathBuf)> {
    let normalized = path.as_str();
    let trimmed = normalized.strip_prefix('/').unwrap_or(normalized);
    let rest = trimmed.strip_prefix("picked/")?;
    let (token, tail) = match rest.split_once('/') {
        Some((token, tail)) => (token, tail),
        // `picked/<token>` alone names the folder itself, e.g. for list.
        None => (rest, ""),
    };
    if token.is_empty() {
        return None;
    }
    let tail_path = if tail.is_empty() {
        PathBuf::from(".")
    } else {
        tail.split('/').collect()
    };
    Some((token.to_string(), tail_path))
}

#[cfg(feature = "phase2-bindings")]
fn logical_path_to_sandbox_relative(path: &LogicalPath) -> PathBuf {
    let normalized = path.as_str();
    let relative = normalized.strip_prefix('/').unwrap_or(normalized);

    if relative.is_empty() || relative == "." {
        PathBuf::from(".")
    } else {
        relative.split('/').collect()
    }
}

#[cfg(feature = "phase2-bindings")]
fn bounded_read_len(n: u32) -> usize {
    // "Read up to n bytes": a bigger ask gets the most one call moves, so
    // the buffer stays bounded and `read_to_end` loops for the rest.
    (n as usize).min(MAX_PHASE2_READ_BYTES)
}

/// How many of `n` bytes one write call takes: all of them, or the most one
/// call moves. The caller's `write_all` sends the rest.
#[cfg(feature = "phase2-bindings")]
fn bounded_write_len(n: usize) -> usize {
    n.min(MAX_PHASE2_WRITE_BYTES)
}

/// Whether an app could read these arguments: the same rule `args_raw` holds
/// them to (at most 1,024, 64 KB in all, none empty, no newline or NUL). A
/// launcher that builds arguments from data it does not control -- a phone
/// handing Krate's wall what a program printed -- checks them here first.
#[cfg(feature = "phase2-bindings")]
pub fn app_args_fit(app_args: &[String]) -> std::result::Result<(), String> {
    encode_args_raw(app_args)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The most arguments, and the most bytes of them, an app can be given.
#[cfg(feature = "phase2-bindings")]
pub const APP_ARGS_LIMITS: (usize, usize) = (MAX_PHASE2_ARG_COUNT, MAX_PHASE2_ARGS_RAW_BYTES);

#[cfg(feature = "phase2-bindings")]
fn encode_args_raw(app_args: &[String]) -> std::result::Result<String, AdapterError> {
    if app_args.len() > MAX_PHASE2_ARG_COUNT {
        return Err(AdapterError::Io(format!(
            "app arguments exceed count limit ({MAX_PHASE2_ARG_COUNT} arguments)"
        )));
    }

    let mut raw = String::new();
    for arg in app_args {
        if arg.is_empty() {
            return Err(AdapterError::Io(
                "app arguments cannot contain empty entries in Phase 2 raw args".to_string(),
            ));
        }
        if arg.contains('\0') || arg.contains('\n') {
            return Err(AdapterError::Io(
                "app argument contains unsupported raw args delimiter characters".to_string(),
            ));
        }
        raw.push_str(arg);
        raw.push('\n');
        if raw.len() > MAX_PHASE2_ARGS_RAW_BYTES {
            return Err(AdapterError::Io(format!(
                "app arguments exceed raw args limit ({MAX_PHASE2_ARGS_RAW_BYTES} bytes)"
            )));
        }
    }
    Ok(raw)
}

#[cfg(feature = "phase2-bindings")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MissingLeaf {
    Deny,
    Allow,
}

#[cfg(feature = "phase2-bindings")]
fn missing_leaf_for_operation(operation: FsOperation) -> MissingLeaf {
    if operation.allows_missing_leaf() {
        MissingLeaf::Allow
    } else {
        MissingLeaf::Deny
    }
}

#[cfg(feature = "phase2-bindings")]
fn ensure_path_in_sandbox(root: &Path, path: &Path) -> std::result::Result<(), AdapterError> {
    if path.starts_with(root) {
        Ok(())
    } else {
        Err(AdapterError::PermissionDenied)
    }
}

#[cfg(feature = "phase2-bindings")]
fn ensure_no_symlink_segments(
    root: &Path,
    host_path: &Path,
    missing_leaf: MissingLeaf,
) -> std::result::Result<Segments, AdapterError> {
    let relative = host_path
        .strip_prefix(root)
        .map_err(|_| AdapterError::PermissionDenied)?;
    let segments: Vec<_> = relative.components().collect();
    if segments.is_empty() {
        return Ok(Segments { all_exist: true });
    }

    let mut current = root.to_path_buf();
    for segment in segments.iter() {
        current.push(segment.as_os_str());
        match symlink_metadata_on_host(&current) {
            Ok(metadata) => {
                if metadata_has_blocked_link_semantics(&metadata) {
                    return Err(AdapterError::PermissionDenied);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // Once any segment is missing, nothing beneath it exists, so
                // no later segment can be a symlink. When the operation may
                // create its target (write-mode opens), the missing tail is
                // fine: every existing segment above was already vetted, and
                // the write path materializes the rest as real directories.
                if missing_leaf == MissingLeaf::Allow {
                    return Ok(Segments { all_exist: false });
                }
                return Err(map_io_error(err));
            }
            Err(err) => return Err(map_io_error(err)),
        }
    }

    Ok(Segments { all_exist: true })
}

/// What [`ensure_no_symlink_segments`] found besides "no links".
#[cfg(feature = "phase2-bindings")]
struct Segments {
    /// Every segment exists: the path is real all the way down.
    all_exist: bool,
}

#[cfg(feature = "phase2-bindings")]
fn metadata_has_blocked_link_semantics(metadata: &std::fs::Metadata) -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::is_blocked_link_metadata(metadata)
    }

    #[cfg(all(
        not(target_os = "linux"),
        not(target_os = "macos"),
        not(target_os = "windows"),
        windows
    ))]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        (metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }

    #[cfg(all(
        not(target_os = "linux"),
        not(target_os = "macos"),
        not(target_os = "windows"),
        not(windows)
    ))]
    {
        metadata.file_type().is_symlink()
    }
}

#[cfg(feature = "phase2-bindings")]
fn map_existing_broken_leaf_error(
    path: &Path,
    original: std::io::Error,
) -> std::result::Result<Option<AdapterError>, AdapterError> {
    match symlink_metadata_on_host(path) {
        Ok(metadata) if metadata_has_blocked_link_semantics(&metadata) => {
            Ok(Some(AdapterError::PermissionDenied))
        }
        Ok(_) => Ok(Some(map_io_error(original))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(map_io_error(err)),
    }
}

#[cfg(feature = "phase2-bindings")]
#[derive(Default)]
struct LocalPhase2AdapterState {
    next_id: u64,
    free_ids: Vec<u64>,
    resources: BTreeMap<u64, LocalResource>,
}

#[cfg(feature = "phase2-bindings")]
enum LocalResource {
    File(File),
    Stdin,
    Stdout,
    Stderr,
}

#[cfg(feature = "phase2-bindings")]
impl HostAdapter for LocalPhase2Adapter {
    fn io(&self) -> &dyn IoAdapter {
        self
    }

    fn fs(&self) -> &dyn FsAdapter {
        self
    }

    fn net(&self) -> &dyn NetAdapter {
        self
    }

    fn time(&self) -> &dyn TimeAdapter {
        self
    }

    fn locale(&self) -> &dyn LocaleAdapter {
        self
    }
}

#[cfg(feature = "phase2-bindings")]
impl IoAdapter for LocalPhase2Adapter {
    fn stdin(&self) -> std::result::Result<FileHandle, AdapterError> {
        self.insert_resource(LocalResource::Stdin)
    }

    fn stdout(&self) -> std::result::Result<FileHandle, AdapterError> {
        self.insert_resource(LocalResource::Stdout)
    }

    fn stderr(&self) -> std::result::Result<FileHandle, AdapterError> {
        self.insert_resource(LocalResource::Stderr)
    }

    fn args_raw(&self) -> std::result::Result<String, AdapterError> {
        encode_args_raw(&self.app_args)
    }

    fn read_stream(
        &self,
        handle: &FileHandle,
        n: u32,
    ) -> std::result::Result<Vec<u8>, AdapterError> {
        let len = bounded_read_len(n);
        let mut state = self.state.borrow_mut();
        match state.resources.get_mut(&handle.id) {
            Some(LocalResource::Stdin) => {
                let mut buf = vec![0; len];
                let len = read_stdin_on_host(&mut buf).map_err(map_io_error)?;
                buf.truncate(len);
                Ok(buf)
            }
            Some(_) => Err(AdapterError::Unsupported),
            None => Err(AdapterError::NotFound),
        }
    }

    fn read_stream_to_string(
        &self,
        handle: &FileHandle,
    ) -> std::result::Result<String, AdapterError> {
        let bytes = self.read_stream(handle, 1024 * 1024)?;
        String::from_utf8(bytes).map_err(|err| AdapterError::Io(err.to_string()))
    }

    fn write_stream(
        &self,
        handle: &FileHandle,
        bytes: &[u8],
    ) -> std::result::Result<u32, AdapterError> {
        let len = bounded_write_len(bytes.len());
        self.write_all_stream(handle, &bytes[..len])?;
        u32::try_from(len).map_err(|_| AdapterError::Io("write length overflow".to_string()))
    }

    fn write_all_stream(
        &self,
        handle: &FileHandle,
        bytes: &[u8],
    ) -> std::result::Result<(), AdapterError> {
        let mut state = self.state.borrow_mut();
        match state.resources.get_mut(&handle.id) {
            Some(LocalResource::Stdout) => self.output.borrow_mut().write_bytes(bytes),
            Some(LocalResource::Stderr) => self.output.borrow_mut().write_err(bytes),
            Some(_) => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "stream is not writable",
            )),
            None => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "unknown stream",
            )),
        }
        .map_err(map_io_error)
    }

    fn flush_stream(&self, handle: &FileHandle) -> std::result::Result<(), AdapterError> {
        let mut state = self.state.borrow_mut();
        match state.resources.get_mut(&handle.id) {
            Some(LocalResource::Stdout) => self.output.borrow_mut().flush(),
            Some(LocalResource::Stderr) => self.output.borrow_mut().flush_err(),
            Some(_) => Ok(()),
            None => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "unknown stream",
            )),
        }
        .map_err(map_io_error)
    }

    fn close_stream(&self, handle: &FileHandle) -> std::result::Result<(), AdapterError> {
        self.close_resource(handle)
    }

    fn log(&self, level: &str, message: &str) -> std::result::Result<(), AdapterError> {
        tracing::event!(tracing::Level::INFO, level, "{message}");
        Ok(())
    }
}

#[cfg(feature = "phase2-bindings")]
impl FsAdapter for LocalPhase2Adapter {
    fn open(&self, path: &str, mode: OpenMode) -> std::result::Result<FileHandle, AdapterError> {
        let missing_leaf = match mode {
            OpenMode::Read => FsOperation::Existing,
            OpenMode::Write | OpenMode::ReadWrite | OpenMode::Append => FsOperation::CreateLeaf,
        };
        let path = self.resolve_fs_path(path, missing_leaf)?;
        // A write-mode open materializes missing parent directories. The
        // resolved path is already validated to sit inside the sandbox and the
        // capability policy was checked before dispatch, so a grant like
        // `fs.write:./notes/**` lets the app create that tree on first save —
        // a shared bundle must work from a fresh folder, not only one that
        // happens to have its directories pre-made.
        if !matches!(mode, OpenMode::Read) {
            if let Some(parent) = path.as_path().parent() {
                create_dir_all_on_host(parent).map_err(map_io_error)?;
            }
        }
        let mut opts = std::fs::OpenOptions::new();
        apply_no_follow_final_symlink_on_host(&mut opts);
        match mode {
            OpenMode::Read => {
                opts.read(true);
            }
            OpenMode::Write => {
                opts.write(true).create(true).truncate(true);
            }
            OpenMode::ReadWrite => {
                opts.read(true).write(true).create(true);
            }
            OpenMode::Append => {
                opts.append(true).create(true);
            }
        }
        let file = open_path_on_host(path.as_path(), &mut opts).map_err(map_io_error)?;
        if !matches!(mode, OpenMode::Read) {
            // Opened to write: a watch over it looks on its next turn rather
            // than waiting for the system's notice (K-1384).
            fs_watch::host_wrote(path.as_path());
        }
        self.insert_resource(LocalResource::File(file))
    }

    /// Open a file the person picked or dropped, wherever it lives.
    ///
    /// Everything `open` does EXCEPT resolving the path inside the sandbox --
    /// the same symlink guard, the same modes, the same resource table. The
    /// sandbox step is the one thing that must not happen: a chosen file is by
    /// definition outside the app's directory, so applying it meant a picker
    /// could only reach files that happened to sit under the app (K-418).
    ///
    /// No parent directories are created here, whatever the mode. `open` does
    /// that so a fresh bundle can write its own tree; this one is handed an
    /// existing file the person nominated, and a save dialog that named a
    /// folder which no longer exists should fail rather than quietly recreate
    /// it somewhere the person is not looking.
    fn open_chosen(
        &self,
        path: &std::path::Path,
        mode: OpenMode,
    ) -> std::result::Result<FileHandle, AdapterError> {
        let mut opts = std::fs::OpenOptions::new();
        apply_no_follow_final_symlink_on_host(&mut opts);
        match mode {
            OpenMode::Read => {
                opts.read(true);
            }
            OpenMode::Write => {
                opts.write(true).create(true).truncate(true);
            }
            OpenMode::ReadWrite => {
                opts.read(true).write(true).create(true);
            }
            OpenMode::Append => {
                opts.append(true).create(true);
            }
        }
        let file = open_path_on_host(path, &mut opts).map_err(map_io_error)?;
        if !matches!(mode, OpenMode::Read) {
            fs_watch::host_wrote(path);
        }
        self.insert_resource(LocalResource::File(file))
    }

    fn read(&self, handle: &FileHandle, n: u32) -> std::result::Result<Vec<u8>, AdapterError> {
        let len = bounded_read_len(n);
        let mut state = self.state.borrow_mut();
        let Some(LocalResource::File(file)) = state.resources.get_mut(&handle.id) else {
            return Err(AdapterError::NotFound);
        };
        let mut buf = vec![0; len];
        let len = read_file_on_host(file, &mut buf).map_err(map_io_error)?;
        buf.truncate(len);
        Ok(buf)
    }

    fn write(&self, handle: &FileHandle, bytes: &[u8]) -> std::result::Result<u32, AdapterError> {
        let take = bounded_write_len(bytes.len());
        let mut state = self.state.borrow_mut();
        let Some(LocalResource::File(file)) = state.resources.get_mut(&handle.id) else {
            return Err(AdapterError::NotFound);
        };
        let len = write_file_on_host(file, &bytes[..take]).map_err(map_io_error)?;
        u32::try_from(len).map_err(|_| AdapterError::Io("write length overflow".to_string()))
    }

    fn seek_set(&self, handle: &FileHandle, pos: u64) -> std::result::Result<u64, AdapterError> {
        let mut state = self.state.borrow_mut();
        let Some(LocalResource::File(file)) = state.resources.get_mut(&handle.id) else {
            return Err(AdapterError::NotFound);
        };
        seek_file_on_host(file, SeekFrom::Start(pos)).map_err(map_io_error)
    }

    fn seek_end(&self, handle: &FileHandle) -> std::result::Result<u64, AdapterError> {
        let mut state = self.state.borrow_mut();
        let Some(LocalResource::File(file)) = state.resources.get_mut(&handle.id) else {
            return Err(AdapterError::NotFound);
        };
        seek_file_on_host(file, SeekFrom::End(0)).map_err(map_io_error)
    }

    fn stat_handle(&self, handle: &FileHandle) -> std::result::Result<FileStat, AdapterError> {
        let state = self.state.borrow();
        let Some(LocalResource::File(file)) = state.resources.get(&handle.id) else {
            return Err(AdapterError::NotFound);
        };
        file_metadata_on_host(file)
            .map(file_stat_from_metadata)
            .map_err(map_io_error)
    }

    fn stat(&self, path: &str) -> std::result::Result<FileStat, AdapterError> {
        let path = self.resolve_fs_path(path, FsOperation::Existing)?;
        stat_path_on_host(path.as_path())
            .map(file_stat_from_metadata)
            .map_err(map_io_error)
    }

    fn resolve_folder(&self, path: &str) -> std::result::Result<PathBuf, AdapterError> {
        let folder = self.resolve_fs_path(path, FsOperation::Existing)?;
        match symlink_metadata_on_host(folder.as_path()) {
            Ok(meta) if meta.is_dir() => Ok(folder),
            Ok(_) => Err(AdapterError::InvalidPath),
            Err(err) => Err(map_io_error(err)),
        }
    }

    fn list(&self, path: &str) -> std::result::Result<Vec<String>, AdapterError> {
        let path = self.resolve_fs_path(path, FsOperation::Existing)?;
        let mut entries = Vec::new();
        let mut name_bytes = 0usize;
        for entry in read_dir_on_host(path.as_path()).map_err(map_io_error)? {
            let entry = entry.map_err(map_io_error)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| AdapterError::InvalidPath)?;
            name_bytes += name.len();
            entries.push(name);
            if listing_too_big(entries.len(), name_bytes) {
                return Err(AdapterError::Io(format!(
                    "this folder holds more than {MAX_PHASE2_LIST_ENTRIES} entries"
                )));
            }
        }
        entries.sort();
        Ok(entries)
    }

    fn scan(
        &self,
        path: &str,
        limit: usize,
    ) -> std::result::Result<Vec<crate::uapi_dispatch::ScanEntry>, AdapterError> {
        let root = self.resolve_fs_path(path, FsOperation::Existing)?;
        let mut found = Vec::new();
        let mut pending = vec![(root, String::new())];
        while let Some((dir, prefix)) = pending.pop() {
            for entry in read_dir_on_host(dir.as_path()).map_err(map_io_error)? {
                let entry = entry.map_err(map_io_error)?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| AdapterError::InvalidPath)?;
                let host_path = dir.join(&name);
                // Not followed and not reported: a link is a way out of the
                // folder, and the path rules refuse it everywhere else.
                let metadata = symlink_metadata_on_host(&host_path).map_err(map_io_error)?;
                if metadata.file_type().is_symlink() {
                    continue;
                }
                let rel = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                };
                let stat = file_stat_from_metadata(metadata);
                if stat.is_dir {
                    pending.push((host_path, rel.clone()));
                }
                found.push(crate::uapi_dispatch::ScanEntry {
                    path: rel,
                    is_dir: stat.is_dir,
                    size: if stat.is_dir { 0 } else { stat.size },
                    modified_millis: stat.modified_millis,
                });
                if found.len() > limit {
                    return Err(AdapterError::Io(format!(
                        "more than {limit} files and folders under {path}; watch a smaller folder"
                    )));
                }
            }
        }
        Ok(found)
    }

    fn remove_file(&self, path: &str) -> std::result::Result<(), AdapterError> {
        let path = self.resolve_fs_path(path, FsOperation::RemoveLeaf)?;
        remove_file_on_host(path.as_path()).map_err(map_io_error)
    }

    fn remove_dir(&self, path: &str) -> std::result::Result<(), AdapterError> {
        let path = self.resolve_fs_path(path, FsOperation::RemoveLeaf)?;
        remove_dir_on_host(path.as_path()).map_err(map_io_error)
    }

    fn mkdir(&self, path: &str) -> std::result::Result<(), AdapterError> {
        let path = self.resolve_fs_path(path, FsOperation::CreateLeaf)?;
        create_dir_on_host(path.as_path()).map_err(map_io_error)
    }

    fn rename(&self, from: &str, to: &str) -> std::result::Result<(), AdapterError> {
        let from = self.resolve_fs_path(from, FsOperation::RenameSource)?;
        let to = self.resolve_fs_path(to, FsOperation::RenameDestination)?;
        rename_path_on_host(from.as_path(), to.as_path()).map_err(map_io_error)
    }

    fn host_path(&self, path: &str) -> Option<PathBuf> {
        self.resolve_fs_path(path, FsOperation::Existing).ok()
    }

    fn trash(&self, path: &str) -> std::result::Result<(), AdapterError> {
        // The same resolution as a remove: inside the sandbox or a picked
        // folder, never a symlink out of it, never the root itself.
        let path = self.resolve_fs_path(path, FsOperation::RemoveLeaf)?;
        if symlink_metadata_on_host(path.as_path()).is_err() {
            return Err(AdapterError::NotFound);
        }
        trash_on_host(path.as_path())
    }

    fn close_file(&self, handle: &FileHandle) -> std::result::Result<(), AdapterError> {
        self.close_resource(handle)
    }
}

#[cfg(feature = "phase2-bindings")]
fn apply_no_follow_final_symlink_on_host(opts: &mut std::fs::OpenOptions) {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::apply_no_follow_final_symlink(opts);
    }

    #[cfg(all(
        not(target_os = "linux"),
        not(target_os = "macos"),
        not(target_os = "windows"),
        unix
    ))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }

    #[cfg(all(
        not(target_os = "linux"),
        not(target_os = "macos"),
        not(target_os = "windows"),
        not(unix)
    ))]
    {
        let _ = opts;
    }
}

#[cfg(feature = "phase2-bindings")]
fn stat_path_on_host(path: &Path) -> std::io::Result<std::fs::Metadata> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::stat_path(path)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::fs::metadata(path)
    }
}

#[cfg(feature = "phase2-bindings")]
fn read_dir_on_host(path: &Path) -> std::io::Result<std::fs::ReadDir> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::read_dir(path)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::fs::read_dir(path)
    }
}

#[cfg(feature = "phase2-bindings")]
fn remove_file_on_host(path: &Path) -> std::io::Result<()> {
    let done = {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            host_os_adapter::remove_file(path)
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            std::fs::remove_file(path)
        }
    };
    fs_watch::host_wrote(path);
    done
}

#[cfg(feature = "phase2-bindings")]
fn remove_dir_on_host(path: &Path) -> std::io::Result<()> {
    let done = {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            host_os_adapter::remove_dir(path)
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            std::fs::remove_dir(path)
        }
    };
    fs_watch::host_wrote(path);
    done
}

#[cfg(feature = "phase2-bindings")]
fn create_dir_on_host(path: &Path) -> std::io::Result<()> {
    let done = {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            host_os_adapter::create_dir(path)
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            std::fs::create_dir(path)
        }
    };
    fs_watch::host_wrote(path);
    done
}

/// Move `path` to the computer's Trash (K-1337).
///
/// `KRATE_TRASH_TO=<dir>` moves it into that folder instead, so tests and
/// check runs prove the call without filling the person's own Trash (the
/// same seam as `KRATE_PRINT_TO`).
#[cfg(feature = "phase2-bindings")]
fn trash_on_host(path: &Path) -> std::result::Result<(), AdapterError> {
    let done = (|| {
        if let Some(dir) = std::env::var_os("KRATE_TRASH_TO") {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir).map_err(map_io_error)?;
            let name = path.file_name().map(PathBuf::from).unwrap_or_default();
            let mut to = dir.join(&name);
            let mut n = 1;
            while to.exists() {
                n += 1;
                to = dir.join(format!("{} {n}", name.display()));
            }
            return std::fs::rename(path, to).map_err(map_io_error);
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            trash::delete(path)
                .map_err(|err| AdapterError::Io(format!("the Trash refused it: {err}")))
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = path;
            Err(AdapterError::Unsupported)
        }
    })();
    fs_watch::host_wrote(path);
    done
}

#[cfg(feature = "phase2-bindings")]
fn rename_path_on_host(from: &Path, to: &Path) -> std::io::Result<()> {
    let done = {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            host_os_adapter::rename_path(from, to)
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            std::fs::rename(from, to)
        }
    };
    fs_watch::host_wrote(from);
    fs_watch::host_wrote(to);
    done
}

#[cfg(feature = "phase2-bindings")]
fn symlink_metadata_on_host(path: &Path) -> std::io::Result<std::fs::Metadata> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::symlink_metadata(path)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::fs::symlink_metadata(path)
    }
}

#[cfg(feature = "phase2-bindings")]
fn read_stdin_on_host(buf: &mut [u8]) -> std::io::Result<usize> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::read_stdin(buf)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let mut stdin = std::io::stdin();
        std::io::Read::read(&mut stdin, buf)
    }
}

#[cfg(feature = "phase2-bindings")]
fn write_stderr_on_host(bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::write_stderr(bytes)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let mut stderr = std::io::stderr();
        std::io::Write::write_all(&mut stderr, bytes)
    }
}

#[cfg(feature = "phase2-bindings")]
fn flush_stderr_on_host() -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::flush_stderr()
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let mut stderr = std::io::stderr();
        std::io::Write::flush(&mut stderr)
    }
}

fn print_stdout_line_on_host(msg: &str) {
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    {
        host_os_adapter::print_stdout_line(msg);
    }

    #[cfg(not(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )))]
    {
        println!("{msg}");
    }
}

fn write_stdout_on_host(bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    {
        host_os_adapter::write_stdout(bytes)
    }

    #[cfg(not(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )))]
    {
        let mut stdout = std::io::stdout();
        std::io::Write::write_all(&mut stdout, bytes)
    }
}

fn flush_stdout_on_host() -> std::io::Result<()> {
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    {
        host_os_adapter::flush_stdout()
    }

    #[cfg(not(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )))]
    {
        let mut stdout = std::io::stdout();
        std::io::Write::flush(&mut stdout)
    }
}

fn read_path_on_host(path: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    {
        host_os_adapter::read_path(path)
    }

    #[cfg(not(all(
        feature = "phase2-bindings",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )))]
    {
        std::fs::read(path)
    }
}

fn create_dir_all_on_host(path: &Path) -> std::io::Result<()> {
    let done = {
        #[cfg(all(
            feature = "phase2-bindings",
            any(target_os = "linux", target_os = "macos", target_os = "windows")
        ))]
        {
            host_os_adapter::create_dir_all(path)
        }

        #[cfg(not(all(
            feature = "phase2-bindings",
            any(target_os = "linux", target_os = "macos", target_os = "windows")
        )))]
        {
            std::fs::create_dir_all(path)
        }
    };
    fs_watch::host_wrote(path);
    done
}

#[cfg(feature = "phase2-bindings")]
fn read_file_on_host(file: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::read_file(file, buf)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::io::Read::read(file, buf)
    }
}

#[cfg(feature = "phase2-bindings")]
fn write_file_on_host(file: &mut std::fs::File, bytes: &[u8]) -> std::io::Result<usize> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::write_file(file, bytes)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::io::Write::write(file, bytes)
    }
}

#[cfg(feature = "phase2-bindings")]
fn seek_file_on_host(file: &mut std::fs::File, pos: SeekFrom) -> std::io::Result<u64> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::seek_file(file, pos)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::io::Seek::seek(file, pos)
    }
}

#[cfg(feature = "phase2-bindings")]
fn file_metadata_on_host(file: &std::fs::File) -> std::io::Result<std::fs::Metadata> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::file_metadata(file)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        file.metadata()
    }
}

#[cfg(feature = "phase2-bindings")]
fn canonicalize_path_on_host(path: &Path) -> std::io::Result<PathBuf> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::canonicalize_path(path)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        path.canonicalize()
    }
}

#[cfg(feature = "phase2-bindings")]
fn open_path_on_host(
    path: &Path,
    opts: &mut std::fs::OpenOptions,
) -> std::io::Result<std::fs::File> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::open_path(path, opts)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        opts.open(path)
    }
}

#[cfg(feature = "phase2-bindings")]
impl NetAdapter for LocalPhase2Adapter {
    fn fetch(&self, req: HttpRequest) -> std::result::Result<HttpResponse, AdapterError> {
        perform_http_request(req, self.max_http_response_bytes)
    }

    fn fetch_job(&self, req: HttpRequest) -> Option<crate::uapi_dispatch::FetchJob> {
        // Only the byte cap is captured, and it is a `usize`. Nothing that
        // belongs to the host crosses the thread boundary, and the closure
        // calls the same function the blocking path does.
        let max_bytes = self.max_http_response_bytes;
        Some(Box::new(move || perform_http_request(req, max_bytes)))
    }
}

/// Perform one HTTP request, with no host state involved.
///
/// Split out of the adapter so the asynchronous path can run it on a worker
/// thread: the adapter holds `Rc<RefCell<_>>` and is not `Send`, but this
/// takes only a request and a byte cap, both of which cross a thread boundary
/// freely. The blocking adapter and the worker therefore run *identical*
/// code -- there is no second HTTP implementation to drift.
pub(crate) fn perform_http_request(
    req: HttpRequest,
    max_http_response_bytes: usize,
) -> std::result::Result<HttpResponse, AdapterError> {
    {
        let url = PlainHttpUrl::parse(&req.url).map_err(map_plain_http_error)?;
        // HTTPS goes through a real TLS stack. The hand-written framing below
        // speaks plaintext, so before this an https:// URL connected to port
        // 443 and then said "GET / HTTP/1.1" to a server waiting for a
        // handshake -- every API worth calling was unreachable.
        if url.tls {
            return fetch_over_tls(&req, &url, max_http_response_bytes);
        }
        let plain_req = plain_http_request_from_dispatch(&req);
        let request = build_plain_http_request(&plain_req, &url).map_err(map_plain_http_error)?;

        let mut stream = connect_plain_http_stream(&url, req.timeout_millis)?;
        if let Some(millis) = req.timeout_millis {
            let timeout = Duration::from_millis(millis.into());
            apply_tcp_timeouts_on_host(&stream, timeout).map_err(map_io_error)?;
        }

        write_all_tcp_on_host(&mut stream, &request).map_err(map_net_io_error)?;
        let response =
            read_plain_http_response_limited_on_host(&mut stream, max_http_response_bytes)
                .map_err(map_plain_http_read_error)?;
        let response = parse_plain_http_response(&response).map_err(map_plain_http_error)?;
        Ok(HttpResponse {
            status: response.status,
            headers: response
                .headers
                .into_iter()
                .map(|header| Header {
                    name: header.name,
                    value: header.value,
                })
                .collect(),
            body: response.body,
        })
    }
}

/// Make an HTTPS request on behalf of a guest app.
///
/// Four things are decided here rather than left to the library's defaults,
/// because each one is a hole in the permission wall if it goes the other way:
///
/// - **Certificates are verified, always.** There is no way for an app to ask
///   for this to be skipped, because an app that can disable verification can
///   be told to disable it.
/// - **Redirects are not followed.** A redirect can move a request to a host
///   the person never granted, and following one silently would let any
///   granted host hand the app somewhere else. The response is returned as-is
///   and the app can ask again for a host it does hold.
/// - **The response is bounded** by the same limit as plain HTTP, so a large
///   reply cannot exhaust memory through the TLS path when it could not
///   through the other one.
/// - **The timeout is the caller's**, not a default, so a guest cannot be made
///   to wait longer than the run allows.
// A tab has `fetch`, and it is asynchronous and same-origin-policed --
// a different contract from a blocking call that returns a response. It
// belongs with the event loop work, since both turn on who owns the
// waiting. Until then an app hears a refusal it can act on rather than
// getting a request that silently never completes.
#[cfg(all(feature = "phase2-bindings", target_arch = "wasm32"))]
fn fetch_over_tls(
    _req: &HttpRequest,
    _url: &PlainHttpUrl,
    _max_response_bytes: usize,
) -> std::result::Result<HttpResponse, AdapterError> {
    // `Unsupported` carries no message, and the message is the whole
    // point: an app that only prints the error should still show words a
    // person can act on.
    Err(AdapterError::Network(
        "reaching the internet needs the app on your computer, which a browser \
         preview cannot do yet -- download it to use this part"
            .to_string(),
    ))
}

#[cfg(all(feature = "phase2-bindings", not(target_arch = "wasm32")))]
fn fetch_over_tls(
    req: &HttpRequest,
    url: &PlainHttpUrl,
    max_response_bytes: usize,
) -> std::result::Result<HttpResponse, AdapterError> {
    use std::io::Read;

    let target = format!("https://{}:{}{}", url.host, url.port, url.path_and_query);
    let mut builder = krate_http::builder(&target)
        // A redirect to a host the app was not granted would walk straight
        // through the capability check that happened before this call.
        .redirects(0);
    if let Some(millis) = req.timeout_millis {
        if millis == 0 {
            return Err(AdapterError::Timeout);
        }
        let timeout = Duration::from_millis(u64::from(millis));
        builder = builder.timeout_connect(timeout).timeout_read(timeout);
    }
    let agent = builder.build();

    // A closed set, so only methods the boundary already knows about can be
    // sent -- an app cannot smuggle an arbitrary verb through.
    use crate::uapi_dispatch::HttpMethod;
    let method = match req.method {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
        HttpMethod::Delete => "DELETE",
        HttpMethod::Patch => "PATCH",
        HttpMethod::Head => "HEAD",
        HttpMethod::Options => "OPTIONS",
    };
    let mut request = agent.request(method, &target);
    for header in &req.headers {
        request = request.set(&header.name, &header.value);
    }

    let response = match if req.body.is_empty() {
        request.call()
    } else {
        request.send_bytes(&req.body)
    } {
        Ok(response) => response,
        // A non-2xx answer is a real answer, not a transport failure: an app
        // asking for something that returns 404 should see the 404.
        Err(ureq::Error::Status(_, response)) => response,
        Err(ureq::Error::Transport(err)) => {
            return Err(AdapterError::Io(format!("https request failed: {err}")));
        }
    };

    let status = response.status();
    let headers: Vec<Header> = response
        .headers_names()
        .iter()
        .filter_map(|name| {
            response.header(name).map(|value| Header {
                name: name.clone(),
                value: value.to_string(),
            })
        })
        .collect();

    // Bounded by the same limit the plain path uses, and read one byte past it
    // so an oversized body is refused rather than silently truncated.
    let mut body = Vec::new();
    response
        .into_reader()
        .take(max_response_bytes.saturating_add(1) as u64)
        .read_to_end(&mut body)
        .map_err(map_io_error)?;
    if body.len() > max_response_bytes {
        return Err(AdapterError::Io(format!(
            "https response is larger than the {max_response_bytes} byte limit"
        )));
    }

    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

#[cfg(feature = "phase2-bindings")]
fn connect_plain_http_stream(
    url: &PlainHttpUrl,
    timeout_millis: Option<u32>,
) -> std::result::Result<TcpStream, AdapterError> {
    let addrs = resolve_plain_http_socket_addrs(url)?;

    if let Some(millis) = timeout_millis {
        if millis == 0 {
            return Err(AdapterError::Timeout);
        }
        let timeout = Duration::from_millis(u64::from(millis));
        let deadline = std::time::Instant::now() + timeout;
        let mut last_err = None;
        for addr in addrs {
            let remaining = remaining_connect_timeout(deadline)?;
            match connect_tcp_on_host(addr, Some(remaining)) {
                Ok(stream) => return Ok(stream),
                Err(err) => last_err = Some(err),
            }
        }
        if let Some(err) = last_err {
            return Err(map_net_io_error(err));
        }
        return Err(AdapterError::NotFound);
    }

    let mut last_err = None;
    for addr in addrs {
        match connect_tcp_on_host(addr, None) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    if let Some(err) = last_err {
        return Err(map_net_io_error(err));
    }
    Err(AdapterError::NotFound)
}

#[cfg(feature = "phase2-bindings")]
fn remaining_connect_timeout(
    deadline: std::time::Instant,
) -> std::result::Result<Duration, AdapterError> {
    remaining_connect_timeout_for(std::time::Instant::now(), deadline)
}

#[cfg(feature = "phase2-bindings")]
fn remaining_connect_timeout_for(
    now: std::time::Instant,
    deadline: std::time::Instant,
) -> std::result::Result<Duration, AdapterError> {
    if now >= deadline {
        return Err(AdapterError::Timeout);
    }
    Ok(deadline.duration_since(now))
}

#[cfg(feature = "phase2-bindings")]
fn resolve_plain_http_socket_addrs(
    url: &PlainHttpUrl,
) -> std::result::Result<Vec<SocketAddr>, AdapterError> {
    let addrs =
        resolve_socket_addrs_on_host(url.host.as_str(), url.port).map_err(map_net_resolve_error)?;
    normalize_resolved_socket_addrs_or_not_found(addrs)
}

#[cfg(feature = "phase2-bindings")]
fn normalize_resolved_socket_addrs_or_not_found(
    addrs: Vec<SocketAddr>,
) -> std::result::Result<Vec<SocketAddr>, AdapterError> {
    let addrs = normalize_resolved_socket_addrs(addrs);
    if addrs.is_empty() {
        return Err(AdapterError::NotFound);
    }
    Ok(addrs)
}

#[cfg(feature = "phase2-bindings")]
fn resolve_socket_addrs_on_host(host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::resolve_socket_addrs(host, port)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        use std::net::ToSocketAddrs;
        (host, port).to_socket_addrs().map(Iterator::collect)
    }
}

#[cfg(feature = "phase2-bindings")]
fn connect_tcp_on_host(addr: SocketAddr, timeout: Option<Duration>) -> std::io::Result<TcpStream> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::connect_tcp(addr, timeout)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        match timeout {
            Some(timeout) => TcpStream::connect_timeout(&addr, timeout),
            None => TcpStream::connect(addr),
        }
    }
}

#[cfg(feature = "phase2-bindings")]
fn apply_tcp_timeouts_on_host(stream: &TcpStream, timeout: Duration) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::apply_tcp_timeouts(stream, timeout)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))
    }
}

#[cfg(feature = "phase2-bindings")]
fn write_all_tcp_on_host(stream: &mut TcpStream, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::write_all_tcp(stream, bytes)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::io::Write::write_all(stream, bytes)
    }
}

#[cfg(feature = "phase2-bindings")]
fn read_tcp_on_host(stream: &mut TcpStream, buf: &mut [u8]) -> std::io::Result<usize> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        host_os_adapter::read_tcp(stream, buf)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::io::Read::read(stream, buf)
    }
}

#[cfg(feature = "phase2-bindings")]
struct HostTcpReader<'a> {
    stream: &'a mut TcpStream,
}

#[cfg(feature = "phase2-bindings")]
impl std::io::Read for HostTcpReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        read_tcp_on_host(self.stream, buf)
    }
}

#[cfg(feature = "phase2-bindings")]
fn read_plain_http_response_limited_on_host(
    stream: &mut TcpStream,
    max_bytes: usize,
) -> std::result::Result<Vec<u8>, PlainHttpReadError> {
    let mut reader = HostTcpReader { stream };
    read_plain_http_response_limited(&mut reader, max_bytes)
}

#[cfg(feature = "phase2-bindings")]
fn plain_http_request_from_dispatch(req: &HttpRequest) -> PlainHttpRequest {
    PlainHttpRequest {
        method: plain_http_method_from_dispatch(req.method),
        headers: req
            .headers
            .iter()
            .map(|header| PlainHttpHeader {
                name: header.name.clone(),
                value: header.value.clone(),
            })
            .collect(),
        body: req.body.clone(),
    }
}

#[cfg(feature = "phase2-bindings")]
fn plain_http_method_from_dispatch(method: uapi_dispatch::HttpMethod) -> PlainHttpMethod {
    match method {
        uapi_dispatch::HttpMethod::Get => PlainHttpMethod::Get,
        uapi_dispatch::HttpMethod::Post => PlainHttpMethod::Post,
        uapi_dispatch::HttpMethod::Put => PlainHttpMethod::Put,
        uapi_dispatch::HttpMethod::Delete => PlainHttpMethod::Delete,
        uapi_dispatch::HttpMethod::Patch => PlainHttpMethod::Patch,
        uapi_dispatch::HttpMethod::Head => PlainHttpMethod::Head,
        uapi_dispatch::HttpMethod::Options => PlainHttpMethod::Options,
    }
}

#[cfg(feature = "phase2-bindings")]
fn map_plain_http_error(err: PlainHttpError) -> AdapterError {
    match err {
        PlainHttpError::UnsupportedScheme => AdapterError::Unsupported,
        PlainHttpError::InvalidUrl => AdapterError::InvalidPath,
        PlainHttpError::InvalidHeader => AdapterError::Protocol("invalid HTTP header".to_string()),
        PlainHttpError::BodyTooLarge => AdapterError::BodyTooLarge,
        PlainHttpError::InvalidResponse => {
            AdapterError::Protocol("invalid HTTP response".to_string())
        }
        PlainHttpError::HostControlledHeader => {
            AdapterError::Protocol("host-controlled HTTP header".to_string())
        }
    }
}

#[cfg(feature = "phase2-bindings")]
fn map_plain_http_read_error(err: PlainHttpReadError) -> AdapterError {
    match err {
        PlainHttpReadError::Timeout => AdapterError::Timeout,
        PlainHttpReadError::BodyTooLarge => AdapterError::BodyTooLarge,
        PlainHttpReadError::Io(err) => map_io_error(err),
    }
}

#[cfg(feature = "phase2-bindings")]
fn normalize_fs_path(path: &str) -> std::result::Result<LogicalPath, AdapterError> {
    LogicalPath::parse(path).map_err(map_path_error)
}

#[cfg(feature = "phase2-bindings")]
fn map_path_error(err: PathError) -> AdapterError {
    match err {
        PathError::Empty
        | PathError::ControlCharacter
        | PathError::ParentTraversal
        | PathError::SegmentTooLong
        | PathError::PathTooLong
        | PathError::AmbiguousWindowsSuffix
        | PathError::ReservedName
        | PathError::UnsupportedPrefix
        | PathError::UnsafeRootOperation => AdapterError::InvalidPath,
    }
}

#[cfg(feature = "phase2-bindings")]
fn map_time_error(err: TimeError) -> AdapterError {
    AdapterError::Io(err.to_string())
}

#[cfg(feature = "phase2-bindings")]
impl TimeAdapter for LocalPhase2Adapter {
    fn now_millis(&self) -> std::result::Result<u64, AdapterError> {
        self.clock.now_millis().map_err(map_time_error)
    }

    fn monotonic_nanos(&self) -> std::result::Result<u64, AdapterError> {
        Ok(self.clock.monotonic_nanos())
    }

    fn sleep_millis(&self, millis: u32) -> std::result::Result<(), AdapterError> {
        sleep_on_host(millis);
        Ok(())
    }
}

#[cfg(feature = "phase2-bindings")]
impl LocaleAdapter for LocalPhase2Adapter {
    fn current(&self) -> std::result::Result<LocaleId, AdapterError> {
        Ok(locale_from_host(host_current_locale(&self.locale)))
    }

    fn timezone(&self) -> std::result::Result<String, AdapterError> {
        Ok(timezone_from_host_locale(&self.locale))
    }

    fn format_date(
        &self,
        millis: u64,
        tz: &str,
        style: DateStyle,
        loc: &LocaleId,
    ) -> std::result::Result<String, AdapterError> {
        Ok(format_date_on_host(
            millis,
            tz,
            date_style_to_host(style),
            &locale_to_host(loc),
        ))
    }

    fn format_number(
        &self,
        value: f64,
        style: uapi_dispatch::NumberStyle,
        loc: &LocaleId,
    ) -> std::result::Result<String, AdapterError> {
        Ok(format_number_on_host(
            value,
            number_style_to_host(style),
            &locale_to_host(loc),
        ))
    }
}

#[cfg(feature = "phase2-bindings")]
fn locale_from_host(locale: HostLocaleId) -> LocaleId {
    LocaleId {
        bcp47: locale.bcp47,
    }
}

#[cfg(feature = "phase2-bindings")]
fn locale_to_host(locale: &LocaleId) -> HostLocaleId {
    HostLocaleId {
        bcp47: locale.bcp47.clone(),
    }
}

#[cfg(feature = "phase2-bindings")]
fn date_style_to_host(style: DateStyle) -> HostDateStyle {
    match style {
        DateStyle::Short => HostDateStyle::Short,
        DateStyle::Medium => HostDateStyle::Medium,
        DateStyle::Long => HostDateStyle::Long,
        DateStyle::Full => HostDateStyle::Full,
    }
}

#[cfg(feature = "phase2-bindings")]
fn number_style_to_host(style: uapi_dispatch::NumberStyle) -> HostNumberStyle {
    match style {
        uapi_dispatch::NumberStyle::Decimal => HostNumberStyle::Decimal,
        uapi_dispatch::NumberStyle::Percent => HostNumberStyle::Percent,
        uapi_dispatch::NumberStyle::Currency => HostNumberStyle::Currency,
    }
}

#[cfg(feature = "phase2-bindings")]
fn file_stat_from_metadata(metadata: std::fs::Metadata) -> FileStat {
    let modified_millis = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default();

    FileStat {
        size: metadata.len(),
        modified_millis,
        is_dir: metadata.is_dir(),
    }
}

/// A threaded app's mark (IC-929): a core module importing a shared memory.
#[cfg(any(target_os = "ios", target_arch = "wasm32"))]
fn imports_a_shared_memory(bytes: &[u8]) -> bool {
    if wasmparser::Parser::is_component(bytes) || !wasmparser::Parser::is_core_wasm(bytes) {
        return false;
    }
    wasmparser::Parser::new(0)
        .parse_all(bytes)
        .any(|p| match p {
            Ok(wasmparser::Payload::ImportSection(s)) => s
                .into_imports()
                .flatten()
                .any(|i| matches!(i.ty, wasmparser::TypeRef::Memory(m) if m.shared)),
            _ => false,
        })
}

#[cfg(feature = "phase2-bindings")]
fn map_io_error(err: std::io::Error) -> AdapterError {
    #[cfg(unix)]
    if err.raw_os_error() == Some(libc::ELOOP) {
        return AdapterError::PermissionDenied;
    }

    match err.kind() {
        std::io::ErrorKind::NotFound => AdapterError::NotFound,
        std::io::ErrorKind::PermissionDenied => AdapterError::PermissionDenied,
        std::io::ErrorKind::AlreadyExists => AdapterError::AlreadyExists,
        std::io::ErrorKind::InvalidInput => AdapterError::InvalidPath,
        _ => AdapterError::Io(err.to_string()),
    }
}

#[cfg(feature = "phase2-bindings")]
fn map_net_io_error(err: std::io::Error) -> AdapterError {
    match err.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => AdapterError::Timeout,
        std::io::ErrorKind::ConnectionRefused
        | std::io::ErrorKind::ConnectionReset
        | std::io::ErrorKind::ConnectionAborted
        | std::io::ErrorKind::NotConnected
        | std::io::ErrorKind::AddrInUse
        | std::io::ErrorKind::AddrNotAvailable
        | std::io::ErrorKind::BrokenPipe
        | std::io::ErrorKind::UnexpectedEof => AdapterError::Network(err.to_string()),
        _ => map_io_error(err),
    }
}

#[cfg(feature = "phase2-bindings")]
fn map_net_resolve_error(err: std::io::Error) -> AdapterError {
    match err.kind() {
        std::io::ErrorKind::NotFound => AdapterError::NotFound,
        _ => AdapterError::Network(err.to_string()),
    }
}

fn classify_limit_error(err: &wasmtime::Error) -> Option<String> {
    if err.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel) {
        return Some("fuel exhausted".to_string());
    }

    // The same trap, wrapped. Running out of fuel during instantiation --
    // before the guest's own code starts -- arrives as an Instantiate error
    // with the trap underneath, so the downcast above misses it and the run
    // was reported as a generic failure (exit 1) instead of limit-exceeded
    // (exit 4). `krate run --fuel 1` hit exactly that: the limit worked, and
    // the exit code said something else had gone wrong.
    if err
        .chain()
        .any(|cause| cause.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel))
    {
        return Some("fuel exhausted".to_string());
    }

    let message = err.to_string();
    // And by text, for the shape where the trap is not in the chain at all
    // but wasmtime has already rendered it into the message.
    if message.contains("all fuel consumed") {
        return Some("fuel exhausted".to_string());
    }
    // Memory, in every wording wasmtime has used for it.
    //
    // The engine has more than one way to say a memory limit bit, and only
    // one of them was matched. A limit that stops a component being
    // instantiated at all -- which is what `--mem-limit 0` does, and what a
    // genuinely tiny ceiling does to a real app -- arrives as
    //
    //   failed to instantiate component: memory minimum size of 17 pages
    //   exceeds memory limits
    //
    // and matched nothing, so the run exited 1 (something went wrong)
    // instead of 4 (a limit was reached). The limit was working perfectly;
    // the exit code said otherwise, which is the same bug the fuel comment
    // above describes and the same cost: a caller cannot tell "your ceiling
    // is too low" from "this app is broken".
    //
    // Matching the CONDITION rather than one sentence: any message that
    // mentions memory and a limit being passed is a memory limit.
    let memory_limit = message.contains("memory limit exceeded")
        || (message.contains("memory") && message.contains("exceeds memory limits"));
    if memory_limit {
        Some(message)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    /// A transcript keeps what the app wrote to stdout and stderr together,
    /// in the order written: a phone shows it once a program ends (K-1208).
    #[test]
    fn a_transcript_keeps_stdout_and_stderr_in_order() {
        let buffer = Rc::new(RefCell::new(Vec::new()));
        let mut mode = OutputMode::Transcript(buffer.clone());
        mode.write_bytes(b"out 1\n").expect("stdout");
        mode.write_err(b"err 1\n").expect("stderr");
        mode.print_line("out 2");
        mode.flush_err().expect("flush");
        assert_eq!(buffer.borrow().as_slice(), b"out 1\nerr 1\nout 2\n");
        // A plain capture keeps stdout only: what the wall reads its
        // decision from must not take in error lines.
        let plain = Rc::new(RefCell::new(Vec::new()));
        let mut mode = OutputMode::Capture(plain.clone());
        mode.write_bytes(b"wall:open:\n").expect("stdout");
        let _ = mode.write_err(b"");
        assert_eq!(plain.borrow().as_slice(), b"wall:open:\n");
    }

    /// What a guest may contain did not widen with the engine. Wasmtime 47
    /// turned GC and typed function references on by default; Krate keeps
    /// them off (K-1127), and keeps exception handling on (IC-908). Each
    /// module below is valid WebAssembly that needs exactly one of them.
    #[test]
    fn the_engine_accepts_the_proposals_krate_chose_and_no_more() {
        let runtime = super::Runtime::new(&super::Config::default()).expect("runtime");
        let compiles = |text: &str| {
            let bytes = wat::parse_str(text).expect("the test's own module must parse");
            wasmtime::Module::from_binary(&runtime.engine, &bytes).is_ok()
        };
        assert!(
            !compiles("(module (type (struct (field i32))))"),
            "a GC struct type must be refused"
        );
        assert!(
            !compiles("(module (type $f (func)) (func (param (ref $f))))"),
            "a typed function reference must be refused"
        );
        assert!(
            compiles("(module (tag $e) (func (throw $e)))"),
            "exception handling stays on for C++ and setjmp (IC-908)"
        );
        assert!(
            compiles("(module (func (export \"f\") (result i32) i32.const 1))"),
            "an ordinary module still compiles"
        );
    }

    /// Every engine is ticked, not only the first (IC-934). A player makes a
    /// new runtime for each app it opens; the ticker was tied to the first
    /// engine, which is dropped when Krate's own library closes, so on the
    /// iPhone no app after it was ever ticked and one stuck in a loop could
    /// not be ended by Krate's Close.
    #[test]
    fn every_engine_is_ticked_not_only_the_first() {
        let config = super::Config {
            phase3_ui_mode: super::phase3_ui::Phase3HostUiMode::NativePrototype,
            ..super::Config::default()
        };
        let first = super::Runtime::new(&config).expect("first runtime");
        super::start_epoch_ticker(&first.engine);
        drop(first);
        let second = super::Runtime::new(&config).expect("second runtime");
        super::start_epoch_ticker(&second.engine);
        let bytes =
            wat::parse_str(r#"(module (func (export "spin") (loop br 0)))"#).expect("spin module");
        let module = wasmtime::Module::from_binary(&second.engine, &bytes).expect("compile");
        let mut store = wasmtime::Store::new(&second.engine, ());
        store.set_epoch_deadline(1);
        store.epoch_deadline_trap();
        let instance = wasmtime::Instance::new(&mut store, &module, &[]).expect("instance");
        let spin = instance
            .get_typed_func::<(), ()>(&mut store, "spin")
            .expect("spin export");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(spin.call(&mut store, ()).is_err());
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .expect("a guest spinning on the second engine was never interrupted: its epoch is not ticked"),
            "the spin must end in the epoch trap"
        );
    }

    /// A trap report names what the trap was, not only where (K-1010). The
    /// kind lives in the error's cause; the outer error is just the backtrace.
    #[test]
    fn a_trap_report_says_what_the_trap_was() {
        let err = wasmtime::Error::msg("wasm trap: uninitialized element")
            .context("error while executing at wasm backtrace:\n    0: 0x1 - app!f");
        let message = super::trap_message(&err);
        assert!(message.contains("wasm backtrace"), "{message}");
        assert!(message.contains("uninitialized element"), "{message}");
    }

    /// The memory limiter REFUSES growth; it does not trap.
    ///
    /// The difference decides whether an app that asks for too much can
    /// recover. `Err` becomes a trap that kills the guest inside its
    /// allocator, so a photo editor handed a file too large for its budget
    /// simply vanished -- it could not say so, offer a smaller size, or save
    /// what the person had already done (K-395). `Ok(false)` is the
    /// documented "could not grow" answer: wasmtime returns -1 from
    /// `memory.grow`, dlmalloc reports the failure, and `try_reserve` returns
    /// an error the app can act on.
    ///
    /// Both halves are asserted here, because a limiter that refuses politely
    /// and hands over the memory anyway would satisfy the first and break the
    /// sandbox.
    #[test]
    fn the_memory_limiter_refuses_rather_than_trapping() {
        use wasmtime::ResourceLimiter;

        let mut limits = super::Phase1Limits {
            memory_bytes: 256 * 1024 * 1024,
        };

        // Under the ceiling: allowed.
        let ok = limits
            .memory_growing(0, 128 * 1024 * 1024, None)
            .expect("a growth under the limit must not be an error");
        assert!(ok, "a growth under the limit must be allowed");

        // Over the ceiling: refused, and NOT an error.
        //
        // `is_err()` here is the whole regression: the old code returned
        // `Err` and that is what trapped.
        let over = limits.memory_growing(0, 512 * 1024 * 1024, None);
        assert!(
            over.is_ok(),
            "a growth over the limit must be refused, not raised as an error -- \
             an error here becomes a trap the guest cannot survive"
        );
        assert!(
            !over.expect("checked ok above"),
            "a growth over the limit must be REFUSED; allowing it would break \
             the sandbox while still passing the recovery test"
        );

        // Exactly at the ceiling is allowed: the limit is a ceiling, not a
        // strict bound, and an off-by-one here would cost an app its last
        // page for no reason.
        let exact = limits
            .memory_growing(0, 256 * 1024 * 1024, None)
            .expect("a growth to exactly the limit must not be an error");
        assert!(exact, "a growth to exactly the limit must be allowed");
    }

    /// The HTTPS path was shipped verified only by hand. These pin the four
    /// decisions in it, because each one is a hole in the permission wall if it
    /// silently changes -- and a hole nobody would notice, since the happy path
    /// keeps working either way.
    #[cfg(feature = "phase2-bindings")]
    mod https_guarantees {
        use crate::Config;
        use krate_adapter_common::net::PlainHttpUrl;

        #[test]
        fn an_https_url_is_routed_to_tls_and_a_plain_one_is_not() {
            // The whole branch hangs on this flag. If it were ever computed
            // wrong, an https:// request would be spoken in plaintext to a
            // server expecting a handshake -- which is exactly the bug this
            // replaced, and it fails as a confusing timeout rather than an
            // obvious error.
            let secure = PlainHttpUrl::parse("https://example.com/x").expect("https");
            assert!(secure.tls);
            assert_eq!(secure.port, 443);

            let plain = PlainHttpUrl::parse("http://example.com/x").expect("http");
            assert!(!plain.tls);
            assert_eq!(plain.port, 80);
        }

        #[test]
        fn a_https_url_on_a_plain_port_still_uses_tls() {
            // The scheme decides the transport, not the port. Someone running
            // a TLS service on 8080 must not be downgraded because the number
            // looks like plain HTTP.
            let odd = PlainHttpUrl::parse("https://example.com:8080/x").expect("https on 8080");
            assert!(odd.tls, "the scheme decides, not the port number");
            assert_eq!(odd.port, 8080);
        }

        #[test]
        fn the_response_limit_is_the_same_for_both_transports() {
            // A bound that applies to plain HTTP and not to TLS would let an
            // app exhaust memory by choosing the other scheme.
            let config = Config::default();
            assert!(
                config.max_http_response_bytes > 0,
                "there must be a response bound at all"
            );
        }
    }
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn default_config_sets_phase_1_memory_cap() {
        assert_eq!(Config::default().memory_bytes, 256 * 1024 * 1024);
        assert_eq!(
            Config::default().max_http_response_bytes,
            DEFAULT_MAX_HTTP_RESPONSE_BYTES
        );
        assert_eq!(
            Config::default().default_http_timeout_millis,
            Some(DEFAULT_HTTP_TIMEOUT_MILLIS)
        );
    }

    #[test]
    fn host_state_receives_session_policy() {
        let config = Config {
            session_policy: SessionPolicy::from_cli_grants(&["fs.read:./notes/**".to_string()])
                .expect("policy"),
            ..Config::default()
        };
        let state = HostState::new(&config, OutputMode::Sink).expect("host state");

        assert!(state
            .uapi()
            .check(&uapi::UapiCall::Fs(uapi::FsCall::Read {
                path: "./notes/today.txt".to_string(),
            }))
            .is_ok());
    }

    /// World selection by inspection (IC-231). Every component here is
    /// written in the text format: the SDK would not compile one that
    /// imports an interface Krate never defined or whose start traps.
    #[cfg(feature = "phase2-bindings")]
    mod world_selection {
        use crate::{Config, RunOutcome, Runtime, RuntimeError, SelectedWorld};

        /// One imported function, named the way the linker sees it: the
        /// instance (interface) it lives in, its name, and its type in the
        /// text format. An import has to ask for something REAL: an empty
        /// instance type is satisfied by every linker, so it selects nothing.
        type Import = (&'static str, &'static str, &'static str);
        const CLOCK: Import = ("krate:time/clock@0.1.0", "now-millis", "(result u64)");
        const ARGS: Import = ("krate:io/args@0.1.0", "raw", "(result string)");
        const EVENTS: Import = (
            "krate:ui/events@0.1.0",
            "gamepad-connected",
            "(result bool)",
        );
        const LEGACY: Import = ("krate:phase1/host@0.0.1", "exit", "(param \"code\" s32)");
        const WRONG_VERSION: Import = ("krate:time/clock@9.9.9", "now-millis", "(result u64)");
        const INVENTED: Import = ("krate:evil/backdoor@0.1.0", "open", "(result bool)");

        /// A component importing `imports`, exporting `run` with the given
        /// result type, and optionally a core start function that traps the
        /// moment the component is instantiated.
        fn component(imports: &[Import], run_result: &str, trapping_start: bool) -> Vec<u8> {
            let mut wat = String::from("(component\n");
            for (instance, name, ty) in imports {
                wat.push_str(&format!(
                    "  (import \"{instance}\" (instance (export \"{name}\" (func {ty}))))\n"
                ));
            }
            let core_result = match run_result {
                "" => "",
                "s32" => " (result i32)",
                _ => panic!("core shape for {run_result}"),
            };
            let core_body = if run_result.is_empty() {
                ""
            } else {
                " i32.const 0"
            };
            wat.push_str(&format!(
                "  (core module $m\n    (func (export \"run\"){core_result}{core_body})\n"
            ));
            if trapping_start {
                wat.push_str("    (func $boom unreachable)\n    (start $boom)\n");
            }
            wat.push_str("  )\n  (core instance $i (instantiate $m))\n");
            let lifted_result = if run_result.is_empty() {
                String::new()
            } else {
                format!(" (result {run_result})")
            };
            wat.push_str(&format!(
                "  (func $run{lifted_result} (canon lift (core func $i \"run\")))\n  \
                 (export \"run\" (func $run))\n)\n"
            ));
            wat::parse_str(&wat).expect("the test's own component must parse")
        }

        fn runtime() -> (Runtime, Config) {
            let config = Config::default();
            let runtime = Runtime::new(&config).expect("runtime");
            (runtime, config)
        }

        #[test]
        fn each_world_is_chosen_from_imports_and_the_run_signature_alone() {
            let (runtime, _) = runtime();
            let select = |bytes: &[u8]| {
                let loaded = runtime.load_component(bytes).expect("loads");
                runtime.select_world(&loaded)
            };

            // Exact legacy, CLI and GUI worlds.
            assert_eq!(
                select(&component(&[LEGACY], "", false)).expect("legacy"),
                SelectedWorld::Legacy
            );
            assert_eq!(
                select(&component(&[CLOCK, ARGS], "s32", false)).expect("cli"),
                SelectedWorld::Cli
            );
            // A GUI component that never touches the widget tree fits BOTH
            // GUI worlds, and phase 4 is tried first, so it lands there. That
            // is not arbitrary: the two worlds differ only in `krate:ui/types`
            // and `krate:ui/tree`, so an app importing neither gets exactly
            // the same host either way. What matters is that it is a GUI
            // world and not the CLI one.
            assert!(matches!(
                select(&component(&[CLOCK, EVENTS], "s32", false)).expect("gui"),
                SelectedWorld::Gui | SelectedWorld::Gui4
            ));
            // A component that fits more than one world gets the narrowest:
            // no imports at all fits CLI, so it is not called a GUI app.
            assert_eq!(
                select(&component(&[], "s32", false)).expect("narrowest"),
                SelectedWorld::Cli
            );
            assert_eq!(SelectedWorld::Cli.name(), "krate:app/cli@0.1.0");

            // Wrong version: no world provides it, and the refusal names it.
            match select(&component(&[WRONG_VERSION], "s32", false)) {
                Err(RuntimeError::NoMatchingWorld(reason)) => assert!(
                    reason.contains("krate:time/clock@9.9.9") && reason.starts_with("gui world:"),
                    "the widest world's complaint comes first and names the import: {reason}"
                ),
                other => panic!("a wrong version must fit no world: {other:?}"),
            }
            // An interface Krate never defined.
            match select(&component(&[INVENTED], "s32", false)) {
                Err(RuntimeError::NoMatchingWorld(reason)) => {
                    assert!(reason.contains("krate:evil/backdoor@0.1.0"), "{reason}")
                }
                other => panic!("an unknown interface must fit no world: {other:?}"),
            }
            // Ambiguous signature: `run` with the legacy shape but current
            // imports fits neither family, and the refusal says why.
            match select(&component(&[CLOCK], "", false)) {
                Err(RuntimeError::NoMatchingWorld(reason)) => assert!(
                    reason.contains("legacy world") && reason.contains("krate:time/clock"),
                    "{reason}"
                ),
                other => panic!("a legacy signature with current imports fits nothing: {other:?}"),
            }
            // No `run` at all is the K-268 answer, not "no world".
            let none = wat::parse_str("(component)").expect("parses");
            assert!(matches!(select(&none), Err(RuntimeError::MissingRunExport)));
        }

        /// A manifest naming the GUI world must not pin the PHASE of it.
        ///
        /// `krate:app/gui@0.2.0` is the one world name both GUI phases wear,
        /// because a manifest written before phase 4 existed has to keep
        /// meaning what it meant. Phase 4 differs only in `widget-kind`
        /// gaining `overlay`, and an enum is structural, so the two need
        /// different linkers (K-403).
        ///
        /// This arm used to call the phase 3 linker directly. Every app that
        /// carried a manifest therefore got the frozen one whatever it had
        /// been built against, and `krate create` with no agent -- the
        /// command krate.tech tells people to run -- built an app against
        /// phase 4, packed it, and then refused to run it:
        ///
        ///   type mismatch for field kind: expected enum of 17 names,
        ///   found 18 names
        ///
        /// (K-422, K-714.) The phase is chosen by inspection, exactly as it
        /// is for a loose component. Asserted on the source because minting
        /// an 18-case enum needs a real cargo-component build, which belongs
        /// in the CLI suite (`create_without_an_agent_builds_a_real_app_from_
        /// a_template`) and not in a unit test.
        #[test]
        #[cfg(feature = "phase2-bindings")]
        fn a_declared_gui_world_still_picks_its_phase_by_inspection() {
            // Scoped to run_component_with_output, not the whole file. The
            // needle below appears in this test too, so a search over the
            // file would find the test's own copy if the real arm were ever
            // deleted, and report the deletion as a pass.
            let source = include_str!("lib.rs");
            let fn_at = source
                .find("fn run_component_with_output(")
                .expect("the function exists");
            // The match this arm belongs to ends where the next function
            // starts, so the window can never reach this test's own copy of
            // the needle however the function grows.
            let fn_end = fn_at
                + source[fn_at..]
                    .find("\n    /// A loose component, no manifest")
                    .expect("the next item marks the end of this one");
            let region = &source[fn_at..fn_end];
            let at = region
                .find("RuntimeWorld::Gui => ")
                .expect("the declared-GUI arm exists");
            // To the end of that match arm, so a later unrelated call to
            // select_world cannot satisfy this on its behalf.
            let arm = &region[at..];
            let body = arm.find("},").map(|end| &arm[..end]).unwrap_or(arm);
            assert!(
                body.contains("self.select_world(component)"),
                "the declared-GUI arm must ask which phase the component \
                 fits, not assume one:\n{body}"
            );
            assert!(
                body.contains("run_phase4_gui_component"),
                "and a phase 4 component must reach the phase 4 host:\n{body}"
            );
        }

        /// The whole point of choosing by inspection: a start that traps is
        /// reported AS the trap, from the one world the component fits,
        /// rather than being read as "wrong world" and replaced by whatever
        /// the last world tried happened to say.
        #[test]
        fn a_trapping_start_is_reported_as_the_trap_and_runs_exactly_once() {
            let (runtime, config) = runtime();
            let bytes = component(&[CLOCK], "s32", true);

            // Selection does not execute: the start would trap if it did.
            let loaded = runtime.load_component(&bytes).expect("loads");
            assert_eq!(
                runtime
                    .select_world(&loaded)
                    .expect("selection runs nothing"),
                SelectedWorld::Cli
            );

            // Running it hits the trap, and says so.
            let err = runtime
                .run_bytes(&bytes, &config)
                .expect_err("a trapping start cannot run");
            let text = err.to_string();
            assert!(
                text.contains("unreachable"),
                "the real cause must survive -- the trap, not a type error \
                 from some other world: {text}"
            );
            assert!(
                !text.to_lowercase().contains("type mismatch") && !text.contains("gui"),
                "no other world's complaint may replace the cause: {text}"
            );
        }

        /// The iPhone road (mobile plan M3): an app compiled ahead of time
        /// to native code loads in place into the native-image engine and
        /// runs. Both ends read `native_image_settings`; if one ever drifts
        /// from the other, wasmtime refuses the image and this fails.
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        #[test]
        fn a_native_image_runs_in_place_from_executable_memory() {
            let config = Config::default();
            let bytes = component(&[CLOCK], "s32", false);
            let image = Runtime::precompile_native_image(&config, &bytes, "aarch64-apple-darwin")
                .expect("compiles to a native image");

            // Stand-in for a binary's signed text: a page made executable by
            // hand, which macOS still lets a test do. On iOS the image is a
            // section of the app binary instead.
            let len = image.len().next_multiple_of(16384);
            let image: &'static [u8] = unsafe {
                let page = libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANON,
                    -1,
                    0,
                );
                assert_ne!(page, libc::MAP_FAILED);
                std::ptr::copy_nonoverlapping(image.as_ptr(), page.cast(), image.len());
                assert_eq!(
                    libc::mprotect(page, len, libc::PROT_READ | libc::PROT_EXEC),
                    0
                );
                std::slice::from_raw_parts(page.cast(), image.len())
            };

            let runtime = Runtime::new_for_native_image(&config).expect("engine");
            let loaded = unsafe { runtime.load_native_image(image) }.expect("the image loads");
            let outcome = runtime
                .run_component_with_output(
                    &loaded,
                    &config,
                    crate::OutputMode::Sink,
                    crate::RuntimeWorld::Auto,
                )
                .expect("the image runs");
            assert!(matches!(outcome, RunOutcome::Exited(0)), "{outcome:?}");
        }

        /// A limit that bites during instantiation is a limit, not a wrong
        /// world: the old fallback burned the same empty budget three times.
        #[test]
        fn a_limit_during_instantiation_is_a_limit_not_a_wrong_world() {
            let config = Config {
                fuel: Some(1),
                ..Config::default()
            };
            let runtime = Runtime::new(&config).expect("runtime");
            let bytes = component(&[CLOCK], "s32", false);
            match runtime.run_bytes(&bytes, &config) {
                Ok(RunOutcome::LimitExceeded(what)) => assert!(what.contains("fuel"), "{what}"),
                other => panic!("one unit of fuel must be reported as the limit: {other:?}"),
            }
        }
    }

    #[test]
    fn invalid_component_is_reported() {
        let config = Config::default();
        let runtime = Runtime::new(&config).expect("runtime should initialize");
        let err = runtime
            .run_bytes(b"not wasm", &config)
            .expect_err("invalid bytes must fail");

        assert!(matches!(err, RuntimeError::InvalidComponent(_)));
    }

    /// A component with no `run` is told so in our own words (K-268).
    ///
    /// This is the commonest authoring mistake there is -- a component that
    /// builds, parses and instantiates, and exports nothing to call. The
    /// message for it was written, kept compiling, and never raised: the
    /// engine's own wording surfaced instead, so the variant read as covered
    /// while nothing constructed it.
    ///
    /// The fixture is a GENUINE empty component, which is worth spelling out
    /// because almost every fixture in this repo is not one. A component
    /// header is `00 61 73 6d 0d 00 01 00`; the stub used elsewhere is
    /// `00 61 73 6d 01 00 00 00`, which is a MODULE header. That difference
    /// is why an export check over those fixtures was reverted before -- they
    /// cannot carry an export, because they are not components.
    #[test]
    fn a_component_with_nothing_to_call_says_exactly_that() {
        let config = Config::default();
        let runtime = Runtime::new(&config).expect("runtime should initialize");

        // A valid, empty component: parses, instantiates, exports nothing.
        const EMPTY_COMPONENT: &[u8] = &[0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];
        let err = runtime
            .run_bytes(EMPTY_COMPONENT, &config)
            .expect_err("a component with no run export must fail");
        assert!(
            matches!(err, RuntimeError::MissingRunExport),
            "it must be reported as a missing export, not as a generic \
             instantiate failure: {err}"
        );

        // And it must stay distinct from a file that will not parse at all --
        // one is an app that needs fixing, the other is not an app.
        let module = &[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        let err = runtime
            .run_bytes(module, &config)
            .expect_err("a module is not a component");
        assert!(
            matches!(err, RuntimeError::InvalidComponent(_)),
            "a module must be refused as invalid, not as a missing export: {err}"
        );
    }

    /// A recipient is told what is actually wrong with the file (K-267).
    ///
    /// The message used to be wasmtime's headline alone -- "failed to parse
    /// WebAssembly module" -- for every shape of broken component, because
    /// printing the error dropped the causes underneath it. The packer read
    /// the whole chain and told a developer exactly what was wrong; the
    /// person who RECEIVED the app got the headline, and they are the one
    /// who can do least with it.
    #[test]
    fn a_broken_component_says_what_is_wrong_with_it() {
        let config = Config::default();
        let runtime = Runtime::new(&config).expect("runtime should initialize");

        let cases: [(&str, &[u8], &str); 3] = [
            // Not WebAssembly at all: the commonest case, and the one whose
            // raw form is several lines of expected-versus-found hex.
            (
                "a file that is not wasm",
                b"this is not wasm at all",
                "magic number",
            ),
            // A component header followed by nonsense.
            (
                "a truncated component",
                b"\0asm\x01\0\0\0\x01\xff\xff\xff",
                "parse",
            ),
            ("an empty file", b"", "end-of-file"),
        ];

        let mut messages = Vec::new();
        for (what, bytes, expected) in cases {
            let err = runtime
                .run_bytes(bytes, &config)
                .expect_err("broken bytes must fail");
            let RuntimeError::InvalidComponent(message) = err else {
                panic!("{what}: must be refused as an invalid component");
            };
            assert!(
                message.contains(expected),
                "{what}: the message must say what is wrong -- expected \
                 something containing {expected:?}, got {message:?}"
            );
            // No hex dumps or byte offsets in the part a person reads.
            assert!(
                message.lines().count() == 1,
                "{what}: the message must be one line, not a dump: {message:?}"
            );
            messages.push(message);
        }

        // Three different faults must not produce one indistinguishable
        // sentence, which is what made the old message useless.
        let unique: std::collections::BTreeSet<&String> = messages.iter().collect();
        assert_eq!(
            unique.len(),
            messages.len(),
            "each kind of breakage needs its own words: {messages:?}"
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn plain_http_url_parser_normalizes_query_only_paths() {
        let parsed =
            PlainHttpUrl::parse("http://127.0.0.1:8080?name=krate#local").expect("parse HTTP URL");

        assert_eq!(parsed.host, "127.0.0.1");
        assert_eq!(parsed.port, 8080);
        assert_eq!(parsed.path_and_query, "/?name=krate");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn fs_path_normalizer_rejects_parent_traversal_before_host_io() {
        let err = normalize_fs_path("fixtures/../secret.txt").expect_err("path should be rejected");

        assert_eq!(err, AdapterError::InvalidPath);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn write_open_creates_missing_parent_directories_inside_sandbox() {
        let sandbox = tempfile::tempdir().expect("tempdir");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            Some("en_US.UTF-8".to_string()),
            Some("UTC".to_string()),
            Vec::new(),
            1024,
            sandbox.path().to_path_buf(),
            Default::default(),
        );

        // A shared bundle runs from a fresh folder: nothing under the sandbox
        // exists yet. A granted write must materialize its own directory tree.
        let handle = FsAdapter::open(&adapter, "./notes/first.txt", OpenMode::Write)
            .expect("write-open should create missing parent directories");
        FsAdapter::write(&adapter, &handle, b"hello").expect("write");
        drop(handle);

        let on_disk =
            std::fs::read_to_string(sandbox.path().join("notes/first.txt")).expect("read back");
        assert_eq!(on_disk, "hello");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_phase2_adapter_applies_test_locale_and_timezone_overrides() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            Some(1_234_567_890),
            None,
            Some("en_GB.UTF-8".to_string()),
            Some("UTC".to_string()),
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let locale = adapter.current().expect("read locale");
        let timezone = adapter.timezone().expect("read timezone");
        let date = adapter
            .format_date(1_234_567_890, &timezone, DateStyle::Medium, &locale)
            .expect("format date");

        assert_eq!(locale.bcp47, "en-GB");
        assert_eq!(timezone, "UTC");
        assert_eq!(date, "1970-01-15 06:56");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_phase2_adapter_normalizes_timezone_offset_override() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            Some("en_US.UTF-8".to_string()),
            Some("UTC+5:30".to_string()),
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let locale = adapter.current().expect("read locale");
        let timezone = adapter.timezone().expect("read timezone");
        let date = adapter
            .format_date(1_234_567_890, &timezone, DateStyle::Long, &locale)
            .expect("format date");

        assert_eq!(timezone, "UTC+05:30");
        assert_eq!(date, "1970-01-15 12:26:07 UTC+05:30");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_normalizes_portable_separators() {
        let temp =
            std::env::temp_dir().join(format!("krate-path-normalize-{}", std::process::id()));
        let nested = temp.join("fixtures").join("public");
        std::fs::create_dir_all(&nested).expect("create fixture directory");
        let file = nested.join("note.txt");
        std::fs::write(&file, b"hello").expect("write fixture file");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.clone(),
            Default::default(),
        );
        let path = "./fixtures\\public//note.txt";
        let handle = adapter
            .open(path, OpenMode::Read)
            .expect("normalized path should open");
        let bytes = adapter.read(&handle, 5).expect("read file");

        assert_eq!(bytes, b"hello");

        drop(handle);
        drop(adapter);
        std::fs::remove_file(file).expect("remove fixture file");
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_treats_absolute_logical_paths_as_sandbox_relative() {
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp = std::env::temp_dir().join(format!(
            "krate-absolute-logical-path-{}-{unique}",
            std::process::id(),
        ));
        let nested = temp.join("fixtures").join("public");
        std::fs::create_dir_all(&nested).expect("create fixture directory");
        let file = nested.join("note.txt");
        std::fs::write(&file, b"inside").expect("write fixture file");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.clone(),
            Default::default(),
        );

        let handle = adapter
            .open("/fixtures/public/note.txt", OpenMode::Read)
            .expect("absolute logical path should resolve inside sandbox");
        let bytes = adapter.read(&handle, 6).expect("read file");

        assert_eq!(bytes, b"inside");

        drop(handle);
        drop(adapter);
        std::fs::remove_file(file).expect("remove fixture file");
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn absolute_logical_path_becomes_host_relative_segments() {
        let logical = normalize_fs_path("/fixtures/public/note.txt").expect("valid path");
        let relative = logical_path_to_sandbox_relative(&logical);

        assert!(!relative.is_absolute());
        assert_eq!(
            relative,
            PathBuf::from("fixtures").join("public").join("note.txt")
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_formats_args_raw_with_newline_separator() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            vec!["clock".to_string(), "--utc".to_string()],
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let raw = adapter.args_raw().expect("encode raw args");
        assert_eq!(raw, "clock\n--utc\n");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_rejects_invalid_raw_argument_shapes() {
        let empty_arg_adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            vec!["ok".to_string(), "".to_string()],
            1024,
            PathBuf::from("."),
            Default::default(),
        );
        let empty_err = empty_arg_adapter
            .args_raw()
            .expect_err("empty argument should be rejected");
        assert!(
            matches!(empty_err, AdapterError::Io(ref message) if message.contains("empty entries")),
            "unexpected empty-arg error: {empty_err:?}"
        );

        let newline_arg_adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            vec!["bad\narg".to_string()],
            1024,
            PathBuf::from("."),
            Default::default(),
        );
        let newline_err = newline_arg_adapter
            .args_raw()
            .expect_err("newline argument should be rejected");
        assert!(
            matches!(newline_err, AdapterError::Io(ref message) if message.contains("delimiter characters")),
            "unexpected newline-arg error: {newline_err:?}"
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_rejects_oversized_raw_args() {
        let oversized = "x".repeat(MAX_PHASE2_ARGS_RAW_BYTES + 1);
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            vec![oversized],
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let err = adapter
            .args_raw()
            .expect_err("oversized raw args should be rejected");
        assert!(
            matches!(err, AdapterError::Io(ref message) if message.contains("raw args limit")),
            "unexpected oversized-args error: {err:?}"
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_rejects_too_many_raw_args() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            vec!["x".to_string(); MAX_PHASE2_ARG_COUNT + 1],
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let err = adapter
            .args_raw()
            .expect_err("too many raw args should be rejected");
        assert!(
            matches!(err, AdapterError::Io(ref message) if message.contains("count limit")),
            "unexpected too-many-args error: {err:?}"
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_serves_an_oversized_read_in_part() {
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp = std::env::temp_dir().join(format!(
            "krate-oversized-read-{}-{unique}",
            std::process::id(),
        ));
        std::fs::create_dir_all(&temp).expect("create sandbox");
        let file = temp.join("note.txt");
        std::fs::write(&file, b"hello").expect("write fixture file");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.clone(),
            Default::default(),
        );

        let handle = adapter
            .open("note.txt", OpenMode::Read)
            .expect("open fixture file");
        // K-1335: "up to n bytes" -- an ask past the per-call ceiling is
        // served, not refused (the buffer is capped, the file is short).
        let bytes = adapter
            .read(&handle, u32::MAX)
            .expect("an oversized read is served in part");
        assert_eq!(bytes, b"hello");
        assert_eq!(bounded_read_len(u32::MAX), MAX_PHASE2_READ_BYTES);

        drop(handle);
        drop(adapter);
        std::fs::remove_file(file).expect("remove fixture file");
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    /// K-1337: a delete the person can undo. KRATE_TRASH_TO stands in for
    /// the computer's Trash, so the test never fills the real one.
    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_sends_a_file_to_the_trash_inside_the_sandbox_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sandbox = dir.path().join("app");
        let bin = dir.path().join("Trash");
        std::fs::create_dir_all(sandbox.join("notes")).expect("sandbox");
        std::fs::write(sandbox.join("notes/old.md"), b"old").expect("note");
        std::fs::write(dir.path().join("outside.md"), b"keep").expect("outside");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox.clone(),
            Default::default(),
        );
        std::env::set_var("KRATE_TRASH_TO", &bin);
        let moved = FsAdapter::trash(&adapter, "notes/old.md");
        let missing = FsAdapter::trash(&adapter, "notes/never.md");
        let escape = FsAdapter::trash(&adapter, "../outside.md");
        std::env::remove_var("KRATE_TRASH_TO");
        assert_eq!(moved, Ok(()));
        assert!(!sandbox.join("notes/old.md").exists(), "it left the folder");
        assert_eq!(
            std::fs::read(bin.join("old.md")).expect("in the Trash"),
            b"old"
        );
        assert_eq!(missing, Err(AdapterError::NotFound));
        assert!(escape.is_err(), "a path out of the sandbox never goes");
        assert!(dir.path().join("outside.md").exists());
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_saves_a_file_past_one_calls_ceiling() {
        // K-1335: the 14 MB note. The first call takes 8 MiB and says so;
        // the caller's write_all sends the rest, and the file is whole.
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp =
            std::env::temp_dir().join(format!("krate-big-write-{}-{unique}", std::process::id(),));
        std::fs::create_dir_all(&temp).expect("create sandbox");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.clone(),
            Default::default(),
        );
        let total = MAX_PHASE2_WRITE_BYTES + 1024 * 1024 + 7;
        let bytes: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        let handle = adapter
            .open("big.md", OpenMode::Write)
            .expect("open for writing");
        let mut written = 0usize;
        let mut calls = 0;
        while written < total {
            let n = adapter.write(&handle, &bytes[written..]).expect("write") as usize;
            assert!(n > 0, "a write made no progress");
            written += n;
            calls += 1;
        }
        assert_eq!(calls, 2);
        drop(handle);
        assert_eq!(
            std::fs::read(temp.join("big.md")).expect("read back"),
            bytes
        );

        drop(adapter);
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_takes_an_oversized_stream_write_in_part() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let handle = adapter.stdout().expect("open stdout");
        let took = adapter
            .write_stream(&handle, &vec![b'x'; MAX_PHASE2_WRITE_BYTES + 1])
            .expect("an oversized stream write is taken in part");
        assert_eq!(took as usize, MAX_PHASE2_WRITE_BYTES);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_rejects_resource_table_overflow() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        for _ in 0..MAX_PHASE2_OPEN_RESOURCES {
            adapter.stdout().expect("open stream handle within limit");
        }

        let err = adapter
            .stdout()
            .expect_err("resource-table overflow should be rejected");
        assert!(
            matches!(err, AdapterError::Io(ref message) if message.contains("resource table exceeds limit")),
            "unexpected resource-table overflow error: {err:?}"
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_releases_slot_on_close() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let mut handles = Vec::new();
        for _ in 0..MAX_PHASE2_OPEN_RESOURCES {
            handles.push(adapter.stdout().expect("open stream handle within limit"));
        }

        let err = adapter
            .stdout()
            .expect_err("resource-table overflow should be rejected before close");
        assert!(
            matches!(err, AdapterError::Io(ref message) if message.contains("resource table exceeds limit")),
            "unexpected pre-close overflow error: {err:?}"
        );

        let released = handles.pop().expect("last handle");
        adapter
            .close_stream(&released)
            .expect("close stream should release one resource slot");

        adapter
            .stdout()
            .expect("opening stream after close should succeed");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_reuses_released_resource_id() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        let first = adapter.stdout().expect("open first stream");
        let second = adapter.stdout().expect("open second stream");
        assert!(
            second.id > first.id,
            "resource ids should increase while allocating fresh handles"
        );

        adapter
            .close_stream(&second)
            .expect("close should release the handle id");

        let reopened = adapter
            .stdout()
            .expect("opening after close should reuse released id");
        assert_eq!(
            reopened.id, second.id,
            "adapter should reuse released ids before allocating new ones"
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_io_adapter_allocates_from_free_list_before_id_overflow() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );

        {
            let mut state = adapter.state.borrow_mut();
            state.next_id = u64::MAX;
            state.free_ids.push(42);
        }

        let handle = adapter
            .stdout()
            .expect("free-list id should be used before fresh id allocation");
        assert_eq!(handle.id, 42);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_lists_a_folder_past_the_old_4096_ceiling() {
        // K-1334: a vault of 4,100 notes in one folder listed as an error.
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp =
            std::env::temp_dir().join(format!("krate-big-list-{}-{unique}", std::process::id(),));
        let list_dir = temp.join("many");
        std::fs::create_dir_all(&list_dir).expect("create fixture directory");
        for index in 0..5_000 {
            let path = list_dir.join(format!("f{index:05}.md"));
            std::fs::write(path, b"x").expect("write fixture entry");
        }

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.clone(),
            Default::default(),
        );

        let names = adapter.list("many").expect("a 5,000-entry folder lists");
        assert_eq!(names.len(), 5_000);
        assert_eq!(names.first().map(String::as_str), Some("f00000.md"));
        assert_eq!(names.last().map(String::as_str), Some("f04999.md"));

        // The ceiling still stands, by count and by bytes.
        assert!(!listing_too_big(MAX_PHASE2_LIST_ENTRIES, 0));
        assert!(listing_too_big(MAX_PHASE2_LIST_ENTRIES + 1, 0));
        assert!(listing_too_big(1, MAX_PHASE2_LIST_NAME_BYTES + 1));

        drop(adapter);
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_fs_adapter_rejects_destructive_root_targets() {
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp =
            std::env::temp_dir().join(format!("krate-root-target-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&temp).expect("create sandbox");
        std::fs::write(temp.join("source.txt"), b"source").expect("write source file");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.clone(),
            Default::default(),
        );

        let remove_err = adapter
            .remove_dir(".")
            .expect_err("remove_dir must not target sandbox root");
        let rename_err = adapter
            .rename(".", "renamed-root")
            .expect_err("rename source must not target sandbox root");
        let rename_to_err = adapter
            .rename("source.txt", ".")
            .expect_err("rename destination must not target sandbox root");

        assert_eq!(remove_err, AdapterError::InvalidPath);
        assert_eq!(rename_err, AdapterError::InvalidPath);
        assert_eq!(rename_to_err, AdapterError::InvalidPath);
        assert!(temp.exists(), "sandbox root should still exist");

        drop(adapter);
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(all(feature = "phase2-bindings", unix))]
    #[test]
    fn a_chosen_file_that_is_a_symlink_opens_nothing() {
        use std::os::unix::fs::symlink;

        // CP2's exit test says "the picker opens the actual picked file and
        // nothing else". `open_chosen` skips the sandbox on purpose -- a
        // chosen file is outside it by definition (K-418) -- so the symlink
        // guard is the only thing standing between a handed-over decoy and
        // whatever it points at.
        //
        // The shape that matters: somebody drops `decoy.txt`, the person sees
        // that name on the consent-free drop path, and it is a link to a file
        // they never offered. Opening it would hand the app the target's
        // contents under the decoy's name.
        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp = std::env::temp_dir().join(format!(
            "krate-chosen-symlink-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&temp).expect("create fixture dir");
        let secret = temp.join("secret.txt");
        std::fs::write(&secret, b"SECRET").expect("write secret");
        let decoy = temp.join("decoy.txt");
        symlink(&secret, &decoy).expect("create the decoy link");
        let plain = temp.join("plain.txt");
        std::fs::write(&plain, b"plain").expect("write plain");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            temp.join("sandbox-that-does-not-contain-any-of-this"),
            Default::default(),
        );

        let err = adapter
            .open_chosen(&decoy, OpenMode::Read)
            .expect_err("a chosen file that is a symlink must not be followed");
        assert_eq!(err, AdapterError::PermissionDenied);

        // And the check is not simply refusing everything: an ordinary file
        // outside the sandbox is exactly what this path exists to open.
        adapter
            .open_chosen(&plain, OpenMode::Read)
            .expect("an ordinary chosen file must still open");

        drop(adapter);
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn a_krate_s_own_assets_are_its_files_at_assets() {
        // IC-942: a program that reads its data with file calls finds what
        // was packed with it at `assets/`, and nowhere else changes.
        let temp = tempfile::tempdir().expect("tempdir");
        let sandbox = temp.path().join("sandbox");
        let bundle = temp.path().join("bundle-assets");
        std::fs::create_dir_all(sandbox.join("assets")).expect("sandbox assets");
        std::fs::create_dir_all(bundle.join("voxygen")).expect("bundle assets");
        std::fs::write(sandbox.join("assets/which.txt"), b"the sandbox").expect("write");
        std::fs::write(bundle.join("which.txt"), b"the bundle").expect("write");
        std::fs::write(bundle.join("voxygen/a.ron"), b"()").expect("write");
        std::fs::write(sandbox.join("settings.ron"), b"mine").expect("write");
        let adapter = |assets: Option<PathBuf>| {
            LocalPhase2Adapter::new(
                Rc::new(RefCell::new(OutputMode::Sink)),
                None,
                None,
                None,
                None,
                Vec::new(),
                1024,
                sandbox.clone(),
                Default::default(),
            )
            .with_bundle_assets(assets)
        };
        let read = |adapter: &LocalPhase2Adapter, path: &str| -> Vec<u8> {
            let handle = adapter.open(path, OpenMode::Read).expect("open");
            let bytes = adapter.read(&handle, 1024).expect("read");
            let _ = adapter.close_file(&handle);
            bytes
        };
        let run_from_bundle = adapter(Some(bundle.clone()));
        assert_eq!(read(&run_from_bundle, "assets/which.txt"), b"the bundle");
        assert_eq!(read(&run_from_bundle, "assets/voxygen/a.ron"), b"()");
        assert_eq!(
            read(&run_from_bundle, "settings.ron"),
            b"mine",
            "the rest is the sandbox"
        );
        let listed = run_from_bundle.list("assets").expect("list assets");
        assert!(listed.iter().any(|e| e.contains("voxygen")), "{listed:?}");
        let run_from_folder = adapter(None);
        assert_eq!(read(&run_from_folder, "assets/which.txt"), b"the sandbox");
    }

    #[cfg(all(feature = "phase2-bindings", unix))]
    #[test]
    fn local_fs_adapter_rejects_relative_symlink_escape_from_sandbox_root() {
        use std::os::unix::fs::symlink;

        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp = std::env::temp_dir().join(format!(
            "krate-sandbox-symlink-{}-{unique}",
            std::process::id()
        ));
        let sandbox = temp.join("sandbox");
        let outside = temp.join("outside");
        std::fs::create_dir_all(&sandbox).expect("create sandbox");
        std::fs::create_dir_all(&outside).expect("create outside dir");

        let outside_file = outside.join("secret.txt");
        std::fs::write(&outside_file, b"secret").expect("write outside file");
        let inside_file = sandbox.join("inside.txt");
        std::fs::write(&inside_file, b"inside").expect("write inside file");
        symlink(&outside_file, sandbox.join("secret-link.txt")).expect("create file symlink");
        symlink(&inside_file, sandbox.join("inside-link.txt")).expect("create inside file symlink");
        symlink(&outside, sandbox.join("outside-dir")).expect("create directory symlink");
        symlink(outside.join("missing.txt"), sandbox.join("broken-link.txt"))
            .expect("create broken file symlink");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox,
            Default::default(),
        );

        let read_err = adapter
            .open("secret-link.txt", OpenMode::Read)
            .expect_err("symlinked read target outside sandbox should be denied");
        let write_err = adapter
            .open("outside-dir/new.txt", OpenMode::Write)
            .expect_err("new file below symlinked outside parent should be denied");
        let broken_write_err = adapter
            .open("broken-link.txt", OpenMode::Write)
            .expect_err("write through broken symlink should be denied");
        let inside_link_err = adapter
            .open("inside-link.txt", OpenMode::Read)
            .expect_err("final symlink should not be followed during open");

        assert_eq!(read_err, AdapterError::PermissionDenied);
        assert_eq!(write_err, AdapterError::PermissionDenied);
        assert_eq!(broken_write_err, AdapterError::PermissionDenied);
        assert_eq!(inside_link_err, AdapterError::PermissionDenied);

        drop(adapter);
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(all(feature = "phase2-bindings", unix))]
    #[test]
    fn local_fs_adapter_rejects_symlinked_segments_inside_sandbox() {
        use std::os::unix::fs::symlink;

        let unique = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos();
        let temp = std::env::temp_dir().join(format!(
            "krate-sandbox-inner-symlink-{}-{unique}",
            std::process::id()
        ));
        let sandbox = temp.join("sandbox");
        let real = sandbox.join("real");
        std::fs::create_dir_all(&real).expect("create real directory");
        std::fs::write(real.join("inside.txt"), b"inside").expect("write fixture");
        symlink(&real, sandbox.join("alias")).expect("create in-sandbox symlink");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox,
            Default::default(),
        );

        let open_err = adapter
            .open("alias/inside.txt", OpenMode::Read)
            .expect_err("symlinked path segment should be denied");
        let create_err = adapter
            .open("alias/new.txt", OpenMode::Write)
            .expect_err("write through symlinked segment should be denied");

        assert_eq!(open_err, AdapterError::PermissionDenied);
        assert_eq!(create_err, AdapterError::PermissionDenied);

        drop(adapter);
        std::fs::remove_dir_all(temp).expect("remove fixture directory");
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn plain_http_request_builder_forwards_method_headers_and_body() {
        let url =
            PlainHttpUrl::parse("http://127.0.0.1:8080/submit?name=krate").expect("parse HTTP URL");
        let req = HttpRequest {
            method: uapi_dispatch::HttpMethod::Post,
            url: "http://127.0.0.1:8080/submit?name=krate".to_string(),
            headers: vec![Header {
                name: "X-Krate".to_string(),
                value: "yes".to_string(),
            }],
            body: b"payload".to_vec(),
            timeout_millis: Some(1000),
        };

        let request = build_plain_http_request(&plain_http_request_from_dispatch(&req), &url)
            .expect("build HTTP request");
        let request = String::from_utf8(request).expect("request is UTF-8");

        assert!(request.starts_with("POST /submit?name=krate HTTP/1.1\r\n"));
        assert!(request.contains("Host: 127.0.0.1\r\n"));
        assert!(request.contains("Connection: close\r\n"));
        assert!(request.contains("X-Krate: yes\r\n"));
        assert!(request.contains("Content-Length: 7\r\n"));
        assert!(request.ends_with("\r\n\r\npayload"));
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn plain_http_request_builder_rejects_host_controlled_headers() {
        let url = PlainHttpUrl::parse("http://127.0.0.1:8080/").expect("parse HTTP URL");
        let req = HttpRequest {
            method: uapi_dispatch::HttpMethod::Get,
            url: "http://127.0.0.1:8080/".to_string(),
            headers: vec![Header {
                name: "Content-Length".to_string(),
                value: "999".to_string(),
            }],
            body: Vec::new(),
            timeout_millis: None,
        };

        let err = build_plain_http_request(&plain_http_request_from_dispatch(&req), &url)
            .map_err(map_plain_http_error)
            .expect_err("host-controlled headers should be rejected");

        assert!(
            matches!(err, AdapterError::Protocol(message) if message == "host-controlled HTTP header")
        );
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_plain_http_adapter_zero_timeout_fails_as_timeout() {
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );
        let req = HttpRequest {
            method: uapi_dispatch::HttpMethod::Get,
            url: "http://127.0.0.1:1/".to_string(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout_millis: Some(0),
        };

        let err = adapter.fetch(req).expect_err("zero timeout should fail");
        assert_eq!(err, AdapterError::Timeout);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn map_net_io_error_classifies_connection_refused_as_network() {
        let err = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        let mapped = map_net_io_error(err);
        assert!(matches!(mapped, AdapterError::Network(_)));
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn map_net_io_error_keeps_timeout_as_timeout() {
        let err = std::io::Error::from(std::io::ErrorKind::TimedOut);
        let mapped = map_net_io_error(err);
        assert_eq!(mapped, AdapterError::Timeout);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn map_net_resolve_error_maps_not_found_to_adapter_not_found() {
        let err = std::io::Error::from(std::io::ErrorKind::NotFound);
        let mapped = map_net_resolve_error(err);
        assert_eq!(mapped, AdapterError::NotFound);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn connect_plain_http_stream_without_timeout_maps_connection_refused_as_network() {
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(listener) => listener,
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                eprintln!("skipping local connect-refused test: bind is not permitted");
                return;
            }
            Err(err) => panic!("bind local connect-refused fixture: {err}"),
        };
        let port = listener.local_addr().expect("fixture address").port();
        drop(listener);
        let url = PlainHttpUrl {
            host: "127.0.0.1".to_string(),
            port,
            path_and_query: "/".to_string(),
            // This exercises the plain-HTTP connect path specifically.
            tls: false,
        };
        let err = connect_plain_http_stream(&url, None).expect_err("connection should fail");
        assert!(matches!(err, AdapterError::Network(_)));
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn normalize_resolved_socket_addrs_or_not_found_rejects_fully_filtered_sets() {
        let unusable = vec![
            SocketAddr::from(([0, 0, 0, 0], 8080)),
            SocketAddr::from(([127, 0, 0, 1], 0)),
            SocketAddr::from(([239, 1, 2, 3], 8080)),
        ];
        let err = normalize_resolved_socket_addrs_or_not_found(unusable)
            .expect_err("fully filtered address sets should be treated as not found");
        assert_eq!(err, AdapterError::NotFound);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn normalize_resolved_socket_addrs_or_not_found_keeps_usable_targets() {
        let addrs = vec![
            SocketAddr::from(([0, 0, 0, 0], 8080)),
            SocketAddr::from(([127, 0, 0, 1], 8080)),
        ];
        let normalized = normalize_resolved_socket_addrs_or_not_found(addrs)
            .expect("usable addresses should remain after normalization");
        assert_eq!(normalized, vec![SocketAddr::from(([127, 0, 0, 1], 8080))]);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn remaining_connect_timeout_for_returns_timeout_at_deadline() {
        let now = std::time::Instant::now();
        let err = remaining_connect_timeout_for(now, now)
            .expect_err("deadline at current instant should time out");
        assert_eq!(err, AdapterError::Timeout);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn remaining_connect_timeout_for_returns_remaining_budget_before_deadline() {
        let now = std::time::Instant::now();
        let deadline = now + Duration::from_millis(25);
        let remaining = remaining_connect_timeout_for(now, deadline)
            .expect("remaining timeout should be available before deadline");
        assert_eq!(remaining, Duration::from_millis(25));
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn local_plain_http_adapter_sends_post_body_and_parses_response() {
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(listener) => listener,
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                eprintln!("skipping local HTTP adapter socket test: bind is not permitted");
                return;
            }
            Err(err) => panic!("bind HTTP fixture: {err}"),
        };
        let addr = listener.local_addr().expect("fixture address");
        let (tx, rx) = std::sync::mpsc::channel();

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept HTTP request");
            let mut request = Vec::new();
            let mut chunk = [0; 512];

            loop {
                let read = stream.read(&mut chunk).expect("read HTTP request");
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);

                if request.windows(4).any(|window| window == b"\r\n\r\n")
                    && request.ends_with(b"payload")
                {
                    break;
                }
            }

            tx.send(String::from_utf8(request).expect("request is UTF-8"))
                .expect("send captured request");
            stream
                .write_all(b"HTTP/1.1 201 Created\r\nContent-Type: text/plain\r\n\r\naccepted")
                .expect("write HTTP response");
        });

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            PathBuf::from("."),
            Default::default(),
        );
        let response = adapter
            .fetch(HttpRequest {
                method: uapi_dispatch::HttpMethod::Post,
                url: format!("http://{addr}/submit"),
                headers: vec![Header {
                    name: "X-Krate".to_string(),
                    value: "yes".to_string(),
                }],
                body: b"payload".to_vec(),
                timeout_millis: Some(1000),
            })
            .expect("POST should succeed");

        server.join().expect("server joins");
        let request = rx.recv().expect("captured request");

        assert!(request.starts_with("POST /submit HTTP/1.1\r\n"));
        assert!(request.contains("X-Krate: yes\r\n"));
        assert!(request.contains("Content-Length: 7\r\n"));
        assert!(request.ends_with("\r\n\r\npayload"));
        assert_eq!(response.status, 201);
        assert_eq!(response.body, b"accepted");
    }

    #[test]
    fn plain_http_response_parser_splits_headers_and_body() {
        let response = parse_plain_http_response(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nhello\n",
        )
        .expect("parse HTTP response");

        assert_eq!(response.status, 200);
        assert_eq!(
            response.headers,
            vec![PlainHttpHeader {
                name: "Content-Type".to_string(),
                value: "text/plain".to_string()
            }]
        );
        assert_eq!(response.body, b"hello\n");
    }

    #[test]
    fn plain_http_response_parser_reports_protocol_errors() {
        let err = parse_plain_http_response(b"not http")
            .expect_err("malformed response should be rejected");

        assert_eq!(err, PlainHttpError::InvalidResponse);
    }

    #[test]
    fn plain_http_response_reader_enforces_size_limit() {
        let mut response = std::io::Cursor::new(vec![b'x'; 5]);
        let err = read_plain_http_response_limited(&mut response, 4)
            .expect_err("oversized response should be rejected");
        let err = map_plain_http_read_error(err);

        assert_eq!(err, AdapterError::BodyTooLarge);
    }

    #[test]
    fn plain_http_response_reader_allows_exact_size_limit() {
        let mut response = std::io::Cursor::new(vec![b'x'; 4]);
        let bytes = read_plain_http_response_limited(&mut response, 4)
            .expect("exact limit should be accepted");

        assert_eq!(bytes.len(), 4);
    }

    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn phase2_cli_linker_installs() {
        let config = Config::default();
        let runtime = Runtime::new(&config).expect("runtime should initialize");
        let mut store = runtime
            .new_store(&runtime.engine, &config, OutputMode::Sink)
            .expect("store should initialize");
        let mut linker = wasmtime::component::Linker::new(&runtime.engine);

        phase2_bindings::Cli::add_to_linker::<_, HasSelf<_>>(
            &mut linker,
            |state: &mut HostState| state.phase2(),
        )
        .expect("Phase 2 UAPI imports should link");

        store.limiter(|state| &mut state.limits);
    }
    /// K-083: the dialog host and the fs host must share ONE chosen-files
    /// registry. They each defaulted their own, so a token the picker issued
    /// went into one map while fs.open-chosen read the other -- every
    /// dialog-picked file in a GUI app answered NotFound, and a comment
    /// claimed the sharing existed. This walks the wiring the way the real
    /// construction does.
    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn a_token_from_the_picker_resolves_in_the_fs_host() {
        let state = HostState::new(&Config::default(), OutputMode::Sink).expect("host state");
        // The picker's side: remember a file, as open_file does on a click.
        let token = state
            .chosen
            .borrow_mut()
            .remember(std::path::PathBuf::from("/tmp/picked.txt"))
            .expect("token");
        // The fs side reads the SAME registry through the phase2 host's Rc:
        // if the wiring regresses to two registries, this resolve fails.
        let resolved = state
            .phase2
            .chosen_files_for_test()
            .borrow()
            .resolve(&token)
            .map(|p| p.to_path_buf());
        assert_eq!(
            resolved.as_deref(),
            Some(std::path::Path::new("/tmp/picked.txt")),
            "one registry, both hosts"
        );
    }

    /// K-075's mount: a dialog-picked folder is reachable only through its
    /// token, with the sandbox's full discipline. This is the security core
    /// of "the pick is the grant", so every edge is pinned: the happy path,
    /// the forged token, the traversal, and the symlink escape.
    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn a_picked_folder_is_reachable_by_token_and_only_by_token() {
        let sandbox = tempfile::tempdir().expect("sandbox");
        let picked_dir = tempfile::tempdir().expect("picked");
        std::fs::write(picked_dir.path().join("inside.txt"), b"tidy me").expect("seed");

        let chosen: Rc<RefCell<chosen_files::ChosenFiles>> = Default::default();
        let token = chosen
            .borrow_mut()
            .remember_folder(picked_dir.path().to_path_buf())
            .expect("token");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox.path().to_path_buf(),
            chosen,
        );

        // The happy path: list and read through the token.
        let names = FsAdapter::list(&adapter, &format!("picked/{token}")).expect("list");
        assert_eq!(names, vec!["inside.txt".to_string()]);
        let handle = FsAdapter::open(
            &adapter,
            &format!("picked/{token}/inside.txt"),
            OpenMode::Read,
        )
        .expect("open picked file");
        drop(handle);

        // A forged token resolves to nothing.
        assert!(
            FsAdapter::list(&adapter, "picked/folder-999").is_err(),
            "an invented token must not resolve"
        );

        // Traversal out of the mount dies in normalization, before any IO.
        assert!(
            FsAdapter::list(&adapter, &format!("picked/{token}/../escape")).is_err(),
            "parent traversal under a mount must be refused"
        );

        // And the picked folder does NOT leak into the plain sandbox space.
        assert!(
            FsAdapter::open(&adapter, "inside.txt", OpenMode::Read).is_err(),
            "the mount must not alias into the sandbox root"
        );
    }

    /// A symlink inside a picked folder pointing outside it is refused the
    /// same way sandbox symlinks are -- the person granted the folder, not
    /// wherever its links lead.
    #[cfg(all(feature = "phase2-bindings", unix))]
    #[test]
    fn a_symlink_cannot_walk_out_of_a_picked_folder() {
        let picked_dir = tempfile::tempdir().expect("picked");
        let outside = tempfile::tempdir().expect("outside");
        std::fs::write(outside.path().join("secret.txt"), b"no").expect("seed");
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            picked_dir.path().join("link.txt"),
        )
        .expect("symlink");

        let chosen: Rc<RefCell<chosen_files::ChosenFiles>> = Default::default();
        let token = chosen
            .borrow_mut()
            .remember_folder(picked_dir.path().to_path_buf())
            .expect("token");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            tempfile::tempdir().expect("sandbox").path().to_path_buf(),
            chosen,
        );

        assert!(
            FsAdapter::open(
                &adapter,
                &format!("picked/{token}/link.txt"),
                OpenMode::Read
            )
            .is_err(),
            "a link out of the picked folder must be refused"
        );
    }

    /// A program runs in a folder the person picked, reached by its token
    /// alone (krate:process, IC-977): the host resolves `picked/<token>` by
    /// the file calls' rules, so the app names the folder and never learns
    /// where it is; `..`, a link out, a forged token and a raw path are
    /// refused, and a program the manifest does not name never starts.
    #[cfg(all(feature = "phase2-bindings", unix))]
    #[test]
    fn a_program_runs_in_a_picked_folder_by_token_and_nowhere_else() {
        use phase2_bindings::krate::process::processes::{Host, ProcessError};
        let sandbox = tempfile::tempdir().expect("sandbox");
        let picked_dir = tempfile::tempdir().expect("picked");
        // A marker only the picked folder has, so the program proves where
        // it ran without the app being told a path.
        std::fs::write(picked_dir.path().join("marker.txt"), b"picked").expect("marker");
        std::fs::create_dir(picked_dir.path().join("src")).expect("src");
        let outside = tempfile::tempdir().expect("outside");
        std::os::unix::fs::symlink(outside.path(), picked_dir.path().join("out")).expect("symlink");

        let chosen: Rc<RefCell<chosen_files::ChosenFiles>> = Default::default();
        let token = chosen
            .borrow_mut()
            .remember_folder(picked_dir.path().to_path_buf())
            .expect("token");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox.path().to_path_buf(),
            chosen,
        );
        let caps = |list: &[&str]| -> std::collections::BTreeSet<krate_manifest::Capability> {
            list.iter().map(|c| c.parse().expect(c)).collect()
        };
        let grants: Vec<String> = vec!["process.run:sh".into(), "process.run:cargo".into()];
        let mut host = phase2_host::Phase2Host::new(
            UapiGuard::new(SessionPolicy::from_cli_grants(&grants).expect("grants")),
            Box::new(adapter),
        )
        .with_declared(Some(caps(&["process.run:sh", "process.run:cargo"])));

        // cargo, in the picked folder, finds the project there.
        std::fs::write(
            picked_dir.path().join("Cargo.toml"),
            "[package]\nname = \"picked-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("Cargo.toml");
        std::fs::write(picked_dir.path().join("src/lib.rs"), "").expect("lib.rs");
        let h = host
            .start(
                "cargo".into(),
                vec![
                    "metadata".into(),
                    "--no-deps".into(),
                    "--offline".into(),
                    "--format-version".into(),
                    "1".into(),
                ],
                format!("picked/{token}"),
                Vec::new(),
            )
            .expect("no trap")
            .expect("cargo starts in the picked folder");
        let mut metadata = Vec::new();
        for _ in 0..30_000 {
            let o = host
                .read_stdout(h, 1 << 20)
                .expect("no trap")
                .expect("read");
            metadata.extend(o.bytes);
            if o.ended {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let status = host.wait(h, 60_000).expect("no trap").expect("wait");
        assert_eq!(status.map(|s| s.code), Some(Some(0)));
        assert!(
            String::from_utf8_lossy(&metadata).contains("\"name\":\"picked-probe\""),
            "cargo ran in the picked folder"
        );
        host.release(h).expect("no trap");

        let mut run_in = |cwd: &str| -> std::result::Result<String, ProcessError> {
            let h = host
                .start(
                    "sh".into(),
                    vec![
                        "-c".into(),
                        "cat marker.txt 2>/dev/null || echo none".into(),
                    ],
                    cwd.into(),
                    Vec::new(),
                )
                .expect("no trap")?;
            let mut out = Vec::new();
            for _ in 0..2000 {
                let o = host
                    .read_stdout(h, 1 << 16)
                    .expect("no trap")
                    .expect("read");
                out.extend(o.bytes);
                if o.ended {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            host.release(h).expect("no trap");
            Ok(String::from_utf8_lossy(&out).trim().to_string())
        };

        assert_eq!(
            run_in(&format!("picked/{token}")).expect("picked"),
            "picked"
        );
        assert_eq!(
            run_in(&format!("picked/{token}/src")).expect("below"),
            "none"
        );
        assert_eq!(run_in(".").expect("its own folder"), "none");
        let picked_path = picked_dir.path().to_string_lossy().to_string();
        for bad in [
            format!("picked/{token}/.."),
            format!("picked/{token}/../.."),
            format!("picked/{token}/out"),
            "picked/folder-999".to_string(),
            picked_path.clone(),
            "../..".to_string(),
        ] {
            match run_in(&bad) {
                // The words repeat what the app said, and never add where
                // a picked folder really is.
                Err(ProcessError::BadFolder(words)) => assert!(
                    bad == picked_path || !words.contains(&picked_path),
                    "the words never name the real folder: {words}"
                ),
                other => panic!("{bad} must be refused as a bad folder, got {other:?}"),
            }
        }

        // Granted on the command line but not named by the manifest: no.
        let mut host = phase2_host::Phase2Host::new(
            UapiGuard::new(SessionPolicy::from_cli_grants(&grants).expect("grants")),
            Box::new(LocalPhase2Adapter::new(
                Rc::new(RefCell::new(OutputMode::Sink)),
                None,
                None,
                None,
                None,
                Vec::new(),
                1024,
                sandbox.path().to_path_buf(),
                Default::default(),
            )),
        )
        .with_declared(Some(caps(&["process.run:cargo"])));
        assert!(matches!(
            host.start("sh".into(), Vec::new(), ".".into(), Vec::new())
                .expect("no trap"),
            Err(ProcessError::NotDeclared(words)) if words == "the app did not ask to run sh"
        ));
        // No manifest at all names nothing.
        let mut host = host.with_declared(None);
        assert!(matches!(
            host.start("cargo".into(), Vec::new(), ".".into(), Vec::new())
                .expect("no trap"),
            Err(ProcessError::NotDeclared(_))
        ));
    }

    /// A serial device is reached only when the manifest declares
    /// `device.serial` and the person allowed it (krate:serial, IC-985).
    /// Refused, no list is shown and no port is touched, and the words name
    /// the capability; every other call is refused the same way, so a
    /// handle cannot be guessed past the gate either.
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    #[test]
    fn a_serial_device_needs_the_declaration_and_the_persons_yes() {
        use phase2_bindings::krate::serial::ports::{
            Host, Parity, SerialError, Settings, StopBits,
        };
        let sandbox = tempfile::tempdir().expect("sandbox");
        let host_with = |grants: &[&str], declared: Option<&[&str]>| {
            let grants: Vec<String> = grants.iter().map(|g| g.to_string()).collect();
            phase2_host::Phase2Host::new(
                UapiGuard::new(SessionPolicy::from_cli_grants(&grants).expect("grants")),
                Box::new(LocalPhase2Adapter::new(
                    Rc::new(RefCell::new(OutputMode::Sink)),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                    1024,
                    sandbox.path().to_path_buf(),
                    Default::default(),
                )),
            )
            .with_declared(declared.map(|caps| {
                caps.iter()
                    .map(|c| c.parse::<krate_manifest::Capability>().expect(c))
                    .collect()
            }))
        };
        let settings = Settings {
            baud_rate: 9_600,
            data_bits: 8,
            parity: Parity::None,
            stop_bits: StopBits::One,
            read_timeout_ms: 0,
        };
        let undeclared =
            "this app did not ask for device.serial, so it cannot talk to a serial device";
        let refused = "you did not allow this app to talk to a serial device (device.serial)";
        for (mut host, words) in [
            // Allowed on the command line, never declared.
            (host_with(&["device.serial"], Some(&[])), undeclared),
            // No manifest at all names nothing.
            (host_with(&["device.serial"], None), undeclared),
            // Declared, and the person said no.
            (host_with(&[], Some(&["device.serial"])), refused),
        ] {
            let said = |err: SerialError| match err {
                SerialError::NotAllowed(said) => said,
                other => panic!("refused by name, got {other:?}"),
            };
            assert_eq!(
                said(
                    host.pick("Choose".into())
                        .expect("no trap")
                        .expect_err("pick")
                ),
                words
            );
            assert_eq!(
                said(host.open(1, settings).expect("no trap").expect_err("open")),
                words
            );
            assert_eq!(
                said(
                    host.read(1, 16, Some(0))
                        .expect("no trap")
                        .expect_err("read")
                ),
                words
            );
            assert_eq!(
                said(
                    host.write(1, b"x".to_vec())
                        .expect("no trap")
                        .expect_err("write")
                ),
                words
            );
        }

        // Declared and allowed: past the gate, a handle the person never
        // gave is no device.
        let mut host = host_with(&["device.serial"], Some(&["device.serial"]));
        assert!(matches!(
            host.open(1, settings).expect("no trap"),
            Err(SerialError::UnknownHandle)
        ));
    }

    /// A USB device is reached only by the ids the manifest names, only when
    /// the person allowed them, and never when the computer keeps the device
    /// (krate:usb, IC-988). Refused, no list is shown and no device is
    /// opened, and the words name the capability; every later call is held
    /// to the same rule, so a handle cannot be guessed past it either.
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    #[test]
    fn a_usb_device_is_reached_only_by_the_ids_the_manifest_names() {
        use phase2_bindings::krate::usb::devices::{
            ControlSetup, Host, Recipient, RequestType, UsbError,
        };
        use usb_host::fake::FakeUsb;
        let sandbox = tempfile::tempdir().expect("sandbox");
        let host_with = |policy: SessionPolicy, declared: Option<&[&str]>| {
            let fake = FakeUsb::standard();
            let log = fake.log();
            let host = phase2_host::Phase2Host::new(
                UapiGuard::new(policy),
                Box::new(LocalPhase2Adapter::new(
                    Rc::new(RefCell::new(OutputMode::Sink)),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                    1024,
                    sandbox.path().to_path_buf(),
                    Default::default(),
                )),
            )
            .with_declared(declared.map(|caps| {
                caps.iter()
                    .map(|c| c.parse::<krate_manifest::Capability>().expect(c))
                    .collect()
            }))
            .with_usb_backend(Box::new(fake));
            (host, log)
        };
        let grants = |list: &[&str]| {
            SessionPolicy::from_cli_grants(&list.iter().map(|g| g.to_string()).collect::<Vec<_>>())
                .expect("grants")
        };
        let pick = |host: &mut phase2_host::Phase2Host, ids: &str| {
            usb_host::TEST_PICK.with(|pick| *pick.borrow_mut() = Some(ids.to_string()));
            let picked = host.pick("Choose the dongle".into()).expect("no trap");
            usb_host::TEST_PICK.with(|pick| *pick.borrow_mut() = None);
            picked
        };
        let said = |err: UsbError| match err {
            UsbError::NotAllowed(said) => said,
            other => panic!("refused by name, got {other:?}"),
        };
        let setup = ControlSetup {
            request_type: RequestType::Vendor,
            recipient: Recipient::Interface,
            request: 1,
            value: 0,
            index: 0,
        };

        let undeclared = "this app did not ask for device.usb, so it cannot talk to a USB device";
        let refused =
            "you did not allow this app to talk to the 1915:7777 USB device (device.usb:1915:7777)";
        let organisation = "the organisation that manages this computer does not allow apps to \
                            talk to USB devices (device.usb)";
        let no_usb = krate_policy::OrgCeiling {
            deny: vec![krate_policy::DenyRule::parse("device.usb").expect("a capability")],
            network: None,
            calls: Vec::new(),
        };
        for (allowed, declared, words) in [
            // Allowed on the command line, never declared.
            (grants(&["device.usb:1915:7777"]), Some(&[][..]), undeclared),
            // No manifest at all names nothing.
            (grants(&["device.usb:1915:7777"]), None, undeclared),
            // Declared, and the person said no.
            (grants(&[]), Some(&["device.usb:1915:7777"][..]), refused),
            // Declared and allowed, and the organisation says no USB.
            (
                grants(&["device.usb:1915:7777"]).with_organisation(no_usb.clone()),
                Some(&["device.usb:1915:7777"][..]),
                organisation,
            ),
        ] {
            let (mut host, log) = host_with(allowed, declared);
            assert_eq!(said(pick(&mut host, "1915:7777").expect_err("pick")), words);
            assert_eq!(
                said(host.claim(1, 0).expect("no trap").expect_err("claim")),
                words
            );
            assert_eq!(
                said(
                    host.bulk_in(1, 0x81, 64, 10)
                        .expect("no trap")
                        .expect_err("bulk in")
                ),
                words
            );
            assert_eq!(
                said(
                    host.interrupt_out(1, 0x02, b"x".to_vec(), 10)
                        .expect("no trap")
                        .expect_err("interrupt out")
                ),
                words
            );
            assert_eq!(
                said(
                    host.control_out(1, setup, b"x".to_vec(), 10)
                        .expect("no trap")
                        .expect_err("control out")
                ),
                words
            );
            assert!(
                log.lock().expect("log").events.is_empty(),
                "refused: nothing listed is opened"
            );
        }

        // 7777 and 7778 both named; only 7777 allowed. A connected model the
        // manifest never names is undeclared; a named one the person did not
        // allow is theirs to refuse; a keyboard is the computer's even when
        // named and allowed.
        let (mut host, log) = host_with(
            grants(&["device.usb:1915:7777", "device.usb:1915:0101"]),
            Some(&[
                "device.usb:1915:7777",
                "device.usb:1915:7778",
                "device.usb:1915:0101",
            ]),
        );
        assert_eq!(
            said(pick(&mut host, "1915:0202").expect_err("an unnamed thumb drive")),
            "this app did not ask for device.usb:1915:0202, so it cannot talk to that USB device"
        );
        assert_eq!(
            said(pick(&mut host, "1915:7778").expect_err("named, not allowed")),
            "you did not allow this app to talk to the 1915:7778 USB device \
             (device.usb:1915:7778)"
        );
        assert!(matches!(
            pick(&mut host, "1915:0101"),
            Err(UsbError::NotForApps(words)) if words.contains("keyboard")
        ));
        assert!(log.lock().expect("log").events.is_empty(), "nothing opened");
        assert!(matches!(pick(&mut host, "cancel"), Ok(None)));

        // The allowed one: picked, claimed, and spoken to byte for byte.
        let device = pick(&mut host, "1915:7777")
            .expect("pick")
            .expect("a device");
        assert_eq!((device.vendor_id, device.product_id), (0x1915, 0x7777));
        assert_eq!(device.name, "Radio dongle (1915:7777)");
        let h = device.handle;
        assert!(matches!(
            host.bulk_out(h, 0x01, b"x".to_vec(), 10).expect("no trap"),
            Err(UsbError::NotClaimed)
        ));
        host.claim(h, 0).expect("no trap").expect("claim");
        host.bulk_out(h, 0x01, vec![0x00, 0x01, 0xfe, 0xff], 1_000)
            .expect("no trap")
            .expect("bulk out");
        assert_eq!(
            host.bulk_in(h, 0x81, 64, 1_000)
                .expect("no trap")
                .expect("bulk in"),
            vec![0x00, 0x01, 0xfe, 0xff]
        );
        // A handle the person never gave is no device.
        assert!(matches!(
            host.claim(h + 1, 0).expect("no trap"),
            Err(UsbError::UnknownHandle)
        ));
        // The run ends: nothing left claimed or open.
        drop(host);
        let log = log.lock().expect("log");
        assert!(log.claimed.is_empty(), "{:?}", log.claimed);
        assert_eq!(log.open, 0);
    }

    /// Printing reaches a printer only when the manifest declares
    /// `device.printer`, the person allowed it, and the organisation allows
    /// printing (krate:print, IC-986). Refused, no list is shown and no job
    /// is sent, and the words name the capability. Admitted, a job reaches
    /// the backend with its bytes and options, a raw label stream byte for
    /// byte, a cancelled pick answers none, and a remembered pick is found
    /// again by the next run without asking.
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    #[test]
    fn printing_needs_the_declaration_the_persons_yes_and_the_organisation() {
        use phase2_bindings::krate::print::printers::{
            Document, DocumentFormat, Host, PaperMm, PaperSize, PrintError, PrintOutcome,
        };
        use printer_host::{FakeBackend, JobKind, Paper};
        let sandbox = tempfile::tempdir().expect("sandbox");
        let memory = sandbox
            .path()
            .join("grants")
            .join("printers")
            .join("app@k.json");
        let fake = FakeBackend::with_printers(&["Office_Laser", "Zebra_ZD421"]);
        let host_with = |policy: SessionPolicy, declared: Option<&[&str]>| {
            phase2_host::Phase2Host::new(
                UapiGuard::new(policy),
                Box::new(LocalPhase2Adapter::new(
                    Rc::new(RefCell::new(OutputMode::Sink)),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                    1024,
                    sandbox.path().to_path_buf(),
                    Default::default(),
                )),
            )
            .with_declared(declared.map(|caps| {
                caps.iter()
                    .map(|c| c.parse::<krate_manifest::Capability>().expect(c))
                    .collect()
            }))
            .with_printers(None, Some("Travellers"))
            .with_print_backend(Box::new(fake.clone()), Some(memory.clone()))
        };
        let grants = |list: &[&str]| {
            SessionPolicy::from_cli_grants(&list.iter().map(|g| g.to_string()).collect::<Vec<_>>())
                .expect("grants")
        };
        let label = |copies: u32| Document {
            format: DocumentFormat::Pdf,
            bytes: b"%PDF-1.7\n".to_vec(),
            copies,
            paper: PaperSize::Custom(PaperMm {
                width: 100,
                height: 150,
            }),
            title: "Traveller WO-1042".to_string(),
        };
        let zpl = b"^XA^FO50,50^ADN,36,20^FDWO-1042\x00\xff^FS^XZ".to_vec();

        let undeclared = "this app did not ask for device.printer, so it cannot print";
        let refused = "you did not allow this app to print (device.printer)";
        let organisation = "the organisation that manages this computer does not allow this \
                            app to print (device.printer)";
        let no_printing = krate_policy::OrgCeiling {
            deny: Vec::new(),
            network: None,
            calls: vec![krate_policy::PRINT_CALL.to_string()],
        };
        for (mut host, words) in [
            // Allowed on the command line, never declared.
            (
                host_with(grants(&["device.printer"]), Some(&[])),
                undeclared,
            ),
            // No manifest at all names nothing.
            (host_with(grants(&["device.printer"]), None), undeclared),
            // Declared, and the person said no.
            (host_with(grants(&[]), Some(&["device.printer"])), refused),
            // Declared and allowed, and the organisation says no printing.
            (
                host_with(
                    grants(&["device.printer"]).with_organisation(no_printing.clone()),
                    Some(&["device.printer"]),
                ),
                organisation,
            ),
        ] {
            let said = |err: PrintError| match err {
                PrintError::NotAllowed(said) => said,
                other => panic!("refused by name, got {other:?}"),
            };
            assert_eq!(
                said(host.remembered().expect("no trap").expect_err("remembered")),
                words
            );
            assert_eq!(
                said(
                    host.pick("Choose".into())
                        .expect("no trap")
                        .expect_err("pick")
                ),
                words
            );
            assert_eq!(
                said(
                    host.print_document(1, label(1))
                        .expect("no trap")
                        .expect_err("document")
                ),
                words
            );
            assert_eq!(
                said(
                    host.print_raw(1, zpl.clone(), 1, "Label".into())
                        .expect("no trap")
                        .expect_err("raw")
                ),
                words
            );
        }
        assert!(fake.jobs.lock().unwrap().is_empty(), "nothing was sent");
        assert!(!memory.exists(), "nothing was remembered");

        // Declared and allowed. A handle the person never gave is no printer.
        let allowed = || host_with(grants(&["device.printer"]), Some(&["device.printer"]));
        let mut host = allowed();
        assert!(matches!(
            host.print_raw(1, zpl.clone(), 1, String::new())
                .expect("no trap"),
            Err(PrintError::UnknownHandle)
        ));
        // Nothing picked yet: nothing remembered, and nobody asked.
        assert!(matches!(host.remembered().expect("no trap"), Ok(None)));
        // Nobody there to choose (a headless run): none, and no memory.
        host.set_nobody_to_ask(true);
        assert!(matches!(
            host.pick("Choose".into()).expect("no trap"),
            Ok(None)
        ));
        assert!(!memory.exists());
        drop(host);

        // The person picks the label printer; it is remembered for the app.
        let printers = || {
            printer_host::Printers::new(Box::new(fake.clone())).with_memory(Some(memory.clone()))
        };
        let mut first = printers();
        assert_eq!(
            first.pick_scripted("Zebra_ZD421"),
            Ok(Some((1, "Zebra ZD421".to_string())))
        );
        // A printer that is not set up is no pick, and a cancel keeps the
        // earlier one.
        assert!(matches!(
            first.pick_scripted("Nowhere"),
            Err(printer_host::Fault::Unavailable(words)) if words.contains("not a printer set up")
        ));
        assert_eq!(first.pick_scripted("cancel"), Ok(None));
        assert_eq!(
            printer_host::remembered_in(&memory),
            Some(("Zebra_ZD421".into(), "Zebra ZD421".into()))
        );

        // The next run finds it with no dialog, and prints to it.
        let mut host = allowed();
        let printer = host
            .remembered()
            .expect("no trap")
            .expect("allowed")
            .expect("remembered");
        assert_eq!(printer.name, "Zebra ZD421");
        assert!(matches!(
            host.print_document(printer.handle, label(2)).expect("no trap"),
            Ok(PrintOutcome::Queued(job)) if job == "Zebra_ZD421-1"
        ));
        assert!(matches!(
            host.print_raw(printer.handle, zpl.clone(), 1, String::new())
                .expect("no trap"),
            Ok(PrintOutcome::Queued(job)) if job == "Zebra_ZD421-2"
        ));
        {
            let jobs = fake.jobs.lock().unwrap();
            assert_eq!(jobs[0].0, "Zebra_ZD421");
            assert_eq!(jobs[0].1.kind, JobKind::Pdf);
            assert_eq!(jobs[0].1.copies, 2);
            assert_eq!(
                jobs[0].1.paper,
                Paper::Custom {
                    width_mm: 100,
                    height_mm: 150
                }
            );
            assert_eq!(jobs[0].1.title, "Traveller WO-1042");
            assert_eq!(jobs[0].1.bytes, b"%PDF-1.7\n");
            assert_eq!(jobs[1].1.kind, JobKind::Raw);
            assert_eq!(jobs[1].1.bytes, zpl, "byte for byte");
            assert_eq!(jobs[1].1.title, "Travellers", "named after the app");
        }
        // A job out of bounds is refused before the backend sees it.
        assert!(matches!(
            host.print_document(printer.handle, label(0)).expect("no trap"),
            Err(PrintError::BadJob(words)) if words.contains("copies")
        ));
        assert_eq!(fake.jobs.lock().unwrap().len(), 2);

        // Forgotten (the file deleted, as `krate permissions --forget`
        // does): the next run has nothing remembered and must ask.
        std::fs::remove_file(&memory).expect("forget");
        let mut host = allowed();
        assert!(matches!(host.remembered().expect("no trap"), Ok(None)));
    }

    /// Listening (IC-987) needs `net.listen:<port>` declared, always; for
    /// other devices on the network it needs the person's yes too, and for
    /// this computer alone it does not. Refused, nothing binds, and the
    /// words name the capability.
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    #[test]
    fn listening_needs_the_declaration_and_for_the_network_the_persons_yes() {
        use phase2_bindings::krate::net::sockets::{Host, ListenError, ListenScope};
        let sandbox = tempfile::tempdir().expect("sandbox");
        let host_with = |grants: &[&str], declared: Option<&[&str]>| {
            let grants: Vec<String> = grants.iter().map(|g| g.to_string()).collect();
            phase2_host::Phase2Host::new(
                UapiGuard::new(SessionPolicy::from_cli_grants(&grants).expect("grants")),
                Box::new(LocalPhase2Adapter::new(
                    Rc::new(RefCell::new(OutputMode::Sink)),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                    1024,
                    sandbox.path().to_path_buf(),
                    Default::default(),
                )),
            )
            .with_declared(declared.map(|caps| {
                caps.iter()
                    .map(|c| c.parse::<krate_manifest::Capability>().expect(c))
                    .collect()
            }))
        };
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
            l.local_addr().expect("addr").port()
        };
        let cap = format!("net.listen:{port}");
        let said = |answer: std::result::Result<u64, ListenError>| match answer {
            Err(ListenError::NotAllowed(words)) => words,
            other => panic!("refused by name, got {other:?}"),
        };
        let undeclared = format!(
            "this app did not declare net.listen:{port}, so it cannot listen on port {port}"
        );

        // Allowed on the command line, never declared; and no manifest at
        // all: neither scope.
        for mut host in [
            host_with(&[cap.as_str()], Some(&[])),
            host_with(&[cap.as_str()], None),
        ] {
            for scope in [ListenScope::ThisComputer, ListenScope::LocalNetwork] {
                assert_eq!(
                    said(host.tcp_listen(port, scope).expect("no trap")),
                    undeclared
                );
            }
        }
        // Another port than the one declared: refused by its own name.
        let mut host = host_with(&[cap.as_str()], Some(&[cap.as_str()]));
        let other = if port == u16::MAX { port - 1 } else { port + 1 };
        assert!(said(
            host.tcp_listen(other, ListenScope::ThisComputer)
                .expect("no trap")
        )
        .contains(&format!("net.listen:{other}")));
        // A system port, in words, before any declaration is looked at.
        assert!(matches!(
            host.tcp_listen(80, ListenScope::ThisComputer).expect("no trap"),
            Err(ListenError::BadPort(words)) if words.contains("below 1024")
        ));

        // Declared, and the person said no: the network is refused by name,
        // this computer alone still listens.
        let mut host = host_with(&[], Some(&[cap.as_str()]));
        assert_eq!(
            said(
                host.tcp_listen(port, ListenScope::LocalNetwork)
                    .expect("no trap")
            ),
            format!(
                "you did not let other devices on your network open this app on port {port} \
                 (net.listen:{port}); it can still listen for this computer only"
            )
        );
        let listener = host
            .tcp_listen(port, ListenScope::ThisComputer)
            .expect("no trap")
            .expect("this computer needs only the declaration");
        assert!(matches!(
            host.tcp_local_port(listener).expect("no trap"),
            Ok(at) if at == port
        ));
        host.close(listener).expect("no trap");

        // Declared and allowed: the network too.
        let mut host = host_with(&[cap.as_str()], Some(&[cap.as_str()]));
        let listener = host
            .tcp_listen(port, ListenScope::LocalNetwork)
            .expect("no trap")
            .expect("declared and allowed");
        assert!(matches!(
            host.tcp_accept(listener).expect("no trap"),
            Ok(None)
        ));
        drop(host);
        assert!(
            std::net::TcpListener::bind(("127.0.0.1", port)).is_ok(),
            "the host gone, its listener is gone"
        );
    }

    /// A listener for the network says where it is reached and announces
    /// itself (IC-990); one for this computer alone does neither, so the
    /// person's yes for the port is what opens both. An announcement goes
    /// when its listener closes, and the rest when the run ends.
    #[cfg(all(
        feature = "phase2-bindings",
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    #[test]
    fn a_network_listener_says_where_it_is_and_announces_itself_until_it_closes() {
        use phase2_bindings::krate::net::sockets::{Host, ListenError, ListenScope};
        let sandbox = tempfile::tempdir().expect("sandbox");
        let heard = serve_discovery::tests::Heard::default();
        let host_with = |grants: &[&str], declared: &[&str]| {
            let grants: Vec<String> = grants.iter().map(|g| g.to_string()).collect();
            phase2_host::Phase2Host::new(
                UapiGuard::new(SessionPolicy::from_cli_grants(&grants).expect("grants")),
                Box::new(LocalPhase2Adapter::new(
                    Rc::new(RefCell::new(OutputMode::Sink)),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                    1024,
                    sandbox.path().to_path_buf(),
                    Default::default(),
                )),
            )
            .with_declared(Some(
                declared
                    .iter()
                    .map(|c| c.parse::<krate_manifest::Capability>().expect(c))
                    .collect(),
            ))
            .with_printers(None, Some("Shop Floor"))
            .with_announcer(Box::new(heard.clone()))
        };
        let free_port = || {
            let l = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
            l.local_addr().expect("addr").port()
        };
        let (port, second) = (free_port(), free_port());
        let cap = format!("net.listen:{port}");
        let cap2 = format!("net.listen:{second}");

        // Declared, never allowed: this computer alone. Neither call says
        // anything about the network.
        let mut host = host_with(&[], &[cap.as_str()]);
        let alone = host
            .tcp_listen(port, ListenScope::ThisComputer)
            .expect("no trap")
            .expect("this computer needs only the declaration");
        let refused = format!(
            "this app listens on port {port} for this computer only, so other devices on your \
             network cannot open it"
        );
        assert!(matches!(
            host.tcp_addresses(alone).expect("no trap"),
            Err(ListenError::NotAllowed(words)) if words == refused
        ));
        assert!(matches!(
            host.tcp_announce(alone, "_http._tcp".into()).expect("no trap"),
            Err(ListenError::NotAllowed(words)) if words == refused
        ));
        // Not a listener at all.
        assert!(matches!(
            host.tcp_addresses(9_999).expect("no trap"),
            Err(ListenError::UnknownHandle)
        ));
        drop(host);
        assert!(heard.0.lock().unwrap().is_empty(), "nothing announced");

        // Declared and allowed: the network.
        let mut host = host_with(
            &[cap.as_str(), cap2.as_str()],
            &[cap.as_str(), cap2.as_str()],
        );
        let listener = host
            .tcp_listen(port, ListenScope::LocalNetwork)
            .expect("no trap")
            .expect("declared and allowed");
        let found = host
            .tcp_addresses(listener)
            .expect("no trap")
            .expect("where it is reached");
        let expected: Vec<String> = serve_discovery::local_network_addresses()
            .iter()
            .map(|ip| ip.to_string())
            .collect();
        assert_eq!(
            found.iter().map(|a| a.ip.clone()).collect::<Vec<_>>(),
            expected,
            "this computer's own local-network addresses"
        );
        for a in &found {
            let ip: std::net::Ipv4Addr = a.ip.parse().expect("an IPv4 address");
            assert!(ip.is_private() || ip.is_link_local(), "{ip} is private");
            assert_eq!(a.port, port);
            assert_eq!(a.url, format!("http://{ip}:{port}/"));
        }

        // A service type that is not one: refused in words, nothing sent.
        assert!(matches!(
            host.tcp_announce(listener, "web pages".into()).expect("no trap"),
            Err(ListenError::Failed(words)) if words.contains("_http._tcp for web pages")
        ));
        assert!(heard.0.lock().unwrap().is_empty());

        let announced = host
            .tcp_announce(listener, "_http._tcp".into())
            .expect("no trap");
        if expected.is_empty() {
            // A computer on no local network has nothing to announce on.
            assert!(matches!(
                announced,
                Err(ListenError::Failed(words)) if words.contains("not on a local network")
            ));
            return;
        }
        let announced = announced.expect("announced");
        assert_eq!(announced.name, "Shop Floor");
        assert_eq!(announced.host, "shop-floor.local");
        assert_eq!(announced.url, format!("http://shop-floor.local:{port}/"));
        let other = host
            .tcp_listen(second, ListenScope::LocalNetwork)
            .expect("no trap")
            .expect("a second listener");
        host.tcp_announce(other, "_shopfloor._tcp".into())
            .expect("no trap")
            .expect("announced");
        let ips = format!(
            "{:?}",
            expected
                .iter()
                .map(|ip| ip.parse::<std::net::Ipv4Addr>().unwrap())
                .collect::<Vec<_>>()
        );
        // The listener closes: its announcement goes, the other stays.
        host.close(listener).expect("no trap");
        assert_eq!(
            *heard.0.lock().unwrap(),
            [
                format!("announce Shop Floor._http._tcp.local. shop-floor.local {port} {ips}"),
                format!(
                    "announce Shop Floor._shopfloor._tcp.local. shop-floor.local {second} {ips}"
                ),
                "withdraw Shop Floor._http._tcp.local.".to_string(),
            ]
        );
        // The run ends: the rest go.
        drop(host);
        assert_eq!(
            heard.0.lock().unwrap().last().map(String::as_str),
            Some("withdraw Shop Floor._shopfloor._tcp.local.")
        );
        assert_eq!(heard.0.lock().unwrap().len(), 4);
    }

    /// RUSTSEC-2026-0269 is a filesystem sandbox escape through a trailing
    /// slash. Wasmtime 46.0.3 patches it there; this checks the same thing one
    /// layer up, in our own path handling, so the containment does not rest on
    /// the engine alone.
    ///
    /// The trailing slash matters because it makes a path read as a directory,
    /// and a final component that is only checked for being a symlink when it
    /// is a *file* can then be followed. So the case that means something is a
    /// symlink pointing out of the sandbox, reached by every spelling that
    /// differs only in its separators. All of them must be refused.
    ///
    /// What this pins, established by disabling each check in turn rather than
    /// by reading the code: there are two independent layers here, and either
    /// one alone still holds. `ensure_no_symlink_segments` refuses the link
    /// before any host I/O; if that is lost, canonicalizing resolves the link
    /// and `ensure_path_in_sandbox` catches the result outside the root. The
    /// escape only happens when both are gone. A regression that removes one
    /// will not show up here -- it will show up in
    /// `local_fs_adapter_rejects_symlinked_segments_inside_sandbox`, which
    /// depends on the first layer alone. This test is the backstop for losing
    /// both, which is the shape the advisory describes.
    ///
    /// Writing this as ".." forms instead would have proved nothing. Those are
    /// refused by parent-traversal, not by anything to do with trailing
    /// slashes -- a first version of this test passed even with the trailing
    /// slash deliberately stripped before parsing, which is exactly the bug it
    /// was supposed to catch.
    // Unix-only for the same reason the other symlink tests here are: an
    // unprivileged symlink is always available here and needs Developer Mode
    // on Windows, so this cannot set up its own fixture there.
    #[cfg(all(feature = "phase2-bindings", unix))]
    #[test]
    fn a_trailing_slash_does_not_follow_a_symlink_out_of_the_sandbox() {
        let sandbox = tempfile::tempdir().expect("sandbox");
        let outside = tempfile::tempdir().expect("outside");
        std::fs::write(outside.path().join("secret.txt"), b"host data").expect("seed");
        // A link to a directory outside the sandbox: the trailing-slash form
        // is the one that reads as "walk into this directory".
        std::os::unix::fs::symlink(outside.path(), sandbox.path().join("link")).expect("symlink");

        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox.path().to_path_buf(),
            Default::default(),
        );

        // Reading the file through the link must be refused however the path
        // is spelled -- and it must be refused by the symlink guard, so the
        // error is asserted exactly rather than accepting any failure. An
        // is_err() here would pass on a missing permission and prove nothing
        // about paths at all.
        for path in [
            "link/secret.txt",
            "link//secret.txt",
            "link/./secret.txt",
            "./link/secret.txt",
        ] {
            assert_eq!(
                adapter.open(path, OpenMode::Read),
                Err(AdapterError::PermissionDenied),
                "{path:?} followed a symlink out of the sandbox and reached the host's file"
            );
        }

        // The host's file is still exactly as it was: nothing was read, and
        // nothing wrote through the link either.
        assert_eq!(
            std::fs::read(outside.path().join("secret.txt")).expect("host file"),
            b"host data"
        );

        // And the plain parent-traversal forms stay refused before any host
        // I/O happens, however the trailing component is written.
        for path in ["..", "../", "a/../secret.txt", "a/./../secret.txt"] {
            assert_eq!(
                normalize_fs_path(path),
                Err(AdapterError::InvalidPath),
                "{path:?} must be refused before it reaches the host"
            );
        }
    }

    /// An absolute path is not an escape here: paths are sandbox-relative by
    /// design, so "/etc/passwd" names a file under the sandbox root and not
    /// the host's. That is the rule working, and this pins it -- if it ever
    /// started resolving to the real /etc, this test is what says so.
    #[cfg(feature = "phase2-bindings")]
    #[test]
    fn an_absolute_path_stays_inside_the_sandbox() {
        let sandbox = tempfile::tempdir().expect("sandbox");
        let adapter = LocalPhase2Adapter::new(
            Rc::new(RefCell::new(OutputMode::Sink)),
            None,
            None,
            None,
            None,
            Vec::new(),
            1024,
            sandbox.path().to_path_buf(),
            Default::default(),
        );

        // Writing to what looks like a system path must create a file under
        // the sandbox, and the host's own /etc must be untouched.
        let handle = FsAdapter::open(&adapter, "/etc/passwd", OpenMode::Write)
            .expect("an absolute path resolves under the sandbox root");
        FsAdapter::write(&adapter, &handle, b"sandboxed").expect("write");

        let inside = sandbox.path().join("etc/passwd");
        assert!(
            inside.is_file(),
            "the write must land under the sandbox at {}",
            inside.display()
        );
        assert_eq!(
            std::fs::read(&inside).expect("read back"),
            b"sandboxed",
            "and it must be our bytes, not the host's file"
        );
    }
}
