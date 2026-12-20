// The Krate Player for the App Store (IC-1015): a mini-app host under
// guideline 4.7. It runs every Krate app in WebKit through the web Player
// (crates/adapter-web/player/web, served by the hub at /run/<hash>), and
// does nothing WebKit cannot do itself.
//
// What 4.7 asks of a host, and where it is here:
//   4.7.1  filter, report and block   -- the age setting, Report in
//          Krate's menu (touch and hold the top) over every app, sent to
//          the hub's /report/app/<hash>, and Block its publisher there.
//   4.7.3  consent every time         -- the web Player's own permission
//          sheet opens before every app; nothing is remembered.
//   4.7.4  an index of the mini apps  -- the Apps tab: a plain list with
//          search and a few categories, an Open button. No charts, ranks
//          or paid places.
//   4.7.5  an age gate                -- apps rated above the person's
//          setting are left out of the list and refused at a link.
//
// Built without Xcode: scripts/package-ios-web-player.sh.

import CryptoKit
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
        get { UserDefaults.standard.string(forKey: "age") ?? "18+" }
        set { UserDefaults.standard.set(newValue, forKey: "age") }
    }
    static var blocked: [String] {
        get { UserDefaults.standard.stringArray(forKey: "blocked") ?? [] }
        set { UserDefaults.standard.set(newValue, forKey: "blocked") }
    }
    /// An app with no declared rating (published before declarations) is
    /// not held back; the phone list only shows declared apps anyway.
    static func allows(_ rating: String) -> Bool {
        guard let rated = Int(rating.dropLast()) else { return true }
        return rated <= (Int(age.dropLast()) ?? 18)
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
            AppVC(hash: app.hash, name: app.name, author: app.author, age: app.age, uses: app.data ?? []), animated: true)
    }
}

// MARK: - One app, in WebKit

/// One app, full screen, the way the other Krate Players run one: no bar
/// over it, and Krate's menu under the clock -- touch and hold the top --
/// with Close, Restart, Share, Access and Report (Report carries Block).
/// A grab bar and, the first three times, "Touch and hold the top for
/// Krate's menu" show as an app opens, then fade (crates/adapter-ios
/// uikit_native.rs show_grab, Menu.java showGrab).
final class AppVC: UIViewController, WKUIDelegate, UIGestureRecognizerDelegate {
    let appHash: String
    let name: String
    let author: String
    let age: String
    /// What it does with a person's data, from its declaration.
    let uses: [String]
    var web: WKWebView!
    /// The strip under the clock that holds Krate's menu.
    let band = UIView()
    static let bandBelowClock: CGFloat = 20
    var menuShade: UIView?

    init(hash: String, name: String, author: String, age: String, uses: [String] = []) {
        self.appHash = hash
        self.name = name
        self.author = author
        self.age = age
        self.uses = uses
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func loadView() {
        let root = UIView()
        root.backgroundColor = .black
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
        web.translatesAutoresizingMaskIntoConstraints = false
        band.translatesAutoresizingMaskIntoConstraints = false
        band.isAccessibilityElement = true
        band.accessibilityLabel = "Krate's menu"
        band.accessibilityHint = "Touch and hold for Close, Restart, Share, Access and Report"
        band.accessibilityTraits = .button
        root.addSubview(web)
        root.addSubview(band)
        // The app keeps out of the band under the clock, as on the native
        // Players: the hold there is Krate's, never the app's.
        NSLayoutConstraint.activate([
            band.topAnchor.constraint(equalTo: root.topAnchor),
            band.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            band.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            band.bottomAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor, constant: AppVC.bandBelowClock),
            web.topAnchor.constraint(equalTo: band.bottomAnchor),
            web.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            web.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(held(_:)))
        hold.minimumPressDuration = 0.5
        hold.allowableMovement = 14
        band.addGestureRecognizer(hold)
        view = root
    }

    override var prefersStatusBarHidden: Bool { false }
    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        navigationController?.setNavigationBarHidden(Settings.allows(age), animated: animated)
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        navigationController?.setNavigationBarHidden(false, animated: animated)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = name
        navigationItem.largeTitleDisplayMode = .never
        // The age gate at the door, for an app reached by a link. No app
        // runs, so the bar and its back button stay.
        guard Settings.allows(age) else {
            let note = UILabel()
            note.text = "\(name) is rated \(age), and this phone only opens apps rated up to \(Settings.age). Whoever looks after this phone can change that in Krate's settings."
            note.numberOfLines = 0
            note.textAlignment = .center
            note.textColor = .secondaryLabel
            note.backgroundColor = .systemBackground
            view = note
            print("gate: \(name) \(age) over \(Settings.age)")
            return
        }
        web.load(URLRequest(url: URL(string: "\(Settings.hub)/run/\(appHash)")!))
        print("open: \(name) \(appHash.prefix(12))")
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if Settings.allows(age) { showGrab() }
    }

