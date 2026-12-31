//! Generated Phase 2 import host backed by the UAPI dispatcher.
//!
//! This is the first real wiring from Wasmtime-generated traits into the
//! runtime dispatcher. Path-level filesystem calls, HTTP, time, locale, log, and
//! stdio handles flow through UCap before reaching a host adapter.

use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

use crate::{
    phase2_bindings::krate::{
        fs, io, locale, net, print, process, random, resources, serial, store, time, usb,
    },
    phase2_bridge as bridge,
    uapi::UapiGuard,
    uapi_dispatch::{FileHandle, HostAdapter, UapiDispatcher},
};

use wasmtime::component::Resource;

const MAX_PHASE2_HOST_RESOURCES: usize = 1024;
const DEFAULT_HTTP_CLIENT_GET_TIMEOUT_MILLIS: u32 = 5_000;
const MAX_BUNDLED_RESOURCE_BYTES: u64 = 64 * 1024 * 1024;

pub struct Phase2Host<'a> {
    guard: UapiGuard,
    adapter: Box<dyn HostAdapter + 'a>,
    resources: Phase2ResourceTable,
    asset_root: Option<PathBuf>,
    default_http_timeout_millis: Option<u32>,
    /// The app's own key-value store. `None` until a run supplies a location,
    /// in which case every store call refuses -- an app cannot conjure storage
    /// the runtime did not give it.
    store: Option<crate::account_sync_host::KvStore>,
    /// The app's own files kept the same on the person's devices (IC-981
    /// S3): a thread of its own, closed with the run.
    #[cfg(not(target_arch = "wasm32"))]
    files_sync: Option<crate::account_sync_files::SyncedFiles>,
    /// The app's database kept the same on the person's devices, by row
    /// (IC-981 S4): a thread of its own, closed with the run.
    #[cfg(not(target_arch = "wasm32"))]
    sql_sync: Option<crate::account_sync_sql::SyncedSql>,
    /// The store and the sync context `with_store` was given, for
    /// `with_database` to sync the database beside them.
    #[cfg(not(target_arch = "wasm32"))]
    sync_beside: Option<(PathBuf, crate::account_sync_host::AccountSyncContext)>,
    /// The app's own database, on the same terms as the store above.
    database: Option<crate::sql_host::AppDatabase>,
    /// The app's own secrets, encrypted at rest.
    secrets: Option<crate::secret_host::AppSecrets>,
    /// The app's shared store: a bucket synced between the machines that
    /// hold its invite code. `None` unless the run granted `store.shared`.
    shared: Option<crate::shared_host::AppShared>,
    /// The shared groups this run may reach (IC-738), decided by the caller.
    groups: std::collections::BTreeMap<String, crate::store_host::GroupGrant>,
    /// An organisation's team data for this app (IC-951). `None` unless the
    /// run granted `store.org`; inside, whether this is an org app at all.
    org: Option<crate::org_store::AppOrg>,
    /// Files the person chose in a dialog this run.
    ///
    /// Shared with the GUI host, which is what shows the dialog: the picker
    /// puts a path in, and `open_chosen` takes it out. Empty for a CLI app,
    /// which has no window to show a dialog from.
    chosen_files: std::rc::Rc<std::cell::RefCell<crate::chosen_files::ChosenFiles>>,
    /// Every request the host sent out for the app this run, as "METHOD
    /// url" (a socket as "WS url"): what the host did, never what the app
    /// says it did. Shared with the GUI host, whose task step
    /// `expect_requested` reads it (IC-743, test 1504).
    net_log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// Whether this run may draw random bytes.
    ///
    /// A plain flag rather than an `Option` holding state: entropy comes from
    /// the OS on every call, so there is nothing to open, nothing to keep, and
    /// nothing to close.
    random_granted: bool,
    /// Folders this run is watching (`krate:fs/watch`).
    watches: crate::fs_watch::Watches,
    /// What the manifest declared (IC-977): a program runs only when the
    /// manifest names it AND the person allowed it. `None` (no manifest)
    /// names nothing.
    declared: Option<std::collections::BTreeSet<krate_manifest::Capability>>,
    /// Programs and terminals this run started (`krate:process`). Dropped
    /// with the run, which kills every one of them.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    processes: crate::process_host::Processes,
    /// Serial ports the person picked this run (`krate:serial`, IC-985).
    /// Dropped with the run, which closes every one.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    serial: crate::serial_host::SerialPorts,
    /// Printers the person picked (`krate:print`, IC-986), and where a pick
    /// is remembered for this app.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    printers: crate::printer_host::Printers,
    /// USB devices the person picked this run (`krate:usb`, IC-988).
    /// Dropped with the run, which releases and closes every one.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    usb: crate::usb_host::UsbDevices,
    /// The app's name, for a print job that names itself nothing.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    app_name: String,
    /// Nobody is there to pick a serial device: a headless windowed run.
    /// A pick then answers "cancelled" rather than wait on a dialog nobody
    /// can see.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    nobody_to_ask: std::cell::Cell<bool>,
    /// Requests started with `http-client.begin` and not yet answered.
    ///
    /// Lives here so it dies with the run: a handle cannot outlive the app
    /// that made it, the same way a chosen-file token cannot.
    async_fetches: crate::async_fetch::AsyncFetches,
    async_ws: crate::async_ws::AsyncWs,
    /// What stays still while Krate checks this app (K-1657).
    checking: crate::checking::Checking,
    /// TCP connections, UDP sockets and lookups (`krate:net/sockets`).
    #[cfg(not(target_arch = "wasm32"))]
    async_sockets: crate::async_sockets::AsyncSockets,
    /// Listeners announced on the local network (IC-990): withdrawn as each
    /// closes, and all of them as the run ends and this drops.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    discovery: crate::serve_discovery::Discovery,
    /// A threaded app (IC-940): a sleep is judged here and slept after the
    /// host is let go, so one thread's sleep never holds the others out.
    // Threaded apps only, which iOS and the web do not run.
    #[cfg_attr(any(target_os = "ios", target_arch = "wasm32"), allow(dead_code))]
    pub(crate) sleep_outside_host: bool,
}

impl<'a> Phase2Host<'a> {
    pub fn new(guard: UapiGuard, adapter: Box<dyn HostAdapter + 'a>) -> Self {
        Self::new_with_http_timeout(guard, adapter, Some(DEFAULT_HTTP_CLIENT_GET_TIMEOUT_MILLIS))
    }

    pub fn new_with_http_timeout(
        guard: UapiGuard,
        adapter: Box<dyn HostAdapter + 'a>,
        default_http_timeout_millis: Option<u32>,
    ) -> Self {
        Self {
            guard,
            adapter,
            resources: Phase2ResourceTable::default(),
            asset_root: None,
            store: None,
            #[cfg(not(target_arch = "wasm32"))]
            files_sync: None,
            #[cfg(not(target_arch = "wasm32"))]
            sql_sync: None,
            #[cfg(not(target_arch = "wasm32"))]
            sync_beside: None,
            database: None,
            secrets: None,
            shared: None,
            groups: std::collections::BTreeMap::new(),
            org: None,
            chosen_files: Default::default(),
            net_log: Default::default(),
            random_granted: false,
            watches: Default::default(),
            declared: None,
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            processes: crate::process_host::Processes::new(),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            serial: crate::serial_host::SerialPorts::new(),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            printers: crate::printer_host::Printers::new(crate::printer_host::system_backend()),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            usb: crate::usb_host::UsbDevices::new(crate::usb_host::system_backend()),
            app_name: String::new(),
            nobody_to_ask: std::cell::Cell::new(false),
            async_fetches: crate::async_fetch::AsyncFetches::new(),
            async_ws: crate::async_ws::AsyncWs::new(),
            checking: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            async_sockets: crate::async_sockets::AsyncSockets::new(),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            discovery: crate::serve_discovery::Discovery::new(),
            default_http_timeout_millis,
            sleep_outside_host: false,
        }
    }

    /// Test-only view of the registry, so the K-083 lock can prove both
    /// hosts hold the same one without making the field public.
    #[cfg(test)]
    pub(crate) fn chosen_files_for_test(
        &self,
    ) -> &std::rc::Rc<std::cell::RefCell<crate::chosen_files::ChosenFiles>> {
        &self.chosen_files
    }

    /// Share the chosen-files registry with the dialog host.
    ///
    /// Both hosts used to build their own registry independently, so a token
    /// the phase-3 picker issued resolved against an always-empty map here
    /// and every `fs.open-chosen` in a GUI app answered NotFound (K-083).
    /// The comment on the picker claimed the two were shared; this is what
    /// actually shares them.
    pub fn with_chosen_files(
        mut self,
        chosen: std::rc::Rc<std::cell::RefCell<crate::chosen_files::ChosenFiles>>,
    ) -> Self {
        self.chosen_files = chosen;
        self
    }

    /// Share the run's record of requests sent (see the field).
    pub fn with_net_log(mut self, log: std::rc::Rc<std::cell::RefCell<Vec<String>>>) -> Self {
        self.net_log = log;
        self
    }

    /// Note a request the host sent: a refusal at the wall never left, so
    /// it is not one; a failure on the way (offline, a timeout) did.
    fn note_sent<T>(
        &self,
        what: String,
        result: &Result<T, crate::uapi_dispatch::NetDispatchError>,
    ) {
        use crate::uapi_dispatch::{AdapterError, NetDispatchError};
        let never_left = matches!(
            result,
            Err(NetDispatchError::InvalidUrl
                | NetDispatchError::PermissionDenied
                | NetDispatchError::Policy(_)
                | NetDispatchError::Adapter(
                    AdapterError::PermissionDenied | AdapterError::Unsupported
                ))
        );
        if !never_left {
            self.net_log.borrow_mut().push(what);
        }
    }

    /// Nobody asked for what the app does in this run.
    pub(crate) fn with_held_changes(mut self, held: bool) -> Self {
        self.checking = crate::checking::Checking::new(held);
        self
    }

    /// What an app hears in place of sending to `host` while it is checked.
    /// What it says to itself goes: many show a device they only pretend.
    #[cfg(not(target_arch = "wasm32"))]
    fn held_from(&self, host: &str, port: u16) -> Option<net::types::NetError> {
        self.checking
            .held(|| crate::checking::is_near(host) && !self.async_sockets.answers_itself(port))
            .map(net::types::NetError::Other)
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    fn held_from_usb(&self) -> Option<usb::devices::UsbError> {
        self.checking
            .held(|| true)
            .map(usb::devices::UsbError::Unavailable)
    }

    pub fn with_asset_root(mut self, asset_root: Option<PathBuf>) -> Self {
        self.asset_root = asset_root;
        self
    }

    /// Say whether this run may draw random bytes.
    ///
    /// Resolved from the session policy like every other grant, so an app that
    /// was refused `random.bytes` is told `Denied` rather than quietly handed
    /// something weaker.
    pub fn with_random(mut self, granted: bool) -> Self {
        self.random_granted = granted;
        self
    }

    /// Give this run its key-value store.
    ///
    /// `granted` comes from the resolved session policy rather than from the
    /// app, so an app that was refused `store.kv` gets a store that answers
    /// `Denied` to everything instead of no store at all -- the refusal is
    /// explicit rather than looking like a missing feature.
    ///
    /// `sync` keeps it the same on every device the person signs in on
    /// (IC-981, account_sync_host): the same file, the same answers, with
    /// the exchange on a thread of its own.
    pub fn with_store(
        mut self,
        path: Option<PathBuf>,
        granted: bool,
        sync: Option<&crate::account_sync_host::AccountSyncContext>,
    ) -> Self {
        // The app's own folder, when the player names one for it alone:
        // its files follow the person by the same rule (S3). Whatever the
        // store.kv grant, an app's files are its files.
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(store), Some(context)) = (path.as_ref(), sync.filter(|c| c.enabled)) {
            self.sync_beside = Some((store.clone(), context.clone()));
            if let Some(folder) = context.files.clone() {
                self.files_sync = Some(crate::account_sync_files::SyncedFiles::open(
                    folder,
                    store.clone(),
                    context.clone(),
                ));
            }
        }
        self.store = path.map(|path| crate::account_sync_host::KvStore::open(path, granted, sync));
        self
    }

