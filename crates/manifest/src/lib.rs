//! Krate sidecar manifest parser.
//!
//! A Krate app is still a plain `.wasm` component, but it may sit next to a
//! `manifest.toml` that declares identity, entry world, and requested
//! capabilities.

use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

use krate_adapter_common::path::LogicalPath;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PHASE2_CLI_WORLD: &str = "krate:app/cli@0.1.0";
pub const PHASE3_GUI_WORLD: &str = "krate:app/gui@0.2.0";

/// Older world names this runtime still hosts (IC-016).
///
/// The compatibility window, written down. Krate's promise is that a file
/// somebody was sent keeps opening, and an app is not broken merely because
/// its contract has a lower number than today's.
///
/// Hosting an older world costs nothing at the linker: a component imports
/// only the interfaces it actually uses, so a world that has since GROWN
/// still satisfies it. Measured rather than assumed -- adding an interface
/// to the world and rebuilding left all 16 shipped apps running. What was
/// stopping them was this list, which did not exist: an app declaring
/// `krate:app/gui@0.1.0` was refused at manifest validation, before the
/// linker it would have satisfied was ever consulted.
///
/// An entry leaves this list only when its contract can no longer be
/// honoured -- an interface removed, or a signature changed in a way no
/// adaptation covers. That is a deliberate, announced act, and the refusal
/// says so rather than reading as a defect.
const SUPPORTED_OLDER_WORLDS: &[(&str, AppWorld)] = &[
    // The GUI world before the Phase 3 interfaces were added. Its apps
    // import a strict subset of what gui@0.2.0 provides.
    ("krate:app/gui@0.1.0", AppWorld::Phase3Gui),
];

/// World names this runtime deliberately no longer hosts, and why.
///
/// Named rather than merely absent, so the refusal can say what happened
/// instead of "unsupported", which reads as a bug in the file. A person
/// whose app stopped opening deserves the reason and the move.
const RETIRED_WORLDS: &[(&str, &str)] = &[(
    "krate:phase1/host@0.0.1",
    "Phase 1 was the prototype interface; every app has been rebuilt since. \
     Open it with `krate` and choose \"Make a change\" to rebuild it against \
     the current one.",
)];
const MAX_NET_CONNECT_HOST_BYTES: usize = 253;

const KRATE_CAPABILITY_SPECS: &[CapabilitySpec] = &[
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "io", "stdin", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "io", "stdout", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "io", "stderr", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "io", "args", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "io", "log", true),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase2, "fs", "read", "<path-glob>", false),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase2, "fs", "write", "<path-glob>", false),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase2, "fs", "list", "<path-glob>", false),
    // The app's own key-value store. Resource-free because there is no path to
    // scope: the app cannot name a location, so the grant is simply "may this
    // app remember things" rather than "may this app read this folder".
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "store", "kv", false),
    // The app's own database. Resource-free for the same reason as kv: the app
    // names tables, never a file, so the grant is "may this app keep a
    // database" rather than access to a location.
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "store", "sql", false),
    // Sign-in tokens and keys the app keeps for itself, encrypted at rest.
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "store", "secret", false),
    // A key-value bucket shared between the machines that hold its invite
    // code, synced through krate.tech. Resource-free: the app names keys,
    // never a location. Never default-granted -- data leaving the machine is
    // exactly what a person must be asked about, and the consent wording
    // says who can see it (anyone with the code).
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "store", "shared", false),
    // An organisation's team data for its own private app (IC-951): records
    // kept in the organisation's store on its hub, shared with the
    // organisation's people who use the app. Resource-free: the app names
    // collections and records, never a location, and which organisation is
    // the bundle's signed mark, not something the app chooses. Never
    // default-granted: data leaving the machine for the organisation is
    // what the consent line says.
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "store", "org", false),
    // Storage shared between apps from one publisher, in a named group
    // (IC-738). Scoped to the group's name, because that is what a person
    // is told they are agreeing to share. Never default-granted: sharing
    // data between apps is a question for the person. Declaring it is not
    // membership -- the publisher's signed list decides that, and an app it
    // does not name is refused whatever the person granted.
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase2,
        "store",
        "group",
        "<group-name>",
        false,
    ),
    // More memory than the default 256 MiB, in MiB (the capability survey's
    // item 3; K-416). Without it a double-clicked app could never have more:
    // `--mem-limit` exists only for someone typing a command. Declared, it
    // reaches the person as one consent line -- "use up to 1 GB of memory"
    // -- so a photo editor can ask and the person can decide. Never
    // default-granted: on a small machine it is a real question.
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase2, "memory", "budget", "<MiB>", false),
    // Random bytes from the OS. Resource-free because there is nothing to
    // scope -- entropy has no location and reveals nothing about the machine.
    //
    // Not default-granted even so. It costs an app one line to declare, and a
    // person reading the permission list learns that this app draws random
    // numbers, which is worth knowing for anything that generates keys or ids.
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "random", "bytes", false),
    // Running a program on the computer the app opens on (IC-977): a
    // compiler, a formatter, a language server, a debugger. Scoped to one
    // program by its bare name -- `process.run:cargo` -- so the person is
    // asked about exactly what will run, and a name with a folder, a
    // wildcard or a shell character is refused right here. Never
    // default-granted, never in a tab or on a phone: a program has the
    // person's own power, which is what the consent line says.
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase2,
        "process",
        "run",
        "<program>",
        false,
    ),
    // The person's own shell in a terminal (IC-977). The widest grant
    // Krate has -- a shell can do anything the person can -- so it is its
    // own line on the card, never implied by any `process.run`.
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "process", "terminal", false),
    // A serial device the person picks (IC-985): a lab instrument, a
    // sensor, a board on a USB serial line. Resource-free: the app never
    // names a port -- it asks, the person chooses one from the system's
    // list, and that pick is the grant, for that port, for that run. Never
    // default-granted, never on a phone; in a tab where the browser has Web
    // Serial (IC-992).
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "device", "serial", false),
    // A printer the person picks (IC-986): a label printer on the packing
    // bench, the office laser for job travellers. Resource-free: the app
    // never names a printer -- it asks, the person chooses one from the
    // system's list, and that pick is remembered for the app so the next
    // label prints with no dialog. Never default-granted, never in a tab or
    // on a phone.
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "device", "printer", false),
    // A USB device the person picks (IC-988): a radio dongle, an instrument
    // with its own protocol. Scoped to one device model by its vendor and
    // product ids in hex -- `device.usb:1915:7777` -- exact, no wildcard, and
    // an app may name several. The app never lists devices: the person picks
    // one connected device of a named model, and that pick is the grant, for
    // that device, for that run. Never default-granted, never on a phone; in
    // a tab where the browser has WebUSB (IC-992).
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase2,
        "device",
        "usb",
        "<vendor-id>:<product-id>",
        false,
    ),
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase2,
        "fs",
        "remove",
        "<path-glob>",
        false,
    ),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase2, "fs", "mkdir", "<path-glob>", false),
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase2,
        "net",
        "connect",
        "<host>:<port>",
        false,
    ),
    // Serving the people on the network (IC-987): a factory or lab app that
    // tablets and the floor's other computers open. Scoped to one port, 1024
    // or above, so the person is asked about exactly the door that opens and
    // a system port can never be declared. Never default-granted. The app
    // picks the scope when it listens: other devices need the person's yes;
    // this computer alone (loopback) needs only the declaration, because
    // nothing outside the computer can reach it. Never in a tab or on a phone.
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase2, "net", "listen", "<port>", false),
    // A company connection (IC-952): an organisation's admin set up an API's
    // address and credential once, under this name, and the runtime adds the
    // credential to this app's requests to that address. The app never holds
    // the credential, and reaching the address needs no `net.connect`: the
    // connection is the grant. Only an organisation's private app gets one,
    // and only for the people and apps the organisation chose.
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase2,
        "net",
        "connection",
        "<connection-name>",
        false,
    ),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "time", "clock", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "time", "monotonic", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "time", "sleep", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "locale", "info", true),
    CapabilitySpec::resource_free(CapabilityPhase::Phase2, "locale", "format", true),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "window", "create", true),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "clipboard", "read", false),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "clipboard", "write", false),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "menu", "system", false),
    // Handing a link to the person's browser. Not default-granted: opening a
    // URL is an outward action, and an app that does it unasked is spam.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "ui", "open-url", false),
    // Desktop notifications, for the same reason.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "ui", "notify", false),
    // A tray icon (IC-1003): an explicit ask, because while it is shown the
    // app may keep running with no window -- the one exception to "the app
    // ends when its last window closes" -- and the person is told so.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "ui", "tray", false),
    // K-175: declarable since Phase 3, and the runtime has never had a host
    // function for it. The wordings, the mime scoping and the validation were
    // all correct; what was missing was winit's DroppedFile/HoveredFile
    // reaching an event an app can poll.
    //
    // That landed: `file-dropped` and `file-hovering` on the Phase 4 event
    // variant, the adapters wired, and the drop checked at the moment it
    // arrives so an app that did not declare this is handed nothing (K-175,
    // K-420). The promise can be put in front of a person now, because the
    // runtime keeps it.
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase3,
        "ui",
        "dropzone",
        "<mime-type>",
        false,
    ),
    // Message and confirm boxes show text and take a click -- no data
    // moves -- so they are granted to every app. The WILDCARD is not: a
    // default-granted `ui.dialog:*` silently covered file-open, file-save
    // and open-folder at the policy layer, which made the "explicit ask"
    // promotion of the file dialogs hollow -- every app had them through
    // the star without declaring anything (K-086). `*` stays declarable,
    // as an explicit ask meaning "all dialogs", and walls as one.
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "dialog", "message", true),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "dialog", "confirm", true),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "dialog", "*", false),
    // The file dialogs are explicit asks. They were default-granted while
    // unimplemented ("a request that does not work would put a line in front
    // of a person that means nothing"), with a note that said to promote them
    // the day dialogs landed on all three systems. That day came and the note
    // sat stale -- rfd serves the picker on macOS, Windows and Linux
    // (choose_file_on_host) -- until an outside reviewer quoted the comment
    // back as proof the permission list names things that do not work.
    // Choosing a file is a real decision, so it is asked for.
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "dialog", "file-open", false),
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "ui", "dialog", "file-save", false),
    // The folder pick is the biggest dialog grant -- a subtree, not one
    // file -- so it is an explicit ask like the file dialogs. It is also the
    // designed answer to K-075: apps that work on "a folder of yours" ask
    // for this instead of an fs scope, and the person's pick draws the
    // boundary at run time.
    CapabilitySpec::resource_scoped(
        CapabilityPhase::Phase3,
        "ui",
        "dialog",
        "open-folder",
        false,
    ),
    // Drawing with the GPU. Default-granted. When this was written canvas2d
    // refused every call; it now carries 16 working functions and shipped
    // games sit on it, so the name gates real behaviour. The stale version of
    // this comment ("refuse every call") was quoted in the same review as
    // proof the list cannot be trusted -- comments about capability reality
    // rot faster than any other kind, which is why interface-parity.md is
    // generated instead. See docs/book/src/reference/interface-parity.md.
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "gfx", "gpu", "basic", true),
    // GPU compute, which is a general-purpose processor an app can keep busy,
    // so it is asked for rather than granted. Also not implemented yet.
    CapabilitySpec::resource_scoped(CapabilityPhase::Phase3, "gfx", "gpu", "compute", false),
    // Playing sound OUT through the speakers is default-granted, like opening a
    // window: it is the app doing its obvious job, not reaching for the
    // person's data. It was classified as sensitive as the microphone, which
    // meant a music player opened silent -- the audio was never granted and,
    // being optional, was never even asked about. Output is not input.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "audio", "playback", true),
    // Capturing sound FROM the microphone stays opt-in: that is the person's
    // room, and recording it is exactly the kind of thing consent exists for.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "audio", "capture", false),
    // The camera is the most sensitive door Krate opens: it is the person's
    // face and their room, and unlike a file pick there is no moment where
    // they choose what it sees. Opt-in, always asked for, and never granted
    // by default -- and the host asks the operating system too, so the
    // machine's own indicator light is the second, unfakeable signal.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "camera", "capture", false),
    // Where the person is (IC-917): opt-in and never granted by default, as
    // the camera, and the phone asks too -- its own prompt is the second,
    // unfakeable signal, and its location arrow shows while it is read.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "location", "read", false),
    // Bluetooth devices the person picks (IC-917): opt-in, and even granted
    // an app reaches only the one device the person taps in Krate's list.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "bluetooth", "connect", false),
    // Adding pictures to the person's photo library (IC-920): opt-in, and
    // the phone asks for add-only access, so the app can add, never look.
    CapabilitySpec::resource_free(CapabilityPhase::Phase3, "photos", "add", false),
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub app: App,
    #[serde(default)]
    pub capabilities: Vec<CapabilityRequest>,
}

