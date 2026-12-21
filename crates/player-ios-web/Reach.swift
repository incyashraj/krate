// The ways back into Krate from outside it (IC-1019): the Home Screen's
// quick actions, Spotlight, Siri and the Shortcuts app, the widget's shared
// list, the one review prompt, the Store's last visit kept for when there is
// no connection, and coming back to the tab and page that were left.
//
// Every one of them opens what it names through Router, the same doors a
// tap inside Krate goes through: the age gate, the block list, and each
// app's own sheet, every time (guideline 4.7).

import AppIntents
import CoreSpotlight
import CryptoKit
import StoreKit
import UIKit
import UniformTypeIdentifiers
import WidgetKit

// MARK: - Opening by name from outside

extension Router {
    /// An app by its hash: the Library's own record when it has one (its
    /// name, rating and maker), else the hub's.
    static func open(hash: String, name: String) {
        if let o = Settings.library.first(where: { $0.app.hash == hash }) { return run(o.app) }
        NotificationCenter.default.post(name: .kOpening, object: true)
        Task {
            defer { NotificationCenter.default.post(name: .kOpening, object: false) }
            do { run(try await Hub.meta(hash)) }
            catch HubError.offline { say("Krate can't reach the internet", "Check Wi-Fi or mobile data, then try again.") }
            catch { say("\(name.isEmpty ? "This app" : name) isn't on Krate any more", "Its maker may have taken it down.") }
        }
    }

    /// The Store tab, at its front.
    static func showStore() {
        guard let tabs else { return }
        if let running = top as? AppVC { running.close() }
        else if tabs.presentedViewController != nil { tabs.dismiss(animated: false) }
        tabs.selectedIndex = 1
        (tabs.selectedViewController as? UINavigationController)?.popToRootViewController(animated: false)
    }
}

@MainActor enum Reach {
    /// What arrived (a quick action, an intent) before the window was up.
    static var waiting: [() -> Void] = []
    static var ready = false

    static func whenReady(_ go: @escaping () -> Void) {
        if ready, Router.tabs != nil { go() } else { waiting.append(go) }
    }
    static func nowReady() {
        ready = true
        let w = waiting
        waiting = []
        for go in w { go() }
        if let n = Notices.waiting { Notices.waiting = nil; Notices.open(n) }
    }

    /// krate-player://open/<hash>, krate-player://store and
    /// krate-player://paste: the widget's and the quick actions' doors.
    static func take(_ url: URL) -> Bool {
        guard url.scheme == "krate-player" else { return false }
        switch url.host {
        case "open":
            let hash = url.lastPathComponent
            guard hash.range(of: "^[0-9a-f]{64}$", options: .regularExpression) != nil else { return false }
            whenReady { Router.open(hash: hash, name: "") }
        case "store": whenReady { Router.showStore() }
        case "paste": whenReady { Router.openPasted(UIPasteboard.general.string) }
        default: return false
        }
        return true
    }

    /// Watch the Library: the quick actions, Spotlight, the widget and
    /// Siri's list follow it.
    static func start() {
        NotificationCenter.default.addObserver(forName: .kLibrary, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { soon() }
        }
        soon()
    }

    static var pending: DispatchWorkItem?
    static func soon() {
        pending?.cancel()
        let w = DispatchWorkItem { MainActor.assumeIsolated { refresh() } }
        pending = w
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: w)
    }

    static func refresh() {
        let recent = Array(Settings.library.prefix(8))
        QuickActions.set(recent)
        Spotlight.index(Settings.library)
        Task { await Shared.write(recent) }
        KrateShortcuts.updateAppShortcutParameters()
    }
}

// MARK: - Quick actions on the Home Screen

@MainActor enum QuickActions {
    static func set(_ recent: [Opened]) {
        var items = [
            UIApplicationShortcutItem(type: "store", localizedTitle: "Discover", localizedSubtitle: nil,
                                      icon: UIApplicationShortcutIcon(systemImageName: "square.grid.2x2"), userInfo: nil),
            UIApplicationShortcutItem(type: "paste", localizedTitle: "Open the link you copied", localizedSubtitle: nil,
                                      icon: UIApplicationShortcutIcon(systemImageName: "doc.on.clipboard"), userInfo: nil),
        ]
        for o in recent.prefix(3) {
            items.append(UIApplicationShortcutItem(type: "app", localizedTitle: o.app.name, localizedSubtitle: "Recently opened",
                                                   icon: UIApplicationShortcutIcon(systemImageName: categorySymbol(o.app.category)),
                                                   userInfo: ["hash": o.app.hash as NSString, "name": o.app.name as NSString]))
        }
        UIApplication.shared.shortcutItems = items
    }