    /// Give this run its database, on the same terms as the key-value store:
    /// the grant is resolved once from the session policy, and the file is not
    /// opened until the app actually runs a statement.
    ///
    /// For a synced run (`with_store` was given a context), the database is
    /// kept the same on the person's devices by row (IC-981 S4), beside
    /// the store's own sync.
    pub fn with_database(mut self, path: Option<PathBuf>, granted: bool) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(database), true, Some((store, context))) =
            (path.as_ref(), granted, self.sync_beside.as_ref())
        {
            self.sql_sync = Some(crate::account_sync_sql::SyncedSql::open(
                database.clone(),
                store.clone(),
                context.clone(),
            ));
        }
        self.database = path.map(|path| crate::sql_host::AppDatabase::new(path, granted));
        self
    }

    /// The app wrote to its database: tell its sync (the first write of a
    /// run wakes it, so a fresh device fills as soon as the tables exist).
    fn database_written(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(sync) = self.sql_sync.as_ref() {
            sync.app_wrote();
        }
    }

    /// Give this run its secret store. The machine key never reaches the app;
    /// it only ever derives the key the runtime encrypts with.
    pub fn with_secrets(
        mut self,
        path: Option<PathBuf>,
        app_id: &str,
        machine_key: Result<&[u8], &str>,
        granted: bool,
    ) -> Self {
        self.secrets = path.map(|path| match machine_key {
            Ok(key) => crate::secret_host::AppSecrets::open(path, app_id, key, granted),
            Err(why) => crate::secret_host::AppSecrets::locked(path, why, granted),
        });
        self
    }

    /// Give this run its shared store. `granted` resolves the capability
    /// once, like every other grant; without it every call answers Denied.
    pub fn with_shared(mut self, path: Option<PathBuf>, hub: String, granted: bool) -> Self {
        self.shared = match (path, granted) {
            (Some(path), true) => Some(crate::shared_host::AppShared::open(path, hub)),
            _ => None,
        };
        self
    }

    /// The groups this run may reach, as the caller decided (IC-738).
    pub fn with_groups(
        mut self,
        groups: std::collections::BTreeMap<String, crate::store_host::GroupGrant>,
    ) -> Self {
        self.groups = groups;
        self
    }

    /// The organisation's team data for this run (IC-951), when the run
    /// granted `store.org`. Without the grant every call is `denied`;
    /// with it, an app the caller did not find to be an organisation's
    /// release is `not-an-org-app`.
    pub fn with_org(mut self, access: Option<crate::org_store::OrgAccess>, granted: bool) -> Self {
        self.org = granted.then(|| {
            crate::org_store::AppOrg::open(
                access.unwrap_or(crate::org_store::OrgAccess::NotAnOrgApp),
            )
        });
        self
    }

    /// This run draws a window: the app's code runs where the window is
    /// drawn, so neither `store.org` sync (K-1107) nor `store.shared` sync
    /// (K-1121) may wait on the network.
    pub fn set_windowed(&self) {
        if let Some(org) = self.org.as_ref() {
            org.set_windowed();
        }
        if let Some(shared) = self.shared.as_ref() {
            shared.set_windowed();
        }
    }

    fn org(&self) -> Result<&crate::org_store::AppOrg, store::org::OrgError> {
        self.org.as_ref().ok_or(store::org::OrgError::Denied)
    }

    /// Open a group for one call.
    ///
    /// Fresh every call, so a read sees what another member app wrote a
    /// moment ago; a group is shared between running apps, which is the
    /// point of it. Writes merge per key (K-871), so two members saving at
    /// once keep each other's values.
    fn group_store(
        &self,
        group: &str,
    ) -> Result<crate::store_host::AppStore, store::group::GroupError> {
        use crate::store_host::GroupGrant;
        match self.groups.get(group) {
            None => Err(store::group::GroupError::Denied),
            Some(GroupGrant::NotMember) => Err(store::group::GroupError::NotAMember),
            Some(GroupGrant::Member(path)) => {
                Ok(crate::store_host::AppStore::open(path.clone(), true))
            }
        }
    }

    /// Where this app's printer pick is remembered (IC-986): the CLI's file
    /// for the app's principal, or `None` -- a pick then lasts for the run --
    /// and the app's name, for a job that names itself nothing.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(unused_mut)
    )]
    pub fn with_printers(mut self, memory: Option<PathBuf>, app_name: Option<&str>) -> Self {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        {
            self.printers =
                crate::printer_host::Printers::new(crate::printer_host::system_backend())
                    .with_memory(memory);
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        let _ = memory;
        self.app_name = app_name.unwrap_or_default().to_string();
        self
    }

    /// Print through `backend` instead of the system: a test's fake.
    #[cfg(all(
        test,
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    pub(crate) fn with_print_backend(
        mut self,
        backend: Box<dyn crate::printer_host::Backend>,
        memory: Option<PathBuf>,
    ) -> Self {
        self.printers = crate::printer_host::Printers::new(backend).with_memory(memory);
        self
    }

    /// Reach USB devices through `backend` instead of the system: a test's
    /// fake.
    #[cfg(all(
        test,
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    pub(crate) fn with_usb_backend(mut self, backend: Box<dyn crate::usb_host::Backend>) -> Self {
        self.usb = crate::usb_host::UsbDevices::new(backend);
        self
    }

    /// Announce through `responder` instead of the network: a test's.
    #[cfg(all(
        test,
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    pub(crate) fn with_announcer(
        mut self,
        responder: Box<dyn crate::serve_discovery::Responder>,
    ) -> Self {
        self.discovery = crate::serve_discovery::Discovery::with_responder(responder);
        self
    }

    /// Which port a listener for the local network holds, judged again
    /// (IC-990): only such a listener says where it is reached or announces
    /// itself, and only one the person let the network open. A listener for
    /// this computer alone is refused in words; any other handle is unknown.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    fn network_listener(&self, listener: u64) -> Result<u16, net::sockets::ListenError> {
        use net::sockets::{ListenError, ListenScope};
        let (port, this_computer) = self
            .async_sockets
            .listener(listener)
            .map_err(listen_fault_to_wit)?;
        if this_computer {
            return Err(ListenError::NotAllowed(format!(
                "this app listens on port {port} for this computer only, so other devices on \
                 your network cannot open it"
            )));
        }
        self.admit_listen(port, ListenScope::LocalNetwork)?;
        Ok(port)
    }

    /// May this run print (`device.printer`, IC-986)? Only when the manifest
    /// declares it, the person allowed it, and the organisation that manages
    /// the computer has not said no printing for this app. The words name
    /// the capability, so a refusal says what to declare or allow.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_printer(&self) -> Result<(), print::printers::PrintError> {
        use krate_policy::{Decision, Refusal};
        use print::printers::PrintError;
        let cap = krate_manifest::Capability::new("device", "printer", None)
            .expect("device.printer is a capability");
        let undeclared = || {
            PrintError::NotAllowed(
                "this app did not ask for device.printer, so it cannot print".to_string(),
            )
        };
        let organisation = || {
            PrintError::NotAllowed(
                "the organisation that manages this computer does not allow this app to print \
                 (device.printer)"
                    .to_string(),
            )
        };
        let Some(declared) = self.declared.as_ref() else {
            return Err(undeclared());
        };
        match self.guard.policy().decide(&cap, Some(declared)) {
            // `[apps] printing = false` (G17) stops this kind of printing
            // too, not only the print dialog.
            Decision::Granted { .. }
                if self
                    .guard
                    .policy()
                    .organisation_blocks_call(krate_policy::PRINT_CALL) =>
            {
                Err(organisation())
            }
            Decision::Granted { .. } => Ok(()),
            Decision::Refused {
                reason: Refusal::Undeclared,
            } => Err(undeclared()),
            Decision::Refused {
                reason: Refusal::Organisation,
            } => Err(organisation()),
            Decision::Refused { .. } => Err(PrintError::NotAllowed(
                "you did not allow this app to print (device.printer)".to_string(),
            )),
        }
    }

    /// What the app's manifest declared (IC-977), as the caller read it.
    pub fn with_declared(
        mut self,
        declared: Option<std::collections::BTreeSet<krate_manifest::Capability>>,
    ) -> Self {
        self.declared = declared;
        self
    }

    /// May this run start `cap` (`process.run:<program>` or
    /// `process.terminal`)? Only when the manifest names it and the person
    /// allowed it; `what` says it in words ("run cargo").
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_process(
        &self,
        cap: &krate_manifest::Capability,
        what: &str,
    ) -> Result<(), process::processes::ProcessError> {
        use krate_policy::{Decision, Refusal};
        use process::processes::ProcessError;
        let Some(declared) = self.declared.as_ref() else {
            return Err(ProcessError::NotDeclared(format!(
                "the app did not ask to {what}"
            )));
        };
        match self.guard.policy().decide(cap, Some(declared)) {
            Decision::Granted { .. } => Ok(()),
            Decision::Refused {
                reason: Refusal::Undeclared,
            } => Err(ProcessError::NotDeclared(format!(
                "the app did not ask to {what}"
            ))),
            Decision::Refused {
                reason: Refusal::Organisation,
            } => Err(ProcessError::Platform(format!(
                "the organisation that manages this computer does not allow apps to {what}"
            ))),
            Decision::Refused { .. } => Err(ProcessError::RefusedByPerson(format!(
                "you did not allow this app to {what}"
            ))),
        }
    }

    /// Nobody is there to pick a serial device (a headless windowed run):
    /// a pick answers cancelled instead of showing a list (IC-985).
    pub fn set_nobody_to_ask(&self, nobody: bool) {
        self.nobody_to_ask.set(nobody);
    }

    /// May this run reach a serial device (`device.serial`, IC-985)? Only
    /// when the manifest declares it and the person allowed it. The words
    /// name the capability, so a refusal says what to declare or allow.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_serial(&self) -> Result<(), serial::ports::SerialError> {
        use krate_policy::{Decision, Refusal};
        use serial::ports::SerialError;
        let cap = krate_manifest::Capability::new("device", "serial", None)
            .expect("device.serial is a capability");
        let undeclared = || {
            SerialError::NotAllowed(
                "this app did not ask for device.serial, so it cannot talk to a serial device"
                    .to_string(),
            )
        };
        let Some(declared) = self.declared.as_ref() else {
            return Err(undeclared());
        };
        match self.guard.policy().decide(&cap, Some(declared)) {
            Decision::Granted { .. } => Ok(()),
            Decision::Refused {
                reason: Refusal::Undeclared,
            } => Err(undeclared()),
            Decision::Refused {
                reason: Refusal::Organisation,
            } => Err(SerialError::NotAllowed(
                "the organisation that manages this computer does not allow apps to talk to \
                 serial devices (device.serial)"
                    .to_string(),
            )),
            Decision::Refused { .. } => Err(SerialError::NotAllowed(
                "you did not allow this app to talk to a serial device (device.serial)".to_string(),
            )),
        }
    }

    /// May this run reach any USB device (`device.usb`, IC-988)? Only when
    /// the manifest names at least one model as `device.usb:<vendor>:<product>`
    /// and the person allowed at least one of them. Asked before any list is
    /// shown and before any handle is looked at, so a call without the grant
    /// learns nothing. The words name the capability.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_usb_any(&self) -> Result<(), usb::devices::UsbError> {
        let undeclared = || {
            usb::devices::UsbError::NotAllowed(
                "this app did not ask for device.usb, so it cannot talk to a USB device"
                    .to_string(),
            )
        };
        let Some(declared) = self.declared.as_ref() else {
            return Err(undeclared());
        };
        let mut first_refusal = None;
        for cap in declared
            .iter()
            .filter(|cap| (cap.module(), cap.action()) == ("device", "usb"))
        {
            match self.admit_usb_model(cap) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    first_refusal.get_or_insert(err);
                }
            }
        }
        Err(first_refusal.unwrap_or_else(undeclared))
    }

    /// May this run reach the USB model `vendor`:`product` (IC-988)? Only
    /// when the manifest names exactly those ids and the person allowed it.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_usb(&self, vendor: u16, product: u16) -> Result<(), usb::devices::UsbError> {
        let ids = krate_manifest::usb_ids(vendor, product);
        let cap = krate_manifest::Capability::new("device", "usb", Some(&ids))
            .expect("two ids are a device.usb capability");
        self.admit_usb_model(&cap)
    }

    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_usb_model(
        &self,
        cap: &krate_manifest::Capability,
    ) -> Result<(), usb::devices::UsbError> {
        usb_model_decision(self.guard.policy(), self.declared.as_ref(), cap)
    }

    /// Every call after the pick: the grant still stands for the device the
    /// handle names (and for some device, when the handle names none, so a
    /// guessed handle learns nothing without the grant).
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_usb_call(&self, handle: u64) -> Result<(), usb::devices::UsbError> {
        self.admit_usb_any()?;
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        if let Some((vendor, product)) = self.usb.ids(handle) {
            self.admit_usb(vendor, product)?;
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        let _ = handle;
        Ok(())
    }

    /// May this run listen on `port` for this scope (`net.listen`, IC-987)?
    ///
    /// Always the declaration: an app listens only on a port its manifest
    /// names as `net.listen:<port>`, and never on one below 1024. For other
    /// devices on the network, the person's yes too. For this computer
    /// alone the declaration is enough -- the person is not asked, because
    /// nothing outside the computer reaches a loopback port -- so a person
    /// who said no (or was never asked) still leaves the app its loopback
    /// listener. An organisation that forbids it forbids both. The words name
    /// the capability, so a refusal says what to declare or allow.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
        allow(dead_code)
    )]
    fn admit_listen(
        &self,
        port: u16,
        scope: net::sockets::ListenScope,
    ) -> Result<(), net::sockets::ListenError> {
        use crate::uapi::{NetCall, UapiCall};
        use krate_policy::{Decision, Refusal};
        use net::sockets::{ListenError, ListenScope};
        let lowest = crate::async_sockets::LOWEST_LISTEN_PORT;
        if port < lowest {
            return Err(ListenError::BadPort(format!(
                "port {port} is below {lowest}: those ports belong to the system, so an app \
                 listens on {lowest} or above (8080 is the usual choice)"
            )));
        }
        let undeclared = || {
            ListenError::NotAllowed(format!(
                "this app did not declare net.listen:{port}, so it cannot listen on port {port}"
            ))
        };
        let Some(declared) = self.declared.as_ref() else {
            return Err(undeclared());
        };
        let decision = match self
            .guard
            .decide(&UapiCall::Net(NetCall::Listen { port }), Some(declared))
        {
            Ok((_, decision)) => decision,
            Err(_) => return Err(undeclared()),
        };
        match decision {
            Decision::Granted { .. } => Ok(()),
            Decision::Refused {
                reason: Refusal::Undeclared,
            } => Err(undeclared()),
            Decision::Refused {
                reason: Refusal::Organisation,
            } => Err(ListenError::NotAllowed(format!(
                "the organisation that manages this computer does not allow apps to listen on \
                 port {port} (net.listen:{port})"
            ))),
            Decision::Refused { .. } => match scope {
                ListenScope::ThisComputer => Ok(()),
                ListenScope::LocalNetwork => Err(ListenError::NotAllowed(format!(
                    "you did not let other devices on your network open this app on port \
                     {port} (net.listen:{port}); it can still listen for this computer only"
                ))),
            },
        }
    }

    /// The real folder for a program to run in: the app's own folder or one
    /// the person picked, by the file calls' own rules.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    fn process_folder(&self, cwd: &str) -> Result<PathBuf, process::processes::ProcessError> {
        use crate::uapi_dispatch::AdapterError;
        let cwd = if cwd.trim().is_empty() { "." } else { cwd };
        self.adapter.fs().resolve_folder(cwd).map_err(|err| {
            process::processes::ProcessError::BadFolder(match err {
                AdapterError::NotFound => format!("there is no folder `{cwd}`"),
                _ => format!(
                    "`{cwd}` is not a folder of this app's own or one you picked: a program \
                     runs in one of those, named as files are"
                ),
            })
        })
    }

    fn dispatcher(&self) -> UapiDispatcher<'_> {
        UapiDispatcher::new(&self.guard, self.adapter.as_ref())
    }
}

impl io::types::Host for Phase2Host<'_> {}
impl io::streams::Host for Phase2Host<'_> {}
impl io::args::Host for Phase2Host<'_> {
    fn raw(&mut self) -> wasmtime::Result<String> {
        self.dispatcher()
            .args_raw()
            .map_err(bridge::dispatch_error_to_trap)
    }
}
impl fs::types::Host for Phase2Host<'_> {}
impl net::types::Host for Phase2Host<'_> {}
impl locale::types::Host for Phase2Host<'_> {}

impl resources::assets::Host for Phase2Host<'_> {
    fn read(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<Vec<u8>, resources::assets::ResourceError>> {
        let Some(root) = self.asset_root.as_deref() else {
            return Ok(Err(resources::assets::ResourceError::NotFound));
        };
        let path = match bundled_resource_path(root, &path) {
            Ok(path) => path,
            Err(error) => return Ok(Err(error)),
        };
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => return Ok(Err(resources::assets::ResourceError::NotFound)),
            Err(error) => return Ok(Err(resource_io_error(error))),
        };
        if metadata.len() > MAX_BUNDLED_RESOURCE_BYTES {
            return Ok(Err(resources::assets::ResourceError::TooLarge));
        }
        Ok(std::fs::read(path).map_err(resource_io_error))
    }

    fn list(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<Vec<String>, resources::assets::ResourceError>> {
        let Some(root) = self.asset_root.as_deref() else {
            return Ok(Err(resources::assets::ResourceError::NotFound));
        };
        let path = match bundled_resource_path_allow_root(root, &path) {
            Ok(path) => path,
            Err(error) => return Ok(Err(error)),
        };
        let entries = match std::fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) => return Ok(Err(resource_io_error(error))),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => return Ok(Err(resource_io_error(error))),
            };
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                return Ok(Err(resources::assets::ResourceError::InvalidPath));
            };
            names.push(name);
        }
        names.sort();
        Ok(Ok(names))
    }
}

impl store::kv::Host for Phase2Host<'_> {
    fn get(
        &mut self,
        key: String,
    ) -> wasmtime::Result<Result<Option<Vec<u8>>, store::kv::StoreError>> {
        Ok(match self.store.as_ref() {
            Some(store) => store.get(&key).map_err(store_error_to_wit),
            None => Err(store::kv::StoreError::Denied),
        })
    }

    fn set(
        &mut self,
        key: String,
        value: Vec<u8>,
    ) -> wasmtime::Result<Result<(), store::kv::StoreError>> {
        Ok(match self.store.as_mut() {
            Some(store) => store.set(&key, value).map_err(store_error_to_wit),
            None => Err(store::kv::StoreError::Denied),
        })
    }

    fn delete(&mut self, key: String) -> wasmtime::Result<Result<(), store::kv::StoreError>> {
        Ok(match self.store.as_mut() {
            Some(store) => store.delete(&key).map_err(store_error_to_wit),
            None => Err(store::kv::StoreError::Denied),
        })
    }

    fn keys(&mut self) -> wasmtime::Result<Result<Vec<String>, store::kv::StoreError>> {
        Ok(match self.store.as_ref() {
            Some(store) => store.keys().map_err(store_error_to_wit),
            None => Err(store::kv::StoreError::Denied),
        })
    }

    fn clear(&mut self) -> wasmtime::Result<Result<(), store::kv::StoreError>> {
        Ok(match self.store.as_mut() {
            Some(store) => store.clear().map_err(store_error_to_wit),
            None => Err(store::kv::StoreError::Denied),
        })
    }
}

