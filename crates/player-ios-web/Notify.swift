// Notifications in the Krate Player (IC-1019).
//
// Two kinds, each with its own switch in Account, Notifications:
//
//   From apps   an app's own `ui.notify` and `notifications` calls. WebKit in
//               an app has no web Notification API, so the web Player hands
//               them to this host (crates/adapter-web/player/web/senses.js,
//               the `krateNotify` message), which shows them with
//               UNUserNotificationCenter under the app's name and icon, never
//               the app's own claim of who it is. Replace and take back go by
//               the app's own id. The iPhone is asked the first time an app
//               that holds ui.notify posts, never at launch. The app is told
//               only whether it was shown, never whether anyone saw it or
//               tapped it (F-323). A tap opens that app.
//
//   From Krate  the Player's own, local, off until the person turns them on
//               (guideline 4.5.4): a new version of an app in Library, and,
//               for a signed-in maker, the Store's decision on an app they
//               published. Found on launch and by background refresh against
//               the hub's own routes (/meta/<hash> says whether a newer
//               version exists, /my/apps where each app stands). No push
//               server, nothing sent about the person.

import BackgroundTasks
import UIKit
import UserNotifications
import WebKit

// MARK: - The switches

enum NoticeKind: String, CaseIterable {
    case apps, updates, listings
}

@MainActor enum Notices {
    static let center = UNUserNotificationCenter.current()

    /// From apps is on until turned off: each app's own sheet asked for it.
    /// The Player's own kinds are off until turned on.
    static func on(_ k: NoticeKind) -> Bool {
        let key = "notices.\(k.rawValue)"
        if Settings.d.object(forKey: key) == nil { return k == .apps }
        return Settings.d.bool(forKey: key)
    }
    static func set(_ k: NoticeKind, _ value: Bool) {
        Settings.d.set(value, forKey: "notices.\(k.rawValue)")
        if value && k != .apps { Watch.schedule() }
    }

    /// Apps that have posted, by hash, with their names: each gets its own
    /// switch under From apps.
    static var posters: [String: String] {
        get { (Settings.d.dictionary(forKey: "notices.posters") as? [String: String]) ?? [:] }
        set { Settings.d.set(newValue, forKey: "notices.posters") }
    }
    static var muted: Set<String> {
        get { Set(Settings.d.stringArray(forKey: "notices.muted") ?? []) }
        set { Settings.d.set(Array(newValue).sorted(), forKey: "notices.muted") }
    }

    /// What the iPhone says about Krate's notifications.
    static func status() async -> UNAuthorizationStatus {
        await center.notificationSettings().authorizationStatus
    }

    /// The iPhone's own question, once. True when Krate may show them.
    static func ask() async -> Bool {
        switch await status() {
        case .authorized, .provisional, .ephemeral: return true
        case .denied: return false
        default:
            let yes = (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) ?? false
            print("notify: asked, \(yes ? "allowed" : "declined")")
            return yes
        }
    }

    // MARK: an app's own

    /// The system's identifier for an app's notification: one per id, so a
    /// second post under it replaces the first.
    static func identifier(_ app: AppInfo, _ id: String) -> String {
        id.isEmpty ? "app.\(app.hash).\(UUID().uuidString)" : "app.\(app.hash).\(id)"
    }

    /// Show one of an app's notifications. "ok" when shown, "denied" when
    /// the person said no (to the iPhone, to this app, or to apps here).
    static func post(from app: AppInfo, title: String, body: String, id: String) async -> String {
        guard on(.apps), !muted.contains(app.hash) else {
            print("notify: \(app.name) is switched off")
            return "denied"
        }
        guard await ask() else { return "denied" }
        var p = posters
        if p[app.hash] != app.name {
            p[app.hash] = app.name
            posters = p
        }
        let c = UNMutableNotificationContent()
        // The sender is the app as the hub names it; its own words follow.
        c.title = app.name
        c.subtitle = title
        c.body = body
        c.sound = .default
        c.threadIdentifier = "app.\(app.hash)"
        c.userInfo = ["kind": "app", "hash": app.hash, "name": app.name]
        if let file = await iconFile(app.hash),
           let a = try? UNNotificationAttachment(identifier: "icon", url: file, options: [UNNotificationAttachmentOptionsThumbnailHiddenKey: false]) {
            c.attachments = [a]
        }
        let ident = identifier(app, id)
        do {
            try await center.add(UNNotificationRequest(identifier: ident, content: c, trigger: nil))
            print("notify: shown \(ident.prefix(30))\u{2026} \(app.name): \(title)")
            return "ok"
        } catch {
            print("notify: not shown, \(error.localizedDescription)")
            return "unavailable"
        }
    }