    static func perform(_ item: UIApplicationShortcutItem) -> Bool {
        print("quick: \(item.type) \(item.localizedTitle)")
        OnboardingVC.shown?.leaveNow()
        switch item.type {
        case "store": Reach.whenReady { Router.showStore() }
        case "paste": Reach.whenReady { Router.openPasted(UIPasteboard.general.string) }
        case "app":
            guard let hash = item.userInfo?["hash"] as? String else { return false }
            let name = item.userInfo?["name"] as? String ?? ""
            Reach.whenReady { Router.open(hash: hash, name: name) }
        default: return false
        }
        return true
    }
}

// MARK: - Spotlight

@MainActor enum Spotlight {
    static let domain = "library"
    static var last: [String] = []

    /// Every Library app, by name, summary and icon; a tap opens it.
    static func index(_ library: [Opened]) {
        let key = library.map { "\($0.app.hash)\($0.app.name)" }
        guard key != last, CSSearchableIndex.isIndexingAvailable() else { return }
        last = key
        Task {
            var items: [CSSearchableItem] = []
            for o in library.prefix(200) {
                let a = CSSearchableItemAttributeSet(contentType: .content)
                a.title = o.app.name
                a.displayName = o.app.name
                a.contentDescription = o.app.summary.isEmpty ? "Opens in Krate" : o.app.summary
                a.keywords = ["Krate", o.app.categoryWord, o.app.author].filter { !$0.isEmpty }
                a.lastUsedDate = o.at
                if let img = await Pics.get("icon", o.app.hash) { a.thumbnailData = img.pngData() }
                items.append(CSSearchableItem(uniqueIdentifier: o.app.hash, domainIdentifier: domain, attributeSet: a))
            }
            let index = CSSearchableIndex.default()
            do {
                try await index.deleteSearchableItems(withDomainIdentifiers: [domain])
                if !items.isEmpty { try await index.indexSearchableItems(items) }
                print("spotlight: \(items.count) apps")
            } catch {
                last = []
                print("spotlight: not indexed (\(error.localizedDescription))")
            }
        }
    }

    static func take(_ activity: NSUserActivity) -> Bool {
        guard activity.activityType == CSSearchableItemActionType,
              let hash = activity.userInfo?[CSSearchableItemActivityIdentifier] as? String else { return false }
        print("spotlight: open \(hash.prefix(12))")
        Reach.whenReady { Router.open(hash: hash, name: "") }
        return true
    }
}

// MARK: - The widget's list (App Group)

/// What the widget extension reads (crates/player-ios-web/widget): the
/// recently opened apps and their icons, in the App Group both share.
enum Shared {
    static let group = "group.tech.krate.player"
    static var folder: URL? { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) }

    struct Recent: Codable { var hash: String; var name: String; var category: String; var icon: String? }

    @MainActor static func write(_ recent: [Opened]) async {
        guard let folder else { print("widget: no shared folder"); return }
        let icons = folder.appendingPathComponent("icons", isDirectory: true)
        try? FileManager.default.createDirectory(at: icons, withIntermediateDirectories: true)
        var out: [Recent] = []
        for o in recent {
            var name: String?
            let file = icons.appendingPathComponent("\(o.app.hash).png")
            if FileManager.default.fileExists(atPath: file.path) { name = file.lastPathComponent }
            else if let img = await Pics.get("icon", o.app.hash) {
                let side: CGFloat = 180
                let r = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: { let f = UIGraphicsImageRendererFormat(); f.scale = 1; return f }())
                let small = r.pngData { _ in img.draw(in: CGRect(x: 0, y: 0, width: side, height: side)) }
                if (try? small.write(to: file)) != nil { name = file.lastPathComponent }
            }
            out.append(Recent(hash: o.app.hash, name: o.app.name, category: o.app.categoryWord, icon: name))
        }
        let data = try? JSONEncoder().encode(out)
        let list = folder.appendingPathComponent("recents.json")
        let old = try? Data(contentsOf: list)
        guard data != old else { return }
        try? data?.write(to: list, options: .atomic)
        // Icons no longer in the list go.
        let keep = Set(out.compactMap(\.icon))
        for f in (try? FileManager.default.contentsOfDirectory(atPath: icons.path)) ?? [] where !keep.contains(f) {
            try? FileManager.default.removeItem(at: icons.appendingPathComponent(f))
        }
        WidgetCenter.shared.reloadAllTimelines()
        print("widget: \(out.count) recent apps shared")
    }
}