impl Manifest {
    pub fn parse(input: &str) -> Result<Self> {
        let manifest: Self =
            toml::from_str(input).map_err(|err| ManifestError::Toml(err.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn parse_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let input = std::fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&input)
    }

    pub fn declared_capabilities(&self) -> Result<Vec<Capability>> {
        self.capabilities
            .iter()
            .map(|request| request.cap.parse())
            .collect()
    }

    /// The capabilities an app declared but can run without (CP2, F-049,
    /// F-103).
    ///
    /// The manifest has carried `required = false` since Phase 2 and nothing
    /// in the tree ever read it: every caller asked for the declared set or
    /// the required set, so an optional capability was declared, shown to a
    /// person, and then treated exactly like a required one. This is the
    /// accessor the broker needs to tell them apart -- an optional
    /// capability that is missing must not stop the app starting, and the
    /// app may ask for it at the moment the feature is used instead.
    pub fn optional_capabilities(&self) -> Result<Vec<Capability>> {
        self.capabilities
            .iter()
            .filter(|request| !request.required)
            .map(|request| request.cap.parse())
            .collect()
    }

    pub fn required_capabilities(&self) -> Result<Vec<Capability>> {
        self.capabilities
            .iter()
            .filter(|request| request.required)
            .map(|request| request.cap.parse())
            .collect()
    }

    pub fn to_toml_pretty(&self) -> Result<String> {
        self.validate()?;
        toml::to_string_pretty(self).map_err(|err| ManifestError::Toml(err.to_string()))
    }

    fn validate(&self) -> Result<()> {
        validate_app_id(&self.app.id)?;
        validate_required("app.name", &self.app.name)?;
        validate_display_text("app.name", &self.app.name)?;
        validate_required("app.version", &self.app.version)?;
        validate_required_path("app.entry", &self.app.entry)?;

        let world = self.app_world()?;

        let mut seen = BTreeSet::new();
        for request in &self.capabilities {
            let cap: Capability = request.cap.parse()?;
            validate_required("capability.rationale", &request.rationale)?;
            validate_display_text("capability.rationale", &request.rationale)?;
            if !seen.insert(cap.to_string()) {
                return Err(ManifestError::DuplicateCapability {
                    cap: request.cap.clone(),
                });
            }
            cap.check_world(world)?;
        }

        Ok(())
    }

    pub fn app_world(&self) -> Result<AppWorld> {
        AppWorld::from_world_name(&self.app.world)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub id: String,
    pub name: String,
    pub version: String,
    pub entry: PathBuf,
    pub world: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityRequest {
    pub cap: String,
    pub rationale: String,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppWorld {
    Phase2Cli,
    Phase3Gui,
}

impl AppWorld {
    pub fn from_world_name(world: &str) -> Result<Self> {
        match world {
            PHASE2_CLI_WORLD => return Ok(Self::Phase2Cli),
            PHASE3_GUI_WORLD => return Ok(Self::Phase3Gui),
            _ => {}
        }
        // Inside the compatibility window: an older contract this runtime
        // still honours, hosted by the world that superseded it.
        if let Some((_, hosted_by)) = SUPPORTED_OLDER_WORLDS
            .iter()
            .find(|(name, _)| *name == world)
        {
            return Ok(*hosted_by);
        }
        Err(ManifestError::UnsupportedWorld {
            world: world.to_string(),
        })
    }

    /// Why a world is not hosted, in words a person can act on.
    ///
    /// A retired contract and a name Krate has never seen are different
    /// situations with different moves, and "unsupported app world" for both
    /// tells somebody nothing about which they have.
    pub fn explain_unsupported(world: &str) -> String {
        if let Some((_, reason)) = RETIRED_WORLDS.iter().find(|(name, _)| *name == world) {
            return format!("`{world}` is no longer supported. {reason}");
        }
        format!(
            "`{world}` is not an app interface this copy of Krate knows. If \
             somebody sent you this app recently, it may need a newer Krate: \
             https://krate.tech/open"
        )
    }

    /// Every world name this runtime accepts, current and older.
    pub fn supported_world_names() -> Vec<&'static str> {
        let mut names = vec![PHASE2_CLI_WORLD, PHASE3_GUI_WORLD];
        names.extend(SUPPORTED_OLDER_WORLDS.iter().map(|(name, _)| *name));
        names
    }

    pub fn world_name(self) -> &'static str {
        match self {
            Self::Phase2Cli => PHASE2_CLI_WORLD,
            Self::Phase3Gui => PHASE3_GUI_WORLD,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityPhase {
    Phase2,
    Phase3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilitySpec {
    phase: CapabilityPhase,
    module: &'static str,
    action: &'static str,
    resource: Option<&'static str>,
    default_granted: bool,
    /// Can the runtime actually do this?
    ///
    /// A capability the manifest accepts is a promise: it is shown on the
    /// consent sheet in plain words, and a person reads it before they say
    /// yes. `ui.dropzone` has been declarable since Phase 3 with zero host
    /// functions behind it -- an app could declare it, a person could be
    /// told the app would "accept files you drag onto it", and nothing would
    /// ever arrive (K-175, the same hollow-permission shape as K-086).
    ///
    /// Recorded here rather than fixed by deleting the capability, because
    /// the design is wanted and the wordings, the mime scoping and the
    /// validation are all correct already. What was missing is anything that
    /// stops the promise reaching a person before the runtime can keep it.
    implemented: bool,
}

impl CapabilitySpec {
    const fn resource_free(
        phase: CapabilityPhase,
        module: &'static str,
        action: &'static str,
        default_granted: bool,
    ) -> Self {
        Self {
            phase,
            module,
            action,
            resource: None,
            default_granted,
            implemented: true,
        }
    }

    const fn resource_scoped(
        phase: CapabilityPhase,
        module: &'static str,
        action: &'static str,
        resource: &'static str,
        default_granted: bool,
    ) -> Self {
        Self {
            phase,
            module,
            action,
            resource: Some(resource),
            default_granted,
            implemented: true,
        }
    }

    /// A capability the specs name and the runtime cannot yet honour.
    ///
    /// Declared here so the gap is a fact the code carries rather than a
    /// line in a bug report, and so `krate check` can refuse it instead of
    /// letting the promise reach a consent sheet.
    ///
    /// Nothing calls it today, and that is the point: every capability in
    /// the catalog is implemented. `ui.dropzone` was the last one that was
    /// not, and making it real (K-175) emptied this. Kept, because the next
    /// capability to be specified before it is built needs exactly this,
    /// and rediscovering the mechanism is how a hollow promise reaches a
    /// consent sheet again.
    #[allow(dead_code)]
    const fn not_implemented(self) -> Self {
        Self {
            implemented: false,
            ..self
        }
    }

    /// Whether the runtime can honour this capability today.
    pub fn implemented(&self) -> bool {
        self.implemented
    }

    pub fn phase(&self) -> CapabilityPhase {
        self.phase
    }

    pub fn module(&self) -> &'static str {
        self.module
    }

    pub fn action(&self) -> &'static str {
        self.action
    }

    pub fn resource(&self) -> Option<&'static str> {
        self.resource
    }

    pub fn name(&self) -> String {
        format!("{}.{}", self.module, self.action)
    }

    pub fn display_pattern(&self) -> String {
        match self.resource {
            Some(resource) => format!("{}:{resource}", self.name()),
            None => self.name(),
        }
    }

    pub fn default_granted(&self) -> bool {
        self.default_granted
    }

    fn default_capability(&self) -> Result<Capability> {
        Capability::new(self.module(), self.action(), self.resource())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Capability {
    module: String,
    action: String,
    resource: Option<String>,
}

/// [`Capability::works_in_a_tab`] by module and action, for a spec in the
/// catalog (the authoring pack's "opens from a link" column).
pub fn works_in_a_tab(module: &str, action: &str) -> bool {
    matches!(
        (module, action),
        ("io", "stdout" | "stderr" | "args" | "log")
            | ("random", "bytes")
            | ("time", _)
            | ("locale", _)
            | ("ui", "window" | "clipboard" | "open-url")
            // net.ws rides the same grant (IC-974).
            | ("net", "connect")
            | ("store", "kv")
            // The app's own database (K-1149): the desktop's SQLite and
            // rules (crates/appsql) compiled for the tab (crates/sql-web),
            // kept per app in the browser's storage.
            | ("store", "sql")
            // An organisation's team data (G1): the copy, merge and
            // sealing are crates/orgdata in the validator module, the
            // page keeps the copy and syncs it (player/web/org-data.js).
            | ("store", "org")
            // The shared store and secrets (IC-974): the desktop's
            // local-first copy, merge and limits, synced with the hub the
            // Player came from (player/web/shared-store.js); secrets sealed
            // with a non-extractable WebCrypto key (secret-store.js).
            | ("store", "shared" | "secret")
            // Sound out (K-1134): Web Audio, an AudioWorklet fed from the
            // app's own buffers (player/web/audio-worklet.js), heard from
            // the person's first tap or key, as browsers require.
            | ("audio", "playback")
            // The device's senses (IC-974), each behind the same grant as
            // on desktop and then the browser's own prompt, whose "no" is
            // the desktop's refusal (player/web/hosts.js, player.js,
            // senses-proof.mjs): notifications (the Notification API),
            // where the device is (Geolocation), the camera and the
            // microphone (getUserMedia; the microphone through an
            // AudioWorklet into the app's own buffer). Share and speaking
            // aloud need no capability of their own.
            | ("ui", "notify")
            | ("location", "read")
            | ("camera", "capture")
            | ("audio", "capture")
            // The dialogs (IC-974): message and confirm as a sheet in the
            // page, open-file through the browser's file picker, save-file
            // as a download once the app lets go of what it wrote
            // (player/web/hosts.js, player.js). The folder dialog through
            // the browser's folder picker, or a .zip of the folder where a
            // browser has none (a phone), read only (IC-1010).
            | ("ui", "dialog")
            // The app's own folder (IC-1010): the browser's private storage
            // for the site, one folder per app, with the desktop's path rules
            // and grants (player/web/fs-worker.js).
            | ("fs", "read" | "write" | "list" | "mkdir" | "remove")
            // A file dropped on the app, judged by the desktop's own media
            // type table (krate_adapter_common::mime).
            | ("ui", "dropzone")
            // Serial and USB devices the person picks (IC-992), through the
            // browser's own Web Serial and WebUSB and its own device picker,
            // which only some browsers have: see [`tab_needs`].
            | ("device", "serial" | "usb")
            // More memory than apps normally get: a tab puts no Krate cap on
            // an app's memory at all -- the browser's own limit is the one
            // that holds -- so the grant asks nothing a tab cannot give. It
            // was greyed, and its being required (a Bevy app asks for 1 GB)
            // turned the whole card into "Open in Krate".
            | ("memory", "budget")
    )
}

/// The browser API a capability needs in a tab, for those only some
/// browsers have (IC-992): `serial` (Web Serial) for `device.serial`, `usb`
/// (WebUSB) for `device.usb`, both in Chrome and Edge and not in Safari or
/// Firefox. The Player's consent card treats such a capability as one a tab
/// cannot give in a browser without it, and says to open the app in Chrome
/// or Edge, or in Krate; the authoring pack's column says "Chrome and Edge".
pub fn tab_needs(module: &str, action: &str) -> Option<&'static str> {
    match (module, action) {
        ("device", "serial") => Some("serial"),
        ("device", "usb") => Some("usb"),
        _ => None,
    }
}

impl Capability {
    pub fn new(module: &str, action: &str, resource: Option<&str>) -> Result<Self> {
        validate_ident("capability module", module)?;
        validate_ident("capability action", action)?;

        let cap_name = format!("{module}.{action}");
        let spec = supported_capability_specs()
            .iter()
            .find(|spec| spec.module == module && spec.action == action)
            .ok_or_else(|| ManifestError::InvalidCapability {
                cap: cap_name.clone(),
                reason: "unknown Krate capability".to_string(),
            })?;

        // A capability the runtime cannot honour must not become a promise on
        // a consent sheet (K-175). Refused here, at the one place every
        // capability string passes through, so a manifest carrying it fails
        // where the fix is one line -- rather than at run time, after a
        // person has already been told the app can do it.
        if !spec.implemented {
            return Err(ManifestError::InvalidCapability {
                cap: cap_name,
                reason: "this capability is named in Krate's specs but the runtime cannot \
                         honour it yet, so declaring it would promise the person running \
                         the app something that never happens. Remove it; for files, \
                         `ui.dialog:file-open` works today"
                    .to_string(),
            });
        }
        let resource_required = spec.resource.is_some();
        let resource_was_present = resource.is_some();
        let mut resource = resource
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned);

        match (resource_required, resource.as_ref(), resource_was_present) {
            (true, None, _) => {
                return Err(ManifestError::InvalidCapability {
                    cap: cap_name,
                    reason: "this capability requires a resource after `:`".to_string(),
                });
            }
            (false, Some(_), _) | (false, None, true) => {
                return Err(ManifestError::InvalidCapability {
                    cap: cap_name,
                    reason: "this capability does not take a resource".to_string(),
                });
            }
            _ => {}
        }

        if let Some(resource) = resource.as_deref() {
            validate_capability_resource(module, action, resource).map_err(|reason| {
                ManifestError::InvalidCapability {
                    cap: format!("{cap_name}:{resource}"),
                    reason,
                }
            })?;
        }

        if let Some(current) = resource.as_deref() {
            resource = Some(
                canonicalize_capability_resource(module, action, current).ok_or_else(|| {
                    ManifestError::InvalidCapability {
                        cap: format!("{cap_name}:{current}"),
                        reason: "failed to canonicalize capability resource".to_string(),
                    }
                })?,
            );
        }

        Ok(Self {
            module: module.to_owned(),
            action: action.to_owned(),
            resource,
        })
    }

    pub fn module(&self) -> &str {
        &self.module
    }

    pub fn action(&self) -> &str {
        &self.action
    }

    /// Can an app built against `world` actually use this capability?
    /// (IC-243.)
    ///
    /// The CLI world imports no `ui`, `gfx`, `audio`, `camera` or `speech`
    /// interface at all, so a Phase 3 capability in a CLI manifest names
    /// something the app could not call even if every grant were given.
    /// Before this it validated fine: a CLI app could declare
    /// `ui.window:create`, `gfx.gpu:basic` and `ui.menu:system`, and a
    /// person would be shown all three on the consent sheet -- the same
    /// hollow-promise shape as K-175, arriving by a different road.
    ///
    /// One direction only. A Phase 2 capability in a GUI world is correct
    /// and ordinary: the GUI world imports the Phase 2 interfaces too, so a
    /// windowed app reads files and talks to the network like any other.
    pub fn check_world(&self, world: AppWorld) -> Result<()> {
        let spec = supported_capability_specs()
            .iter()
            .find(|spec| spec.module == self.module && spec.action == self.action);
        let Some(spec) = spec else {
            // An unknown capability cannot reach here -- `Capability::new`
            // refuses one -- and if it somehow did, that is not this
            // function's error to report.
            return Ok(());
        };
        if spec.phase == CapabilityPhase::Phase3 && world == AppWorld::Phase2Cli {
            return Err(ManifestError::InvalidCapability {
                cap: self.to_string(),
                reason: format!(
                    "this is a windowed-app capability and `{}` is the command-line \
                     interface, which imports no ui, gfx, audio, camera or speech at \
                     all -- the app could not use it even if it were granted. Build \
                     against `{}` if the app opens a window",
                    AppWorld::Phase2Cli.world_name(),
                    AppWorld::Phase3Gui.world_name(),
                ),
            });
        }
        Ok(())
    }

    pub fn resource(&self) -> Option<&str> {
        self.resource.as_deref()
    }

    pub fn is_default_granted(&self) -> bool {
        default_granted_capabilities().contains(self)
    }

    /// Whether a browser tab can give this capability (IC-956, IC-974): the
    /// one list the Player's consent card (crates/adapter-web web_policy.rs)
    /// and check-app's note for an app shared as a link both read.
    ///
    /// The rest work in Krate on a computer; the Player says so in those
    /// words rather than pretending, and a call to one is refused the same way.
    pub fn works_in_a_tab(&self) -> bool {
        works_in_a_tab(self.module(), self.action())
    }

    /// The browser API this capability needs in a tab, when only some
    /// browsers have it ([`tab_needs`]).
    pub fn tab_needs(&self) -> Option<&'static str> {
        tab_needs(self.module(), self.action())
    }

    /// Render a capability as a short plain phrase for a person, e.g.
    /// `fs.write:./checklist/**` -> "save files in ./checklist". Falls back to the
    /// technical form for anything without a friendly phrasing, so the label is
    /// always at least as informative as the raw capability. The exact capability
    /// is still shown alongside this in prompts and denials.
    pub fn plain(&self) -> String {
        let cap = self;
        let resource = cap.resource();
        match (cap.module(), cap.action()) {
            ("fs", "read") => match resource {
                Some(r) => format!("read files in {}", tidy_resource(r)),
                None => "read files".to_string(),
            },
            ("fs", "write") => match resource {
                Some(r) => format!("save files in {}", tidy_resource(r)),
                None => "save files".to_string(),
            },
            ("fs", "list") => match resource {
                Some(r) => format!("see the list of files in {}", tidy_resource(r)),
                None => "see the list of files".to_string(),
            },
            ("fs", "mkdir") => match resource {
                Some(r) => format!("create folders in {}", tidy_resource(r)),
                None => "create folders".to_string(),
            },
            ("fs", "remove") => match resource {
                Some(r) => format!("delete files in {}", tidy_resource(r)),
                None => "delete files".to_string(),
            },
            // A web address on its usual port (443) is said without it:
            // "connect to hub.krate.tech", not "hub.krate.tech:443".
            ("net", "connect") => match resource {
                Some(r) => format!(
                    "connect to {} over the network",
                    r.strip_suffix(":443").unwrap_or(r)
                ),
                None => "connect over the network".to_string(),
            },
            // IC-952: the organisation set the address and credential up; the
            // app never holds the credential.
            ("net", "connection") => match resource {
                Some(r) => format!(
                    "use your organisation's {r} connection (the app never sees its credential)"
                ),
                None => "use one of your organisation's connections".to_string(),
            },
            // IC-987: the question is about other devices; this computer
            // alone is never asked.
            ("net", "listen") => match resource {
                Some(port) => {
                    format!("let other devices on your network open this app on port {port}")
                }
                None => "let other devices on your network open this app".to_string(),
            },
            ("ui", "window") => "open a window on your screen".to_string(),
            ("ui", "clipboard") if cap.resource() == Some("read") => {
                "read from the clipboard".to_string()
            }
            ("ui", "clipboard") if cap.resource() == Some("write") => {
                "copy to the clipboard".to_string()
            }
            // Say what the app gains, not how it is stored. "read files in
            // checklist" described the mechanism and made saving a preference sound
            // like reading the user's folders.
            ("store", "kv") => "save its own settings and data".to_string(),
            ("store", "sql") => "keep its own database".to_string(),
            ("store", "secret") => "save sign-in details for itself".to_string(),
            ("memory", "budget") => match cap.resource().and_then(|mib| mib.parse::<u64>().ok()) {
                Some(mib) if mib >= 1024 && mib % 1024 == 0 => {
                    format!("use up to {} GB of memory", mib / 1024)
                }
                Some(mib) => format!("use up to {mib} MB of memory"),
                None => "use more memory than apps normally get".to_string(),
            },
            ("store", "group") => match cap.resource() {
                Some(group) => format!("share data in \"{group}\" with other apps its maker names"),
                None => "share data with other apps its maker names".to_string(),
            },
            // Says what the app does with it, not where the bytes come from.
            // Someone reading a permission list wants to know an app rolls dice or
            // generates a key, not that it reads an entropy pool.
            ("random", "bytes") => "use random numbers".to_string(),
            ("ui", "open-url") => "open links in your browser".to_string(),
            ("ui", "notify") => "send you notifications".to_string(),
            ("ui", "tray") => {
                "show an icon in your menu bar and keep running there after its windows close"
                    .to_string()
            }
            ("audio", "capture") => "listen through your microphone".to_string(),
            ("audio", "playback") => "play sound through your speakers".to_string(),
            ("time", "clock") => "read the current time".to_string(),
            ("io", "stdout") => "print output".to_string(),
            ("io", "stderr") => "print messages about what it is doing".to_string(),
            ("io", "args") => "read what it was started with".to_string(),
            ("io", "stdin") => "read what you type into it".to_string(),
            ("io", "log") => "write to its own log".to_string(),
            ("time", "monotonic") | ("time", "sleep") => "measure and wait for time".to_string(),
            ("locale", _) => "read your language and number format".to_string(),
            ("store", "org") => {
                "keep data shared with your team, sealed so only its members can read it"
                    .to_string()
            }
            ("store", "shared") => "share data with people who have its invite code".to_string(),
            ("camera", "capture") => "use your camera".to_string(),
            ("location", "read") => "know where you are".to_string(),
            ("bluetooth", "connect") => "connect to Bluetooth devices".to_string(),
            // IC-985: the person picks the device; the line says so.
            ("device", "serial") => "talk to a serial device you choose".to_string(),
            // IC-986: the person picks the printer; the line says so.
            ("device", "printer") => "print to a printer you choose".to_string(),
            // IC-988: the person picks the device, of a model the manifest
            // names by its ids; the line says both.
            ("device", "usb") => match resource {
                Some(ids) => format!("talk to the {ids} USB device you choose"),
                None => "talk to a USB device you choose".to_string(),
            },
            ("photos", "add") => "add pictures to your photo library".to_string(),
            // IC-977: what a program can do, said plainly. A build runs the
            // project's own code (build scripts, macros, tests), so cargo
            // gets the sentence that is true of it.
            ("process", "run") => match resource {
                Some("cargo") => {
                    "run cargo on this computer: a project's build can run any code it contains"
                        .to_string()
                }
                Some(program) => {
                    format!("run {program} on this computer: it can do what you can")
                }
                None => "run programs on this computer: they can do what you can".to_string(),
            },
            ("process", "terminal") => {
                "open a terminal on this computer: it can do anything you can".to_string()
            }
            ("gfx", "gpu") => "draw with your graphics card".to_string(),
            ("ui", "menu") => "show its own menus".to_string(),
            // Each dialog in its own words: the consent window lists them one
            // per line, and five lines of "show you dialogs and file pickers"
            // told a person nothing about which is the export (K-1317).
            ("ui", "dialog") => match resource {
                Some("file-open") => "open a file you choose".to_string(),
                Some("file-save") => "save a file where you choose".to_string(),
                Some("open-folder") => "use a folder you choose".to_string(),
                Some("message") => "show you a message".to_string(),
                Some("confirm") => "ask you to confirm something".to_string(),
                _ => "show you dialogs and file pickers".to_string(),
            },
            // Unknown module/action: the technical form is the honest fallback.
            _ => cap.to_string(),
        }
    }
}

/// The longest program name `process.run` takes.
pub const MAX_PROGRAM_NAME_BYTES: usize = 64;

/// Is `name` a program `process.run:<program>` may name (IC-977)?
///
/// A bare name only -- `cargo`, `rust-analyzer`, `lldb-dap`, `python3.12`:
/// letters, digits, `-`, `_`, `.` and `+`, starting with a letter or digit.
/// The host finds it on the person's PATH, so the manifest says WHICH
/// program and never WHERE: a folder (`/usr/bin/cargo`, `../x`), a wildcard
/// (`*`), or a shell character (`;`, `|`, `$`, a space) would make the line
/// on the consent card mean something other than what it reads as, and is
/// refused here, where the fix is one line in a manifest. The runtime holds
/// a program name an app passes at run time to the same rule.
pub fn validate_program_name(name: &str) -> std::result::Result<(), String> {
    if name.is_empty() {
        return Err("a program is named by its bare name, like `cargo`".to_string());
    }
    if name.len() > MAX_PROGRAM_NAME_BYTES {
        return Err(format!(
            "a program name is at most {MAX_PROGRAM_NAME_BYTES} bytes"
        ));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+')))
    {
        let what = match bad {
            '/' | '\\' => "a folder",
            '*' | '?' | '[' | ']' => "a wildcard",
            c if c.is_whitespace() => "a space",
            _ => "a shell character",
        };
        return Err(format!(
            "`{name}` has {what} (`{}`): name a program by its bare name, like `cargo` -- \
             Krate finds it on the person's PATH, so there is no folder, no wildcard and \
             no shell to name",
            bad.escape_default()
        ));
    }
    if !name.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err(format!(
            "`{name}` must start with a letter or digit: name a program by its bare name, \
             like `cargo`"
        ));
    }
    Ok(())
}

/// Trim a filesystem capability resource to something readable: drop a trailing
/// glob so `./checklist/**` reads as `./checklist`.
fn tidy_resource(resource: &str) -> String {
    let trimmed = resource
        .trim_end_matches("**")
        .trim_end_matches('*')
        .trim_end_matches('/');
    if trimmed.is_empty() {
        resource.to_string()
    } else {
        trimmed.to_string()
    }
}

impl FromStr for Capability {
    type Err = ManifestError;

    fn from_str(input: &str) -> Result<Self> {
        let input = input.trim();
        let (module, rest) =
            input
                .split_once('.')
                .ok_or_else(|| ManifestError::InvalidCapability {
                    cap: input.to_owned(),
                    reason: "expected <module>.<action>[:resource]".to_string(),
                })?;
        let (action, resource) = match rest.split_once(':') {
            Some((action, resource)) => (action, Some(resource)),
            None => (rest, None),
        };

        Self::new(module, action, resource).map_err(|err| match err {
            ManifestError::InvalidIdentifier { field, reason } => {
                ManifestError::InvalidCapability {
                    cap: input.to_owned(),
                    reason: format!("{field}: {reason}"),
                }
            }
            other => other,
        })
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.module, self.action)?;
        if let Some(resource) = &self.resource {
            write!(f, ":{resource}")?;
        }
        Ok(())
    }
}

pub fn default_granted_capabilities() -> BTreeSet<Capability> {
    KRATE_CAPABILITY_SPECS
        .iter()
        .filter(|spec| spec.default_granted())
        .map(|spec| {
            spec.default_capability()
                .expect("default capability specs are valid")
        })
        .collect()
}

pub fn supported_capability_specs() -> &'static [CapabilitySpec] {
    KRATE_CAPABILITY_SPECS
}

