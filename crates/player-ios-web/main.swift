// The Krate Player for the App Store (IC-1015): a mini-app host under
// guideline 4.7. It runs every Krate app in WebKit through the web Player
// (crates/adapter-web/player/web, served by the hub at /run/<hash>), and
// does nothing WebKit cannot do itself.
//
// What 4.7 asks of a host, and where it is here:
//   4.7.1  filter, report and block   -- the age setting, Report on every
//          app's menu (the hub's /report/app/<hash>), Block its publisher.
//   4.7.3  consent every time         -- the web Player's own permission
//          sheet opens before every app; nothing is remembered.
//   4.7.4  an index of the mini apps  -- the Apps tab: a plain list with
//          search and a few categories, an Open button. No charts, ranks
//          or paid places.
//   4.7.5  an age gate                -- apps rated above the person's
//          setting are left out of the list and refused at a link.
//
// Built without Xcode: scripts/package-ios-web-player.sh.

import UIKit
import WebKit

// MARK: - Settings

enum Settings {
    static let ages = ["4+", "9+", "13+", "16+", "18+"]
    /// The hub; a launch argument `-hub <url>` points it at a local one.
    static var hub: String {
        if let i = CommandLine.arguments.firstIndex(of: "-hub"), i + 1 < CommandLine.arguments.count {
            return CommandLine.arguments[i + 1]
        }
        return UserDefaults.standard.string(forKey: "hub") ?? "https://hub.krate.tech"
    }
    static var age: String {
        get { UserDefaults.standard.string(forKey: "age") ?? "13+" }
        set { UserDefaults.standard.set(newValue, forKey: "age") }
    }
    static var blocked: [String] {
        get { UserDefaults.standard.stringArray(forKey: "blocked") ?? [] }
        set { UserDefaults.standard.set(newValue, forKey: "blocked") }
    }
    static func allows(_ rating: String) -> Bool {
        (Int(rating.dropLast()) ?? 18) <= (Int(age.dropLast()) ?? 13)
    }
}

// MARK: - The index

struct Listed: Decodable {
    let url: String
    let hash: String
    let name: String
    let summary: String
    let category: String
    let age: String
    let author: String
    let data: [String]?
}

struct IndexAnswer: Decodable { let apps: [Listed] }

let categories: [(String, String)] = [
    ("", "All"), ("games", "Games"), ("productivity", "Productivity"), ("tools", "Tools"),
    ("media", "Media"), ("learning", "Learning"), ("apps", "Other"),
]

final class AppCell: UITableViewCell {
    let open = UIButton(type: .system)
    var onOpen: (() -> Void)?
    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .subtitle, reuseIdentifier: reuseIdentifier)
        var config = UIButton.Configuration.gray()
        config.title = "Open"
        config.cornerStyle = .capsule
        open.configuration = config
        open.addAction(UIAction { [weak self] _ in self?.onOpen?() }, for: .primaryActionTriggered)
        open.sizeToFit()
        accessoryView = open
        textLabel?.font = .preferredFont(forTextStyle: .headline)
        detailTextLabel?.numberOfLines = 0
        detailTextLabel?.textColor = .secondaryLabel
    }
    required init?(coder: NSCoder) { nil }
}