// MARK: - Siri, Spotlight's actions and the Shortcuts app

struct LibraryApp: AppEntity {
    static var typeDisplayRepresentation: TypeDisplayRepresentation = "Krate app"
    static var defaultQuery = LibraryQuery()
    var id: String
    var name: String
    var summary: String
    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(name)", subtitle: summary.isEmpty ? nil : "\(summary)")
    }
    init(_ o: Opened) {
        id = o.app.hash
        name = o.app.name
        summary = o.app.summary
    }
}

struct LibraryQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [LibraryApp] {
        let all = Settings.library
        return identifiers.compactMap { id in all.first { $0.app.hash == id }.map(LibraryApp.init) }
    }
    func entities(matching string: String) async throws -> [LibraryApp] {
        let q = string.lowercased()
        return Settings.library.filter { $0.app.name.lowercased().contains(q) }.map(LibraryApp.init)
    }
    func suggestedEntities() async throws -> [LibraryApp] { Settings.library.prefix(20).map(LibraryApp.init) }
}

struct OpenLibraryAppIntent: AppIntent {
    static var title: LocalizedStringResource = "Open an app in Krate"
    static var description = IntentDescription("Opens an app from your Krate Library. It asks what it may do first, as always.")
    static var openAppWhenRun = true

    @Parameter(title: "App") var app: LibraryApp

    static var parameterSummary: some ParameterSummary { Summary("Open \(\.$app) in Krate") }

    init() {}
    init(app: LibraryApp) { self.app = app }

    @MainActor func perform() async throws -> some IntentResult {
        let hash = app.id, name = app.name
        print("intent: open \(name)")
        Reach.whenReady { Router.open(hash: hash, name: name) }
        return .result()
    }
}

struct OpenStoreIntent: AppIntent {
    static var title: LocalizedStringResource = "Discover apps in Krate"
    static var description = IntentDescription("Shows Discover, where every app is checked before it's listed.")
    static var openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        print("intent: store")
        Reach.whenReady { Router.showStore() }
        return .result()
    }
}

struct KrateShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: OpenLibraryAppIntent(), phrases: [
            "Open \(\.$app) in \(.applicationName)",
            "Start \(\.$app) in \(.applicationName)",
            // Without the app named, so the tile shows in Shortcuts and
            // asks which app when it runs.
            "Open an app in \(.applicationName)",
        ], shortTitle: "Open an app", systemImageName: "square.stack")
        AppShortcut(intent: OpenStoreIntent(), phrases: [
            "Discover apps in \(.applicationName)",
            "Open Discover in \(.applicationName)",
        ], shortTitle: "Discover apps", systemImageName: "square.grid.2x2")
    }
    static var shortcutTileColor: ShortcutTileColor = .blue
}

// MARK: - The one review prompt

/// Apple's own prompt, asked only after five good opens on three different
/// days, once per version, and only back on Krate's own screens after an
/// app closes: never over a running app, never at launch.
@MainActor enum Review {
    static var version: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "" }

    /// An app that opened, showed itself and was used a while.
    static func good() {
        let d = Settings.d
        d.set(d.integer(forKey: "review.good") + 1, forKey: "review.good")
        let day = ISO8601DateFormatter.string(from: Date(), timeZone: .current, formatOptions: [.withFullDate])
        var days = Set(d.stringArray(forKey: "review.days") ?? [])
        days.insert(day)
        d.set(Array(days.sorted().suffix(10)), forKey: "review.days")
        print("review: \(d.integer(forKey: "review.good")) good opens on \(days.count) days")
    }

    static var due: Bool {
        let d = Settings.d
        return d.integer(forKey: "review.good") >= 5 && (d.stringArray(forKey: "review.days") ?? []).count >= 3
            && d.string(forKey: "review.asked") != version
    }

    static func maybeAsk() {
        guard due, let scene = Router.tabs?.view.window?.windowScene, Router.top === Router.tabs else { return }
        Settings.d.set(version, forKey: "review.asked")
        print("review: asked for version \(version)")
        AppStore.requestReview(in: scene)
    }
}

// MARK: - The last visit, for when there is no connection

/// The Store's answers and pictures as last seen, on disk in Caches. When
/// the hub is out of reach a page shows its last visit, and says so.
enum OfflineCopy {
    static let lock = NSLock()
    nonisolated(unsafe) static var stale = Set<String>()