pub fn supported_phase2_capability_specs() -> impl Iterator<Item = &'static CapabilitySpec> {
    KRATE_CAPABILITY_SPECS
        .iter()
        .filter(|spec| spec.phase() == CapabilityPhase::Phase2)
}

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("failed to read manifest {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse manifest TOML: {0}")]
    Toml(String),
    #[error("missing required field `{0}`")]
    MissingField(&'static str),
    #[error("invalid app id `{id}`: {reason}")]
    InvalidAppId { id: String, reason: String },
    // Carries the explanation rather than only the name: a retired contract
    // and a name Krate has never seen are different situations with
    // different moves, and one message for both reads as a defect in the
    // person's file (IC-016).
    #[error("{}", AppWorld::explain_unsupported(world))]
    UnsupportedWorld { world: String },
    #[error("invalid {field}: {reason}")]
    InvalidIdentifier { field: &'static str, reason: String },
    #[error("invalid capability `{cap}`: {reason}")]
    InvalidCapability { cap: String, reason: String },
    #[error("duplicate capability `{cap}`")]
    DuplicateCapability { cap: String },
}

pub type Result<T> = std::result::Result<T, ManifestError>;

fn validate_required(field: &'static str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        Err(ManifestError::MissingField(field))
    } else {
        Ok(())
    }
}