final class IndexVC: UITableViewController, UISearchResultsUpdating {
    var apps: [Listed] = []
    var category = ""
    var query = ""
    let search = UISearchController(searchResultsController: nil)
    let shelf = UISegmentedControl(items: categories.map { $0.1 })
    let empty = UILabel()

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Apps"
        navigationController?.navigationBar.prefersLargeTitles = true
        search.searchResultsUpdater = self
        search.obscuresBackgroundDuringPresentation = false
        search.searchBar.placeholder = "Search apps"
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false
        tableView.register(AppCell.self, forCellReuseIdentifier: "app")
        shelf.selectedSegmentIndex = 0
        shelf.apportionsSegmentWidthsByContent = true
        shelf.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            self.category = categories[self.shelf.selectedSegmentIndex].0
            self.load()
        }, for: .valueChanged)
        let scroll = UIScrollView(frame: CGRect(x: 0, y: 0, width: view.bounds.width, height: 44))
        scroll.showsHorizontalScrollIndicator = false
        shelf.frame.origin = CGPoint(x: 16, y: 6)
        shelf.sizeToFit()
        scroll.addSubview(shelf)
        scroll.contentSize = CGSize(width: shelf.frame.width + 32, height: 44)
        tableView.tableHeaderView = scroll
        empty.textAlignment = .center
        empty.numberOfLines = 0
        empty.textColor = .secondaryLabel
        refreshControl = UIRefreshControl()
        refreshControl?.addAction(UIAction { [weak self] _ in self?.load() }, for: .valueChanged)
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            title: "You", image: UIImage(systemName: "person.crop.circle"), primaryAction: nil,
            menu: youMenu())
        load()
    }

    // Back from an app: a report or a block there changes the list.
    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        if isMovingToParent == false { load() }
    }

    func youMenu() -> UIMenu {
        let ages = Settings.ages.map { a in
            UIAction(title: "Show apps up to \(a)", state: a == Settings.age ? .on : .off) { [weak self] _ in
                Settings.age = a
                self?.navigationItem.rightBarButtonItem?.menu = self?.youMenu()
                self?.load()
            }
        }
        let blocked = Settings.blocked.map { who in
            UIAction(title: "Unblock \(who)") { [weak self] _ in
                Settings.blocked.removeAll { $0 == who }
                self?.navigationItem.rightBarButtonItem?.menu = self?.youMenu()
                self?.load()
            }
        }
        return UIMenu(children: [
            UIMenu(title: "Age", options: .displayInline, children: ages),
            UIMenu(title: blocked.isEmpty ? "No one blocked" : "Blocked", options: .displayInline,
                   children: blocked.isEmpty ? [UIAction(title: "No one blocked", attributes: .disabled) { _ in }] : blocked),
        ])
    }

    func updateSearchResults(for controller: UISearchController) {
        let q = controller.searchBar.text ?? ""
        if q == query { return }
        query = q
        load()
    }

    func load() {
        var parts = URLComponents(string: Settings.hub + "/phone/apps")!
        parts.queryItems = [
            URLQueryItem(name: "age", value: Settings.age),
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "category", value: category),
        ]
        URLSession.shared.dataTask(with: parts.url!) { [weak self] data, _, error in
            let answer = data.flatMap { try? JSONDecoder().decode(IndexAnswer.self, from: $0) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.refreshControl?.endRefreshing()
                let blocked = Set(Settings.blocked)
                self.apps = (answer?.apps ?? []).filter { !blocked.contains($0.author) && Settings.allows($0.age) }
                self.empty.text = error != nil
                    ? "Krate's list is out of reach right now. Pull down to try again."
                    : (self.query.isEmpty ? "No apps here yet." : "No apps match \u{201C}\(self.query)\u{201D}.")
                self.tableView.backgroundView = self.apps.isEmpty ? self.empty : nil
                self.tableView.reloadData()
                print("index: \(self.apps.count) apps, age \(Settings.age), category \(self.category.isEmpty ? "all" : self.category), q \(self.query)")
            }
        }.resume()
    }

    override func tableView(_ t: UITableView, numberOfRowsInSection s: Int) -> Int { apps.count }
    override func tableView(_ t: UITableView, cellForRowAt i: IndexPath) -> UITableViewCell {
        let cell = t.dequeueReusableCell(withIdentifier: "app", for: i) as! AppCell
        let app = apps[i.row]
        cell.textLabel?.text = app.name
        cell.detailTextLabel?.text = "\(app.summary)\n\(app.age) · \(app.author)"
        cell.onOpen = { [weak self] in self?.openApp(app) }
        cell.open.accessibilityLabel = "Open \(app.name)"
        return cell
    }
    override func tableView(_ t: UITableView, didSelectRowAt i: IndexPath) {
        t.deselectRow(at: i, animated: true)
        openApp(apps[i.row])
    }

    func openApp(_ app: Listed) {
        navigationController?.pushViewController(
            AppVC(hash: app.hash, name: app.name, author: app.author, age: app.age), animated: true)
    }
}

// MARK: - One app, in WebKit

final class AppVC: UIViewController, WKUIDelegate {
    let appHash: String
    let name: String
    let author: String
    let age: String
    var web: WKWebView!

    init(hash: String, name: String, author: String, age: String) {
        self.appHash = hash
        self.name = name
        self.author = author
        self.age = age
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func loadView() {
        let config = WKWebViewConfiguration()
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = []
        // The hub's run page reads this and leaves the bar, footer and its
        // own Report to this host (K-1446). "Mobile/15E148" is what Safari
        // carries there, kept so the page still reads as a phone.
        config.applicationNameForUserAgent = "Mobile/15E148 KratePlayer/1"
        web = WKWebView(frame: .zero, configuration: config)
        web.uiDelegate = self
        web.isInspectable = true
        view = web
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = name
        navigationItem.largeTitleDisplayMode = .never
        // The app starts below the bar, never under it.
        edgesForExtendedLayout = []
        view.backgroundColor = .systemBackground
        let bar = UINavigationBarAppearance()
        bar.configureWithDefaultBackground()
        navigationItem.standardAppearance = bar
        navigationItem.scrollEdgeAppearance = bar
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            title: "More", image: UIImage(systemName: "ellipsis.circle"), primaryAction: nil, menu: menu())
        // The age gate at the door, for an app reached by a link.
        guard Settings.allows(age) else {
            let note = UILabel()
            note.text = "\(name) is rated \(age). Your setting shows apps up to \(Settings.age); change it under You."
            note.numberOfLines = 0
            note.textAlignment = .center
            note.textColor = .secondaryLabel
            view = note
            print("gate: \(name) \(age) over \(Settings.age)")
            return
        }
        web.load(URLRequest(url: URL(string: "\(Settings.hub)/run/\(appHash)")!))
        print("open: \(name) \(appHash.prefix(12))")
    }