    static var folder: URL {
        let f = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("last-visit", isDirectory: true)
        try? FileManager.default.createDirectory(at: f, withIntermediateDirectories: true)
        return f
    }
    static func file(_ key: String) -> URL {
        let name = SHA256.hash(data: Data(key.utf8)).prefix(16).map { String(format: "%02x", $0) }.joined()
        return folder.appendingPathComponent(name)
    }
    static func keep(_ key: String, _ data: Data) {
        try? data.write(to: file(key), options: .atomic)
        lock.lock(); stale.remove(key); lock.unlock()
    }
    static func read(_ key: String) -> Data? {
        guard let d = try? Data(contentsOf: file(key)) else { return nil }
        lock.lock(); stale.insert(key); lock.unlock()
        return d
    }
    /// Whether the last answer for a path that starts so came from disk.
    static func isStale(_ prefix: String) -> Bool {
        lock.lock(); defer { lock.unlock() }
        return stale.contains { $0.hasPrefix(Settings.hub + prefix) }
    }

    /// A picture's bytes: the hub's, kept; else the kept copy.
    static func picture(_ url: URL) async -> Data? {
        if let (data, response) = try? await URLSession.shared.data(from: url), (response as? HTTPURLResponse)?.statusCode == 200 {
            try? data.write(to: file(url.absoluteString), options: .atomic)
            return data
        }
        return try? Data(contentsOf: file(url.absoluteString))
    }
}

/// The quiet line over a page shown from its last visit.
@MainActor func offlineLine() -> UIView {
    let icon = UIImageView(image: UIImage(systemName: "wifi.slash", withConfiguration: UIImage.SymbolConfiguration(textStyle: .footnote)))
    icon.tintColor = .kInk2
    icon.setContentHuggingPriority(.required, for: .horizontal)
    let words = label("Offline, showing your last visit", .footnote, .medium, color: .kInk2, lines: 0)
    words.adjustsFontForContentSizeCategory = true
    let row = UIStackView(arrangedSubviews: [icon, words])
    row.spacing = 6
    row.alignment = .center
    row.isAccessibilityElement = true
    row.accessibilityLabel = "Offline, showing your last visit"
    row.accessibilityIdentifier = "offline-line"
    return row
}

final class OfflineCell: UICollectionViewCell {
    override init(frame: CGRect) {
        super.init(frame: frame)
        let line = offlineLine()
        line.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(line)
        NSLayoutConstraint.activate([
            line.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 2),
            line.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            line.trailingAnchor.constraint(lessThanOrEqualTo: contentView.trailingAnchor),
            line.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -10),
        ])
    }
    required init?(coder: NSCoder) { nil }
}

// MARK: - Coming back where you were

/// The tab and the page in it, kept as Krate goes to the background and
/// brought back when it starts again cold.
@MainActor enum Resume {
    static func save() {
        guard let tabs = Router.tabs else { return }
        var o: [String: Any] = ["tab": tabs.selectedIndex]
        let top = (tabs.selectedViewController as? UINavigationController)?.topViewController
        switch top {
        case let p as StorePageVC: o["page"] = "app"; o["id"] = p.app.id; o["name"] = p.app.name
        case let m as MakerVC: o["page"] = "maker"; o["id"] = m.maker.id; o["name"] = m.maker.name
        case let l as AppListVC: o["page"] = "list"; o["id"] = l.category; o["name"] = l.title ?? ""
        case is MyAppsVC: o["page"] = "mine"
        case is NotificationsVC: o["page"] = "notifications"
        default: break
        }
        Settings.d.set(o, forKey: "resume")
    }

    static func restore(_ tabs: UITabBarController) {
        guard let o = Settings.d.dictionary(forKey: "resume"), let tab = o["tab"] as? Int,
              (0..<(tabs.viewControllers?.count ?? 0)).contains(tab) else { return }
        tabs.selectedIndex = tab
        guard let nav = tabs.selectedViewController as? UINavigationController else { return }
        let id = o["id"] as? String ?? "", name = o["name"] as? String ?? ""
        var page: UIViewController?
        switch o["page"] as? String {
        case "app" where !id.isEmpty: page = StorePageVC(info: AppInfo(hash: id, name: name))
        case "maker" where !id.isEmpty: page = MakerVC(StoreMaker(id: id, name: name))
        case "list": page = AppListVC(title: name, category: id)
        case "mine" where Account.shared.signedIn: page = MyAppsVC()
        case "notifications": page = NotificationsVC()
        default: break
        }
        if let page { nav.pushViewController(page, animated: false) }
        print("resume: tab \(tab) \(o["page"] as? String ?? "-")")
    }
}
