//! The Krate player for Android -- M1 of the mobile plan.
//!
//! One job: open a .krate, ask, run the app. Phones receive;
//! desktops make. Three ways in, one flow:
//!
//! - a tapped krate.tech/a/ link (VIEW intent, https) -- fetched from the
//!   hub over TLS;
//! - a tapped .krate file (VIEW intent, content:// or file://) -- read
//!   through the ContentResolver;
//! - a plain launch -- Krate's home (Home.java): Home, the Store, the
//!   Library of apps kept on this phone, and the Account.
//!
//! Every app opened is kept in the library, and when it ends Krate goes
//! back to its home screen; leaving the home screen ends Krate.
//!
//! Whatever the source, the app never runs before Krate's permission
//! sheet (Ask.java, the iPhone Player's sheet in Android views): every
//! capability a person is asked about, in the validator's plain words, with
//! the app's own reason. The player hands the sheet its rows and reads one
//! answer back; the session policy is exactly what the manifest declared
//! and the person allowed (run_config::consent_answer), and the runtime
//! enforces it. Krate's home, notices and a program's output are Android
//! views too: no canvas screen of Krate's own is left on the phone.

pub mod home;
#[cfg(target_os = "android")]
mod intent;
pub mod run_config;
// Sync on Krate's home (IC-981 S2), shared with the iPhone player.
#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub mod sync_home;

// The hub's catalogue, screenshots and downloads: the iPhone player's own
// code, included rather than copied, so both phones show one Discover.
#[cfg(target_os = "android")]
#[path = "../../player-ios/src/hub.rs"]
mod hub;

// The sign-in kept on this phone (account.json). The Android home signs in
// itself (Account.java); the rest of this file is the iPhone native
// Player's, which includes it (crates/player-ios).
#[cfg(any(target_os = "android", test))]
#[allow(dead_code)]
mod account;

// Ending the sign-in on the hub when the person signs out (K-1558), with
// account.rs; host-tested against a stand-in hub.
#[cfg(any(target_os = "android", test))]
#[allow(dead_code)]
mod end_session;