    /// Take back an app's notification under `id`, shown or waiting.
    static func withdraw(from app: AppInfo, id: String) {
        let ident = identifier(app, id)
        center.removeDeliveredNotifications(withIdentifiers: [ident])
        center.removePendingNotificationRequests(withIdentifiers: [ident])
        print("notify: taken back \(ident.prefix(30))\u{2026}")
    }

    /// The app's icon as a file the system can attach, made fresh each
    /// time (the system moves the file it is given).
    static func iconFile(_ hash: String) async -> URL? {
        guard let img = await Pics.get("icon", hash), let png = img.pngData() else { return nil }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("notice-\(UUID().uuidString).png")
        do { try png.write(to: url) } catch { return nil }
        return url
    }

    // MARK: Krate's own

    static func krate(_ ident: String, title: String, body: String, info: [String: String], thread: String) async {
        let c = UNMutableNotificationContent()
        c.title = title
        c.body = body
        c.sound = .default
        c.threadIdentifier = thread
        c.userInfo = info
        if let hash = info["hash"], let file = await iconFile(hash),
           let a = try? UNNotificationAttachment(identifier: "icon", url: file) {
            c.attachments = [a]
        }
        try? await center.add(UNNotificationRequest(identifier: ident, content: c, trigger: nil))
        print("notify: krate \(ident) \(title)")
    }

    // MARK: a tap

    /// A tap that arrived before the window was up waits here.
    static var waiting: [String: Any]?

    static func tapped(_ info: [AnyHashable: Any]) {
        var o: [String: Any] = [:]
        for (k, v) in info { if let k = k as? String { o[k] = v } }
        guard Router.tabs != nil else { waiting = o; return }
        open(o)
    }

    static func open(_ o: [String: Any]) {
        OnboardingVC.shown?.leaveNow()
        let kind = o["kind"] as? String ?? ""
        print("notify: tapped \(kind)")
        switch kind {
        case "app":
            guard let hash = o["hash"] as? String else { return }
            if let running = Router.top as? AppVC, running.app.hash == hash { return }
            Router.open(hash: hash, name: o["name"] as? String ?? "")
        case "update":
            guard let link = o["link"] as? String else { return }
            Router.openUpdate(of: o["hash"] as? String ?? "", link: link)
        case "listing":
            guard let tabs = Router.tabs else { return }
            if Router.top is AppVC { (Router.top as? AppVC)?.close() }
            tabs.selectedIndex = 3
            (tabs.selectedViewController as? UINavigationController)?.popToRootViewController(animated: false)
            (tabs.selectedViewController as? UINavigationController)?.pushViewController(MyAppsVC(), animated: true)
        default: break
        }
    }
}

/// The system's questions about notifications: show them while Krate is
/// in front too, and open what a tap names.
final class NoticeDelegate: NSObject, UNUserNotificationCenterDelegate {
    static let shared = NoticeDelegate()
    func userNotificationCenter(_ c: UNUserNotificationCenter, willPresent n: UNNotification,
                                withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner, .list, .sound])
    }
    func userNotificationCenter(_ c: UNUserNotificationCenter, didReceive r: UNNotificationResponse,
                                withCompletionHandler done: @escaping () -> Void) {
        let info = r.notification.request.content.userInfo
        DispatchQueue.main.async {
            MainActor.assumeIsolated { Notices.tapped(info) }
            done()
        }
    }
}

// MARK: - The web Player's half