    @objc func held(_ g: UILongPressGestureRecognizer) {
        if g.state == .began { showMenu() }
    }

    // MARK: the grab bar and the hint

    func showGrab() {
        let box = UIStackView()
        box.axis = .vertical
        box.alignment = .center
        box.spacing = 8
        box.isUserInteractionEnabled = false
        box.translatesAutoresizingMaskIntoConstraints = false
        let pill = UIView()
        pill.backgroundColor = UIColor(white: 0.55, alpha: 0.85)
        pill.layer.cornerRadius = 2.5
        pill.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([pill.widthAnchor.constraint(equalToConstant: 36),
                                     pill.heightAnchor.constraint(equalToConstant: 5)])
        box.addArrangedSubview(pill)
        let shown = UserDefaults.standard.integer(forKey: "krate-menu-hints")
        if shown < 3 {
            UserDefaults.standard.set(shown + 1, forKey: "krate-menu-hints")
            let hint = PaddedLabel()
            hint.text = "Touch and hold the top for Krate's menu"
            hint.font = .systemFont(ofSize: 13)
            hint.textColor = .white
            hint.backgroundColor = UIColor(white: 0, alpha: 0.72)
            hint.layer.cornerRadius = 15
            hint.clipsToBounds = true
            box.addArrangedSubview(hint)
            print("hint: shown \(shown + 1)")
        }
        view.addSubview(box)
        NSLayoutConstraint.activate([
            box.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            box.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
        ])
        UIView.animate(withDuration: 0.4, delay: shown < 3 ? 3.5 : 2.0, options: []) {
            box.alpha = 0
        } completion: { _ in box.removeFromSuperview() }
    }

    // MARK: Krate's menu