/// A field the permission wall shows to a person, checked for characters that
/// could rewrite the wall rather than appear in it.
///
/// The mobile players hand the wall its request list as text, and the wall
/// finds the boundaries by splitting on U+001E and U+001C. Nothing stopped a
/// manifest string from containing them, so an app name of
/// `Notes<U+001E>net.connect<U+001C>Sync your notes<U+001C>1` displayed a
/// network request the app had never declared, under a name that still read
/// as "Notes". A crafted rationale was worse: it could flip its own capability
/// from required to optional, and required rows are the ones a person is not
/// allowed to switch off.
///
/// The players no longer pass structure as text, so this is the second lock
/// rather than the only one -- a bundle carrying these characters in a
/// displayed field does not open at all, on any platform, whatever the caller
/// does with the strings afterwards.
///
/// Only C0/C1 controls and the Unicode separators are refused. Ordinary text
/// in any language passes untouched: this must never become a filter on what
/// an app may call itself.
fn validate_display_text(field: &'static str, value: &str) -> Result<()> {
    for ch in value.chars() {
        let forbidden = match ch {
            // Tab, newline and carriage return are controls a person might
            // reasonably type; they are still refused, because a name that
            // spans lines misrepresents itself in a one-line row.
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' => true,
            // The Unicode line/paragraph separators, which split text in the
            // same way without being C0 controls.
            '\u{2028}' | '\u{2029}' => true,
            // Bidirectional overrides: these reorder what is drawn without
            // changing what is parsed, so a capability can be made to read as
            // a different one.
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => true,
            _ => false,
        };
        if forbidden {
            return Err(ManifestError::InvalidIdentifier {
                field,
                reason: format!(
                    "contains U+{:04X}, a control or text-direction character. \
                     These do not show up as themselves on the permission \
                     screen -- they change what it says.",
                    ch as u32
                ),
            });
        }
    }
    Ok(())
}

fn validate_required_path(field: &'static str, value: &Path) -> Result<()> {
    if value.as_os_str().is_empty() {
        Err(ManifestError::MissingField(field))
    } else {
        Ok(())
    }
}

fn validate_app_id(id: &str) -> Result<()> {
    validate_required("app.id", id)?;

    let parts = id.split('.').collect::<Vec<_>>();
    if parts.len() < 2 {
        return Err(ManifestError::InvalidAppId {
            id: id.to_owned(),
            reason: "use reverse-DNS form, for example com.example.app".to_string(),
        });
    }

    for part in parts {
        if part.is_empty()
            || !part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return Err(ManifestError::InvalidAppId {
                id: id.to_owned(),
                reason: "segments may only contain ASCII letters, numbers, hyphen, or underscore"
                    .to_string(),
            });
        }
    }

    Ok(())
}

fn validate_ident(field: &'static str, value: &str) -> Result<()> {
    if value.is_empty() {
        return Err(ManifestError::InvalidIdentifier {
            field,
            reason: "value is empty".to_string(),
        });
    }

    if !value
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
    {
        return Err(ManifestError::InvalidIdentifier {
            field,
            reason: "use lowercase ASCII letters, numbers, or hyphen".to_string(),
        });
    }

    Ok(())
}

// `capability_resource_required` lived here. `Capability::new` now looks the
// whole spec up once -- it needs the implemented flag as well as the resource
// shape -- so a second lookup that answered only half the question was dead
// weight and a second place for the two to disagree.

fn validate_capability_resource(
    module: &str,
    action: &str,
    resource: &str,
) -> std::result::Result<(), String> {
    if module == "fs" {
        // `~` is not a path Krate can honour, and accepting it produced the
        // worst kind of failure: a manifest saying `fs.read:~/Pictures/**`
        // packed fine, and the app then reported "not found" for a folder the
        // person could see in their file manager. Every app path resolves
        // inside the sandbox root, so a home directory is not reachable by
        // design -- `~` would have to be either a lie or a hole in that.
        //
        // Refused here, where the fix is one line in a manifest, rather than
        // silently at run time.
        // `$HOME/x` and `%USERPROFILE%\\x` are the same mistake wearing a
        // different hat: a shell would expand them, Krate does not, and the
        // grant ends up naming a folder literally called `$HOME`.
        if resource.starts_with('$') || resource.starts_with('%') {
            return Err(format!(
                "filesystem resource `{resource}` looks like a shell variable, which Krate \
                 does not expand: it would match a folder literally named that. Use a path \
                 relative to the app's sandbox instead."
            ));
        }
        if resource.starts_with('~') {
            return Err(format!(
                "filesystem resource `{resource}` starts with `~`, which Krate does not \
                 expand: every app path resolves inside the sandbox the app was given, \
                 so a home directory is not reachable. Use a path relative to that \
                 sandbox instead -- `images/**` rather than `~/Pictures/**` -- and let \
                 the person choose files outside it with `ui.dialog:file-open`."
            ));
        }
        LogicalPath::parse(resource)
            .map(|_| ())
            .map_err(|err| format!("invalid filesystem resource pattern: {err}"))?;
        return Ok(());
    }

    if module == "net" && action == "connect" {
        validate_connect_resource(resource)?;
        return Ok(());
    }

    if module == "net" && action == "connection" {
        return validate_connection_name(resource);
    }

    if module == "net" && action == "listen" {
        return validate_listen_port(resource).map(|_| ());
    }

    // A group name is refused rather than flattened: two names reducing to
    // one directory would share a store nobody meant to share.
    if module == "store" && action == "group" {
        return validate_group_name(resource);
    }

    if module == "ui" {
        validate_ui_resource(action, resource)?;
        return Ok(());
    }

    if module == "memory" && action == "budget" {
        return validate_memory_budget(resource).map(|_| ());
    }

    if module == "process" && action == "run" {
        return validate_program_name(resource);
    }

    if module == "device" && action == "usb" {
        return validate_usb_ids(resource).map(|_| ());
    }

    if module == "gfx" && action == "gpu" {
        validate_one_of(resource, &["basic", "compute"], "GPU resource")?;
    }

    Ok(())
}

fn canonicalize_capability_resource(module: &str, action: &str, resource: &str) -> Option<String> {
    if module == "fs" {
        return LogicalPath::parse(resource)
            .ok()
            .map(|path| path.as_str().to_string());
    }
    if module == "net" && action == "connect" {
        return canonicalize_connect_resource(resource);
    }
    if module == "net" && action == "listen" {
        return validate_listen_port(resource)
            .ok()
            .map(|port| port.to_string());
    }
    if module == "device" && action == "usb" {
        return validate_usb_ids(resource)
            .ok()
            .map(|(vendor, product)| usb_ids(vendor, product));
    }
    if module == "ui" || module == "gfx" {
        return Some(resource.to_ascii_lowercase());
    }
    Some(resource.to_string())
}

/// `device.usb:<vendor-id>:<product-id>` as Krate writes it: four lowercase
/// hex digits each (IC-988).
pub fn usb_ids(vendor: u16, product: u16) -> String {
    format!("{vendor:04x}:{product:04x}")
}