/// What the web Player sends for one app: `{op: "show", title, body, id}`
/// or `{op: "withdraw", id}`, answered "ok", "denied" or "unavailable".
/// Only the hub's own page, in its main frame, is heard, and only for an
/// app that declares ui.notify; the page itself has already checked the
/// grant the person gave on the app's sheet (hosts.js).
final class NoticeBridge: NSObject, WKScriptMessageHandlerWithReply {
    static let name = "krateNotify"
    let app: AppInfo
    init(app: AppInfo) { self.app = app }

    func userContentController(_ ucc: WKUserContentController, didReceive m: WKScriptMessage,
                               replyHandler: @escaping (Any?, String?) -> Void) {
        let app = self.app
        let fromHub = m.frameInfo.isMainFrame && m.frameInfo.securityOrigin.host == URL(string: Settings.hub)?.host
        guard fromHub, let o = m.body as? [String: Any], let op = o["op"] as? String else {
            print("notify: refused a message from \(m.frameInfo.securityOrigin.host)")
            return replyHandler("denied", nil)
        }
        let id = String((o["id"] as? String ?? "").prefix(64))
        guard id.isEmpty || id.range(of: "^[A-Za-z0-9_-]{1,64}$", options: .regularExpression) != nil else {
            return replyHandler("denied", nil)
        }
        Task { @MainActor in
            guard await NoticeBridge.declares(app.hash) else {
                print("notify: \(app.name) does not declare ui.notify")
                return replyHandler("denied", nil)
            }
            switch op {
            case "show":
                let title = String((o["title"] as? String ?? "").prefix(256))
                let body = String((o["body"] as? String ?? "").prefix(2048))
                guard !title.trimmingCharacters(in: .whitespaces).isEmpty else { return replyHandler("denied", nil) }
                replyHandler(await Notices.post(from: app, title: title, body: body, id: id), nil)
            case "withdraw":
                if !id.isEmpty { Notices.withdraw(from: app, id: id) }
                replyHandler("ok", nil)
            default:
                replyHandler("denied", nil)
            }
        }
    }

    /// Whether the hub lists ui.notify among what the app asks for, asked
    /// once per app while the Player runs.
    @MainActor static var declared: [String: Bool] = [:]
    @MainActor static func declares(_ hash: String) async -> Bool {
        if let known = declared[hash] { return known }
        guard let (_, o) = try? await Hub.json("/meta/\(hash)"),
              let caps = (o["meta"] as? [String: Any])?["capabilities"] as? [[String: Any]] else { return false }
        let yes = caps.contains { ($0["cap"] as? String ?? "").hasPrefix("ui.notify") }
        declared[hash] = yes
        return yes
    }

    /// Whether this build hands apps' notifications to the iPhone. Guideline
    /// 4.7.2 lets a mini-app host give its apps no native API beyond what
    /// WebKit gives a page without Apple's prior permission, and WebKit in
    /// an app has no Notification. So an App Store build leaves it out until
    /// Apple says yes (store/ios/README.md); a build from Xcode or for the
    /// simulator keeps it, to test. Without it an app's ui.notify is told
    /// "unavailable", as in any browser without notifications.
    static var offered: Bool {
        #if DEBUG || targetEnvironment(simulator)
        return true
        #else
        return false
        #endif
    }

    /// Heard by this app's web view, while it runs.
    @MainActor static func attach(_ web: WKWebView, app: AppInfo) {
        guard offered else { return }
        let ucc = web.configuration.userContentController
        ucc.removeScriptMessageHandler(forName: name, contentWorld: .page)
        ucc.addScriptMessageHandler(NoticeBridge(app: app), contentWorld: .page, name: name)
    }
    @MainActor static func detach(_ web: WKWebView) {
        web.configuration.userContentController.removeScriptMessageHandler(forName: name, contentWorld: .page)
    }
}

// MARK: - Watching the hub for Krate's own

@MainActor enum Watch {
    static let task = "tech.krate.player.refresh"
    static var running = false

    /// Called once, before launch ends, as the system requires.
    static func register() {
        let ok = BGTaskScheduler.shared.register(forTaskWithIdentifier: task, using: nil) { t in
            guard let t = t as? BGAppRefreshTask else { return t.setTaskCompleted(success: false) }
            print("watch: background refresh")
            let work = Task { @MainActor in
                await check(force: true)
                t.setTaskCompleted(success: true)
            }
            t.expirationHandler = { work.cancel() }
            DispatchQueue.main.async { MainActor.assumeIsolated { schedule() } }
        }
        print("watch: registered \(ok)")
    }