    /// One glass panel, one row: an icon over a short word for each, as the
    /// native Players draw it. A tap anywhere else lifts it.
    func showMenu() {
        guard menuShade == nil else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        let shade = UIView(frame: view.bounds)
        shade.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        shade.backgroundColor = UIColor(white: 0, alpha: 0.12)
        let lift = UITapGestureRecognizer(target: self, action: #selector(liftMenu))
        lift.delegate = self
        shade.addGestureRecognizer(lift)
        let effect: UIVisualEffect
        if #available(iOS 26.0, *) {
            effect = UIGlassEffect()
        } else {
            effect = UIBlurEffect(style: .systemMaterial)
        }
        let glass = UIVisualEffectView(effect: effect)
        glass.layer.cornerRadius = 26
        glass.clipsToBounds = true
        let row = UIStackView()
        row.axis = .horizontal
        row.distribution = .fillEqually
        row.translatesAutoresizingMaskIntoConstraints = false
        let items: [(String, String, String, Selector)] = [
            ("xmark", "Close", "Close", #selector(menuClose)),
            ("arrow.clockwise", "Restart", "Restart", #selector(menuRestart)),
            ("square.and.arrow.up", "Share", "Share this app", #selector(menuShare)),
            ("checkmark.shield", "Access", "What it can use", #selector(menuAccess)),
            ("exclamationmark.bubble", "Report", "Report a problem", #selector(menuReport)),
        ]
        for (i, (icon, word, said, action)) in items.enumerated() {
            var c = UIButton.Configuration.plain()
            c.image = UIImage(systemName: icon, withConfiguration: UIImage.SymbolConfiguration(pointSize: 20))
            c.imagePlacement = .top
            c.imagePadding = 6
            var title = AttributedString(word)
            title.font = .systemFont(ofSize: 12)
            c.attributedTitle = title
            c.baseForegroundColor = i == 0 ? .systemRed : .label
            let b = UIButton(configuration: c)
            b.accessibilityLabel = said
            b.addTarget(self, action: action, for: .primaryActionTriggered)
            row.addArrangedSubview(b)
        }
        glass.contentView.addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: glass.contentView.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: glass.contentView.trailingAnchor),
            row.topAnchor.constraint(equalTo: glass.contentView.topAnchor),
            row.bottomAnchor.constraint(equalTo: glass.contentView.bottomAnchor),
        ])
        let width = min(view.bounds.width - 32, 380)
        let top = view.safeAreaInsets.top + 6
        glass.frame = CGRect(x: (view.bounds.width - width) / 2, y: top, width: width, height: 80)
        shade.addSubview(glass)
        view.addSubview(shade)
        menuShade = shade
        // It slides in rather than fading: glass that fades in from nothing
        // is not drawn.
        glass.transform = CGAffineTransform(translationX: 0, y: -(top + 90))
        UIView.animate(withDuration: 0.32, delay: 0, usingSpringWithDamping: 0.86, initialSpringVelocity: 0) {
            glass.transform = .identity
        }
        print("menu: shown")
    }

    // Only a tap on the shade itself lifts the menu; the buttons on the
    // glass take their own.
    func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        touch.view === menuShade
    }

    @objc func liftMenu() {
        menuShade?.removeFromSuperview()
        menuShade = nil
    }

    @objc func menuClose() {
        liftMenu()
        navigationController?.popViewController(animated: true)
    }

    @objc func menuRestart() {
        liftMenu()
        web.reload()
    }

    @objc func menuShare() {
        liftMenu()
        let link = URL(string: "\(Settings.hub)/run/\(appHash)")!
        let sheet = UIActivityViewController(activityItems: [link], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = view
        present(sheet, animated: true)
    }

    @objc func menuAccess() {
        liftMenu()
        let said = uses.isEmpty
            ? "It asks before it uses anything: the sheet before it opens names each thing, every time."
            : uses.map { "\u{2022} \($0)" }.joined(separator: "\n")
        let alert = UIAlertController(title: "What \(name) can use", message: said, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }

    /// Report, with Block in the same sheet: the two things a person does
    /// about an app they do not want.
    @objc func menuReport() {
        liftMenu()
        let sheet = UIAlertController(title: "Report \(name)", message: "Tell Krate what is wrong with it. No account needed.",
                                      preferredStyle: .actionSheet)
        let reasons = [("scam", "It is a scam"), ("harmful", "It is harmful or offensive"),
                       ("copyright", "It copies someone else's work"), ("other", "Something else")]
        for (why, words) in reasons {
            sheet.addAction(UIAlertAction(title: words, style: .default) { [weak self] _ in self?.report(why) })
        }
        sheet.addAction(UIAlertAction(title: author.isEmpty ? "Block this publisher" : "Block \(author)",
                                      style: .destructive) { [weak self] _ in self?.block() })
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        sheet.popoverPresentationController?.sourceView = view
        present(sheet, animated: true)
    }

    func block() {
        if !author.isEmpty && !Settings.blocked.contains(author) {
            Settings.blocked.append(author)
        }
        print("block: \(author)")
        navigationController?.popToRootViewController(animated: true)
        (navigationController?.viewControllers.first as? IndexVC)?.load()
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

/// The hint's chip: a label with room around its words.
final class PaddedLabel: UILabel {
    let inset = UIEdgeInsets(top: 6, left: 12, bottom: 6, right: 12)
    override func drawText(in rect: CGRect) { super.drawText(in: rect.inset(by: inset)) }
    override var intrinsicContentSize: CGSize {
        let s = super.intrinsicContentSize
        return CGSize(width: s.width + inset.left + inset.right, height: s.height + inset.top + inset.bottom)
    }
}

// MARK: - Links

/// The same test as krate_bundle::looks_like_krate: a ZIP whose first entry
/// is `krate-profile`, or, for an older app, whose last 64 KB name
/// `manifest.toml`.
func looksLikeKrate(_ d: Data) -> Bool {
    let b = [UInt8](d.prefix(64))
    guard b.count >= 30, b[0] == 0x50, b[1] == 0x4b, b[2] == 0x03, b[3] == 0x04 else { return false }
    let n = Int(b[26]) | Int(b[27]) << 8
    if d.count >= 30 + n, String(decoding: d.subdata(in: 30..<(30 + n)), as: UTF8.self) == "krate-profile" {
        return true
    }
    return d.suffix(64 * 1024).range(of: Data("manifest.toml".utf8)) != nil
}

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
    struct Phone: Decodable { let age: String?; let data: [String]? }
    let id: String
    let meta: Meta
}

final class AD: UIResponder, UIApplicationDelegate {
    var nav: UINavigationController!

    func application(_ a: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        nav = UINavigationController(rootViewController: IndexVC(style: .insetGrouped))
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
        url.isFileURL ? openFile(url) : openLink(url)
    }

    /// A .krate sent in a chat (WhatsApp, Telegram, Mail, Messages) and
    /// opened in Krate from its share sheet. Known by its bytes, never its
    /// name -- WhatsApp hands it over as "nova", typed data -- and run from
    /// the hub by its hash, so only an app the hub has checked runs here.
    func openFile(_ url: URL) -> Bool {
        let reading = url.startAccessingSecurityScopedResource()
        defer { if reading { url.stopAccessingSecurityScopedResource() } }
        guard let bytes = try? Data(contentsOf: url) else {
            say("Could not open this file", "It could not be read. Ask for it again.")
            return true
        }
        // iOS copied it into Documents/Inbox for us; it is ours to remove.
        if url.path.contains("/Inbox/") { try? FileManager.default.removeItem(at: url) }
        guard looksLikeKrate(bytes) else {
            print("file: not a Krate app (\(bytes.count) bytes)")
            say("This isn't a Krate app",
                "It is a different kind of file. Krate opens apps that end in .krate; ask whoever sent it for the app itself.")
            return true
        }
        let hash = SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
        print("file: a Krate app \(hash.prefix(12))")
        URLSession.shared.dataTask(with: URL(string: "\(Settings.hub)/meta/\(hash)")!) { [weak self] data, response, _ in
            let known = (response as? HTTPURLResponse)?.statusCode == 200
            let meta = data.flatMap { try? JSONDecoder().decode(MetaAnswer.self, from: $0) }
            DispatchQueue.main.async {
                guard let self else { return }
                guard known, let meta else {
                    self.say("This app isn't on Krate yet",
                             "On iPhone, Krate opens apps that are published on Krate, where every app is checked. Ask whoever sent it to publish it, then open its link.")
                    return
                }
                self.nav.popToRootViewController(animated: false)
                self.nav.pushViewController(
                    AppVC(hash: hash, name: meta.meta.name ?? "App", author: meta.meta.author ?? "",
                          age: meta.meta.phone?.age ?? "", uses: meta.meta.phone?.data ?? []),
                    animated: true)
            }
        }.resume()
        return true
    }

    func say(_ title: String, _ words: String) {
        let alert = UIAlertController(title: title, message: words, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        nav.present(alert, animated: true)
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
                          age: meta.meta.phone?.age ?? "", uses: meta.meta.phone?.data ?? []),
                    animated: true)
            }
        }.resume()
        print("link: \(id)")
        return true
    }
}

/// The window lives in a scene: apps built with the iOS 26 SDK must adopt
/// the scene life cycle or UIKit refuses to launch them. Links and files
/// arrive here, on a cold start and while running, and go to the app
/// delegate's openLink / openFile as before. The Objective-C name is fixed
/// so the Info.plist names it the same whatever the module is called.
@objc(KrateSceneDelegate)
final class SD: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    var app: AD { UIApplication.shared.delegate as! AD }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
               options: UIScene.ConnectionOptions) {
        guard let ws = scene as? UIWindowScene else { return }
        let w = UIWindow(windowScene: ws)
        w.rootViewController = app.nav
        w.makeKeyAndVisible()
        window = w
        if let ctx = options.urlContexts.first { open(ctx.url) }
        for activity in options.userActivities { take(activity) }
    }

    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
        if let ctx = contexts.first { open(ctx.url) }
    }

    func scene(_ scene: UIScene, continue activity: NSUserActivity) { take(activity) }

    func open(_ url: URL) { _ = url.isFileURL ? app.openFile(url) : app.openLink(url) }

    func take(_ activity: NSUserActivity) {
        guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL else { return }
        _ = app.openLink(url)
    }
}

setvbuf(stdout, nil, _IOLBF, 0)
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AD.self))