/// `device.usb:<vendor-id>:<product-id>` names exactly one device model
/// (IC-988): two ids of four hex digits each, as `lsusb` and the system's
/// own lists print them (`1915:7777`). No wildcard, no range, no `0x`, and
/// not 0000, so the line on the consent card names one kind of device.
pub fn validate_usb_ids(resource: &str) -> std::result::Result<(u16, u16), String> {
    let shape = || {
        format!(
            "`{resource}` is not a USB device: device.usb names one model by its vendor and \
             product ids, four hex digits each, such as `device.usb:1915:7777`"
        )
    };
    let (vendor, product) = resource.split_once(':').ok_or_else(shape)?;
    let id = |part: &str| {
        (part.len() == 4 && part.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u16::from_str_radix(part, 16).ok())
            .flatten()
            .ok_or_else(shape)
    };
    let (vendor, product) = (id(vendor)?, id(product)?);
    if vendor == 0 {
        return Err(format!(
            "`{resource}` has vendor id 0000, which no real device has: name the device's own \
             ids, such as `device.usb:1915:7777`"
        ));
    }
    Ok((vendor, product))
}

/// The lowest port an app may listen on (IC-987). Below it the ports belong
/// to the system (a web server's 80, a mail server's 25), and on most
/// computers only an administrator may open one.
pub const LOWEST_LISTEN_PORT: u16 = 1024;

/// `net.listen:<port>` names exactly one port, 1024 to 65535 (IC-987): no
/// wildcard, no range, no 0 (which would let the system pick a port the
/// person was never told about).
fn validate_listen_port(resource: &str) -> std::result::Result<u16, String> {
    let port: u16 = resource
        .parse()
        .ok()
        .filter(|_| resource.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| {
            format!(
                "`{resource}` is not a port: net.listen names one port by its number, \
                 such as `net.listen:8080`"
            )
        })?;
    if port < LOWEST_LISTEN_PORT {
        return Err(format!(
            "port {port} is below {LOWEST_LISTEN_PORT}: those ports belong to the system, so \
             an app listens on {LOWEST_LISTEN_PORT} or above (8080 is the usual choice)"
        ));
    }
    Ok(port)
}

fn validate_ui_resource(action: &str, resource: &str) -> std::result::Result<(), String> {
    match action {
        "window" => validate_one_of(resource, &["create"], "window resource"),
        "clipboard" => validate_one_of(resource, &["read", "write", "*"], "clipboard resource"),
        "menu" => validate_one_of(resource, &["system"], "menu resource"),
        "dialog" => validate_one_of(
            resource,
            // Kept in step with the spec table above by the cross-check test:
            // this list rotting behind a new spec entry is exactly what
            // blocked open-folder for one build.
            &[
                "message",
                "confirm",
                "file-open",
                "file-save",
                "open-folder",
                "*",
            ],
            "dialog resource",
        ),
        "dropzone" => validate_mime_resource(resource),
        _ => Ok(()),
    }
}

fn validate_one_of(
    resource: &str,
    accepted: &[&str],
    label: &str,
) -> std::result::Result<(), String> {
    let normalized = resource.to_ascii_lowercase();
    if accepted.contains(&normalized.as_str()) {
        Ok(())
    } else {
        Err(format!("{label} must be one of {}", accepted.join(", ")))
    }
}

fn validate_mime_resource(resource: &str) -> std::result::Result<(), String> {
    if resource == "*" || resource == "*/*" {
        return Ok(());
    }
    let Some((top, sub)) = resource.split_once('/') else {
        return Err("MIME resource must use <type>/<subtype>".to_string());
    };
    for part in [top, sub] {
        if part.is_empty()
            || !part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '+' | '.' | '*'))
        {
            return Err("MIME resource contains unsupported characters".to_string());
        }
    }
    Ok(())
}

fn canonicalize_connect_resource(resource: &str) -> Option<String> {
    let (host, port) = resource.split_once(':')?;
    if host.is_empty() || port.is_empty() {
        return None;
    }
    let host = host.to_ascii_lowercase();

    if port == "*" {
        return Some(format!("{host}:*"));
    }
    let port = port.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }

    Some(format!("{host}:{port}"))
}

/// A shared-group name, which becomes a directory component (IC-738).
///
/// Held to a narrow shape rather than sanitised, because sanitising is how
/// two different names quietly become one store: `family budget` and
/// `family/budget` both flattening to `family_budget` would put two groups
/// that were never meant to meet in the same bucket. A name Krate cannot
/// represent exactly is refused instead.
///
/// It is also shown to a person on the permission wall, so it must read as
/// itself: no control characters, no leading or trailing punctuation.
/// The most an app may ask for with `memory.budget:<MiB>`.
///
/// A component's linear memory is 32-bit, so 4 GiB is the address space;
/// this leaves half a gigabyte of it unclaimed rather than promise the last
/// byte of a space the guest's own allocator also needs.
pub const MAX_MEMORY_BUDGET_MIB: u64 = 3584;

/// The MiB a `memory.budget:<MiB>` resource asks for.
pub fn validate_memory_budget(resource: &str) -> std::result::Result<u64, String> {
    let mib: u64 = resource.parse().map_err(|_| {
        format!("memory budget {resource:?} must be a whole number of MiB, like 1024")
    })?;
    if mib == 0 || mib > MAX_MEMORY_BUDGET_MIB {
        return Err(format!(
            "memory budget {mib} MiB is outside 1..={MAX_MEMORY_BUDGET_MIB} -- an app's memory \
             is addressed with 32 bits"
        ));
    }
    Ok(mib)
}

/// A company connection's name, as an organisation's admin gave it on the
/// hub (IC-952): 2 to 39 characters, lower-case letters, digits and dashes,
/// starting with a letter. The hub holds names to the same shape, so a name
/// that passes here is one an admin could have made.
pub fn validate_connection_name(name: &str) -> std::result::Result<(), String> {
    let ok = (2..=39).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "connection name `{name}` is 2 to 39 characters: lower-case letters, digits and \
             dashes, starting with a letter -- the name your organisation's admin gave it, \
             such as `finance-api`"
        ))
    }
}

pub fn validate_group_name(name: &str) -> std::result::Result<(), String> {
    if name.is_empty() {
        return Err("a shared group needs a name".to_string());
    }
    if name.len() > 64 {
        return Err(format!(
            "shared group name is {} characters; 64 is the limit, so it fits \
             on the permission screen a person reads",
            name.len()
        ));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!(
            "shared group name `{name}` may use only lowercase letters, \
             digits and hyphens. Anything else has to be flattened to sit in \
             a path, and two names flattening to one would silently share a \
             store that was never meant to be shared."
        ));
    }
    if name.starts_with('-') || name.ends_with('-') {
        return Err(format!(
            "shared group name `{name}` cannot start or end with a hyphen"
        ));
    }
    Ok(())
}

fn validate_connect_resource(resource: &str) -> std::result::Result<(), String> {
    if resource
        .chars()
        .any(|ch| ch.is_ascii_whitespace() || ch == '\0' || ch.is_control())
    {
        return Err("network endpoint cannot contain whitespace or control characters".to_string());
    }
    if resource.starts_with('[') || resource.contains("]:") {
        return Err("IPv6 bracketed endpoint forms are not supported in this phase".to_string());
    }
    if resource.matches(':').count() != 1 {
        return Err("expected <host>:<port> endpoint form".to_string());
    }

    let (host, port) = resource
        .split_once(':')
        .ok_or_else(|| "expected <host>:<port> endpoint form".to_string())?;
    if host.is_empty() {
        return Err("network endpoint host cannot be empty".to_string());
    }
    validate_connect_host_pattern(host)?;

    if port == "*" {
        return Ok(());
    }
    let value = port.parse::<u16>().map_err(|_| {
        "network endpoint port must be `*` or a numeric port in 1..65535".to_string()
    })?;
    if value == 0 {
        return Err("network endpoint port must be in 1..65535".to_string());
    }

    Ok(())
}

fn validate_connect_host_pattern(host: &str) -> std::result::Result<(), String> {
    if host.len() > MAX_NET_CONNECT_HOST_BYTES {
        return Err("network endpoint host is too long".to_string());
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return Err("network endpoint host has invalid dot placement".to_string());
    }
    if !host
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '*'))
    {
        return Err("network endpoint host contains unsupported characters".to_string());
    }

    let labels = host.split('.').collect::<Vec<_>>();
    let wildcard_labels = labels.iter().filter(|label| **label == "*").count();

    if labels
        .iter()
        .any(|label| label.contains('*') && *label != "*")
    {
        return Err("network endpoint host wildcard must be a full `*` label".to_string());
    }
    if wildcard_labels > 1 {
        return Err("network endpoint host can contain at most one wildcard label".to_string());
    }
    if wildcard_labels == 1 && labels.first().copied() != Some("*") {
        return Err("network endpoint host wildcard must be the left-most label".to_string());
    }

    let numeric_like = host.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'.'));
    if numeric_like && !is_valid_ipv4_host(host) {
        return Err("network endpoint host is not a valid IPv4 address".to_string());
    }

    for label in labels {
        if label.is_empty() || label.len() > 63 {
            return Err("network endpoint host label is empty or too long".to_string());
        }
        if label == "*" {
            continue;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err("network endpoint host label cannot start or end with `-`".to_string());
        }
    }

    Ok(())
}