    /// The next refresh, when anything is switched on to need one.
    static func schedule() {
        guard Notices.on(.updates) || Notices.on(.listings) else {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: task)
            return
        }
        let r = BGAppRefreshTaskRequest(identifier: task)
        r.earliestBeginDate = Date(timeIntervalSinceNow: 3 * 3600)
        do { try BGTaskScheduler.shared.submit(r); print("watch: refresh asked for") }
        catch { print("watch: refresh not scheduled (\(error.localizedDescription))") }
    }

    /// Look at the hub, at most every half hour unless forced.
    static func check(force: Bool = false) async {
        guard !running else { return }
        let last = Settings.d.double(forKey: "watch.last")
        guard force || Date().timeIntervalSince1970 - last > 1800 else { return }
        guard Notices.on(.updates) || Notices.on(.listings) else { return }
        running = true
        defer { running = false }
        Settings.d.set(Date().timeIntervalSince1970, forKey: "watch.last")
        let allowed = await Notices.status()
        let may = allowed == .authorized || allowed == .provisional || allowed == .ephemeral
        if Notices.on(.updates) { await updates(post: may) }
        if Notices.on(.listings) && Account.shared.signedIn { await listings(post: may) }
    }

    /// Library apps with a newer version: the hub's /meta says so. Each new
    /// version is said once; the Library row says it until opened.
    static var newer: [String: [String: Any]] {
        get { (Settings.d.dictionary(forKey: "watch.newer") as? [String: [String: Any]]) ?? [:] }
        set { Settings.d.set(newValue, forKey: "watch.newer"); Settings.post(.kLibrary) }
    }

    static func updates(post: Bool) async {
        var told = (Settings.d.dictionary(forKey: "watch.told") as? [String: Int]) ?? [:]
        var found = newer
        var said = 0
        for o in Settings.library.prefix(30) {
            if Task.isCancelled { break }
            guard let (_, m) = try? await Hub.json("/meta/\(o.app.hash)"),
                  let v = m["version"] as? [String: Any] else { continue }
            let current = (v["current"] as? NSNumber)?.intValue ?? 0
            guard (v["newer"] as? Bool) == true, let link = v["app_url"] as? String else {
                found[o.app.hash] = nil
                continue
            }
            found[o.app.hash] = ["n": current, "link": link]
            guard told[o.app.hash] ?? 0 < current else { continue }
            told[o.app.hash] = current
            // A first look at many apps says a few, never a flood.
            guard post, said < 3 else { continue }
            said += 1
            await Notices.krate("update.\(o.app.hash)", title: "\(o.app.name) has a new version",
                                body: "Version \(current) is ready. Tap to open it.",
                                info: ["kind": "update", "hash": o.app.hash, "link": link], thread: "updates")
        }
        Settings.d.set(told, forKey: "watch.told")
        newer = found
        print("watch: \(found.count) apps with a newer version, \(said) said")
    }

    /// Where each of the person's published apps stands on the phones'
    /// list; a change is said once. The first look only remembers.
    static func listings(post: Bool) async {
        guard let apps = try? await Mine.load() else { return }
        let before = Settings.d.dictionary(forKey: "watch.standing") as? [String: String]
        var now: [String: String] = [:]
        for app in apps {
            let s = Mine.standing(app)
            let word: String
            switch s {
            case .checking: word = before?[app.key] ?? "checking"
            case .listed: word = "listed"
            case .linkOnly: word = "link"
            case .not(let why): word = "not:" + why
            }
            now[app.key] = word
            guard let before, before[app.key] != word, post else { continue }
            switch s {
            case .listed:
                await Notices.krate("listing.\(app.key)", title: "\(app.name) is in the Store",
                                    body: "People can find it in the Store on their phones now.",
                                    info: ["kind": "listing", "hash": app.iconHash], thread: "listings")
            case .not(let why):
                let w = why.trimmingCharacters(in: .whitespacesAndNewlines)
                await Notices.krate("listing.\(app.key)", title: "\(app.name) isn't on phones yet",
                                    body: w.isEmpty ? "It still opens from its link. Tap to see what it needs." : w.prefix(1).uppercased() + w.dropFirst(),
                                    info: ["kind": "listing", "hash": app.iconHash], thread: "listings")
            default: break
            }
        }
        Settings.d.set(now, forKey: "watch.standing")
        print("watch: \(apps.count) of your apps looked at")
    }
}