#[cfg(target_os = "android")]
mod player {
    use crate::home::{HomeAnswer, Indexed};
    use crate::run_config::{output_args, prints_only, use_in_words};
    use krate_adapter_android::winit_native::AndroidApp;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};

    const MAX_BUNDLE_BYTES: usize = crate::run_config::MAX_BUNDLE_BYTES as usize;

    #[no_mangle]
    fn android_main(app: AndroidApp) {
        android_logger::init_once(
            android_logger::Config::default().with_max_level(log::LevelFilter::Info),
        );

        krate_adapter_android::winit_native::set_android_app(app.clone());
        let data_root = app
            .internal_data_path()
            .unwrap_or_else(|| std::path::PathBuf::from("."));

        let handles = crate::intent::ActivityHandles {
            vm: app.vm_as_ptr(),
            activity: app.activity_as_ptr(),
        };
        // An app's temporary space is the activity's cache: Rust's
        // temp_dir() is /data/local/tmp on Android, which no app may write,
        // and a save on a phone is written there before it is placed
        // (K-1032). Picks and saves a run left behind go at the next start.
        let cache = crate::intent::cache_dir(handles).unwrap_or_else(|| data_root.join("tmp"));
        for left in ["krate-picked", "krate-saves", "krate-share"] {
            let _ = std::fs::remove_dir_all(cache.join(left));
        }
        let _ = std::fs::create_dir_all(&cache);
        std::env::set_var("TMPDIR", &cache);
        // Measuring on a phone, where there is no shell to set a variable: a
        // file named .frame-stats in the Player's own folder (adb can put one
        // there) turns on the runtime's frame timings in logcat.
        // A number in the file is how many frames each line sums.
        // The file being there is the switch: one adb writes may not be
        // readable by the Player.
        if let Some(stats) = app
            .external_data_path()
            .map(|dir| dir.join(".frame-stats"))
            .filter(|file| file.exists())
        {
            std::env::set_var("KRATE_FRAME_STATS", "1");
            if let Some(every) = std::fs::read_to_string(stats)
                .ok()
                .and_then(|text| text.trim().parse::<usize>().ok())
            {
                std::env::set_var("KRATE_FRAME_STATS_EVERY", every.to_string());
            }
        }
        run_player(&data_root, handles);
        // Krate's home screen closed: no blank activity shell may linger.
        // Finish the activity first: Android restarts a top activity whose
        // process died moments after launch, with the same link, so a file
        // that could not be read flickered open and shut forever (K-1015).
        crate::intent::finish(handles);
        std::process::exit(0);
    }

    fn run_player(data_root: &Path, handles: crate::intent::ActivityHandles) {
        // The picture the permission sheet sits over is the app the person
        // just restarted from Krate's menu, written moments ago; any older
        // one belongs to another visit, and the sheet sits on the theme's
        // page colour (Ask.java's backdrop), never a colour from the app.
        let behind = data_root.join("wall").join("behind.rgba");
        let fresh = std::fs::metadata(&behind)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age < std::time::Duration::from_secs(20));
        if !fresh {
            let _ = std::fs::remove_file(&behind);
        }
        // The library: every app opened on this phone, one .krate per app.
        // It is the folder the copies kept for reminders always lived in, so
        // an app opened before the home screen existed is listed, and a
        // reminder set then still opens.
        let library = data_root.join("kept");
        let _ = std::fs::create_dir_all(&library);
        loop {
            // A link or file tapped -- at launch, or while Krate's own
            // screen showed -- comes first.
            let opened = crate::intent::take_open(handles);
            log::info!("launch target: {opened:?}");
            let app = match opened {
                // A sign-in coming back to a Krate that is no longer
                // running: the app that asked is gone, so there is nothing
                // to hand it to.
                Some(uri) if uri.starts_with("krate-signin:") => {
                    log::info!("a sign-in came back after its app closed; nothing to do");
                    None
                }
                Some(uri) => receive(&uri, &library, data_root, handles),
                None => None,
            };
            let app = match app {
                Some(app) => app,
                None => match home(&library, data_root) {
                    Some(app) => app,
                    // The home screen closed for a link or file tapped while
                    // it showed: go round and open that.
                    None if crate::intent::open_waiting(handles) => continue,
                    None => return,
                },
            };
            launch(&app, data_root);
        }
    }

    /// Fetch or read what was tapped and keep it in the library; None, after
    /// telling the person why, when it is not an app that opens.
    fn receive(
        uri: &str,
        library: &Path,
        data_root: &Path,
        handles: crate::intent::ActivityHandles,
    ) -> Option<PathBuf> {
        let bytes = if uri.starts_with("https://") || uri.starts_with("http://") {
            log::info!("fetching {uri}");
            // With the sign-in when the link is on Krate's hub, so an
            // organisation's private app downloads for its members (K-1171).
            let phone = crate::run_config::Phone::here(data_root, &phone_name());
            match krate_orgaccess::download_with_owner(
                &phone,
                uri,
                MAX_BUNDLE_BYTES as u64,
                USER_AGENT,
            ) {
                Ok(fetched) => fetched,
                Err(krate_orgaccess::GateError::Refused(refusal)) => {
                    log::info!("the hub refused the app: {}", refusal.reason);
                    notice(
                        data_root,
                        "This app did not open",
                        &capitalised(&refusal.words),
                    );
                    return None;
                }
                Err(why) => {
                    log::error!("could not fetch the app: {why}");
                    let why = format!(
                        "{}. Check the connection and open the link again.",
                        capitalised(&why.to_string())
                    );
                    notice(data_root, "Could not open this app", &why);
                    return None;
                }
            }
        } else {
            log::info!("opening {uri}");
            match crate::intent::read_uri(handles, uri, MAX_BUNDLE_BYTES) {
                // A file names no hub account: keyed by its id (K-1172).
                Ok(bytes) => (bytes, None),
                Err(why) => {
                    log::error!("could not read the file: {why}");
                    notice(data_root, "Could not open this file", &why);
                    return None;
                }
            }
        };
        let (bytes, owner) = bytes;
        keep(&bytes, owner.as_deref(), library, data_root)
    }

    /// Keep an app's bytes in the library, named for its app, so the home
    /// screen lists it, a newer copy replaces an older one, and a reminder
    /// tapped later opens it again (IC-921): a link may be offline by then,
    /// and a file's grant from the app that sent it does not last.
    ///
    /// `owner` is the hub's tag for the account that published it, when a
    /// hub handed the bytes over: an unsigned app's data is keyed by it
    /// (K-1172); a file's copy has none and is keyed by its id.
    fn keep(
        bytes: &[u8],
        owner: Option<&str>,
        library: &Path,
        data_root: &Path,
    ) -> Option<PathBuf> {
        // Known by its bytes, not its name: a chat hands a .krate over as
        // "nova", typed octet-stream. Some other kind of file is said so
        // plainly, never as a damaged app.
        if !krate_bundle::looks_like_krate(bytes) {
            log::error!("not a Krate file ({} bytes)", bytes.len());
            notice(
                data_root,
                "This isn't a Krate app",
                "It is a different kind of file. Krate opens apps that end in .krate; ask whoever sent it for the app itself.",
            );
            return None;
        }
        let open = match krate_bundle::open_reader(Cursor::new(bytes)) {
            Ok(open) => open,
            Err(err) => {
                log::error!("that is not a Krate app: {err:#}");
                // A Krate too old for the app says so in words a person
                // can act on; anything else is a damaged or wrong file.
                let why = match err {
                    krate_bundle::BundleError::NeedsNewerKrate { .. } => format!("{err}"),
                    _ => "This file is not a Krate app, or it was damaged on the way. Ask for it again.".to_string(),
                };
                notice(data_root, "This app did not open", &why);
                return None;
            }
        };
        let manifest = std::fs::read_to_string(open.manifest_path()).unwrap_or_default();
        let Ok(manifest) = krate_manifest::Manifest::parse(&manifest) else {
            notice(
                data_root,
                "This app did not open",
                "Its description could not be read.",
            );
            return None;
        };
        let file = crate::home::library_file(&manifest.app.id);
        let into = library.join(&file);
        if let Err(err) = std::fs::write(&into, bytes) {
            notice(
                data_root,
                "This app did not open",
                &format!("Could not keep the app: {err}"),
            );
            return None;
        }
        crate::run_config::keep_hub_tag(&into, owner);
        remember(
            library,
            &file,
            &Indexed {
                name: manifest.app.name,
                sha: krate_bundle::sha256_hex(bytes),
                size: bytes.len() as u64,
            },
        );
        Some(into)
    }

    fn remember(library: &Path, file: &str, kept: &Indexed) {
        let index = library.join("index.tsv");
        let text = std::fs::read_to_string(&index).unwrap_or_default();
        let _ = std::fs::write(index, crate::home::index_with(&text, file, kept));
    }

    /// The library's apps, newest first: (file, what the index knows). Apps
    /// kept before the index existed are read once and added to it.
    fn library_apps(library: &Path) -> Vec<(PathBuf, Indexed)> {
        let mut known = crate::home::read_index(
            &std::fs::read_to_string(library.join("index.tsv")).unwrap_or_default(),
        );
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(library)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "krate"))
            .map(|path| {
                let at = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                (at, path)
            })
            .collect();
        files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let mut out = Vec::new();
        for (_, path) in files {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if known.get(&name).is_none_or(|k| k.size != size) {
                let app_name = krate_bundle::open(&path)
                    .ok()
                    .and_then(|open| std::fs::read_to_string(open.manifest_path()).ok())
                    .and_then(|text| krate_manifest::Manifest::parse(&text).ok())
                    .map(|manifest| manifest.app.name);
                let Some(app_name) = app_name else {
                    continue;
                };
                let sha = std::fs::read(&path)
                    .map(|b| krate_bundle::sha256_hex(&b))
                    .unwrap_or_default();
                let kept = Indexed {
                    name: app_name,
                    sha,
                    size,
                };
                remember(library, &name, &kept);
                known.insert(name.clone(), kept);
            }
            if let Some(kept) = known.get(&name).cloned() {
                out.push((path, kept));
            }
        }
        out
    }

    /// The app id a bundle's manifest declares, read from its bytes.
    fn bundle_app_id(bytes: &[u8]) -> Option<String> {
        let open = krate_bundle::open_reader(Cursor::new(bytes)).ok()?;
        let text = std::fs::read_to_string(open.manifest_path()).ok()?;
        Some(krate_manifest::Manifest::parse(&text).ok()?.app.id)
    }

    /// A kept app's manifest, read from its bundle.
    fn manifest_of(path: &Path) -> Option<krate_manifest::Manifest> {
        let open = krate_bundle::open(path).ok()?;
        let text = std::fs::read_to_string(open.manifest_path()).ok()?;
        krate_manifest::Manifest::parse(&text).ok()
    }

    /// Everything a phone keeps for Krate's apps, for the profile tab.
    fn storage_used(data_root: &Path) -> u64 {
        fn walk(dir: &Path) -> u64 {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| match entry.metadata() {
                    Ok(m) if m.is_dir() => walk(&entry.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        }
        ["kept", "apps", "stores"]
            .iter()
            .map(|d| walk(&data_root.join(d)))
            .sum()
    }

    /// What an app keeps on this phone: its files and its stores, where its
    /// runs keep them -- by its publisher when it is signed (K-1172).
    fn app_data_size(data_root: &Path, app_id: &str, publisher: Option<&str>) -> u64 {
        crate::run_config::stores(data_root, app_id, publisher).size()
    }

    /// Forget what an app keeps on this phone: its files and its stores.
    fn clear_app_data(data_root: &Path, app_id: &str, publisher: Option<&str>) {
        let stores = crate::run_config::stores(data_root, app_id, publisher);
        stores.clear();
        crate::sync_home::forget_after_clear(&stores);
    }

    /// This phone, as sync on the home screen needs it (IC-981 S2): the same
    /// folder, name and key a run's sync uses.
    fn sync_phone(data_root: &Path) -> crate::sync_home::Phone {
        crate::sync_home::Phone {
            data_root: data_root.to_path_buf(),
            device_dir: data_root.join("account-sync"),
            token: crate::account::token(data_root),
            machine_key: machine_key(data_root),
            name: phone_name(),
            hub: crate::run_config::SHARED_HUB.to_string(),
        }
    }

    /// Discover's rows from the catalogue as it stands.
    fn write_discover(ui: &Path, art_dir: &Path) {
        let rows: Vec<String> = crate::hub::catalogue(ui)
            .iter()
            .map(|app| {
                crate::home::discover_row(
                    &app.id,
                    &app.name,
                    &app.author,
                    &app.category,
                    &app.description,
                    crate::hub::cached_art(app, art_dir).as_deref(),
                    app.size,
                )
            })
            .collect();
        let part = ui.join("discover.txt.part");
        if std::fs::write(&part, rows.join("\n") + "\n").is_ok() {
            let _ = std::fs::rename(&part, ui.join("discover.txt"));
        }
    }

    /// Fetch the hub's catalogue off the main thread, telling Discover how
    /// it stands (hub-state.txt): loading, then ready, or offline when there
    /// is nothing to show.
    fn refresh_hub(ui: &Path, art_dir: &Path) {
        let state = ui.join("hub-state.txt");
        if crate::hub::catalogue(ui).is_empty() {
            let _ = std::fs::write(&state, "loading\n");
        }
        let (ui, art_dir) = (ui.to_path_buf(), art_dir.to_path_buf());
        std::thread::spawn(move || {
            let at = std::time::Instant::now();
            crate::hub::refresh(&ui, &art_dir);
            log::info!(
                "hub catalogue fetched in {:.1} s",
                at.elapsed().as_secs_f32()
            );
            // discover.txt first: the screen reloads it when the state turns.
            write_discover(&ui, &art_dir);
            let now = if crate::hub::catalogue(&ui).is_empty() {
                "offline"
            } else {
                "ready"
            };
            let _ = std::fs::write(ui.join("hub-state.txt"), format!("{now}\n"));
        });
    }

    /// Krate's home on Android (IC-1014): Home, the Store, the Library and
    /// the Account, drawn by the activity (Home.java) over the native
    /// surface. The player says what the library holds and acts on the
    /// person's choice: open an app, get one from the hub, pick a `.krate`
    /// in the phone's files, share, clear, update or remove one. The hub's
    /// store and signing in are the home's own. None when the person
    /// leaves, or a link or file tapped meanwhile is waiting to open.
    fn home(library: &Path, data_root: &Path) -> Option<PathBuf> {
        let ui = data_root.join("home-ui");
        let art_dir = ui.join("art");
        let _ = std::fs::create_dir_all(&art_dir);
        // The hub's catalogue, for an update's check, fetched in the
        // background as the guest home always did.
        static REFRESHED: std::sync::Once = std::sync::Once::new();
        REFRESHED.call_once(|| refresh_hub(&ui, &art_dir));
        let mut tab: Option<String> = None;
        loop {
            let kept_apps = library_apps(library);
            let mut apps: Vec<PathBuf> = kept_apps.iter().map(|(path, _)| path.clone()).collect();
            let (manifests, publishers): (Vec<Option<krate_manifest::Manifest>>, Vec<_>) = apps
                .iter()
                .map(|path| match crate::run_config::kept_app(path) {
                    Some((manifest, publisher)) => (Some(manifest), publisher),
                    None => (None, None),
                })
                .unzip();
            let catalogue = crate::hub::catalogue(&ui);
            let state: Vec<crate::home::HomeApp> = kept_apps
                .iter()
                .zip(manifests.iter().zip(&publishers))
                .enumerate()
                .map(
                    |(n, ((path, kept), (manifest, publisher)))| crate::home::HomeApp {
                        n,
                        name: kept.name.clone(),
                        sha: kept.sha.clone(),
                        id: manifest
                            .as_ref()
                            .map(|m| m.app.id.clone())
                            .unwrap_or_else(|| kept.sha.clone()),
                        size: kept.size,
                        data: manifest
                            .as_ref()
                            .map(|m| app_data_size(data_root, &m.app.id, publisher.as_deref()))
                            .unwrap_or(0),
                        version: manifest
                            .as_ref()
                            .map(|m| m.app.version.clone())
                            .unwrap_or_default(),
                        line: String::new(),
                        from_hub: catalogue.iter().any(|app| app.id == kept.sha),
                        kept: std::fs::metadata(path)
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0),
                        uses: manifest
                            .iter()
                            .flat_map(|m| m.capabilities.iter())
                            .filter_map(|request| {
                                Some((use_in_words(&request.cap)?, request.required))
                            })
                            .collect(),
                    },
                )
                .collect();
            // Sync across the person's devices (IC-981 S2), for the
            // Account tab's Sync page: what sync.txt says, from this phone's
            // files, the hub asked on a thread of its own. The recovery code
            // rides in the state, never in a file.
            let phone = sync_phone(data_root);
            let sync_apps = crate::sync_home::lib_apps(&manifests, &publishers);
            let (sync_view, asked) = crate::sync_home::view(&phone, &sync_apps);
            crate::sync_home::write(&ui, &sync_view);
            crate::sync_home::check_in_background(&phone, &sync_apps, &ui, false);
            let code = crate::sync_home::recovery_code(&phone);
            let shown = krate_adapter_android::home::show(&crate::home::with_sync(
                &crate::home::home_state(
                    &state,
                    storage_used(data_root),
                    env!("CARGO_PKG_VERSION"),
                    tab.take().as_deref(),
                ),
                &crate::home::sync_file(&sync_view),
                code.as_deref(),
            ));
            if !shown {
                log::error!("the home could not be shown");
                return None;
            }
            let answer = krate_adapter_android::home::answer()?;
            match crate::home::home_answer(&answer) {
                HomeAnswer::Open(n) => {
                    return (n < apps.len()).then(|| apps.swap_remove(n));
                }
                HomeAnswer::Get(id) => {
                    if let Some(app) = get_from_hub(&id, library, data_root) {
                        return Some(app);
                    }
                }
                HomeAnswer::Files => {
                    if let Some(app) = pick_file(library, data_root) {
                        return Some(app);
                    }
                }
                HomeAnswer::Remove(n) => {
                    remove_app(n, &apps, &manifests, &publishers, data_root);
                }
                HomeAnswer::Clear(n) => clear_app(n, &manifests, &publishers, data_root),
                HomeAnswer::Share(n) => share_app(n, &apps, &manifests),
                HomeAnswer::Update(n) => {
                    let _ = update_app(n, &kept_apps, &manifests, library, data_root, &ui);
                }
                HomeAnswer::Report => report_problem(),
                // Sync's own page, from the Account tab (SyncPage.java):
                // the home shows it with what sync.txt says.
                HomeAnswer::SyncPage => tab = Some("sync".to_string()),
                // Something done on the Sync page: done here, said over the
                // home if it needs saying, and the page shown again.
                HomeAnswer::Sync(answer) => {
                    let acted = crate::sync_home::act(&phone, &sync_apps, &asked, &answer);
                    if let Some((title, words)) = &acted.notice {
                        notice(data_root, title, words);
                    }
                    if acted.recheck {
                        crate::sync_home::check_in_background(&phone, &sync_apps, &ui, true);
                    }
                    tab = Some(crate::home::sync_page_for(&acted.start).to_string());
                }
                // The home signs in and out itself (Account.java), into the
                // same account.json the player reads.
                HomeAnswer::SignIn | HomeAnswer::SignOut | HomeAnswer::Refresh => {}
                HomeAnswer::Stay => {}
                HomeAnswer::Closed => return None,
            }
        }
    }

    /// Get an app from the hub and keep it; None, after saying why, when
    /// it does not come.
    fn get_from_hub(id: &str, library: &Path, data_root: &Path) -> Option<PathBuf> {
        log::info!("getting {id} from the hub");
        match crate::hub::download_with_owner(id, MAX_BUNDLE_BYTES as u64, data_root, &phone_name())
        {
            Ok((bytes, owner)) => keep(&bytes, owner.as_deref(), library, data_root),
            Err(why) => {
                notice(
                    data_root,
                    "Could not open this app",
                    &format!("{why}. Check the connection and try again."),
                );
                None
            }
        }
    }

    /// The phone's own document picker, the one an app's file dialog uses:
    /// the pick is copied into Krate and kept.
    fn pick_file(library: &Path, data_root: &Path) -> Option<PathBuf> {
        let path = krate_adapter_android::documents::choose(false, "krate")?;
        let read = std::fs::metadata(&path)
            .map(|m| m.len() <= MAX_BUNDLE_BYTES as u64)
            .unwrap_or(false)
            .then(|| std::fs::read(&path).ok())
            .flatten();
        let _ = std::fs::remove_file(&path);
        match read {
            Some(bytes) => keep(&bytes, None, library, data_root),
            None => {
                notice(
                    data_root,
                    "Could not open this file",
                    "It is larger than any Krate app, or it could not be read.",
                );
                None
            }
        }
    }

    fn remove_app(
        n: usize,
        apps: &[PathBuf],
        manifests: &[Option<krate_manifest::Manifest>],
        publishers: &[Option<String>],
        data_root: &Path,
    ) {
        if let Some(path) = apps.get(n) {
            if let Some(Some(manifest)) = manifests.get(n) {
                let publisher = publishers.get(n).cloned().flatten();
                clear_app_data(data_root, &manifest.app.id, publisher.as_deref());
            }
            let _ = std::fs::remove_file(path);
        }
    }

    fn clear_app(
        n: usize,
        manifests: &[Option<krate_manifest::Manifest>],
        publishers: &[Option<String>],
        data_root: &Path,
    ) {
        if let Some(Some(manifest)) = manifests.get(n) {
            let publisher = publishers.get(n).cloned().flatten();
            clear_app_data(data_root, &manifest.app.id, publisher.as_deref());
        }
    }

    fn share_app(n: usize, apps: &[PathBuf], manifests: &[Option<krate_manifest::Manifest>]) {
        if let (Some(path), Some(Some(manifest))) = (apps.get(n), manifests.get(n)) {
            if let Ok(bytes) = std::fs::read(path) {
                let name = format!("{}.krate", manifest.app.name.replace(['/', '\\'], " "));
                let _ = krate_adapter_android::share::share(None, None, &[(name, bytes)]);
            }
        }
    }

    fn report_problem() {
        let link = format!(
            "mailto:yashraj@krate.tech?subject=A%20problem%20with%20Krate%20on%20Android&body=Krate%20{}%0A%0AWhat%20happened%3A%0A",
            env!("CARGO_PKG_VERSION")
        );
        let _ = krate_adapter_android::phone::open_url(&link);
    }

    /// Look for a newer version of the n-th Library app on the hub and keep
    /// it, saying how that went; where the app is in the Library now.
    fn update_app(
        n: usize,
        kept_apps: &[(PathBuf, Indexed)],
        manifests: &[Option<krate_manifest::Manifest>],
        library: &Path,
        data_root: &Path,
        ui: &Path,
    ) -> usize {
        let current = manifests.get(n).and_then(|m| m.clone());
        let sha = kept_apps
            .get(n)
            .map(|(_, kept)| kept.sha.clone())
            .unwrap_or_default();
        // The hub's list as it is now: the screen may have opened while it
        // was still loading, and "Up to date" from an empty list was wrong.
        let catalogue = crate::hub::catalogue(ui);
        let manifest = match current {
            _ if catalogue.is_empty() => {
                notice(
                    data_root,
                    "Could not check for updates",
                    "The hub's list has not loaded. Check the connection and try again.",
                );
                return n;
            }
            None => {
                notice(
                    data_root,
                    "Could not check for updates",
                    "This app's description could not be read.",
                );
                return n;
            }
            Some(manifest) => manifest,
        };
        // A name is only a lead: the hub's copy replaces this one only when
        // it is the same app (its own id), never a stranger's app that
        // shares a name.
        let mut found = None;
        let mut failed = None;
        for app in catalogue
            .iter()
            .filter(|app| app.name.eq_ignore_ascii_case(&manifest.app.name) && app.id != sha)
            .take(3)
        {
            match crate::hub::download_with_owner(
                &app.id,
                MAX_BUNDLE_BYTES as u64,
                data_root,
                &phone_name(),
            ) {
                Ok((bytes, owner))
                    if bundle_app_id(&bytes).as_deref() == Some(manifest.app.id.as_str()) =>
                {
                    found = Some((bytes, owner));
                    break;
                }
                Ok(_) => {}
                Err(why) => failed = Some(why),
            }
        }
        match (found, failed) {
            (Some((bytes, owner)), _) => {
                let _ = keep(&bytes, owner.as_deref(), library, data_root);
                notice(
                    data_root,
                    "Updated",
                    "This app is now the newest version on the hub.",
                );
            }
            (None, Some(why)) => notice(
                data_root,
                "Could not check for updates",
                &format!("{why}. Check the connection and try again."),
            ),
            (None, None) => notice(
                data_root,
                "Up to date",
                "This is the newest version on the hub.",
            ),
        }
        // A kept copy moves to the top of the Library: find it by its own id.
        library_apps(library)
            .iter()
            .position(|(path, _)| manifest_of(path).is_some_and(|m| m.app.id == manifest.app.id))
            .unwrap_or(n)
    }

    /// Ask on the wall, then run one app kept in the library. Every open
    /// asks: the answer is never remembered.
    fn launch(path: &Path, data_root: &Path) {
        // The app, its permission sheet or Krate's own card draws on the
        // native surface: the home over it goes once the opening has played.
        krate_adapter_android::home::hide();
        // The extracted bundle dir is removed on drop, and the runtime
        // reads assets from it during the run -- it must live to the end.
        let opened = match krate_bundle::open(path) {
            Ok(open) => open,
            Err(err) => {
                log::error!("a kept app did not open: {err:#}");
                return notice(data_root, "This app did not open", &format!("{err}"));
            }
        };
        let manifest_text = std::fs::read_to_string(opened.manifest_path()).unwrap_or_default();
        let component = match std::fs::read(opened.component_path()) {
            Ok(bytes) => bytes,
            Err(err) => {
                log::error!("bundle component unreadable: {err}");
                return;
            }
        };
        let assets_root = opened.assets_path().map(Path::to_path_buf);

        let manifest = match krate_manifest::Manifest::parse(&manifest_text) {
            Ok(manifest) => manifest,
            Err(err) => {
                log::error!("manifest failed to parse: {err:#}");
                return;
            }
        };

        // The person's own filters, before the wall (IC-1015): an app rated
        // above their setting, or from a maker they blocked, does not open.
        if let Some((title, words)) = crate::run_config::refused_here(data_root, &opened, &manifest)
        {
            return notice(data_root, &title, &words);
        }
        crate::run_config::note_current_app(data_root, path, &opened, &manifest.app.name);

        // The wall, before anything else happens.
        // The hub names an app by its bytes' SHA-256: the sheet wears the
        // Store's picture of it.
        let hash = std::fs::read(path)
            .map(|bytes| krate_bundle::sha256_hex(&bytes))
            .unwrap_or_default();
        let granted = match show_wall(&manifest, &hash, data_root) {
            Some(granted) => granted,
            None => {
                log::info!("the person said no; nothing runs");
                return;
            }
        };

        // The policy is exactly what survived the wall. declared_capabilities
        // parses the same request list the wall displayed, in the same
        // order, so filtering by the displayed cap string cannot drift.
        let declared = match manifest.declared_capabilities() {
            Ok(declared) => declared,
            Err(err) => {
                log::error!("capabilities failed to parse: {err:#}");
                return;
            }
        };
        let kept: Vec<_> = manifest
            .capabilities
            .iter()
            .zip(declared)
            .filter(|(request, _)| granted.iter().any(|g| g == &request.cap))
            .map(|(_, capability)| capability)
            .collect();
        let policy = krate_policy::SessionPolicy::from_grants(kept);
        // More memory than the default, when the app asked and the person
        // left it on (K-416).
        let memory_bytes = crate::run_config::memory_budget_bytes(&manifest, &policy);

        // Where its data lives: a signed app's by its id and its verified
        // publisher, so another app declaring the same id reaches a
        // different place (K-1172, the desktop's IC-736); an unsigned app's
        // by its id and the hub account that published it when a hub
        // handed it over, else by its id, as always. A signed app opening
        // for the first time takes what its id kept here before across,
        // once; a hub-published one gets a copy of it, once.
        let verified = crate::run_config::verified_publisher(&opened);
        let owner = crate::run_config::owner_of(&opened, path);
        match crate::run_config::adopt_id_keyed_data(
            data_root,
            &manifest.app.id,
            owner.as_deref(),
            &machine_key(data_root),
        ) {
            Ok(adopted) => log::info!("its data: {adopted:?}"),
            Err(words) => {
                log::error!("an app's data did not move: {words}");
                return notice(
                    data_root,
                    "This app did not open",
                    &format!(
                        "{}. Nothing was lost; open it again to finish.",
                        capitalised(&words)
                    ),
                );
            }
        }
        let stores = crate::run_config::stores(data_root, &manifest.app.id, owner.as_deref());
        let sandbox = stores.files.clone();
        let _ = std::fs::create_dir_all(&sandbox);
        // The app's key-value store and database: the runtime opens them only
        // when told where, and the phone players never said, so every
        // store.kv and store.sql call was refused and a recipe book made in
        // Studio quit at start. Kept beside the sandbox, not in it, as on a
        // desktop: the app names keys, never files.
        let _ = std::fs::create_dir_all(data_root.join("stores"));
        let files = crate::run_config::writes_files(&manifest).then(|| sandbox.clone());
        let mut config = krate_runtime::Config {
            session_policy: policy,
            sandbox_root: sandbox,
            app_store_path: Some(stores.kv.clone()),
            app_database_path: Some(stores.sql.clone()),
            // Its secrets (store.secret), encrypted with a key of this
            // phone's: a Vault's entries had nowhere to live on Android.
            app_secrets: Some((
                stores.secrets.clone(),
                stores.secret_label.clone(),
                Ok(machine_key(data_root)),
            )),
            // Its shared store (store.shared): a phone never said where, so
            // every shared call was refused and a list shared from a
            // computer could not be joined on a phone.
            app_shared: Some((
                stores.shared.clone(),
                crate::run_config::SHARED_HUB.to_string(),
            )),
            bundle_assets_root: assets_root,
            // The name the person agreed to on the wall: a notification's
            // sender line, never text the app picks per call.
            app_name: Some(manifest.app.name.clone()),
            phase3_ui_mode: krate_runtime::phase3_ui::Phase3HostUiMode::NativePrototype,
            ..Default::default()
        };
        // The same data on every device the person signs in on (IC-981):
        // signed in on this phone, the app's store.kv syncs by their account.
        config.account_sync = crate::run_config::sync_plan(
            data_root,
            verified.as_deref(),
            stores.hub_tag.as_deref(),
            &stores.kv,
            crate::account::token(data_root),
        )
        .map(
            |plan| krate_runtime::account_sync_host::AccountSyncContext {
                hub: plan.hub.to_string(),
                token: plan.token,
                device_dir: plan.device_dir,
                device_name: phone_name(),
                machine_key: machine_key(data_root),
                app_id: manifest.app.id.clone(),
                publisher: plan.publisher,
                enabled: plan.enabled,
                background: true,
                // Its own folder: its files follow the person too (S3).
                files,
            },
        );
        if let Some(bytes) = memory_bytes {
            config.memory_bytes = bytes;
        }
        // An organisation's private app (K-1171): it checks in as the
        // person signed in on this phone and gets its team data and company
        // connections, as on a computer; refused, it does not open.
        let phone = crate::run_config::Phone::here(data_root, &phone_name());
        match crate::run_config::org_run(&phone, path, &opened, &manifest, &config.session_policy) {
            Ok(run) => {
                for (title, words) in &run.notices {
                    notice(data_root, title, words);
                }
                config.app_org = run.app_org;
                config.connections = run.connections;
            }
            Err(words) => {
                log::info!("an organisation's app was refused: {words}");
                return notice(data_root, "This app did not open", &capitalised(&words));
            }
        }
        // Which app runs, for its reminders: their ids carry its id, and a
        // tapped one opens the copy kept in the library.
        let opens = format!("file://{}", path.display());
        krate_adapter_android::reminders::set_current_app(Some((
            manifest.app.id.clone(),
            opens.clone(),
        )));
        // For Krate's menu (IC-934): the app's name, and what it may use this
        // run in the permission sheet's own words.
        let mut uses: Vec<String> = manifest
            .capabilities
            .iter()
            .filter(|request| request.required || granted.contains(&request.cap))
            .filter_map(|request| use_in_words(&request.cap))
            .collect();
        uses.dedup();
        krate_adapter_android::menu::set_app(Some((
            &manifest.app.name,
            &manifest.app.id,
            &uses,
            &opens,
        )));
        let runtime = match krate_runtime::Runtime::new(&config) {
            Ok(runtime) => runtime,
            Err(err) => {
                log::error!("engine failed to start: {err:#}");
                return;
            }
        };
        // A command-line program prints and ends, and a phone has no
        // terminal: what it printed is kept, and shown once it ends, where
        // before the app flashed and was gone.
        let program = prints_only(&manifest);
        let ran = if program {
            runtime
                .run_bytes_transcribed_for_world(
                    &component,
                    &config,
                    krate_runtime::RuntimeWorld::Cli,
                )
                .map(|(outcome, transcript)| {
                    let code = match &outcome {
                        krate_runtime::RunOutcome::Exited(code) => Some(*code),
                        krate_runtime::RunOutcome::LimitExceeded(_) => None,
                    };
                    show_output(
                        data_root,
                        output_args(&manifest.app.name, code, &transcript),
                    );
                    outcome
                })
        } else {
            runtime.run_bytes_for_world(&component, &config, krate_runtime::RuntimeWorld::Auto)
        };
        krate_adapter_android::menu::set_app(None);
        match ran {
            Ok(outcome) => log::info!("app finished: {outcome:?}"),
            Err(err) => {
                log::error!("app failed: {err:#}");
                notice(
                    data_root,
                    &format!("{} stopped", manifest.app.name),
                    &format!("{err:#}"),
                );
            }
        }
        krate_adapter_android::reminders::set_current_app(None);
        drop(opened);
        // Restart (or Ask again) in Krate's menu: the app closed, so open it
        // again, from the wall, in a fresh process.
        if krate_adapter_android::menu::restart_asked() {
            // The app as it was, blurred, for the sheet to sit over.
            krate_adapter_android::behind::write(&data_root.join("wall").join("behind.rgba"));
            krate_adapter_android::menu::relaunch();
        }
    }

    /// Ask before an app runs, on Krate's permission sheet (Ask.java), and
    /// return the granted capability names, or None for Cancel. The sheet
    /// is the iPhone Player's: the app's icon, "<name>" wants to:, one row
    /// a permission in the validator's plain words with the app's reason,
    /// Allow and open, Cancel. An app that asks for nothing a person is
    /// asked about shows no sheet.
    fn show_wall(
        manifest: &krate_manifest::Manifest,
        hash: &str,
        _data_root: &Path,
    ) -> Option<Vec<String>> {
        let Some(sheet) = crate::run_config::consent_sheet(manifest, hash) else {
            return Some(crate::run_config::granted_without_asking(manifest));
        };
        // Every way the sheet cannot show is logged: one that only returned
        // None read in logcat as the person saying no (K-1207).
        let Some(said) = krate_adapter_android::home::consent(&sheet) else {
            log::error!("the permission sheet could not be shown");
            return None;
        };
        crate::run_config::consent_answer(manifest, &said)
    }

    /// Tell the person why nothing opened, and wait for OK: over Krate's
    /// home while it shows, else on Krate's own card (Ask.java). A failure
    /// that only reached the log looked, on a phone, like the app flashing
    /// and vanishing.
    fn notice(_data_root: &Path, title: &str, message: &str) {
        if krate_adapter_android::home::notice(title, message) {
            return;
        }
        if !krate_adapter_android::home::card(title, message) {
            log::error!("a notice could not be shown: {title}: {message}");
        }
    }

    /// Show what a command-line program printed, on Krate's own page
    /// (Ask.java), until Close.
    fn show_output(_data_root: &Path, args: Vec<String>) {
        if !krate_adapter_android::home::output(&crate::run_config::output_json(&args)) {
            log::error!("the output page could not be shown");
        }
    }

    /// What Krate calls itself to the hub, whose edge refuses requests
    /// without a real user agent.
    const USER_AGENT: &str = concat!("Krate/", env!("CARGO_PKG_VERSION"), " (Android)");

    /// This phone's key for apps' secrets and its organisation key: 32
    /// random bytes made once and kept in Krate's own data, which no other
    /// app can read. Copying an app's secrets file elsewhere carries nothing
    /// usable.
    fn machine_key(data_root: &Path) -> Vec<u8> {
        crate::run_config::machine_key(data_root)
    }

    /// A sentence's first letter in capitals, for a notice's words.
    fn capitalised(words: &str) -> String {
        let mut chars = words.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }

    /// What the person's device list calls this phone: its model, as the
    /// system says it ("SM-S908B"), else "Android phone".
    fn phone_name() -> String {
        static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        NAME.get_or_init(|| {
            let ask = |prop: &str| {
                std::process::Command::new("getprop")
                    .arg(prop)
                    .output()
                    .ok()
                    .and_then(|out| String::from_utf8(out.stdout).ok())
                    .map(|text| text.trim().to_string())
                    .filter(|text| !text.is_empty())
            };
            let maker = ask("ro.product.manufacturer");
            match (maker, ask("ro.product.model")) {
                (Some(maker), Some(model)) if !model.starts_with(&maker) => {
                    format!("{maker} {model}")
                }
                (_, Some(model)) => model,
                _ => "Android phone".to_string(),
            }
        })
        .clone()
    }
}