fn is_valid_ipv4_host(host: &str) -> bool {
    let Ok(ip) = host.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    if ip.is_unspecified() || ip.is_multicast() || ip == std::net::Ipv4Addr::BROADCAST {
        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A manifest whose display fields carry the characters the permission
    /// wall used to split on does not open (IC-292, K-242).
    ///
    /// The wall showed the app's name and each rationale, and the players
    /// joined those strings with U+001E and U+001C. Nothing checked the
    /// strings for those characters, so an app declaring only `ui.window`
    /// could call itself `Notes<RS>net.connect<FS>Sync your notes<FS>1` and
    /// the sheet drew a network request it had never declared -- under a name
    /// that still read "Notes".
    ///
    /// The players no longer pass structure as text, so this is the second
    /// lock. It is here because a bundle carrying these characters is hostile
    /// whatever any one caller does with the strings.
    #[test]
    fn a_name_or_rationale_carrying_wall_separators_is_refused() {
        // Exactly the injection that worked: the separators, plus the
        // Unicode paragraph separator and a bidi override, which reorder what
        // is drawn without changing what is parsed.
        // TOML's own escape, not Rust's: `\u{1e}` is a Rust literal and a TOML
        // parse error, so escape_default() here tests nothing but the TOML
        // reader's error message.
        let toml_escape = |ch: char| format!("\\u{:04X}", ch as u32);

        for bad in [
            '\u{1e}', '\u{1c}', '\u{0}', '\n', '\r', '\t', '\u{7f}', '\u{9f}', '\u{2028}',
            '\u{2029}', '\u{202e}', '\u{2066}',
        ] {
            let manifest = format!(
                "[app]\nid = \"com.example.notes\"\nname = \"Notes{}net.connect\"\n\
                 version = \"1.0.0\"\n\
                 entry = \"app.wasm\"\nworld = \"krate:app/cli@0.1.0\"\n\n\
                 [[capabilities]]\ncap = \"ui.window:create\"\n\
                 rationale = \"Draw the notes window\"\nrequired = true\n",
                toml_escape(bad)
            );
            let error = Manifest::parse(&manifest).expect_err(&format!(
                "an app name containing U+{:04X} must not parse",
                bad as u32
            ));
            let text = error.to_string();
            assert!(
                text.contains("app.name"),
                "the refusal must name the field: {text}"
            );

            // And the same character in a rationale, which is the worse
            // direction: a crafted rationale could flip its own capability
            // from required to optional, and required rows are the ones a
            // person is not allowed to switch off.
            let manifest = format!(
                "[app]\nid = \"com.example.notes\"\nname = \"Notes\"\nversion = \"1.0.0\"\n\
                 entry = \"app.wasm\"\nworld = \"krate:app/cli@0.1.0\"\n\n\
                 [[capabilities]]\ncap = \"ui.window:create\"\n\
                 rationale = \"Draw the window{}0\"\nrequired = true\n",
                toml_escape(bad)
            );
            let error = Manifest::parse(&manifest).expect_err(&format!(
                "a rationale containing U+{:04X} must not parse",
                bad as u32
            ));
            assert!(
                error.to_string().contains("capability.rationale"),
                "the refusal must name the field: {error}"
            );
        }
    }

    /// Every input the fuzz campaign found interesting, replayed on every
    /// test run (IC-163).
    ///
    /// The nightly fuzz explores; what it learns must not evaporate. Each
    /// file under fuzz/regressions/manifest_parse goes through the same call
    /// the fuzz target makes -- parse may accept or refuse, it must not
    /// panic. When a nightly finds a crash, its minimized input is added
    /// here and the crash can never quietly return.
    #[test]
    fn every_fuzz_regression_input_parses_without_panicking() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fuzz/regressions/manifest_parse");
        let mut fed = 0;
        for entry in std::fs::read_dir(&dir).expect("the regression corpus exists") {
            let path = entry.expect("readable dir entry").path();
            let bytes = std::fs::read(&path).expect("readable fixture");
            // Exactly the fuzz target's body (fuzz/fuzz_targets/manifest_parse.rs):
            // utf8 or skip, then parse, outcome ignored.
            if let Ok(input) = std::str::from_utf8(&bytes) {
                let _ = Manifest::parse(input);
            }
            fed += 1;
        }
        assert!(
            fed >= 4,
            "the regression corpus went missing or empty ({fed} inputs) -- \
             this lane only means something while it feeds real inputs"
        );
    }

    /// A shared-group name is refused rather than flattened (IC-738).
    ///
    /// The validator is here ahead of the capability it will gate. That is
    /// deliberate: `store.group` cannot be declarable until a host call
    /// exists for it -- a capability an app can ask for, a person can grant,
    /// and nothing then does is worse than no capability -- and the runtime
    /// cannot gain that interface until it can host older worlds (IC-016),
    /// or all 53 existing apps stop starting.
    ///
    /// What CAN be settled now is the naming rule, and settling it early is
    /// the point: names are refused, never sanitised, because two different
    /// names flattening to one identifier would silently share a store that
    /// was never meant to be shared -- the exact collision the capability
    /// exists to replace with a deliberate act.
    /// IC-1010: the app's own folder and the folder dialog work in a tab,
    /// so an app whose files live beside it (a game reading hundreds of MB
    /// of data the person picked once) opens from a link.
    #[test]
    fn an_apps_own_folder_and_the_folder_dialog_work_in_a_tab() {
        for cap in [
            "fs.read:./**",
            "fs.write:./**",
            "fs.list:./**",
            "fs.mkdir:./**",
            "fs.remove:./**",
            "ui.dialog:open-folder",
        ] {
            let cap: Capability = cap.parse().unwrap();
            assert!(cap.works_in_a_tab(), "{cap}");
        }
        // Still the computer's alone: running a program on it.
        let run: Capability = "process.run:cargo".parse().unwrap();
        assert!(!run.works_in_a_tab());
    }

    #[test]
    fn a_memory_budget_works_in_a_tab() {
        // A tab caps no app's memory, so asking for more is a yes there too;
        // a required budget must not send a 3D app to "Open in Krate".
        let cap: Capability = "memory.budget:1024".parse().unwrap();
        assert!(cap.works_in_a_tab());
        assert_eq!(cap.plain(), "use up to 1 GB of memory");
    }

    #[test]
    fn a_memory_budget_is_whole_mib_within_the_address_space() {
        // K-416. The edges of what a 32-bit guest can be promised.
        assert_eq!(validate_memory_budget("1024"), Ok(1024));
        assert_eq!(validate_memory_budget("3584"), Ok(MAX_MEMORY_BUDGET_MIB));
        for bad in ["0", "3585", "4096", "1.5", "1GB", "", "-1"] {
            assert!(
                validate_memory_budget(bad).is_err(),
                "{bad:?} must be refused"
            );
        }
        // And it reaches the manifest's own capability check.
        assert!("memory.budget:1024".parse::<Capability>().is_ok());
        assert!(validate_capability_resource("memory", "budget", "5000").is_err());
    }

    #[test]
    fn a_shared_group_name_is_refused_rather_than_flattened() {
        for good in ["family-budget", "notes2", "a", "team-1-plans"] {
            validate_group_name(good)
                .unwrap_or_else(|err| panic!("{good:?} is an ordinary group name: {err}"));
        }

        // Every one of these would flatten into a name that already exists,
        // or into something that is not a single path component.
        for hostile in [
            "family budget", // space -> would flatten onto family-budget
            "family/budget", // separator -> a second path component
            "family_budget", // underscore -> another flattening collision
            "Family-Budget", // case -> two names, one directory on macOS
            "../escape",
            "-leading",
            "trailing-",
            "",
        ] {
            assert!(
                validate_group_name(hostile).is_err(),
                "{hostile:?} must be refused, not flattened into some other \
                 group's store",
            );
        }

        // Long enough to be unreadable on the screen a person decides from.
        assert!(validate_group_name(&"a".repeat(65)).is_err());
    }

    /// `device.serial` (IC-985) is one plain line, never granted without
    /// asking, in a tab only where the browser has Web Serial (IC-992), and
    /// names no port: the person picks it.
    #[test]
    fn a_serial_device_is_asked_for_and_names_no_port() {
        let cap: Capability = "device.serial".parse().expect("device.serial");
        assert!(!cap.is_default_granted(), "never granted without asking");
        // In a tab, through the browser's Web Serial (IC-992).
        assert!(cap.works_in_a_tab());
        assert_eq!(cap.tab_needs(), Some("serial"));
        assert_eq!(cap.plain(), "talk to a serial device you choose");
        let spec = supported_capability_specs()
            .iter()
            .find(|spec| spec.name() == "device.serial")
            .expect("in the registry");
        assert_eq!(spec.phase(), CapabilityPhase::Phase2);
        assert!(spec.implemented());
        for named in [
            "device.serial:/dev/ttyUSB0",
            "device.serial:COM3",
            "device.usb",
        ] {
            assert!(named.parse::<Capability>().is_err(), "{named}");
        }
    }

    /// `device.usb:<vendor>:<product>` (IC-988) names one device model by
    /// its two ids in hex, exactly: never a wildcard, a range or a bare
    /// `device.usb`; never granted without asking, in a tab only where the
    /// browser has WebUSB (IC-992); and the
    /// consent line names the ids the person is asked about.
    #[test]
    fn a_usb_device_is_named_by_its_two_ids_exactly() {
        let cap: Capability = "device.usb:1915:7777".parse().expect("device.usb");
        assert!(!cap.is_default_granted(), "never granted without asking");
        // In a tab, through the browser's WebUSB (IC-992).
        assert!(cap.works_in_a_tab());
        assert_eq!(cap.tab_needs(), Some("usb"));
        assert_eq!(cap.plain(), "talk to the 1915:7777 USB device you choose");
        // Upper case is the same device, written the one way.
        let upper: Capability = "device.usb:1A86:7523".parse().expect("upper case");
        assert_eq!(upper.to_string(), "device.usb:1a86:7523");
        assert_eq!(validate_usb_ids("1915:7777"), Ok((0x1915, 0x7777)));
        let spec = supported_capability_specs()
            .iter()
            .find(|spec| spec.name() == "device.usb")
            .expect("in the registry");
        assert_eq!(spec.phase(), CapabilityPhase::Phase2);
        assert!(spec.implemented());
        for refused in [
            "device.usb",
            "device.usb:",
            "device.usb:1915",
            "device.usb:1915:*",
            "device.usb:*:*",
            "device.usb:*",
            "device.usb:0x1915:0x7777",
            "device.usb:1915:777",
            "device.usb:19150:7777",
            "device.usb:1915:7777:0",
            "device.usb:1915-191f:7777",
            "device.usb:0000:7777",
            "device.usb:gggg:7777",
        ] {
            assert!(refused.parse::<Capability>().is_err(), "{refused}");
        }
    }

    /// `device.printer` (IC-986) is one plain line, never granted without
    /// asking, never in a tab, and names no printer: the person picks it.
    #[test]
    fn a_printer_is_asked_for_and_names_no_printer() {
        let cap: Capability = "device.printer".parse().expect("device.printer");
        assert!(!cap.is_default_granted(), "never granted without asking");
        assert!(
            !cap.works_in_a_tab(),
            "a tab cannot print to a picked printer"
        );
        assert_eq!(cap.plain(), "print to a printer you choose");
        let spec = supported_capability_specs()
            .iter()
            .find(|spec| spec.name() == "device.printer")
            .expect("in the registry");
        assert_eq!(spec.phase(), CapabilityPhase::Phase2);
        assert!(spec.implemented());
        for named in [
            "device.printer:Zebra_ZD421",
            "device.printer:*",
            "device.printers",
        ] {
            assert!(named.parse::<Capability>().is_err(), "{named}");
        }
    }

    /// `net.listen:<port>` (IC-987) names one port, 1024 or above, never
    /// granted without asking, never in a tab, and its consent line is about
    /// other devices on the network.
    #[test]
    fn a_listening_port_is_one_number_at_1024_or_above() {
        let cap: Capability = "net.listen:08080".parse().expect("net.listen:08080");
        assert_eq!(cap.to_string(), "net.listen:8080");
        assert!(!cap.is_default_granted(), "never granted without asking");
        assert!(!cap.works_in_a_tab(), "a tab cannot listen");
        assert_eq!(
            cap.plain(),
            "let other devices on your network open this app on port 8080"
        );
        assert!("net.listen:1024".parse::<Capability>().is_ok());
        assert!("net.listen:65535".parse::<Capability>().is_ok());
        for refused in [
            "net.listen",
            "net.listen:0",
            "net.listen:80",
            "net.listen:1023",
            "net.listen:65536",
            "net.listen:*",
            "net.listen:8080-8090",
            "net.listen:+8080",
            "net.listen:localhost:8080",
        ] {
            assert!(refused.parse::<Capability>().is_err(), "{refused}");
        }
        let low = "net.listen:443"
            .parse::<Capability>()
            .expect_err("a system port")
            .to_string();
        assert!(low.contains("below 1024"), "{low}");
    }

    /// A web address on its usual port is said without the port; any other
    /// port is said, since it is part of where the app reaches.
    #[test]
    fn a_web_address_is_said_without_its_usual_port() {
        let say = |c: &str| c.parse::<Capability>().unwrap().plain();
        assert_eq!(
            say("net.connect:hub.krate.tech:443"),
            "connect to hub.krate.tech over the network"
        );
        assert_eq!(
            say("net.connect:127.0.0.1:8787"),
            "connect to 127.0.0.1:8787 over the network"
        );
    }

    /// `process.run` names one program by its bare name (IC-977): a folder,
    /// a wildcard or a shell character is refused where it is written, with
    /// words, and the consent line says what a program can do.
    #[test]
    fn a_program_is_named_bare_and_its_consent_line_is_plain() {
        for good in [
            "cargo",
            "rustc",
            "rustfmt",
            "rust-analyzer",
            "lldb-dap",
            "python3.12",
            "g++",
        ] {
            let cap: Capability = format!("process.run:{good}")
                .parse()
                .unwrap_or_else(|err| panic!("{good} is a bare program name: {err}"));
            assert_eq!(cap.resource(), Some(good));
            assert!(!cap.is_default_granted(), "never granted without asking");
            assert!(!cap.works_in_a_tab(), "a tab cannot run a program");
        }
        for (hostile, says) in [
            ("/usr/bin/cargo", "a folder"),
            ("../cargo", "a folder"),
            ("bin\\cargo", "a folder"),
            ("*", "a wildcard"),
            ("cargo*", "a wildcard"),
            ("cargo;rm", "a shell character"),
            ("cargo|sh", "a shell character"),
            ("$SHELL", "a shell character"),
            ("cargo build", "a space"),
            ("`id`", "a shell character"),
            ("-rf", "must start with a letter or digit"),
            (".hidden", "must start with a letter or digit"),
        ] {
            let err = format!("process.run:{hostile}")
                .parse::<Capability>()
                .expect_err(hostile)
                .to_string();
            assert!(err.contains(says), "{hostile}: {err}");
        }
        assert!(
            "process.run".parse::<Capability>().is_err(),
            "a program must be named"
        );
        assert!("process.run:a:b".parse::<Capability>().is_err());
        assert!(format!("process.run:{}", "a".repeat(65))
            .parse::<Capability>()
            .is_err());

        let terminal: Capability = "process.terminal".parse().expect("terminal");
        assert!(!terminal.is_default_granted() && !terminal.works_in_a_tab());
        assert!("process.terminal:bash".parse::<Capability>().is_err());

        let words = |cap: &str| cap.parse::<Capability>().expect(cap).plain();
        assert_eq!(
            words("process.run:cargo"),
            "run cargo on this computer: a project's build can run any code it contains"
        );
        assert_eq!(
            words("process.run:rust-analyzer"),
            "run rust-analyzer on this computer: it can do what you can"
        );
        assert_eq!(
            words("process.terminal"),
            "open a terminal on this computer: it can do anything you can"
        );
    }

    /// K-1317: each dialog is named for what it does, so a consent window
    /// listing three of them tells a person which one is the export.
    #[test]
    fn each_dialog_says_what_it_does() {
        let words = |cap: &str| cap.parse::<Capability>().expect(cap).plain();
        assert_eq!(words("ui.dialog:file-open"), "open a file you choose");
        assert_eq!(words("ui.dialog:file-save"), "save a file where you choose");
        assert_eq!(words("ui.dialog:open-folder"), "use a folder you choose");
        assert_eq!(words("ui.dialog:confirm"), "ask you to confirm something");
        assert_eq!(words("ui.dialog:*"), "show you dialogs and file pickers");
    }

    /// The check must not become a filter on what an app may call itself.
    /// Every one of these is ordinary text somebody would legitimately use.
    #[test]
    fn ordinary_names_and_rationales_still_parse() {
        for name in [
            "Notes",
            "Café Notes",
            "メモ帳",
            "Notes — the good one",
            "Q&A: 100% offline",
            "Ünïcödé Nötes",
            "ملاحظات",
        ] {
            // The GUI world, because the capability below is a windowed-app
            // one. This said `cli` and validated only because nothing
            // checked the pair (IC-243); the world is incidental here --
            // what this test is about is the NAME.
            let manifest = format!(
                "[app]\nid = \"com.example.notes\"\nname = \"{name}\"\nversion = \"1.0.0\"\n\
                 entry = \"app.wasm\"\nworld = \"krate:app/gui@0.2.0\"\n\n\
                 [[capabilities]]\ncap = \"ui.window:create\"\n\
                 rationale = \"Draw the window — it is where you type\"\nrequired = true\n"
            );
            Manifest::parse(&manifest)
                .unwrap_or_else(|err| panic!("{name:?} is an ordinary name: {err}"));
        }
    }

    /// Two truths about dialog resources exist -- the spec table and the
    /// validator's list -- and they drifted the day open-folder landed in
    /// one but not the other. This walks every dialog spec through parse so
    /// the drift cannot ship again.
    #[test]
    fn every_dialog_spec_resource_is_accepted_by_the_validator() {
        for spec in supported_capability_specs() {
            let name = spec.name();
            if !name.starts_with("ui.dialog:") {
                continue;
            }
            let manifest = format!(
                "[app]\nid = \"dev.krate.d\"\nname = \"D\"\nversion = \"0.1.0\"\n\
                 entry = \"code.wasm\"\nworld = \"krate:app/gui@0.2.0\"\n\
                 [[capabilities]]\ncap = \"{name}\"\nrationale = \"r\"\nrequired = true\n"
            );
            Manifest::parse(&manifest).unwrap_or_else(|e| panic!("spec {name} must parse: {e:#}"));
        }
    }

    const EXAMPLE: &str = r#"
        [app]
        id = "com.example.hello"
        name = "Hello"
        version = "1.0.0"
        entry = "hello.wasm"
        world = "krate:app/cli@0.1.0"

        [[capabilities]]
        cap = "fs.read:documents/notes/**"
        rationale = "Read saved notes"
        required = true

        [[capabilities]]
        cap = "net.connect:api.example.com:443"
        rationale = "Sync to cloud"
        required = false
    "#;

    #[test]
    fn a_home_relative_path_is_refused_where_it_is_written() {
        // An image viewer was ported with `fs.read:~/Pictures/**`. It packed,
        // it ran, and it reported "not found" for a folder the person could
        // see in their file manager -- because every app path resolves inside
        // the sandbox root, so `~` was matched as a directory literally named
        // that. Expanding it would be a hole in the containment rather than a
        // fix, so it is refused at pack time where it costs one line.
        let manifest = format!(
            "{EXAMPLE}\n[[capabilities]]\ncap = \"fs.read:~/Pictures/**\"\n\
             rationale = \"show photos\"\nrequired = true\n"
        );
        let err = Manifest::parse(&manifest).expect_err("`~` must be refused");
        let text = err.to_string();
        assert!(
            text.contains('~') && text.contains("sandbox"),
            "the error must say why and what to do instead: {text}"
        );
        // And it points at the way an app legitimately reaches a file outside
        // its sandbox: the person choosing one.
        assert!(text.contains("ui.dialog:file-open"), "{text}");

        // A shell variable is the same mistake wearing a different hat: it
        // would be expanded by a shell and is a literal folder name here.
        for shell in ["fs.read:$HOME/x", "fs.read:%USERPROFILE%/x"] {
            let manifest = format!(
                "{EXAMPLE}\n[[capabilities]]\ncap = \"{shell}\"\n\
                 rationale = \"r\"\nrequired = true\n"
            );
            assert!(
                Manifest::parse(&manifest).is_err(),
                "{shell} must be refused"
            );
        }

        // And an ordinary sandbox-relative path still works, which is the
        // whole point -- this must not become a wall around normal paths.
        let ok = format!(
            "{EXAMPLE}\n[[capabilities]]\ncap = \"fs.read:images/**\"\n\
             rationale = \"r\"\nrequired = true\n"
        );
        assert!(Manifest::parse(&ok).is_ok());
    }

    #[test]
    fn parses_phase_2_manifest_schema() {
        let manifest = Manifest::parse(EXAMPLE).expect("parse manifest");

        assert_eq!(manifest.app.id, "com.example.hello");
        assert_eq!(manifest.app.entry, PathBuf::from("hello.wasm"));
        assert_eq!(manifest.capabilities.len(), 2);

        let caps = manifest
            .declared_capabilities()
            .expect("declared capabilities");
        assert_eq!(caps[0].module(), "fs");
        assert_eq!(caps[0].action(), "read");
        assert_eq!(caps[0].resource(), Some("documents/notes/**"));
    }

    #[test]
    fn accepts_phase3_gui_world_as_draft_manifest_target() {
        let input = EXAMPLE.replace(PHASE2_CLI_WORLD, PHASE3_GUI_WORLD);
        let manifest = Manifest::parse(&input).expect("parse Phase 3 gui manifest");

        assert_eq!(
            manifest.app_world().expect("app world"),
            AppWorld::Phase3Gui
        );
    }

    #[test]
    fn rejects_unknown_worlds() {
        // A name Krate has never defined. Note this is NOT `gui@0.1.0`,
        // which this test used to use: that is a real older contract and
        // hosting it is the point of IC-016.
        for unknown in [
            "krate:app/cli@9.9.9",
            "krate:app/holodeck@0.1.0",
            "some:other/world@1.0.0",
            "",
        ] {
            let input = EXAMPLE.replace(PHASE2_CLI_WORLD, unknown);
            let err = Manifest::parse(&input)
                .expect_err(&format!("{unknown:?} is not a world Krate knows"));
            assert!(matches!(err, ManifestError::UnsupportedWorld { .. }));
        }
    }

    /// An app built against an older contract still opens (IC-016).
    ///
    /// Krate's promise is that a file somebody was sent keeps opening, and an
    /// app is not broken merely because its world has a lower number than
    /// today's. Before this, `gui@0.1.0` was refused at manifest validation
    /// -- before the linker it would have satisfied was ever consulted.
    #[test]
    fn an_app_built_against_an_older_world_still_opens() {
        let input = EXAMPLE.replace(PHASE2_CLI_WORLD, "krate:app/gui@0.1.0");
        let manifest = Manifest::parse(&input).expect("an older GUI world is still hosted");
        assert_eq!(
            manifest.app_world().expect("world"),
            AppWorld::Phase3Gui,
            "an older world is hosted by the one that superseded it",
        );
    }

    /// The window is a list, not a guess: every name in it resolves, and the
    /// current worlds keep resolving to themselves.
    #[test]
    fn every_supported_world_name_resolves() {
        for name in AppWorld::supported_world_names() {
            AppWorld::from_world_name(name)
                .unwrap_or_else(|err| panic!("{name} is advertised as supported: {err}"));
        }
        assert_eq!(
            AppWorld::from_world_name(PHASE2_CLI_WORLD).expect("cli"),
            AppWorld::Phase2Cli
        );
        assert_eq!(
            AppWorld::from_world_name(PHASE3_GUI_WORLD).expect("gui"),
            AppWorld::Phase3Gui
        );
    }

    /// A retired contract says what happened; an unknown name says something
    /// else. "Unsupported" for both tells a person nothing about which they
    /// have, and reads as a defect in their file.
    #[test]
    fn a_retired_world_is_explained_differently_from_an_unknown_one() {
        let retired = AppWorld::explain_unsupported("krate:phase1/host@0.0.1");
        assert!(
            retired.contains("no longer supported") && retired.contains("Make a change"),
            "a retired world must say what happened and what to do: {retired}"
        );

        let unknown = AppWorld::explain_unsupported("krate:app/holodeck@0.1.0");
        assert!(
            unknown.contains("newer Krate"),
            "an unknown world is most likely a newer one: {unknown}"
        );
        assert_ne!(retired, unknown, "the two situations differ");
    }

    #[test]
    fn rejects_duplicate_capabilities() {
        let input = format!(
            "{EXAMPLE}\n[[capabilities]]\ncap = \"fs.read:documents/notes/**\"\nrationale = \"again\"\nrequired = true\n"
        );
        let err = Manifest::parse(&input).expect_err("reject duplicate capability");

        assert!(matches!(err, ManifestError::DuplicateCapability { .. }));
    }

    #[test]
    fn parses_capability_parts() {
        let cap: Capability = "net.connect:API.Example.com:0443"
            .parse()
            .expect("parse cap");

        assert_eq!(cap.module(), "net");
        assert_eq!(cap.action(), "connect");
        assert_eq!(cap.resource(), Some("api.example.com:443"));
        assert_eq!(cap.to_string(), "net.connect:api.example.com:443");
    }

    #[test]
    fn rejects_duplicate_capabilities_after_net_resource_canonicalization() {
        let input = format!(
            "{EXAMPLE}\n[[capabilities]]\ncap = \"net.connect:API.Example.com:0443\"\nrationale = \"again\"\nrequired = false\n"
        );
        let err = Manifest::parse(&input).expect_err("reject canonical duplicate capability");

        assert!(matches!(err, ManifestError::DuplicateCapability { .. }));
    }

    #[test]
    fn rejects_unknown_capability_names() {
        let err = "net.listen:127.0.0.1:8080"
            .parse::<Capability>()
            .expect_err("reject unknown cap");

        assert!(matches!(err, ManifestError::InvalidCapability { .. }));
    }

    #[test]
    fn parses_phase3_gui_capability_names() {
        let window: Capability = "ui.window:create".parse().expect("window cap");
        let dialog: Capability = "ui.dialog:*".parse().expect("dialog wildcard cap");
        let gfx: Capability = "gfx.gpu:basic".parse().expect("gfx cap");
        let playback: Capability = "audio.playback".parse().expect("audio cap");

        assert_eq!(window.to_string(), "ui.window:create");
        assert!(window.is_default_granted());
        assert_eq!(dialog.resource(), Some("*"));
        // The wildcard stopped being default-granted the day it was found
        // silently covering the privileged dialogs (K-086): it is now an
        // explicit ask meaning "all dialogs".
        assert!(!dialog.is_default_granted());
        assert_eq!(gfx.to_string(), "gfx.gpu:basic");
        assert!(gfx.is_default_granted());
        assert_eq!(playback.to_string(), "audio.playback");
        // Speaker output is default-granted -- the app's obvious job, like a
        // window. The microphone is not: capturing the person's room is opt-in.
        assert!(playback.is_default_granted());
        let capture: Capability = "audio.capture".parse().expect("mic cap");
        assert!(!capture.is_default_granted());
    }

    #[test]
    fn rejects_invalid_phase3_gui_capability_resources() {
        // `ui.dropzone:not-a-mime` used to live in this list. It is refused
        // now before the resource is ever looked at, because the capability
        // itself is unimplemented -- so it would pass this test for a reason
        // that has nothing to do with the mime type. Its own test below says
        // what actually happens.
        for input in [
            "ui.window:read",
            "ui.clipboard:delete",
            "ui.dialog:camera",
            "gfx.gpu:admin",
        ] {
            let err = input
                .parse::<Capability>()
                .expect_err("invalid Phase 3 resource should fail");
            assert!(
                matches!(err, ManifestError::InvalidCapability { .. }),
                "unexpected error type for `{input}`: {err:?}"
            );
        }
    }

    /// K-175: a capability the runtime cannot honour must not be declarable.
    ///
    /// `ui.dropzone` has been in the specs since Phase 3 with zero host
    /// functions behind it. An app could declare it, and the consent sheet
    /// would tell a person the app can "accept files you drag onto it" --
    /// a promise nothing in the runtime can keep. That is the hollow
    /// permission K-086 was about, and a person cannot tell the difference
    /// from the outside.
    ///
    /// Refused at parse, where the fix is one line in a manifest, rather
    /// than at run time after somebody has already agreed to it. The reason
    /// has to say WHY and name what does work, or the author just sees a
    /// valid-looking capability rejected for no stated cause.
    /// IC-243: a command-line app cannot declare windowed-app capabilities.
    ///
    /// The CLI world imports no ui, gfx, audio, camera or speech interface
    /// at all, so these name something the app could not call even if every
    /// grant were given. Before this they validated: a CLI app could declare
    /// a window, a GPU and a menu, and a person would be shown all three on
    /// the consent sheet -- the hollow-promise shape of K-175 arriving by a
    /// different road.
    ///
    /// The reverse is correct and must keep working: the GUI world imports
    /// the Phase 2 interfaces too, so a windowed app reads files and talks
    /// to the network like any other.
    #[test]
    fn a_command_line_app_cannot_declare_a_windowed_capability() {
        let manifest_with = |world: &str, cap: &str| {
            format!(
                "[app]\nid = \"dev.krate.test\"\nname = \"Test\"\nversion = \"1.0.0\"\n\
                 entry = \"app.wasm\"\nworld = \"{world}\"\n\n\
                 [[capabilities]]\ncap = \"{cap}\"\nrationale = \"t\"\nrequired = true\n"
            )
        };

        for cap in ["ui.window:create", "gfx.gpu:basic", "ui.menu:system"] {
            let err = Manifest::parse(&manifest_with(PHASE2_CLI_WORLD, cap))
                .expect_err("a CLI app cannot declare a windowed capability");
            let ManifestError::InvalidCapability { reason, .. } = &err else {
                panic!("expected InvalidCapability for {cap}, got {err:?}");
            };
            assert!(
                reason.contains("command-line interface"),
                "the reason must name the mismatch for {cap}: {reason}"
            );
            assert!(
                reason.contains(PHASE3_GUI_WORLD),
                "and say which world to build against for {cap}: {reason}"
            );

            // The same capability in the world that imports it is fine.
            Manifest::parse(&manifest_with(PHASE3_GUI_WORLD, cap))
                .unwrap_or_else(|err| panic!("{cap} belongs in the GUI world: {err}"));
        }

        // A Phase 2 capability in a GUI world is ordinary, not an error --
        // checking only one direction is the whole point.
        Manifest::parse(&manifest_with(PHASE3_GUI_WORLD, "fs.read:data/**"))
            .expect("a windowed app reads files like any other");
        Manifest::parse(&manifest_with(PHASE2_CLI_WORLD, "fs.read:data/**"))
            .expect("and so does a command-line one");
    }

    #[test]
    fn a_capability_the_runtime_cannot_honour_is_not_declarable() {
        // The RULE, not an example of it.
        //
        // This test used to name `ui.dropzone`, which was the one hollow
        // capability: declarable, consent-worded, and with no host function
        // behind it (K-175). That is implemented now (the drop arrives, is
        // capability-checked, and hands over a token), so the example is
        // gone -- but the rule it protected is the point and outlives it.
        //
        // Every spec marked not-implemented must refuse to parse, and the
        // reason must say so. If somebody marks a future capability that way,
        // this proves the refusal still happens without anybody rewriting the
        // test around a new name.
        let hollow: Vec<_> = supported_capability_specs()
            .iter()
            .filter(|s| !s.implemented())
            .collect();

        for spec in &hollow {
            let declared = match spec.resource() {
                Some(_) => format!("{}.{}:{}", spec.module(), spec.action(), "example"),
                None => format!("{}.{}", spec.module(), spec.action()),
            };
            let err = declared
                .parse::<Capability>()
                .expect_err("an unimplemented capability must not parse");
            let ManifestError::InvalidCapability { cap, reason } = err else {
                panic!("expected InvalidCapability for {declared}, got {err:?}");
            };
            assert_eq!(cap, format!("{}.{}", spec.module(), spec.action()));
            assert!(
                reason.contains("runtime cannot"),
                "the reason must say the runtime cannot do it: {reason}"
            );
        }

        // And the list is deliberate. A capability marked unimplemented by
        // mistake would silently become undeclarable, and an app that used it
        // would fail with a message about a runtime gap that is not real.
        let names: Vec<String> = hollow
            .iter()
            .map(|s| format!("{}.{}", s.module(), s.action()))
            .collect();
        assert!(
            names.is_empty(),
            "every capability in the specs is implemented; these are not, and \
             each needs a bug filed saying why: {names:?}"
        );
    }

    #[test]
    fn rejects_missing_required_resource() {
        let err = "fs.read"
            .parse::<Capability>()
            .expect_err("reject missing resource");

        assert!(matches!(err, ManifestError::InvalidCapability { .. }));
    }

    #[test]
    fn rejects_resource_on_resource_free_capability() {
        let err = "io.stdout:terminal"
            .parse::<Capability>()
            .expect_err("reject extra resource");

        assert!(matches!(err, ManifestError::InvalidCapability { .. }));
    }

    #[test]
    fn validates_fs_resource_patterns_with_shared_path_rules() {
        let valid = "fs.read:./notes/**"
            .parse::<Capability>()
            .expect("valid fs path glob");
        assert_eq!(valid.resource(), Some("notes/**"));

        let err = "fs.read:../secret.txt"
            .parse::<Capability>()
            .expect_err("reject parent traversal in fs resource");
        assert!(matches!(err, ManifestError::InvalidCapability { .. }));

        let err = "fs.read:C:/secret.txt"
            .parse::<Capability>()
            .expect_err("reject unsupported prefix in fs resource");
        assert!(matches!(err, ManifestError::InvalidCapability { .. }));
    }

    #[test]
    fn rejects_duplicate_capabilities_after_fs_resource_canonicalization() {
        let input = r#"
        [app]
        id = "com.example.hello"
        name = "Hello"
        version = "1.0.0"
        entry = "hello.wasm"
        world = "krate:app/cli@0.1.0"

        [[capabilities]]
        cap = "fs.read:./notes/**"
        rationale = "Read notes"
        required = true

        [[capabilities]]
        cap = "fs.read:notes\\**"
        rationale = "Read notes again"
        required = true
    "#;

        let err = Manifest::parse(input).expect_err("reject canonical duplicate fs capability");
        assert!(matches!(err, ManifestError::DuplicateCapability { .. }));
    }

    #[test]
    fn validates_net_connect_resource_shape() {
        "net.connect:127.0.0.1:443"
            .parse::<Capability>()
            .expect("accept host and numeric port");
        "net.connect:api-1.example.com:443"
            .parse::<Capability>()
            .expect("accept domain labels with hyphen");
        "net.connect:*.example.com:*"
            .parse::<Capability>()
            .expect("accept wildcard host and wildcard port");
        "net.connect:*:443"
            .parse::<Capability>()
            .expect("accept wildcard host");

        let long_host_pattern = format!(
            "net.connect:{}.{}.{}.{}:443",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(63)
        );

        for input in [
            "net.connect::443",
            "net.connect:example.com",
            "net.connect:example.com:0",
            "net.connect:example.com:70000",
            "net.connect:example.com:not-a-port",
            "net.connect:exa mple.com:443",
            "net.connect:[::1]:80",
            "net.connect:one:two:three",
            "net.connect:.example.com:443",
            "net.connect:example.com.:443",
            "net.connect:example..com:443",
            "net.connect:-example.com:443",
            "net.connect:example-.com:443",
            "net.connect:256.1.1.1:443",
            "net.connect:1.2.3:443",
            "net.connect:1.2.3.4.5:443",
            "net.connect:0.0.0.0:443",
            "net.connect:255.255.255.255:443",
            "net.connect:239.1.2.3:443",
            "net.connect:001.2.3.4:443",
            "net.connect:api.*.example.com:443",
            "net.connect:*.*.example.com:443",
            "net.connect:exa*mple.com:443",
            "net.connect:api*.example.com:443",
            long_host_pattern.as_str(),
        ] {
            let err = input
                .parse::<Capability>()
                .expect_err("invalid endpoint should be rejected");
            assert!(
                matches!(err, ManifestError::InvalidCapability { .. }),
                "unexpected error type for `{input}`: {err:?}"
            );
        }
    }

    #[test]
    fn tracks_default_grants() {
        let stdin: Capability = "io.stdin".parse().expect("parse stdin cap");
        let stdout: Capability = "io.stdout".parse().expect("parse stdout cap");
        let fs_read: Capability = "fs.read:./data/**".parse().expect("parse fs cap");

        assert!(stdin.is_default_granted());
        assert!(stdout.is_default_granted());
        assert!(!fs_read.is_default_granted());
    }

    #[test]
    fn exposes_canonical_phase_2_capability_specs() {
        let specs = supported_phase2_capability_specs().collect::<Vec<_>>();

        assert!(specs
            .iter()
            .any(|spec| spec.display_pattern() == "io.args" && spec.default_granted()));
        assert!(specs.iter().any(|spec| {
            spec.display_pattern() == "fs.read:<path-glob>" && !spec.default_granted()
        }));
        assert!(specs.iter().any(|spec| {
            spec.display_pattern() == "net.connect:<host>:<port>" && !spec.default_granted()
        }));
    }

    #[test]
    fn exposes_phase3_capability_specs_without_hiding_phase2_specs() {
        let specs = supported_capability_specs();

        assert!(specs.iter().any(|spec| {
            spec.display_pattern() == "ui.window:create"
                && spec.phase() == CapabilityPhase::Phase3
                && spec.default_granted()
        }));
        assert!(specs.iter().any(|spec| {
            spec.display_pattern() == "ui.clipboard:read"
                && spec.phase() == CapabilityPhase::Phase3
                && !spec.default_granted()
        }));
        assert!(specs.iter().any(|spec| {
            spec.display_pattern() == "audio.capture"
                && spec.phase() == CapabilityPhase::Phase3
                && !spec.default_granted()
        }));
        assert!(
            supported_phase2_capability_specs().all(|spec| spec.phase() == CapabilityPhase::Phase2)
        );
    }

    #[test]
    fn renders_manifest_template_as_valid_toml() {
        let manifest = Manifest {
            app: App {
                id: "com.example.hello".to_string(),
                name: "Hello".to_string(),
                version: "0.1.0".to_string(),
                entry: PathBuf::from("hello.wasm"),
                world: PHASE2_CLI_WORLD.to_string(),
            },
            capabilities: vec![CapabilityRequest {
                cap: "io.stdout".to_string(),
                rationale: "Print output".to_string(),
                required: true,
            }],
        };

        let rendered = manifest.to_toml_pretty().expect("render manifest");
        assert!(rendered.contains("[app]"));
        assert!(rendered.contains("[[capabilities]]"));
        assert_eq!(
            Manifest::parse(&rendered).expect("parse rendered"),
            manifest
        );
    }
}