// MARK: - Account, Notifications

/// A row with a switch: its words on the left, the switch on the right,
/// read by VoiceOver as one control.
final class SwitchCell: UITableViewCell {
    let toggle = UISwitch()
    var changed: ((Bool) -> Void)?

    init(title: String, detail: String?, on: Bool, enabled: Bool = true, id: String, changed: @escaping (Bool) -> Void) {
        super.init(style: .default, reuseIdentifier: nil)
        self.changed = changed
        var c = UIListContentConfiguration.subtitleCell()
        c.text = title
        c.secondaryText = detail
        c.textProperties.font = kFont(.body)
        c.textProperties.color = enabled ? .kInk : .tertiaryLabel
        c.secondaryTextProperties.font = kFont(.subheadline)
        c.secondaryTextProperties.color = .kInk2
        c.textToSecondaryTextVerticalPadding = 3
        contentConfiguration = c
        backgroundColor = .kPanel
        selectionStyle = .none
        toggle.isOn = on
        toggle.isEnabled = enabled
        toggle.onTintColor = .kAccent
        toggle.accessibilityIdentifier = id
        toggle.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            Haptic.pick()
            self.changed?(self.toggle.isOn)
        }, for: .valueChanged)
        accessoryView = toggle
        isAccessibilityElement = true
        accessibilityLabel = title
        accessibilityHint = detail
        accessibilityTraits = enabled ? .button : [.button, .notEnabled]
        // The whole row is the target, not only the switch drawn at its end.
        accessibilityIdentifier = "tap:" + id
        contentView.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(row)))
    }
    required init?(coder: NSCoder) { nil }

    @objc private func row() {
        guard toggle.isEnabled else { return }
        Haptic.pick()
        toggle.setOn(!toggle.isOn, animated: true)
        changed?(toggle.isOn)
    }

    override var accessibilityValue: String? { get { toggle.isOn ? "On" : "Off" } set {} }
    override func accessibilityActivate() -> Bool {
        guard toggle.isEnabled else { return false }
        toggle.setOn(!toggle.isOn, animated: true)
        changed?(toggle.isOn)
        return true
    }
}

final class NotificationsVC: FormVC {
    var system: UNAuthorizationStatus = .notDetermined
    var watcher: NSObjectProtocol?