/// Programs and a terminal on the computer (`krate:process`, IC-977).
///
/// Every start is admitted here -- the manifest names the program and the
/// person allowed it -- and its folder resolved by the file calls' rules;
/// `process_host` does the rest. A phone or a browser tab answers every call
/// with the words those places use for an ability of Krate on a computer.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
impl process::processes::Host for Phase2Host<'_> {
    fn start(
        &mut self,
        program: String,
        args: Vec<String>,
        cwd: String,
        env: Vec<(String, String)>,
    ) -> wasmtime::Result<Result<u64, process::processes::ProcessError>> {
        use process::processes::ProcessError;
        // A name that is not bare cannot be in any manifest.
        let cap = match krate_manifest::validate_program_name(&program)
            .ok()
            .and_then(|()| krate_manifest::Capability::new("process", "run", Some(&program)).ok())
        {
            Some(cap) => cap,
            None => {
                return Ok(Err(ProcessError::NotDeclared(format!(
                    "the app did not ask to run `{}`: a program is named by its bare name, \
                     like `cargo`",
                    program.escape_default()
                ))))
            }
        };
        if let Err(err) = self.admit_process(&cap, &format!("run {program}")) {
            return Ok(Err(err));
        }
        let folder = match self.process_folder(&cwd) {
            Ok(folder) => folder,
            Err(err) => return Ok(Err(err)),
        };
        Ok(self
            .processes
            .start(&program, &args, &folder, &env)
            .map_err(process_error_to_wit))
    }

    fn open_terminal(
        &mut self,
        cwd: String,
        cols: u16,
        rows: u16,
    ) -> wasmtime::Result<Result<u64, process::processes::ProcessError>> {
        let cap = krate_manifest::Capability::new("process", "terminal", None)
            .expect("process.terminal is a capability");
        if let Err(err) = self.admit_process(&cap, "open a terminal") {
            return Ok(Err(err));
        }
        let folder = match self.process_folder(&cwd) {
            Ok(folder) => folder,
            Err(err) => return Ok(Err(err)),
        };
        Ok(self
            .processes
            .open_terminal(&folder, cols, rows)
            .map_err(process_error_to_wit))
    }

    fn write_stdin(
        &mut self,
        handle: u64,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(self
            .processes
            .write_stdin(handle, bytes)
            .map_err(process_error_to_wit))
    }

    fn close_stdin(
        &mut self,
        handle: u64,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(self
            .processes
            .close_stdin(handle)
            .map_err(process_error_to_wit))
    }

    fn read_stdout(
        &mut self,
        handle: u64,
        max: u32,
    ) -> wasmtime::Result<Result<process::processes::Output, process::processes::ProcessError>>
    {
        Ok(self
            .processes
            .read(handle, crate::process_host::Stream::Stdout, max)
            .map(output_to_wit)
            .map_err(process_error_to_wit))
    }

    fn read_stderr(
        &mut self,
        handle: u64,
        max: u32,
    ) -> wasmtime::Result<Result<process::processes::Output, process::processes::ProcessError>>
    {
        Ok(self
            .processes
            .read(handle, crate::process_host::Stream::Stderr, max)
            .map(output_to_wit)
            .map_err(process_error_to_wit))
    }

    fn wait(
        &mut self,
        handle: u64,
        timeout_ms: u32,
    ) -> wasmtime::Result<
        Result<Option<process::processes::ExitStatus>, process::processes::ProcessError>,
    > {
        Ok(self
            .processes
            .wait(handle, timeout_ms)
            .map(|exit| {
                exit.map(|exit| process::processes::ExitStatus {
                    code: exit.code,
                    signal: exit.signal,
                })
            })
            .map_err(process_error_to_wit))
    }

    fn kill(
        &mut self,
        handle: u64,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(self.processes.kill(handle).map_err(process_error_to_wit))
    }

    fn resize(
        &mut self,
        handle: u64,
        cols: u16,
        rows: u16,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(self
            .processes
            .resize(handle, cols, rows)
            .map_err(process_error_to_wit))
    }

    fn release(&mut self, handle: u64) -> wasmtime::Result<()> {
        self.processes.release(handle);
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn process_error_to_wit(err: crate::process_host::OsError) -> process::processes::ProcessError {
    use crate::process_host::OsError;
    use process::processes::ProcessError;
    match err {
        OsError::NotFound(words) => ProcessError::NotFound(words),
        OsError::TooMany(words) => ProcessError::TooMany(words),
        OsError::UnknownHandle => ProcessError::UnknownHandle,
        OsError::Platform(words) => ProcessError::Platform(words),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn output_to_wit(out: crate::process_host::Output) -> process::processes::Output {
    process::processes::Output {
        bytes: out.bytes,
        ended: out.ended,
    }
}

/// What a phone or a browser tab says to every `krate:process` call.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
const PROCESS_ON_A_COMPUTER: &str =
    "Running programs works in Krate on a computer (macOS, Windows, Linux), not here.";

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl process::processes::Host for Phase2Host<'_> {
    fn start(
        &mut self,
        _program: String,
        _args: Vec<String>,
        _cwd: String,
        _env: Vec<(String, String)>,
    ) -> wasmtime::Result<Result<u64, process::processes::ProcessError>> {
        Ok(Err(not_on_this_device()))
    }

    fn open_terminal(
        &mut self,
        _cwd: String,
        _cols: u16,
        _rows: u16,
    ) -> wasmtime::Result<Result<u64, process::processes::ProcessError>> {
        Ok(Err(not_on_this_device()))
    }

    fn write_stdin(
        &mut self,
        _handle: u64,
        _bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(Err(not_on_this_device()))
    }

    fn close_stdin(
        &mut self,
        _handle: u64,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(Err(not_on_this_device()))
    }

    fn read_stdout(
        &mut self,
        _handle: u64,
        _max: u32,
    ) -> wasmtime::Result<Result<process::processes::Output, process::processes::ProcessError>>
    {
        Ok(Err(not_on_this_device()))
    }

    fn read_stderr(
        &mut self,
        _handle: u64,
        _max: u32,
    ) -> wasmtime::Result<Result<process::processes::Output, process::processes::ProcessError>>
    {
        Ok(Err(not_on_this_device()))
    }

    fn wait(
        &mut self,
        _handle: u64,
        _timeout_ms: u32,
    ) -> wasmtime::Result<
        Result<Option<process::processes::ExitStatus>, process::processes::ProcessError>,
    > {
        Ok(Err(not_on_this_device()))
    }

    fn kill(
        &mut self,
        _handle: u64,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(Err(not_on_this_device()))
    }

    fn resize(
        &mut self,
        _handle: u64,
        _cols: u16,
        _rows: u16,
    ) -> wasmtime::Result<Result<(), process::processes::ProcessError>> {
        Ok(Err(not_on_this_device()))
    }

    fn release(&mut self, _handle: u64) -> wasmtime::Result<()> {
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn not_on_this_device() -> process::processes::ProcessError {
    process::processes::ProcessError::Platform(PROCESS_ON_A_COMPUTER.to_string())
}

/// Serial devices the person picks (`krate:serial`, IC-985).
///
/// Every call is admitted here -- the manifest declares `device.serial` and
/// the person allowed it -- before `serial_host` shows a list or touches a
/// port. The app holds handles only; no call takes a path.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
impl serial::ports::Host for Phase2Host<'_> {
    fn pick(
        &mut self,
        title: String,
    ) -> wasmtime::Result<Result<Option<serial::ports::Port>, serial::ports::SerialError>> {
        if let Err(err) = self.admit_serial() {
            return Ok(Err(err));
        }
        let picked = match crate::serial_host::choose(&title, self.nobody_to_ask.get()) {
            Ok(picked) => picked,
            Err(fault) => return Ok(Err(serial_fault_to_wit(fault))),
        };
        let Some((path, name)) = picked else {
            return Ok(Ok(None));
        };
        Ok(self
            .serial
            .remember(path, name.clone())
            .map(|handle| Some(serial::ports::Port { handle, name }))
            .map_err(serial_fault_to_wit))
    }

    fn open(
        &mut self,
        port: u64,
        settings: serial::ports::Settings,
    ) -> wasmtime::Result<Result<(), serial::ports::SerialError>> {
        if let Err(err) = self.admit_serial() {
            return Ok(Err(err));
        }
        use crate::serial_host::{Parity, Settings, StopBits};
        let settings = Settings {
            baud_rate: settings.baud_rate,
            data_bits: settings.data_bits,
            parity: match settings.parity {
                serial::ports::Parity::None => Parity::None,
                serial::ports::Parity::Odd => Parity::Odd,
                serial::ports::Parity::Even => Parity::Even,
            },
            stop_bits: match settings.stop_bits {
                serial::ports::StopBits::One => StopBits::One,
                serial::ports::StopBits::Two => StopBits::Two,
            },
            read_timeout_ms: settings.read_timeout_ms,
        };
        Ok(self
            .serial
            .open(port, &settings)
            .map_err(serial_fault_to_wit))
    }

    fn read(
        &mut self,
        port: u64,
        max: u32,
        timeout_ms: Option<u32>,
    ) -> wasmtime::Result<Result<Vec<u8>, serial::ports::SerialError>> {
        if let Err(err) = self.admit_serial() {
            return Ok(Err(err));
        }
        Ok(self
            .serial
            .read(port, max, timeout_ms)
            .map_err(serial_fault_to_wit))
    }

    fn write(
        &mut self,
        port: u64,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), serial::ports::SerialError>> {
        if let Err(err) = self.admit_serial() {
            return Ok(Err(err));
        }
        if let Some(words) = self.checking.held(|| true) {
            return Ok(Err(serial::ports::SerialError::Unavailable(words)));
        }
        Ok(self.serial.write(port, &bytes).map_err(serial_fault_to_wit))
    }

    fn close(&mut self, port: u64) -> wasmtime::Result<()> {
        self.serial.close(port);
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn serial_fault_to_wit(fault: crate::serial_host::Fault) -> serial::ports::SerialError {
    use crate::serial_host::Fault;
    use serial::ports::SerialError;
    match fault {
        Fault::Unavailable(words) => SerialError::Unavailable(words),
        Fault::UnknownHandle => SerialError::UnknownHandle,
        Fault::NotOpen => SerialError::NotOpen,
        Fault::BadSettings(words) => SerialError::BadSettings(words),
        Fault::Busy(words) => SerialError::Busy(words),
        Fault::Disconnected(words) => SerialError::Disconnected(words),
        Fault::TooMany(words) => SerialError::TooMany(words),
        Fault::Failed(words) => SerialError::Failed(words),
    }
}

/// What a phone or a browser tab says to every `krate:serial` call.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
const SERIAL_ON_A_COMPUTER: &str =
    "Serial devices work in Krate on a computer (macOS, Windows, Linux), not here.";

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl serial::ports::Host for Phase2Host<'_> {
    fn pick(
        &mut self,
        _title: String,
    ) -> wasmtime::Result<Result<Option<serial::ports::Port>, serial::ports::SerialError>> {
        Ok(Err(serial_not_here()))
    }

    fn open(
        &mut self,
        _port: u64,
        _settings: serial::ports::Settings,
    ) -> wasmtime::Result<Result<(), serial::ports::SerialError>> {
        Ok(Err(serial_not_here()))
    }

    fn read(
        &mut self,
        _port: u64,
        _max: u32,
        _timeout_ms: Option<u32>,
    ) -> wasmtime::Result<Result<Vec<u8>, serial::ports::SerialError>> {
        Ok(Err(serial_not_here()))
    }

    fn write(
        &mut self,
        _port: u64,
        _bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), serial::ports::SerialError>> {
        Ok(Err(serial_not_here()))
    }

    fn close(&mut self, _port: u64) -> wasmtime::Result<()> {
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn serial_not_here() -> serial::ports::SerialError {
    serial::ports::SerialError::Unavailable(SERIAL_ON_A_COMPUTER.to_string())
}

/// May a run under `policy`, whose manifest declared `declared`, reach the
/// USB model `cap` (`device.usb:<vendor>:<product>`, IC-988)? Only when the
/// manifest names exactly those ids and the person allowed it. The words
/// name the capability.
#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux", target_os = "windows")),
    allow(dead_code)
)]
fn usb_model_decision(
    policy: &krate_policy::SessionPolicy,
    declared: Option<&std::collections::BTreeSet<krate_manifest::Capability>>,
    cap: &krate_manifest::Capability,
) -> Result<(), usb::devices::UsbError> {
    use krate_policy::{Decision, Refusal};
    use usb::devices::UsbError;
    let ids = cap.resource().unwrap_or_default();
    let Some(declared) = declared else {
        return Err(UsbError::NotAllowed(
            "this app did not ask for device.usb, so it cannot talk to a USB device".to_string(),
        ));
    };
    match policy.decide(cap, Some(declared)) {
        Decision::Granted { .. } => Ok(()),
        Decision::Refused {
            reason: Refusal::Undeclared,
        } => Err(UsbError::NotAllowed(format!(
            "this app did not ask for device.usb:{ids}, so it cannot talk to that USB device"
        ))),
        Decision::Refused {
            reason: Refusal::Organisation,
        } => Err(UsbError::NotAllowed(
            "the organisation that manages this computer does not allow apps to talk to USB \
             devices (device.usb)"
                .to_string(),
        )),
        Decision::Refused { .. } => Err(UsbError::NotAllowed(format!(
            "you did not allow this app to talk to the {ids} USB device (device.usb:{ids})"
        ))),
    }
}

/// USB devices the person picks (`krate:usb`, IC-988).
///
/// Every call is admitted here -- the manifest names the device's ids as
/// `device.usb:<vendor>:<product>` and the person allowed it -- before
/// `usb_host` shows a list or touches a device. The list shows only devices
/// that pass the same rule. The app holds handles only; no call takes a
/// device's address.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
impl usb::devices::Host for Phase2Host<'_> {
    fn pick(
        &mut self,
        title: String,
    ) -> wasmtime::Result<Result<Option<usb::devices::Device>, usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_any() {
            return Ok(Err(err));
        }
        let scripted = crate::usb_host::scripted_pick();
        // The list shows only devices whose ids the manifest names and the
        // person allowed: the same rule every later call is held to.
        let (policy, declared) = (self.guard.policy(), self.declared.as_ref());
        let admit = |vendor: u16, product: u16| {
            let ids = krate_manifest::usb_ids(vendor, product);
            let cap = krate_manifest::Capability::new("device", "usb", Some(&ids))
                .expect("two ids are a device.usb capability");
            usb_model_decision(policy, declared, &cap).map_err(|err| match err {
                usb::devices::UsbError::NotAllowed(words) => {
                    crate::usb_host::Fault::NotAllowed(words)
                }
                other => crate::usb_host::Fault::Failed(format!("{other:?}")),
            })
        };
        Ok(self
            .usb
            .pick(
                &title,
                self.nobody_to_ask.get(),
                scripted.as_deref(),
                &admit,
            )
            .map(|picked| {
                picked.map(|(handle, listed)| usb::devices::Device {
                    handle,
                    name: listed.name,
                    vendor_id: listed.vendor_id,
                    product_id: listed.product_id,
                })
            })
            .map_err(usb_fault_to_wit))
    }

    fn claim(
        &mut self,
        device: u64,
        number: u8,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        Ok(self.usb.claim(device, number).map_err(usb_fault_to_wit))
    }

    fn bulk_in(
        &mut self,
        device: u64,
        endpoint: u8,
        max: u32,
        timeout_ms: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        Ok(self
            .usb
            .read(
                device,
                crate::usb_host::Kind::Bulk,
                endpoint,
                max,
                timeout_ms,
            )
            .map_err(usb_fault_to_wit))
    }

    fn bulk_out(
        &mut self,
        device: u64,
        endpoint: u8,
        bytes: Vec<u8>,
        timeout_ms: u32,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        if let Some(held) = self.held_from_usb() {
            return Ok(Err(held));
        }
        Ok(self
            .usb
            .write(
                device,
                crate::usb_host::Kind::Bulk,
                endpoint,
                &bytes,
                timeout_ms,
            )
            .map_err(usb_fault_to_wit))
    }

    fn interrupt_in(
        &mut self,
        device: u64,
        endpoint: u8,
        max: u32,
        timeout_ms: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        Ok(self
            .usb
            .read(
                device,
                crate::usb_host::Kind::Interrupt,
                endpoint,
                max,
                timeout_ms,
            )
            .map_err(usb_fault_to_wit))
    }

    fn interrupt_out(
        &mut self,
        device: u64,
        endpoint: u8,
        bytes: Vec<u8>,
        timeout_ms: u32,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        if let Some(held) = self.held_from_usb() {
            return Ok(Err(held));
        }
        Ok(self
            .usb
            .write(
                device,
                crate::usb_host::Kind::Interrupt,
                endpoint,
                &bytes,
                timeout_ms,
            )
            .map_err(usb_fault_to_wit))
    }

    fn control_in(
        &mut self,
        device: u64,
        setup: usb::devices::ControlSetup,
        length: u16,
        timeout_ms: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        // What the device's maker put behind a number can be a command, though
        // its answer comes this way. The USB standard's own only ask.
        if !matches!(setup.request_type, usb::devices::RequestType::Standard) {
            if let Some(held) = self.held_from_usb() {
                return Ok(Err(held));
            }
        }
        Ok(self
            .usb
            .control_in(device, usb_setup(setup), length, timeout_ms)
            .map_err(usb_fault_to_wit))
    }

    fn control_out(
        &mut self,
        device: u64,
        setup: usb::devices::ControlSetup,
        data: Vec<u8>,
        timeout_ms: u32,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        if let Err(err) = self.admit_usb_call(device) {
            return Ok(Err(err));
        }
        if let Some(held) = self.held_from_usb() {
            return Ok(Err(held));
        }
        Ok(self
            .usb
            .control_out(device, usb_setup(setup), &data, timeout_ms)
            .map_err(usb_fault_to_wit))
    }

    fn close(&mut self, device: u64) -> wasmtime::Result<()> {
        self.usb.close(device);
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn usb_setup(setup: usb::devices::ControlSetup) -> crate::usb_host::Setup {
    use crate::usb_host::{Recipient, RequestType, Setup};
    Setup {
        request_type: match setup.request_type {
            usb::devices::RequestType::Standard => RequestType::Standard,
            usb::devices::RequestType::Class => RequestType::Class,
            usb::devices::RequestType::Vendor => RequestType::Vendor,
        },
        recipient: match setup.recipient {
            usb::devices::Recipient::Interface => Recipient::Interface,
            usb::devices::Recipient::Endpoint => Recipient::Endpoint,
            usb::devices::Recipient::Device => Recipient::Device,
        },
        request: setup.request,
        value: setup.value,
        index: setup.index,
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn usb_fault_to_wit(fault: crate::usb_host::Fault) -> usb::devices::UsbError {
    use crate::usb_host::Fault;
    use usb::devices::UsbError;
    match fault {
        Fault::NotAllowed(words) => UsbError::NotAllowed(words),
        Fault::Unavailable(words) => UsbError::Unavailable(words),
        Fault::UnknownHandle => UsbError::UnknownHandle,
        Fault::NotClaimed => UsbError::NotClaimed,
        Fault::NotForApps(words) => UsbError::NotForApps(words),
        Fault::BadRequest(words) => UsbError::BadRequest(words),
        Fault::Busy(words) => UsbError::Busy(words),
        Fault::Disconnected(words) => UsbError::Disconnected(words),
        Fault::Stalled(words) => UsbError::Stalled(words),
        Fault::TimedOut(words) => UsbError::TimedOut(words),
        Fault::TooMany(words) => UsbError::TooMany(words),
        Fault::Failed(words) => UsbError::Failed(words),
    }
}

/// What a phone or a browser tab says to every `krate:usb` call.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
const USB_ON_A_COMPUTER: &str =
    "USB devices work in Krate on a computer (macOS, Windows, Linux), not here.";

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn usb_not_here<T>() -> wasmtime::Result<Result<T, usb::devices::UsbError>> {
    Ok(Err(usb::devices::UsbError::Unavailable(
        USB_ON_A_COMPUTER.to_string(),
    )))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl usb::devices::Host for Phase2Host<'_> {
    fn pick(
        &mut self,
        _title: String,
    ) -> wasmtime::Result<Result<Option<usb::devices::Device>, usb::devices::UsbError>> {
        usb_not_here()
    }

    fn claim(
        &mut self,
        _device: u64,
        _number: u8,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        usb_not_here()
    }

    fn bulk_in(
        &mut self,
        _device: u64,
        _endpoint: u8,
        _max: u32,
        _timeout_ms: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, usb::devices::UsbError>> {
        usb_not_here()
    }

    fn bulk_out(
        &mut self,
        _device: u64,
        _endpoint: u8,
        _bytes: Vec<u8>,
        _timeout_ms: u32,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        usb_not_here()
    }

    fn interrupt_in(
        &mut self,
        _device: u64,
        _endpoint: u8,
        _max: u32,
        _timeout_ms: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, usb::devices::UsbError>> {
        usb_not_here()
    }

    fn interrupt_out(
        &mut self,
        _device: u64,
        _endpoint: u8,
        _bytes: Vec<u8>,
        _timeout_ms: u32,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        usb_not_here()
    }

    fn control_in(
        &mut self,
        _device: u64,
        _setup: usb::devices::ControlSetup,
        _length: u16,
        _timeout_ms: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, usb::devices::UsbError>> {
        usb_not_here()
    }

    fn control_out(
        &mut self,
        _device: u64,
        _setup: usb::devices::ControlSetup,
        _data: Vec<u8>,
        _timeout_ms: u32,
    ) -> wasmtime::Result<Result<(), usb::devices::UsbError>> {
        usb_not_here()
    }

    fn close(&mut self, _device: u64) -> wasmtime::Result<()> {
        Ok(())
    }
}

/// Printers the person picks (`krate:print`, IC-986).
///
/// Every call is admitted here -- the manifest declares `device.printer`,
/// the person allowed it, the organisation allows printing -- before
/// `printer_host` shows a list or sends a job. The app holds handles only;
/// no call takes a printer's name.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
impl print::printers::Host for Phase2Host<'_> {
    fn remembered(
        &mut self,
    ) -> wasmtime::Result<Result<Option<print::printers::Printer>, print::printers::PrintError>>
    {
        if let Err(err) = self.admit_printer() {
            return Ok(Err(err));
        }
        Ok(self
            .printers
            .remembered()
            .map(|found| found.map(|(handle, name)| print::printers::Printer { handle, name }))
            .map_err(print_fault_to_wit))
    }

    fn pick(
        &mut self,
        title: String,
    ) -> wasmtime::Result<Result<Option<print::printers::Printer>, print::printers::PrintError>>
    {
        if let Err(err) = self.admit_printer() {
            return Ok(Err(err));
        }
        let nobody = self.nobody_to_ask.get();
        Ok(self
            .printers
            .pick(&title, nobody)
            .map(|found| found.map(|(handle, name)| print::printers::Printer { handle, name }))
            .map_err(print_fault_to_wit))
    }

    fn print_document(
        &mut self,
        printer: u64,
        document: print::printers::Document,
    ) -> wasmtime::Result<Result<print::printers::PrintOutcome, print::printers::PrintError>> {
        if let Err(err) = self.admit_printer() {
            return Ok(Err(err));
        }
        use crate::printer_host::{Job, JobKind, Paper};
        use print::printers::{DocumentFormat, PaperSize};
        let job = Job {
            kind: match document.format {
                DocumentFormat::Pdf => JobKind::Pdf,
                DocumentFormat::Png => JobKind::Png,
            },
            bytes: document.bytes,
            copies: document.copies,
            paper: match document.paper {
                PaperSize::PrinterDefault => Paper::PrinterDefault,
                PaperSize::A4 => Paper::A4,
                PaperSize::A5 => Paper::A5,
                PaperSize::A6 => Paper::A6,
                PaperSize::Letter => Paper::Letter,
                PaperSize::Legal => Paper::Legal,
                PaperSize::Custom(mm) => Paper::Custom {
                    width_mm: mm.width,
                    height_mm: mm.height,
                },
            },
            title: document.title,
        };
        Ok(self
            .printers
            .print(printer, job, &self.app_name)
            .map(print_outcome_to_wit)
            .map_err(print_fault_to_wit))
    }

    fn print_raw(
        &mut self,
        printer: u64,
        bytes: Vec<u8>,
        copies: u32,
        title: String,
    ) -> wasmtime::Result<Result<print::printers::PrintOutcome, print::printers::PrintError>> {
        if let Err(err) = self.admit_printer() {
            return Ok(Err(err));
        }
        let job = crate::printer_host::Job {
            kind: crate::printer_host::JobKind::Raw,
            bytes,
            copies,
            paper: crate::printer_host::Paper::PrinterDefault,
            title,
        };
        Ok(self
            .printers
            .print(printer, job, &self.app_name)
            .map(print_outcome_to_wit)
            .map_err(print_fault_to_wit))
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn print_fault_to_wit(fault: crate::printer_host::Fault) -> print::printers::PrintError {
    use crate::printer_host::Fault;
    use print::printers::PrintError;
    match fault {
        Fault::Unavailable(words) => PrintError::Unavailable(words),
        Fault::UnknownHandle => PrintError::UnknownHandle,
        Fault::BadJob(words) => PrintError::BadJob(words),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn print_outcome_to_wit(outcome: crate::printer_host::Outcome) -> print::printers::PrintOutcome {
    use crate::printer_host::Outcome;
    use print::printers::PrintOutcome;
    match outcome {
        Outcome::Queued(words) => PrintOutcome::Queued(words),
        Outcome::Failed(words) => PrintOutcome::Failed(words),
        Outcome::Gone(words) => PrintOutcome::Gone(words),
    }
}

/// What a phone or a browser tab says to every `krate:print` call.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
const PRINT_ON_A_COMPUTER: &str =
    "Printing to a printer you pick works in Krate on a computer (macOS, Windows, Linux), not here.";

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn print_not_here() -> print::printers::PrintError {
    print::printers::PrintError::Unavailable(PRINT_ON_A_COMPUTER.to_string())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl print::printers::Host for Phase2Host<'_> {
    fn remembered(
        &mut self,
    ) -> wasmtime::Result<Result<Option<print::printers::Printer>, print::printers::PrintError>>
    {
        Ok(Err(print_not_here()))
    }

    fn pick(
        &mut self,
        _title: String,
    ) -> wasmtime::Result<Result<Option<print::printers::Printer>, print::printers::PrintError>>
    {
        Ok(Err(print_not_here()))
    }

    fn print_document(
        &mut self,
        _printer: u64,
        _document: print::printers::Document,
    ) -> wasmtime::Result<Result<print::printers::PrintOutcome, print::printers::PrintError>> {
        Ok(Err(print_not_here()))
    }

    fn print_raw(
        &mut self,
        _printer: u64,
        _bytes: Vec<u8>,
        _copies: u32,
        _title: String,
    ) -> wasmtime::Result<Result<print::printers::PrintOutcome, print::printers::PrintError>> {
        Ok(Err(print_not_here()))
    }
}

impl random::bytes::Host for Phase2Host<'_> {
    fn get(&mut self, count: u32) -> wasmtime::Result<Result<Vec<u8>, random::bytes::RandomError>> {
        if !self.random_granted {
            return Ok(Err(random::bytes::RandomError::Denied));
        }
        Ok(crate::random_host::bytes(count).map_err(random_error_to_wit))
    }

    fn next_u64(&mut self) -> wasmtime::Result<Result<u64, random::bytes::RandomError>> {
        if !self.random_granted {
            return Ok(Err(random::bytes::RandomError::Denied));
        }
        Ok(crate::random_host::next_u64().map_err(random_error_to_wit))
    }

    fn below(&mut self, bound: u64) -> wasmtime::Result<Result<u64, random::bytes::RandomError>> {
        if !self.random_granted {
            return Ok(Err(random::bytes::RandomError::Denied));
        }
        Ok(match crate::random_host::below(bound) {
            Ok(Some(value)) => Ok(value),
            // A bound of zero names an empty range, so there is no value to
            // return. Reported as such rather than silently as zero, which is
            // indistinguishable from a legitimate draw.
            Ok(None) => Err(random::bytes::RandomError::EmptyRange),
            Err(err) => Err(random_error_to_wit(err)),
        })
    }
}

fn random_error_to_wit(err: crate::random_host::RandomError) -> random::bytes::RandomError {
    use crate::random_host::RandomError;
    match err {
        RandomError::Denied => random::bytes::RandomError::Denied,
        RandomError::TooLarge => random::bytes::RandomError::TooLarge,
        RandomError::Unavailable(why) => random::bytes::RandomError::Unavailable(why),
    }
}

impl store::sql::Host for Phase2Host<'_> {
    fn query(
        &mut self,
        statement: String,
        params: Vec<store::sql::Value>,
    ) -> wasmtime::Result<Result<store::sql::QueryResult, store::sql::SqlError>> {
        let Some(db) = self.database.as_mut() else {
            return Ok(Err(store::sql::SqlError::Denied));
        };
        let params: Vec<_> = params.into_iter().map(value_from_wit).collect();
        Ok(db
            .query(&statement, &params)
            .map(|result| store::sql::QueryResult {
                columns: result.columns,
                rows: result
                    .rows
                    .into_iter()
                    .map(|values| store::sql::Row {
                        values: values.into_iter().map(value_to_wit).collect(),
                    })
                    .collect(),
            })
            .map_err(sql_error_to_wit))
    }

    fn execute(
        &mut self,
        statement: String,
        params: Vec<store::sql::Value>,
    ) -> wasmtime::Result<Result<u64, store::sql::SqlError>> {
        let Some(db) = self.database.as_mut() else {
            return Ok(Err(store::sql::SqlError::Denied));
        };
        let params: Vec<_> = params.into_iter().map(value_from_wit).collect();
        let done = db.execute(&statement, &params).map_err(sql_error_to_wit);
        if done.is_ok() {
            self.database_written();
        }
        Ok(done)
    }

    fn transaction(
        &mut self,
        statements: Vec<String>,
    ) -> wasmtime::Result<Result<(), store::sql::SqlError>> {
        let Some(db) = self.database.as_mut() else {
            return Ok(Err(store::sql::SqlError::Denied));
        };
        let done = db.transaction(&statements).map_err(sql_error_to_wit);
        if done.is_ok() {
            self.database_written();
        }
        Ok(done)
    }
}

impl store::secret::Host for Phase2Host<'_> {
    fn get(
        &mut self,
        name: String,
    ) -> wasmtime::Result<Result<Option<Vec<u8>>, store::secret::SecretError>> {
        Ok(match self.secrets.as_ref() {
            Some(secrets) => secrets.get(&name).map_err(secret_error_to_wit),
            None => Err(store::secret::SecretError::Denied),
        })
    }

    fn set(
        &mut self,
        name: String,
        secret: Vec<u8>,
    ) -> wasmtime::Result<Result<(), store::secret::SecretError>> {
        Ok(match self.secrets.as_mut() {
            Some(secrets) => secrets.set(&name, secret).map_err(secret_error_to_wit),
            None => Err(store::secret::SecretError::Denied),
        })
    }

    fn delete(&mut self, name: String) -> wasmtime::Result<Result<(), store::secret::SecretError>> {
        Ok(match self.secrets.as_mut() {
            Some(secrets) => secrets.delete(&name).map_err(secret_error_to_wit),
            None => Err(store::secret::SecretError::Denied),
        })
    }

    fn names(&mut self) -> wasmtime::Result<Result<Vec<String>, store::secret::SecretError>> {
        Ok(match self.secrets.as_ref() {
            Some(secrets) => secrets.names().map_err(secret_error_to_wit),
            None => Err(store::secret::SecretError::Denied),
        })
    }
}

impl store::shared::Host for Phase2Host<'_> {
    fn code(&mut self) -> wasmtime::Result<Result<Option<String>, store::shared::SharedError>> {
        Ok(match self.shared.as_ref() {
            Some(shared) => Ok(shared.code()),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn create(&mut self) -> wasmtime::Result<Result<String, store::shared::SharedError>> {
        Ok(match self.shared.as_mut() {
            Some(shared) => shared.create().map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn join(&mut self, code: String) -> wasmtime::Result<Result<(), store::shared::SharedError>> {
        Ok(match self.shared.as_mut() {
            Some(shared) => shared.join(&code).map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn leave(&mut self) -> wasmtime::Result<Result<(), store::shared::SharedError>> {
        Ok(match self.shared.as_mut() {
            Some(shared) => shared.leave().map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn get(
        &mut self,
        key: String,
    ) -> wasmtime::Result<Result<Option<Vec<u8>>, store::shared::SharedError>> {
        Ok(match self.shared.as_ref() {
            Some(shared) => shared.get(&key).map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn set(
        &mut self,
        key: String,
        value: Vec<u8>,
    ) -> wasmtime::Result<Result<(), store::shared::SharedError>> {
        Ok(match self.shared.as_mut() {
            Some(shared) => shared.set(&key, value).map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn delete(&mut self, key: String) -> wasmtime::Result<Result<(), store::shared::SharedError>> {
        Ok(match self.shared.as_mut() {
            Some(shared) => shared.delete(&key).map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn keys(&mut self) -> wasmtime::Result<Result<Vec<String>, store::shared::SharedError>> {
        Ok(match self.shared.as_ref() {
            Some(shared) => Ok(shared.keys()),
            None => Err(store::shared::SharedError::Denied),
        })
    }

    fn sync(&mut self) -> wasmtime::Result<Result<bool, store::shared::SharedError>> {
        Ok(match self.shared.as_mut() {
            Some(shared) => shared.sync().map_err(shared_error_to_wit),
            None => Err(store::shared::SharedError::Denied),
        })
    }
}

fn group_error_to_wit(error: crate::store_host::StoreError) -> store::group::GroupError {
    use crate::store_host::StoreError;
    match error {
        // A group is opened only when the caller decided it may be, so a
        // refusal from the store itself means the grant was withdrawn.
        StoreError::Denied => store::group::GroupError::Denied,
        StoreError::InvalidKey => store::group::GroupError::InvalidKey,
        StoreError::TooLarge => store::group::GroupError::TooLarge,
        StoreError::Io(message) => store::group::GroupError::Io(message),
    }
}

impl store::group::Host for Phase2Host<'_> {
    fn get(
        &mut self,
        group: String,
        key: String,
    ) -> wasmtime::Result<Result<Option<Vec<u8>>, store::group::GroupError>> {
        Ok(self
            .group_store(&group)
            .and_then(|store| store.get(&key).map_err(group_error_to_wit)))
    }

    fn set(
        &mut self,
        group: String,
        key: String,
        value: Vec<u8>,
    ) -> wasmtime::Result<Result<(), store::group::GroupError>> {
        Ok(self
            .group_store(&group)
            .and_then(|mut store| store.set(&key, value).map_err(group_error_to_wit)))
    }

    fn delete(
        &mut self,
        group: String,
        key: String,
    ) -> wasmtime::Result<Result<(), store::group::GroupError>> {
        Ok(self
            .group_store(&group)
            .and_then(|mut store| store.delete(&key).map_err(group_error_to_wit)))
    }

    fn keys(
        &mut self,
        group: String,
    ) -> wasmtime::Result<Result<Vec<String>, store::group::GroupError>> {
        Ok(self
            .group_store(&group)
            .and_then(|store| store.keys().map_err(group_error_to_wit)))
    }
}

fn org_error_to_wit(error: crate::org_store::OrgError) -> store::org::OrgError {
    use crate::org_store::OrgError;
    match error {
        OrgError::Denied => store::org::OrgError::Denied,
        OrgError::NotAnOrgApp => store::org::OrgError::NotAnOrgApp,
        OrgError::Invalid(words) => store::org::OrgError::Invalid(words),
        OrgError::TooLarge => store::org::OrgError::TooLarge,
        OrgError::OverQuota => store::org::OrgError::OverQuota,
        OrgError::Refused { reason, message } => {
            store::org::OrgError::Refused(store::org::Refusal { reason, message })
        }
        OrgError::Unsupported => store::org::OrgError::Unsupported,
        OrgError::Io(words) => store::org::OrgError::Io(words),
    }
}

fn org_value_from_wit(value: store::org::Value) -> crate::org_merge::Value {
    use crate::org_merge::Value;
    match value {
        store::org::Value::Null => Value::Null,
        store::org::Value::Text(text) => Value::Text(text),
        store::org::Value::Number(n) => Value::Number(n),
        store::org::Value::Boolean(b) => Value::Boolean(b),
        store::org::Value::Bytes(bytes) => Value::Bytes(bytes),
    }
}

fn org_value_to_wit(value: crate::org_merge::Value) -> store::org::Value {
    use crate::org_merge::Value;
    match value {
        Value::Null => store::org::Value::Null,
        Value::Text(text) => store::org::Value::Text(text),
        Value::Number(n) => store::org::Value::Number(n),
        Value::Boolean(b) => store::org::Value::Boolean(b),
        Value::Bytes(bytes) => store::org::Value::Bytes(bytes),
    }
}

fn org_entry_to_wit(entry: crate::org_store::Entry) -> store::org::Entry {
    store::org::Entry {
        id: entry.id,
        fields: entry
            .fields
            .into_iter()
            .map(|(name, value)| (name, org_value_to_wit(value)))
            .collect(),
        changed_by: entry.changed_by,
        changed_at: entry.changed_at,
    }
}

impl store::org::Host for Phase2Host<'_> {
    fn put(
        &mut self,
        collection: String,
        id: String,
        fields: Vec<(String, store::org::Value)>,
    ) -> wasmtime::Result<Result<(), store::org::OrgError>> {
        let fields = fields
            .into_iter()
            .map(|(name, value)| (name, org_value_from_wit(value)))
            .collect();
        Ok(self
            .org()
            .and_then(|org| org.put(&collection, &id, fields).map_err(org_error_to_wit)))
    }

    fn get(
        &mut self,
        collection: String,
        id: String,
    ) -> wasmtime::Result<Result<Option<store::org::Entry>, store::org::OrgError>> {
        Ok(self.org().and_then(|org| {
            org.get(&collection, &id)
                .map(|entry| entry.map(org_entry_to_wit))
                .map_err(org_error_to_wit)
        }))
    }

    fn delete(
        &mut self,
        collection: String,
        id: String,
    ) -> wasmtime::Result<Result<(), store::org::OrgError>> {
        Ok(self
            .org()
            .and_then(|org| org.delete(&collection, &id).map_err(org_error_to_wit)))
    }

    fn records(
        &mut self,
        collection: String,
        since: Option<String>,
    ) -> wasmtime::Result<Result<store::org::Page, store::org::OrgError>> {
        Ok(self.org().and_then(|org| {
            org.records(&collection, since.as_deref())
                .map(|page| store::org::Page {
                    entries: page.entries.into_iter().map(org_entry_to_wit).collect(),
                    removed: page.removed,
                    next: page.next,
                    more: page.more,
                })
                .map_err(org_error_to_wit)
        }))
    }

    fn sync(&mut self) -> wasmtime::Result<Result<store::org::SyncState, store::org::OrgError>> {
        Ok(self.org().and_then(|org| {
            org.sync()
                .map(|state| store::org::SyncState {
                    online: state.online,
                    changed: state.changed,
                    pending: state.pending,
                    last_synced: state.last_synced,
                })
                .map_err(org_error_to_wit)
        }))
    }

    fn who(
        &mut self,
    ) -> wasmtime::Result<Result<Option<store::org::Member>, store::org::OrgError>> {
        Ok(self.org().and_then(|org| {
            org.who()
                .map(|member| {
                    member.map(|m| store::org::Member {
                        name: m.name,
                        role: m.role,
                        org: m.org,
                    })
                })
                .map_err(org_error_to_wit)
        }))
    }

    fn members(
        &mut self,
    ) -> wasmtime::Result<Result<Vec<store::org::Member>, store::org::OrgError>> {
        Ok(self.org().and_then(|org| {
            org.members()
                .map(|people| {
                    people
                        .into_iter()
                        .map(|m| store::org::Member {
                            name: m.name,
                            role: m.role,
                            org: m.org,
                        })
                        .collect()
                })
                .map_err(org_error_to_wit)
        }))
    }

    fn status(&mut self) -> wasmtime::Result<Result<store::org::Standing, store::org::OrgError>> {
        use crate::org_store::Link;
        Ok(self.org().and_then(|org| {
            org.status()
                .map(|status| store::org::Standing {
                    link: match status.link {
                        Link::Synced => store::org::Link::Synced,
                        Link::Syncing => store::org::Link::Syncing,
                        Link::Offline => store::org::Link::Offline,
                        Link::WaitingForKey => store::org::Link::WaitingForKey,
                    },
                    pending: status.pending,
                    reached_at: status.reached_at,
                    org: status.org,
                })
                .map_err(org_error_to_wit)
        }))
    }
}

fn shared_error_to_wit(error: crate::shared_host::SharedError) -> store::shared::SharedError {
    use crate::shared_host::SharedError;
    match error {
        SharedError::Denied => store::shared::SharedError::Denied,
        SharedError::NotJoined => store::shared::SharedError::NotJoined,
        SharedError::NoSuchShare => store::shared::SharedError::NoSuchShare,
        SharedError::InvalidName => store::shared::SharedError::InvalidName,
        SharedError::TooLarge => store::shared::SharedError::TooLarge,
        SharedError::Io(message) => store::shared::SharedError::Io(message),
        // Same reasoning as store.sql above: the guest contract does not
        // grow a variant, because every existing .krate was built against
        // it and an app that handles Io already handles this. The words
        // carry the truth.
        SharedError::Unsupported => store::shared::SharedError::Io(
            "sharing between people needs the app on your computer, which a \
             browser preview cannot do -- download it to share"
                .to_string(),
        ),
    }
}

fn secret_error_to_wit(error: crate::secret_host::SecretError) -> store::secret::SecretError {
    use crate::secret_host::SecretError;
    match error {
        SecretError::Denied => store::secret::SecretError::Denied,
        SecretError::InvalidName => store::secret::SecretError::InvalidName,
        SecretError::TooLarge => store::secret::SecretError::TooLarge,
        SecretError::Io(message) => store::secret::SecretError::Io(message),
    }
}

fn value_from_wit(value: store::sql::Value) -> crate::sql_host::SqlValue {
    use crate::sql_host::SqlValue;
    match value {
        store::sql::Value::Null => SqlValue::Null,
        store::sql::Value::Integer(n) => SqlValue::Integer(n),
        store::sql::Value::Real(n) => SqlValue::Real(n),
        store::sql::Value::Text(text) => SqlValue::Text(text),
        store::sql::Value::Blob(bytes) => SqlValue::Blob(bytes),
    }
}

fn value_to_wit(value: crate::sql_host::SqlValue) -> store::sql::Value {
    use crate::sql_host::SqlValue;
    match value {
        SqlValue::Null => store::sql::Value::Null,
        SqlValue::Integer(n) => store::sql::Value::Integer(n),
        SqlValue::Real(n) => store::sql::Value::Real(n),
        SqlValue::Text(text) => store::sql::Value::Text(text),
        SqlValue::Blob(bytes) => store::sql::Value::Blob(bytes),
    }
}

fn sql_error_to_wit(error: crate::sql_host::SqlError) -> store::sql::SqlError {
    use crate::sql_host::SqlError;
    match error {
        SqlError::Denied => store::sql::SqlError::Denied,
        SqlError::InvalidStatement(message) => store::sql::SqlError::InvalidStatement(message),
        SqlError::Forbidden(message) => store::sql::SqlError::Forbidden(message),
        SqlError::TooLarge => store::sql::SqlError::TooLarge,
        SqlError::Io(message) => store::sql::SqlError::Io(message),
        // A host with no database at all -- a browser preview. The WIT has
        // no variant for this and must not grow one: the guest contract is
        // what every existing .krate was compiled against, and an app that
        // handles Io already handles this. The words carry the truth, so
        // whoever reads them knows it is the place, not the app.
        SqlError::Unsupported => store::sql::SqlError::Io(
            "this app keeps records on your computer, which a browser preview cannot do -- \
             download it to use this part"
                .to_string(),
        ),
    }
}

fn store_error_to_wit(error: crate::store_host::StoreError) -> store::kv::StoreError {
    use crate::store_host::StoreError;
    match error {
        StoreError::Denied => store::kv::StoreError::Denied,
        StoreError::InvalidKey => store::kv::StoreError::InvalidKey,
        StoreError::TooLarge => store::kv::StoreError::TooLarge,
        StoreError::Io(message) => store::kv::StoreError::Io(message),
    }
}

pub(crate) fn bundled_resource_path(
    root: &Path,
    requested: &str,
) -> Result<PathBuf, resources::assets::ResourceError> {
    if requested.is_empty() {
        return Err(resources::assets::ResourceError::InvalidPath);
    }
    bundled_resource_path_allow_root(root, requested)
}

fn bundled_resource_path_allow_root(
    root: &Path,
    requested: &str,
) -> Result<PathBuf, resources::assets::ResourceError> {
    if requested.contains('\\') || requested.chars().any(char::is_control) {
        return Err(resources::assets::ResourceError::InvalidPath);
    }
    let requested = Path::new(requested);
    if requested.is_absolute()
        || requested
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
            && !requested.as_os_str().is_empty()
    {
        return Err(resources::assets::ResourceError::InvalidPath);
    }
    Ok(root.join(requested))
}

fn resource_io_error(error: std::io::Error) -> resources::assets::ResourceError {
    match error.kind() {
        std::io::ErrorKind::NotFound => resources::assets::ResourceError::NotFound,
        _ => resources::assets::ResourceError::Io(error.to_string()),
    }
}

impl fs::files::Host for Phase2Host<'_> {
    fn open(
        &mut self,
        path: String,
        mode: fs::types::OpenMode,
    ) -> wasmtime::Result<Result<Resource<fs::files::File>, fs::types::FsError>> {
        let mode = bridge::open_mode_from_wit(mode);
        let handle = match self.dispatcher().fs_open(&path, mode) {
            Ok(handle) => handle,
            Err(err) => return Ok(Err(bridge::fs_error_to_wit(err))),
        };

        Ok(Ok(self.resources.insert_file(handle)?))
    }

    fn open_chosen(
        &mut self,
        token: String,
        mode: fs::types::OpenMode,
    ) -> wasmtime::Result<Result<Resource<fs::files::File>, fs::types::FsError>> {
        // The token is the only way in. An app cannot name a path here, so it
        // cannot open a file it was never handed -- and a token from a previous
        // run resolves to nothing, because the store lives and dies with the
        // run that issued it.
        let Some(path) = self
            .chosen_files
            .borrow()
            .resolve(&token)
            .map(Path::to_path_buf)
        else {
            return Ok(Err(fs::types::FsError::NotFound));
        };
        let writes = !matches!(mode, fs::types::OpenMode::Read);
        let mode = bridge::open_mode_from_wit(mode);
        let handle = match self.dispatcher().fs_open_chosen(&path, mode) {
            Ok(handle) => handle,
            Err(err) => return Ok(Err(bridge::fs_error_to_wit(err))),
        };
        let file = self.resources.insert_file(handle)?;
        if writes {
            self.chosen_files
                .borrow_mut()
                .opened_for_writing(file.rep(), &path);
        }
        Ok(Ok(file))
    }

    fn stat(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<fs::types::FileStat, fs::types::FsError>> {
        Ok(self
            .dispatcher()
            .fs_stat(&path)
            .map(bridge::file_stat_to_wit)
            .map_err(bridge::fs_error_to_wit))
    }

    fn list(&mut self, path: String) -> wasmtime::Result<Result<Vec<String>, fs::types::FsError>> {
        Ok(self
            .dispatcher()
            .fs_list(&path)
            .map_err(bridge::fs_error_to_wit))
    }

    fn remove_file(&mut self, path: String) -> wasmtime::Result<Result<(), fs::types::FsError>> {
        Ok(self
            .dispatcher()
            .fs_remove_file(&path)
            .map_err(bridge::fs_error_to_wit))
    }

    fn remove_dir(&mut self, path: String) -> wasmtime::Result<Result<(), fs::types::FsError>> {
        Ok(self
            .dispatcher()
            .fs_remove_dir(&path)
            .map_err(bridge::fs_error_to_wit))
    }

    fn mkdir(&mut self, path: String) -> wasmtime::Result<Result<(), fs::types::FsError>> {
        Ok(self
            .dispatcher()
            .fs_mkdir(&path)
            .map_err(bridge::fs_error_to_wit))
    }

    fn rename(
        &mut self,
        from: String,
        to: String,
    ) -> wasmtime::Result<Result<(), fs::types::FsError>> {
        Ok(self
            .dispatcher()
            .fs_rename(&from, &to)
            .map_err(bridge::fs_error_to_wit))
    }
}

/// Watching a folder: allowed exactly where listing it is, because every
/// look is a scan through the same dispatcher check as `files.list`.
impl fs::watch::Host for Phase2Host<'_> {
    fn start(&mut self, path: String) -> wasmtime::Result<Result<u64, fs::types::FsError>> {
        if self.watches.is_full() {
            return Ok(Err(fs::types::FsError::Io(format!(
                "already watching {} folders; stop one first",
                crate::fs_watch::MAX_WATCHES
            ))));
        }
        let entries = match self
            .dispatcher()
            .fs_scan(&path, crate::fs_watch::MAX_ENTRIES)
        {
            Ok(entries) => entries,
            Err(err) => return Ok(Err(bridge::fs_error_to_wit(err))),
        };
        let host = self.dispatcher().fs_host_path(&path);
        Ok(Ok(self.watches.start(&path, entries, host.as_deref())))
    }

    fn changes(
        &mut self,
        watch_id: u64,
    ) -> wasmtime::Result<Result<Vec<fs::watch::Change>, fs::types::FsError>> {
        use crate::fs_watch::{ChangeKind, Due};
        let path = match self.watches.due(watch_id) {
            Due::Unknown => return Ok(Err(fs::types::FsError::NotFound)),
            Due::Later => return Ok(Ok(Vec::new())),
            Due::Now(path) => path.to_string(),
        };
        let entries = match self
            .dispatcher()
            .fs_scan(&path, crate::fs_watch::MAX_ENTRIES)
        {
            Ok(entries) => entries,
            // The folder itself went away: everything in it did too.
            Err(err)
                if matches!(
                    bridge::fs_error_to_wit(err.clone()),
                    fs::types::FsError::NotFound
                ) =>
            {
                Vec::new()
            }
            Err(err) => return Ok(Err(bridge::fs_error_to_wit(err))),
        };
        Ok(Ok(self
            .watches
            .apply(watch_id, entries)
            .into_iter()
            .map(|change| fs::watch::Change {
                path: change.path,
                kind: match change.kind {
                    ChangeKind::Created => fs::watch::ChangeKind::Created,
                    ChangeKind::Modified => fs::watch::ChangeKind::Modified,
                    ChangeKind::Removed => fs::watch::ChangeKind::Removed,
                },
                is_dir: change.is_dir,
            })
            .collect()))
    }

    fn stop(&mut self, watch_id: u64) -> wasmtime::Result<()> {
        self.watches.stop(watch_id);
        Ok(())
    }
}

impl fs::files::HostFile for Phase2Host<'_> {
    fn read(
        &mut self,
        self_: Resource<fs::files::File>,
        n: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, fs::types::FsError>> {
        let Some(handle) = self.resources.file(self_.rep()).cloned() else {
            return Ok(Err(missing_file_resource()));
        };

        Ok(self
            .dispatcher()
            .fs_read(&handle, n)
            .map_err(bridge::fs_error_to_wit))
    }

    fn write(
        &mut self,
        self_: Resource<fs::files::File>,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<u32, fs::types::FsError>> {
        let Some(handle) = self.resources.file(self_.rep()).cloned() else {
            return Ok(Err(missing_file_resource()));
        };

        Ok(self
            .dispatcher()
            .fs_write(&handle, &bytes)
            .map_err(bridge::fs_error_to_wit))
    }

    fn seek_set(
        &mut self,
        self_: Resource<fs::files::File>,
        pos: u64,
    ) -> wasmtime::Result<Result<u64, fs::types::FsError>> {
        let Some(handle) = self.resources.file(self_.rep()).cloned() else {
            return Ok(Err(missing_file_resource()));
        };

        Ok(self
            .dispatcher()
            .fs_seek_set(&handle, pos)
            .map_err(bridge::fs_error_to_wit))
    }

    fn seek_end(
        &mut self,
        self_: Resource<fs::files::File>,
    ) -> wasmtime::Result<Result<u64, fs::types::FsError>> {
        let Some(handle) = self.resources.file(self_.rep()).cloned() else {
            return Ok(Err(missing_file_resource()));
        };

        Ok(self
            .dispatcher()
            .fs_seek_end(&handle)
            .map_err(bridge::fs_error_to_wit))
    }

    fn stat(
        &mut self,
        self_: Resource<fs::files::File>,
    ) -> wasmtime::Result<Result<fs::types::FileStat, fs::types::FsError>> {
        let Some(handle) = self.resources.file(self_.rep()).cloned() else {
            return Ok(Err(missing_file_resource()));
        };

        Ok(self
            .dispatcher()
            .fs_stat_handle(&handle)
            .map(bridge::file_stat_to_wit)
            .map_err(bridge::fs_error_to_wit))
    }

    fn drop(&mut self, rep: Resource<fs::files::File>) -> wasmtime::Result<()> {
        if let Some(handle) = self.resources.file(rep.rep()).cloned() {
            let _ = self.dispatcher().close_file_handle(&handle);
        }
        self.resources.remove_file(rep.rep());
        self.chosen_files.borrow_mut().closed(rep.rep());
        Ok(())
    }
}

impl io::stdio::Host for Phase2Host<'_> {
    fn stdin(&mut self) -> wasmtime::Result<Resource<io::streams::InputStream>> {
        let handle = self
            .dispatcher()
            .stdin()
            .map_err(bridge::dispatch_error_to_trap)?;
        self.resources.insert_input(handle)
    }

    fn stdout(&mut self) -> wasmtime::Result<Resource<io::streams::OutputStream>> {
        let handle = self
            .dispatcher()
            .stdout()
            .map_err(bridge::dispatch_error_to_trap)?;
        self.resources.insert_output(handle)
    }

    fn stderr(&mut self) -> wasmtime::Result<Resource<io::streams::OutputStream>> {
        let handle = self
            .dispatcher()
            .stderr()
            .map_err(bridge::dispatch_error_to_trap)?;
        self.resources.insert_output(handle)
    }
}

impl io::streams::HostInputStream for Phase2Host<'_> {
    fn read(
        &mut self,
        self_: Resource<io::streams::InputStream>,
        n: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, io::types::IoError>> {
        let Some(handle) = self.resources.input(self_.rep()).cloned() else {
            return Ok(Err(missing_stream_resource()));
        };

        Ok(self
            .dispatcher()
            .read_stream(&handle, n)
            .map_err(bridge::io_error_to_wit))
    }

    fn read_to_string(
        &mut self,
        self_: Resource<io::streams::InputStream>,
    ) -> wasmtime::Result<Result<String, io::types::IoError>> {
        let Some(handle) = self.resources.input(self_.rep()).cloned() else {
            return Ok(Err(missing_stream_resource()));
        };

        Ok(self
            .dispatcher()
            .read_stream_to_string(&handle)
            .map_err(bridge::io_error_to_wit))
    }

    fn drop(&mut self, rep: Resource<io::streams::InputStream>) -> wasmtime::Result<()> {
        if let Some(handle) = self.resources.input(rep.rep()).cloned() {
            let _ = self.dispatcher().close_stream_handle(&handle);
        }
        self.resources.remove_input(rep.rep());
        Ok(())
    }
}

impl io::streams::HostOutputStream for Phase2Host<'_> {
    fn write(
        &mut self,
        self_: Resource<io::streams::OutputStream>,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<u32, io::types::IoError>> {
        let Some(handle) = self.resources.output(self_.rep()).cloned() else {
            return Ok(Err(missing_stream_resource()));
        };

        Ok(self
            .dispatcher()
            .write_stream(&handle, &bytes)
            .map_err(bridge::io_error_to_wit))
    }

    fn write_all(
        &mut self,
        self_: Resource<io::streams::OutputStream>,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), io::types::IoError>> {
        let Some(handle) = self.resources.output(self_.rep()).cloned() else {
            return Ok(Err(missing_stream_resource()));
        };

        Ok(self
            .dispatcher()
            .write_all_stream(&handle, &bytes)
            .map_err(bridge::io_error_to_wit))
    }

    fn flush(
        &mut self,
        self_: Resource<io::streams::OutputStream>,
    ) -> wasmtime::Result<Result<(), io::types::IoError>> {
        let Some(handle) = self.resources.output(self_.rep()).cloned() else {
            return Ok(Err(missing_stream_resource()));
        };

        Ok(self
            .dispatcher()
            .flush_stream(&handle)
            .map_err(bridge::io_error_to_wit))
    }

    fn drop(&mut self, rep: Resource<io::streams::OutputStream>) -> wasmtime::Result<()> {
        if let Some(handle) = self.resources.output(rep.rep()).cloned() {
            let _ = self.dispatcher().close_stream_handle(&handle);
        }
        self.resources.remove_output(rep.rep());
        Ok(())
    }
}

impl io::log::Host for Phase2Host<'_> {
    fn emit(
        &mut self,
        level: io::types::LogLevel,
        message: String,
        _fields: Vec<io::log::Field>,
    ) -> wasmtime::Result<()> {
        self.dispatcher()
            .log(bridge::log_level_to_str(level), &message)
            .map_err(bridge::dispatch_error_to_trap)
    }
}

/// "Get https://x" as "GET https://x": the method as HTTP spells it.
trait UppercaseMethod {
    fn to_uppercase_method(self) -> String;
}

impl UppercaseMethod for String {
    fn to_uppercase_method(self) -> String {
        match self.split_once(' ') {
            Some((method, url)) => format!("{} {url}", method.to_uppercase()),
            None => self,
        }
    }
}

impl net::http_client::Host for Phase2Host<'_> {
    fn get(&mut self, url: String) -> wasmtime::Result<Result<Vec<u8>, net::types::NetError>> {
        let what = format!("GET {url}");
        let req = crate::uapi_dispatch::HttpRequest {
            method: crate::uapi_dispatch::HttpMethod::Get,
            url,
            headers: Vec::new(),
            body: Vec::new(),
            timeout_millis: self.default_http_timeout_millis,
        };
        let result = self.dispatcher().net_fetch(req);
        self.note_sent(what, &result);
        Ok(result
            .map(|response| response.body)
            .map_err(bridge::net_error_to_wit))
    }

    fn fetch(
        &mut self,
        req: net::types::Request,
    ) -> wasmtime::Result<Result<net::types::Response, net::types::NetError>> {
        let req = bridge::request_from_wit(req);
        if let Some(words) = self.checking.request(&req) {
            return Ok(Err(net::types::NetError::Other(words)));
        }
        let what = format!("{:?} {}", req.method, req.url).to_uppercase_method();
        let result = self.dispatcher().net_fetch(req);
        self.note_sent(what, &result);
        Ok(result
            .map(bridge::response_to_wit)
            .map_err(bridge::net_error_to_wit))
    }

    fn begin(
        &mut self,
        req: net::types::Request,
    ) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        // The grant is checked here, before any worker exists, so a handle is
        // only ever issued for a host the person allowed.
        let req = bridge::request_from_wit(req);
        if let Some(words) = self.checking.request(&req) {
            return Ok(Err(net::types::NetError::Other(words)));
        }
        let what = format!("{:?} {}", req.method, req.url).to_uppercase_method();
        let job = match self.dispatcher().net_fetch_job(req) {
            Ok(Some(job)) => {
                self.net_log.borrow_mut().push(what);
                job
            }
            // The grant passed but this adapter has no off-thread path. Say so
            // rather than falling back to a blocking fetch, which would freeze
            // the app -- the exact thing this call exists to avoid.
            Ok(None) => {
                return Ok(Err(net::types::NetError::Other(
                    "this host cannot run a request in the background".to_string(),
                )))
            }
            Err(err) => return Ok(Err(bridge::net_error_to_wit(err))),
        };
        // A refusal here is an ordinary answer, not a failure of the runtime:
        // too many requests are already in the air. Reporting it lets the app
        // wait and retry, where the alternative was the host running out of
        // OS threads and panicking (K-137).
        Ok(match self.async_fetches.begin(job) {
            Ok(handle) => Ok(handle),
            Err(err) => Err(bridge::net_error_to_wit(err.into())),
        })
    }

    fn poll(&mut self, handle: u64) -> wasmtime::Result<net::types::FetchStatus> {
        use crate::async_fetch::FetchStatus;
        Ok(match self.async_fetches.poll(handle) {
            FetchStatus::Pending => net::types::FetchStatus::Pending,
            FetchStatus::Ready(response) => {
                net::types::FetchStatus::Ready(bridge::response_to_wit(response))
            }
            FetchStatus::Failed(err) => {
                net::types::FetchStatus::Failed(bridge::net_error_to_wit(err.into()))
            }
            FetchStatus::UnknownHandle => net::types::FetchStatus::UnknownHandle,
        })
    }

    fn cancel(&mut self, handle: u64) -> wasmtime::Result<()> {
        self.async_fetches.cancel(handle);
        Ok(())
    }
}

impl net::ws::Host for Phase2Host<'_> {
    fn open(&mut self, url: String) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        // The grant is checked here, before any worker exists, exactly as
        // for a fetch: same wall, same wording, same refusal shape.
        if let Err(err) = self.dispatcher().check_ws_url(&url) {
            return Ok(Err(bridge::net_error_to_wit(err)));
        }
        self.net_log.borrow_mut().push(format!("WS {url}"));
        let opened = self.async_ws.open(url.clone());
        if let Ok(ws) = opened {
            self.checking.opened_ws(ws, &url);
        }
        Ok(opened.map_err(net::types::NetError::Other))
    }

    fn send(
        &mut self,
        handle: u64,
        message: net::ws::WsMessage,
    ) -> wasmtime::Result<Result<(), net::types::NetError>> {
        if let Some(words) = self.checking.ws(handle) {
            return Ok(Err(net::types::NetError::Other(words)));
        }
        let message = match message {
            net::ws::WsMessage::Text(text) => crate::async_ws::WsMessage::Text(text),
            net::ws::WsMessage::Binary(bytes) => crate::async_ws::WsMessage::Binary(bytes),
        };
        Ok(self
            .async_ws
            .send(handle, message)
            .map_err(net::types::NetError::Other))
    }

    fn poll(&mut self, handle: u64) -> wasmtime::Result<net::ws::WsEvent> {
        use crate::async_ws::{WsEvent, WsMessage};
        Ok(match self.async_ws.poll(handle) {
            WsEvent::Pending => net::ws::WsEvent::Pending,
            WsEvent::Opened => net::ws::WsEvent::Opened,
            WsEvent::Message(WsMessage::Text(text)) => {
                net::ws::WsEvent::Message(net::ws::WsMessage::Text(text))
            }
            WsEvent::Message(WsMessage::Binary(bytes)) => {
                net::ws::WsEvent::Message(net::ws::WsMessage::Binary(bytes))
            }
            WsEvent::Closed => net::ws::WsEvent::Closed,
            WsEvent::Failed(reason) => net::ws::WsEvent::Failed(reason),
            WsEvent::UnknownHandle => net::ws::WsEvent::UnknownHandle,
        })
    }

    fn close(&mut self, handle: u64) -> wasmtime::Result<()> {
        self.async_ws.close(handle);
        Ok(())
    }
}

/// Raw sockets (IC-935). Every connect and every datagram's destination is
/// judged against `net.connect` here, on the calling thread, before the
/// socket table is reached.
#[cfg(not(target_arch = "wasm32"))]
impl net::sockets::Host for Phase2Host<'_> {
    fn lookup(&mut self, host: String) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        if let Err(err) = self.dispatcher().check_lookup(&host) {
            return Ok(Err(bridge::net_error_to_wit(err)));
        }
        Ok(self
            .async_sockets
            .lookup(host)
            .map_err(net::types::NetError::Other))
    }

    fn poll_lookup(&mut self, handle: u64) -> wasmtime::Result<net::sockets::LookupStatus> {
        use crate::async_sockets::LookupStatus as S;
        Ok(match self.async_sockets.lookup_status(handle) {
            S::Pending => net::sockets::LookupStatus::Pending,
            S::Ready(ips) => net::sockets::LookupStatus::Ready(ips),
            S::Failed(why) => {
                net::sockets::LookupStatus::Failed(net::types::NetError::DnsFailure(why))
            }
            S::UnknownHandle => net::sockets::LookupStatus::UnknownHandle,
        })
    }

    fn tcp_connect(
        &mut self,
        host: String,
        port: u16,
    ) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        let names = self.async_sockets.names_for(&host);
        if let Err(err) = self.dispatcher().check_socket(&host, port, &names) {
            return Ok(Err(bridge::net_error_to_wit(err)));
        }
        let opened = self.async_sockets.tcp_connect(host.clone(), port);
        if let Ok(line) = opened {
            self.checking.connected(line, &host, port);
        }
        Ok(opened.map_err(net::types::NetError::Other))
    }

    fn tcp_status(&mut self, handle: u64) -> wasmtime::Result<net::sockets::ConnectStatus> {
        use crate::async_sockets::ConnectStatus as S;
        Ok(match self.async_sockets.tcp_status(handle) {
            S::Pending => net::sockets::ConnectStatus::Pending,
            S::Connected(peer) => net::sockets::ConnectStatus::Connected(peer),
            S::Failed(why) => {
                net::sockets::ConnectStatus::Failed(net::types::NetError::ConnectFailure(why))
            }
            S::UnknownHandle => net::sockets::ConnectStatus::UnknownHandle,
        })
    }

    fn tcp_write(
        &mut self,
        handle: u64,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<u32, net::types::NetError>> {
        if self.checking.is_on() && !crate::checking::reads_registers(&bytes) {
            let to = self.checking.goes_to(handle);
            if let Some(held) = to.and_then(|(host, port)| self.held_from(host, port)) {
                return Ok(Err(held));
            }
        }
        Ok(self
            .async_sockets
            .tcp_write(handle, &bytes)
            .map_err(net::types::NetError::ConnectFailure))
    }

    fn tcp_read(
        &mut self,
        handle: u64,
        max_bytes: u32,
    ) -> wasmtime::Result<net::sockets::ReadResult> {
        use crate::async_sockets::ReadResult as R;
        Ok(match self.async_sockets.tcp_read(handle, max_bytes) {
            R::Data(data) => net::sockets::ReadResult::Data(data),
            R::Pending => net::sockets::ReadResult::Pending,
            R::Closed => net::sockets::ReadResult::Closed,
            R::Failed(why) => {
                net::sockets::ReadResult::Failed(net::types::NetError::ConnectFailure(why))
            }
        })
    }

    fn udp_bind(&mut self, ipv6: bool) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        Ok(self
            .async_sockets
            .udp_bind(ipv6)
            .map_err(net::types::NetError::Other))
    }

    fn udp_local_port(
        &mut self,
        handle: u64,
    ) -> wasmtime::Result<Result<u16, net::types::NetError>> {
        Ok(self
            .async_sockets
            .udp_local_port(handle)
            .map_err(net::types::NetError::Other))
    }

    fn udp_send(
        &mut self,
        handle: u64,
        host: String,
        port: u16,
        data: Vec<u8>,
    ) -> wasmtime::Result<Result<(), net::types::NetError>> {
        let names = self.async_sockets.names_for(&host);
        if let Err(err) = self.dispatcher().check_socket(&host, port, &names) {
            return Ok(Err(bridge::net_error_to_wit(err)));
        }
        if let Some(held) = self.held_from(&host, port) {
            return Ok(Err(held));
        }
        Ok(self
            .async_sockets
            .udp_send(handle, &host, port, &data)
            .map_err(net::types::NetError::Other))
    }

    fn udp_receive(&mut self, handle: u64) -> wasmtime::Result<Option<net::sockets::Datagram>> {
        Ok(self
            .async_sockets
            .udp_receive(handle)
            .map(|d| net::sockets::Datagram {
                host: d.host,
                port: d.port,
                data: d.data,
            }))
    }

    fn tcp_listen(
        &mut self,
        port: u16,
        scope: net::sockets::ListenScope,
    ) -> wasmtime::Result<Result<u64, net::sockets::ListenError>> {
        if !LISTENS_HERE {
            return Ok(Err(no_listening_here()));
        }
        if let Err(err) = self.admit_listen(port, scope) {
            return Ok(Err(err));
        }
        let this_computer = matches!(scope, net::sockets::ListenScope::ThisComputer);
        Ok(self
            .async_sockets
            .tcp_listen(port, this_computer)
            .map_err(listen_fault_to_wit))
    }

    fn tcp_accept(
        &mut self,
        listener: u64,
    ) -> wasmtime::Result<Result<Option<u64>, net::sockets::ListenError>> {
        if !LISTENS_HERE {
            return Ok(Err(no_listening_here()));
        }
        Ok(self
            .async_sockets
            .tcp_accept(listener)
            .map_err(listen_fault_to_wit))
    }

    fn tcp_local_port(
        &mut self,
        handle: u64,
    ) -> wasmtime::Result<Result<u16, net::sockets::ListenError>> {
        Ok(self
            .async_sockets
            .tcp_local_port(handle)
            .map_err(listen_fault_to_wit))
    }

    fn tcp_addresses(
        &mut self,
        listener: u64,
    ) -> wasmtime::Result<Result<Vec<net::sockets::ListenAddress>, net::sockets::ListenError>> {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        {
            use crate::serve_discovery as found;
            let port = match self.network_listener(listener) {
                Ok(port) => port,
                Err(err) => return Ok(Err(err)),
            };
            Ok(Ok(found::local_network_addresses()
                .into_iter()
                .map(|ip| net::sockets::ListenAddress {
                    ip: ip.to_string(),
                    port,
                    url: found::url(&ip.to_string(), port),
                })
                .collect()))
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = listener;
            Ok(Err(no_listening_here()))
        }
    }

    fn tcp_announce(
        &mut self,
        listener: u64,
        service_type: String,
    ) -> wasmtime::Result<Result<net::sockets::Announcement, net::sockets::ListenError>> {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        {
            use crate::serve_discovery as found;
            use net::sockets::ListenError;
            let port = match self.network_listener(listener) {
                Ok(port) => port,
                Err(err) => return Ok(Err(err)),
            };
            let service_type = match found::service_type(&service_type) {
                Ok(ty) => ty,
                Err(words) => return Ok(Err(ListenError::Failed(words))),
            };
            let ips = found::local_network_addresses();
            if ips.is_empty() {
                return Ok(Err(ListenError::Failed(
                    "this computer is not on a local network right now, so no device could find \
                     the app: connect it to Wi-Fi or a network cable, then announce again"
                        .to_string(),
                )));
            }
            let announced = found::Announcement {
                name: found::instance_name(&self.app_name),
                host: format!("{}.local", found::host_label(&self.app_name)),
                service_type,
                port,
                ips,
            };
            if let Err(why) = self.discovery.announce(listener, &announced) {
                return Ok(Err(ListenError::Failed(format!(
                    "could not announce the app on your network: {why}"
                ))));
            }
            Ok(Ok(net::sockets::Announcement {
                url: found::url(&announced.host, port),
                name: announced.name,
                host: announced.host,
            }))
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = (listener, service_type);
            Ok(Err(no_listening_here()))
        }
    }

    fn close(&mut self, handle: u64) -> wasmtime::Result<()> {
        self.async_sockets.close(handle);
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        self.discovery.withdraw(handle);
        Ok(())
    }
}

/// Listening is for Krate on a computer (IC-987): a phone answers every
/// listen in words, as a tab does.
#[cfg(not(target_arch = "wasm32"))]
const LISTENS_HERE: bool = cfg!(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows"
));

#[cfg(not(target_arch = "wasm32"))]
fn listen_fault_to_wit(fault: crate::async_sockets::ListenFault) -> net::sockets::ListenError {
    use crate::async_sockets::ListenFault;
    use net::sockets::ListenError;
    match fault {
        ListenFault::InUse(why) => ListenError::InUse(why),
        ListenFault::BadPort(why) => ListenError::BadPort(why),
        ListenFault::TooMany(why) => ListenError::TooMany(why),
        ListenFault::UnknownHandle => ListenError::UnknownHandle,
        ListenFault::Failed(why) => ListenError::Failed(why),
    }
}

/// Where listening is not possible: a browser tab or a phone (IC-987).
fn no_listening_here() -> net::sockets::ListenError {
    net::sockets::ListenError::Unavailable(
        "other devices can open an app only in Krate on a computer (macOS, Windows or Linux), \
         not in a browser tab or on a phone"
            .to_string(),
    )
}

/// A browser tab has no raw sockets; every call says so.
#[cfg(target_arch = "wasm32")]
impl net::sockets::Host for Phase2Host<'_> {
    fn lookup(&mut self, _host: String) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        Ok(Err(no_sockets_here()))
    }
    fn poll_lookup(&mut self, _handle: u64) -> wasmtime::Result<net::sockets::LookupStatus> {
        Ok(net::sockets::LookupStatus::UnknownHandle)
    }
    fn tcp_connect(
        &mut self,
        _host: String,
        _port: u16,
    ) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        Ok(Err(no_sockets_here()))
    }
    fn tcp_status(&mut self, _handle: u64) -> wasmtime::Result<net::sockets::ConnectStatus> {
        Ok(net::sockets::ConnectStatus::UnknownHandle)
    }
    fn tcp_write(
        &mut self,
        _handle: u64,
        _bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<u32, net::types::NetError>> {
        Ok(Err(no_sockets_here()))
    }
    fn tcp_read(
        &mut self,
        _handle: u64,
        _max_bytes: u32,
    ) -> wasmtime::Result<net::sockets::ReadResult> {
        Ok(net::sockets::ReadResult::Failed(no_sockets_here()))
    }
    fn udp_bind(&mut self, _ipv6: bool) -> wasmtime::Result<Result<u64, net::types::NetError>> {
        Ok(Err(no_sockets_here()))
    }
    fn udp_local_port(
        &mut self,
        _handle: u64,
    ) -> wasmtime::Result<Result<u16, net::types::NetError>> {
        Ok(Err(no_sockets_here()))
    }
    fn udp_send(
        &mut self,
        _handle: u64,
        _host: String,
        _port: u16,
        _data: Vec<u8>,
    ) -> wasmtime::Result<Result<(), net::types::NetError>> {
        Ok(Err(no_sockets_here()))
    }
    fn udp_receive(&mut self, _handle: u64) -> wasmtime::Result<Option<net::sockets::Datagram>> {
        Ok(None)
    }
    fn tcp_listen(
        &mut self,
        _port: u16,
        _scope: net::sockets::ListenScope,
    ) -> wasmtime::Result<Result<u64, net::sockets::ListenError>> {
        Ok(Err(no_listening_here()))
    }
    fn tcp_accept(
        &mut self,
        _listener: u64,
    ) -> wasmtime::Result<Result<Option<u64>, net::sockets::ListenError>> {
        Ok(Err(no_listening_here()))
    }
    fn tcp_local_port(
        &mut self,
        _handle: u64,
    ) -> wasmtime::Result<Result<u16, net::sockets::ListenError>> {
        Ok(Err(no_listening_here()))
    }
    fn tcp_addresses(
        &mut self,
        _listener: u64,
    ) -> wasmtime::Result<Result<Vec<net::sockets::ListenAddress>, net::sockets::ListenError>> {
        Ok(Err(no_listening_here()))
    }
    fn tcp_announce(
        &mut self,
        _listener: u64,
        _service_type: String,
    ) -> wasmtime::Result<Result<net::sockets::Announcement, net::sockets::ListenError>> {
        Ok(Err(no_listening_here()))
    }
    fn close(&mut self, _handle: u64) -> wasmtime::Result<()> {
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
fn no_sockets_here() -> net::types::NetError {
    net::types::NetError::Other(
        "raw sockets need the app on your computer, which a browser preview cannot do".to_string(),
    )
}

impl time::clock::Host for Phase2Host<'_> {
    fn now_millis(&mut self) -> wasmtime::Result<u64> {
        self.dispatcher()
            .now_millis()
            .map_err(bridge::dispatch_error_to_trap)
    }

    fn monotonic_nanos(&mut self) -> wasmtime::Result<u64> {
        self.dispatcher()
            .monotonic_nanos()
            .map_err(bridge::dispatch_error_to_trap)
    }
}

impl time::sleep::Host for Phase2Host<'_> {
    fn sleep_millis(&mut self, millis: u32) -> wasmtime::Result<()> {
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        if self.sleep_outside_host {
            self.dispatcher()
                .check_sleep()
                .map_err(bridge::dispatch_error_to_trap)?;
            crate::core_app::sleep_after(
                std::time::Instant::now() + std::time::Duration::from_millis(millis.into()),
            );
            return Ok(());
        }
        self.dispatcher()
            .sleep_millis(millis)
            .map_err(bridge::dispatch_error_to_trap)
    }
}

impl locale::info::Host for Phase2Host<'_> {
    fn current(&mut self) -> wasmtime::Result<locale::types::LocaleId> {
        self.dispatcher()
            .current_locale()
            .map(bridge::locale_to_wit)
            .map_err(bridge::dispatch_error_to_trap)
    }

    fn timezone(&mut self) -> wasmtime::Result<String> {
        self.dispatcher()
            .timezone()
            .map_err(bridge::dispatch_error_to_trap)
    }

    fn utc_offset(&mut self, millis: u64) -> wasmtime::Result<i32> {
        self.dispatcher()
            .utc_offset(millis)
            .map_err(bridge::dispatch_error_to_trap)
    }
}

impl locale::format::Host for Phase2Host<'_> {
    fn format_date(
        &mut self,
        millis: u64,
        tz: String,
        style: locale::types::DateStyle,
        loc: locale::types::LocaleId,
    ) -> wasmtime::Result<String> {
        let loc = bridge::locale_from_wit(loc);
        self.dispatcher()
            .format_date(millis, &tz, bridge::date_style_from_wit(style), &loc)
            .map_err(bridge::dispatch_error_to_trap)
    }

    fn format_number(
        &mut self,
        value: f64,
        style: locale::types::NumberStyle,
        loc: locale::types::LocaleId,
    ) -> wasmtime::Result<String> {
        let loc = bridge::locale_from_wit(loc);
        self.dispatcher()
            .format_number(value, bridge::number_style_from_wit(style), &loc)
            .map_err(bridge::dispatch_error_to_trap)
    }
}

#[derive(Default)]
struct Phase2ResourceTable {
    next_id: u32,
    free_ids: Vec<u32>,
    files: BTreeMap<u32, FileHandle>,
    inputs: BTreeMap<u32, FileHandle>,
    outputs: BTreeMap<u32, FileHandle>,
}

impl Phase2ResourceTable {
    fn insert_file(&mut self, handle: FileHandle) -> wasmtime::Result<Resource<fs::files::File>> {
        self.ensure_capacity()?;
        let id = self.allocate_id()?;
        self.files.insert(id, handle);
        Ok(Resource::new_own(id))
    }

    fn insert_input(
        &mut self,
        handle: FileHandle,
    ) -> wasmtime::Result<Resource<io::streams::InputStream>> {
        self.ensure_capacity()?;
        let id = self.allocate_id()?;
        self.inputs.insert(id, handle);
        Ok(Resource::new_own(id))
    }

    fn insert_output(
        &mut self,
        handle: FileHandle,
    ) -> wasmtime::Result<Resource<io::streams::OutputStream>> {
        self.ensure_capacity()?;
        let id = self.allocate_id()?;
        self.outputs.insert(id, handle);
        Ok(Resource::new_own(id))
    }

    fn file(&self, id: u32) -> Option<&FileHandle> {
        self.files.get(&id)
    }

    fn input(&self, id: u32) -> Option<&FileHandle> {
        self.inputs.get(&id)
    }

    fn output(&self, id: u32) -> Option<&FileHandle> {
        self.outputs.get(&id)
    }

    fn remove_file(&mut self, id: u32) {
        if self.files.remove(&id).is_some() {
            self.release_id(id);
        }
    }

    fn remove_input(&mut self, id: u32) {
        if self.inputs.remove(&id).is_some() {
            self.release_id(id);
        }
    }

    fn remove_output(&mut self, id: u32) {
        if self.outputs.remove(&id).is_some() {
            self.release_id(id);
        }
    }

    fn ensure_capacity(&self) -> wasmtime::Result<()> {
        let total = self.files.len() + self.inputs.len() + self.outputs.len();
        if total >= MAX_PHASE2_HOST_RESOURCES {
            return Err(wasmtime::Error::msg(format!(
                "Phase 2 host resource table exceeds limit ({MAX_PHASE2_HOST_RESOURCES})"
            )));
        }
        Ok(())
    }

    fn allocate_id(&mut self) -> wasmtime::Result<u32> {
        match self.free_ids.pop() {
            Some(id) => Ok(id),
            None => {
                let id = self.next_id;
                self.next_id = self
                    .next_id
                    .checked_add(1)
                    .ok_or_else(|| wasmtime::Error::msg("Phase 2 resource table exhausted"))?;
                Ok(id)
            }
        }
    }

    fn release_id(&mut self, id: u32) {
        self.free_ids.push(id);
    }
}

fn missing_file_resource() -> fs::types::FsError {
    fs::types::FsError::Io("unknown file resource".to_string())
}

fn missing_stream_resource() -> io::types::IoError {
    io::types::IoError::Other("unknown stream resource".to_string())
}

/// The computer's Trash (krate:ui/trash, K-1337). A Phase 4 interface, but
/// served here, beside `fs.files.remove-file`: the same path rules and the
/// same `fs.remove` check decide it, through the same dispatcher.
impl crate::phase4_gui_bindings::krate::ui::trash::Host for Phase2Host<'_> {
    fn move_to_trash(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<(), crate::phase4_gui_bindings::krate::ui::trash::TrashError>>
    {
        use crate::phase4_gui_bindings::krate::ui::trash::TrashError;
        use crate::uapi_dispatch::{AdapterError, FsDispatchError};
        Ok(self.dispatcher().fs_trash(&path).map_err(|err| match err {
            FsDispatchError::PermissionDenied | FsDispatchError::Policy(_) => TrashError::Denied,
            FsDispatchError::Adapter(AdapterError::NotFound) => TrashError::NotFound,
            FsDispatchError::Adapter(AdapterError::InvalidPath) => TrashError::InvalidPath,
            FsDispatchError::Adapter(AdapterError::PermissionDenied) => TrashError::Denied,
            FsDispatchError::Adapter(AdapterError::Unsupported) => {
                TrashError::Unavailable("there is no Trash here".to_string())
            }
            FsDispatchError::Adapter(other) => TrashError::Unavailable(other.to_string()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use krate_policy::SessionPolicy;

    use crate::uapi_dispatch::{
        AdapterError, DateStyle, FsAdapter, Header, HttpRequest, HttpResponse, IoAdapter,
        LocaleAdapter, LocaleId, NetAdapter, OpenMode, TimeAdapter,
    };

    use super::*;

    #[derive(Clone, Default)]
    struct RecordingAdapter {
        calls: Rc<RefCell<Calls>>,
        net_error: Option<AdapterError>,
    }

    impl RecordingAdapter {
        fn with_net_error(error: AdapterError) -> Self {
            Self {
                calls: Rc::default(),
                net_error: Some(error),
            }
        }
    }

    #[derive(Default)]
    struct Calls {
        close_file: usize,
        close_stream: usize,
        file_read: usize,
        fs_stat: usize,
        last_timeout_millis: Option<Option<u32>>,
        log: usize,
        net_fetch: usize,
        sleep: usize,
        stream_write_all: usize,
    }

    impl HostAdapter for RecordingAdapter {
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

    impl IoAdapter for RecordingAdapter {
        fn stdin(&self) -> Result<FileHandle, AdapterError> {
            Ok(FileHandle::resource(10))
        }

        fn stdout(&self) -> Result<FileHandle, AdapterError> {
            Ok(FileHandle::resource(11))
        }

        fn stderr(&self) -> Result<FileHandle, AdapterError> {
            Ok(FileHandle::resource(12))
        }

        fn args_raw(&self) -> Result<String, AdapterError> {
            Ok("fixtures/a.txt".to_string())
        }

        fn read_stream(&self, handle: &FileHandle, _n: u32) -> Result<Vec<u8>, AdapterError> {
            Ok(format!("stream-{}", handle.id).into_bytes())
        }

        fn read_stream_to_string(&self, handle: &FileHandle) -> Result<String, AdapterError> {
            Ok(format!("stream-{}", handle.id))
        }

        fn write_stream(&self, _handle: &FileHandle, bytes: &[u8]) -> Result<u32, AdapterError> {
            Ok(bytes.len() as u32)
        }

        fn write_all_stream(
            &self,
            _handle: &FileHandle,
            _bytes: &[u8],
        ) -> Result<(), AdapterError> {
            self.calls.borrow_mut().stream_write_all += 1;
            Ok(())
        }

        fn flush_stream(&self, _handle: &FileHandle) -> Result<(), AdapterError> {
            Ok(())
        }

        fn close_stream(&self, _handle: &FileHandle) -> Result<(), AdapterError> {
            self.calls.borrow_mut().close_stream += 1;
            Ok(())
        }

        fn log(&self, _level: &str, _message: &str) -> Result<(), AdapterError> {
            self.calls.borrow_mut().log += 1;
            Ok(())
        }
    }

    impl FsAdapter for RecordingAdapter {
        fn open(&self, _path: &str, _mode: OpenMode) -> Result<FileHandle, AdapterError> {
            Ok(FileHandle::resource(20))
        }

        fn read(&self, handle: &FileHandle, _n: u32) -> Result<Vec<u8>, AdapterError> {
            self.calls.borrow_mut().file_read += 1;
            Ok(format!("file-{}", handle.id).into_bytes())
        }

        fn write(&self, _handle: &FileHandle, bytes: &[u8]) -> Result<u32, AdapterError> {
            Ok(bytes.len() as u32)
        }

        fn seek_set(&self, _handle: &FileHandle, pos: u64) -> Result<u64, AdapterError> {
            Ok(pos)
        }

        fn seek_end(&self, _handle: &FileHandle) -> Result<u64, AdapterError> {
            Ok(7)
        }

        fn stat_handle(
            &self,
            _handle: &FileHandle,
        ) -> Result<crate::uapi_dispatch::FileStat, AdapterError> {
            Ok(crate::uapi_dispatch::FileStat {
                size: 7,
                modified_millis: 5678,
                is_dir: false,
            })
        }

        fn stat(&self, _path: &str) -> Result<crate::uapi_dispatch::FileStat, AdapterError> {
            self.calls.borrow_mut().fs_stat += 1;
            Ok(crate::uapi_dispatch::FileStat {
                size: 64,
                modified_millis: 1234,
                is_dir: false,
            })
        }

        fn list(&self, _path: &str) -> Result<Vec<String>, AdapterError> {
            Ok(vec!["one.txt".to_string()])
        }

        fn remove_file(&self, _path: &str) -> Result<(), AdapterError> {
            Ok(())
        }

        fn remove_dir(&self, _path: &str) -> Result<(), AdapterError> {
            Ok(())
        }

        fn mkdir(&self, _path: &str) -> Result<(), AdapterError> {
            Ok(())
        }

        fn rename(&self, _from: &str, _to: &str) -> Result<(), AdapterError> {
            Ok(())
        }

        fn close_file(&self, _handle: &FileHandle) -> Result<(), AdapterError> {
            self.calls.borrow_mut().close_file += 1;
            Ok(())
        }
    }

    impl NetAdapter for RecordingAdapter {
        fn fetch(&self, req: HttpRequest) -> Result<HttpResponse, AdapterError> {
            let mut calls = self.calls.borrow_mut();
            calls.net_fetch += 1;
            calls.last_timeout_millis = Some(req.timeout_millis);
            if let Some(error) = &self.net_error {
                return Err(error.clone());
            }
            Ok(HttpResponse {
                status: 200,
                headers: vec![Header {
                    name: "x-url".to_string(),
                    value: req.url,
                }],
                body: b"ok".to_vec(),
            })
        }
    }

    impl TimeAdapter for RecordingAdapter {
        fn now_millis(&self) -> Result<u64, AdapterError> {
            Ok(100)
        }

        fn monotonic_nanos(&self) -> Result<u64, AdapterError> {
            Ok(200)
        }

        fn sleep_millis(&self, _millis: u32) -> Result<(), AdapterError> {
            self.calls.borrow_mut().sleep += 1;
            Ok(())
        }
    }

    impl LocaleAdapter for RecordingAdapter {
        fn current(&self) -> Result<LocaleId, AdapterError> {
            Ok(LocaleId {
                bcp47: "en-US".to_string(),
            })
        }

        fn timezone(&self) -> Result<String, AdapterError> {
            Ok("UTC".to_string())
        }

        fn format_date(
            &self,
            millis: u64,
            tz: &str,
            style: DateStyle,
            loc: &LocaleId,
        ) -> Result<String, AdapterError> {
            Ok(format!("{millis}:{tz}:{style:?}:{}", loc.bcp47))
        }

        fn format_number(
            &self,
            value: f64,
            style: crate::uapi_dispatch::NumberStyle,
            loc: &LocaleId,
        ) -> Result<String, AdapterError> {
            Ok(format!("{value}:{style:?}:{}", loc.bcp47))
        }
    }

    /// The host's record of what it sent (IC-743, test 1504): a request
    /// the wall let out is there, one the wall refused is not, whatever the
    /// app said about either.
    #[test]
    fn the_host_records_the_requests_it_sent_and_not_the_ones_it_refused() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:80"
            .parse()
            .unwrap()]));
        let log: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let mut host = Phase2Host::new_with_http_timeout(guard, Box::new(adapter.clone()), None)
            .with_net_log(log.clone());
        net::http_client::Host::get(&mut host, "http://example.com/rates".to_string())
            .unwrap()
            .unwrap();
        let refused =
            net::http_client::Host::get(&mut host, "http://elsewhere.test/x".to_string()).unwrap();
        assert!(refused.is_err(), "no grant for elsewhere.test");
        assert_eq!(
            log.borrow().clone(),
            vec!["GET http://example.com/rates".to_string()]
        );
        assert_eq!(
            adapter.calls.borrow().net_fetch,
            1,
            "and only that one reached the adapter"
        );
    }

    /// While Krate checks an app it presses the app's buttons, and a real
    /// lamp, lock or register behind one stays as it is (K-1657). Reading
    /// goes, and so does what the app says to itself and to a service far
    /// away.
    #[test]
    fn a_check_changes_nothing_real() {
        use net::http_client::Host as _;
        use net::sockets::Host as _;
        use std::io::Read as _;

        let adapter = RecordingAdapter::default();
        let host = |checked: bool| {
            let grants = ["net.connect:127.0.0.1:*", "net.connect:93.184.216.34:80"];
            let guard = UapiGuard::new(SessionPolicy::from_grants(
                grants.map(|grant| grant.parse().unwrap()),
            ));
            Phase2Host::new_with_http_timeout(guard, Box::new(adapter.clone()), None)
                .with_held_changes(checked)
        };
        let ask = |method, url: &str| net::types::Request {
            method,
            url: url.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout_millis: None,
        };
        use net::types::HttpMethod::{Get, Post};
        let sent = || adapter.calls.borrow().net_fetch;
        let held =
            |answer: String| assert!(answer.contains("nothing real was changed"), "{answer}");

        let mut checked = host(true);
        let lamp = "http://127.0.0.1:8123/api/services/light/turn_off";
        held(format!(
            "{:?}",
            checked.fetch(ask(Post, lamp)).unwrap().unwrap_err()
        ));
        held(format!(
            "{:?}",
            checked.begin(ask(Post, lamp)).unwrap().unwrap_err()
        ));
        assert_eq!(sent(), 0);
        checked
            .fetch(ask(Get, "http://127.0.0.1:8123/api/states"))
            .unwrap()
            .unwrap();
        checked
            .fetch(ask(Post, "http://93.184.216.34/rates"))
            .unwrap()
            .unwrap();
        assert_eq!(sent(), 2);
        host(false).fetch(ask(Post, lamp)).unwrap().unwrap();
        assert_eq!(sent(), 3, "a person's own press goes");

        // Down a socket: a machine in the room, and one the app pretends.
        let connected = |host: &mut Phase2Host<'_>, port: u16| {
            let line = host
                .tcp_connect("127.0.0.1".to_string(), port)
                .unwrap()
                .unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !matches!(
                host.tcp_status(line).unwrap(),
                net::sockets::ConnectStatus::Connected(_)
            ) {
                assert!(std::time::Instant::now() < until, "never connected");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            line
        };
        let write = [0, 1, 0, 0, 0, 6, 1, 6, 0, 12, 0, 65];
        let machine = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let line = connected(&mut checked, machine.local_addr().unwrap().port());
        held(format!(
            "{:?}",
            checked
                .tcp_write(line, write.to_vec())
                .unwrap()
                .unwrap_err()
        ));
        checked.async_sockets.close(line);
        let mut heard = Vec::new();
        machine.accept().unwrap().0.read_to_end(&mut heard).unwrap();
        assert!(heard.is_empty(), "the machine heard {heard:?}");

        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let own = free.local_addr().unwrap().port();
        drop(free);
        checked.async_sockets.tcp_listen(own, true).unwrap();
        let line = connected(&mut checked, own);
        checked
            .tcp_write(line, write.to_vec())
            .unwrap()
            .expect("to itself");

        let socket = checked.udp_bind(false).unwrap().unwrap();
        let lamp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = lamp.local_addr().unwrap().port();
        let said = checked.udp_send(socket, "127.0.0.1".to_string(), port, b"off".to_vec());
        held(format!("{:?}", said.unwrap().unwrap_err()));
        let own = checked.udp_local_port(socket).unwrap().unwrap();
        checked
            .udp_send(socket, "127.0.0.1".to_string(), own, b"off".to_vec())
            .unwrap()
            .expect("to itself");
    }

    #[test]
    fn generated_get_uses_configured_default_timeout() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:80"
            .parse()
            .unwrap()]));
        let mut host =
            Phase2Host::new_with_http_timeout(guard, Box::new(adapter.clone()), Some(2500));

        let response =
            net::http_client::Host::get(&mut host, "http://example.com/path".to_string())
                .unwrap()
                .unwrap();

        assert_eq!(response, b"ok".to_vec());
        assert_eq!(adapter.calls.borrow().last_timeout_millis, Some(Some(2500)));
    }

    #[test]
    fn a_ws_open_without_the_grant_is_refused_before_any_socket() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants([]));
        let mut host = Phase2Host::new(guard, Box::new(adapter));

        let refused = net::ws::Host::open(&mut host, "ws://example.com:9001".to_string())
            .unwrap()
            .unwrap_err();
        assert!(
            matches!(refused, net::types::NetError::PermissionDenied),
            "expected permission-denied, got {refused:?}"
        );
    }

    #[test]
    fn a_ws_open_with_the_grant_issues_a_handle_and_close_is_safe() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:localhost:1"
            .parse()
            .unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter));

        // The wall passes, so a handle is issued; the dial itself fails on
        // the worker (nothing listens on port 1) and reports through poll.
        let handle = net::ws::Host::open(&mut host, "ws://localhost:1".to_string())
            .unwrap()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match net::ws::Host::poll(&mut host, handle).unwrap() {
                net::ws::WsEvent::Failed(_) => break,
                net::ws::WsEvent::Pending if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                other => panic!("expected the dial to fail, got {other:?}"),
            }
        }
        // A retired handle answers unknown-handle, and close on it is safe.
        assert!(matches!(
            net::ws::Host::poll(&mut host, handle).unwrap(),
            net::ws::WsEvent::UnknownHandle
        ));
        net::ws::Host::close(&mut host, handle).unwrap();
    }

    #[test]
    fn generated_get_can_disable_default_timeout() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:80"
            .parse()
            .unwrap()]));
        let mut host = Phase2Host::new_with_http_timeout(guard, Box::new(adapter.clone()), None);

        let response =
            net::http_client::Host::get(&mut host, "http://example.com/path".to_string())
                .unwrap()
                .unwrap();

        assert_eq!(response, b"ok".to_vec());
        assert_eq!(adapter.calls.borrow().last_timeout_millis, Some(None));
    }

    #[test]
    fn generated_net_host_calls_dispatcher() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:443"
            .parse()
            .unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let response = net::http_client::Host::fetch(
            &mut host,
            net::types::Request {
                method: net::types::HttpMethod::Get,
                url: "https://example.com/path".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
                timeout_millis: Some(42),
            },
        )
        .unwrap()
        .unwrap();

        assert_eq!(response.status, 200);
        assert_eq!(adapter.calls.borrow().net_fetch, 1);
        assert_eq!(adapter.calls.borrow().last_timeout_millis, Some(Some(42)));
    }

    #[test]
    fn generated_net_host_returns_wit_permission_error() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::default());
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let err = net::http_client::Host::fetch(
            &mut host,
            net::types::Request {
                method: net::types::HttpMethod::Get,
                url: "https://example.com/path".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
                timeout_millis: None,
            },
        )
        .unwrap()
        .unwrap_err();

        assert!(matches!(err, net::types::NetError::PermissionDenied));
        assert_eq!(adapter.calls.borrow().net_fetch, 0);
    }

    #[test]
    fn generated_net_host_returns_wit_body_too_large_error() {
        let adapter = RecordingAdapter::with_net_error(AdapterError::BodyTooLarge);
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:443"
            .parse()
            .unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let err = net::http_client::Host::fetch(
            &mut host,
            net::types::Request {
                method: net::types::HttpMethod::Get,
                url: "https://example.com/path".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
                timeout_millis: None,
            },
        )
        .unwrap()
        .unwrap_err();

        assert!(matches!(err, net::types::NetError::BodyTooLarge));
        assert_eq!(adapter.calls.borrow().net_fetch, 1);
    }

    #[test]
    fn generated_net_host_returns_wit_timeout_error() {
        let adapter = RecordingAdapter::with_net_error(AdapterError::Timeout);
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:443"
            .parse()
            .unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let err = net::http_client::Host::fetch(
            &mut host,
            net::types::Request {
                method: net::types::HttpMethod::Get,
                url: "https://example.com/path".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
                timeout_millis: Some(1),
            },
        )
        .unwrap()
        .unwrap_err();

        assert!(matches!(err, net::types::NetError::Timeout));
        assert_eq!(adapter.calls.borrow().net_fetch, 1);
    }

    #[test]
    fn generated_net_host_returns_wit_protocol_error() {
        let adapter =
            RecordingAdapter::with_net_error(AdapterError::Protocol("bad status".to_string()));
        let guard = UapiGuard::new(SessionPolicy::from_grants(["net.connect:example.com:443"
            .parse()
            .unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let err = net::http_client::Host::fetch(
            &mut host,
            net::types::Request {
                method: net::types::HttpMethod::Get,
                url: "https://example.com/path".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
                timeout_millis: None,
            },
        )
        .unwrap()
        .unwrap_err();

        assert!(matches!(err, net::types::NetError::Protocol(message) if message == "bad status"));
        assert_eq!(adapter.calls.borrow().net_fetch, 1);
    }

    #[test]
    fn generated_fs_and_stdio_hosts_call_dispatcher() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants([
            "fs.read:/tmp/data.txt".parse().unwrap(),
            "io.stdin".parse().unwrap(),
        ]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let stat = fs::files::Host::stat(&mut host, "/tmp/data.txt".to_string())
            .unwrap()
            .unwrap();
        let stdin = io::stdio::Host::stdin(&mut host).unwrap();

        assert_eq!(stat.size, 64);
        assert_eq!(stdin.rep(), 0);
        assert_eq!(adapter.calls.borrow().fs_stat, 1);
    }

    #[test]
    fn generated_time_locale_and_log_hosts_call_dispatcher() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::default());
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        assert_eq!(time::clock::Host::now_millis(&mut host).unwrap(), 100);
        time::sleep::Host::sleep_millis(&mut host, 1).unwrap();
        assert_eq!(
            locale::info::Host::current(&mut host).unwrap().bcp47,
            "en-US"
        );
        io::log::Host::emit(
            &mut host,
            io::types::LogLevel::Info,
            "hello".to_string(),
            Vec::new(),
        )
        .unwrap();

        assert_eq!(adapter.calls.borrow().sleep, 1);
        assert_eq!(adapter.calls.borrow().log, 1);
    }

    #[test]
    fn resource_table_routes_file_and_stream_operations() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants([
            "fs.read:/tmp/data.txt".parse().unwrap(),
            "io.stdout".parse().unwrap(),
        ]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let file = fs::files::Host::open(
            &mut host,
            "/tmp/data.txt".to_string(),
            fs::types::OpenMode::Read,
        )
        .unwrap()
        .unwrap();
        let stdout = io::stdio::Host::stdout(&mut host).unwrap();

        let bytes = fs::files::HostFile::read(&mut host, file, 128)
            .unwrap()
            .unwrap();
        io::streams::HostOutputStream::write_all(&mut host, stdout, b"hello".to_vec())
            .unwrap()
            .unwrap();

        assert_eq!(bytes, b"file-20");
        assert_eq!(adapter.calls.borrow().file_read, 1);
        assert_eq!(adapter.calls.borrow().stream_write_all, 1);
    }

    #[test]
    fn resource_drop_closes_underlying_handles() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants([
            "fs.read:/tmp/data.txt".parse().unwrap(),
            "io.stdout".parse().unwrap(),
        ]));
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let file = fs::files::Host::open(
            &mut host,
            "/tmp/data.txt".to_string(),
            fs::types::OpenMode::Read,
        )
        .unwrap()
        .unwrap();
        let stdout = io::stdio::Host::stdout(&mut host).unwrap();

        fs::files::HostFile::drop(&mut host, file).unwrap();
        io::streams::HostOutputStream::drop(&mut host, stdout).unwrap();

        let calls = adapter.calls.borrow();
        assert_eq!(calls.close_file, 1);
        assert_eq!(calls.close_stream, 1);
    }

    #[test]
    fn host_resource_table_rejects_overflow() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["io.stdout".parse().unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter));

        for _ in 0..MAX_PHASE2_HOST_RESOURCES {
            io::stdio::Host::stdout(&mut host).expect("allocate output stream within limit");
        }

        let err = io::stdio::Host::stdout(&mut host)
            .expect_err("host resource-table overflow should be rejected");
        assert!(
            err.to_string()
                .contains("Phase 2 host resource table exceeds limit"),
            "unexpected host resource-table overflow error: {err}"
        );
    }

    #[test]
    fn host_resource_table_reuses_released_ids() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["io.stdout".parse().unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter));

        let first = io::stdio::Host::stdout(&mut host).expect("first stdout stream");
        let second = io::stdio::Host::stdout(&mut host).expect("second stdout stream");
        let second_id = second.rep();
        assert!(
            second_id > first.rep(),
            "resource ids should increase while allocating fresh handles"
        );

        io::streams::HostOutputStream::drop(&mut host, second)
            .expect("dropping stream should release host resource id");

        let reopened =
            io::stdio::Host::stdout(&mut host).expect("stream after drop should allocate");
        assert_eq!(
            reopened.rep(),
            second_id,
            "host resource table should reuse released ids before allocating new ones"
        );
    }

    #[test]
    fn host_resource_table_uses_free_id_before_counter_overflow() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::from_grants(["io.stdout".parse().unwrap()]));
        let mut host = Phase2Host::new(guard, Box::new(adapter));

        host.resources.next_id = u32::MAX;
        host.resources.free_ids.push(11);

        let stdout = io::stdio::Host::stdout(&mut host)
            .expect("free-list id should be used before fresh id allocation");
        assert_eq!(stdout.rep(), 11);
    }

    #[test]
    fn unknown_resources_return_clear_errors() {
        let adapter = RecordingAdapter::default();
        let guard = UapiGuard::new(SessionPolicy::default());
        let mut host = Phase2Host::new(guard, Box::new(adapter.clone()));

        let err = io::streams::HostOutputStream::write_all(
            &mut host,
            Resource::new_own(99),
            b"hello".to_vec(),
        )
        .unwrap()
        .unwrap_err();

        assert!(
            matches!(err, io::types::IoError::Other(message) if message.contains("unknown stream"))
        );
    }

    #[test]
    fn bundled_resources_are_read_without_filesystem_authority() {
        let dir = tempfile::tempdir().expect("assets dir");
        std::fs::create_dir_all(dir.path().join("prompts")).expect("nested dir");
        std::fs::write(dir.path().join("prompts/welcome.txt"), b"hello from bundle")
            .expect("write asset");
        let mut host = Phase2Host::new(UapiGuard::default(), Box::new(RecordingAdapter::default()))
            .with_asset_root(Some(dir.path().to_path_buf()));

        let bytes = resources::assets::Host::read(&mut host, "prompts/welcome.txt".to_string())
            .expect("host call")
            .expect("resource read");
        assert_eq!(bytes, b"hello from bundle");
    }

    #[test]
    fn bundled_resources_reject_paths_outside_the_asset_root() {
        let dir = tempfile::tempdir().expect("assets dir");
        let mut host = Phase2Host::new(UapiGuard::default(), Box::new(RecordingAdapter::default()))
            .with_asset_root(Some(dir.path().to_path_buf()));

        let error = resources::assets::Host::read(&mut host, "../secret".to_string())
            .expect("host call")
            .expect_err("parent traversal");
        assert!(matches!(
            error,
            resources::assets::ResourceError::InvalidPath
        ));
    }
}