    func menu() -> UIMenu {
        let reasons = [("scam", "It is a scam"), ("harmful", "It is harmful or offensive"),
                       ("copyright", "It copies someone else's work"), ("other", "Something else")]
        let report = UIMenu(title: "Report \(name)", image: UIImage(systemName: "flag"),
                            children: reasons.map { why, words in
            UIAction(title: words) { [weak self] _ in self?.report(why) }
        })
        let block = UIAction(title: author.isEmpty ? "Block this publisher" : "Block \(author)",
                             image: UIImage(systemName: "hand.raised"), attributes: .destructive) { [weak self] _ in
            guard let self else { return }
            if !self.author.isEmpty && !Settings.blocked.contains(self.author) {
                Settings.blocked.append(self.author)
            }
            print("block: \(self.author)")
            self.navigationController?.popToRootViewController(animated: true)
            (self.navigationController?.viewControllers.first as? IndexVC)?.load()
        }
        return UIMenu(children: [report, block])
    }

    func report(_ why: String) {
        var request = URLRequest(url: URL(string: "\(Settings.hub)/report/app/\(appHash)")!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "content-type")
        request.httpBody = try? JSONSerialization.data(withJSONObject: ["why": why, "note": "from the iPhone Player"])
        URLSession.shared.dataTask(with: request) { [weak self] _, response, _ in
            let ok = (response as? HTTPURLResponse)?.statusCode == 200
            print("report: \(why) \(ok ? "sent" : "failed")")
            DispatchQueue.main.async {
                let alert = UIAlertController(
                    title: ok ? "Thanks, Krate will look at it" : "The report did not send",
                    message: ok ? "It is off the list while Krate reviews it." : "Check the connection and try again.",
                    preferredStyle: .alert)
                alert.addAction(UIAlertAction(title: "OK", style: .default))
                self?.present(alert, animated: true)
            }
        }.resume()
    }

    // Camera and microphone: the web Player's own sheet asked already, and
    // iOS asks once more for the app. Nothing is granted silently.
    func webView(_ w: WKWebView, requestMediaCapturePermissionFor o: WKSecurityOrigin,
                 initiatedByFrame f: WKFrameInfo, type: WKMediaCaptureType,
                 decisionHandler: @escaping (WKPermissionDecision) -> Void) {
        decisionHandler(.prompt)
    }
}

// MARK: - Links

/// The app a link names: krate.tech/a/<id>, hub.krate.tech/a/<id> or
/// /run/<64hex>, or the same as krate://hub.krate.tech/a/<id>.
func linkId(_ url: URL) -> String? {
    let parts = url.path.split(separator: "/").map(String.init)
    guard parts.count == 2, ["a", "run"].contains(parts[0]) else { return nil }
    let id = parts[1].lowercased()
    let hex = { (s: Substring) in s.allSatisfy { $0.isHexDigit } }
    if id.count == 64 && hex(Substring(id)) { return id }
    if parts[0] == "a" && id.count == 12 && id.hasPrefix("v") && hex(id.dropFirst()) { return id }
    return nil
}

struct MetaAnswer: Decodable {
    struct Meta: Decodable {
        let name: String?
        let author: String?
        let phone: Phone?
    }
    struct Phone: Decodable { let age: String? }
    let id: String
    let meta: Meta
}

final class AD: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    var nav: UINavigationController!

    func application(_ a: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        nav = UINavigationController(rootViewController: IndexVC(style: .insetGrouped))
        window = UIWindow(frame: UIScreen.main.bounds)
        window!.rootViewController = nav
        window!.makeKeyAndVisible()
        return true
    }

    // Universal links: krate.tech/a/ and hub.krate.tech/run/ (associated
    // domains, served by the hub's apple-app-site-association).
    func application(_ a: UIApplication, continue activity: NSUserActivity,
                     restorationHandler: @escaping ([UIUserActivityRestoring]?) -> Void) -> Bool {
        guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL else { return false }
        return openLink(url)
    }

    func application(_ a: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any] = [:]) -> Bool {
        openLink(url)
    }

    func openLink(_ url: URL) -> Bool {
        guard let id = linkId(url) else { return false }
        // Who made it and its rating, so the gate and Block work for a link too.
        URLSession.shared.dataTask(with: URL(string: "\(Settings.hub)/meta/\(id)")!) { [weak self] data, _, _ in
            let meta = data.flatMap { try? JSONDecoder().decode(MetaAnswer.self, from: $0) }
            DispatchQueue.main.async {
                guard let self, let meta else { return }
                self.nav.popToRootViewController(animated: false)
                self.nav.pushViewController(
                    AppVC(hash: meta.id, name: meta.meta.name ?? "App", author: meta.meta.author ?? "",
                          age: meta.meta.phone?.age ?? "18+"),
                    animated: true)
            }
        }.resume()
        print("link: \(id)")
        return true
    }
}

setvbuf(stdout, nil, _IOLBF, 0)
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AD.self))