    override func viewDidLoad() {
        title = "Notifications"
        super.viewDidLoad()
        watcher = NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.refresh() }
        }
        refresh()
    }
    deinit { if let watcher { NotificationCenter.default.removeObserver(watcher) } }

    func refresh() {
        Task {
            let s = await Notices.status()
            if s != system || sections.isEmpty {
                system = s
                reload()
            }
        }
    }

    /// Turn a kind on: the iPhone is asked first when it never was.
    func turn(_ k: NoticeKind, _ on: Bool) {
        Notices.set(k, on)
        guard on else { return reload() }
        Task {
            let yes = await Notices.ask()
            system = await Notices.status()
            reload()
            if !yes { offInSettings() }
            else { Task { await Watch.check(force: true) } }
        }
    }

    func offInSettings() {
        Router.say("Notifications are off for Krate", "Turn them on in Settings, Notifications, Krate. Then they show here.", actions: [
            UIAlertAction(title: "Open Settings", style: .default) { _ in NotificationsVC.openSystem() },
            UIAlertAction(title: "Not now", style: .cancel),
        ])
    }

    static func openSystem() {
        if let u = URL(string: UIApplication.openNotificationSettingsURLString) { UIApplication.shared.open(u) }
    }

    override func build() -> [FormSection] {
        let state: Row
        switch system {
        case .authorized, .provisional, .ephemeral:
            state = Row(title: "Notifications are on", detail: "Krate shows only the kinds switched on below.",
                        icon: tile("bell.badge.fill", .systemRed), kind: .info, id: "row:notify-state")
        case .denied:
            state = Row(title: "Notifications are off in Settings", detail: "Tap to turn them on for Krate.",
                        icon: tile("bell.slash.fill", .systemGray), kind: .link, id: "row:notify-state") { NotificationsVC.openSystem() }
        default:
            state = Row(title: "Allow notifications", detail: "Your iPhone asks you once. Nothing is sent until you switch a kind on.",
                        icon: tile("bell.fill", .systemRed), kind: .button, id: "row:notify-state") { [weak self] in
                Task {
                    let yes = await Notices.ask()
                    self?.system = await Notices.status()
                    self?.reload()
                    if !yes { self?.offInSettings() }
                }
            }
        }
        var apps = [
            Row(title: "Apps you open", id: "notify:apps", cell: CellBox { [weak self] in
                SwitchCell(title: "Apps you open", detail: "An app that asked on its sheet can tell you things. Each shows its name.",
                           on: Notices.on(.apps), id: "notify:apps") { on in
                    Notices.set(.apps, on)
                    self?.reload(section: 1)
                }
            }),
        ]
        let posters = Notices.posters.sorted { $0.value.localizedCaseInsensitiveCompare($1.value) == .orderedAscending }
        for (i, (hash, name)) in posters.enumerated() {
            apps.append(Row(title: name, id: "notify:app-\(i)", cell: CellBox {
                SwitchCell(title: name, detail: nil, on: !Notices.muted.contains(hash), enabled: Notices.on(.apps), id: "notify:app-\(i)") { on in
                    var m = Notices.muted
                    if on { m.remove(hash) } else { m.insert(hash) }
                    Notices.muted = m
                }
            }))
        }
        let signedIn = Account.shared.signedIn
        let krate = [
            Row(title: "New versions", id: "notify:updates", cell: CellBox { [weak self] in
                SwitchCell(title: "New versions", detail: "When an app in your Library has a new version.",
                           on: Notices.on(.updates), id: "notify:updates") { on in self?.turn(.updates, on) }
            }),
            Row(title: "Your apps in the Store", id: "notify:listings", cell: CellBox { [weak self] in
                SwitchCell(title: "Your apps in the Store",
                           detail: signedIn ? "When an app you published is listed on phones, or held back." : "Sign in to hear about apps you publish.",
                           on: signedIn && Notices.on(.listings), enabled: signedIn, id: "notify:listings") { on in self?.turn(.listings, on) }
            }),
        ]
        var out = [FormSection(rows: [state])]
        if NoticeBridge.offered {
            out.append(FormSection(header: "From apps", footer: posters.isEmpty ? "Apps that send notifications are listed here, each with its own switch." : nil, rows: apps))
        }
        out.append(FormSection(header: "From Krate", footer: "Krate checks now and then, on this iPhone. It never sends advertising.", rows: krate))
        return out
    }
}

extension Router {
    /// The newest version of a Library app, opened in place of the one
    /// kept: its Library row moves to it, with the data and what was
    /// allowed carried over (the web Player keeps an app's data by its id,
    /// not its version).
    static func openUpdate(of hash: String, link: String) {
        guard let url = URL(string: link), let id = linkId(url) else { return }
        NotificationCenter.default.post(name: .kOpening, object: true)
        Task {
            defer { NotificationCenter.default.post(name: .kOpening, object: false) }
            do {
                let fresh = try await Hub.meta(id)
                var lib = Settings.library
                if fresh.hash != hash, var kept = lib.first(where: { $0.app.hash == hash }) {
                    kept.app = fresh
                    lib.removeAll { $0.app.hash == fresh.hash }
                    if let j = lib.firstIndex(where: { $0.app.hash == hash }) { lib[j] = kept }
                    Settings.library = lib
                }
                var n = Watch.newer
                n[hash] = nil
                Watch.newer = n
                print("update: \(fresh.name) \(hash.prefix(8)) -> \(fresh.hash.prefix(8))")
                run(fresh)
            } catch HubError.offline {
                say("Krate can't reach the internet", "Check Wi-Fi or mobile data, then try again.")
            } catch {
                say("The new version didn't open", "Its maker may have taken it down. The version you have still opens.")
            }
        }
    }
}
