// The Krate Player for the App Store (IC-1015): a mini-app host under
// guideline 4.7. It runs every Krate app in WebKit through the web Player
// (crates/adapter-web/player/web, served by the hub at /run/<hash>), and
// does nothing WebKit cannot do itself. Every screen around the apps is
// native (guideline 4.2): Home, Search, Library, Account, Settings, About,
// an app's own page, the launch screen and the error screens.
//
// What the App Store asks, and where it is here:
//   4.7.1  filter, report and block   -- the age setting; Report on every
//          app's page and in Krate's menu over a running app (touch and
//          hold the top), sent to the hub's /report/app/<hash>; Block its
//          maker there. Blocked makers and sent reports are in Settings.
//   4.7.3  consent every time         -- the web Player's permission sheet
//          opens before every app; nothing is remembered.
//   4.7.4  an index of the mini apps  -- Home and Search: a plain list with
//          categories and an Open button. No charts, ranks or paid places.
//   4.7.5  an age gate                -- apps rated above the setting are
//          left out of the list and refused at a link or a file.
//   4.8    sign in with Apple beside Google and GitHub, or neither of them
//          (SignInButtons, in the sign-in sheet): Apple's own sheet, the
//          hub's GitHub page, or an emailed code.
//   5.1.1(v) delete the account inside the app (DeleteAccountVC).
//   3.1    nothing is bought or sold here: no prices, no payment links.
//
// Built without Xcode by scripts/package-ios-web-player.sh, and with Xcode
// from crates/player-ios-web/xcode, from the same files (this one,
// Store.swift and Onboarding.swift, the first run), so both build it the same.

import AuthenticationServices
import CryptoKit
import Security
import UIKit
import UniformTypeIdentifiers
import UserNotifications
import WebKit

// MARK: - Look: Krate's colours and type

extension UIColor {
    convenience init(hex: UInt32, alpha: CGFloat = 1) {
        self.init(red: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255,
                  blue: CGFloat(hex & 0xff) / 255, alpha: alpha)
    }
    static func pair(_ light: UIColor, _ dark: UIColor) -> UIColor {
        UIColor { $0.userInterfaceStyle == .dark ? dark : light }
    }
    // The site's and Studio's tokens (docs/landing, studio/ui/redesign.css).
    static let kAccent = pair(UIColor(hex: 0x3d6df0), UIColor(hex: 0x6f94ff))
    static let kAccentSoft = pair(UIColor(hex: 0xeaf0fe), UIColor(hex: 0x6f94ff, alpha: 0.16))
    // One accent; the system's own backgrounds and text, so dark mode,
    // Increase Contrast and every new iOS look are right by themselves.
    static let kBg = UIColor.systemGroupedBackground
    static let kPanel = UIColor.secondarySystemGroupedBackground
    static let kRaised = UIColor.tertiarySystemFill
    static let kLine = UIColor.separator
    static let kInk = UIColor.label
    static let kInk2 = UIColor.secondaryLabel
    static let kInk3 = pair(UIColor(hex: 0x71717a), UIColor(hex: 0x8a8a93))
    static let kDanger = pair(UIColor(hex: 0xd93036), UIColor(hex: 0xff6b70))
    static let kOrange = pair(UIColor(hex: 0xe8873f), UIColor(hex: 0xf39c5b))
    static let kGreen = pair(UIColor(hex: 0x1f9d55), UIColor(hex: 0x4ade80))
    // Studio's buttons and surfaces (redesign.css): the dark pill primary
    // (--btn, --btn-ink), the outline secondary on the surface with its
    // strong hairline (--surface, --line-strong), a field on --surface-2.
    static let kBtn = pair(UIColor(hex: 0x0d0d0d), UIColor(hex: 0xf4f4f5))
    static let kBtnInk = pair(.white, UIColor(hex: 0x0b0b0d))
    static let kBtnIdle = pair(UIColor(hex: 0xececf0), UIColor(hex: 0x2a2a2f))
    static let kBtnIdleInk = pair(UIColor(hex: 0xa1a1aa), UIColor(hex: 0x6e6e77))
    static let kSurface = pair(.white, UIColor(hex: 0x18181b))
    static let kSurface2 = pair(UIColor(hex: 0xf5f5f7), UIColor(hex: 0x1f1f23))
    static let kLineStrong = pair(UIColor(hex: 0xe2e2e6), UIColor(hex: 0x2c2c31))
    static let kViolet = pair(UIColor(hex: 0x7c5ce8), UIColor(hex: 0xa38dff))
}

/// Studio's shapes (redesign.css --radius, --radius-card, its pill
/// buttons): one place, so a sheet, a card and a button agree with Studio.
enum Theme {
    static let radius: CGFloat = 12
    static let card: CGFloat = 16
    static let button: CGFloat = 50
}

/// Studio's button: a pill 50 points tall, 17 point medium type. The
/// primary is its dark pill; the secondary sits on the surface inside a
/// one point hairline, as Studio's outline button does.
@MainActor func studioButton(_ title: String, primary: Bool, image: UIImage? = nil, id: String, action: @escaping () -> Void) -> UIButton {
    var c = UIButton.Configuration.filled()
    c.title = title
    c.image = image
    c.imagePadding = 8
    c.cornerStyle = .capsule
    c.titleLineBreakMode = .byTruncatingTail
    c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
        var a = a
        a.font = kFont(.headline, .medium)
        return a
    }
    c.contentInsets = NSDirectionalEdgeInsets(top: 14, leading: 18, bottom: 14, trailing: 18)
    let b = UIButton(configuration: c, primaryAction: UIAction { _ in action() })
    b.configurationUpdateHandler = { b in
        guard var c = b.configuration else { return }
        let on = b.isEnabled
        c.baseBackgroundColor = primary ? (on ? .kBtn : .kBtnIdle) : .kSurface
        c.baseForegroundColor = primary ? (on ? .kBtnInk : .kBtnIdleInk) : (on ? .label : .tertiaryLabel)
        c.background.strokeColor = primary ? nil : .kLineStrong
        c.background.strokeWidth = primary ? 0 : 1
        if b.isHighlighted { c.baseBackgroundColor = c.baseBackgroundColor?.withAlphaComponent(primary ? 0.82 : 0.6) }
        b.configuration = c
    }
    b.titleLabel?.adjustsFontForContentSizeCategory = true
    b.accessibilityIdentifier = id
    b.heightAnchor.constraint(greaterThanOrEqualToConstant: Theme.button).isActive = true
    Motion.press(b, haptic: primary)
    return b
}

/// Apple's side margin: 16 points on most iPhones, 20 on the widest, the
/// same as a large title's, so titles, chips, cards and rows share one edge.
@MainActor func sideMargin(_ width: CGFloat) -> CGFloat { width >= 428 ? 20 : 16 }

/// The system face at a text style's size, in a weight, growing with
/// Dynamic Type.
@MainActor func kFont(_ style: UIFont.TextStyle, _ weight: UIFont.Weight = .regular) -> UIFont {
    let size = UIFontDescriptor.preferredFontDescriptor(
        withTextStyle: style, compatibleWith: UITraitCollection(preferredContentSizeCategory: .large)).pointSize
    return UIFontMetrics(forTextStyle: style).scaledFont(for: .systemFont(ofSize: size, weight: weight))
}

@MainActor func label(_ text: String = "", _ style: UIFont.TextStyle, _ weight: UIFont.Weight = .regular,
                      color: UIColor = .kInk, lines: Int = 0, align: NSTextAlignment = .natural) -> UILabel {
    let l = UILabel()
    l.text = text
    l.font = kFont(style, weight)
    l.adjustsFontForContentSizeCategory = true
    l.textColor = color
    l.numberOfLines = lines
    l.textAlignment = align
    return l
}

@MainActor func stack(_ views: [UIView], axis: NSLayoutConstraint.Axis = .vertical, spacing: CGFloat = 8,
                      align: UIStackView.Alignment = .fill) -> UIStackView {
    let s = UIStackView(arrangedSubviews: views)
    s.axis = axis
    s.spacing = spacing
    s.alignment = align
    return s
}

enum ButtonLook { case filled, tinted, plain, danger, dark }

/// Krate's buttons: one filled way on, tinted and plain ways around it.
@MainActor func button(_ title: String, _ look: ButtonLook = .filled, image: String? = nil, big: Bool = true,
                       action: @escaping () -> Void) -> UIButton {
    var c: UIButton.Configuration
    switch look {
    case .filled:
        // Studio's primary: the dark pill (white in dark mode).
        c = .filled()
        c.baseBackgroundColor = .kBtn
        c.baseForegroundColor = .kBtnInk
    case .danger:
        c = .filled()
        c.baseBackgroundColor = .kDanger
        c.baseForegroundColor = .white
    case .dark:
        c = .filled()
        c.baseBackgroundColor = .kInk
        c.baseForegroundColor = .pair(.white, UIColor(hex: 0x0b0b0d))
    case .tinted:
        // Studio's secondary: the surface inside its strong hairline.
        c = .filled()
        c.baseBackgroundColor = .kSurface
        c.baseForegroundColor = .kInk
        c.background.strokeColor = .kLineStrong
        c.background.strokeWidth = 1
    case .plain:
        c = .plain()
        c.baseForegroundColor = .kAccent
    }
    c.title = title
    c.cornerStyle = .capsule
    c.titleLineBreakMode = .byTruncatingTail
    c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
        var a = a
        a.font = kFont(big ? .headline : .subheadline, big ? .medium : .semibold)
        return a
    }
    if let image {
        c.image = UIImage(systemName: image, withConfiguration: UIImage.SymbolConfiguration(textStyle: .headline))
        c.imagePadding = 8
    }
    c.contentInsets = big ? NSDirectionalEdgeInsets(top: 14, leading: 20, bottom: 14, trailing: 20)
        : NSDirectionalEdgeInsets(top: 7, leading: 16, bottom: 7, trailing: 16)
    // A small button is drawn small and touched at 44 points.
    let b = big ? UIButton(configuration: c, primaryAction: UIAction { _ in action() })
        : HitButton(configuration: c, primaryAction: UIAction { _ in action() })
    b.titleLabel?.adjustsFontForContentSizeCategory = true
    if big { b.heightAnchor.constraint(greaterThanOrEqualToConstant: 50).isActive = true }
    Motion.press(b, haptic: look == .filled)
    return b
}

/// A raised card: Krate's panel colour, a hairline, rounded corners.
final class Panel: UIView {
    init(radius: CGFloat = 18, color: UIColor = .kPanel) {
        super.init(frame: .zero)
        backgroundColor = color
        layer.cornerRadius = radius
        layer.cornerCurve = .continuous
        layer.borderWidth = 0.5
        paint()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Panel, _: UITraitCollection) in self.paint() }
    }
    required init?(coder: NSCoder) { nil }
    func paint() { layer.borderColor = UIColor.kLine.resolvedColor(with: traitCollection).cgColor }
}

/// A Settings-style icon: a white symbol on a coloured rounded square, at
/// the 29 points Apple's own Settings draws them.
@MainActor func tile(_ symbol: String, _ color: UIColor) -> UIImage {
    let cfg = UIImage.SymbolConfiguration(pointSize: 15, weight: .semibold)
    return tile(image: UIImage(systemName: symbol, withConfiguration: cfg), color)
}

/// The same square around any image (GitHub's mark, from the asset catalog).
@MainActor func tile(image: UIImage?, _ color: UIColor, inner: CGFloat? = nil) -> UIImage {
    let s: CGFloat = 29
    return UIGraphicsImageRenderer(size: CGSize(width: s, height: s)).image { _ in
        color.setFill()
        UIBezierPath(roundedRect: CGRect(x: 0, y: 0, width: s, height: s), cornerRadius: 6.5).fill()
        guard let raw = image else { return }
        let img = raw.withTintColor(.white, renderingMode: .alwaysOriginal)
        var size = img.size
        if let inner { size = CGSize(width: inner, height: inner * size.height / max(size.width, 1)) }
        img.draw(in: CGRect(x: (s - size.width) / 2, y: (s - size.height) / 2, width: size.width, height: size.height))
    }
}

let palette: [UInt32] = [0x3d6df0, 0x7c5cff, 0x0e9f9a, 0xe8873f, 0xd94f70, 0x1f9d55, 0x0f8ccf, 0xc2560c]
func paletteColor(_ name: String) -> UIColor {
    let h = name.unicodeScalars.reduce(7) { ($0 &* 31 &+ Int($1.value)) & 0xffff }
    return UIColor(hex: palette[h % palette.count])
}

/// An app with no icon of its own shows the Krate document: the same
/// icon a .krate file has on every computer. Never a letter or a blank.
@MainActor let docIcon: UIImage = UIImage(named: "KrateDocument") ?? UIImage()

@MainActor let covers = NSCache<NSString, UIImage>()

/// An app's picture when it has no screenshot: the Krate document on a
/// clear ground, so the view's own neutral surface shows behind it, the
/// same for every app (never a colour picked from its name). Drawn once.
@MainActor func cover(_ name: String) -> UIImage {
    if let c = covers.object(forKey: "doc") { return c }
    let w: CGFloat = 640, h: CGFloat = 320
    let img = UIGraphicsImageRenderer(size: CGSize(width: w, height: h)).image { _ in
        let side: CGFloat = 168
        docIcon.draw(in: CGRect(x: (w - side) / 2, y: (h - side) / 2, width: side, height: side))
    }
    covers.setObject(img, forKey: "doc")
    return img
}

/// An app's icon: its own from the hub, else the Krate document.
final class IconView: UIImageView {
    var shown = ""
    init(side: CGFloat) {
        super.init(frame: .zero)
        contentMode = .scaleAspectFill
        clipsToBounds = true
        layer.cornerCurve = .continuous
        isAccessibilityElement = false
        translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([widthAnchor.constraint(equalToConstant: side), heightAnchor.constraint(equalToConstant: side)])
        layer.cornerRadius = side * 0.225
    }
    required init?(coder: NSCoder) { nil }
    func show(_ app: AppInfo) {
        shown = app.hash
        if let img = Pics.cached("icon", app.hash) { return own(img) }
        image = docIcon
        contentMode = .scaleAspectFit
        Task { [weak self] in
            if let img = await Pics.get("icon", app.hash), self?.shown == app.hash { self?.own(img) }
        }
    }
    func own(_ img: UIImage) {
        image = img
        contentMode = .scaleAspectFill
    }
}

/// A short note at the bottom of the screen that goes by itself.
@MainActor func toast(_ words: String, in view: UIView? = nil) {
    guard let host = view ?? Router.top?.view else { return }
    // One at a time: a new word replaces the one showing.
    host.subviews.filter { $0.tag == toastTag }.forEach { $0.removeFromSuperview() }
    let l = PaddedLabel()
    l.tag = toastTag
    l.isUserInteractionEnabled = false
    l.text = words
    l.font = kFont(.subheadline, .medium)
    l.textColor = .pair(.white, UIColor(hex: 0x0b0b0d))
    l.backgroundColor = .kInk
    l.numberOfLines = 0
    l.textAlignment = .center
    l.layer.cornerRadius = 18
    l.layer.cornerCurve = .continuous
    l.clipsToBounds = true
    l.translatesAutoresizingMaskIntoConstraints = false
    host.addSubview(l)
    NSLayoutConstraint.activate([
        l.centerXAnchor.constraint(equalTo: host.centerXAnchor),
        l.widthAnchor.constraint(lessThanOrEqualTo: host.widthAnchor, constant: -48),
        l.topAnchor.constraint(equalTo: host.safeAreaLayoutGuide.topAnchor, constant: 8),
    ])
    UIAccessibility.post(notification: .announcement, argument: words)
    Motion.toast(l)
}
let toastTag = 0x4B74

/// A label with room around its words.
final class PaddedLabel: UILabel {
    var inset = UIEdgeInsets(top: 9, left: 16, bottom: 9, right: 16)
    override func drawText(in rect: CGRect) { super.drawText(in: rect.inset(by: inset)) }
    override var intrinsicContentSize: CGSize {
        let s = super.intrinsicContentSize
        return CGSize(width: s.width + inset.left + inset.right, height: s.height + inset.top + inset.bottom)
    }
    override func textRect(forBounds b: CGRect, limitedToNumberOfLines n: Int) -> CGRect {
        let r = super.textRect(forBounds: b.inset(by: inset), limitedToNumberOfLines: n)
        return r.inset(by: UIEdgeInsets(top: -inset.top, left: -inset.left, bottom: -inset.bottom, right: -inset.right))
    }
}

// MARK: - What the Player keeps

struct AppInfo: Codable, Hashable {
    var hash: String
    var name: String
    var summary = ""
    var category = ""
    var age = ""
    var author = ""
    var data: [String] = []
    var url = ""
    /// The hub's words for an app made for bigger screens (its pinned
    /// layout is too small on a phone), or nil. Only `/meta` says it.
    var bigger: String? = nil

    init(hash: String, name: String, summary: String = "", category: String = "", age: String = "",
         author: String = "", data: [String] = [], url: String = "", bigger: String? = nil) {
        self.hash = hash
        self.name = name
        self.summary = summary
        self.category = category
        self.age = age
        self.author = author
        self.data = data
        self.url = url
        self.bigger = bigger
    }

    enum CodingKeys: String, CodingKey { case hash, name, summary, category, age, author, data, url, bigger }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        hash = try c.decode(String.self, forKey: .hash)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? "App"
        summary = try c.decodeIfPresent(String.self, forKey: .summary) ?? ""
        category = try c.decodeIfPresent(String.self, forKey: .category) ?? ""
        age = try c.decodeIfPresent(String.self, forKey: .age) ?? ""
        author = try c.decodeIfPresent(String.self, forKey: .author) ?? ""
        data = try c.decodeIfPresent([String].self, forKey: .data) ?? []
        url = try c.decodeIfPresent(String.self, forKey: .url) ?? ""
        bigger = try c.decodeIfPresent(String.self, forKey: .bigger)
    }

    var link: String { url.isEmpty ? "\(Settings.hub)/a/\(hash)" : url }
    var categoryWord: String {
        // "" is the All chip, not a category: an app with none has no word.
        category.isEmpty ? "" : categories.first { $0.0 == category }?.1 ?? category.capitalized
    }
    var metaLine: String { [age, categoryWord, author].filter { !$0.isEmpty }.joined(separator: " · ") }
}

let categories: [(String, String, String)] = [
    ("", "All", "square.grid.2x2"), ("games", "Games", "gamecontroller"), ("productivity", "Productivity", "checklist"),
    ("tools", "Tools", "wrench.and.screwdriver"), ("media", "Media", "play.rectangle"),
    ("learning", "Learning", "book"), ("apps", "Other", "square.stack"),
]

/// An app this phone opened: the Library and "Recently opened".
struct Opened: Codable, Hashable {
    var app: AppInfo
    var at: Date
    /// Where the web Player keeps its data (its storage key).
    var store: String?
    /// What the person allowed on its sheet the last time, in its words.
    var allowed: [String]?
}

struct SentReport: Codable, Hashable {
    var hash: String
    var name: String
    var why: String
    var at: Date
}

extension Notification.Name {
    static let kList = Notification.Name("krate.list")
    static let kLibrary = Notification.Name("krate.library")
    static let kAccount = Notification.Name("krate.account")
    /// A link or file is being opened (object: true), or that ended (false).
    static let kOpening = Notification.Name("krate.opening")
}

enum Settings {
    static let d = UserDefaults.standard
    static let ages = ["4+", "9+", "13+", "16+", "18+"]
    static let ageWords = ["4+": "For everyone", "9+": "For ages 9 and up", "13+": "For ages 13 and up",
                           "16+": "For ages 16 and up", "18+": "Every app, whatever its rating"]
    /// The hub. A build from Xcode or for the simulator can point it at
    /// another one (the `-hub <url>` launch argument, or the testing
    /// options); an App Store build opens apps from Krate's hub only, the
    /// index guideline 4.7.4 asks for, with no hidden switch (2.3.1).
    static var hub: String {
        #if DEBUG || targetEnvironment(simulator)
        if let i = CommandLine.arguments.firstIndex(of: "-hub"), i + 1 < CommandLine.arguments.count {
            return CommandLine.arguments[i + 1]
        }
        return d.string(forKey: "hub") ?? "https://hub.krate.tech"
        #else
        return "https://hub.krate.tech"
        #endif
    }

    // MARK: who the apps are for (guideline 4.7.5)

    /// Krate's own age rating in the App Store (store/ios/age-rating.md;
    /// store/ios/check.py holds the two the same). An app rated above it
    /// opens only for someone who has said they are old enough.
    static let storeRating = 13
    /// The age the person said, as the youngest age of its band (0 under
    /// 13, then 13, 16, 18), or nil when they have not been asked. Kept on
    /// this iPhone only.
    static var declared: Int? {
        get { d.object(forKey: "age.declared") == nil ? nil : d.integer(forKey: "age.declared") }
        set {
            if let n = newValue { d.set(n, forKey: "age.declared") } else { d.removeObject(forKey: "age.declared") }
            post(.kList)
        }
    }
    /// The highest rating this iPhone may open: what the person's age
    /// allows, or Krate's own rating until they say it.
    static var cap: Int {
        guard let n = declared else { return storeRating }
        return n >= 18 ? 18 : n >= 16 ? 16 : n >= 13 ? 13 : 9
    }
    /// The bands a person picks from, youngest first.
    static let bands: [(Int, String)] = [(0, "Under 13"), (13, "13 to 15"), (16, "16 or 17"), (18, "18 or over")]
    static var declaredWords: String { declared.flatMap { n in bands.last { $0.0 <= n }?.1 } ?? "Not said" }
    /// "Open apps rated up to": the person's choice, never above `cap`.
    static var age: String {
        get {
            let chosen = Int((d.string(forKey: "age") ?? "18+").dropLast()) ?? 18
            let n = min(chosen, cap)
            return ages.last { (Int($0.dropLast()) ?? 0) <= n } ?? "4+"
        }
        set { d.set(newValue, forKey: "age"); post(.kList) }
    }
    static var blocked: [String] {
        get { d.stringArray(forKey: "blocked") ?? [] }
        set { d.set(newValue, forKey: "blocked"); post(.kList) }
    }
    /// 0 follows the iPhone, 1 light, 2 dark.
    static var appearance: Int {
        get { d.integer(forKey: "appearance") }
        set { d.set(newValue, forKey: "appearance") }
    }
    static var onboarded: Bool {
        get { d.bool(forKey: "onboarded") }
        set { d.set(newValue, forKey: "onboarded") }
    }
    /// Testing options (the hub), shown after seven taps on the version,
    /// in a build from Xcode or for the simulator only.
    static var testing: Bool {
        get {
            #if DEBUG || targetEnvironment(simulator)
            return d.bool(forKey: "testing")
            #else
            return false
            #endif
        }
        set { d.set(newValue, forKey: "testing") }
    }
    static var library: [Opened] {
        get { load("library") ?? [] }
        set { save(newValue, "library"); post(.kLibrary) }
    }
    static var reports: [SentReport] {
        get { load("reports") ?? [] }
        set { save(newValue, "reports") }
    }
    /// An app with no declared rating is held back as 18+, as the hub
    /// says to (its /meta answers `phone: null` for one).
    static func allows(_ rating: String) -> Bool {
        rated(rating) <= (Int(age.dropLast()) ?? storeRating)
    }
    static func rated(_ rating: String) -> Int { Int(rating.dropLast()) ?? 18 }
    static func opened(_ app: AppInfo, store: String?, allowed: [String]?) {
        let old = library.first { $0.app.hash == app.hash }
        // Already first, nothing new: no write, no reload anywhere.
        if let old, library.first?.app.hash == app.hash, (store ?? old.store) == old.store, (allowed ?? old.allowed) == old.allowed,
           Date().timeIntervalSince(old.at) < 60 { return }
        var list = library.filter { $0.app.hash != app.hash }
        list.insert(Opened(app: app, at: Date(), store: store ?? old?.store, allowed: allowed ?? old?.allowed), at: 0)
        library = Array(list.prefix(200))
    }
    static func load<T: Decodable>(_ key: String) -> T? {
        d.data(forKey: key).flatMap { try? JSONDecoder().decode(T.self, from: $0) }
    }
    static func save<T: Encodable>(_ value: T, _ key: String) { d.set(try? JSONEncoder().encode(value), forKey: key) }
    static func post(_ name: Notification.Name) { NotificationCenter.default.post(name: name, object: nil) }
}

@MainActor func applyAppearance() {
    let style: UIUserInterfaceStyle = [.unspecified, .light, .dark][max(0, min(2, Settings.appearance))]
    for scene in UIApplication.shared.connectedScenes {
        for w in (scene as? UIWindowScene)?.windows ?? [] { w.overrideUserInterfaceStyle = style }
    }
}

// MARK: - The hub

enum HubError: Error { case offline, status(Int, [String: Any]) }

enum Hub {
    static func url(_ path: String) -> URL { URL(string: Settings.hub + path)! }

    static func request(_ path: String, method: String = "GET", body: Any? = nil, signed: Bool = false) -> URLRequest {
        var r = URLRequest(url: url(path), timeoutInterval: 20)
        r.httpMethod = method
        if let body {
            r.setValue("application/json", forHTTPHeaderField: "content-type")
            r.httpBody = try? JSONSerialization.data(withJSONObject: body)
        }
        if signed, let token = Keychain.token { r.setValue("Bearer \(token)", forHTTPHeaderField: "authorization") }
        return r
    }

    /// One JSON answer. Throws `.offline` when the hub is out of reach, and
    /// `.status` with the hub's own answer for anything but a 2xx.
    static func json(_ path: String, method: String = "GET", body: Any? = nil, signed: Bool = false) async throws -> (Int, [String: Any]) {
        let data: Data, response: URLResponse
        do { (data, response) = try await URLSession.shared.data(for: request(path, method: method, body: body, signed: signed)) }
        catch { throw HubError.offline }
        let code = (response as? HTTPURLResponse)?.statusCode ?? 0
        var object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        // Some doors answer a refusal in plain words, not JSON: those words
        // are the message, as long as they read as a sentence.
        if object.isEmpty, let t = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
           !t.isEmpty, t.count < 400, !t.hasPrefix("<"), !t.hasPrefix("{") {
            object["message"] = t
        }
        guard (200..<300).contains(code) else { throw HubError.status(code, object) }
        return (code, object)
    }

    static func decode<T: Decodable>(_ type: T.Type, _ path: String) async throws -> T {
        let data: Data, response: URLResponse
        do { (data, response) = try await URLSession.shared.data(for: request(path)) }
        catch { throw HubError.offline }
        let code = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard code == 200 else { throw HubError.status(code, [:]) }
        do { return try JSONDecoder().decode(T.self, from: data) } catch { throw HubError.status(code, [:]) }
    }

    struct Index: Decodable { let apps: [AppInfo] }

    static func list(q: String = "", category: String = "") async throws -> [AppInfo] {
        var parts = URLComponents(string: Settings.hub + "/phone/apps")!
        parts.queryItems = [URLQueryItem(name: "age", value: Settings.age), URLQueryItem(name: "q", value: q),
                            URLQueryItem(name: "category", value: category)]
        let path = String(parts.url!.absoluteString.dropFirst(Settings.hub.count))
        let blocked = Set(Settings.blocked)
        return try await decode(Index.self, path).apps.filter { !blocked.contains($0.author) && Settings.allows($0.age) }
    }

    struct Meta: Decodable {
        struct Inner: Decodable {
            let name: String?
            let author: String?
            let description: String?
            let category: String?
            let phone: Phone?
            let screen: Screen?
        }
        struct Phone: Decodable { let age: String?; let data: [String]? }
        struct Screen: Decodable { let words: String? }
        let id: String
        let meta: Inner
        var app: AppInfo {
            AppInfo(hash: id, name: meta.name ?? "App", summary: meta.description ?? "", category: meta.category ?? "", age: meta.phone?.age ?? "",
                    author: meta.author ?? "", data: meta.phone?.data ?? [], bigger: meta.screen?.words)
        }
    }

    static func meta(_ id: String) async throws -> AppInfo { try await decode(Meta.self, "/meta/\(id)").app }
}

/// Pictures from the hub, kept for the session.
@MainActor enum Pics {
    static let cache = NSCache<NSString, UIImage>()
    static var missing = Set<String>()
    static var asked: [String: Task<UIImage?, Never>] = [:]
    static func cached(_ kind: String, _ hash: String) -> UIImage? {
        cache.object(forKey: "\(Settings.hub)/\(kind)/\(hash)" as NSString)
    }
    /// Fetched once however many cells ask, and decoded off the main
    /// thread at the size it is drawn, so a scroll never waits on a PNG.
    static func get(_ kind: String, _ hash: String) async -> UIImage? {
        let key = "\(Settings.hub)/\(kind)/\(hash)"
        if let img = cache.object(forKey: key as NSString) { return img }
        if missing.contains(key) { return nil }
        if let t = asked[key] { return await t.value }
        let side: CGFloat = kind == "icon" ? 360 : 1320
        let t = Task<UIImage?, Never> {
            // The hub's, or the copy kept from the last visit (Reach.swift).
            guard let url = URL(string: key), let data = await OfflineCopy.picture(url) else { return nil }
            return await Task.detached(priority: .userInitiated) { () -> UIImage? in
                guard let img = UIImage(data: data) else { return nil }
                let scale = min(1, side / max(img.size.width, 1))
                let size = CGSize(width: (img.size.width * scale).rounded(), height: (img.size.height * scale).rounded())
                return await img.byPreparingThumbnail(ofSize: size) ?? img
            }.value
        }
        asked[key] = t
        let img = await t.value
        asked[key] = nil
        if let img { cache.setObject(img, forKey: key as NSString) } else { missing.insert(key) }
        return img
    }
}

/// The session token, in the Keychain.
enum Keychain {
    static let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword,
                                       kSecAttrService as String: "tech.krate.player",
                                       kSecAttrAccount as String: "session"]
    /// When the Keychain cannot be used (an unsigned simulator build), the
    /// token lives only as long as the Player runs.
    static var held: String?
    static var token: String? {
        var q = query
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: AnyObject?
        if SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data { return String(decoding: d, as: UTF8.self) }
        return held
    }
    static func set(_ token: String?) {
        SecItemDelete(query as CFDictionary)
        held = nil
        guard let token else { return }
        var q = query
        q[kSecValueData as String] = Data(token.utf8)
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(q as CFDictionary, nil)
        if status != errSecSuccess {
            held = token
            print("keychain: \(status), held in memory")
        }
    }
}

// MARK: - Opening apps, links and files

/// The way to every screen from anywhere: links, files, the age gate,
/// Block, and the running app.
@MainActor enum Router {
    static weak var tabs: UITabBarController?
    static var top: UIViewController? {
        var v: UIViewController? = tabs
        while let p = v?.presentedViewController, !p.isBeingDismissed { v = p }
        return v
    }

    static func say(_ title: String, _ words: String, actions: [UIAlertAction] = []) {
        let alert = UIAlertController(title: title, message: words, preferredStyle: .alert)
        for a in actions { alert.addAction(a) }
        if actions.isEmpty { alert.addAction(UIAlertAction(title: "OK", style: .default)) }
        top?.present(alert, animated: true)
    }

    /// An app's own page, pushed on the tab the person is in.
    static func page(_ app: AppInfo, from vc: UIViewController) {
        Timing.tap("page")
        vc.navigationController?.pushViewController(StorePageVC(info: app), animated: true)
    }

    /// Run an app, through the gate and the block list.
    static func run(_ app: AppInfo) {
        if !app.author.isEmpty && Settings.blocked.contains(app.author) {
            say("You blocked \(app.author)", "Unblock them to open \(app.name). You can block them again from Krate's menu.", actions: [
                UIAlertAction(title: "Unblock and open", style: .default) { _ in
                    Settings.blocked.removeAll { $0 == app.author }
                    run(app)
                },
                UIAlertAction(title: "Cancel", style: .cancel),
            ])
            return
        }
        let rating = Settings.rated(app.age)
        if rating > Settings.cap {
            // Over Krate's own rating: asked the person's age once, then
            // held to it (guideline 4.7.5).
            guard Settings.declared != nil else {
                print("gate: \(app.name) \(app.age), age not said")
                askAge(from: top, why: "\(app.name) is rated \(rating)+.") { said in if said { run(app) } }
                return
            }
            print("gate: \(app.name) \(app.age) over the age said")
            say("\(app.name) is rated \(rating)+", "It's for people aged \(rating) and over, so it doesn't open on this iPhone.")
            return
        }
        guard Settings.allows(app.age) else {
            print("gate: \(app.name) \(app.age) over \(Settings.age)")
            say("\(app.name) is rated \(app.age.isEmpty ? "18+" : app.age)", "This iPhone opens apps rated up to \(Settings.age). You can change that in Settings.", actions: [
                UIAlertAction(title: "Open Settings", style: .default) { _ in showSettings() },
                UIAlertAction(title: "OK", style: .cancel),
            ])
            return
        }
        // Only an app in Krate's index opens here (guideline 4.7.4): one
        // shared by link only opens in Safari, on Krate's web Player.
        guard PhoneIndex.known(app.hash) else {
            NotificationCenter.default.post(name: .kOpening, object: true)
            Task {
                defer { NotificationCenter.default.post(name: .kOpening, object: false) }
                switch await PhoneIndex.check(app.hash) {
                case .some(true): run(app)
                case .some(false):
                    print("index: \(app.name) is not in the index")
                    say("\(app.name) opens in Safari", "It's shared by link and isn't in Krate's list on iPhone yet, so it opens on Krate's web player instead.", actions: [
                        UIAlertAction(title: "Open in Safari", style: .default) { _ in
                            if let u = URL(string: "\(Settings.hub)/run/\(app.hash)") { UIApplication.shared.open(u) }
                        },
                        UIAlertAction(title: "Cancel", style: .cancel),
                    ])
                case .none:
                    say("Krate can't reach the internet", "Check Wi-Fi or mobile data, then try again.")
                }
            }
            return
        }
        Timing.tap("open")
        let vc = AppVC(app: app)
        vc.modalPresentationStyle = .fullScreen
        // Studio's krViewIn: the app's screen fades in over Home, laid out
        // in its final place first, in one motion.
        vc.modalTransitionStyle = .crossDissolve
        vc.loadViewIfNeeded()
        vc.view.frame = top?.view.window?.bounds ?? UIScreen.main.bounds
        vc.view.layoutIfNeeded()
        if let running = top as? AppVC {
            running.stop()
            running.dismiss(animated: false) { top?.present(vc, animated: true) }
        } else {
            top?.present(vc, animated: true)
        }
    }

    static func showSettings() {
        let nav = UINavigationController(rootViewController: SettingsVC())
        nav.topViewController?.navigationItem.rightBarButtonItem = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak nav] _ in
            nav?.dismiss(animated: true)
        })
        top?.present(nav, animated: true)
    }

    /// krate.tech/a/<id>, hub.krate.tech/run/<hash>, krate://..., or the
    /// Player's own krate-player://signed-in after a sign-in.
    @discardableResult static func openLink(_ url: URL) -> Bool {
        if url.scheme == "krate-player" { return Reach.take(url) || Account.shared.take(url) }
        guard let id = linkId(url) else { return false }
        print("link: \(id)")
        NotificationCenter.default.post(name: .kOpening, object: true)
        Task {
            defer { NotificationCenter.default.post(name: .kOpening, object: false) }
            do { run(try await Hub.meta(id)) }
            catch HubError.offline {
                say("Krate can't reach the internet", "Check Wi-Fi or mobile data, then open the link again.")
            } catch {
                say("This link doesn't lead to an app", "The app may have been taken down, or the link is cut short. Ask whoever sent it for the link again.")
            }
        }
        return true
    }

    /// A .krate sent in a chat (WhatsApp, Telegram, Mail, Messages) or
    /// picked from Files. Known by its bytes, never its name -- WhatsApp
    /// hands it over as "nova", typed data -- and run from the hub by its
    /// hash, so only an app the hub has checked runs here.
    static func openFile(_ url: URL) {
        let reading = url.startAccessingSecurityScopedResource()
        defer { if reading { url.stopAccessingSecurityScopedResource() } }
        guard let bytes = try? Data(contentsOf: url) else {
            say("This file didn't open", "It couldn't be read. Ask whoever sent it to send it again.")
            return
        }
        // iOS copied it into Documents/Inbox for us; it is ours to remove.
        if url.path.contains("/Inbox/") { try? FileManager.default.removeItem(at: url) }
        guard looksLikeKrate(bytes) else {
            print("file: not a Krate app (\(bytes.count) bytes)")
            say("This isn't a Krate app", "It's a different kind of file. Ask whoever sent it for the Krate app itself, or its link.")
            return
        }
        let hash = SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
        print("file: a Krate app \(hash.prefix(12))")
        NotificationCenter.default.post(name: .kOpening, object: true)
        Task {
            defer { NotificationCenter.default.post(name: .kOpening, object: false) }
            do { run(try await Hub.meta(hash)) }
            catch HubError.offline {
                say("Krate can't reach the internet", "Check Wi-Fi or mobile data, then open the file again.")
            } catch {
                say("This app isn't on Krate yet", "On iPhone, Krate opens apps that are published on Krate, where every app is checked first. Ask whoever sent it to publish it and send you the link.")
            }
        }
    }

    /// Files: pick a .krate (or anything; the bytes decide).
    static func pickFile() {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.data], asCopy: true)
        picker.delegate = FilePicked.shared
        top?.present(picker, animated: true)
    }

    /// Words a person pasted or typed: the Krate link inside them.
    static func openPasted(_ words: String?) {
        let text = (words ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let found = text.split(whereSeparator: { $0.isWhitespace }).map(String.init).compactMap { word -> URL? in
            let w = word.contains("://") ? word : "https://" + word
            guard let u = URL(string: w), linkId(u) != nil else { return nil }
            return u
        }.first
        guard let found else {
            say("That isn't a Krate link", "Krate links look like hub.krate.tech/a/ and a code. Ask whoever sent it for the app's link.")
            return
        }
        openLink(found)
    }
}

/// Krate's index on iPhone (guideline 4.7.4): the apps the hub lists on
/// phones, each with its universal link (hub.krate.tech/a/<id>). The
/// Player opens these and nothing else; an app's place in it is asked of
/// the hub once a session (/phone/app answers `listed`).
enum PhoneIndex {
    static let lock = NSLock()
    nonisolated(unsafe) static var listed: [String: Bool] = [:]
    /// Seen in the hub's list this session: a store card or page said so.
    static func saw(_ hash: String, _ yes: Bool = true) {
        guard !hash.isEmpty else { return }
        lock.lock(); listed[hash] = yes; lock.unlock()
    }
    static func answer(_ hash: String) -> Bool? {
        lock.lock(); defer { lock.unlock() }
        return listed[hash]
    }
    static func known(_ hash: String) -> Bool { answer(hash) == true }
    /// True when it is listed, false when it is not, nil offline.
    static func check(_ hash: String) async -> Bool? {
        if let known = answer(hash) { return known }
        do {
            let yes = try await Hub.page(hash).listed
            saw(hash, yes)
            return yes
        } catch StoreError.gone {
            saw(hash, false)
            return false
        } catch HubError.status(let code, _) where code == 404 || code == 410 || code == 451 {
            saw(hash, false)
            return false
        } catch {
            return nil
        }
    }
}

final class FilePicked: NSObject, UIDocumentPickerDelegate {
    static let shared = FilePicked()
    func documentPicker(_ c: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        if let u = urls.first { DispatchQueue.main.async { Router.openFile(u) } }
    }
}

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

// MARK: - Cells shared by Home and the Store

/// An empty, offline or error state, with the action that fixes it.
final class StatusCell: UICollectionViewCell {
    var skeleton: UIView?
    /// Studio's krShim while the list loads: two cards in the shape of the
    /// ones coming, a light passing over them, never a spinner on a page.
    func showLoading() {
        contentConfiguration = nil
        guard skeleton == nil else { return }
        let col = UIStackView()
        col.axis = .vertical
        col.spacing = 16
        for _ in 0..<2 {
            let card = UIView()
            card.backgroundColor = .kPanel
            card.layer.cornerRadius = 20
            card.layer.cornerCurve = .continuous
            card.clipsToBounds = true
            let shot = Shimmer(radius: 0)
            let icon = Shimmer(radius: 12)
            let l1 = Shimmer(radius: 5), l2 = Shimmer(radius: 5)
            for v in [shot, icon, l1, l2] { card.addSubview(v); v.translatesAutoresizingMaskIntoConstraints = false }
            NSLayoutConstraint.activate([
                shot.topAnchor.constraint(equalTo: card.topAnchor), shot.leadingAnchor.constraint(equalTo: card.leadingAnchor),
                shot.trailingAnchor.constraint(equalTo: card.trailingAnchor), shot.heightAnchor.constraint(equalTo: card.widthAnchor, multiplier: 0.5),
                icon.topAnchor.constraint(equalTo: shot.bottomAnchor, constant: 16), icon.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 16),
                icon.widthAnchor.constraint(equalToConstant: 52), icon.heightAnchor.constraint(equalToConstant: 52),
                icon.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -16),
                l1.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 12), l1.topAnchor.constraint(equalTo: icon.topAnchor, constant: 6),
                l1.widthAnchor.constraint(equalTo: card.widthAnchor, multiplier: 0.36), l1.heightAnchor.constraint(equalToConstant: 14),
                l2.leadingAnchor.constraint(equalTo: l1.leadingAnchor), l2.topAnchor.constraint(equalTo: l1.bottomAnchor, constant: 10),
                l2.widthAnchor.constraint(equalTo: card.widthAnchor, multiplier: 0.52), l2.heightAnchor.constraint(equalToConstant: 12),
            ])
            col.addArrangedSubview(card)
        }
        contentView.addSubview(col)
        col.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            col.topAnchor.constraint(equalTo: contentView.topAnchor),
            col.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            col.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            col.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -8),
        ])
        col.isAccessibilityElement = true
        col.accessibilityLabel = "Loading apps"
        col.accessibilityTraits = .updatesFrequently
        skeleton = col
        Motion.play(col, 0.4, Motion.ease, from: { $0.alpha = 0 })
    }
    func show(_ config: UIContentUnavailableConfiguration) {
        let was = contentConfiguration as? UIContentUnavailableConfiguration
        // The same answer again (a retry that failed): the card stays, its
        // arrow finishes its turn.
        if skeleton == nil, let was, was.text == config.text, was.secondaryText == config.secondaryText, Motion.spinning(contentView) {
            return Motion.stopSpin(in: contentView)
        }
        skeleton?.removeFromSuperview()
        skeleton = nil
        springDue = was?.text != config.text
        var c = config
        c.textProperties.font = kFont(.title3, .semibold)
        c.textProperties.color = .kInk
        c.secondaryTextProperties.color = .kInk2
        c.imageProperties.tintColor = .kInk3
        contentConfiguration = c
    }
    /// A new card (offline, nothing found) springs in once it is on screen.
    var springDue = false
    func springIfDue() {
        guard springDue, window != nil else { return }
        springDue = false
        Motion.springIn(contentView)
    }
    override func layoutSubviews() {
        super.layoutSubviews()
        Motion.pressButtons(in: contentView)
        springIfDue()
    }
    override func didMoveToWindow() {
        super.didMoveToWindow()
        springIfDue()
    }
}

@MainActor func offlineState(retry: @escaping () -> Void) -> UIContentUnavailableConfiguration {
    var c = UIContentUnavailableConfiguration.empty()
    c.image = UIImage(systemName: "wifi.slash")
    c.text = "Krate can't reach the internet"
    c.secondaryText = "Check Wi-Fi or mobile data, then try again."
    var b = UIButton.Configuration.filled()
    b.title = "Try again"
    b.image = UIImage(systemName: "arrow.clockwise", withConfiguration: UIImage.SymbolConfiguration(textStyle: .subheadline, scale: .medium))
    b.imagePadding = 8
    b.baseBackgroundColor = .kBtn
    b.baseForegroundColor = .kBtnInk
    b.cornerStyle = .capsule
    c.button = b
    // The arrow turns while the retry is out (StatusCell stops it).
    c.buttonProperties.primaryAction = UIAction { a in
        let arrow = (a.sender as? UIView).flatMap { Motion.symbol(in: $0) }
        Motion.spin(arrow)
        retry()
    }
    return c
}

/// The account, as Apple draws a profile picture beside a large title
/// (Health's Summary, the App Store): a 44 point button whose circle is
/// 34 points, the person's picture or initials once signed in, the
/// system's person glyph before. It takes you to Account.
@MainActor func accountButton() -> UIButton {
    let b = HitButton(type: .custom)
    b.accessibilityIdentifier = "tap:avatar"
    b.accessibilityLabel = "Account"
    b.addAction(UIAction { _ in Router.tabs?.selectedIndex = 3 }, for: .touchUpInside)
    b.frame = CGRect(x: 0, y: 0, width: 44, height: 44)
    b.adjustsImageWhenHighlighted = false
    let side = BrandBar.avatarSide
    var was = Account.shared.signedIn
    let paint = { [weak b] in
        guard let b else { return }
        // Signed in or out: the new picture pops in.
        if was != Account.shared.signedIn, b.window != nil { Motion.popUp(b) }
        was = Account.shared.signedIn
        let me = Account.shared.me ?? [:]
        if Account.shared.signedIn {
            let name = (me["name"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? (me["login"] as? String) ?? "K"
            b.setImage(roundAvatar(initialsAvatar(name, side: 102), side: side).withRenderingMode(.alwaysOriginal), for: .normal)
            b.accessibilityValue = name
            if let s = me["avatar_url"] as? String, let u = URL(string: s), !s.isEmpty {
                Task { if let (d, _) = try? await URLSession.shared.data(from: u), let img = UIImage(data: d) {
                    b.setImage(roundAvatar(img, side: side).withRenderingMode(.alwaysOriginal), for: .normal) } }
            }
        } else {
            b.setImage(UIImage(systemName: "person.crop.circle.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: side, weight: .regular))?
                .withTintColor(.kInk3, renderingMode: .alwaysOriginal), for: .normal)
            b.accessibilityValue = "Not signed in"
        }
    }
    paint()
    NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { _ in MainActor.assumeIsolated { paint() } }
    Motion.press(b)
    return b
}

@MainActor func roundAvatar(_ img: UIImage, side: CGFloat) -> UIImage {
    UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { _ in
        UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: side, height: side)).addClip()
        // Filled, never stretched: a wide picture is cut to the circle.
        let s = max(side / max(img.size.width, 1), side / max(img.size.height, 1))
        let w = img.size.width * s, h = img.size.height * s
        img.draw(in: CGRect(x: (side - w) / 2, y: (side - h) / 2, width: w, height: h))
    }
}

/// One header for every page, the system's own: a root tab and a list
/// page wear the large title as Settings, Health and the App Store draw
/// it (on the 17 Pro its baseline 91 points under the status bar, its
/// leading edge on the page's 16 point margin, the first section about 15
/// points under its baseline), and a page about one thing (an app, a
/// setting) the small centred title Settings' own pages wear. The bar
/// folds the large title as the page scrolls.
///
/// Two things ride on the large title, as Apple's own apps carry them:
/// Home's stacking mark, its visible height the title's cap height and
/// centred on it, and the account picture, centred on the title's row with
/// its 44 point button on the right margin, as Health's profile button is.
/// They sit on the bar's large-title label (UIKit has no public accessory
/// there), so they move, fold and fade with it; if a later iOS draws the
/// title another way they step aside: the mark is dropped and the picture
/// goes to the bar's own trailing button.
@MainActor final class BrandBar {
    /// Apple's profile picture beside a large title: its circle.
    static let avatarSide: CGFloat = 34
    /// The mark's visible part is 85% of its picture (KrateMark.png).
    static let markInk: CGFloat = 0.85
    static let markGap: CGFloat = 8

    weak var vc: UIViewController?
    var words: String
    var mark: UIImageView?
    var avatar: UIButton?
    weak var onLabel: UILabel?
    var fellBack = false

    /// Every bar, so a push can take its picture out of the shared
    /// navigation bar while another page is on top.
    static let all = NSHashTable<BrandBar>.weakObjects()

    init(_ vc: UIViewController, title: String, large: String? = nil, mark: Bool, account: Bool) {
        self.vc = vc
        words = large ?? title
        BrandBar.all.add(self)
        vc.navigationItem.title = title
        if let large { BrandBar.wear(vc.navigationItem, large: large, under: nil) }
        vc.navigationItem.largeTitleDisplayMode = .always
        if mark {
            let m = UIImageView(image: UIImage(named: "KrateMark"))
            m.contentMode = .scaleAspectFit
            m.isAccessibilityElement = false
            m.accessibilityIdentifier = "title:mark"
            self.mark = m
            // The title's words start after the mark: an indent on this
            // page's own large-title look, so no other page moves.
            let font = UIFont.systemFont(ofSize: BrandBar.largeSize, weight: .bold)
            let p = NSMutableParagraphStyle()
            p.firstLineHeadIndent = (BrandBar.markSide(font) * BrandBar.markInk + BrandBar.markGap).rounded()
            for (get, set) in [
                ({ (i: UINavigationItem) in i.standardAppearance }, { (i: UINavigationItem, a: UINavigationBarAppearance) in i.standardAppearance = a }),
                ({ (i: UINavigationItem) in i.scrollEdgeAppearance }, { (i: UINavigationItem, a: UINavigationBarAppearance) in i.scrollEdgeAppearance = a }),
            ] {
                let a = get(vc.navigationItem) ?? UINavigationBarAppearance(idiom: .phone)
                var attrs = a.largeTitleTextAttributes
                attrs[.paragraphStyle] = p
                a.largeTitleTextAttributes = attrs
                set(vc.navigationItem, a)
            }
        }
        if account { avatar = accountButton() }
    }

    /// A large title other than the bar's own (Home's greeting), and the
    /// line under it. iOS 26 draws both while the folded bar keeps the
    /// page's name; earlier systems show the greeting in both places.
    static func wear(_ item: UINavigationItem, large: String, under: String?) {
        if #available(iOS 26.0, *) {
            item.largeTitle = large
            // The line under it reads as a line of its own, the
            // subheadline's size in the page's quieter ink (the bar's own
            // subtitle is caption-sized and takes no font).
            if let under {
                let l = (item.largeSubtitleView as? UILabel) ?? UILabel()
                l.font = kFont(.subheadline, .semibold)
                l.adjustsFontForContentSizeCategory = true
                l.textColor = .secondaryLabel
                l.text = under
                l.accessibilityIdentifier = "title:under"
                item.largeSubtitleView = l
            } else {
                item.largeSubtitleView = nil
            }
            // At the top the bar stays clear, so Home's glow shows through.
            if item.scrollEdgeAppearance == nil {
                let edge = UINavigationBarAppearance()
                edge.configureWithTransparentBackground()
                item.scrollEdgeAppearance = edge
            }
        } else {
            item.title = large
        }
    }

    /// Change the large title (the greeting moves with the clock): the
    /// label is looked for again by its new words.
    func retitle(large: String, under: String?) {
        guard let vc, large != words || under != nil else { return }
        words = large
        onLabel = nil
        BrandBar.wear(vc.navigationItem, large: large, under: under)
        vc.navigationController?.navigationBar.setNeedsLayout()
        DispatchQueue.main.async { [weak self] in self?.align() }
    }

    /// The large title's size: the text style's, as the system draws it.
    static var largeSize: CGFloat { UIFont.preferredFont(forTextStyle: .largeTitle).pointSize }
    static func markSide(_ font: UIFont) -> CGFloat { (font.capHeight / markInk).rounded() }

    /// The large-title label for this page. iOS 26 draws it inside the
    /// page's own scroll view (a _UINavigationBarLargeTitleView at the top
    /// of the list), earlier systems inside the bar: both are looked in.
    func largeLabel() -> UILabel? {
        guard let vc, let nav = vc.navigationController, nav.topViewController === vc else { return nil }
        func walk(_ v: UIView, _ depth: Int) -> UILabel? {
            if let l = v as? UILabel, l.font.pointSize >= 28, l.text == words || l.attributedText?.string == words, !l.isHidden { return l }
            guard depth > 0 else { return nil }
            for s in v.subviews where !(s is UICollectionViewCell || s is UITableViewCell) {
                if let f = walk(s, depth - 1) { return f }
            }
            return nil
        }
        return walk(vc.view, 4) ?? walk(nav.navigationBar, 12)
    }

    /// Put the mark and the picture on the large title. Called after every
    /// layout and scroll: cheap once the label is found, and idempotent.
    func align() {
        guard let label = (onLabel?.window != nil ? onLabel : nil) ?? largeLabel(), let w = label.window else { return }
        let f = label.font ?? .systemFont(ofSize: BrandBar.largeSize, weight: .bold)
        let text = label.textRect(forBounds: label.bounds, limitedToNumberOfLines: 1)
        let baseline = text.minY + (text.height - f.lineHeight) / 2 + f.ascender
        let capMid = baseline - f.capHeight / 2
        if onLabel !== label {
            onLabel = label
            if let mark { label.addSubview(mark) }
        }
        if let mark {
            let side = BrandBar.markSide(f)
            // Its ink starts on the title's own leading edge.
            let pad = side * (1 - BrandBar.markInk) / 2
            let want = CGRect(x: text.minX - pad, y: capMid - side / 2, width: side, height: side).integral
            if mark.frame != want { mark.frame = want }
        }
        guard let avatar, !fellBack else { return }
        // The 44 point button ends on the right margin, centred on the
        // title's capitals. Touches there go to the navigation bar (its
        // frame runs down over the large title), so it sits in the bar
        // while the bar holds it whole, else on the page's own view; never
        // in the title's own views, which pass touches through. It follows
        // the title as the list scrolls, fading as the title goes under.
        let m = sideMargin(w.bounds.width)
        let mid = label.convert(CGPoint(x: 0, y: capMid), to: w).y
        let inWindow = CGRect(x: w.bounds.width - m - 44, y: mid - 22, width: 44, height: 44)
        let bar = vc?.navigationController?.navigationBar
        // Another page on top: the bar is theirs.
        if let nav = vc?.navigationController, nav.topViewController !== vc { avatar.alpha = 0; avatar.isUserInteractionEnabled = false; return }
        guard let host = bar.flatMap({ $0.convert($0.bounds, to: w).contains(inWindow) ? $0 : nil }) ?? vc?.view else { return }
        if avatar.superview !== host { host.addSubview(avatar) }
        let want = host.convert(inWindow, from: w).integral
        if avatar.frame != want { avatar.frame = want }
        let top = w.safeAreaInsets.top
        let fade = max(0, min(1, (inWindow.minY - top) / 24))
        if avatar.alpha != fade { avatar.alpha = fade }
        avatar.isUserInteractionEnabled = fade > 0.5
        avatar.accessibilityElementsHidden = fade < 0.5
    }

    /// The page is up: if the bar drew no large title to sit on, the
    /// picture goes to the bar's trailing button instead.
    func appeared() {
        align()
        guard let vc, let avatar, avatar.superview == nil, !fellBack else { return }
        fellBack = true
        let item = UIBarButtonItem(customView: avatar)
        if #available(iOS 26.0, *) { item.hidesSharedBackground = true }
        vc.navigationItem.rightBarButtonItem = item
        print("header: no large title to carry the picture on \(words)")
    }
}

/// Root tabs and list pages say `.always`; a page pushed on them that left
/// its mode at `.automatic` would inherit it. A page about one thing wears
/// the small title, as Settings' own pages do; a list keeps the large one.
@MainActor final class LargeTitles: NSObject, UINavigationControllerDelegate {
    static let shared = LargeTitles()
    func navigationController(_ nav: UINavigationController, willShow vc: UIViewController, animated: Bool) {
        if vc !== nav.viewControllers.first && vc.navigationItem.largeTitleDisplayMode == .automatic {
            vc.navigationItem.largeTitleDisplayMode = .never
        }
        // A page's picture lives in the shared bar: it fades out with its
        // page on a push, and back in when its page returns.
        for brand in BrandBar.all.allObjects where brand.vc?.navigationController === nav {
            guard let avatar = brand.avatar, avatar.superview != nil else { continue }
            let mine = brand.vc === vc
            if !mine { avatar.isUserInteractionEnabled = false }
            let change = { avatar.alpha = mine ? 1 : 0 }
            if animated, let tc = nav.transitionCoordinator {
                tc.animate(alongsideTransition: { _ in change() }, completion: { _ in MainActor.assumeIsolated { brand.align() } })
            } else { change(); brand.align() }
        }
    }
}

/// A button whose touch area is at least 44 points either way, however
/// small it is drawn (Apple's minimum target).
final class HitButton: UIButton {
    override func point(inside p: CGPoint, with e: UIEvent?) -> Bool {
        let dx = max(0, (44 - bounds.width) / 2), dy = max(0, (44 - bounds.height) / 2)
        return bounds.insetBy(dx: -dx, dy: -dy).contains(p)
    }
}

// MARK: - Home's header

/// What Home says at the top: a greeting for the hour, with the person's
/// first name when it fits beside their picture, and today's date.
struct Greeting {
    var title: String
    var date: String

    @MainActor static func now(_ at: Date = Date()) -> Greeting {
        let h = Calendar.current.component(.hour, from: at)
        let hello = h < 5 ? "Up late" : h < 12 ? "Good morning" : h < 17 ? "Good afternoon" : h < 22 ? "Good evening" : "Up late"
        var title = hello
        if Account.shared.me != nil {
            let first = Who.now.name.split(separator: " ").first.map(String.init) ?? ""
            let named = "\(hello), \(first)"
            let font = UIFont.systemFont(ofSize: BrandBar.largeSize, weight: .bold)
            let room = (UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.screen.bounds.width }.first ?? 390) - 2 * 20 - 44 - 12
            if !first.isEmpty, first != "You", (named as NSString).size(withAttributes: [.font: font]).width <= room { title = named }
        }
        let f = DateFormatter()
        f.setLocalizedDateFormatFromTemplate("EEEEdMMMM")
        return Greeting(title: title, date: f.string(from: at))
    }
}

/// A soft light behind Home's greeting, mixed from the colours of the
/// apps the person opens most lately (each icon's most vivid colour), so
/// it is theirs and changes as they use Krate. Before any app, Krate's
/// own blue, violet and teal. It drifts slowly unless Reduce Motion is on,
/// and is lighter on a light page.
final class AmbientGlow: UIView {
    static let height: CGFloat = 460
    private var blobs: [CAGradientLayer] = []
    private let fade = CAGradientLayer()
    private var hashes: [String] = []
    private static let start: [UIColor] = [UIColor(hex: 0x3d6df0), UIColor(hex: 0x7c5cff), UIColor(hex: 0x0e9f9a)]
    private var colors: [UIColor] = AmbientGlow.start

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        accessibilityIdentifier = "home:glow"
        for _ in 0 ..< 3 {
            let b = CAGradientLayer()
            b.type = .radial
            b.startPoint = CGPoint(x: 0.5, y: 0.5)
            b.endPoint = CGPoint(x: 1, y: 1)
            layer.addSublayer(b)
            blobs.append(b)
        }
        // The light ends in the page itself, never in a line.
        fade.colors = [UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
        fade.locations = [0, 0.45, 1]
        layer.mask = fade
        paint()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (v: AmbientGlow, _: UITraitCollection) in v.paint() }
        NotificationCenter.default.addObserver(forName: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.drift() }
        }
    }
    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        let w = bounds.width, h = bounds.height
        // Three lights: one high on the left, one on the right under the
        // picture, one low in the middle.
        let spots: [(CGFloat, CGFloat, CGFloat)] = [(0.12, 0.18, 1.05), (0.92, 0.22, 0.95), (0.5, 0.62, 1.2)]
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (b, s) in zip(blobs, spots) {
            let side = w * s.2
            b.bounds = CGRect(x: 0, y: 0, width: side, height: side)
            b.position = CGPoint(x: w * s.0, y: h * s.1)
        }
        fade.frame = bounds
        CATransaction.commit()
        drift()
    }

    /// The apps to take colours from, most recent first.
    func show(_ hashes: [String]) {
        guard hashes != self.hashes else { return }
        self.hashes = hashes
        Task { [weak self] in
            var found: [UIColor] = []
            for h in hashes {
                guard found.count < 3 else { break }
                let img: UIImage?
                if let c = Pics.cached("icon", h) { img = c } else { img = await Pics.get("icon", h) }
                if let img, let c = AmbientGlow.vivid(img) { found.append(c) }
            }
            guard let self, self.hashes == hashes else { return }
            var next = found
            for c in AmbientGlow.start where next.count < 3 { next.append(c) }
            self.colors = next
            UIView.transition(with: self, duration: 0.6, options: [.transitionCrossDissolve, .allowUserInteraction]) { self.paint() }
        }
    }

    private func paint() {
        let dark = traitCollection.userInterfaceStyle == .dark
        let strength: [CGFloat] = dark ? [0.55, 0.45, 0.35] : [0.30, 0.26, 0.20]
        for (i, b) in blobs.enumerated() {
            let c = colors[safe: i] ?? AmbientGlow.start[i]
            b.colors = [c.withAlphaComponent(strength[i]).cgColor, c.withAlphaComponent(0).cgColor]
        }
    }

    /// Each light wanders a little, out of step with the others.
    private func drift() {
        for (i, b) in blobs.enumerated() {
            b.removeAnimation(forKey: "drift")
            guard !UIAccessibility.isReduceMotionEnabled, window != nil || superview != nil else { continue }
            let a = CABasicAnimation(keyPath: "position")
            let p = b.position
            let dx: [CGFloat] = [28, -24, 18], dy: [CGFloat] = [14, 18, -16]
            a.fromValue = NSValue(cgPoint: p)
            a.toValue = NSValue(cgPoint: CGPoint(x: p.x + dx[i], y: p.y + dy[i]))
            a.duration = [11, 14, 17][i]
            a.autoreverses = true
            a.repeatCount = .infinity
            a.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            a.isRemovedOnCompletion = false
            b.add(a, forKey: "drift")
        }
    }

    /// An icon's most vivid colour: the brightest saturated pixel of a
    /// 12 x 12 copy, lifted so a dark icon still gives light. Nil for an
    /// icon with no colour in it (grey, black, white).
    static func vivid(_ img: UIImage) -> UIColor? {
        let n = 12
        var px = [UInt8](repeating: 0, count: n * n * 4)
        guard let cg = img.cgImage,
              let ctx = CGContext(data: &px, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                  space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.interpolationQuality = .medium
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: n, height: n))
        var best: (score: CGFloat, h: CGFloat, s: CGFloat) = (0, 0, 0)
        for i in 0 ..< n * n {
            let a = CGFloat(px[i * 4 + 3]) / 255
            guard a > 0.5 else { continue }
            let c = UIColor(red: CGFloat(px[i * 4]) / 255 / a, green: CGFloat(px[i * 4 + 1]) / 255 / a, blue: CGFloat(px[i * 4 + 2]) / 255 / a, alpha: 1)
            var h: CGFloat = 0, s: CGFloat = 0, v: CGFloat = 0
            c.getHue(&h, saturation: &s, brightness: &v, alpha: nil)
            let score = s * (0.35 + v)
            if s > 0.3, v > 0.18, score > best.score { best = (score, h, s) }
        }
        guard best.score > 0 else { return nil }
        return UIColor(hue: best.h, saturation: min(1, max(0.55, best.s)), brightness: 0.95, alpha: 1)
    }
}

// MARK: - Home

/// Home is the person's own: the link they copied, the apps they opened,
/// and one door to the store (Start here). The store itself, its shelves
/// and search, live in the Store tab, so Home never becomes a second one.
final class HomeVC: UIViewController, UICollectionViewDelegate {
    enum Sec: Hashable { case paste, recent, welcome, picks }
    enum Item: Hashable { case paste, recent(String), welcome, pick(Int) }

    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Sec, Item>!
    var recent: [Opened] = []
    var picks: [StoreApp] = []
    var picksTitle = "Start here"
    var picksSub = "Picked by Krate"
    var pasteShown = false
    var brand: BrandBar!
    let arrival = Arrival()
    /// Home is the page in front (the welcome card's plane flies only then).
    static var showing = false { didSet { if showing != oldValue { NotificationCenter.default.post(name: shown, object: nil) } } }
    static let shown = Notification.Name("krate.home-shown")

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        HomeVC.showing = false
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        brand = BrandBar(self, title: "Home", large: Greeting.now().title, mark: false, account: true)
        view.addSubview(glow)
        navigationItem.backButtonTitle = "Home"
        pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: [UTType.url.identifier, UTType.plainText.identifier])

        cv = UICollectionView(frame: view.bounds, collectionViewLayout: layout())
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .clear
        cv.delegate = self
        cv.alwaysBounceVertical = true
        cv.refreshControl = UIRefreshControl()
        cv.refreshControl?.addAction(UIAction { [weak self] _ in self?.reload() }, for: .valueChanged)
        view.addSubview(cv)
        // The glow sits behind the list, so the list is no longer the
        // view's first child: say which one the bar folds its title by.
        setContentScrollView(cv, for: .top)
        makeSource()
        NotificationCenter.default.addObserver(forName: .kList, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reload() }
        }
        NotificationCenter.default.addObserver(forName: .kLibrary, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.refreshRecent() }
        }
        for n in [UIPasteboard.changedNotification, UIApplication.didBecomeActiveNotification] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.checkPasteboard() }
            }
        }
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.greet() }
        }
        reload()
        checkPasteboard()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        glow.frame = CGRect(x: 0, y: 0, width: view.bounds.width, height: AmbientGlow.height)
        brand.align()
        follow()
    }
    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        greet()
        arrival.land(cv, ds)
    }
    func scrollViewDidScroll(_ s: UIScrollView) {
        guard s === cv else { return }
        brand.align()
        follow()
    }

    /// Home's glow: the colours of the apps this person opens, behind the
    /// greeting. It rises with the page and fades as the title folds.
    let glow = AmbientGlow()
    func follow() {
        guard let cv else { return }
        let y = cv.contentOffset.y + cv.adjustedContentInset.top
        glow.transform = CGAffineTransform(translationX: 0, y: -max(0, y) * 0.6)
        glow.alpha = max(0, min(1, 1 - y / 240))
    }

    /// The greeting follows the clock: looked at whenever Home shows.
    func greet() {
        let g = Greeting.now()
        brand.retitle(large: g.title, under: g.date)
    }

    var warmed = false
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        brand.appeared()
        HomeVC.showing = true
        guard !warmed else { return }
        warmed = true
        // Once Home is up: build the other tabs' screens and ready the next
        // app's web view while the person is still reading, so the first
        // tap on each answers at once.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
            guard !WarmWeb.cold else { return }
            for nav in self?.tabBarController?.viewControllers ?? [] {
                (nav as? UINavigationController)?.topViewController?.loadViewIfNeeded()
            }
            WarmWeb.prepare()
        }
    }

    func layout() -> UICollectionViewLayout {
        UICollectionViewCompositionalLayout { [weak self] index, env in
            let width = env.container.contentSize.width
            let m = sideMargin(width)
            let sec = self?.ds?.sectionIdentifier(for: index) ?? .welcome
            let head = NSCollectionLayoutBoundarySupplementaryItem(
                layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(60)),
                elementKind: UICollectionView.elementKindSectionHeader, alignment: .top)
            head.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
            switch sec {
            case .paste, .welcome:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(120)))
                let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
                // The first card sits right under the large title, as
                // Settings' first card does (16 points under its baseline).
                // Home's greeting has its date under it: a little more air.
                s.contentInsets = NSDirectionalEdgeInsets(top: index == 0 ? 12 : 8, leading: m, bottom: sec == .welcome ? 24 : 20, trailing: m)
                return s
            case .recent:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .absolute(80), heightDimension: .estimated(112)))
                let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .absolute(80), heightDimension: .estimated(112)), subitems: [item])
                let s = NSCollectionLayoutSection(group: group)
                s.orthogonalScrollingBehavior = .continuous
                s.interGroupSpacing = 16
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 24, trailing: m)
                s.boundarySupplementaryItems = [head]
                s.supplementaryContentInsetsReference = .none
                return s
            case .picks:
                let w = min(width - 2 * m, 560)
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(400)))
                let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .absolute(w - 24), heightDimension: .estimated(400)), subitems: [item])
                let s = NSCollectionLayoutSection(group: group)
                s.orthogonalScrollingBehavior = .groupPaging
                s.interGroupSpacing = 12
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 28, trailing: m)
                s.boundarySupplementaryItems = [head]
                s.supplementaryContentInsetsReference = .none
                return s
            }
        }
    }

    func makeSource() {
        let recentCell = UICollectionView.CellRegistration<RecentCell, String> { [weak self] cell, _, hash in
            if let o = self?.recent.first(where: { $0.app.hash == hash }) { cell.show(o.app) }
        }
        let paste = UICollectionView.CellRegistration<PasteCell, Item> { [weak self] cell, _, _ in
            cell.show(target: self)
        }
        let welcome = UICollectionView.CellRegistration<WelcomeCell, Item> { [weak self] cell, _, _ in
            cell.show(compact: !(self?.recent.isEmpty ?? true))
        }
        let pick = UICollectionView.CellRegistration<HeroCell, Item> { [weak self] cell, _, item in
            guard case .pick(let n) = item, let a = self?.picks[safe: n] else { return }
            cell.show(a, index: n)
        }
        ds = UICollectionViewDiffableDataSource<Sec, Item>(collectionView: cv) { cv, path, item in
            switch item {
            case .recent(let h): return cv.dequeueConfiguredReusableCell(using: recentCell, for: path, item: h)
            case .paste: return cv.dequeueConfiguredReusableCell(using: paste, for: path, item: item)
            case .welcome: return cv.dequeueConfiguredReusableCell(using: welcome, for: path, item: item)
            case .pick: return cv.dequeueConfiguredReusableCell(using: pick, for: path, item: item)
            }
        }
        let header = UICollectionView.SupplementaryRegistration<StoreHeader>(elementKind: UICollectionView.elementKindSectionHeader) { [weak self] h, _, path in
            guard let self, let sec = self.ds.sectionIdentifier(for: path.section) else { return }
            switch sec {
            case .recent:
                h.show("Recently opened", more: { [weak self] in self?.tabBarController?.selectedIndex = 2 })
            case .picks:
                h.show(self.picksTitle, sub: self.picksSub, more: { [weak self] in self?.tabBarController?.selectedIndex = 1 })
                h.more.accessibilityLabel = "See the Store"
            default: h.show("")
            }
        }
        ds.supplementaryViewProvider = { cv, _, path in cv.dequeueConfiguredReusableSupplementary(using: header, for: path) }
    }

    func apply() {
        var snap = NSDiffableDataSourceSnapshot<Sec, Item>()
        // "Open an app someone sent you" is always Home's first card: full
        // before anything was opened, compact after.
        snap.appendSections([.welcome])
        snap.appendItems([.welcome])
        snap.reconfigureItems([.welcome])
        if pasteShown { snap.appendSections([.paste]); snap.appendItems([.paste]) }
        if !recent.isEmpty {
            snap.appendSections([.recent])
            snap.appendItems(recent.prefix(12).map { .recent($0.app.hash) })
        }
        if !picks.isEmpty {
            snap.appendSections([.picks])
            snap.appendItems(picks.indices.map { .pick($0) })
            snap.reconfigureItems(picks.indices.map { .pick($0) })
        }
        ds.apply(snap, animatingDifferences: false)
        arrival.land(cv, ds)
    }

    func refreshRecent() {
        let now = Settings.library.filter { Settings.allows($0.app.age) && !Settings.blocked.contains($0.app.author) }
        guard now.map(\.app.hash) != recent.map(\.app.hash) else { return }
        recent = now
        apply()
        glow.show(recent.prefix(6).map(\.app.hash))
    }

    func reload() {
        recent = Settings.library.filter { Settings.allows($0.app.age) && !Settings.blocked.contains($0.app.author) }
        apply()
        glow.show(recent.prefix(6).map(\.app.hash))
        Task {
            if let (sections, _) = try? await Hub.front() {
                // The store's own picks; before there are any, what is new.
                let first = sections.first { $0.kind == "hero" } ?? sections.first
                picks = Array((first?.apps ?? []).prefix(5))
                // The proof pictures (`-heroall`): every app in the Store on
                // the hero card, to show the stage suits each of them.
                if CommandLine.arguments.contains("-heroall") {
                    var seen = Set<String>()
                    picks = sections.flatMap(\.apps).filter { seen.insert($0.id).inserted }
                    // `-heroextra <hash> <name>`: a gallery app with a computer's
                    // picture, from the hub's /shot, joins them.
                    if let i = CommandLine.arguments.firstIndex(of: "-heroextra"), i + 2 < CommandLine.arguments.count {
                        let h = CommandLine.arguments[i + 1]
                        var extra = StoreApp([String: Any]())
                        extra.id = h
                        extra.name = CommandLine.arguments[i + 2]
                        extra.summary = "From the gallery"
                        extra.shots = [StoreShot(url: "\(Settings.hub)/shot/\(h)", w: 1800, h: 1280, phone: false)]
                        picks.append(extra)
                    }
                    print("heroall: \(picks.map(\.name).joined(separator: ", "))")
                }
                picksTitle = first?.kind == "hero" ? first?.title ?? "Start here" : "From the Store"
                picksSub = first?.kind == "hero" ? first?.subtitle ?? "" : first?.title ?? ""
            }
            cv.refreshControl?.endRefreshing()
            apply()
            print("index: \(picks.count) picks, \(recent.count) recent, age \(Settings.age)")
        }
    }


    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        guard let item = ds.itemIdentifier(for: path) else { return }
        switch item {
        case .pick(let n): if let a = picks[safe: n] { showPage(a, from: self) }
        case .recent(let h): if let o = recent.first(where: { $0.app.hash == h }) { Router.run(o.app) }
        default: break
        }
    }

    // MARK: the link you copied

    /// Whether the clipboard holds a link, asked without reading it, so iOS
    /// shows no paste prompt. The Paste button reads it, by the person's tap.
    func checkPasteboard() {
        let pb = UIPasteboard.general
        guard pb.changeCount != Settings.d.integer(forKey: "pasteSeen"), pb.hasURLs || pb.hasStrings else {
            setPaste(false)
            return
        }
        pb.detectPatterns(for: [.probableWebURL]) { [weak self] result in
            let yes = (try? result.get())?.contains(.probableWebURL) ?? false
            DispatchQueue.main.async { self?.setPaste(yes) }
        }
    }

    func setPaste(_ on: Bool) {
        guard on != pasteShown else { return }
        pasteShown = on
        apply()
    }

    override func canPaste(_ itemProviders: [NSItemProvider]) -> Bool { true }

    override func paste(itemProviders: [NSItemProvider]) {
        Settings.d.set(UIPasteboard.general.changeCount, forKey: "pasteSeen")
        setPaste(false)
        guard let p = itemProviders.first else { return }
        if p.canLoadObject(ofClass: URL.self) {
            _ = p.loadObject(ofClass: URL.self) { url, _ in DispatchQueue.main.async { Router.openPasted(url?.absoluteString) } }
        } else {
            _ = p.loadObject(ofClass: String.self) { s, _ in DispatchQueue.main.async { Router.openPasted(s) } }
        }
    }
}

/// Home's first card, always: how apps arrive, and the ways in. Before
/// anything was opened it says it in full; after, it is compact (one line,
/// the two buttons side by side), and never goes away.
///
/// Its paper plane glides now and then, the way Studio's preview scenes
/// breathe: off to the top right, back in from the bottom left, every few
/// seconds, only while the card is on screen and Home is in front, never
/// with Reduce Motion. While a link is being opened (pasted, tapped, a
/// file), the plane keeps flying and Studio's loading line runs under the
/// words.
final class WelcomeCell: UICollectionViewCell {
    let panel = Panel(radius: Theme.card, color: .kSurface)
    /// The plane sits in its own soft tile, which clips it: the glide reads
    /// as a message leaving and a new one arriving, and the tile never
    /// stands empty beside the title.
    let tile = UIView()
    let glyph = UIImageView(image: UIImage(systemName: "paperplane.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 19, weight: .semibold)))
    let spinner = UIActivityIndicatorView(style: .medium)
    let title = label("Open an app someone sent you", .headline, .semibold)
    let words = label("", .subheadline, color: .kInk2)
    var buttons: UIStackView!
    var store: UIButton!
    var file: UIButton!
    var compact = false
    var timer: Timer?
    var busy = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        panel.layer.borderWidth = 1
        tile.backgroundColor = .kAccentSoft
        tile.layer.cornerRadius = 12
        tile.layer.cornerCurve = .continuous
        tile.clipsToBounds = true
        glyph.tintColor = .kAccent
        glyph.contentMode = .center
        glyph.accessibilityIdentifier = "welcome:plane"
        spinner.color = .kAccent
        spinner.hidesWhenStopped = true
        for v in [glyph, spinner] as [UIView] {
            tile.addSubview(v)
            v.translatesAutoresizingMaskIntoConstraints = false
            v.centerXAnchor.constraint(equalTo: tile.centerXAnchor).isActive = true
            v.centerYAnchor.constraint(equalTo: tile.centerYAnchor).isActive = true
        }
        title.accessibilityTraits = .header
        file = studioButton("Open a file", primary: false, image: UIImage(systemName: "folder"), id: "tap:open-file") { Router.pickFile() }
        store = studioButton("Browse the Store", primary: true, id: "tap:to-store") { Router.tabs?.selectedIndex = 1 }
        buttons = stack([store, file], spacing: 10)
        buttons.distribution = .fillEqually
        let text = stack([title, words], spacing: 3)
        let head = stack([tile, text], axis: .horizontal, spacing: 12, align: .top)
        let s = stack([head, buttons], spacing: 16)
        contentView.addSubview(panel)
        panel.addSubview(s)
        for v in [panel, s, tile] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            tile.widthAnchor.constraint(equalToConstant: 44),
            tile.heightAnchor.constraint(equalToConstant: 44),
            panel.topAnchor.constraint(equalTo: contentView.topAnchor),
            panel.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            panel.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            panel.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            s.topAnchor.constraint(equalTo: panel.topAnchor, constant: 16),
            s.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 16),
            s.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -16),
            s.bottomAnchor.constraint(equalTo: panel.bottomAnchor, constant: -16),
        ])
        panel.accessibilityIdentifier = "welcome"
        show(compact: false)
        NotificationCenter.default.addObserver(forName: .kOpening, object: nil, queue: .main) { [weak self] n in
            let on = (n.object as? Bool) ?? false
            MainActor.assumeIsolated { self?.opening(on) }
        }
        for n in [HomeVC.shown, UIApplication.didBecomeActiveNotification, UIApplication.willResignActiveNotification] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.keepTime() }
            }
        }
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (c: WelcomeCell, _: UITraitCollection) in c.show(compact: c.compact) }
    }
    required init?(coder: NSCoder) { nil }

    /// A reused card never keeps a plane caught mid-glide.
    override func prepareForReuse() {
        super.prepareForReuse()
        glyph.layer.removeAllAnimations()
        glyph.transform = .identity
        glyph.alpha = 1
    }

    /// Full: the whole sentence, the buttons stacked. Compact: one short
    /// line, the buttons side by side (stacked again at the biggest text).
    func show(compact c: Bool) {
        compact = c
        if !busy {
            words.text = c ? "Tap a Krate link in any chat, or open a .krate file."
                : "Tap a Krate link in Messages, WhatsApp or Mail, or open a .krate file from Files. It opens here in seconds."
        }
        let big = traitCollection.preferredContentSizeCategory.isAccessibilityCategory
        buttons.axis = c && !big ? .horizontal : .vertical
        store.configuration?.title = c && !big ? "Store" : "Browse the Store"
        store.accessibilityLabel = "Browse the Store"
    }

    // MARK: the plane

    override func didMoveToWindow() {
        super.didMoveToWindow()
        keepTime()
    }

    /// The glide runs only while someone can see it.
    var seen: Bool {
        guard let w = window, HomeVC.showing, UIApplication.shared.applicationState == .active else { return false }
        return glyph.convert(glyph.bounds, to: w).intersects(w.bounds)
    }

    func keepTime() {
        let want = window != nil && HomeVC.showing && !Motion.off
        if want && timer == nil {
            let t = Timer(timeInterval: 5.5, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.glide() } }
            t.tolerance = 0.5
            RunLoop.main.add(t, forMode: .default)
            timer = t
        } else if !want {
            timer?.invalidate()
            timer = nil
        }
    }

    /// Off to the top right on --ease, back in from the bottom left on
    /// --spring: a message sent, 1.1 s in all. The tile clips it, and the
    /// plane always ends whole and in place.
    func glide() {
        guard seen, !Motion.off, !busy, glyph.layer.animationKeys() == nil else { return }
        Motion.run(0.45, Motion.curve(0.55, 0, 0.9, 0.4), {
            self.glyph.transform = Motion.moved(30, -30, 0.9)
        }, done: {
            UIView.performWithoutAnimation { self.glyph.transform = Motion.moved(-30, 30, 0.9) }
            Motion.run(Motion.enter + 0.2, Motion.spring, delay: 0.1, {
                self.glyph.transform = .identity
            }, done: { self.glyph.transform = .identity; self.glyph.alpha = 1 })
        })
    }

    /// A link is being read: the plane gives way to a spinner in its tile
    /// and the line under the title says so, in place. Nothing else moves.
    func opening(_ on: Bool) {
        guard busy != on else { return }
        busy = on
        if on {
            glyph.layer.removeAllAnimations()
            glyph.transform = .identity
            Motion.run(Motion.fade, Motion.ease, { self.glyph.alpha = 0 })
            spinner.startAnimating()
            UIView.transition(with: words, duration: Motion.fade, options: .transitionCrossDissolve) {
                self.words.text = "Opening the link\u{2026}"
                self.words.textColor = .kAccent
            }
        } else {
            spinner.stopAnimating()
            Motion.run(Motion.fade, Motion.ease, { self.glyph.alpha = 1 })
            UIView.transition(with: words, duration: Motion.fade, options: .transitionCrossDissolve) {
                self.words.textColor = .kInk2
                self.show(compact: self.compact)
            }
        }
    }
}


final class RecentCell: UICollectionViewCell {
    let icon = IconView(side: 64)
    let name = label("", .caption1, .medium, lines: 2, align: .center)
    override init(frame: CGRect) {
        super.init(frame: frame)
        let s = stack([icon, name], spacing: 6, align: .center)
        contentView.addSubview(s)
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: contentView.topAnchor),
            s.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            s.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            s.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
        ])
        isAccessibilityElement = true
        accessibilityTraits = .button
        accessibilityHint = "Opens it"
        accessibilityIdentifier = "recent"
    }
    required init?(coder: NSCoder) { nil }
    func show(_ app: AppInfo) {
        icon.show(app)
        name.text = app.name
        accessibilityLabel = app.name
    }
    override var isHighlighted: Bool { didSet { Motion.held(contentView, isHighlighted) } }
}

/// "Open the link you copied", with the system's Paste button: iOS reads
/// the clipboard for the tap, and asks nothing.
final class PasteCell: UICollectionViewCell {
    var control: UIPasteControl?
    let panel = Panel(radius: Theme.card, color: .kSurface)
    override init(frame: CGRect) {
        super.init(frame: frame)
        panel.layer.borderWidth = 1
        let glyph = UIImageView(image: UIImage(systemName: "link", withConfiguration: UIImage.SymbolConfiguration(textStyle: .title3, scale: .medium)))
        glyph.tintColor = .kAccent
        glyph.setContentHuggingPriority(.required, for: .horizontal)
        let title = label("Open the link you copied", .headline, .semibold)
        let words = label("Someone sent you a Krate app? It opens right here.", .subheadline, color: .kInk2)
        var cfg = UIPasteControl.Configuration()
        cfg.displayMode = .iconAndLabel
        cfg.cornerStyle = .capsule
        cfg.baseBackgroundColor = .kBtn
        cfg.baseForegroundColor = .kBtnInk
        let pc = UIPasteControl(configuration: cfg)
        pc.setContentHuggingPriority(.required, for: .horizontal)
        pc.setContentCompressionResistancePriority(.required, for: .horizontal)
        control = pc
        let text = stack([title, words], spacing: 2)
        let row = stack([glyph, text, pc], axis: .horizontal, spacing: 12, align: .center)
        contentView.addSubview(panel)
        panel.addSubview(row)
        for v in [panel, row] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            panel.topAnchor.constraint(equalTo: contentView.topAnchor),
            panel.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            panel.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            panel.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            row.topAnchor.constraint(equalTo: panel.topAnchor, constant: 14),
            row.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 16),
            row.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -14),
            row.bottomAnchor.constraint(equalTo: panel.bottomAnchor, constant: -14),
            pc.heightAnchor.constraint(equalToConstant: 40),
            pc.widthAnchor.constraint(greaterThanOrEqualToConstant: 92),
        ])
    }
    required init?(coder: NSCoder) { nil }
    func show(target: UIResponder?) { control?.target = target }
}

// MARK: - Report and Block

final class ReportVC: UIViewController {
    let app: AppInfo
    var onBlocked: (() -> Void)?
    let reasons = [("scam", "It's a scam or misleading", "Asks for money, passwords or personal details"),
                   ("harmful", "It's harmful or offensive", "Violence, hate, or not right for its rating"),
                   ("copyright", "It copies someone else's work", "Their app, name, art or music"),
                   ("broken", "It doesn't work", "It won't open, or stops working"),
                   ("other", "Something else", "Tell Krate in a few words below")]
    var picked: String?
    var rows: [UIButton] = []
    let note = UITextView()
    var send: UIButton!
    let content = UIStackView()

    init(app: AppInfo) {
        self.app = app
        super.init(nibName: nil, bundle: nil)
        if let s = sheetPresentationController {
            s.detents = [.large()]
            s.prefersGrabberVisible = true
        }
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        title = "Report"
        navigationItem.leftBarButtonItem = UIBarButtonItem(systemItem: .cancel, primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) })
        let scroll = UIScrollView()
        scroll.keyboardDismissMode = .interactive
        scroll.followsKeyboard()
        view.addSubview(scroll)
        scroll.translatesAutoresizingMaskIntoConstraints = false
        content.axis = .vertical
        content.spacing = 10
        scroll.addSubview(content)
        content.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.topAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            content.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 16),
            content.leadingAnchor.constraint(equalTo: scroll.frameLayoutGuide.leadingAnchor, constant: 20),
            content.trailingAnchor.constraint(equalTo: scroll.frameLayoutGuide.trailingAnchor, constant: -20),
            content.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -24),
        ])
        askView()
    }

    func askView() {
        content.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let head = label("What's wrong with \(app.name)?", .title2, .bold)
        head.accessibilityTraits = .header
        content.addArrangedSubview(head)
        content.addArrangedSubview(label("Krate reads every report. You don't need an account, and the maker isn't told who sent it.", .subheadline, color: .kInk2))
        content.setCustomSpacing(18, after: content.arrangedSubviews.last!)
        rows = reasons.map { why, title, hint in
            var c = UIButton.Configuration.filled()
            c.baseBackgroundColor = .kPanel
            c.baseForegroundColor = .kInk
            c.cornerStyle = .large
            c.title = title
            c.subtitle = hint
            c.titleAlignment = .leading
            c.image = UIImage(systemName: "circle")
            c.imagePlacement = .leading
            c.imagePadding = 12
            c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in var a = a; a.font = kFont(.body, .semibold); return a }
            c.subtitleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
                var a = a
                a.font = kFont(.footnote)
                a.foregroundColor = .kInk2
                return a
            }
            c.contentInsets = NSDirectionalEdgeInsets(top: 14, leading: 14, bottom: 14, trailing: 14)
            let b = UIButton(configuration: c, primaryAction: UIAction { [weak self] _ in self?.choose(why) })
            b.contentHorizontalAlignment = .leading
            b.accessibilityLabel = title
            b.accessibilityHint = hint
            return b
        }
        rows.forEach { content.addArrangedSubview($0) }
        content.setCustomSpacing(18, after: rows.last!)
        content.addArrangedSubview(label("Anything else? (optional)", .subheadline, .semibold, color: .kInk2))
        note.font = kFont(.body)
        note.adjustsFontForContentSizeCategory = true
        note.backgroundColor = .kPanel
        note.textColor = .kInk
        note.layer.cornerRadius = 14
        note.layer.cornerCurve = .continuous
        note.textContainerInset = UIEdgeInsets(top: 12, left: 10, bottom: 12, right: 10)
        note.heightAnchor.constraint(greaterThanOrEqualToConstant: 96).isActive = true
        note.isScrollEnabled = false
        note.accessibilityLabel = "Anything else, optional"
        content.addArrangedSubview(note)
        content.setCustomSpacing(18, after: note)
        send = button("Send report", .filled) { [weak self] in self?.sendReport() }
        send.isEnabled = false
        content.addArrangedSubview(send)
        if !app.author.isEmpty {
            content.addArrangedSubview(button("Block \(app.author)", .plain, big: true) { [weak self] in self?.confirmBlock() })
        }
    }

    func choose(_ why: String) {
        picked = why
        UISelectionFeedbackGenerator().selectionChanged()
        for (i, b) in rows.enumerated() {
            let on = reasons[i].0 == why
            var c = b.configuration!
            c.image = UIImage(systemName: on ? "checkmark.circle.fill" : "circle")
            c.baseBackgroundColor = on ? .kAccentSoft : .kPanel
            c.imageColorTransformer = UIConfigurationColorTransformer { _ in on ? .kAccent : .kInk3 }
            b.configuration = c
            b.accessibilityTraits = on ? [.button, .selected] : .button
        }
        send.isEnabled = true
    }

    func sendReport() {
        guard let why = picked else { return }
        send.configuration?.showsActivityIndicator = true
        send.isEnabled = false
        let words = note.text.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            let sent = (try? await Hub.json("/report/app/\(app.hash)", method: "POST",
                                            body: ["why": why == "broken" ? "other" : why,
                                                   "note": ([why == "broken" ? "It doesn't work." : "", words].filter { !$0.isEmpty }.joined(separator: " ")) + " (from the iPhone Player)"])) != nil
            print("report: \(why) \(sent ? "sent" : "failed")")
            if sent {
                var list = Settings.reports
                list.insert(SentReport(hash: app.hash, name: app.name, why: reasons.first { $0.0 == why }?.1 ?? why, at: Date()), at: 0)
                Settings.reports = Array(list.prefix(100))
                Settings.post(.kList)
                doneView()
            } else {
                send.configuration?.showsActivityIndicator = false
                send.isEnabled = true
                Router.say("Your report didn't send", "Check Wi-Fi or mobile data, then tap Send report again.")
            }
        }
    }

    func doneView() {
        content.arrangedSubviews.forEach { $0.removeFromSuperview() }
        // Studio's done moment: the disc pops on its spring, the tick draws,
        // then the words rise after it.
        let glyph = UIView()
        let mark = doneMark(side: 64, delay: 0.05)
        glyph.addSubview(mark)
        mark.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([mark.centerXAnchor.constraint(equalTo: glyph.centerXAnchor), mark.topAnchor.constraint(equalTo: glyph.topAnchor),
                                     mark.bottomAnchor.constraint(equalTo: glyph.bottomAnchor)])
        content.addArrangedSubview(glyph)
        let title = label("Thanks. Krate will look at it.", .title2, .bold, align: .center)
        let words = label("\(app.name) is off the list while Krate reviews your report. You'll find it under Reports you've sent in Settings.", .body, color: .kInk2, align: .center)
        content.addArrangedSubview(title)
        content.addArrangedSubview(words)
        Motion.obUp(title, delay: 0.35)
        Motion.obUp(words, delay: 0.44)
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        content.setCustomSpacing(24, after: content.arrangedSubviews.last!)
        content.addArrangedSubview(button("Done", .filled) { [weak self] in self?.dismiss(animated: true) { toast("Report sent") } })
        if !app.author.isEmpty && !Settings.blocked.contains(app.author) {
            content.addArrangedSubview(button("Also block \(app.author)", .tinted) { [weak self] in self?.confirmBlock() })
        }
        UIAccessibility.post(notification: .screenChanged, argument: content.arrangedSubviews[1])
    }

    func confirmBlock() {
        let a = UIAlertController(title: "Block \(app.author)?",
                                  message: "You won't see their apps, and their links won't open here. You can unblock them in Settings.",
                                  preferredStyle: .alert)
        a.addAction(UIAlertAction(title: "Block", style: .destructive) { [weak self] _ in self?.block() })
        a.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(a, animated: true)
    }

    func block() {
        if !Settings.blocked.contains(app.author) { Settings.blocked.append(app.author) }
        print("block: \(app.author)")
        let who = app.author
        let after = onBlocked
        dismiss(animated: true) {
            after?()
            toast("\(who) is blocked")
        }
    }
}

// MARK: - One app, running

/// The page's state, read every quarter second while an app opens: the
/// web Player keeps it in window.__krate (player.js `report`).
let probe = """
const r = window.__krate || {};
const failed = r.exit !== undefined || !!r.trap || r.state === 'refused' || !!r.error || !!r.sceneRefused;
let gpu = null;
if (r.needs3d && failed) {
  try { gpu = !!(navigator.gpu && await navigator.gpu.requestAdapter()); } catch (e) { gpu = false; }
}
const rows = r.state === 'consent'
  ? [...document.querySelectorAll('#consentRows li:not(.away) span b')].map((b) => b.textContent.trim()).filter(Boolean)
  : [];
return JSON.stringify({
  state: r.state || '', words: (document.getElementById('loadingWords') || {}).textContent || '',
  exit: r.exit === undefined ? null : r.exit, trap: r.trap || null, refused: r.refused || null,
  scene: r.sceneRefused || null, error: r.error ? String(r.error).slice(0, 300) : null,
  store: r.storeKey || null, needs3d: !!r.needs3d, gpu, rows,
  drawn: !!(r.marks && r.marks.firstFrame !== undefined) && !!(document.getElementById('veil') || {}).hidden,
});
"""

/// The next app's web view, made while nothing else is happening: its web
/// process is already running and the Player's files are in its cache, so
/// opening an app does not wait for either. One is kept ready at a time.
@MainActor enum WarmWeb {
    static var spare: WKWebView?
    static func make() -> WKWebView {
        let config = WKWebViewConfiguration()
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = []
        // The hub's run page reads this and leaves the bar, footer and its
        // own Report to this host (K-1446). "Mobile/15E148" is what Safari
        // carries there, kept so the page still reads as a phone.
        config.applicationNameForUserAgent = "Mobile/15E148 KratePlayer/1"
        return WKWebView(frame: .zero, configuration: config)
    }
    static var cold: Bool { UserDefaults.standard.bool(forKey: "cold") }
    /// Called when the Player is idle: after Home first draws, after an app closes.
    static func prepare() {
        guard spare == nil, !cold else { return }
        let w = make()
        // A blank page on the hub's origin starts the web process and puts
        // the run page's own files in the cache (the hub keeps them five
        // minutes, then answers "not changed"), and nothing else.
        let files = ["player.css", "player.js", "krate_web.js", "krate_web_bg.wasm", "validator.wasm", "bridge.js",
                     "ring.js", "audio.js", "org-data.js", "shared-store.js", "secret-store.js", "senses.js", "devices.js",
                     "media.js", "folders.js", "scene3d.js", "gpu.js", "org-device.js", "hosts.js", "geist-var-latin.woff2",
                     "krate-mark-3d-96.png", "app-worker.js"]
        let list = files.map { "'\($0)'" }.joined(separator: ",")
        w.loadHTMLString("<!doctype html><script>for (const f of [\(list)]) fetch('/player/' + f).catch(() => {})</script>",
                         baseURL: Hub.url("/"))
        spare = w
    }
    static func take() -> WKWebView {
        if let w = spare {
            spare = nil
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { MainActor.assumeIsolated { prepare() } }
            return w
        }
        return make()
    }
}

/// One app, full screen, the way the other Krate Players run one: Krate's
/// launch screen while it opens, then no bar over it, and Krate's menu
/// under the clock -- touch and hold the top -- with Close, Restart,
/// Share, Allowed and Report (Report carries Block). Anything that goes
/// wrong is said in plain words with the button that fixes it.
final class AppVC: UIViewController, WKUIDelegate, WKNavigationDelegate, UIGestureRecognizerDelegate {
    var app: AppInfo
    var web: WKWebView!
    let band = UIView()
    /// The hold-the-top strip: the sensor area, and never less than this.
    static let bandAtLeast: CGFloat = 28
    /// The strip under the clock that is Krate's to hold, added to the
    /// app's safe area so an app keeps its own controls out of it.
    static let bandBelowSafe: CGFloat = 20
    var pinned: NSKeyValueObservation?
    var menuShade: UIView?
    let launch = LaunchView()
    var problem: UIView?
    var poll: Timer?
    var started = Date()
    var lastState = ""
    var rows: [String] = []
    var store: String?
    var settled = false
    var settledAt: Date?
    var done = false
    var loadAsked: Double = 0

    init(app: AppInfo) {
        self.app = app
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask { .allButUpsideDown }
    // A running app has the whole screen: no clock, the home indicator
    // fading away. Krate's menu brings both back.
    override var prefersHomeIndicatorAutoHidden: Bool { settled && menuShade == nil }
    override var prefersStatusBarHidden: Bool { settled && menuShade == nil }
    override var preferredStatusBarUpdateAnimation: UIStatusBarAnimation { .fade }

    func chromeChanged() {
        UIView.animate(withDuration: 0.25) { self.setNeedsStatusBarAppearanceUpdate() }
        setNeedsUpdateOfHomeIndicatorAutoHidden()
    }
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { settled ? .bottom : [] }

    override func loadView() {
        let root = UIView()
        root.backgroundColor = .kBg
        web = WarmWeb.take()
        web.uiDelegate = self
        web.navigationDelegate = self
        // The app's notifications come to the Player (Notify.swift): WebKit
        // here has no web Notification API.
        NoticeBridge.attach(web, app: app)
        #if DEBUG || targetEnvironment(simulator)
        web.isInspectable = true
        #endif
        web.isOpaque = false
        web.backgroundColor = .kBg
        web.scrollView.backgroundColor = .kBg
        // Edge to edge, and still: the page lays itself out under the
        // sensor area (viewport-fit=cover) and handles the keyboard through
        // visualViewport, so the web view must neither inset nor scroll it.
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.scrollView.isScrollEnabled = false
        web.scrollView.bounces = false
        web.scrollView.alwaysBounceVertical = false
        pinned = web.scrollView.observe(\.contentOffset, options: [.new]) { sv, _ in
            if sv.contentOffset != .zero { DispatchQueue.main.async { sv.contentOffset = .zero } }
        }
        web.translatesAutoresizingMaskIntoConstraints = false
        band.translatesAutoresizingMaskIntoConstraints = false
        band.isAccessibilityElement = true
        band.accessibilityLabel = "Krate's menu"
        band.accessibilityHint = "Touch and hold for Close, Restart, Share, Allowed and Report"
        band.accessibilityTraits = .button
        launch.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(web)
        root.addSubview(band)
        root.addSubview(launch)
        // The app draws on the whole screen. The clear strip over the
        // sensor area takes the hold for Krate's menu, as on the native
        // Players; the app's own touches start below it.
        let bandFloor = band.heightAnchor.constraint(greaterThanOrEqualToConstant: AppVC.bandAtLeast)
        let bandSafe = band.bottomAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor)
        bandSafe.priority = .defaultHigh
        NSLayoutConstraint.activate([
            band.topAnchor.constraint(equalTo: root.topAnchor),
            band.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            band.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bandFloor, bandSafe,
            web.topAnchor.constraint(equalTo: root.topAnchor),
            web.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            web.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            launch.topAnchor.constraint(equalTo: root.topAnchor),
            launch.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            launch.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            launch.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(held(_:)))
        hold.minimumPressDuration = 0.5
        hold.allowableMovement = 14
        band.addGestureRecognizer(hold)
        launch.onClose = { [weak self] in self?.close() }
        view = root
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        // The top of the screen beside the island is the system's: touches
        // there never arrive. The hold strip reaches 20 points under the
        // safe area, and the page's env(safe-area-inset-top) says so too.
        additionalSafeAreaInsets.top = AppVC.bandBelowSafe
        start()
    }

    func start() {
        problem?.removeFromSuperview()
        problem = nil
        launch.show(app)
        settled = false
        done = false
        lastState = ""
        rows = []
        started = Date()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
        loadAsked = Date().timeIntervalSince1970 * 1000
        web.load(URLRequest(url: Hub.url("/run/\(app.hash)")))
        print("open: \(app.name) \(app.hash.prefix(12))")
        every(WarmWeb.cold ? 0.25 : 0.1)
    }

    func every(_ seconds: TimeInterval) {
        poll?.invalidate()
        poll = Timer.scheduledTimer(withTimeInterval: seconds, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
    }

    func stop() {
        poll?.invalidate()
        poll = nil
        NoticeBridge.detach(web)
        web.stopLoading()
        web.loadHTMLString("", baseURL: nil)
    }

    func close() {
        // Shown, used a while and closed without a problem: a good open,
        // which the one review prompt counts (Reach.swift, Review).
        if settled, problem == nil, let at = settledAt, Date().timeIntervalSince(at) >= 15 { Review.good() }
        stop()
        dismiss(animated: true) {
            WarmWeb.prepare()
            Review.maybeAsk()
        }
    }

    func tick() {
        guard !done else { return }
        web.callAsyncJavaScript(probe, arguments: [:], in: nil, in: .page) { [weak self] result in
            guard let self, case .success(let v) = result, let s = v as? String,
                  let o = (try? JSONSerialization.jsonObject(with: Data(s.utf8))) as? [String: Any] else { return }
            self.saw(o)
        }
        if !settled && problem == nil && lastState != "consent" && Date().timeIntervalSince(started) > 30 { slow() }
    }

    func saw(_ o: [String: Any]) {
        guard !done else { return }
        let state = o["state"] as? String ?? ""
        if let s = o["store"] as? String { store = s }
        if state == "consent", let r = o["rows"] as? [String], !r.isEmpty { rows = r }
        let exit = o["exit"] as? Int
        let trap = o["trap"] as? String
        let refused = o["refused"] as? [String: Any]
        let failed = exit != nil || trap != nil || state == "refused" || o["error"] is String
        defer { lastState = state }
        if state != lastState {
            print("state: \(state.isEmpty ? "-" : state) \(o["words"] as? String ?? "")")
            // Time on the sheet is the person reading, not a slow load.
            if lastState == "consent" { started = Date() }
        }

        // A 3D app on a phone with no 3D device: said as that, never as a crash.
        if (o["needs3d"] as? Bool) == true, (o["gpu"] as? Bool) == false, failed || o["scene"] is String {
            print("problem: no 3D device")
            return needs3D()
        }
        if state == "refused" {
            let title = refused?["title"] as? String ?? ""
            // Cancel on the permission sheet: the person said no; close.
            if title == "Not opened" { print("consent: cancelled"); return close() }
            print("problem: refused \(title)")
            return show(problem: ProblemView(symbol: "exclamationmark.triangle", tint: .kOrange,
                                             title: title.isEmpty ? "\(app.name) didn't open" : title,
                                             words: refused?["words"] as? String ?? "Something stopped it opening.",
                                             actions: [("Try again", .filled, { [weak self] in self?.start() }),
                                                       ("Close", .plain, { [weak self] in self?.close() })]))
        }
        if let exit {
            print("problem: exit \(exit)")
            return exit == 0 ? ended() : crashed()
        }
        if trap != nil { print("problem: trap"); return crashed() }
        if o["error"] is String, !settled { print("problem: page error"); return crashed() }

        switch state {
        case "consent":
            // The page's own sheet rises from the bottom: Krate's launch
            // screen steps aside for it.
            if lastState != "consent" { launch.hide(); remember(allowed: nil) }
        case "app", "signin", "file":
            if lastState == "consent" { remember(allowed: rows) }
            else if !settled && lastState != state { remember(allowed: rows.isEmpty ? [] : rows) }
            // The cover lifts on the app's first picture, once the page's
            // own loading veil is gone: never onto a half-made page.
            if !settled {
                let since = launch.appSince ?? Date()
                launch.appSince = since
                if (o["drawn"] as? Bool) == true || state != "app" || Date().timeIntervalSince(since) > 2 { settle() }
            }
        default:
            launch.progress(o["words"] as? String ?? "", since: started)
        }
    }

    func remember(allowed: [String]?) {
        Settings.opened(app, store: store, allowed: allowed)
    }

    func settle() {
        Timing.shown("open")
        web.evaluateJavaScript("JSON.stringify({m: (window.__krate||{}).marks||{}, nav: performance.timing.navigationStart, rs: performance.getEntriesByType('resource').map(e => [e.name.split('/').pop().slice(0,24), Math.round(e.duration), e.transferSize])})") { [weak self] v, _ in
            guard let self, let v = v as? String else { return }
            if let d = try? JSONSerialization.jsonObject(with: Data(v.utf8)) as? [String: Any], let nav = (d["nav"] as? NSNumber)?.doubleValue,
               let m = d["m"] as? [String: Any], let first = (m["firstFrame"] as? NSNumber)?.doubleValue {
                print("timing: load asked to page start \(Int(nav - self.loadAsked)) ms, page start to first frame \(Int(first)) ms")
            }
        }
        settled = true
        settledAt = Date()
        every(1)
        launch.hide()
        chromeChanged()
        setNeedsUpdateOfScreenEdgesDeferringSystemGestures()
        showGrab()
        UIAccessibility.post(notification: .screenChanged, argument: web)
        // -scrolltest: push the page and the web view the way the keyboard
        // does, then say where they ended up (both must stay at zero).
        if UserDefaults.standard.bool(forKey: "scrolltest") {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
                guard let self else { return }
                self.web.scrollView.setContentOffset(CGPoint(x: 0, y: 300), animated: false)
                self.web.evaluateJavaScript("window.scrollTo(0, 400); document.scrollingElement.scrollTop = 400")
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
                    self.web.evaluateJavaScript("(() => { const r = (id) => { const e = document.getElementById(id) || document.querySelector(id); if (!e) return null; const b = e.getBoundingClientRect(); return [Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)]; }; const k = (window.__krate || {}).cube || {}; const cv = document.getElementById('screen'); const g = cv.getContext('2d'); const px = (x, y) => Array.from(g.getImageData(x, y, 1, 1).data).join(','); const K = cv.width / cv.clientWidth; const pix = { size: [cv.width, cv.height], k: K, top2: px(30, 2), top80: px(30, Math.round(80*K)), mid: px(30, Math.round(400*K)), b850: px(30, Math.round(850*K)), b870: px(30, cv.height - 3), b830: px(30, Math.round(830*K)), b800: px(30, Math.round(800*K)), b838: px(30, Math.round(838*K)) }; { const col = g.getImageData(30, 0, 1, cv.height).data; let a = 0; while (a < cv.height && col[a*4] === 255 && col[a*4+1] === 255) a++; let b = cv.height - 1; while (b > 0 && col[b*4] === 255 && col[b*4+1] === 255) b--; pix.drawn = [a, b, (a/K).toFixed(1), (b/K).toFixed(1)]; const row = g.getImageData(0, Math.round(300*K), cv.width, 1).data; let l = 0; while (l < cv.width && row[l*4] === 255) l++; pix.left = l; } const at = document.elementFromPoint(40, innerHeight - 20); const sb = getComputedStyle(document.documentElement).getPropertyValue('--strip-b'); return JSON.stringify({pix, y: scrollY, ih: innerHeight, vv: visualViewport.height, bottom: at ? (at.id || at.className || at.tagName) + ' ' + getComputedStyle(at).backgroundColor : null, stripB: sb, htmlBg: getComputedStyle(document.documentElement).backgroundColor, body: document.body.className, bg: getComputedStyle(document.body).backgroundColor, stage: r('stage'), frame: r('.frame'), canvas: r('canvas'), safe: k.safe, cube: [k.x, k.y, k.strip, k.band]}); })()") { v, _ in
                        print("scrolltest: offset \(self.web.scrollView.contentOffset.y) inset \(self.web.scrollView.adjustedContentInset.top) web \(self.web.frame) page \(v ?? "")")
                    }
                }
            }
        }
    }

    // MARK: plain words when it goes wrong

    func show(problem view: UIView) {
        done = true
        poll?.invalidate()
        problem?.removeFromSuperview()
        launch.hide()
        problem = view
        view.translatesAutoresizingMaskIntoConstraints = false
        self.view.addSubview(view)
        NSLayoutConstraint.activate([
            view.topAnchor.constraint(equalTo: self.view.topAnchor),
            view.leadingAnchor.constraint(equalTo: self.view.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: self.view.trailingAnchor),
            view.bottomAnchor.constraint(equalTo: self.view.bottomAnchor),
        ])
        view.alpha = 0
        UIView.animate(withDuration: 0.25) { view.alpha = 1 }
        UIAccessibility.post(notification: .screenChanged, argument: view)
    }

    /// A 3D app that could not get 3D graphics, said as its real cause:
    /// the simulator (so it is never mistaken for a phone fault), an iOS
    /// before WebGPU, or a rare GPU error on an iPhone that has it.
    func needs3D() {
        let name = app.name
        #if targetEnvironment(simulator)
        show(problem: ProblemView(
            symbol: "cube.transparent", tint: .kAccent,
            title: "The iPhone simulator has no 3D graphics",
            words: "\(name) runs on a real iPhone.",
            actions: [("Send to a computer", .tinted, { [weak self] in self?.menuShare() }),
                      ("Close", .plain, { [weak self] in self?.close() })]))
        #else
        if #available(iOS 26.0, *) {
            show(problem: ProblemView(
                symbol: "cube.transparent", tint: .kOrange,
                title: "\(name) couldn't start its 3D graphics",
                words: "Something went wrong on this iPhone's side. Try again, or send it to a computer to play it there.",
                actions: [("Try again", .filled, { [weak self] in self?.start() }),
                          ("Send to a computer", .tinted, { [weak self] in self?.menuShare() }),
                          ("Close", .plain, { [weak self] in self?.close() })]))
        } else {
            show(problem: ProblemView(
                symbol: "cube.transparent", tint: .kAccent,
                title: "\(name) needs iOS 26 for its 3D graphics",
                words: "Update your iPhone in Settings > General > Software Update.",
                actions: [("Open Settings", .filled, {
                              if let u = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(u) }
                          }),
                          ("Send to a computer", .tinted, { [weak self] in self?.menuShare() }),
                          ("Close", .plain, { [weak self] in self?.close() })]))
        }
        #endif
    }

    func crashed() {
        show(problem: ProblemView(
            symbol: "exclamationmark.triangle", tint: .kOrange,
            title: "\(app.name) stopped working",
            words: "Something inside the app went wrong. Try again, and if it keeps happening, let Krate know.",
            actions: [("Try again", .filled, { [weak self] in self?.start() }),
                      ("Report a problem", .tinted, { [weak self] in self?.menuReport() }),
                      ("Close", .plain, { [weak self] in self?.close() })]))
    }

    func ended() {
        show(problem: ProblemView(
            symbol: "checkmark.circle", tint: .kGreen, title: "\(app.name) has finished",
            words: "It closed itself. You can open it again whenever you like.",
            actions: [("Open again", .filled, { [weak self] in self?.start() }),
                      ("Close", .plain, { [weak self] in self?.close() })]))
    }

    func offline() {
        show(problem: ProblemView(
            symbol: "wifi.slash", tint: .kInk3, title: "Krate can't reach the internet",
            words: "\(app.name) opens from Krate over the internet. Check Wi-Fi or mobile data, then try again.",
            actions: [("Try again", .filled, { [weak self] in self?.start() }),
                      ("Close", .plain, { [weak self] in self?.close() })]))
    }

    func slow() {
        show(problem: ProblemView(
            symbol: "hourglass", tint: .kInk3, title: "This is taking longer than usual",
            words: "The connection may be slow. Keep waiting, or try again.",
            actions: [("Keep waiting", .filled, { [weak self] in
                guard let self else { return }
                self.problem?.removeFromSuperview()
                self.problem = nil
                self.done = false
                self.started = Date()
                self.launch.show(self.app)
                self.every(0.25)
            }), ("Try again", .tinted, { [weak self] in self?.start() }),
               ("Close", .plain, { [weak self] in self?.close() })]))
    }

    func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) { failedLoad(e) }
    func webView(_ w: WKWebView, didFail n: WKNavigation!, withError e: Error) { failedLoad(e) }
    func failedLoad(_ e: Error) {
        let code = (e as NSError).code
        guard code != NSURLErrorCancelled, code != 102 /* frame load interrupted */ else { return }
        print("problem: load \(code)")
        offline()
    }

    /// The app's own links leave for Safari; the hub's pages stay here.
    func webView(_ w: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        guard let url = action.request.url, action.targetFrame?.isMainFrame ?? true else { return decisionHandler(.allow) }
        let home = URL(string: Settings.hub)?.host
        if url.scheme == "about" || url.host == home || lastState == "signin" || action.navigationType == .other && url.host == nil {
            return decisionHandler(.allow)
        }
        if ["http", "https", "mailto", "tel", "sms"].contains(url.scheme ?? "") {
            UIApplication.shared.open(url)
            return decisionHandler(.cancel)
        }
        decisionHandler(.allow)
    }

    func webView(_ w: WKWebView, createWebViewWith c: WKWebViewConfiguration, for action: WKNavigationAction,
                 windowFeatures f: WKWindowFeatures) -> WKWebView? {
        if let url = action.request.url { UIApplication.shared.open(url) }
        return nil
    }

    // Camera and microphone: the web Player's own sheet asked already, and
    // iOS asks once more for the app. Nothing is granted silently.
    func webView(_ w: WKWebView, requestMediaCapturePermissionFor o: WKSecurityOrigin,
                 initiatedByFrame f: WKFrameInfo, type: WKMediaCaptureType,
                 decisionHandler: @escaping (WKPermissionDecision) -> Void) {
        decisionHandler(.prompt)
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
            hint.inset = UIEdgeInsets(top: 6, left: 12, bottom: 6, right: 12)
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
            ("checkmark.shield", "Allowed", "What it can use", #selector(menuAccess)),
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
        chromeChanged()
        // It slides in rather than fading: glass that fades in from nothing
        // is not drawn.
        glass.transform = CGAffineTransform(translationX: 0, y: -(top + 90))
        UIView.animate(withDuration: 0.32, delay: 0, usingSpringWithDamping: 0.86, initialSpringVelocity: 0) {
            glass.transform = .identity
        }
        UIAccessibility.post(notification: .screenChanged, argument: row.arrangedSubviews.first)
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
        chromeChanged()
    }

    @objc func menuClose() {
        liftMenu()
        close()
    }

    @objc func menuRestart() {
        liftMenu()
        start()
    }

    @objc func menuShare() {
        liftMenu()
        guard let link = URL(string: app.link) else { return }
        shareSheet(link, from: self)
    }

    @objc func menuAccess() {
        liftMenu()
        let lines = rows.isEmpty ? app.data : rows
        let said = lines.isEmpty
            ? "Nothing. It asked for nothing on this iPhone, and keeps nothing about you."
            : lines.map { "\u{2022} \($0)" }.joined(separator: "\n")
        let alert = UIAlertController(title: rows.isEmpty ? "What \(app.name) can use" : "You allowed \(app.name) to", message: said, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }

    /// Report, with Block in the same sheet: the two things a person does
    /// about an app they do not want.
    @objc func menuReport() {
        liftMenu()
        let r = ReportVC(app: app)
        r.onBlocked = { [weak self] in self?.close() }
        present(UINavigationController(rootViewController: r), animated: true)
    }
}

/// Krate's launch screen while an app opens: its icon, name and maker over
/// a bar that fills. While the permission sheet is up it steps back to
/// the top and lets touches through to the sheet.
/// Krate's mark, three layers in a box, drawn as Studio draws it (krIso in
/// studio/ui/loaders.js): each layer a top, left and right face with a white
/// edge. It stacks in bottom first (krStack: the mark arriving), and while
/// the thing it stands for is still loading it breathes, the layers parting
/// and closing (krPart).
final class StackMark: UIView {
    let side: CGFloat
    /// Bottom first: k = 2, 1, 0 as Studio orders them.
    private var layers: [(k: Int, layer: CALayer)] = []
    private var breathing = false

    init(side: CGFloat = 84) {
        self.side = side
        super.init(frame: CGRect(x: 0, y: 0, width: side, height: side))
        isAccessibilityElement = false
        let u = side / 100
        let faces: [(String, [CGPoint], UIColor)] = [
            ("tp", [CGPoint(x: 50, y: 0), CGPoint(x: 92, y: 21), CGPoint(x: 50, y: 42), CGPoint(x: 8, y: 21)], UIColor(hex: 0x5b9dff)),
            ("lf", [CGPoint(x: 8, y: 21), CGPoint(x: 50, y: 42), CGPoint(x: 50, y: 54), CGPoint(x: 8, y: 33)], UIColor(hex: 0x1f74f0)),
            ("rt", [CGPoint(x: 50, y: 42), CGPoint(x: 92, y: 21), CGPoint(x: 92, y: 33), CGPoint(x: 50, y: 54)], UIColor(hex: 0x0f59d4)),
        ]
        for k in [2, 1, 0] {
            let y = CGFloat(6 + k * 15)
            let g = CALayer()
            g.frame = bounds
            for (_, points, fill) in faces {
                let path = UIBezierPath()
                for (i, p) in points.enumerated() {
                    let q = CGPoint(x: p.x * u, y: (p.y + y) * u)
                    if i == 0 { path.move(to: q) } else { path.addLine(to: q) }
                }
                path.close()
                let f = CAShapeLayer()
                f.path = path.cgPath
                f.fillColor = fill.cgColor
                f.strokeColor = UIColor.white.withAlphaComponent(0.95).cgColor
                f.lineWidth = 1.4 * u
                f.lineJoin = .round
                g.addSublayer(f)
            }
            layer.addSublayer(g)
            layers.append((k, g))
        }
        NSLayoutConstraint.activate([widthAnchor.constraint(equalToConstant: side), heightAnchor.constraint(equalToConstant: side)])
    }
    required init?(coder: NSCoder) { nil }

    /// The time it takes to stack, from the call: the last layer's start
    /// plus its drop.
    static let stacked: TimeInterval = 0.12 + 2 * 0.19 + 0.62

    /// .iso.stack .ly -> .on: from 34 above and unseen, each layer drops
    /// into place on cubic-bezier(.3, 1.45, .55, 1) over 0.62 s, its opacity
    /// over 0.2 s; 120 ms in, then 190 ms between layers.
    func stackIn() {
        stop()
        let now = layer.convertTime(CACurrentMediaTime(), from: nil)
        for (i, (_, g)) in layers.enumerated() {
            g.removeAllAnimations()
            if Motion.off { continue }
            let start = now + 0.12 + Double(i) * 0.19
            let drop = CABasicAnimation(keyPath: "transform.translation.y")
            drop.fromValue = -34 * side / 100
            drop.toValue = 0
            drop.duration = 0.62
            drop.timingFunction = CAMediaTimingFunction(controlPoints: 0.3, 1.45, 0.55, 1)
            drop.beginTime = start
            drop.fillMode = .backwards
            let show = CABasicAnimation(keyPath: "opacity")
            show.fromValue = 0
            show.toValue = 1
            show.duration = 0.2
            show.beginTime = start
            show.fillMode = .backwards
            g.add(drop, forKey: "drop")
            g.add(show, forKey: "show")
        }
    }

    /// krPart, for as long as it is still loading: 1.5 s on --ease, again
    /// and again, 70 ms later per layer, the top lifting 6 and the bottom
    /// settling 6 at 42%.
    func breathe() {
        guard !breathing, !Motion.off else { return }
        breathing = true
        let now = layer.convertTime(CACurrentMediaTime(), from: nil)
        let ease = CAMediaTimingFunction(controlPoints: 0.22, 1, 0.36, 1)
        for (k, g) in layers {
            let part = CAKeyframeAnimation(keyPath: "transform.translation.y")
            let lift = CGFloat(1 - k) * -6 * side / 100
            part.values = [0, lift, 0]
            part.keyTimes = [0, 0.42, 1]
            part.timingFunctions = [ease, ease]
            part.duration = 1.5
            part.repeatCount = .infinity
            part.beginTime = now + Double(k) * 0.07
            g.add(part, forKey: "part")
        }
    }

    func stop() {
        breathing = false
        for (_, g) in layers { g.removeAnimation(forKey: "part") }
    }
}

final class LaunchView: UIView {
    let icon = StackMark(side: 84)
    let name = label("", .title2, .bold, lines: 2, align: .center)
    let maker = label("", .subheadline, color: .kInk2, lines: 1, align: .center)
    /// Kept for the steps it counts; what shows is Studio's boot line.
    let bar = UIProgressView(progressViewStyle: .default)
    let line = BootLine()
    let words = label("", .footnote, color: .kInk3, lines: 2, align: .center)
    let shut = UIButton(type: .system)
    var onClose: (() -> Void)?
    var groupY: NSLayoutConstraint!
    var passThrough = false
    var appSince: Date?
    static var closeTop: CGFloat {
        let w = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.windows.first }.first
        return (w?.safeAreaInsets.top ?? 47) + AppVC.bandBelowSafe + 8
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .kBg
        bar.progressTintColor = .kAccent
        bar.trackTintColor = .kRaised
        bar.layer.cornerRadius = 2
        bar.clipsToBounds = true
        let group = stack([icon, name, maker, line, words], spacing: 8, align: .center)
        group.setCustomSpacing(18, after: icon)
        group.setCustomSpacing(22, after: maker)
        addSubview(group)
        group.translatesAutoresizingMaskIntoConstraints = false
        var c = UIButton.Configuration.gray()
        c.image = UIImage(systemName: "xmark", withConfiguration: UIImage.SymbolConfiguration(pointSize: 14, weight: .bold))
        c.cornerStyle = .capsule
        c.baseForegroundColor = .kInk2
        shut.configuration = c
        shut.accessibilityLabel = "Close"
        shut.addAction(UIAction { [weak self] _ in self?.onClose?() }, for: .primaryActionTriggered)
        addSubview(shut)
        shut.translatesAutoresizingMaskIntoConstraints = false
        groupY = group.centerYAnchor.constraint(equalTo: centerYAnchor, constant: -20)
        NSLayoutConstraint.activate([
            groupY,
            group.centerXAnchor.constraint(equalTo: centerXAnchor),
            group.widthAnchor.constraint(lessThanOrEqualTo: widthAnchor, constant: -64),
            line.widthAnchor.constraint(equalToConstant: 120),
            line.heightAnchor.constraint(equalToConstant: 2),
            // A fixed place from the top, not the safe area: that changes
            // while the screen arrives (the clock hides, the hold strip
            // adds 20 points), and the X would travel with it.
            shut.topAnchor.constraint(equalTo: topAnchor, constant: LaunchView.closeTop),
            shut.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor, constant: -16),
            shut.widthAnchor.constraint(equalToConstant: 36),
            shut.heightAnchor.constraint(equalToConstant: 36),
        ])
        accessibilityViewIsModal = false
    }
    required init?(coder: NSCoder) { nil }

    func show(_ app: AppInfo) {
        name.text = app.name
        maker.text = app.author.isEmpty ? "" : "by \(app.author)"
        maker.isHidden = app.author.isEmpty
        bar.setProgress(0.08, animated: false)
        appSince = nil
        line.isHidden = false
        words.isHidden = false
        words.text = "Opening\u{2026}"
        passThrough = false
        backgroundColor = .kBg
        groupY.constant = -20
        isHidden = false
        alpha = 1
        line.isAccessibilityElement = true
        line.accessibilityLabel = "Opening \(app.name)"
        line.accessibilityTraits = .updatesFrequently
        // Played once the screen is in a window: layer animations added
        // before that never run, and the mark would arrive already stacked.
        introPending = true
        if window != nil { intro() }
    }
    private var opened: Date?
    private var introPending = false

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil && introPending { intro() }
    }

    /// Studio's opening: Krate's mark stacks in (krStack), the app's name and
    /// maker rise under it (krBootIn), and if the app is not ready once the
    /// mark has stacked, the mark breathes (krPart) until it is.
    private func intro() {
        introPending = false
        icon.stackIn()
        Motion.bootIn(name, delay: 0.3)
        Motion.bootIn(maker, delay: 0.38)
        Motion.lgIn(words, delay: 0.5)
        let shown = Date()
        opened = shown
        DispatchQueue.main.asyncAfter(deadline: .now() + StackMark.stacked) { [weak self] in
            guard let self, self.opened == shown, !self.isHidden, self.alpha > 0.5, !self.passThrough else { return }
            self.icon.breathe()
        }
    }

    /// The page's own words for each step, and a bar that keeps moving.
    func progress(_ said: String, since: Date) {
        let step: Float
        switch said {
        case let s where s.hasPrefix("Starting"): step = 0.85
        case let s where s.hasPrefix("Checking"): step = 0.55
        case let s where s.hasPrefix("Getting"): step = 0.65
        case let s where s.hasPrefix("Opening the file"), let s where s.hasPrefix("Opening the app"): step = 0.3
        default: step = 0.15
        }
        let creep = Float(min(0.9, Date().timeIntervalSince(since) / 10))
        let p = max(bar.progress, min(0.92, max(step, creep)))
        bar.setProgress(p, animated: true)
        let text = said.replacingOccurrences(of: "...", with: "\u{2026}")
        if !text.isEmpty, text != words.text { words.text = text }
    }

    func toConsent() {
        bar.setProgress(1, animated: true)
        passThrough = true
        // Waiting on the person now, not on loading.
        icon.stop()
        UIView.animate(withDuration: 0.35, delay: 0, options: [.curveEaseOut]) {
            self.line.isHidden = true
            self.words.isHidden = true
            self.backgroundColor = .clear
            self.groupY.constant = -self.bounds.height * 0.27
            self.layoutIfNeeded()
        }
    }

    /// .kr-boot.gone: the cover fades on --ease, 0.6 s (0.45 here, so the
    /// app is not kept waiting behind it).
    func hide() {
        bar.setProgress(1, animated: true)
        guard !isHidden else { return }
        let a = UIViewPropertyAnimator(duration: Motion.off ? 0.01 : 0.45, timingParameters: Motion.ease)
        a.addAnimations { self.alpha = 0 }
        a.addCompletion { _ in if self.alpha == 0 { self.isHidden = true; self.icon.stop() } }
        a.startAnimation()
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let hit = super.hitTest(point, with: event)
        if passThrough && hit !== shut && !(hit?.isDescendant(of: shut) ?? false) { return nil }
        return hit
    }
}

/// A full-screen problem: a symbol, plain words, and the buttons that fix it.
final class ProblemView: UIView {
    init(symbol: String, tint: UIColor, title: String, words: String,
         actions: [(String, ButtonLook, () -> Void)]) {
        super.init(frame: .zero)
        backgroundColor = .kBg
        let glyph = UIImageView(image: UIImage(systemName: symbol))
        glyph.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 34, weight: .semibold)
        glyph.tintColor = tint
        glyph.contentMode = .center
        let disc = UIView()
        disc.backgroundColor = tint.withAlphaComponent(0.14)
        disc.layer.cornerRadius = 40
        disc.addSubview(glyph)
        disc.translatesAutoresizingMaskIntoConstraints = false
        glyph.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            disc.widthAnchor.constraint(equalToConstant: 80), disc.heightAnchor.constraint(equalToConstant: 80),
            glyph.centerXAnchor.constraint(equalTo: disc.centerXAnchor), glyph.centerYAnchor.constraint(equalTo: disc.centerYAnchor),
        ])
        let t = label(title, .title2, .bold, align: .center)
        t.accessibilityTraits = .header
        let w = label(words, .body, color: .kInk2, align: .center)
        let buttons = actions.map { button($0.0, $0.1, action: $0.2) }
        let column = stack(buttons, spacing: 10)
        let group = stack([disc, t, w], spacing: 10, align: .center)
        group.setCustomSpacing(20, after: disc)
        let all = stack([group, column], spacing: 28)
        let scroll = UIScrollView()
        addSubview(scroll)
        scroll.addSubview(all)
        scroll.translatesAutoresizingMaskIntoConstraints = false
        all.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: safeAreaLayoutGuide.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            all.centerXAnchor.constraint(equalTo: scroll.frameLayoutGuide.centerXAnchor),
            all.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor, constant: -56),
            all.widthAnchor.constraint(lessThanOrEqualToConstant: 440).withPriority(.required),
            all.topAnchor.constraint(greaterThanOrEqualTo: scroll.contentLayoutGuide.topAnchor, constant: 24),
            all.bottomAnchor.constraint(lessThanOrEqualTo: scroll.contentLayoutGuide.bottomAnchor, constant: -24),
            all.centerYAnchor.constraint(equalTo: scroll.frameLayoutGuide.centerYAnchor).withPriority(.defaultHigh),
            scroll.contentLayoutGuide.heightAnchor.constraint(greaterThanOrEqualTo: scroll.frameLayoutGuide.heightAnchor),
        ])
        accessibilityViewIsModal = true
    }
    required init?(coder: NSCoder) { nil }
}

extension NSLayoutConstraint {
    func withPriority(_ p: UILayoutPriority) -> NSLayoutConstraint {
        priority = p
        return self
    }
}

// MARK: - Library

final class LibraryVC: UITableViewController {
    var brand: BrandBar!
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        brand.align()
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        brand.appeared()
    }
    override func scrollViewDidScroll(_ s: UIScrollView) { brand.align() }
    var items: [Opened] = []
    var arrived = false

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        // The first look at the list: its rows arrive in turn, once.
        guard !arrived, !items.isEmpty else { return }
        arrived = true
        tableView.layoutIfNeeded()
        Motion.cascade(tableView.visibleCells.map(\.contentView))
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        brand = BrandBar(self, title: "Library", mark: false, account: false)
        tableView.backgroundColor = .kBg
        // The cards start where the title starts (Settings' own margin).
        viewRespectsSystemMinimumLayoutMargins = false
        tableView.register(LibraryCell.self, forCellReuseIdentifier: "lib")
        let gear = UIBarButtonItem(image: UIImage(systemName: "gearshape"), primaryAction: UIAction { [weak self] _ in
            self?.navigationController?.pushViewController(SettingsVC(), animated: true)
        })
        gear.accessibilityLabel = "Settings"
        let file = UIBarButtonItem(image: UIImage(systemName: "doc.badge.plus"), primaryAction: UIAction { _ in Router.pickFile() })
        file.accessibilityLabel = "Open a file"
        navigationItem.rightBarButtonItems = [gear, file]
        NotificationCenter.default.addObserver(forName: .kLibrary, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reload() }
        }
        reload()
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        let m = sideMargin(view.bounds.width)
        if tableView.directionalLayoutMargins.leading != m {
            tableView.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
        }
    }

    func reload() {
        let was = items.map(\.app.hash)
        items = Settings.library
        let now = items.map(\.app.hash)
        // On screen, an app added or removed animates its row in or out
        // (a swipe's delete is the system's own); the rest just update.
        if tableView.window != nil, !was.isEmpty, !now.isEmpty, was != now {
            var gone: [IndexPath] = [], added: [IndexPath] = [], moves: [(Int, Int)] = []
            for change in now.difference(from: was).inferringMoves() {
                switch change {
                case .remove(let o, _, let to): if let to { moves.append((o, to)) } else { gone.append(IndexPath(row: o, section: 0)) }
                case .insert(let o, _, let from): if from == nil { added.append(IndexPath(row: o, section: 0)) }
                }
            }
            tableView.performBatchUpdates {
                tableView.deleteRows(at: gone, with: .fade)
                tableView.insertRows(at: added, with: .top)
                for (a, b) in moves { tableView.moveRow(at: IndexPath(row: a, section: 0), to: IndexPath(row: b, section: 0)) }
            }
            let kept = Set(added)
            tableView.reconfigureRows(at: (tableView.indexPathsForVisibleRows ?? []).filter { !kept.contains($0) && $0.row < items.count })
        } else if was != now || tableView.window == nil {
            Motion.crossfade(tableView) { self.tableView.reloadData() }
        } else {
            tableView.reconfigureRows(at: tableView.indexPathsForVisibleRows ?? [])
        }
        if items.isEmpty {
            var c = UIContentUnavailableConfiguration.empty()
            c.image = UIImage(systemName: "square.stack")
            c.text = "Apps you open show up here"
            c.secondaryText = "Open a Krate link someone sent you, or a .krate file from Files, Messages or WhatsApp."
            c.textProperties.font = kFont(.title3, .semibold)
            c.secondaryTextProperties.color = .kInk2
            var b = UIButton.Configuration.filled()
            b.title = "Open a file"
            b.baseBackgroundColor = .kBtn
            b.baseForegroundColor = .kBtnInk
            b.cornerStyle = .capsule
            c.button = b
            c.buttonProperties.primaryAction = UIAction { _ in Router.pickFile() }
            contentUnavailableConfiguration = c
        } else {
            contentUnavailableConfiguration = nil
        }
    }

    override func numberOfSections(in t: UITableView) -> Int { 1 }
    override func tableView(_ t: UITableView, numberOfRowsInSection s: Int) -> Int { items.count }
    override func tableView(_ t: UITableView, titleForFooterInSection s: Int) -> String? {
        items.isEmpty ? nil : "Swipe left on an app to remove it or clear what it keeps on this iPhone."
    }

    override func tableView(_ t: UITableView, cellForRowAt i: IndexPath) -> UITableViewCell {
        let cell = t.dequeueReusableCell(withIdentifier: "lib", for: i) as! LibraryCell
        let o = items[i.row]
        cell.show(o)
        // A newer version opens in its place (Notify.swift, Watch).
        if let link = Watch.newer[o.app.hash]?["link"] as? String {
            cell.onOpen = { Router.openUpdate(of: o.app.hash, link: link) }
        } else {
            cell.onOpen = { Router.run(o.app) }
        }
        return cell
    }

    override func tableView(_ t: UITableView, didSelectRowAt i: IndexPath) {
        t.deselectRow(at: i, animated: true)
        Router.page(items[i.row].app, from: self)
    }

    override func tableView(_ t: UITableView, trailingSwipeActionsConfigurationForRowAt i: IndexPath) -> UISwipeActionsConfiguration? {
        let o = items[i.row]
        let remove = UIContextualAction(style: .destructive, title: "Remove") { _, _, done in
            Settings.library.removeAll { $0.app.hash == o.app.hash }
            done(true)
        }
        remove.image = UIImage(systemName: "trash")
        let clear = UIContextualAction(style: .normal, title: "Clear data") { [weak self] _, _, done in
            self?.confirmClear(o)
            done(true)
        }
        clear.backgroundColor = .kOrange
        clear.image = UIImage(systemName: "eraser")
        return UISwipeActionsConfiguration(actions: [remove, clear])
    }

    override func tableView(_ t: UITableView, contextMenuConfigurationForRowAt i: IndexPath, point: CGPoint) -> UIContextMenuConfiguration? {
        let o = items[i.row]
        return UIContextMenuConfiguration(actionProvider: { [weak self] _ in
            UIMenu(children: [
                UIAction(title: "Open", image: UIImage(systemName: "play.fill")) { _ in Router.run(o.app) },
                UIAction(title: "About this app", image: UIImage(systemName: "info.circle")) { _ in
                    if let self { Router.page(o.app, from: self) }
                },
                UIAction(title: "Permissions and storage", image: UIImage(systemName: "externaldrive")) { _ in
                    self?.navigationController?.pushViewController(AppDataVC(opened: o), animated: true)
                },
                UIAction(title: "Clear its data", image: UIImage(systemName: "eraser")) { _ in self?.confirmClear(o) },
                UIAction(title: "Remove from Library", image: UIImage(systemName: "trash"), attributes: .destructive) { _ in
                    Settings.library.removeAll { $0.app.hash == o.app.hash }
                },
            ])
        })
    }

    func confirmClear(_ o: Opened) {
        confirmClearData(o, from: self)
    }
}

/// "Clear its data", the same wherever it is asked.
@MainActor func confirmClearData(_ o: Opened, from vc: UIViewController, after: (() -> Void)? = nil) {
    guard let store = o.store else {
        toast("\(o.app.name) keeps nothing on this iPhone")
        return
    }
    let a = UIAlertController(title: "Clear \(o.app.name)'s data?",
                              message: "Everything it keeps on this iPhone is deleted: its settings, saved work and files. This can't be undone.",
                              preferredStyle: .alert)
    a.addAction(UIAlertAction(title: "Clear data", style: .destructive) { _ in
        Task {
            let freed = await DataTool.shared.usage(store: store, clear: true)
            toast(freed == nil ? "Krate couldn't reach its data. Try again in a moment." : "\(o.app.name)'s data is cleared")
            after?()
        }
    })
    a.addAction(UIAlertAction(title: "Cancel", style: .cancel))
    vc.present(a, animated: true)
}

final class LibraryCell: UITableViewCell {
    let icon = IconView(side: 52)
    let name = label("", .headline, .semibold, lines: 1)
    // When it was last opened; wraps rather than cutting at large text.
    let when = label("", .subheadline, color: .kInk2, lines: 2)
    var open: UIButton!
    var onOpen: (() -> Void)?
    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .kPanel
        open = openPill("", id: "tap:open") { [weak self] in self?.onOpen?() }
        open.setContentHuggingPriority(.required, for: .horizontal)
        open.setContentCompressionResistancePriority(.required, for: .horizontal)
        let words = stack([name, when], spacing: 2)
        let row = stack([icon, words, open], axis: .horizontal, spacing: 14, align: .center)
        contentView.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: contentView.layoutMarginsGuide.topAnchor, constant: 2),
            row.bottomAnchor.constraint(equalTo: contentView.layoutMarginsGuide.bottomAnchor, constant: -2),
            row.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor),
        ])
        separatorInset = UIEdgeInsets(top: 0, left: 86, bottom: 0, right: 0)
    }
    required init?(coder: NSCoder) { nil }
    override func setHighlighted(_ on: Bool, animated: Bool) {
        super.setHighlighted(on, animated: animated)
        Motion.held(contentView, on)
    }
    func show(_ o: Opened) {
        icon.show(o.app)
        name.text = o.app.name
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .full
        let ago = Date().timeIntervalSince(o.at) < 60 ? "just now" : f.localizedString(for: o.at, relativeTo: Date())
        // The maker is on the app's page; here it would cut the line short.
        let newer = Watch.newer[o.app.hash]?["n"] as? Int
        when.text = newer.map { "Version \($0) is ready" } ?? "Opened \(ago)"
        when.textColor = newer == nil ? .kInk2 : .kAccent
        accessibilityLabel = (o.app.author.isEmpty ? "\(o.app.name)" : "\(o.app.name) by \(o.app.author)")
            + (newer.map { ", version \($0) is ready" } ?? ", opened \(ago)")
        accessibilityHint = "Shows the app's page"
        open.accessibilityLabel = "Open \(o.app.name)"
    }
}

/// An app's data in the web Player's storage (IndexedDB 'krate-player' and
/// the krate-apps/ folder), measured or cleared from a hidden page on the
/// hub's origin, where the app kept it.
@MainActor final class DataTool: NSObject, WKNavigationDelegate {
    static let shared = DataTool()
    var web: WKWebView?
    var ready = false
    var waiting: [CheckedContinuation<Bool, Never>] = []

    func page() async -> WKWebView? {
        if let web, ready { return web }
        if web == nil {
            let w = WKWebView(frame: CGRect(x: 0, y: 0, width: 10, height: 10))
            w.navigationDelegate = self
            web = w
            w.load(URLRequest(url: Hub.url("/phone/apps?q=%20&age=4%2B")))
        }
        let ok = await withCheckedContinuation { waiting.append($0) }
        return ok ? web : nil
    }

    func finish(_ ok: Bool) {
        ready = ok
        if !ok { web = nil }
        waiting.forEach { $0.resume(returning: ok) }
        waiting = []
    }

    nonisolated func webView(_ w: WKWebView, didFinish n: WKNavigation!) {
        Task { @MainActor in self.finish(true) }
    }
    nonisolated func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) {
        Task { @MainActor in self.finish(false) }
    }

    static let script = """
    const folder = String(store).replace(/[^A-Za-z0-9._~@-]/g, '_').slice(0, 200) || 'app';
    let bytes = 0;
    const size = (v) => {
      if (v == null) return 0;
      if (v instanceof Blob) return v.size;
      if (v instanceof ArrayBuffer) return v.byteLength;
      if (ArrayBuffer.isView(v)) return v.byteLength;
      if (typeof v === 'string') return v.length;
      try { return JSON.stringify(v).length; } catch (e) { return 0; }
    };
    const range = IDBKeyRange.bound([store], [store, []]);
    try {
      const db = await new Promise((ok, no) => {
        const r = indexedDB.open('krate-player', 1);
        r.onupgradeneeded = () => r.result.createObjectStore('kv');
        r.onsuccess = () => ok(r.result);
        r.onerror = () => no(r.error);
      });
      bytes += await new Promise((ok) => {
        let n = 0;
        const c = db.transaction('kv').objectStore('kv').openCursor(range);
        c.onsuccess = () => { const cur = c.result; if (!cur) return ok(n); n += size(cur.value); cur.continue(); };
        c.onerror = () => ok(n);
      });
      if (clear) await new Promise((ok) => { const t = db.transaction('kv', 'readwrite'); t.objectStore('kv').delete(range); t.oncomplete = ok; t.onerror = ok; });
      db.close();
    } catch (e) {}
    try {
      const top = await navigator.storage.getDirectory();
      const apps = await top.getDirectoryHandle('krate-apps');
      const walk = async (dir) => { let n = 0; for await (const [, h] of dir.entries()) n += h.kind === 'file' ? (await h.getFile()).size : await walk(h); return n; };
      const mine = await apps.getDirectoryHandle(folder);
      bytes += await walk(mine);
      if (clear) await apps.removeEntry(folder, { recursive: true });
    } catch (e) {}
    if (clear) for (const k of Object.keys(localStorage)) if (k.includes(store)) localStorage.removeItem(k);
    if (forget) localStorage.removeItem('krate.consent.' + store);
    return bytes;
    """

    /// Bytes it keeps (and, with `clear`, deletes them). Nil when the hub
    /// page could not be reached.
    func usage(store: String, clear: Bool = false, forget: Bool = false) async -> Int? {
        guard let w = await page() else { return nil }
        return await withCheckedContinuation { (k: CheckedContinuation<Int?, Never>) in
            w.callAsyncJavaScript(DataTool.script, arguments: ["store": store, "clear": clear, "forget": forget], in: nil, in: .page) { r in
                if case .success(let v) = r { k.resume(returning: (v as? NSNumber)?.intValue ?? 0) } else { k.resume(returning: nil) }
            }
        }
    }
}

// MARK: - Lists of settings

struct Row {
    enum Kind { case nav, check(Bool), button, danger, info, link }
    var title: String
    var detail: String? = nil
    var value: String? = nil
    var icon: UIImage? = nil
    var kind: Kind = .nav
    var centered = false
    /// The measure tool's name for it (scripts/check-ios-layout.py).
    var id: String? = nil
    /// Shown greyed and does nothing until it is.
    var enabled = true
    var action: (() -> Void)? = nil
    /// A cell of its own (a card, a field) instead of a list row.
    var cell: CellBox? = nil
    /// Touch and hold: the system's menu, with a preview.
    var menu: MenuBox? = nil
}

/// A row's touch-and-hold menu, boxed like its cell.
struct MenuBox {
    let make: () -> UIContextMenuConfiguration?
    init(_ make: @escaping () -> UIContextMenuConfiguration?) { self.make = make }
}

/// A row's own cell, made when the list draws it. Boxed, so a row's
/// trailing closure is always its action.
struct CellBox {
    let make: () -> UITableViewCell
    init(_ make: @escaping () -> UITableViewCell) { self.make = make }
}

struct FormSection {
    var header: String? = nil
    var footer: String? = nil
    var rows: [Row]
}

/// A grouped list in Settings' own style, built from rows.
class FormVC: UITableViewController {
    var sections: [FormSection] = []
    init() { super.init(style: .insetGrouped) }
    required init?(coder: NSCoder) { nil }
    func build() -> [FormSection] { [] }
    func reload() {
        sections = build()
        tableView.reloadData()
    }
    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.backgroundColor = .kBg
        navigationItem.largeTitleDisplayMode = .never
        // The cards start where the large title starts, as in Settings:
        // the page's side margin, not the table's wider default.
        viewRespectsSystemMinimumLayoutMargins = false
        reload()
    }
    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        let m = sideMargin(view.bounds.width)
        if tableView.directionalLayoutMargins.leading != m {
            tableView.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
        }
    }
    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        reload()
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        // A header view sized by its own constraints.
        guard let h = tableView.tableHeaderView else { return }
        let size = h.systemLayoutSizeFitting(CGSize(width: tableView.bounds.width, height: 0),
                                             withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel)
        if abs(h.frame.height - size.height) > 0.5 {
            h.frame.size.height = size.height
            tableView.tableHeaderView = h
        }
    }
    override func numberOfSections(in t: UITableView) -> Int { sections.count }
    override func tableView(_ t: UITableView, numberOfRowsInSection s: Int) -> Int { sections[s].rows.count }
    override func tableView(_ t: UITableView, titleForHeaderInSection s: Int) -> String? { sections[s].header }
    override func tableView(_ t: UITableView, titleForFooterInSection s: Int) -> String? { sections[s].footer }
    override func tableView(_ t: UITableView, cellForRowAt i: IndexPath) -> UITableViewCell {
        let r = sections[i.section].rows[i.row]
        if let box = r.cell {
            let cell = box.make()
            if let id = r.id { cell.accessibilityIdentifier = id }
            return cell
        }
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        cell.accessibilityIdentifier = r.id
        var c: UIListContentConfiguration = r.detail != nil ? .subtitleCell() : (r.value != nil ? .valueCell() : .cell())
        c.text = r.title
        c.secondaryText = r.detail ?? r.value
        c.image = r.icon
        c.textProperties.font = kFont(.body)
        c.secondaryTextProperties.font = kFont(r.detail != nil ? .subheadline : .body)
        c.secondaryTextProperties.color = .kInk2
        c.textProperties.color = .kInk
        cell.backgroundColor = .kPanel
        cell.accessoryType = .none
        switch r.kind {
        case .nav: cell.accessoryType = .disclosureIndicator
        case .check(let on): cell.accessoryType = on ? .checkmark : .none
            cell.accessibilityTraits = on ? [.button, .selected] : .button
        case .button: c.textProperties.color = .kAccent
        case .danger: c.textProperties.color = .kDanger
        case .info: cell.selectionStyle = .none
        case .link:
            let arrow = UIImageView(image: UIImage(systemName: "arrow.up.right"))
            arrow.tintColor = .kInk3
            cell.accessoryView = arrow
            cell.accessibilityTraits = .link
        }
        if r.centered { c.textProperties.alignment = .center }
        if !r.enabled {
            c.textProperties.color = .tertiaryLabel
            cell.accessibilityTraits.insert(.notEnabled)
        }
        if r.action == nil || !r.enabled { cell.selectionStyle = .none }
        cell.tintColor = .kAccent
        cell.contentConfiguration = c
        return cell
    }
    override func tableView(_ t: UITableView, didSelectRowAt i: IndexPath) {
        t.deselectRow(at: i, animated: true)
        let r = sections[i.section].rows[i.row]
        if r.enabled { r.action?() }
    }
    override func tableView(_ t: UITableView, shouldHighlightRowAt i: IndexPath) -> Bool {
        let r = sections[i.section].rows[i.row]
        return r.action != nil && r.enabled
    }
    override func tableView(_ t: UITableView, contextMenuConfigurationForRowAt i: IndexPath, point: CGPoint) -> UIContextMenuConfiguration? {
        guard i.section < sections.count, i.row < sections[i.section].rows.count else { return nil }
        return sections[i.section].rows[i.row].menu?.make()
    }
    /// Rebuild one section in place: a field in another keeps its keyboard.
    func reload(section: Int, animation: UITableView.RowAnimation = .none) {
        sections = build()
        guard section < sections.count, section < tableView.numberOfSections,
              sections[section].rows.count == tableView.numberOfRows(inSection: section) else { return tableView.reloadData() }
        tableView.reloadSections(IndexSet(integer: section), with: animation)
    }
    func push(_ vc: UIViewController) { navigationController?.pushViewController(vc, animated: true) }
}

@MainActor func openWeb(_ s: String) { if let u = URL(string: s) { UIApplication.shared.open(u) } }

let bytesWords: (Int) -> String = { ByteCountFormatter.string(fromByteCount: Int64($0), countStyle: .file) }

// MARK: - Settings

final class SettingsVC: FormVC {
    override func viewDidLoad() {
        title = "Settings"
        super.viewDidLoad()
    }

    override func build() -> [FormSection] {
        [
            settingsSection(from: self),
            FormSection(rows: [
                Row(title: "About Krate", icon: tile("info", .kAccent), id: "row:about") { [weak self] in self?.push(AboutVC()) },
            ]),
        ]
    }
}

/// Account's and Library's Settings: the four pages, each a real one.
@MainActor func settingsSection(from vc: FormVC, header: String? = nil) -> FormSection {
    FormSection(header: header, rows: [
        Row(title: "General", icon: tile("gearshape.fill", .systemGray), id: "row:general") { [weak vc] in vc?.push(GeneralVC()) },
        Row(title: "Notifications", icon: tile("bell.badge.fill", .systemRed), id: "row:notifications") { [weak vc] in vc?.push(NotificationsVC()) },
        Row(title: "Apps and permissions", icon: tile("lock.shield.fill", .systemBlue), id: "row:permissions") { [weak vc] in vc?.push(AppsDataVC()) },
        Row(title: "Storage", icon: tile("internaldrive.fill", .systemGray), id: "row:storage") { [weak vc] in vc?.push(StorageVC()) },
        Row(title: "Content and safety", value: Settings.age, icon: tile("figure.and.child.holdinghands", .systemGreen), id: "row:safety") { [weak vc] in
            vc?.push(SafetyVC())
        },
    ])
}

/// General: how Krate looks, and, once switched on, the testing hub.
final class GeneralVC: FormVC {
    override func viewDidLoad() {
        title = "General"
        super.viewDidLoad()
    }

    override func build() -> [FormSection] {
        let styles = ["System", "Light", "Dark"]
        var out = [
            FormSection(header: "Appearance", footer: "System follows your iPhone's Light and Dark setting.", rows: styles.enumerated().map { i, word in
                Row(title: word, kind: .check(Settings.appearance == i), id: "row:look-\(word.lowercased())") { [weak self] in
                    Settings.appearance = i
                    UIView.transition(with: self?.view.window ?? UIView(), duration: Motion.off ? 0 : 0.3, options: .transitionCrossDissolve) {
                        applyAppearance()
                    }
                    self?.reload(section: 0)
                }
            }),
        ]
        if Settings.testing {
            out.append(FormSection(header: "Testing", footer: "For trying Krate against another hub. Everyday use never needs this.", rows: [
                Row(title: "Hub", value: URL(string: Settings.hub)?.host ?? Settings.hub, icon: tile("server.rack", .systemIndigo)) { [weak self] in self?.editHub() },
                Row(title: "Hide testing options", kind: .button) { [weak self] in Settings.testing = false; self?.reload() },
            ]))
        }
        return out
    }

    func editHub() {
        let a = UIAlertController(title: "Hub", message: "The Krate hub this iPhone lists and opens apps from.", preferredStyle: .alert)
        a.addTextField { f in
            f.text = Settings.hub
            f.keyboardType = .URL
            f.autocapitalizationType = .none
            f.autocorrectionType = .no
        }
        a.addAction(UIAlertAction(title: "Use Krate's hub", style: .default) { [weak self] _ in
            Settings.d.removeObject(forKey: "hub")
            Settings.post(.kList)
            self?.reload()
        })
        a.addAction(UIAlertAction(title: "Save", style: .default) { [weak self, weak a] _ in
            let v = (a?.textFields?.first?.text ?? "").trimmingCharacters(in: .whitespaces)
            if URL(string: v)?.scheme?.hasPrefix("http") == true {
                Settings.d.set(v.hasSuffix("/") ? String(v.dropLast()) : v, forKey: "hub")
                Settings.post(.kList)
            }
            self?.reload()
        })
        a.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(a, animated: true)
    }
}

/// Content and safety (guideline 4.7): who the apps are for, the makers
/// blocked, the reports sent.
final class SafetyVC: FormVC {
    override func viewDidLoad() {
        title = "Content and safety"
        super.viewDidLoad()
    }
    override func build() -> [FormSection] {
        [
            FormSection(header: "Who it's for", footer: "Apps rated higher are hidden from the list and won't open from a link or a file.", rows: [
                Row(title: "Open apps rated up to", value: Settings.age, icon: tile("person.2.fill", .systemGreen), id: "row:age") { [weak self] in self?.push(AgeVC()) },
                Row(title: "Your age", value: Settings.declaredWords, icon: tile("person.crop.circle.fill", .systemBlue), id: "row:declared") { [weak self] in
                    askAge(from: self, why: nil) { _ in self?.reload() }
                },
            ]),
            FormSection(header: "Safety", footer: "Block a maker or report an app from its page, or from Krate's menu while it's open.", rows: [
                Row(title: "Blocked makers", value: Settings.blocked.isEmpty ? "None" : "\(Settings.blocked.count)",
                    icon: tile("hand.raised.fill", .systemRed), id: "row:blocked") { [weak self] in self?.push(BlockedVC()) },
                Row(title: "Reports you've sent", value: Settings.reports.isEmpty ? "None" : "\(Settings.reports.count)",
                    icon: tile("exclamationmark.bubble.fill", .systemOrange), id: "row:reports") { [weak self] in self?.push(ReportsVC()) },
            ]),
        ]
    }
}

/// Storage: what each app keeps on this iPhone, measured, with Clear.
final class StorageVC: FormVC {
    var used: [String: Int] = [:]
    var measuring = true

    override func viewDidLoad() {
        title = "Storage"
        super.viewDidLoad()
        measure()
    }

    func measure() {
        measuring = true
        let stores = Settings.library.compactMap(\.store)
        Task {
            for s in stores { used[s] = await DataTool.shared.usage(store: s) }
            measuring = false
            reload()
        }
    }

    override func build() -> [FormSection] {
        let list = Settings.library
        if list.isEmpty {
            return [FormSection(footer: "Apps you open keep their settings, saved work and files here. Nothing is kept yet.",
                                rows: [Row(title: "No apps opened on this iPhone yet", kind: .info)])]
        }
        let total = list.compactMap { $0.store.flatMap { used[$0] } }.reduce(0, +)
        let totalWords = measuring ? "Measuring\u{2026}" : (total == 0 ? "Nothing" : bytesWords(total))
        let rows = list.map { o -> Row in
            let size: String
            if let s = o.store {
                size = used[s].map { $0 == 0 ? "Nothing" : bytesWords($0) } ?? (measuring ? "\u{2026}" : "Can't measure")
            } else {
                size = "Nothing"
            }
            return Row(title: o.app.name, value: size, icon: appTile(o.app.hash), kind: o.store == nil ? .info : .nav) { [weak self] in
                guard let self, o.store != nil else { return }
                confirmClearData(o, from: self) { [weak self] in self?.measure(); self?.reload() }
            }
        }
        return [
            FormSection(rows: [Row(title: "Used by apps", value: totalWords, icon: tile("internaldrive.fill", .systemGray), kind: .info, id: "row:total")]),
            FormSection(header: "Apps", footer: "Tap an app to clear what it keeps on this iPhone: its settings, saved work and files.", rows: rows),
        ]
    }
}

final class AgeVC: FormVC {
    override func viewDidLoad() {
        title = "Age rating"
        super.viewDidLoad()
    }
    override func build() -> [FormSection] {
        let cap = Settings.cap
        let footer = "Every app on Krate says who it's for when it's published: whether it has scary or violent parts, adult themes, chat with strangers, or real-money spending."
            + (Settings.declared == nil ? " Apps rated over \(Settings.storeRating)+ open once you say your age." : "")
        return [FormSection(header: "Open apps rated up to", footer: footer,
                            rows: Settings.ages.map { a in
                                let over = Settings.rated(a) > cap
                                let detail = over ? (Settings.declared == nil ? "Say your age first" : "Not for your age") : Settings.ageWords[a]
                                return Row(title: a, detail: detail, kind: .check(Settings.age == a)) { [weak self] in
                                    guard over else { Settings.age = a; self?.reload(); return }
                                    guard Settings.declared == nil else {
                                        Router.say("Not for your age", "Apps rated \(a) are for people aged \(Settings.rated(a)) and over.")
                                        return
                                    }
                                    askAge(from: self, why: nil) { said in
                                        if said, Settings.rated(a) <= Settings.cap { Settings.age = a }
                                        self?.reload()
                                    }
                                }
                            })]
    }
}

/// How old the person is, asked once, the first time an app rated over
/// Krate's own rating is opened (guideline 4.7.5: an age restriction on
/// declared age). The answer stays on this iPhone; `done` says whether
/// they answered. Saying it again later can only be done here, in
/// Content and safety, Your age.
@MainActor func askAge(from host: UIViewController?, why: String?, done: @escaping (Bool) -> Void) {
    let a = UIAlertController(title: "How old are you?",
                              message: (why.map { $0 + " " } ?? "") + "Krate opens apps rated for your age. Your answer stays on this iPhone.",
                              preferredStyle: .actionSheet)
    for (n, words) in Settings.bands {
        a.addAction(UIAlertAction(title: words, style: .default) { _ in
            Settings.declared = n
            // Saying an age shows what it allows: the setting moves up to it,
            // and never stays above it.
            Settings.age = "\(Settings.cap)+"
            print("age: said \(words), apps up to \(Settings.age)")
            done(true)
        })
    }
    a.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in done(false) })
    let from = host ?? Router.top
    if let pop = a.popoverPresentationController, let v = from?.view {
        pop.sourceView = v
        pop.sourceRect = CGRect(x: v.bounds.midX, y: v.bounds.maxY - 40, width: 1, height: 1)
    }
    from?.present(a, animated: true)
}

final class BlockedVC: FormVC {
    override func viewDidLoad() {
        title = "Blocked makers"
        super.viewDidLoad()
    }
    override func build() -> [FormSection] {
        if Settings.blocked.isEmpty {
            return [FormSection(footer: "When you block a maker from an app's Report button, their apps are hidden here and their links won't open.",
                                rows: [Row(title: "You haven't blocked anyone", kind: .info)])]
        }
        return [FormSection(footer: "Their apps are hidden, and their links won't open. Unblock to see them again.",
                            rows: Settings.blocked.map { who in
                                Row(title: who, value: "Unblock", kind: .button) { [weak self] in
                                    Settings.blocked.removeAll { $0 == who }
                                    toast("\(who) is unblocked")
                                    self?.reload()
                                }
                            })]
    }
}

final class ReportsVC: FormVC {
    override func viewDidLoad() {
        title = "Reports you've sent"
        super.viewDidLoad()
    }
    override func build() -> [FormSection] {
        let f = DateFormatter()
        f.dateStyle = .medium
        f.timeStyle = .short
        if Settings.reports.isEmpty {
            return [FormSection(footer: "Report any app from its page, or from Krate's menu while it's open: touch and hold the top of the screen.",
                                rows: [Row(title: "You haven't sent a report", kind: .info)])]
        }
        return [FormSection(footer: "Krate reads every report. An app you reported stays off the list while Krate looks at it.",
                            rows: Settings.reports.map { r in
                                Row(title: r.name, detail: "\(r.why) · \(f.string(from: r.at))", kind: .info)
                            })]
    }
}

final class AppsDataVC: FormVC {
    override func viewDidLoad() {
        title = "Apps and permissions"
        super.viewDidLoad()
    }
    override func build() -> [FormSection] {
        let list = Settings.library
        let iphone = FormSection(header: "Krate on this iPhone", footer: "An app can use your camera, microphone or location only if Krate may, and only after you say yes to the app.", rows: [
            Row(title: "Camera, microphone and more", icon: tile("camera.fill", .systemGray), kind: .link, id: "row:iphone") {
                openWeb(UIApplication.openSettingsURLString)
            },
        ])
        if list.isEmpty {
            return [FormSection(header: "Apps", footer: "Each app you open shows up here, with what you allowed it.",
                                rows: [Row(title: "No apps opened on this iPhone yet", kind: .info)]), iphone]
        }
        return [FormSection(header: "Apps", footer: "Krate asks before an app uses anything, every time it opens. Reset an app's permissions to forget what you allowed.", rows: list.map { o in
            Row(title: o.app.name, detail: o.allowed.map { $0.isEmpty ? "Asked for nothing" : "Allowed: \($0.joined(separator: ", "))" } ?? "Not opened yet",
                icon: appTile(o.app.hash)) { [weak self] in self?.push(AppDataVC(opened: o)) }
        }), iphone]
    }
}

/// An app's tile for a list row (29 points, as Settings' icons; larger
/// for Your apps): its own icon once fetched, the Krate document before
/// and without one.
@MainActor func appTile(_ hash: String, side: CGFloat = 29) -> UIImage {
    let s = side
    return UIGraphicsImageRenderer(size: CGSize(width: s, height: s)).image { _ in
        let r = CGRect(x: 0, y: 0, width: s, height: s)
        if let own = Pics.cached("icon", hash) {
            UIBezierPath(roundedRect: r, cornerRadius: s * 0.225).addClip()
            own.draw(in: r)
        } else {
            docIcon.draw(in: r)
        }
    }
}

/// One app: what you allowed it last time (with Reset), what it keeps on
/// this iPhone (with Clear), and Remove.
final class AppDataVC: FormVC {
    var opened: Opened
    var used: Int?
    var measuring = true

    init(opened: Opened) {
        self.opened = opened
        super.init()
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        title = opened.app.name
        super.viewDidLoad()
        measure()
    }

    func measure() {
        guard let store = opened.store else { measuring = false; reload(); return }
        Task {
            used = await DataTool.shared.usage(store: store)
            measuring = false
            reload()
        }
    }

    override func build() -> [FormSection] {
        let allowed = opened.allowed ?? []
        var permissions: [Row] = allowed.map { Row(title: $0, icon: tile("checkmark", .systemGreen), kind: .info) }
        if allowed.isEmpty { permissions = [Row(title: opened.allowed == nil ? "It hasn't asked for anything yet" : "It asked for nothing", kind: .info)] }
        if !allowed.isEmpty {
            permissions.append(Row(title: "Reset permissions", kind: .button) { [weak self] in self?.reset() })
        }
        let size = measuring ? "Measuring\u{2026}" : used.map { $0 == 0 ? "Nothing" : bytesWords($0) } ?? "Can't measure right now"
        return [
            FormSection(header: "You allowed it, last time", footer: "Krate asks before \(opened.app.name) uses anything, every time it opens.", rows: permissions),
            FormSection(header: "On this iPhone", rows: [
                Row(title: "Its data", value: size, kind: .info),
                Row(title: "Clear its data", kind: .danger) { [weak self] in
                    guard let self else { return }
                    confirmClearData(self.opened, from: self) { [weak self] in self?.measuring = true; self?.reload(); self?.measure() }
                },
            ]),
            FormSection(rows: [
                Row(title: "Open \(opened.app.name)", kind: .button) { [weak self] in if let a = self?.opened.app { Router.run(a) } },
                Row(title: "Remove from Library", kind: .danger) { [weak self] in
                    guard let self else { return }
                    Settings.library.removeAll { $0.app.hash == self.opened.app.hash }
                    self.navigationController?.popViewController(animated: true)
                },
            ]),
        ]
    }

    func reset() {
        var list = Settings.library
        if let i = list.firstIndex(where: { $0.app.hash == opened.app.hash }) {
            list[i].allowed = nil
            opened = list[i]
            Settings.library = list
        }
        if let store = opened.store { Task { _ = await DataTool.shared.usage(store: store, forget: true) } }
        toast("Permissions reset. \(opened.app.name) will ask again.")
        reload()
    }
}

// MARK: - About

final class AboutVC: FormVC {
    var taps = 0
    override func viewDidLoad() {
        title = "About Krate"
        super.viewDidLoad()
        let mark = UIImageView(image: UIImage(named: "KrateMark"))
        mark.contentMode = .scaleAspectFit
        mark.heightAnchor.constraint(equalToConstant: 72).isActive = true
        let name = label("Krate", .title1, .bold, align: .center)
        let words = label("Every app here is one small file someone made with Krate. Krate checks each one before it's listed, and every app asks before it uses anything on your iPhone.",
                          .subheadline, color: .kInk2, align: .center)
        let s = stack([mark, name, words], spacing: 8, align: .fill)
        s.isLayoutMarginsRelativeArrangement = true
        s.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 20, leading: 28, bottom: 8, trailing: 28)
        let header = UIView()
        header.addSubview(s)
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: header.topAnchor), s.bottomAnchor.constraint(equalTo: header.bottomAnchor),
            s.leadingAnchor.constraint(equalTo: header.leadingAnchor), s.trailingAnchor.constraint(equalTo: header.trailingAnchor),
        ])
        tableView.tableHeaderView = header
    }
    override func build() -> [FormSection] {
        let v = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let b = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
        return [
            FormSection(rows: [
                Row(title: "Version", value: "\(v) (\(b))", kind: .info) { [weak self] in self?.tapVersion() },
            ]),
            FormSection(rows: [
                Row(title: "Privacy policy", icon: tile("hand.raised.fill", .systemBlue), kind: .link) { openWeb("https://krate.tech/privacy/") },
                Row(title: "Terms of use", icon: tile("doc.text.fill", .systemGray), kind: .link) { openWeb("https://krate.tech/terms/") },
                Row(title: "Open source licences", icon: tile("chevron.left.forwardslash.chevron.right", .systemIndigo)) { [weak self] in self?.push(LicencesVC()) },
            ]),
            FormSection(header: "Help", rows: [
                Row(title: "Contact support", icon: tile("questionmark.bubble.fill", .systemGreen), kind: .link) { openWeb("https://krate.tech/contact/") },
            ]),
            FormSection(footer: "Made with Krate. Make your own app at krate.tech on a computer, then send the link to anyone.", rows: [
                Row(title: "krate.tech", icon: tile("globe", .kAccent), kind: .link) { openWeb("https://krate.tech/") },
            ]),
        ]
    }
    func tapVersion() {
        #if DEBUG || targetEnvironment(simulator)
        taps += 1
        if taps == 7 {
            Settings.testing.toggle()
            toast(Settings.testing ? "Testing options are on, in Settings" : "Testing options are off")
            taps = 0
        }
        #endif
    }
}

final class LicencesVC: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Open source licences"
        view.backgroundColor = .kBg
        let text = UITextView()
        text.isEditable = false
        text.backgroundColor = .kBg
        text.textColor = .kInk
        text.font = kFont(.footnote)
        text.adjustsFontForContentSizeCategory = true
        text.textContainerInset = UIEdgeInsets(top: 20, left: 16, bottom: 32, right: 16)
        text.dataDetectorTypes = [.link]
        text.text = """
        Krate is open source. You may use it under the MIT License or the Apache License 2.0, whichever you choose. The source is at github.com/incyashraj/krate.

        Krate's app runtime is written in Rust and uses open source crates published under the MIT and Apache 2.0 licences. Each one, with its licence, is listed in the source.

        SQLite, which keeps apps' data, is in the public domain.

        The Geist typeface is used under the SIL Open Font License 1.1.

        Apps run in WebKit, part of iOS.

        MIT License

        Copyright (c) 2026 OneOS contributors

        Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

        The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

        THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

        Apache License 2.0: https://www.apache.org/licenses/LICENSE-2.0
        """
        view.addSubview(text)
        text.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            text.topAnchor.constraint(equalTo: view.topAnchor), text.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            text.leadingAnchor.constraint(equalTo: view.leadingAnchor), text.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
    }
}

// MARK: - Account

/// The hub's sign-in, from this iPhone: its own pages in a sign-in sheet
/// (ASWebAuthenticationSession), back to krate-player://signed-in with the
/// session and this Player's nonce. The same account as the web and
/// Studio; the first sign-in makes it.
final class Account: NSObject, ASWebAuthenticationPresentationContextProviding {
    static let shared = Account()
    var sheet: ASWebAuthenticationSession?
    var me: [String: Any]? {
        get { Settings.d.dictionary(forKey: "me") }
        set { Settings.d.set(newValue, forKey: "me") }
    }
    var signedIn: Bool { Keychain.token != nil }
    var ways: [String: Bool]?

    func newNonce() -> String {
        let n = (0..<24).map { _ in String(format: "%02x", UInt8.random(in: 0...255)) }.joined()
        var pending = Settings.d.stringArray(forKey: "nonces") ?? []
        pending.append(n)
        Settings.d.set(Array(pending.suffix(5)), forKey: "nonces")
        return n
    }

    func loadWays() async -> [String: Bool]? {
        if let ways { return ways }
        guard let (_, o) = try? await Hub.json("/login/ways") else { return nil }
        let w = o.compactMapValues { $0 as? Bool }
        ways = w
        return w
    }

    /// Apple, Google or GitHub, in the sign-in sheet.
    @MainActor func start(_ way: String, done: @escaping (String?) -> Void) {
        let path = ["github": "/login/start", "google": "/login/google/start", "apple": "/login/apple/start"][way] ?? "/login/start"
        let url = Hub.url("\(path)?from=phone&nonce=\(newNonce())")
        let s = ASWebAuthenticationSession(url: url, callbackURLScheme: "krate-player") { [weak self] back, error in
            DispatchQueue.main.async {
                if let back, self?.take(back) == true { return done(nil) }
                if let e = error as? ASWebAuthenticationSessionError, e.code == .canceledLogin { return done("") }
                // The hub closes the sheet on a sign-in that did not finish
                // too: krate-player://signed-in#error=<why>.
                let why = back?.fragment.flatMap { f in f.hasPrefix("error=") ? String(f.dropFirst(6)) : nil }
                if why == "cancelled" { return done("") }
                done(why == "expired" ? "That took a while, so the sign-in expired. Try again." : "Signing in didn't finish. Try again.")
            }
        }
        s.presentationContextProvider = self
        sheet = s
        s.start()
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { Router.tabs?.view.window ?? ASPresentationAnchor() }
    }

    static let offline = "Krate can't reach the internet. Check Wi-Fi or mobile data."

    /// An emailed sign-in: a six-digit code to type here (or that iOS fills
    /// in from Mail), and a link that works too.
    func email(_ address: String) async -> String? {
        do {
            _ = try await Hub.json("/login/email", method: "POST", body: ["email": address, "from": "phone", "nonce": newNonce()])
            return nil
        } catch HubError.offline {
            return Account.offline
        } catch HubError.status(_, let o) {
            return o["message"] as? String ?? "That email didn't work. Check it and try again."
        } catch { return "That email didn't work. Check it and try again." }
    }

    /// The emailed code, checked by the hub, which answers the session.
    func code(_ address: String, _ code: String) async -> String? {
        await answer("/login/email/code", ["email": address, "code": code], or: "That code didn't work. Send a new one.")
    }

    /// Sign in with Apple's own sheet: its token, and the nonce behind the
    /// hash Apple signed into it.
    func apple(token: String, nonce: String, name: String) async -> String? {
        await answer("/login/apple/native", ["identity_token": token, "nonce": nonce, "name": name], or: "Apple didn't confirm the sign-in. Try again.")
    }

    /// A door that answers the session as JSON: nil when signed in, or the
    /// words to show.
    private func answer(_ path: String, _ body: [String: Any], or fallback: String) async -> String? {
        do {
            let (_, o) = try await Hub.json(path, method: "POST", body: body)
            guard let token = o["token"] as? String, !token.isEmpty else { return fallback }
            finish(token: token, login: o["login"] as? String ?? "", name: o["name"] as? String ?? "", avatar: o["avatar_url"] as? String ?? "")
            return nil
        } catch HubError.offline {
            return Account.offline
        } catch HubError.status(_, let o) {
            return o["message"] as? String ?? fallback
        } catch { return fallback }
    }

    /// Signed in: the token to the Keychain, the person to Settings, and
    /// every screen told.
    func finish(token: String, login: String, name: String, avatar: String) {
        Keychain.set(token)
        me = ["name": name, "login": login, "avatar_url": avatar]
        Settings.d.set(Date().timeIntervalSince1970, forKey: "signedInAt")
        print("signin: signed in as \(login)")
        DispatchQueue.main.async {
            Settings.post(.kAccount)
            if Router.tabs?.selectedIndex != 3 { Router.tabs?.selectedIndex = 3 }
        }
    }

    /// krate-player://signed-in#token=...&nonce=...: only with a nonce this
    /// Player made, so a link someone else made cannot sign it in.
    @discardableResult func take(_ url: URL) -> Bool {
        guard url.scheme == "krate-player", url.host == "signed-in", let frag = url.fragment else { return false }
        var parts = URLComponents()
        parts.percentEncodedQuery = frag
        let field = { (k: String) in parts.queryItems?.first { $0.name == k }?.value }
        var pending = Settings.d.stringArray(forKey: "nonces") ?? []
        guard let token = field("token"), let nonce = field("nonce"), let i = pending.firstIndex(of: nonce) else {
            print("signin: refused, no matching nonce")
            return false
        }
        pending.remove(at: i)
        Settings.d.set(pending, forKey: "nonces")
        finish(token: token, login: field("login") ?? "", name: field("name") ?? "", avatar: field("avatar_url") ?? "")
        return true
    }

    func refresh() async -> Bool? {
        guard signedIn, Mine.standIn == nil else { return nil }
        do {
            let (_, o) = try await Hub.json("/me", signed: true)
            if let u = o["user"] as? [String: Any] { me = u.compactMapValues { $0 is NSNull ? nil : $0 } }
            return true
        } catch HubError.status(401, _) {
            forget()
            return false
        } catch { return nil }
    }

    func forget() {
        Keychain.set(nil)
        me = nil
        Settings.d.removeObject(forKey: "signedInAt")
        DispatchQueue.main.async { Settings.post(.kAccount) }
    }

    /// Sign out here: the hub ends this session, then the Player forgets it.
    func signOut() async {
        if let (_, o) = try? await Hub.json("/account/sessions", signed: true),
           let list = o["sessions"] as? [[String: Any]], let mine = list.first(where: { ($0["current"] as? Bool) == true }),
           let id = mine["id"] as? String {
            _ = try? await Hub.json("/account/sessions/\(id)", method: "DELETE", signed: true)
        }
        forget()
    }
}

/// A way in beside Sign in with Apple: Studio's outline button, its
/// provider's mark at one size, as Apple's button draws its own.
@MainActor func signInButton(_ title: String, image: String?, id: String, action: @escaping () -> Void) -> UIButton {
    var mark: UIImage?
    if let image {
        let side: CGFloat = 17
        mark = UIImage(systemName: image, withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .semibold))
            ?? UIImage(named: image).map { r in
                UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { _ in r.draw(in: CGRect(x: 0, y: 0, width: side, height: side)) }
                    .withRenderingMode(.alwaysTemplate)
            }
    }
    return studioButton(title, primary: false, image: mark, id: id, action: action)
}

/// The one filled button of a sign-in step: Studio's dark pill, idle grey
/// until the step can go on.
@MainActor func primaryButton(_ title: String, id: String, action: @escaping () -> Void) -> UIButton {
    studioButton(title, primary: true, id: id, action: action)
}

/// A field in a sign-in step: 50 points, Studio's field (--surface-2
/// inside the strong hairline, 12 point corners), 16 points in.
@MainActor func entryField(_ placeholder: String, id: String) -> UITextField {
    let f = UITextField()
    f.placeholder = placeholder
    f.font = kFont(.body)
    f.adjustsFontForContentSizeCategory = true
    f.textColor = .label
    f.backgroundColor = .kSurface2
    f.layer.cornerRadius = Theme.radius
    f.layer.cornerCurve = .continuous
    f.layer.borderWidth = 1
    f.layer.borderColor = UIColor.kLineStrong.cgColor
    f.registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (f: UITextField, _: UITraitCollection) in
        f.layer.borderColor = UIColor.kLineStrong.resolvedColor(with: f.traitCollection).cgColor
    }
    f.leftView = UIView(frame: CGRect(x: 0, y: 0, width: 16, height: 10))
    f.leftViewMode = .always
    f.clearButtonMode = .whileEditing
    f.heightAnchor.constraint(greaterThanOrEqualToConstant: 50).isActive = true
    f.accessibilityLabel = placeholder
    f.accessibilityIdentifier = id
    return f
}

/// The ways in, laid out as krate.tech's sign-in card: GitHub and Google
/// side by side, each its mark and its bare name; Sign in with Apple full
/// width under them (Apple's own button: its words are the only ones its
/// guidelines allow); "or"; the email field with Continue beside it, which
/// goes straight to the code step. Pills 50 points tall, 12 apart.
/// Guideline 4.8: GitHub and Google are offered only beside Apple.
///
/// One component for every place that signs in: the sign-in sheet and the
/// first run's last step both use `SignInButtons.make(onPick:)`.
final class SignInButtons: UIStackView, UITextFieldDelegate {
    let said = label("", .footnote, color: .kDanger, align: .center)
    let field = entryField("you@example.com", id: "email:field")
    var ways: [String: Bool]?
    /// Told which way the person picked ("github", "google", "apple",
    /// "email") as it starts. A finished sign-in is told as ever, by
    /// `.kAccount`.
    var onPick: ((String) -> Void)?
    /// The buttons changed height (the ways arrived): the sheet refits.
    var onChange: (() -> Void)?
    private var emailGo: UIButton?

    /// The ways in, for any screen that signs in.
    static func make(onPick: ((String) -> Void)? = nil) -> SignInButtons {
        let b = SignInButtons()
        b.onPick = onPick
        return b
    }

    init() {
        super.init(frame: .zero)
        axis = .vertical
        spacing = 12
        field.keyboardType = .emailAddress
        field.textContentType = .username
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.returnKeyType = .continue
        field.delegate = self
        field.accessibilityLabel = "Email address"
        field.text = Settings.d.string(forKey: "lastEmail")
        field.addAction(UIAction { [weak self] _ in self?.said.isHidden = true }, for: .editingChanged)
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: SignInButtons, _: UITraitCollection) in self.build() }
        ways = Account.shared.ways
        build()
        if ways == nil {
            Task {
                ways = await Account.shared.loadWays() ?? [:]
                build()
            }
        }
    }
    required init(coder: NSCoder) { fatalError() }

    /// A provider's pill: its mark at 17 points, its name, 17 point semibold.
    private func pill(_ name: String, mark: UIImage?, primary: Bool, id: String, way: String) -> UIButton {
        let b = studioButton(name, primary: primary, image: mark, id: id) { [weak self] in self?.go(way) }
        b.configuration?.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = kFont(.headline, .semibold)
            return a
        }
        b.configuration?.contentInsets = NSDirectionalEdgeInsets(top: 14, leading: 12, bottom: 14, trailing: 12)
        b.accessibilityLabel = "Continue with \(name)"
        return b
    }

    private func markImage(_ name: String, template: Bool) -> UIImage? {
        guard let r = UIImage(named: name) else { return nil }
        let side: CGFloat = 17
        let m = UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { _ in r.draw(in: CGRect(x: 0, y: 0, width: side, height: side)) }
        return m.withRenderingMode(template ? .alwaysTemplate : .alwaysOriginal)
    }

    func build() {
        arrangedSubviews.forEach { $0.removeFromSuperview() }
        defer { onChange?() }
        guard let w = ways else {
            // Four rows' worth, so nothing jumps when the buttons land.
            let spin = UIActivityIndicatorView(style: .medium)
            spin.startAnimating()
            spin.heightAnchor.constraint(equalToConstant: 210).isActive = true
            spin.accessibilityLabel = "Loading the ways to sign in"
            addArrangedSubview(spin)
            return
        }
        if w.isEmpty {
            said.text = "Krate can't reach the internet right now. Check Wi-Fi or mobile data."
            said.textColor = .secondaryLabel
            said.isHidden = false
            addArrangedSubview(said)
            addArrangedSubview(signInButton("Try again", image: "arrow.clockwise", id: "tap:sheet-retry") { [weak self] in
                Account.shared.ways = nil
                self?.ways = nil
                self?.build()
                Task { self?.ways = await Account.shared.loadWays() ?? [:]; self?.build() }
            })
            return
        }
        let apple = w["apple"] == true
        var row: [UIView] = []
        if apple && w["github"] == true {
            row.append(pill("GitHub", mark: markImage("GitHubMark", template: true), primary: true, id: "tap:sheet-github", way: "github"))
        }
        if apple && w["google"] == true {
            row.append(pill("Google", mark: markImage("GoogleMark", template: false), primary: false, id: "tap:sheet-google", way: "google"))
        }
        if !row.isEmpty {
            let r = UIStackView(arrangedSubviews: row)
            r.axis = .horizontal
            r.spacing = 12
            r.distribution = .fillEqually
            addArrangedSubview(r)
        }
        if apple {
            // Apple's own button, drawn by the system to its guidelines:
            // black in light mode, white in dark, in Studio's pill.
            let dark = traitCollection.userInterfaceStyle == .dark
            let a = ASAuthorizationAppleIDButton(authorizationButtonType: .signIn, authorizationButtonStyle: dark ? .white : .black)
            a.cornerRadius = Theme.button / 2
            a.addAction(UIAction { [weak self] _ in self?.go("apple") }, for: .touchUpInside)
            a.accessibilityIdentifier = "tap:sheet-apple"
            Motion.press(a)
            a.heightAnchor.constraint(equalToConstant: Theme.button).isActive = true
            addArrangedSubview(a)
        }
        if w["email"] == true {
            if !arrangedSubviews.isEmpty { addArrangedSubview(orLine()) }
            let goB = studioButton("Continue", primary: false, id: "tap:sheet-email") { [weak self] in self?.sendEmail() }
            goB.configuration?.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
                var a = a
                a.font = kFont(.headline, .semibold)
                return a
            }
            goB.setContentHuggingPriority(.required, for: .horizontal)
            goB.setContentCompressionResistancePriority(.required, for: .horizontal)
            emailGo = goB
            let r = UIStackView(arrangedSubviews: [field, goB])
            r.axis = .horizontal
            r.spacing = 8
            r.alignment = .fill
            addArrangedSubview(r)
        }
        said.textColor = .kDanger
        said.isHidden = true
        addArrangedSubview(said)
    }

    /// A hairline, "or", a hairline.
    private func orLine() -> UIView {
        let l = UIView(), r = UIView()
        for v in [l, r] {
            v.backgroundColor = .kLineStrong
            v.heightAnchor.constraint(equalToConstant: 1).isActive = true
        }
        let o = label("or", .footnote, color: .secondaryLabel, align: .center)
        o.setContentHuggingPriority(.required, for: .horizontal)
        let s = UIStackView(arrangedSubviews: [l, o, r])
        s.axis = .horizontal
        s.spacing = 12
        s.alignment = .center
        l.widthAnchor.constraint(equalTo: r.widthAnchor).isActive = true
        s.isAccessibilityElement = false
        o.isAccessibilityElement = false
        return s
    }

    func owner() -> UIViewController? {
        var r: UIResponder? = self
        while let n = r?.next { if let vc = n as? UIViewController { return vc }; r = n }
        return nil
    }

    func show(_ problem: String?) {
        guard let problem, !problem.isEmpty else { return }
        said.text = problem
        said.textColor = .kDanger
        said.isHidden = false
        onChange?()
        UINotificationFeedbackGenerator().notificationOccurred(.error)
        UIAccessibility.post(notification: .announcement, argument: problem)
    }

    func go(_ way: String) {
        Haptic.tap()
        said.isHidden = true
        endEditing(true)
        onPick?(way)
        if way == "apple" {
            AppleSignIn.shared.start { [weak self] problem in self?.show(problem) }
        } else {
            Account.shared.start(way) { [weak self] problem in self?.show(problem) }
        }
    }

    func textFieldShouldReturn(_ f: UITextField) -> Bool {
        sendEmail()
        return true
    }

    /// Continue with email: the code goes out, and the code step opens --
    /// in this sheet when it is one, else in a sheet of its own.
    func sendEmail() {
        let address = (field.text ?? "").trimmingCharacters(in: .whitespaces).lowercased()
        guard address.range(of: #"^[^@\s]+@[^@\s]+\.[^@\s]+$"#, options: .regularExpression) != nil else {
            Motion.shake(field)
            return show("Type your email address, like name@example.com.")
        }
        said.isHidden = true
        Haptic.tap()
        onPick?("email")
        emailGo?.configuration?.showsActivityIndicator = true
        emailGo?.isEnabled = false
        field.isEnabled = false
        Task {
            let problem = await Account.shared.email(address)
            emailGo?.configuration?.showsActivityIndicator = false
            emailGo?.isEnabled = true
            field.isEnabled = true
            if let problem { return show(problem) }
            Settings.d.set(address, forKey: "lastEmail")
            endEditing(true)
            if let nav = owner()?.navigationController as? SignInNav {
                nav.pushViewController(CodeStepVC(email: address), animated: true)
            } else {
                let nav = SignInNav(again: false)
                nav.pushViewController(CodeStepVC(email: address), animated: false)
                (owner() ?? Router.top)?.present(nav, animated: true)
            }
        }
    }
}

/// Sign in with Apple in the system's own sheet (ASAuthorizationController).
/// The hub checks Apple's token (/login/apple/native). Where the system
/// sheet cannot run -- no Apple ID on this device, or a build without the
/// capability -- the hub's own Apple page opens in the sign-in sheet.
final class AppleSignIn: NSObject, ASAuthorizationControllerDelegate, ASAuthorizationControllerPresentationContextProviding {
    static let shared = AppleSignIn()
    var raw = ""
    var done: ((String?) -> Void)?

    @MainActor func start(_ done: @escaping (String?) -> Void) {
        self.done = done
        raw = (0..<32).map { _ in String(format: "%02x", UInt8.random(in: 0...255)) }.joined()
        let r = ASAuthorizationAppleIDProvider().createRequest()
        r.requestedScopes = [.fullName, .email]
        r.nonce = SHA256.hash(data: Data(raw.utf8)).map { String(format: "%02x", $0) }.joined()
        let c = ASAuthorizationController(authorizationRequests: [r])
        c.delegate = self
        c.presentationContextProvider = self
        c.performRequests()
    }

    func finish(_ problem: String?) {
        let d = done
        done = nil
        DispatchQueue.main.async { d?(problem) }
    }

    func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        MainActor.assumeIsolated { Router.top?.view.window ?? Router.tabs?.view.window ?? ASPresentationAnchor() }
    }

    func authorizationController(controller: ASAuthorizationController, didCompleteWithAuthorization a: ASAuthorization) {
        guard let cred = a.credential as? ASAuthorizationAppleIDCredential, let t = cred.identityToken,
              let token = String(data: t, encoding: .utf8) else { return finish("Apple didn't confirm the sign-in. Try again.") }
        let name = cred.fullName.map { PersonNameComponentsFormatter().string(from: $0) } ?? ""
        let raw = self.raw
        Task {
            let problem = await Account.shared.apple(token: token, nonce: raw, name: name)
            finish(problem)
        }
    }

    func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
        if (error as? ASAuthorizationError)?.code == .canceled { return finish("") }
        print("signin: apple's sheet said \((error as NSError).code), using the hub's Apple page")
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                Account.shared.start("apple") { problem in self.finish(problem) }
            }
        }
    }
}

/// Terms and privacy, in small print under the sign-in buttons.
@MainActor func finePrint() -> UITextView {
    let fine = UITextView()
    fine.isEditable = false
    fine.isScrollEnabled = false
    fine.backgroundColor = .clear
    fine.textContainerInset = .zero
    fine.textContainer.lineFragmentPadding = 0
    fine.adjustsFontForContentSizeCategory = true
    let p = NSMutableParagraphStyle()
    p.alignment = .center
    let plain: [NSAttributedString.Key: Any] = [.font: kFont(.footnote), .foregroundColor: UIColor.secondaryLabel, .paragraphStyle: p]
    let s = NSMutableAttributedString(string: "By continuing you agree to Krate's ", attributes: plain)
    s.append(NSAttributedString(string: "Terms of Use", attributes: plain.merging([.link: URL(string: "https://krate.tech/terms/")!]) { $1 }))
    s.append(NSAttributedString(string: " and ", attributes: plain))
    s.append(NSAttributedString(string: "Privacy Policy", attributes: plain.merging([.link: URL(string: "https://krate.tech/privacy/")!]) { $1 }))
    s.append(NSAttributedString(string: ".", attributes: plain))
    fine.attributedText = s
    fine.linkTextAttributes = [.foregroundColor: UIColor.kAccent]
    fine.accessibilityIdentifier = "fineprint"
    return fine
}

/// Open the sign-in sheet: from Account, the first run, or (`again`) the
/// delete page, which wants a fresh sign-in. `email` opens on that step.
@MainActor func presentSignIn(from host: UIViewController? = nil, again: Bool = false, email: Bool = false) {
    let nav = SignInNav(again: again)
    if email { nav.pushViewController(EmailStepVC(), animated: false) }
    (host ?? Router.top)?.present(nav, animated: true)
}

extension Notification.Name {
    /// The sign-in sheet has gone, after its done mark.
    static let kSheetGone = Notification.Name("krate.sheet-gone")
}

/// The sign-in sheet: a page sheet with a grabber, fitted to the ways in
/// and growing to full height for the email steps. When a sign-in lands,
/// it shows Studio's done mark with a success tap, then closes itself.
final class SignInNav: UINavigationController, UINavigationControllerDelegate {
    static let fit = UISheetPresentationController.Detent.Identifier("fit")
    static var showing = false
    let start: SignInVC
    var finished = false

    init(again: Bool) {
        start = SignInVC(again: again)
        super.init(rootViewController: start)
        modalPresentationStyle = .pageSheet
        delegate = self
        let look = UINavigationBarAppearance()
        look.configureWithTransparentBackground()
        navigationBar.standardAppearance = look
        navigationBar.scrollEdgeAppearance = look
        navigationBar.tintColor = .kAccent
        if let sheet = sheetPresentationController {
            // The sheet's height is the sign-in's own (medium would cut the
            // fine print on a small iPhone), then the full height.
            sheet.detents = [.custom(identifier: SignInNav.fit) { [weak self] ctx in
                min(ctx.maximumDetentValue, self?.start.fitHeight ?? ctx.maximumDetentValue * 0.6)
            }, .large()]
            sheet.prefersGrabberVisible = true
            sheet.prefersScrollingExpandsWhenScrolledToEdge = false
        }
        start.buttons.onChange = { [weak self] in self?.refit() }
        NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { if Account.shared.signedIn { self?.done() } }
        }
    }
    required init?(coder: NSCoder) { nil }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        SignInNav.showing = true
    }
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        SignInNav.showing = false
        NotificationCenter.default.post(name: .kSheetGone, object: nil)
    }

    func refit() {
        guard let sheet = sheetPresentationController else { return }
        sheet.animateChanges { sheet.invalidateDetents() }
    }

    func navigationController(_ n: UINavigationController, willShow vc: UIViewController, animated: Bool) {
        guard let sheet = sheetPresentationController else { return }
        let tall = vc !== start
        let want: UISheetPresentationController.Detent.Identifier = tall ? .large : SignInNav.fit
        if sheet.selectedDetentIdentifier != want {
            sheet.animateChanges { sheet.selectedDetentIdentifier = want }
        }
    }

    /// krLgPop and krLgTick in the sheet, a success tap, then it closes.
    func done() {
        guard !finished else { return }
        finished = true
        view.endEditing(true)
        // The page and its bar fade out under the mark, rather than a
        // painted cover: a sheet at its smaller height is glass, and a
        // cover in the system background let the page show through it.
        let cover = UIView()
        cover.backgroundColor = .clear
        cover.accessibilityIdentifier = "sheet:done"
        let page = topViewController?.view
        UIView.animate(withDuration: 0.2) {
            page?.alpha = 0
            self.navigationBar.alpha = 0
        }
        let mark = doneMark(side: 64)
        let me = Account.shared.me ?? [:]
        let who = [me["name"], me["email"], me["login"]].compactMap { $0 as? String }.first { !$0.isEmpty } ?? ""
        let t = label("You're signed in", .title2, .bold, align: .center)
        t.accessibilityTraits = .header
        let w = label(who, .subheadline, color: .secondaryLabel, lines: 1, align: .center)
        w.isHidden = who.isEmpty
        let s = stack([mark, t, w], spacing: 4, align: .center)
        s.setCustomSpacing(16, after: mark)
        cover.addSubview(s)
        view.addSubview(cover)
        cover.frame = view.bounds
        cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.centerXAnchor.constraint(equalTo: cover.centerXAnchor),
            s.centerYAnchor.constraint(equalTo: cover.safeAreaLayoutGuide.centerYAnchor),
            s.widthAnchor.constraint(lessThanOrEqualTo: cover.widthAnchor, constant: -40),
        ])
        Motion.lgIn(t, delay: 0.25)
        Motion.lgIn(w, delay: 0.32)
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        UIAccessibility.post(notification: .screenChanged, argument: t)
        if Shots.screen == "signin-done" { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.3) { [weak self] in self?.dismiss(animated: true) }
    }
}

/// The sheet's first page: Krate's mark, one title and one line, the ways
/// in, the small print. On a 20 point margin, buttons 12 points apart.
final class SignInVC: UIViewController {
    let again: Bool
    let scroll = UIScrollView()
    let column = UIStackView()
    let mark = StackMark(side: 56)
    let buttons = SignInButtons.make()
    var stacked = false

    init(again: Bool) {
        self.again = again
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    /// The height the sheet needs to show all of it, under its bar.
    var fitHeight: CGFloat {
        let width = max(view.bounds.width, 320) - 40
        let need = column.systemLayoutSizeFitting(CGSize(width: width, height: 0), withHorizontalFittingPriority: .required,
                                                  verticalFittingPriority: .fittingSizeLevel).height
        let bar = navigationController?.navigationBar.frame.height ?? 44
        return (bar + 8 + need + 24).rounded(.up)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        navigationItem.backButtonDisplayMode = .minimal
        let close = UIBarButtonItem(systemItem: .close, primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) })
        close.accessibilityIdentifier = "tap:sheet-close"
        navigationItem.rightBarButtonItem = close
        mark.accessibilityIdentifier = "sheet:mark"
        let t = label(again ? "Sign in again" : "Sign in or create an account", .title2, .bold, align: .center)
        t.accessibilityTraits = .header
        t.accessibilityIdentifier = "sheet:title"
        let w = label(again ? "For your safety, Krate asks you to sign in again before your account is deleted."
                            : "Publish your apps and keep your library on every device.",
                      .subheadline, color: .secondaryLabel, align: .center)
        w.accessibilityIdentifier = "sheet:words"
        buttons.accessibilityIdentifier = "sheet:buttons"
        let fine = finePrint()
        for v in [mark, t, w, buttons, fine] as [UIView] { column.addArrangedSubview(v) }
        column.axis = .vertical
        column.alignment = .fill
        column.spacing = 8
        column.setCustomSpacing(16, after: mark)
        column.setCustomSpacing(24, after: w)
        column.setCustomSpacing(16, after: buttons)
        // The mark is 56 points wide in a full-width column: centre it.
        let markRow = UIView()
        column.insertArrangedSubview(markRow, at: 0)
        column.removeArrangedSubview(mark)
        markRow.addSubview(mark)
        mark.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            mark.topAnchor.constraint(equalTo: markRow.topAnchor), mark.bottomAnchor.constraint(equalTo: markRow.bottomAnchor),
            mark.centerXAnchor.constraint(equalTo: markRow.centerXAnchor),
        ])
        column.setCustomSpacing(16, after: markRow)
        view.addSubview(scroll)
        scroll.addSubview(column)
        scroll.alwaysBounceVertical = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        column.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.topAnchor), scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor), scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            column.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 8),
            column.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -24),
            column.leadingAnchor.constraint(equalTo: scroll.frameLayoutGuide.leadingAnchor, constant: 20),
            column.trailingAnchor.constraint(equalTo: scroll.frameLayoutGuide.trailingAnchor, constant: -20),
        ])
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (self: SignInVC, _: UITraitCollection) in
            (self.navigationController as? SignInNav)?.refit()
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if !stacked {
            stacked = true
            mark.stackIn()
        }
    }
}

/// The email step: one field with the keyboard up, then Continue.
final class EmailStepVC: UIViewController, UITextFieldDelegate {
    let field = entryField("Email address", id: "email:field")
    let said = label("", .footnote, color: .kDanger)
    var go: UIButton!

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        navigationItem.backButtonDisplayMode = .minimal
        let close = UIBarButtonItem(systemItem: .close, primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) })
        navigationItem.rightBarButtonItem = close
        let t = label("Continue with email", .title2, .bold)
        t.accessibilityTraits = .header
        t.accessibilityIdentifier = "sheet:title"
        let w = label("We'll email you a 6-digit code. If you're new to Krate, this makes your account.", .subheadline, color: .secondaryLabel)
        field.keyboardType = .emailAddress
        field.textContentType = .username
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.returnKeyType = .continue
        field.delegate = self
        field.text = Settings.d.string(forKey: "lastEmail")
        field.addAction(UIAction { [weak self] _ in self?.said.isHidden = true }, for: .editingChanged)
        said.isHidden = true
        said.accessibilityIdentifier = "sheet:problem"
        go = primaryButton("Continue", id: "tap:sheet-continue") { [weak self] in self?.send() }
        let column = stack([t, w, field, said, go], spacing: 8)
        column.setCustomSpacing(24, after: w)
        column.setCustomSpacing(16, after: field)
        column.setCustomSpacing(16, after: said)
        view.addSubview(column)
        column.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            column.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            column.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 20),
            column.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -20),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if Shots.screen?.hasPrefix("signin-") != true || Shots.screen == "signin-email" { field.becomeFirstResponder() }
    }

    func textFieldShouldReturn(_ f: UITextField) -> Bool {
        send()
        return true
    }

    func problem(_ words: String) {
        said.text = words
        said.isHidden = false
        Motion.shake(field)
        UINotificationFeedbackGenerator().notificationOccurred(.error)
        UIAccessibility.post(notification: .announcement, argument: words)
    }

    func send() {
        let address = (field.text ?? "").trimmingCharacters(in: .whitespaces).lowercased()
        guard address.range(of: #"^[^@\s]+@[^@\s]+\.[^@\s]+$"#, options: .regularExpression) != nil else {
            return problem("Type your email address, like name@example.com.")
        }
        busy(true)
        Task {
            let problem = await Account.shared.email(address)
            busy(false)
            if let problem { return self.problem(problem) }
            Settings.d.set(address, forKey: "lastEmail")
            navigationController?.pushViewController(CodeStepVC(email: address), animated: true)
        }
    }

    func busy(_ on: Bool) {
        go.configuration?.showsActivityIndicator = on
        go.isEnabled = !on
        field.isEnabled = !on
    }
}

/// The code step: one field that iOS fills in from Mail (oneTimeCode), a
/// resend with its countdown, and what went wrong in plain words.
final class CodeStepVC: UIViewController, UITextFieldDelegate {
    let email: String
    let field = UITextField()
    let said = label("", .footnote, color: .kDanger)
    var go: UIButton!
    var resend: UIButton!
    var wait = 30
    var timer: Timer?
    var checking = false

    init(email: String) {
        self.email = email
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        navigationItem.backButtonDisplayMode = .minimal
        navigationItem.rightBarButtonItem = UIBarButtonItem(systemItem: .close, primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) })
        let t = label("Check your email", .title2, .bold)
        t.accessibilityTraits = .header
        t.accessibilityIdentifier = "sheet:title"
        let w = UILabel()
        w.numberOfLines = 0
        w.adjustsFontForContentSizeCategory = true
        let words = NSMutableAttributedString(string: "Enter the 6-digit code we sent to ", attributes: [.font: kFont(.subheadline), .foregroundColor: UIColor.secondaryLabel])
        words.append(NSAttributedString(string: email, attributes: [.font: kFont(.subheadline, .semibold), .foregroundColor: UIColor.label]))
        words.append(NSAttributedString(string: ".", attributes: [.font: kFont(.subheadline), .foregroundColor: UIColor.secondaryLabel]))
        w.attributedText = words
        field.textContentType = .oneTimeCode
        field.keyboardType = .numberPad
        field.textAlignment = .center
        field.font = UIFontMetrics(forTextStyle: .title1).scaledFont(for: .monospacedDigitSystemFont(ofSize: 28, weight: .semibold), maximumPointSize: 44)
        field.adjustsFontForContentSizeCategory = true
        var a = field.defaultTextAttributes
        a[.kern] = 8
        field.defaultTextAttributes = a
        field.attributedPlaceholder = NSAttributedString(string: "000000", attributes: [.foregroundColor: UIColor.tertiaryLabel, .kern: 8,
                                                                                         .font: field.font as Any])
        field.backgroundColor = .kSurface2
        field.layer.cornerRadius = Theme.radius
        field.layer.cornerCurve = .continuous
        field.layer.borderWidth = 1
        field.layer.borderColor = UIColor.kLineStrong.cgColor
        field.registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (f: UITextField, _: UITraitCollection) in
            f.layer.borderColor = UIColor.kLineStrong.resolvedColor(with: f.traitCollection).cgColor
        }
        field.heightAnchor.constraint(greaterThanOrEqualToConstant: 56).isActive = true
        field.accessibilityLabel = "6-digit code"
        field.accessibilityIdentifier = "code:field"
        field.delegate = self
        field.addAction(UIAction { [weak self] _ in self?.typed() }, for: .editingChanged)
        said.isHidden = true
        said.accessibilityIdentifier = "sheet:problem"
        go = primaryButton("Continue", id: "tap:sheet-verify") { [weak self] in self?.check() }
        go.isEnabled = false
        var rc = UIButton.Configuration.plain()
        rc.baseForegroundColor = .kAccent
        rc.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = kFont(.subheadline, .semibold)
            return a
        }
        rc.contentInsets = NSDirectionalEdgeInsets(top: 12, leading: 0, bottom: 12, trailing: 0)
        resend = UIButton(configuration: rc, primaryAction: UIAction { [weak self] _ in self?.sendAgain() })
        resend.accessibilityIdentifier = "tap:sheet-resend"
        resend.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        resend.titleLabel?.adjustsFontForContentSizeCategory = true
        let column = stack([t, w, field, said, go, resend], spacing: 8)
        column.setCustomSpacing(24, after: w)
        column.setCustomSpacing(16, after: field)
        column.setCustomSpacing(16, after: said)
        view.addSubview(column)
        column.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            column.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            column.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 20),
            column.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -20),
        ])
        countDown()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        field.becomeFirstResponder()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isMovingFromParent { timer?.invalidate() }
    }

    func countDown() {
        wait = 30
        paintResend()
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] t in
            MainActor.assumeIsolated {
                guard let self else { return t.invalidate() }
                self.wait -= 1
                self.paintResend()
                if self.wait <= 0 { t.invalidate() }
            }
        }
    }

    func paintResend() {
        let title = wait > 0 ? "Send a new code in 0:\(String(format: "%02d", wait))" : "Send a new code"
        UIView.performWithoutAnimation {
            resend.configuration?.title = title
            resend.layoutIfNeeded()
        }
        resend.isEnabled = wait <= 0
        resend.accessibilityLabel = wait > 0 ? "Send a new code, in \(wait) seconds" : "Send a new code"
    }

    func textField(_ f: UITextField, shouldChangeCharactersIn range: NSRange, replacementString s: String) -> Bool {
        // Digits only; a pasted "123 456" or "Code: 123456" keeps its digits.
        let now = (f.text ?? "") as NSString
        let next = now.replacingCharacters(in: range, with: s).filter(\.isNumber)
        f.text = String(next.prefix(6))
        typed()
        return false
    }

    func typed() {
        let digits = field.text ?? ""
        said.isHidden = true
        go.isEnabled = digits.count == 6 && !checking
        if digits.count == 6 && !checking { check() }
    }

    func problem(_ words: String) {
        said.text = words
        said.isHidden = false
        Motion.shake(field)
        UINotificationFeedbackGenerator().notificationOccurred(.error)
        UIAccessibility.post(notification: .announcement, argument: words)
    }

    func check() {
        let digits = field.text ?? ""
        guard digits.count == 6, !checking else { return }
        checking = true
        go.configuration?.showsActivityIndicator = true
        go.isEnabled = false
        Task {
            let problem = await Account.shared.code(email, digits)
            checking = false
            go.configuration?.showsActivityIndicator = false
            guard let problem else { return } // signed in: the sheet shows its done mark
            field.text = ""
            go.isEnabled = false
            self.problem(problem)
        }
    }

    func sendAgain() {
        resend.isEnabled = false
        resend.configuration?.showsActivityIndicator = true
        Task {
            let problem = await Account.shared.email(email)
            resend.configuration?.showsActivityIndicator = false
            if let problem {
                self.problem(problem)
                wait = 0
                paintResend()
                return
            }
            field.text = ""
            said.isHidden = true
            toast("A new code is on its way", in: view)
            countDown()
        }
    }

    /// For the proof pictures: the code step as it looks after a wrong code.
    func showWrong() {
        field.text = "481"
        problem("That code isn't right. Check the email and try again.")
    }
}

// MARK: - The Account tab

/// A round picture: the person's initials on a gradient of their colour.
@MainActor func initialsAvatar(_ name: String, side: CGFloat) -> UIImage {
    let words = name.split(whereSeparator: { $0 == " " || $0 == "." || $0 == "_" || $0 == "-" }).filter { !$0.isEmpty }
    let letters = String((words.count > 1 ? [words[0].first, words[1].first] : [words.first?.first]).compactMap { $0 }).uppercased()
    let base = paletteColor(name)
    return UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { ctx in
        let g = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(),
                           colors: [base.withAlphaComponent(0.72).cgColor, base.cgColor] as CFArray, locations: [0, 1])!
        ctx.cgContext.drawLinearGradient(g, start: .zero, end: CGPoint(x: side, y: side), options: [])
        let font = UIFont.systemFont(ofSize: side * (letters.count > 1 ? 0.38 : 0.44), weight: .semibold)
        let a: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: UIColor.white]
        let shown = letters.isEmpty ? "K" : letters
        let size = (shown as NSString).size(withAttributes: a)
        (shown as NSString).draw(at: CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2), withAttributes: a)
    }
}

/// Who is signed in, in words: a name, a handle only when it says
/// something new, an email.
struct Who {
    var name: String
    var handle: String?
    var email: String?
    var avatar: URL?

    @MainActor static var now: Who {
        let me = Account.shared.me ?? [:]
        let login = (me["login"] as? String).flatMap { $0.isEmpty || $0.contains("@") ? nil : $0 }
        let email = (me["email"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let name = (me["name"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? login ?? email?.components(separatedBy: "@").first ?? "You"
        // An email sign-up's login is its address's first half, already shown.
        let local = email?.components(separatedBy: "@").first?.lowercased()
        let handle = login.flatMap { $0.lowercased() == name.lowercased() || $0.lowercased() == local ? nil : $0 }
        let avatar = (me["avatar_url"] as? String).flatMap { $0.isEmpty ? nil : URL(string: $0) }
        return Who(name: name, handle: handle, email: email, avatar: avatar)
    }
}

/// The person's picture: their GitHub one once it loads, their initials
/// on a gradient until then and without one.
@MainActor func avatarView(_ who: Who, side: CGFloat) -> UIImageView {
    let v = UIImageView(image: initialsAvatar(who.name, side: side * 3))
    v.contentMode = .scaleAspectFill
    v.clipsToBounds = true
    v.layer.cornerRadius = side / 2
    v.isAccessibilityElement = false
    v.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([v.widthAnchor.constraint(equalToConstant: side), v.heightAnchor.constraint(equalToConstant: side)])
    if let u = who.avatar {
        Task { if let (d, _) = try? await URLSession.shared.data(from: u), let img = UIImage(data: d) { v.image = img } }
    }
    return v
}

/// The card at the top of Account: a round picture, a title and a line,
/// a chevron. Signed out it opens the sign-in sheet; signed in, Profile.
final class AccountCard: UITableViewCell {
    let row = UIStackView()
    init(picture: UIView, title: String, words: String, id: String) {
        super.init(style: .default, reuseIdentifier: nil)
        backgroundColor = .kPanel
        accessoryType = .disclosureIndicator
        accessibilityIdentifier = id
        let t = label(title, .title3, .semibold)
        t.accessibilityIdentifier = id + ":title"
        let w = label(words, .subheadline, color: .secondaryLabel)
        let text = stack([t, w], spacing: 2)
        picture.setContentHuggingPriority(.required, for: .horizontal)
        picture.setContentCompressionResistancePriority(.required, for: .horizontal)
        for v in [picture, text] { row.addArrangedSubview(v) }
        row.spacing = 16
        row.alignment = .center
        contentView.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 12),
            row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -12),
            row.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor),
        ])
        isAccessibilityElement = true
        accessibilityLabel = title
        accessibilityValue = words
        accessibilityTraits = .button
        layout()
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (self: AccountCard, _: UITraitCollection) in self.layout() }
    }
    required init?(coder: NSCoder) { nil }
    /// At the accessibility text sizes the words go under the picture.
    func layout() {
        let big = traitCollection.preferredContentSizeCategory.isAccessibilityCategory
        row.axis = big ? .vertical : .horizontal
        row.alignment = big ? .leading : .center
    }
}

/// The signed-out picture: a person on a soft tint of the accent.
@MainActor func personDisc(side: CGFloat) -> UIView {
    let disc = UIView()
    disc.backgroundColor = .kAccentSoft
    disc.layer.cornerRadius = side / 2
    let g = UIImageView(image: UIImage(systemName: "person.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: side * 0.42, weight: .medium)))
    g.tintColor = .kAccent
    g.contentMode = .center
    disc.addSubview(g)
    disc.isAccessibilityElement = false
    for v in [disc, g] { v.translatesAutoresizingMaskIntoConstraints = false }
    NSLayoutConstraint.activate([
        disc.widthAnchor.constraint(equalToConstant: side), disc.heightAnchor.constraint(equalToConstant: side),
        g.centerXAnchor.constraint(equalTo: disc.centerXAnchor), g.centerYAnchor.constraint(equalTo: disc.centerYAnchor),
    ])
    return disc
}

final class AccountVC: FormVC {
    var brand: BrandBar!
    var mine: [MyApp]?
    var appsProblem = false
    var shownSignedIn = Account.shared.signedIn
    /// Signed in while the sign-in sheet was up: the change plays once it
    /// has gone, where it can be seen.
    var pending = false

    override func viewDidLoad() {
        super.viewDidLoad()
        brand = BrandBar(self, title: "Account", mark: false, account: false)
        NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.changed() }
        }
        NotificationCenter.default.addObserver(forName: .kSheetGone, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { if self?.pending == true { self?.changed() } }
        }
        refresh()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        brand.align()
    }

    /// Signed in or out: the list crossfades into its other state and the
    /// card at the top springs in.
    func changed() {
        let now = Account.shared.signedIn
        if now != shownSignedIn && SignInNav.showing {
            pending = true
            return
        }
        pending = false
        if now != shownSignedIn {
            shownSignedIn = now
            mine = nil
            appsProblem = false
            sections = build()
            UIView.transition(with: tableView, duration: Motion.off ? 0 : 0.35, options: [.transitionCrossDissolve, .allowUserInteraction]) {
                self.tableView.reloadData()
            }
            tableView.setContentOffset(CGPoint(x: 0, y: -tableView.adjustedContentInset.top), animated: false)
            // The new card's picture pops in, its words rise after it.
            if let card = tableView.cellForRow(at: IndexPath(row: 0, section: 0)) as? AccountCard {
                card.row.arrangedSubviews.first.map { Motion.popUp($0, delay: 0.08) }
                card.row.arrangedSubviews.dropFirst().forEach { Motion.lgIn($0, delay: 0.14) }
            }
        } else {
            reload()
        }
        refresh()
    }

    func refresh() {
        guard Account.shared.signedIn else { return }
        Task {
            let ok = await Account.shared.refresh()
            if ok == false { toast("Your sign-in ended. Sign in again.") }
            if Account.shared.signedIn {
                do {
                    mine = try await Mine.load()
                    appsProblem = false
                } catch { appsProblem = true }
            }
            // "Loading your apps" crossfades into the apps.
            Motion.crossfade(tableView) { self.reload() }
        }
    }

    override func build() -> [FormSection] {
        let help = FormSection(header: "Help", rows: [
            Row(title: "Help and support", icon: tile("questionmark", .systemGreen), kind: .link, id: "row:help") { openWeb("https://krate.tech/faq/") },
            Row(title: "Report a problem", icon: tile("exclamationmark.bubble.fill", .systemOrange), id: "row:problem") { [weak self] in
                self?.present(ProblemNav(), animated: true)
            },
            Row(title: "Show the tour again", icon: tile("sparkles", .systemPurple), id: "row:tour") { [weak self] in
                if let t = self?.tabBarController { ObTour.start(over: t) }
            },
        ])
        let about = FormSection(header: "About", rows: [
            Row(title: "About Krate", icon: tile("info", .kAccent), id: "row:about") { [weak self] in self?.push(AboutVC()) },
            Row(title: "Privacy Policy", icon: tile("hand.raised.fill", .systemBlue), kind: .link, id: "row:privacy") { openWeb("https://krate.tech/privacy/") },
            Row(title: "Terms of Use", icon: tile("doc.text.fill", .systemGray), kind: .link, id: "row:terms") { openWeb("https://krate.tech/terms/") },
        ])
        let settings = settingsSection(from: self, header: "Settings")
        guard Account.shared.signedIn else {
            let card = Row(title: "Sign in to Krate", id: "account:signin", action: { [weak self] in presentSignIn(from: self) }, cell: CellBox {
                AccountCard(picture: personDisc(side: 60), title: "Sign in to Krate",
                            words: "Publish apps and keep your library on every device", id: "account:signin")
            })
            return [FormSection(footer: "You don't need an account to open apps.", rows: [card]), settings, help, about]
        }
        let who = Who.now
        let profile = Row(title: who.name, id: "account:profile", action: { [weak self] in self?.push(ProfileVC()) }, cell: CellBox {
            AccountCard(picture: avatarView(who, side: 64), title: who.name, words: who.email ?? who.handle.map { "@\($0)" } ?? "Your Krate account",
                        id: "account:profile")
        })
        var apps: [Row]
        if appsProblem {
            apps = [Row(title: "Your apps didn't load", detail: "Tap to try again", kind: .button, id: "row:apps-retry") { [weak self] in self?.refresh() }]
        } else if let mine {
            // The three published most recently, then the way to the rest.
            apps = mine.prefix(Mine.shown).enumerated().map { i, app in Mine.row(app, id: "mine:\(i)", from: self) }
            if mine.count > Mine.shown {
                apps.append(Row(title: "See all \(mine.count) apps", id: "row:mine-all") { [weak self] in self?.push(MyAppsVC()) })
            }
            if apps.isEmpty {
                apps = [Row(title: "No apps yet", detail: "Make an app at krate.tech on a computer and publish it. It shows up here, with its link.",
                            icon: tile("plus.square.dashed", .systemGray), kind: .info, id: "row:apps-empty")]
            }
        } else {
            apps = [Row(title: "Loading your apps\u{2026}", kind: .info, id: "row:apps-loading")]
        }
        return [
            FormSection(rows: [profile]),
            FormSection(header: "Your apps", rows: apps),
            settings,
            help,
            about,
            FormSection(rows: [Row(title: "Sign out", kind: .danger, centered: true, id: "row:signout") { [weak self] in self?.confirmSignOut() }]),
            FormSection(footer: "Deletes your Krate account and what's in it. You'll see exactly what goes before anything is deleted.",
                        rows: [Row(title: "Delete account", kind: .danger, centered: true, id: "row:delete") { [weak self] in self?.push(DeleteAccountVC()) }]),
        ]
    }

    func confirmSignOut() {
        let a = UIAlertController(title: nil, message: "You'll stay signed in on your other devices. Apps still open without an account.",
                                  preferredStyle: .actionSheet)
        a.addAction(UIAlertAction(title: "Sign out", style: .destructive) { _ in
            Task { await Account.shared.signOut(); toast("Signed out") }
        })
        a.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        // The question rises from the row that asked it, as iOS 26 anchors
        // an action sheet to its source.
        let row = tableView.visibleCells.first { $0.accessibilityIdentifier == "row:signout" }
        a.popoverPresentationController?.sourceView = row ?? view
        if row == nil { a.popoverPresentationController?.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.maxY - 120, width: 0, height: 0) }
        present(a, animated: true)
    }
}

// MARK: - Your apps

/// One version of an app the person published: one publish on the hub.
struct MyVersion: Hashable {
    var hash: String
    var n: Int
    var published: Double
    var size: Int
    var version: String
    var current: Bool
}

/// An app the person published, with every version of it, newest first.
/// The hub's /my/apps lists publishes; a republish of the same app is its
/// next version (IC-976: the same owner and manifest app id make one line,
/// with one link, /a/v<11 hex>, that always opens the current version).
struct MyApp: Hashable {
    var key: String
    var line: String
    var name: String
    var summary: String
    var category: String
    var versions: [MyVersion]
    /// The newest version with an icon of its own, for every row and page.
    var iconHash: String
    var unlisted: Bool
    /// What the hub said of the phones' list at the current version's
    /// publish: listed, or why not. Nil from a hub that does not say.
    var phoneListed: Bool?
    var phoneWhy: String

    var current: MyVersion { versions.first(where: \.current) ?? versions[0] }
    var newest: MyVersion { versions[0] }
    /// The app's own link: its line's, which follows every update, else the
    /// current version's.
    var link: String { "\(Settings.hub)/a/\(line.isEmpty ? current.hash : line)" }
    /// The link for a person to read: the hub and the first of the id.
    var shortLink: String { Mine.short(link) }
    var info: AppInfo {
        AppInfo(hash: current.hash, name: name, summary: summary, category: category,
                author: (Account.shared.me?["login"] as? String) ?? "", url: link)
    }
    var icon: AppInfo { AppInfo(hash: iconHash, name: name) }
    var versionWords: String { "Version \(current.n) \u{00B7} published \(Mine.day(current.published))" }
}

@MainActor enum Mine {
    /// Account shows this many, then "See all".
    static let shown = 3

    /// The stand-in answer for the proof pictures (`-mine <file>`): the
    /// hub's own shape, read from a file, with no account signed in.
    static var standIn: String? {
        guard let i = CommandLine.arguments.firstIndex(of: "-mine"), i + 1 < CommandLine.arguments.count else { return nil }
        return CommandLine.arguments[i + 1]
    }

    static var last: [MyApp] = []

    static func load() async throws -> [MyApp] {
        let rows: [[String: Any]]
        if let path = standIn {
            let o = (try? JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: path)))) as? [String: Any] ?? [:]
            rows = o["apps"] as? [[String: Any]] ?? []
        } else {
            rows = try await Hub.json("/my/apps", signed: true).1["apps"] as? [[String: Any]] ?? []
        }
        let apps = group(rows)
        last = apps
        print("mine: \(rows.count) publishes, \(apps.count) apps")
        return apps
    }

    static func str(_ o: [String: Any], _ k: String) -> String { (o[k] as? String) ?? (o[k] as? NSNumber)?.stringValue ?? "" }
    static func num(_ o: [String: Any], _ k: String) -> Double { (o[k] as? NSNumber)?.doubleValue ?? 0 }

    /// Publishes into apps. A publish names its app's line when the hub
    /// knows it; one from before lines, or from a hub that does not say,
    /// joins the app of the same name (or starts one). Versions count up
    /// from the oldest when the hub gives no number.
    nonisolated static func group(_ rows: [[String: Any]]) -> [MyApp] {
        func s(_ o: [String: Any], _ k: String) -> String { (o[k] as? String) ?? (o[k] as? NSNumber)?.stringValue ?? "" }
        func d(_ o: [String: Any], _ k: String) -> Double { (o[k] as? NSNumber)?.doubleValue ?? 0 }
        func seconds(_ v: Double) -> Double { v > 1e11 ? v / 1000 : v }
        let byName = { (o: [String: Any]) in s(o, "name").trimmingCharacters(in: .whitespaces).lowercased() }
        // A name that has a line goes to that line.
        var lineOfName: [String: String] = [:]
        for o in rows where !s(o, "line").isEmpty { lineOfName[byName(o)] = lineOfName[byName(o)] ?? s(o, "line") }
        var groups: [String: [[String: Any]]] = [:]
        var order: [String] = []
        for o in rows where !s(o, "hash").isEmpty {
            let line = s(o, "line")
            let key = line.isEmpty ? (lineOfName[byName(o)] ?? "name:" + byName(o)) : line
            if groups[key] == nil { order.append(key) }
            groups[key, default: []].append(o)
        }
        var out: [MyApp] = []
        for key in order {
            let list = groups[key]!.sorted { d($0, "published") > d($1, "published") }
            let numbered = list.allSatisfy { d($0, "version_n") > 0 }
            // Current: the one the line opens (the hub marks the others
            // superseded); without that word, the newest.
            let marked = list.contains { $0["superseded"] != nil }
            var versions = list.enumerated().map { i, o in
                MyVersion(hash: s(o, "hash"), n: numbered ? Int(d(o, "version_n")) : list.count - i,
                          published: seconds(d(o, "published")), size: Int(d(o, "size")), version: s(o, "version"),
                          current: marked ? (o["superseded"] as? Bool) == false : i == 0)
            }
            if !versions.contains(where: \.current) { versions[0].current = true }
            let cur = list[versions.firstIndex(where: \.current) ?? 0]
            let phone = cur["phone"] as? [String: Any]
            let own = list.first { ($0["icon_own"] as? Bool) == true }
            out.append(MyApp(key: key, line: key.hasPrefix("name:") ? "" : key, name: s(list[0], "name").isEmpty ? "App" : s(list[0], "name"),
                             summary: s(list[0], "description"), category: s(list[0], "category"), versions: versions,
                             iconHash: own.map { s($0, "hash") } ?? versions[0].hash,
                             unlisted: (cur["unlisted"] as? Bool) == true,
                             phoneListed: phone.flatMap { $0["listed"] as? Bool }, phoneWhy: phone.map { s($0, "why") } ?? ""))
        }
        return out.sorted { $0.newest.published > $1.newest.published }
    }

    nonisolated static func day(_ t: Double) -> String {
        t > 0 ? Date(timeIntervalSince1970: t).formatted(date: .abbreviated, time: .omitted) : "earlier"
    }

    /// hub.krate.tech/a/v3e49a… : the hub and the first of the id.
    nonisolated static func short(_ link: String) -> String {
        guard let u = URL(string: link) else { return link }
        let id = u.lastPathComponent
        let head = id.hasPrefix("v") ? String(id.prefix(6)) : String(id.prefix(8))
        return "\(u.host ?? "")\(u.path.dropLast(id.count))\(head)\u{2026}"
    }

    static func copy(_ app: MyApp, link: String? = nil) {
        UIPasteboard.general.string = link ?? app.link
        // Not offered back on Home as "the link you copied".
        Settings.d.set(UIPasteboard.general.changeCount, forKey: "pasteSeen")
        Haptic.ok()
        toast("Link copied")
    }

    static func share(_ app: MyApp, from vc: UIViewController?, source: UIView? = nil) {
        guard let u = URL(string: app.link) else { return }
        shareSheet(u, from: vc, source: source)
    }

    /// A row for an app in Account and in Your apps: tap for its page,
    /// touch and hold for Open, Share and Copy link over a preview.
    static func row(_ app: MyApp, id: String, from vc: UIViewController?) -> Row {
        Row(title: app.name, id: id, action: { [weak vc] in
            UISelectionFeedbackGenerator().selectionChanged()
            vc?.navigationController?.pushViewController(MyAppVC(app), animated: true)
        }, cell: CellBox { MyAppCell(app) }, menu: MenuBox { [weak vc] in menu(app, from: vc) })
    }

    static func menu(_ app: MyApp, from vc: UIViewController?) -> UIContextMenuConfiguration {
        UIContextMenuConfiguration(identifier: app.key as NSString, previewProvider: { MyAppPreview(app) }) { [weak vc] _ in
            UIMenu(children: [
                UIAction(title: "Open", image: UIImage(systemName: "play.fill")) { _ in Router.run(app.info) },
                UIAction(title: "Share link", image: UIImage(systemName: "square.and.arrow.up")) { _ in share(app, from: vc) },
                UIAction(title: "Copy link", image: UIImage(systemName: "link")) { _ in copy(app) },
            ])
        }
    }

    /// Where the app stands in the Store, in words: listed on phones, link
    /// only, or why it is not on the phones' list.
    enum Standing: Equatable { case checking, listed, linkOnly, not(String) }

    static func standing(_ app: MyApp) -> Standing {
        if app.unlisted { return .linkOnly }
        if let listed = app.phoneListed { return listed ? .listed : .not(app.phoneWhy) }
        return .checking
    }

    /// A hub that does not say: ask the phones' own page for the version.
    static func ask(_ app: MyApp) async -> Standing {
        if standIn != nil { return standing(app) == .checking ? .not("") : standing(app) }
        do {
            let (_, o) = try await Hub.json("/phone/app/\(app.current.hash)?age=18")
            return (o["listed"] as? Bool) == false ? .not("") : .listed
        } catch HubError.status(404, _) {
            return .not("")
        } catch { return .checking }
    }

    static func words(_ s: Standing) -> (symbol: String, color: UIColor, title: String, detail: String) {
        switch s {
        case .checking: return ("ellipsis.circle", .kInk3, "Checking the Store", "")
        case .listed: return ("checkmark.seal.fill", .kGreen, "Listed on phones", "People find it in the Store on their phones.")
        case .linkOnly: return ("link.circle.fill", .kAccent, "Link only", "It opens from its link on any phone. It isn't in the Store.")
        case .not(let why):
            let w = why.trimmingCharacters(in: .whitespacesAndNewlines)
            let detail = w.isEmpty ? "It opens from its link on any phone. Krate's publish screen says what it needs to be listed."
                : w.prefix(1).uppercased() + w.dropFirst()
            return ("exclamationmark.circle.fill", .kOrange, "Not on phones yet", detail)
        }
    }
}

/// An app in a list of your apps: its icon, its name, its version and
/// when it was published, and how many versions there are.
final class MyAppCell: UITableViewCell {
    init(_ app: MyApp) {
        super.init(style: .default, reuseIdentifier: nil)
        backgroundColor = .kPanel
        accessoryType = .disclosureIndicator
        let icon = IconView(side: 44)
        icon.show(app.icon)
        let name = label(app.name, .body, .semibold, lines: 1)
        let words = label(app.versionWords, .subheadline, color: .kInk2, lines: 2)
        // How many versions rides on the name's line, so the version line
        // keeps the row's whole width.
        var top: [UIView] = [name]
        if app.versions.count > 1 {
            let count = PaddedLabel()
            count.inset = UIEdgeInsets(top: 2, left: 7, bottom: 2, right: 7)
            count.text = "\(app.versions.count) versions"
            count.font = kFont(.caption1, .medium)
            count.adjustsFontForContentSizeCategory = true
            count.textColor = .kInk2
            count.backgroundColor = .kRaised
            count.layer.cornerRadius = 9
            count.layer.cornerCurve = .continuous
            count.clipsToBounds = true
            count.setContentHuggingPriority(.required, for: .horizontal)
            count.setContentCompressionResistancePriority(.required, for: .horizontal)
            count.accessibilityIdentifier = "mine:count"
            top.append(count)
        }
        name.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        top.append(UIView())
        let text = stack([stack(top, axis: .horizontal, spacing: 8, align: .center), words], spacing: 2)
        let parts: [UIView] = [icon, text]
        let row = stack(parts, axis: .horizontal, spacing: 12, align: .center)
        contentView.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 10),
            row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -10),
            row.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor),
        ])
        separatorInset = UIEdgeInsets(top: 0, left: 76, bottom: 0, right: 0)
        isAccessibilityElement = true
        accessibilityLabel = app.name
        accessibilityValue = app.versionWords + (app.versions.count > 1 ? ", \(app.versions.count) versions" : "")
        accessibilityTraits = .button
        accessibilityHint = "Shows its page. Touch and hold to open or share it."
    }
    required init?(coder: NSCoder) { nil }
    override func setHighlighted(_ on: Bool, animated: Bool) {
        super.setHighlighted(on, animated: animated)
        Motion.held(contentView, on)
    }
}

/// What a touch and hold lifts out of the list: the app, its version and
/// its link, above the menu.
final class MyAppPreview: UIViewController {
    let app: MyApp
    init(_ app: MyApp) {
        self.app = app
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kSurface
        let icon = IconView(side: 64)
        icon.show(app.icon)
        let name = label(app.name, .title3, .semibold, lines: 2)
        let words = label(app.versionWords, .subheadline, color: .kInk2, lines: 2)
        let link = label(app.shortLink, .footnote, color: .kInk3, lines: 1)
        link.lineBreakMode = .byTruncatingMiddle
        let text = stack([name, words, link], spacing: 2)
        text.setCustomSpacing(6, after: words)
        let row = stack([icon, text], axis: .horizontal, spacing: 14, align: .center)
        view.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 18),
            row.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -18),
            row.centerYAnchor.constraint(equalTo: view.centerYAnchor),
        ])
        let w = min(UIScreen.main.bounds.width - 40, 340)
        preferredContentSize = CGSize(width: w, height: row.systemLayoutSizeFitting(CGSize(width: w - 36, height: 0),
                                                                                       withHorizontalFittingPriority: .required,
                                                                                       verticalFittingPriority: .fittingSizeLevel).height + 36)
    }
}

/// Every app you published, with search and a sort.
final class MyAppsVC: FormVC, UISearchResultsUpdating {
    enum Sort { case recent, name }
    var apps: [MyApp] = Mine.last
    var sort = Sort.recent
    var query = ""
    let search = UISearchController(searchResultsController: nil)

    override func viewDidLoad() {
        title = "Your apps"
        super.viewDidLoad()
        navigationItem.largeTitleDisplayMode = .always
        search.searchResultsUpdater = self
        search.obscuresBackgroundDuringPresentation = false
        search.searchBar.placeholder = "Search your apps"
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false
        navigationItem.preferredSearchBarPlacement = .stacked
        definesPresentationContext = true
        paintSort()
        if apps.isEmpty { load() }
    }

    func load() {
        Task {
            apps = (try? await Mine.load()) ?? apps
            Motion.crossfade(tableView) { self.reload() }
        }
    }

    func paintSort() {
        let menu = UIMenu(title: "Sort by", options: .singleSelection, children: [
            UIAction(title: "Recent", image: UIImage(systemName: "clock"), state: sort == .recent ? .on : .off) { [weak self] _ in self?.sorted(.recent) },
            UIAction(title: "Name", image: UIImage(systemName: "textformat"), state: sort == .name ? .on : .off) { [weak self] _ in self?.sorted(.name) },
        ])
        let item = UIBarButtonItem(title: "Sort", image: UIImage(systemName: "arrow.up.arrow.down"), menu: menu)
        item.accessibilityLabel = "Sort, now by \(sort == .recent ? "recent" : "name")"
        navigationItem.rightBarButtonItem = item
    }

    func sorted(_ s: Sort) {
        guard s != sort else { return }
        sort = s
        paintSort()
        Motion.crossfade(tableView) { self.reload() }
    }

    func updateSearchResults(for c: UISearchController) {
        let q = (c.searchBar.text ?? "").trimmingCharacters(in: .whitespaces)
        guard q != query else { return }
        query = q
        reload()
    }

    override func build() -> [FormSection] {
        var list = query.isEmpty ? apps : apps.filter { $0.name.localizedCaseInsensitiveContains(query) }
        if sort == .name { list.sort { $0.name.localizedStandardCompare($1.name) == .orderedAscending } }
        if apps.isEmpty { return [FormSection(rows: [Row(title: "Loading your apps\u{2026}", kind: .info)])] }
        if list.isEmpty {
            return [FormSection(rows: [Row(title: "No apps match \u{201C}\(query)\u{201D}", detail: "Check the spelling, or try another word.", kind: .info, id: "row:mine-none")])]
        }
        let versions = list.reduce(0) { $0 + $1.versions.count }
        let footer = query.isEmpty ? "\(list.count) apps, \(versions) versions. Touch and hold an app to open or share it." : nil
        return [FormSection(footer: footer, rows: list.enumerated().map { i, app in Mine.row(app, id: "mine:\(i)", from: self) })]
    }
}

/// One app you published: open it, share its link, every version, and
/// where it stands in the Store.
final class MyAppVC: FormVC {
    let app: MyApp
    var standing: Mine.Standing
    var allVersions = false
    let status = UILabel()
    let statusIcon = UIImageView()

    init(_ app: MyApp) {
        self.app = app
        standing = Mine.standing(app)
        super.init()
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        title = app.name
        super.viewDidLoad()
        navigationItem.largeTitleDisplayMode = .never
        tableView.tableHeaderView = header()
        paintStanding()
        if standing == .checking {
            Task {
                let s = await Mine.ask(app)
                standing = s
                Motion.crossfade(tableView) { self.paintStanding(); self.reload() }
            }
        }
    }

    func header() -> UIView {
        let icon = IconView(side: 88)
        icon.show(app.icon)
        icon.accessibilityIdentifier = "myapp:icon"
        let name = label(app.name, .title2, .bold, lines: 2)
        name.accessibilityTraits = .header
        name.accessibilityIdentifier = "myapp:name"
        statusIcon.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .footnote, scale: .medium)
        statusIcon.setContentHuggingPriority(.required, for: .horizontal)
        status.font = kFont(.subheadline, .medium)
        status.adjustsFontForContentSizeCategory = true
        status.numberOfLines = 1
        let state = stack([statusIcon, status], axis: .horizontal, spacing: 5, align: .center)
        state.accessibilityIdentifier = "myapp:status"
        let open = openPill(app.name, id: "tap:mine-open") { [weak self] in if let self { Router.run(self.app.info) } }
        let words = stack([name, state, open], spacing: 4, align: .leading)
        words.setCustomSpacing(12, after: state)
        let top = stack([icon, words], axis: .horizontal, spacing: 16, align: .center)
        let share = studioButton("Share", primary: false, image: UIImage(systemName: "square.and.arrow.up"), id: "tap:mine-share") { [weak self] in
            guard let self else { return }
            Mine.share(self.app, from: self, source: self.tableView.tableHeaderView)
        }
        let copy = studioButton("Copy link", primary: false, image: UIImage(systemName: "link"), id: "tap:mine-copy") { [weak self] in
            if let self { Mine.copy(self.app) }
        }
        let buttons = stack([share, copy], axis: .horizontal, spacing: 10)
        buttons.distribution = .fillEqually
        let all = stack([top, buttons], spacing: 20)
        let h = UIView()
        h.addSubview(all)
        all.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            all.topAnchor.constraint(equalTo: h.topAnchor, constant: 8),
            all.bottomAnchor.constraint(equalTo: h.bottomAnchor, constant: -4),
            all.leadingAnchor.constraint(equalTo: h.layoutMarginsGuide.leadingAnchor),
            all.trailingAnchor.constraint(equalTo: h.layoutMarginsGuide.trailingAnchor),
        ])
        return h
    }

    func paintStanding() {
        let w = Mine.words(standing)
        statusIcon.image = UIImage(systemName: w.symbol)
        statusIcon.tintColor = w.color
        status.text = w.title
        status.textColor = standing == .checking ? .kInk3 : .kInk2
    }

    override func build() -> [FormSection] {
        let w = Mine.words(standing)
        var store = [Row(title: w.title, detail: w.detail.isEmpty ? nil : w.detail, icon: tile(w.symbol, w.color), kind: .info, id: "row:mine-standing")]
        if standing == .listed {
            store.append(Row(title: "See it in the Store", icon: tile("square.grid.2x2.fill", .kAccent), id: "row:mine-store") { [weak self] in
                guard let self else { return }
                self.push(StorePageVC(info: self.app.info))
            })
        }
        let many = app.versions.count > 6 && !allVersions
        var versions = (many ? Array(app.versions.prefix(5)) : app.versions).map { v in
            Row(title: "Version \(v.n)", id: "row:mine-v\(v.n)", action: { [weak self] in self?.open(v) },
                cell: CellBox { [weak self] in VersionCell(v, open: { self?.open(v) }) },
                menu: MenuBox { [weak self] in
                    UIContextMenuConfiguration(actionProvider: { _ in
                        UIMenu(children: [
                            UIAction(title: "Open version \(v.n)", image: UIImage(systemName: "play.fill")) { _ in self?.open(v) },
                            UIAction(title: "Copy this version's link", image: UIImage(systemName: "link")) { _ in
                                if let self { Mine.copy(self.app, link: "\(Settings.hub)/a/\(v.hash)") }
                            },
                        ])
                    })
                })
        }
        if many {
            versions.append(Row(title: "Show all \(app.versions.count) versions", kind: .button, id: "row:mine-allv") { [weak self] in
                self?.allVersions = true
                self?.reload(section: 1, animation: .fade)
            })
        }
        let link = Row(title: app.shortLink, icon: tile("link", .systemGray), id: "row:mine-link", action: { [weak self] in
            if let self { Mine.copy(self.app) }
        }, cell: CellBox { [weak self] in
            let c = UITableViewCell(style: .default, reuseIdentifier: nil)
            var k = UIListContentConfiguration.cell()
            k.text = self?.app.shortLink
            k.textProperties.font = kFont(.subheadline)
            k.textProperties.color = .kInk2
            k.textProperties.numberOfLines = 1
            k.textProperties.lineBreakMode = .byTruncatingMiddle
            k.image = tile("link", .systemGray)
            c.contentConfiguration = k
            c.backgroundColor = .kPanel
            let copy = UIImageView(image: UIImage(systemName: "doc.on.doc"))
            copy.tintColor = .kAccent
            c.accessoryView = copy
            c.accessibilityLabel = "Copy link"
            c.accessibilityValue = self?.app.shortLink
            c.accessibilityTraits = .button
            return c
        })
        let linkWords = app.line.isEmpty ? "Tap to copy. This link opens version \(app.current.n)."
            : "Tap to copy. This link always opens the newest version, so people you sent it to get every update."
        return [
            FormSection(header: "Store", rows: store),
            FormSection(header: "Versions", rows: versions),
            FormSection(header: "Link", footer: linkWords, rows: [link]),
        ]
    }

    func open(_ v: MyVersion) {
        var info = app.info
        info.hash = v.hash
        info.url = "\(Settings.hub)/a/\(v.hash)"
        Router.run(info)
    }
}

/// A version in an app's list: its number, when, its size, Current on the
/// one its link opens, and Open.
final class VersionCell: UITableViewCell {
    init(_ v: MyVersion, open: @escaping () -> Void) {
        super.init(style: .default, reuseIdentifier: nil)
        backgroundColor = .kPanel
        let title = label("Version \(v.n)", .body, .medium, lines: 1)
        var parts: [UIView] = [title]
        if v.current {
            let now = PaddedLabel()
            now.inset = UIEdgeInsets(top: 2, left: 7, bottom: 2, right: 7)
            now.text = "Current"
            now.font = kFont(.caption1, .semibold)
            now.adjustsFontForContentSizeCategory = true
            now.textColor = .kAccent
            now.backgroundColor = .kAccentSoft
            now.layer.cornerRadius = 9
            now.layer.cornerCurve = .continuous
            now.clipsToBounds = true
            parts.append(now)
        }
        let line = stack(parts, axis: .horizontal, spacing: 8, align: .center)
        let size = v.size > 0 ? " \u{00B7} \(bytesWords(v.size))" : ""
        let when = label("Published \(Mine.day(v.published))\(size)", .subheadline, color: .kInk2, lines: 2)
        let text = stack([line, when], spacing: 2, align: .leading)
        let pill = openPill("version \(v.n)", id: "tap:version-open") { open() }
        let row = stack([text, pill], axis: .horizontal, spacing: 12, align: .center)
        contentView.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 10),
            row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -10),
            row.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor),
        ])
        accessibilityElements = [text, pill]
        text.isAccessibilityElement = true
        text.accessibilityLabel = "Version \(v.n)\(v.current ? ", current" : "")"
        text.accessibilityValue = when.text
    }
    required init?(coder: NSCoder) { nil }
    override func setHighlighted(_ on: Bool, animated: Bool) {
        super.setHighlighted(on, animated: animated)
        Motion.held(contentView, on)
    }
}

/// Profile: the person's picture and name, what the account knows, and
/// every way it can be signed in to.
final class ProfileVC: FormVC {
    var ways: [[String: Any]]?
    var waysProblem = false

    override func viewDidLoad() {
        title = "Profile"
        super.viewDidLoad()
        let who = Who.now
        let avatar = avatarView(who, side: 88)
        avatar.accessibilityIdentifier = "profile:avatar"
        let n = label(who.name, .title2, .bold, align: .center)
        n.accessibilityIdentifier = "profile:name"
        n.accessibilityTraits = .header
        var views: [UIView] = [avatar, n]
        if let e = who.email ?? who.handle.map({ "@\($0)" }) { views.append(label(e, .subheadline, color: .secondaryLabel, align: .center)) }
        let s = stack(views, spacing: 4, align: .center)
        s.setCustomSpacing(16, after: avatar)
        let h = UIView()
        h.addSubview(s)
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: h.topAnchor, constant: 8), s.bottomAnchor.constraint(equalTo: h.bottomAnchor, constant: -8),
            s.leadingAnchor.constraint(equalTo: h.layoutMarginsGuide.leadingAnchor), s.trailingAnchor.constraint(equalTo: h.layoutMarginsGuide.trailingAnchor),
        ])
        tableView.tableHeaderView = h
        load()
    }

    func load() {
        Task {
            do {
                let (_, o) = try await Hub.json("/me/sign-ins", signed: true)
                ways = o["ways"] as? [[String: Any]] ?? []
                waysProblem = false
            } catch { waysProblem = true }
            reload()
        }
    }

    override func build() -> [FormSection] {
        let who = Who.now
        var facts = [Row(title: "Name", value: who.name, kind: .info, id: "row:name")]
        if let h = who.handle { facts.append(Row(title: "Username", value: "@\(h)", kind: .info, id: "row:handle")) }
        if let e = who.email { facts.append(Row(title: "Email", value: e, kind: .info, id: "row:email")) }
        let words = ["github": "GitHub", "google": "Google", "apple": "Apple", "email": "Email"]
        let icons: [String: UIImage] = [
            "github": tile(image: UIImage(named: "GitHubMark"), .pair(UIColor(hex: 0x24292f), UIColor(hex: 0x3a3f45)), inner: 17),
            "google": tile("g.circle.fill", .systemRed),
            "apple": tile("apple.logo", .pair(.black, UIColor(hex: 0x3a3a3c))),
            "email": tile("envelope.fill", .systemBlue),
        ]
        var rows: [Row]
        if waysProblem {
            rows = [Row(title: "These didn't load", detail: "Tap to try again", kind: .button) { [weak self] in self?.load() }]
        } else if let ways {
            rows = ways.map { w in
                let kind = w["kind"] as? String ?? ""
                let label = (w["label"] as? String).flatMap { $0.isEmpty ? nil : $0 }
                return Row(title: words[kind] ?? kind.capitalized, value: label, icon: icons[kind], kind: .info, id: "row:way-\(kind)")
            }
        } else {
            rows = [Row(title: "Loading\u{2026}", kind: .info)]
        }
        var out = [
            FormSection(header: "Account", rows: facts),
            FormSection(header: "Ways to sign in", footer: "Any of these opens this same account, on this iPhone, the web and Studio.", rows: rows + [
                Row(title: "Add or remove a way", icon: tile("person.badge.key.fill", .systemIndigo), kind: .link, id: "row:manage") {
                    openWeb("https://krate.tech/account/")
                },
            ]),
        ]
        let at = Settings.d.double(forKey: "signedInAt")
        if at > 0 {
            out.append(FormSection(rows: [Row(title: "Signed in on this iPhone", value: Date(timeIntervalSince1970: at).formatted(date: .abbreviated, time: .omitted),
                                              kind: .info, id: "row:since")]))
        }
        return out
    }
}

/// Report a problem: what it's about, what happened, and (signed out) an
/// address to answer. It lands in Krate's support desk (/support/new),
/// the same as the contact page, and the answer comes by email.
final class ProblemNav: UINavigationController {
    init() {
        super.init(rootViewController: ProblemVC())
        modalPresentationStyle = .pageSheet
        sheetPresentationController?.detents = [.large()]
        sheetPresentationController?.prefersGrabberVisible = true
    }
    required init?(coder: NSCoder) { nil }
}

/// A grouped cell holding one view (a field, a text area) on the margins.
@MainActor func holderCell(_ v: UIView, height: CGFloat? = nil) -> UITableViewCell {
    let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
    cell.backgroundColor = .kPanel
    cell.selectionStyle = .none
    cell.contentView.addSubview(v)
    v.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([
        v.topAnchor.constraint(equalTo: cell.contentView.topAnchor, constant: 4),
        v.bottomAnchor.constraint(equalTo: cell.contentView.bottomAnchor, constant: -4),
        v.leadingAnchor.constraint(equalTo: cell.contentView.layoutMarginsGuide.leadingAnchor),
        v.trailingAnchor.constraint(equalTo: cell.contentView.layoutMarginsGuide.trailingAnchor),
    ])
    if let height { v.heightAnchor.constraint(greaterThanOrEqualToConstant: height).isActive = true }
    return cell
}

final class ProblemVC: FormVC, UITextViewDelegate {
    let kinds = ["Something doesn't work", "Signing in", "An app on Krate", "Something else"]
    var kind = 0
    let words = UITextView()
    let hint = label("What happened, and what you expected", .body, color: .placeholderText)
    let email = UITextField()
    var send: UIBarButtonItem!

    override func viewDidLoad() {
        title = "Report a problem"
        super.viewDidLoad()
        navigationItem.leftBarButtonItem = UIBarButtonItem(systemItem: .cancel, primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) })
        send = UIBarButtonItem(title: "Send", primaryAction: UIAction { [weak self] _ in self?.submit() })
        send.style = .done
        send.isEnabled = false
        navigationItem.rightBarButtonItem = send
        words.font = kFont(.body)
        words.adjustsFontForContentSizeCategory = true
        words.backgroundColor = .clear
        words.textColor = .label
        words.textContainerInset = UIEdgeInsets(top: 8, left: 0, bottom: 8, right: 0)
        words.textContainer.lineFragmentPadding = 0
        words.isScrollEnabled = false
        words.delegate = self
        words.accessibilityLabel = "What happened"
        words.accessibilityIdentifier = "problem:words"
        words.addSubview(hint)
        hint.translatesAutoresizingMaskIntoConstraints = false
        hint.isAccessibilityElement = false
        NSLayoutConstraint.activate([hint.topAnchor.constraint(equalTo: words.topAnchor, constant: 8),
                                     hint.leadingAnchor.constraint(equalTo: words.leadingAnchor),
                                     hint.widthAnchor.constraint(equalTo: words.widthAnchor)])
        email.placeholder = "Your email"
        email.font = kFont(.body)
        email.adjustsFontForContentSizeCategory = true
        email.keyboardType = .emailAddress
        email.textContentType = .emailAddress
        email.autocapitalizationType = .none
        email.autocorrectionType = .no
        email.accessibilityIdentifier = "problem:email"
        email.addAction(UIAction { [weak self] _ in self?.check() }, for: .editingChanged)
        tableView.keyboardDismissMode = .interactive
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if Shots.screen != "problem" { words.becomeFirstResponder() }
    }

    func textViewDidChange(_ t: UITextView) {
        hint.isHidden = !t.text.isEmpty
        check()
        // The text area grows with what is typed.
        UIView.performWithoutAnimation { tableView.performBatchUpdates(nil) }
    }

    func check() {
        let said = !words.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let reach = Account.shared.signedIn || (email.text ?? "").range(of: #"^[^@\s]+@[^@\s]+\.[^@\s]{2,}$"#, options: .regularExpression) != nil
        send.isEnabled = said && reach
    }

    override func build() -> [FormSection] {
        var out = [
            FormSection(header: "What's it about?", rows: kinds.enumerated().map { i, k in
                Row(title: k, kind: .check(kind == i), id: "row:kind-\(i)") { [weak self] in
                    self?.kind = i
                    self?.reload(section: 0)
                }
            }),
            FormSection(header: "What happened", footer: "Krate adds this iPhone's model, its iOS version and Krate's version, to help find the problem.",
                        rows: [Row(title: "", id: "row:words", cell: CellBox { [unowned self] in holderCell(self.words, height: 132) })]),
        ]
        if !Account.shared.signedIn {
            out.append(FormSection(header: "Where to answer", footer: "Krate writes back to this address.",
                                   rows: [Row(title: "", id: "row:email", cell: CellBox { [unowned self] in holderCell(self.email, height: 44) })]))
        }
        return out
    }

    func submit() {
        view.endEditing(true)
        send.isEnabled = false
        let spin = UIActivityIndicatorView(style: .medium)
        spin.startAnimating()
        navigationItem.rightBarButtonItem = UIBarButtonItem(customView: spin)
        let v = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let device = "\(UIDevice.current.model), iOS \(UIDevice.current.systemVersion), Krate \(v)"
        var body: [String: Any] = ["subject": "iPhone: \(kinds[kind])", "text": "\(words.text.trimmingCharacters(in: .whitespacesAndNewlines))\n\n-- \(device)"]
        if !Account.shared.signedIn { body["email"] = (email.text ?? "").trimmingCharacters(in: .whitespaces) }
        Task {
            do {
                _ = try await Hub.json("/support/new", method: "POST", body: body, signed: true)
                thanks()
            } catch {
                navigationItem.rightBarButtonItem = send
                check()
                var words = "Nothing was sent. Try again in a moment."
                if case HubError.offline = error { words = "Nothing was sent. Check Wi-Fi or mobile data, then try again." }
                if case HubError.status(_, let o) = error, let m = o["message"] as? String { words = m }
                Router.say("Your report didn't send", words)
            }
        }
    }

    func thanks() {
        let cover = UIView()
        cover.backgroundColor = .kBg
        let mark = doneMark(side: 64)
        let t = label("Thanks, it's sent", .title2, .bold, align: .center)
        t.accessibilityTraits = .header
        let w = label("Krate reads every report and writes back by email.", .subheadline, color: .secondaryLabel, align: .center)
        let s = stack([mark, t, w], spacing: 4, align: .center)
        s.setCustomSpacing(16, after: mark)
        cover.addSubview(s)
        let host: UIView = navigationController?.view ?? view
        host.addSubview(cover)
        cover.frame = host.bounds
        cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.centerXAnchor.constraint(equalTo: cover.centerXAnchor), s.centerYAnchor.constraint(equalTo: cover.centerYAnchor),
            s.widthAnchor.constraint(lessThanOrEqualTo: cover.widthAnchor, constant: -40),
        ])
        Motion.lgIn(t, delay: 0.25)
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        UIAccessibility.post(notification: .screenChanged, argument: t)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.6) { [weak self] in self?.dismiss(animated: true) }
    }
}

extension UIScrollView {
    /// Keeps the field being typed in, and the button under it, above the
    /// keyboard: the scroll view shrinks with the keyboard but does not move
    /// to the field by itself.
    func followsKeyboard() {
        NotificationCenter.default.addObserver(forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main) { [weak self] note in
            let end = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue ?? .zero
            MainActor.assumeIsolated { self?.keyboard(at: end) }
        }
        NotificationCenter.default.addObserver(forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.keyboard(at: .zero) }
        }
        NotificationCenter.default.addObserver(forName: UIResponder.keyboardDidShowNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.revealTyping() }
        }
    }

    /// The part of this scroll view the keyboard covers becomes space to
    /// scroll into, past what the safe area already keeps clear.
    func keyboard(at screenFrame: CGRect) {
        guard let w = window else { return }
        let mine = convert(bounds, to: w)
        let covered = screenFrame == .zero ? 0 : max(0, mine.maxY - w.convert(screenFrame, from: nil).minY)
        let extra = max(0, covered - safeAreaInsets.bottom)
        contentInset.bottom = extra
        verticalScrollIndicatorInsets.bottom = extra
    }

    func revealTyping() {
        guard window != nil, let f = typingView(in: self) else { return }
        // By offset: content pinned to the frame's width has a content
        // width of 0, and scrollRectToVisible clips its target to nothing.
        let r = f.convert(f.bounds, to: self)
        let want = r.maxY + 76 + 12 - (bounds.height - adjustedContentInset.bottom)
        let most = max(-adjustedContentInset.top, contentSize.height + adjustedContentInset.bottom - bounds.height)
        let y = min(most, want)
        if y > contentOffset.y { setContentOffset(CGPoint(x: contentOffset.x, y: y), animated: true) }
    }
}

func typingView(in v: UIView) -> UIView? {
    if v.isFirstResponder { return v }
    for s in v.subviews { if let f = typingView(in: s) { return f } }
    return nil
}

/// Delete the account, inside the app (guideline 5.1.1(v)): what goes and
/// what stays, a choice for the apps, the phrase typed, then the hub's
/// own deletion (cloud/worker/src/account-delete.js, GET and POST
/// /me/delete).
final class DeleteAccountVC: FormVC, UITextFieldDelegate {
    var preview: [String: Any]?
    var failed: (String, String)?
    var removeApps = true
    var deleting = false
    let field = UITextField()
    var phrase = "delete my account"

    override func viewDidLoad() {
        title = "Delete account"
        super.viewDidLoad()
        tableView.keyboardDismissMode = .interactive
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.returnKeyType = .done
        field.delegate = self
        field.font = kFont(.body)
        field.adjustsFontForContentSizeCategory = true
        field.textColor = .label
        field.accessibilityIdentifier = "delete:field"
        field.addAction(UIAction { [weak self] _ in self?.typed() }, for: .editingChanged)
        NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { if Account.shared.signedIn { self?.load() } }
        }
        load()
    }

    func load() {
        preview = nil
        failed = nil
        reload()
        Task {
            do {
                let (_, o) = try await Hub.json("/me/delete", signed: true)
                preview = o
                phrase = o["confirm_phrase"] as? String ?? phrase
                header()
            } catch HubError.offline {
                failed = ("Krate can't reach the internet", "Check Wi-Fi or mobile data, then try again.")
            } catch HubError.status(401, _) {
                Account.shared.forget()
                navigationController?.popViewController(animated: true)
                return
            } catch {
                failed = ("This page didn't load", "Try again in a moment.")
            }
            reload()
        }
    }

    /// A red disc with a bin, the headline, and the one plain warning.
    func header() {
        let disc = UIView()
        disc.backgroundColor = UIColor.kDanger.withAlphaComponent(0.14)
        disc.layer.cornerRadius = 32
        let g = UIImageView(image: UIImage(systemName: "trash.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 26, weight: .semibold)))
        g.tintColor = .kDanger
        disc.addSubview(g)
        for v in [disc, g] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            disc.widthAnchor.constraint(equalToConstant: 64), disc.heightAnchor.constraint(equalToConstant: 64),
            g.centerXAnchor.constraint(equalTo: disc.centerXAnchor), g.centerYAnchor.constraint(equalTo: disc.centerYAnchor),
        ])
        disc.isAccessibilityElement = false
        let t = label("Delete your Krate account", .title2, .bold, align: .center)
        t.accessibilityTraits = .header
        t.accessibilityIdentifier = "delete:title"
        let w = label("This deletes your account for good. It can't be undone.", .subheadline, color: .secondaryLabel, align: .center)
        let s = stack([disc, t, w], spacing: 4, align: .center)
        s.setCustomSpacing(16, after: disc)
        let h = UIView()
        h.addSubview(s)
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: h.topAnchor, constant: 8), s.bottomAnchor.constraint(equalTo: h.bottomAnchor, constant: -8),
            s.leadingAnchor.constraint(equalTo: h.layoutMarginsGuide.leadingAnchor), s.trailingAnchor.constraint(equalTo: h.layoutMarginsGuide.trailingAnchor),
        ])
        tableView.tableHeaderView = h
        view.setNeedsLayout()
    }

    var fresh: Bool { (preview?["fresh"] as? Bool) ?? false }
    /// JSON null arrives as NSNull, not nil: only a real answer blocks.
    var blocked: [String: Any]? { preview?["blocked"] as? [String: Any] }
    var typedRight: Bool { (field.text ?? "").trimmingCharacters(in: .whitespaces).lowercased() == phrase }

    override func build() -> [FormSection] {
        if let (t, w) = failed {
            return [FormSection(rows: [
                Row(title: t, detail: w, kind: .info),
                Row(title: "Try again", kind: .button, id: "row:retry") { [weak self] in self?.load() },
            ])]
        }
        guard let p = preview else {
            return [FormSection(rows: [Row(title: "Loading what's in your account\u{2026}", kind: .info, id: "row:loading")])]
        }
        let gone = tile("xmark", .kDanger)
        let kept = tile("checkmark", .systemGray)
        var out: [FormSection] = []
        if !fresh {
            out.append(FormSection(header: "Sign in again first", footer: "For your safety, Krate asks you to sign in again before deleting. It only takes a moment.", rows: [
                Row(title: "Sign in again", icon: tile("person.crop.circle.badge.checkmark", .kAccent), kind: .button, id: "row:again") { [weak self] in
                    presentSignIn(from: self, again: true)
                },
            ]))
        }
        out.append(FormSection(header: "What's deleted", rows: (p["deletes"] as? [String] ?? []).map { Row(title: $0, icon: gone, kind: .info) }))
        if let stays = p["stays"] as? [String], !stays.isEmpty {
            out.append(FormSection(header: "What stays", rows: stays.map { Row(title: $0, icon: kept, kind: .info) }))
        }
        let apps = p["apps"] as? [[String: Any]] ?? []
        if !apps.isEmpty {
            out.append(FormSection(header: "Your \(apps.count == 1 ? "app" : "\(apps.count) apps")",
                                   footer: removeApps ? "Their links stop working, and they're taken off Krate."
                                       : (p["keep_apps_means"] as? String ?? "They stay at their links, with your name on them."),
                                   rows: [
                                       Row(title: "Remove them", kind: .check(removeApps), id: "row:apps-remove") { [weak self] in self?.choose(true) },
                                       Row(title: "Keep them at their links", kind: .check(!removeApps), id: "row:apps-keep") { [weak self] in self?.choose(false) },
                                   ]))
        }
        var notes: [Row] = []
        if let b = blocked { notes.append(Row(title: b["message"] as? String ?? "An organisation you own needs another owner first.", kind: .danger)) }
        if let sub = p["subscription"] as? [String: Any], let m = sub["message"] as? String { notes.append(Row(title: m, kind: .info)) }
        if !notes.isEmpty { out.append(FormSection(rows: notes)) }
        field.placeholder = phrase
        field.accessibilityLabel = "Type \(phrase) to confirm"
        field.isEnabled = fresh && !deleting
        out.append(FormSection(header: "To confirm, type \u{201C}\(phrase)\u{201D}",
                               rows: [Row(title: "", id: "row:phrase", cell: CellBox { [unowned self] in holderCell(self.field, height: 44) })]))
        out.append(FormSection(rows: [Row(title: deleting ? "Deleting\u{2026}" : "Delete my account", kind: .danger, centered: true, id: "tap:delete",
                                          enabled: fresh && typedRight && blocked == nil && !deleting) { [weak self] in self?.delete() }]))
        return out
    }

    func choose(_ remove: Bool) {
        removeApps = remove
        if let i = sections.firstIndex(where: { $0.header?.hasPrefix("Your ") == true }) { reload(section: i) }
    }

    func typed() {
        reload(section: sections.count - 1)
    }

    func textFieldShouldReturn(_ f: UITextField) -> Bool {
        f.resignFirstResponder()
        return true
    }

    func delete(resume: String? = nil) {
        deleting = true
        field.resignFirstResponder()
        reload()
        Task {
            var body: [String: Any] = ["confirm": phrase, "apps": removeApps ? "remove" : "keep"]
            if let resume { body = ["resume": resume] }
            do {
                let (code, o) = try await Hub.json("/me/delete", method: "POST", body: body, signed: true)
                if code == 202, let key = o["resume"] as? String { return delete(resume: key) }
                print("delete: done")
                Account.shared.forget()
                navigationController?.popToRootViewController(animated: true)
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                Router.say("Your account is deleted", (o["github_note"] as? String) ?? "Everything listed is gone. Apps still open on this iPhone without an account.")
            } catch HubError.status(403, _) {
                deleting = false
                reload()
                presentSignIn(from: self, again: true)
            } catch HubError.status(_, let o) {
                deleting = false
                reload()
                if let key = o["resume"] as? String {
                    Router.say("Deleting stopped part of the way", o["message"] as? String ?? "Tap Delete again to finish.", actions: [
                        UIAlertAction(title: "Finish deleting", style: .destructive) { _ in self.delete(resume: key) },
                        UIAlertAction(title: "Cancel", style: .cancel),
                    ])
                } else {
                    Router.say("Your account wasn't deleted", o["message"] as? String ?? "Try again in a moment.")
                }
            } catch {
                deleting = false
                reload()
                Router.say("Krate can't reach the internet", "Nothing was deleted. Check Wi-Fi or mobile data, then try again.")
            }
        }
    }
}

// MARK: - Motion

/// Krate Studio's motion, rebuilt natively with the same curves and timings
/// as its CSS keyframes (studio/ui/redesign.css and style.css), so the
/// phone feels like the same product. Each function names the keyframe it
/// plays. Reduce Motion puts everything straight in place.
@MainActor enum Motion {
    static var off: Bool { UIAccessibility.isReduceMotionEnabled }
    static func curve(_ a: CGFloat, _ b: CGFloat, _ c: CGFloat, _ d: CGFloat) -> UICubicTimingParameters {
        UICubicTimingParameters(controlPoint1: CGPoint(x: a, y: b), controlPoint2: CGPoint(x: c, y: d))
    }
    /// --ease: cubic-bezier(.22, 1, .36, 1)
    static var ease: UICubicTimingParameters { curve(0.22, 1, 0.36, 1) }
    /// --spring: cubic-bezier(.34, 1.56, .64, 1), the overshoot.
    static var spring: UICubicTimingParameters { curve(0.34, 1.56, 0.64, 1) }
    /// The first run's rise (obUp, fanIn): cubic-bezier(.2, .9, .3, 1)
    static var rise: UICubicTimingParameters { curve(0.2, 0.9, 0.3, 1) }

    /// Plays a keyframe: `from` sets its first state, then the view runs to
    /// `to` (in place and fully shown, unless told otherwise).
    static func play(_ v: UIView, _ seconds: TimeInterval, _ timing: UICubicTimingParameters, delay: TimeInterval = 0,
                     from: (UIView) -> Void, to: @escaping (UIView) -> Void = { $0.alpha = 1; $0.transform = .identity }) {
        if off { to(v); return }
        from(v)
        let a = UIViewPropertyAnimator(duration: seconds, timingParameters: timing)
        a.addAnimations { to(v) }
        a.startAnimation(afterDelay: delay)
    }
    static func moved(_ x: CGFloat, _ y: CGFloat, _ s: CGFloat = 1) -> CGAffineTransform {
        CGAffineTransform(translationX: x, y: y).scaledBy(x: s, y: s)
    }
    /// obUp: rises 14 points into place, 0.6 s.
    static func obUp(_ v: UIView, delay: TimeInterval) {
        play(v, 0.6, rise, delay: delay) { $0.alpha = 0; $0.transform = moved(0, 14) }
    }
    /// krObIn and krObBack: a step slides 40 points in from its side, 0.8 s.
    static func obIn(_ v: UIView, back: Bool) {
        play(v, 0.8, ease) { $0.alpha = 0; $0.transform = moved(back ? -40 : 40, 0) }
    }
    /// krSheetIn: a sheet settles up 10 points from 98%, 0.4 s.
    static func sheetIn(_ v: UIView, delay: TimeInterval = 0, seconds: TimeInterval = 0.4) {
        play(v, seconds, ease, delay: delay) { $0.alpha = 0; $0.transform = moved(0, 10, 0.98) }
    }
    /// krRowIn: a row drops 6 points into place, 0.6 s.
    static func rowIn(_ v: UIView, delay: TimeInterval = 0) {
        play(v, 0.6, ease, delay: delay) { $0.alpha = 0; $0.transform = moved(0, -6) }
    }
    /// krPopIn2: a menu springs open from 96%, 0.4 s.
    static func popIn(_ v: UIView, delay: TimeInterval = 0) {
        play(v, 0.4, spring, delay: delay) { $0.alpha = 0; $0.transform = moved(0, -4, 0.96) }
    }
    /// krAsk: a tick springs up from 30%, 0.5 s.
    static func ask(_ v: UIView, delay: TimeInterval = 0) {
        play(v, 0.5, spring, delay: delay) { $0.alpha = 0; $0.transform = CGAffineTransform(scaleX: 0.3, y: 0.3) }
    }
    /// krLgPop: a done mark springs up from 60%, 0.6 s.
    static func pop(_ v: UIView, delay: TimeInterval = 0, seconds: TimeInterval = 0.6) {
        play(v, seconds, spring, delay: delay) { $0.alpha = 0; $0.transform = CGAffineTransform(scaleX: 0.6, y: 0.6) }
    }
    /// krBootIn: the mark arrives 14 points low at 86%, 1 s on the spring.
    static func bootIn(_ v: UIView, delay: TimeInterval = 0) {
        play(v, 1, spring, delay: delay) { $0.alpha = 0; $0.transform = moved(0, 14, 0.86) }
    }
    /// krLgIn: text eases up 6 points, 0.5 s.
    static func lgIn(_ v: UIView, delay: TimeInterval = 0) {
        play(v, 0.5, ease, delay: delay) { $0.alpha = 0; $0.transform = moved(0, 6) }
    }
    /// krReadyIn then krReadyOut: a pill springs in, waits, eases away.
    static func ready(_ v: UIView, delay: TimeInterval = 0, stay: TimeInterval = 2.5, done: (() -> Void)? = nil) {
        if off {
            v.alpha = 1
            DispatchQueue.main.asyncAfter(deadline: .now() + delay + stay) { v.alpha = 0; done?() }
            return
        }
        play(v, 0.6, spring, delay: delay) { $0.alpha = 0; $0.transform = moved(0, -6, 0.9) }
        let out = UIViewPropertyAnimator(duration: 0.5, timingParameters: ease)
        out.addAnimations { v.alpha = 0; v.transform = moved(0, -4) }
        out.addCompletion { _ in done?() }
        out.startAnimation(afterDelay: delay + 0.6 + stay)
    }
    /// krLgShake: a wrong answer, side to side, 0.4 s.
    static func shake(_ v: UIView) {
        guard !off else { return }
        let k = CAKeyframeAnimation(keyPath: "transform.translation.x")
        k.values = [0, -4, 3, -2, 0]
        k.keyTimes = [0, 0.2, 0.45, 0.7, 1]
        k.duration = 0.4
        k.isAdditive = true
        v.layer.add(k, forKey: "shake")
    }
    /// krFanDrift: once landed, a slow 6 point breath, 7 s each way.
    static func drift(_ v: UIView, delay: TimeInterval) {
        guard !off else { return }
        let d = CABasicAnimation(keyPath: "transform.translation.y")
        d.isAdditive = true
        d.fromValue = 0
        d.toValue = -6
        d.duration = 7
        d.autoreverses = true
        d.repeatCount = .infinity
        d.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        d.beginTime = CACurrentMediaTime() + delay
        v.layer.add(d, forKey: "drift")
    }
    /// krLgTick: a check mark drawn in, 0.4 s, inside a view of any size.
    static func tick(in v: UIView, color: UIColor = .white, width: CGFloat = 2.4, delay: TimeInterval = 0) {
        let s = v.bounds.width
        let path = UIBezierPath()
        path.move(to: CGPoint(x: s * 0.28, y: s * 0.52))
        path.addLine(to: CGPoint(x: s * 0.44, y: s * 0.68))
        path.addLine(to: CGPoint(x: s * 0.73, y: s * 0.36))
        let l = CAShapeLayer()
        l.path = path.cgPath
        l.fillColor = nil
        l.strokeColor = color.cgColor
        l.lineWidth = width
        l.lineCap = .round
        l.lineJoin = .round
        v.layer.addSublayer(l)
        guard !off else { return }
        l.strokeEnd = 0
        let a = CABasicAnimation(keyPath: "strokeEnd")
        a.fromValue = 0
        a.toValue = 1
        a.duration = 0.4
        a.beginTime = CACurrentMediaTime() + delay
        a.fillMode = .forwards
        a.isRemovedOnCompletion = false
        a.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1, 0.36, 1)
        l.add(a, forKey: "tick")
    }
}

/// krLgPop with krLgTick: the green disc that says something is done
/// (signed in, a report sent).
@MainActor func doneMark(side: CGFloat = 56, delay: TimeInterval = 0) -> UIView {
    let disc = UIView()
    disc.backgroundColor = .kGreen
    disc.layer.cornerRadius = side / 2
    disc.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([disc.widthAnchor.constraint(equalToConstant: side), disc.heightAnchor.constraint(equalToConstant: side)])
    disc.frame = CGRect(x: 0, y: 0, width: side, height: side)
    Motion.pop(disc, delay: delay)
    Motion.tick(in: disc, width: side / 18, delay: delay + 0.25)
    return disc
}

/// krBootLine: Studio's loading line, a band of the accent passing along a
/// 2 point line, 1.1 s on --io, for as long as something loads.
final class BootLine: UIView {
    let band = CAGradientLayer()
    override init(frame: CGRect) {
        super.init(frame: frame)
        layer.cornerRadius = 1
        clipsToBounds = true
        alpha = 0.6
        band.startPoint = CGPoint(x: 0, y: 0.5)
        band.endPoint = CGPoint(x: 1, y: 0.5)
        layer.addSublayer(band)
    }
    required init?(coder: NSCoder) { nil }
    override func layoutSubviews() {
        super.layoutSubviews()
        band.colors = [UIColor.clear.cgColor, UIColor.kAccent.resolvedColor(with: traitCollection).cgColor, UIColor.clear.cgColor]
        band.frame = CGRect(x: 0, y: 0, width: bounds.width, height: bounds.height)
        if Motion.off { band.colors = [UIColor.kAccent.cgColor, UIColor.kAccent.cgColor]; return }
        guard band.animation(forKey: "line") == nil, bounds.width > 0 else { return }
        let a = CABasicAnimation(keyPath: "position.x")
        a.fromValue = -bounds.width / 2
        a.toValue = bounds.width * 1.5
        a.duration = 1.1
        a.repeatCount = .infinity
        a.timingFunction = CAMediaTimingFunction(controlPoints: 0.65, 0, 0.35, 1)
        band.add(a, forKey: "line")
    }
    override func didMoveToWindow() {
        super.didMoveToWindow()
        band.removeAnimation(forKey: "line")
        setNeedsLayout()
    }
}

/// krShim: a placeholder line or card that a band of light passes over
/// while it loads.
final class Shimmer: UIView {
    let band = CAGradientLayer()
    init(radius: CGFloat = 12) {
        super.init(frame: .zero)
        backgroundColor = .kRaised
        layer.cornerRadius = radius
        layer.cornerCurve = .continuous
        clipsToBounds = true
        band.startPoint = CGPoint(x: 0, y: 0.5)
        band.endPoint = CGPoint(x: 1, y: 0.5)
        layer.addSublayer(band)
        isAccessibilityElement = false
    }
    required init?(coder: NSCoder) { nil }
    override func layoutSubviews() {
        super.layoutSubviews()
        let w = max(bounds.width * 0.6, 120)
        band.frame = CGRect(x: -w, y: 0, width: w, height: bounds.height)
        let glow = traitCollection.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.08) : UIColor(white: 1, alpha: 0.7)
        band.colors = [UIColor.clear.cgColor, glow.cgColor, UIColor.clear.cgColor]
        guard !Motion.off, band.animation(forKey: "shim") == nil else { return }
        let a = CABasicAnimation(keyPath: "position.x")
        a.fromValue = -w / 2
        a.toValue = bounds.width + w / 2
        a.duration = 1.5
        a.repeatCount = .infinity
        a.timingFunction = CAMediaTimingFunction(controlPoints: 0.65, 0, 0.35, 1)
        band.add(a, forKey: "shim")
    }
}

// MARK: - First run

// The first run is Studio's welcome card: Onboarding.swift (OnboardingVC).

// MARK: - The app

/// How long a tap takes to answer, printed to the console so speed is
/// measured, not felt: "timing: page 41 ms to first draw, 380 ms shown".
@MainActor enum Timing {
    static var asked: (String, CFTimeInterval)?
    static func tap(_ what: String) { asked = (what, CACurrentMediaTime()) }
    static func drawn(_ what: String) {
        guard let (w, t) = asked, w == what else { return }
        print("timing: \(what) \(Int((CACurrentMediaTime() - t) * 1000)) ms to first draw")
    }
    static func shown(_ what: String) {
        guard let (w, t) = asked, w == what else { return }
        print("timing: \(what) \(Int((CACurrentMediaTime() - t) * 1000)) ms shown")
        asked = nil
    }
}

final class TabTimer: NSObject, UITabBarControllerDelegate {
    var last = 0
    func tabBarController(_ t: UITabBarController, shouldSelect vc: UIViewController) -> Bool {
        Timing.tap("tab")
        return true
    }
    func tabBarController(_ t: UITabBarController, didSelect vc: UIViewController) {
        if t.selectedIndex != last { Motion.tab(t) }
        last = t.selectedIndex
        DispatchQueue.main.async { MainActor.assumeIsolated { Timing.drawn("tab"); Timing.shown("tab") } }
    }
}
@MainActor let tabTimer = TabTimer()

@MainActor func makeTabs() -> UITabBarController {
    let tabs = PortraitTabs()
    let pages: [(UIViewController, String, String)] = [
        (HomeVC(), "Home", "house"),
        (StoreVC(), "Store", "square.grid.2x2"),
        (LibraryVC(style: .insetGrouped), "Library", "square.stack"),
        (AccountVC(), "Account", "person.crop.circle"),
    ]
    tabs.viewControllers = pages.map { vc, title, symbol in
        let nav = UINavigationController(rootViewController: vc)
        nav.tabBarItem = UITabBarItem(title: title, image: UIImage(systemName: symbol), selectedImage: UIImage(systemName: symbol + ".fill") ?? UIImage(systemName: symbol))
        nav.navigationBar.tintColor = .kAccent
        nav.navigationBar.prefersLargeTitles = true
        nav.delegate = LargeTitles.shared
        return nav
    }
    tabs.tabBar.tintColor = .kAccent
    tabs.delegate = tabTimer
    return tabs
}

/// Krate's own screens stand upright on a phone; a running app turns.
final class PortraitTabs: UITabBarController {
    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        traitCollection.userInterfaceIdiom == .pad ? .all : .portrait
    }
}

final class AD: UIResponder, UIApplicationDelegate {
    func application(_ a: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        // iOS keeps Keychain items when an app is deleted. A fresh install
        // starts signed out, as a person who deleted Krate expects.
        let d = UserDefaults.standard
        if !d.bool(forKey: "installed") {
            Keychain.set(nil)
            d.set(true, forKey: "installed")
        }
        // The proof's stand-in account (`-mine <file>`): signed in for this
        // run only, its apps read from the file, nothing asked of the hub.
        if Mine.standIn != nil {
            Keychain.held = "stand-in"
            Account.shared.me = ["name": "Sam Rivera", "login": "samrivera", "email": "sam@example.com"]
        }
        // A tap on a notification can be what launches Krate: the delegate
        // is set before launch ends, and so is the background refresh.
        UNUserNotificationCenter.current().delegate = NoticeDelegate.shared
        Watch.register()
        return true
    }
}

/// The window lives in a scene: apps built with the iOS 26 SDK must adopt
/// the scene life cycle or UIKit refuses to launch them. Links, files and
/// the sign-in's return arrive here, on a cold start and while running.
/// The Objective-C name is fixed so the Info.plist names it the same
/// whatever the module is called.
@objc(KrateSceneDelegate)
final class SD: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    /// The first run's welcome card, over the window while it is up.
    var firstWindow: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let ws = scene as? UIWindowScene else { return }
        let w = UIWindow(windowScene: ws)
        let tabs = makeTabs()
        Router.tabs = tabs
        let urls = options.urlContexts.map(\.url)
        let quick = options.shortcutItem
        let later = {
            for u in urls { self.open(u) }
            for activity in options.userActivities { self.take(activity) }
            if let quick { _ = QuickActions.perform(quick) }
            Reach.nowReady()
            Shots.go()
        }
        // A first open shows what Krate is, unless it opened from a link or
        // a file: then the app comes first.
        let firstRun = (!Settings.onboarded && urls.isEmpty && options.userActivities.isEmpty && quick == nil && Shots.screen == nil)
            || Shots.screen?.hasPrefix("first") == true
        // A cold start with nothing to open comes back to the tab and page
        // that were left.
        if !firstRun && urls.isEmpty && options.userActivities.isEmpty && quick == nil && Shots.screen == nil
            && !CommandLine.arguments.contains("-fresh") {
            Resume.restore(tabs)
        }
        w.rootViewController = tabs
        w.tintColor = .kAccent
        w.makeKeyAndVisible()
        window = w
        if firstRun {
            // The welcome card has its own window over Home, shown before
            // the first frame; when the card goes, only that window goes.
            let cw = UIWindow(windowScene: ws)
            cw.windowLevel = .normal + 1
            cw.tintColor = .kAccent
            let first = OnboardingVC(behind: tabs)
            first.onDone = { [weak self, weak w] in
                self?.firstWindow?.isHidden = true
                self?.firstWindow = nil
                w?.makeKey()
                later()
            }
            cw.rootViewController = first
            cw.makeKeyAndVisible()
            firstWindow = cw
        }
        applyAppearance()
        Reach.start()
        if !firstRun { DispatchQueue.main.async { later() } }
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        Task { await Watch.check() }
    }

    func sceneDidEnterBackground(_ scene: UIScene) {
        Resume.save()
        Watch.schedule()
    }

    func windowScene(_ ws: UIWindowScene, performActionFor item: UIApplicationShortcutItem, completionHandler: @escaping (Bool) -> Void) {
        completionHandler(QuickActions.perform(item))
    }

    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
        if let ctx = contexts.first { open(ctx.url) }
    }

    func scene(_ scene: UIScene, continue activity: NSUserActivity) { take(activity) }

    func open(_ url: URL) {
        OnboardingVC.shown?.leaveNow()
        if url.isFileURL { Router.openFile(url) } else { Router.openLink(url) }
    }

    func take(_ activity: NSUserActivity) {
        if Spotlight.take(activity) { OnboardingVC.shown?.leaveNow(); return }
        guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL else { return }
        OnboardingVC.shown?.leaveNow()
        Router.openLink(url)
    }
}

/// For the proof pictures: `-screen <name>` opens one screen at launch, so
/// each can be pictured at each size without driving taps. Nothing else
/// reads it.
@MainActor enum Shots {
    static var screen: String? {
        guard let i = CommandLine.arguments.firstIndex(of: "-screen"), i + 1 < CommandLine.arguments.count else { return nil }
        return CommandLine.arguments[i + 1]
    }
    static func go() {
        guard let s = screen, let tabs = Router.tabs else { return }
        let nav = { (i: Int) -> UINavigationController? in
            tabs.selectedIndex = i
            return tabs.selectedViewController as? UINavigationController
        }
        let sample = Settings.library.first?.app
        Task {
            try? await Task.sleep(nanoseconds: 600_000_000)
            switch s {
            case "first":
                break // the window's root already (the scene's first run)
            case "search", "store": _ = nav(1)
            case let s where s.hasPrefix("home-hero:"):
                // Home's Start here, scrolled to its card n.
                _ = nav(0)
                try? await Task.sleep(nanoseconds: 2_500_000_000)
                if let home = (tabs.selectedViewController as? UINavigationController)?.viewControllers.first as? HomeVC,
                   let n = Int(s.dropFirst("home-hero:".count)),
                   let sec = home.ds.snapshot().sectionIdentifiers.firstIndex(of: .picks), home.cv.numberOfItems(inSection: sec) > n {
                    let path = IndexPath(item: n, section: sec)
                    home.cv.scrollToItem(at: path, at: .centeredVertically, animated: false)
                    home.cv.layoutIfNeeded()
                    home.cv.scrollToItem(at: path, at: .centeredHorizontally, animated: false)
                    print("hero: \(home.picks[safe: n]?.name ?? "?") of \(home.picks.count)")
                }
            case let s where s.hasPrefix("store-hero:"):
                // The Store's first hero carousel, at card n.
                _ = nav(1)
                try? await Task.sleep(nanoseconds: 2_500_000_000)
                if let store = (tabs.selectedViewController as? UINavigationController)?.viewControllers.first as? StoreVC,
                   let n = Int(s.dropFirst("store-hero:".count)),
                   let sec = store.ds.snapshot().sectionIdentifiers.firstIndex(where: { if case .hero = $0 { return true }; return false }) {
                    let path = IndexPath(item: n, section: sec)
                    if store.cv.numberOfItems(inSection: sec) > n {
                        store.cv.scrollToItem(at: path, at: .top, animated: false)
                        store.cv.scrollToItem(at: path, at: .centeredHorizontally, animated: false)
                        print("hero: \((store.cv.cellForItem(at: path) as? HeroCell)?.app?.name ?? "?")")
                    }
                }
            case "tour": await StoreTour.run(tabs)
            case let s where s.hasPrefix("motion:"): await MotionProof.run(String(s.dropFirst(7)), tabs)
            case "store-browse", "store-offline":
                _ = nav(1)
                try? await Task.sleep(nanoseconds: 800_000_000)
                (tabs.selectedViewController as? UINavigationController)?.viewControllers.first?.navigationItem.searchController?.isActive = true
            case let s where s.hasPrefix("store-search:"):
                // Typed into the store's search, a letter at a time.
                _ = nav(1)
                try? await Task.sleep(nanoseconds: 800_000_000)
                if let sc = (tabs.selectedViewController as? UINavigationController)?.viewControllers.first?.navigationItem.searchController {
                    sc.isActive = true
                    try? await Task.sleep(nanoseconds: 500_000_000)
                    for ch in s.dropFirst("store-search:".count) {
                        sc.searchBar.text = (sc.searchBar.text ?? "") + String(ch)
                        sc.searchResultsUpdater?.updateSearchResults(for: sc)
                        try? await Task.sleep(nanoseconds: 90_000_000)
                    }
                    sc.searchBar.resignFirstResponder()
                }
            case let s where s.hasPrefix("store-list:"):
                let id = String(s.dropFirst("store-list:".count))
                nav(1)?.pushViewController(AppListVC(title: categories.first { $0.0 == id }?.1 ?? id.capitalized, category: id), animated: false)
            case let s where s.hasPrefix("maker:"):
                nav(1)?.pushViewController(MakerVC(StoreMaker(id: String(s.dropFirst(6)))), animated: false)
            case let s where s.hasPrefix("app:") || s.hasPrefix("viewer:") || s.hasPrefix("strip:"):
                // An app's store page, found by its name as a person would.
                let parts = s.split(separator: ":", maxSplits: 1).map(String.init)
                let hits = parts.count == 2 ? ((try? await Hub.find(parts[1])) ?? []) : []
                guard let found = hits.first(where: { $0.name.lowercased() == parts[1].lowercased() }) ?? hits.first else {
                    print("proof: no app \(s)"); break
                }
                let nv = nav(1)
                if parts[0] == "strip" {
                    // The push and the gallery's swipe, slowly enough to film.
                    try? await Task.sleep(nanoseconds: 1_200_000_000)
                    print("proof: push")
                    let page = StorePageVC(found)
                    nv?.pushViewController(page, animated: true)
                    try? await Task.sleep(nanoseconds: 2_200_000_000)
                    if let g = page.column.arrangedSubviews.compactMap({ $0 as? GalleryRow }).first {
                        for i in 1..<min(3, g.shots.count) {
                            print("proof: swipe \(i)")
                            var x = -g.margin
                            for k in 0..<i { x += g.width(k) + g.layout.minimumLineSpacing }
                            UIView.animate(withDuration: 0.55, delay: 0, options: [.curveEaseInOut]) { g.cv.contentOffset.x = x }
                            try? await Task.sleep(nanoseconds: 1_300_000_000)
                        }
                    }
                    print("proof: done")
                    break
                }
                let page = StorePageVC(found)
                nv?.pushViewController(page, animated: false)
                if parts[0] == "viewer" {
                    try? await Task.sleep(nanoseconds: 1_800_000_000)
                    page.present(GalleryViewer(found.phoneShots + found.desktopShots, index: 0), animated: false)
                }
            case "library": _ = nav(2)
            case "account": _ = nav(3)
            case "myapps": nav(3)?.pushViewController(MyAppsVC(), animated: false)
            case let s where s.hasPrefix("myapp:"):
                let want = String(s.dropFirst(6)).lowercased()
                let apps = (try? await Mine.load()) ?? []
                if let app = apps.first(where: { $0.name.lowercased() == want }) { nav(3)?.pushViewController(MyAppVC(app), animated: false) }
            case "myapps-name", "myapps-search":
                let list = MyAppsVC()
                nav(3)?.pushViewController(list, animated: false)
                try? await Task.sleep(nanoseconds: 1_200_000_000)
                if s == "myapps-name" { list.sorted(.name) } else {
                    list.search.isActive = true
                    try? await Task.sleep(nanoseconds: 500_000_000)
                    list.search.searchBar.text = "ha"
                    list.updateSearchResults(for: list.search)
                    list.search.searchBar.resignFirstResponder()
                }
            case "opening":
                // A pasted link being read: the welcome card's waiting state.
                try? await Task.sleep(nanoseconds: 600_000_000)
                NotificationCenter.default.post(name: .kOpening, object: true)
            case "settings": nav(0)?.pushViewController(SettingsVC(), animated: false)
            case "age": nav(0)?.pushViewController(AgeVC(), animated: false)
            case "blocked": nav(0)?.pushViewController(BlockedVC(), animated: false)
            case "reports": nav(0)?.pushViewController(ReportsVC(), animated: false)
            case "appsdata": nav(0)?.pushViewController(AppsDataVC(), animated: false)
            case "appdata": if let o = Settings.library.first { nav(2)?.pushViewController(AppDataVC(opened: o), animated: false) }
            case "about": nav(3)?.pushViewController(AboutVC(), animated: false)
            case "licences": nav(3)?.pushViewController(LicencesVC(), animated: false)
            case "delete": nav(3)?.pushViewController(DeleteAccountVC(), animated: false)
            case "profile": nav(3)?.pushViewController(ProfileVC(), animated: false)
            case "general": nav(3)?.pushViewController(GeneralVC(), animated: false)
            case "notifications": nav(3)?.pushViewController(NotificationsVC(), animated: false)
            case let s where s.hasPrefix("notify-tap:"):
                // What a tap on an app's notification does, without a banner.
                Notices.open(["kind": "app", "hash": String(s.dropFirst("notify-tap:".count))])
            case "refresh":
                // The background refresh's own work, run now.
                await Watch.check(force: true)
            case "permissions": nav(3)?.pushViewController(AppsDataVC(), animated: false)
            case "storage": nav(3)?.pushViewController(StorageVC(), animated: false)
            case "safety": nav(3)?.pushViewController(SafetyVC(), animated: false)
            case "problem": _ = nav(3); tabs.present(ProblemNav(), animated: false)
            case "signout":
                _ = nav(3)
                try? await Task.sleep(nanoseconds: 400_000_000)
                if let vc = (tabs.selectedViewController as? UINavigationController)?.viewControllers.first as? AccountVC {
                    // Scrolled to the row, as a person would be to tap it.
                    let last = vc.tableView.numberOfSections - 2
                    if last >= 0 { vc.tableView.scrollToRow(at: IndexPath(row: 0, section: last), at: .middle, animated: false) }
                    try? await Task.sleep(nanoseconds: 300_000_000)
                    vc.confirmSignOut()
                }
            case "signin", "signin-again": _ = nav(3); presentSignIn(from: tabs, again: s == "signin-again")
            case "signin-email": _ = nav(3); presentSignIn(from: tabs, email: true)
            case "signin-code", "signin-wrong":
                _ = nav(3)
                let sheet = SignInNav(again: false)
                let step = CodeStepVC(email: Settings.d.string(forKey: "lastEmail") ?? "you@example.com")
                sheet.pushViewController(EmailStepVC(), animated: false)
                sheet.pushViewController(step, animated: false)
                tabs.present(sheet, animated: false)
                if s == "signin-wrong" {
                    try? await Task.sleep(nanoseconds: 900_000_000)
                    step.showWrong()
                }
            case "roundtrip":
                // The email sign-in as typed, for the local-hub proof: the
                // address into the field, Continue, then the code the hub
                // mailed (read from the file hub-local.mjs catches mail in),
                // typed digit by digit. Each step prints a line to wait on.
                _ = nav(3)
                presentSignIn(from: tabs, email: true)
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                let arg = { (k: String) -> String? in CommandLine.arguments.firstIndex(of: k).flatMap { $0 + 1 < CommandLine.arguments.count ? CommandLine.arguments[$0 + 1] : nil } }
                guard let sheet = tabs.presentedViewController as? SignInNav, let step = sheet.topViewController as? EmailStepVC else { print("proof: no email step"); break }
                step.field.text = ""
                for ch in arg("-email") ?? "you@example.com" { step.field.insertText(String(ch)); try? await Task.sleep(nanoseconds: 40_000_000) }
                print("proof: email typed")
                try? await Task.sleep(nanoseconds: 1_200_000_000)
                step.send()
                var code: CodeStepVC?
                for _ in 0..<50 where code == nil {
                    try? await Task.sleep(nanoseconds: 200_000_000)
                    code = sheet.topViewController as? CodeStepVC
                }
                guard let code else { print("proof: no code step"); break }
                print("proof: code step")
                try? await Task.sleep(nanoseconds: 2_500_000_000)
                let mailed = (try? String(contentsOfFile: arg("-codefile") ?? "", encoding: .utf8)) ?? ""
                guard let digits = mailed.split(separator: "\n").last(where: { $0.hasPrefix("code ") })?.dropFirst(5) else { print("proof: no code mailed"); break }
                if CommandLine.arguments.contains("-wrongfirst") {
                    for ch in String(digits.reversed()) { code.field.insertText(String(ch)); try? await Task.sleep(nanoseconds: 60_000_000) }
                    print("proof: wrong code typed")
                    try? await Task.sleep(nanoseconds: 2_500_000_000)
                }
                for ch in digits { code.field.insertText(String(ch)); try? await Task.sleep(nanoseconds: 60_000_000) }
                print("proof: code typed")
            case "delete-go":
                // The whole delete, for the local-hub proof: the phrase
                // typed, a shot's pause, then the button's own action.
                let vc = DeleteAccountVC()
                nav(3)?.pushViewController(vc, animated: false)
                try? await Task.sleep(nanoseconds: 2_500_000_000)
                for ch in vc.phrase { vc.field.insertText(String(ch)); try? await Task.sleep(nanoseconds: 30_000_000) }
                vc.field.resignFirstResponder()
                print("proof: phrase typed")
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                vc.delete()
            case "signin-done":
                _ = nav(3)
                let sheet = SignInNav(again: false)
                tabs.present(sheet, animated: false)
                try? await Task.sleep(nanoseconds: 900_000_000)
                sheet.done()
            case "page":
                if let first = try? await Hub.list().first { nav(0)?.pushViewController(StorePageVC(info: first), animated: false) }
            case "report":
                if let first = try? await Hub.list().first { tabs.present(UINavigationController(rootViewController: ReportVC(app: first)), animated: false) }
            case let s where s.hasPrefix("page:"):
                if let app = try? await Hub.meta(String(s.dropFirst(5))) { nav(0)?.pushViewController(StorePageVC(info: app), animated: false) }
            case let s where s.hasPrefix("run:"):
                let id = String(s.dropFirst(4))
                if let app = try? await Hub.meta(id) { Router.run(app) }
            case "run":
                if let app = sample { Router.run(app) }
            default: break
            }
            // -bottom: the page scrolled to its end, to see that its last
            // row clears the tab bar.
            if let i = CommandLine.arguments.firstIndex(of: "-scroll"), i + 1 < CommandLine.arguments.count, let y = Double(CommandLine.arguments[i + 1]) {
                // A page shown further down, as a person scrolls to it.
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                @MainActor func first(_ v: UIView) -> UIScrollView? {
                    if let sv = v as? UIScrollView, sv.alwaysBounceVertical || sv.contentSize.height > sv.bounds.height + 1 { return sv }
                    for x in v.subviews { if let f = first(x) { return f } }
                    return nil
                }
                if let top = Router.top, let root = ((top as? UITabBarController)?.selectedViewController as? UINavigationController)?.topViewController ?? top as UIViewController?,
                   let sv = first(root.view) {
                    let end = max(-sv.adjustedContentInset.top, sv.contentSize.height + sv.adjustedContentInset.bottom - sv.bounds.height)
                    sv.setContentOffset(CGPoint(x: 0, y: min(end, CGFloat(y) - sv.adjustedContentInset.top)), animated: false)
                }
            }
            if CommandLine.arguments.contains("-bottom") {
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                if let t = ((tabs.selectedViewController as? UINavigationController)?.topViewController as? UITableViewController)?.tableView {
                    let end = max(-t.adjustedContentInset.top, t.contentSize.height + t.adjustedContentInset.bottom - t.bounds.height)
                    t.setContentOffset(CGPoint(x: 0, y: end), animated: false)
                }
            }
            // The first run measures its own card and tour bubbles.
            if CommandLine.arguments.contains("-measure"), !s.hasPrefix("first") {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                // The same page scrolled is its own page to the check.
                let i = CommandLine.arguments.firstIndex(of: "-scroll")
                measure(i.map { s + "@" + (CommandLine.arguments[safe: $0 + 1] ?? "") } ?? (CommandLine.arguments.contains("-bottom") ? s + "@end" : s))
            }
        }
    }

    /// -measure: every key view's frame in window points, each tap target's
    /// touch size, and any one-line label too narrow for its own text, for
    /// scripts/check-ios-layout.py to judge. Placement by measurement.
    static func measure(_ tag: String, only: UIView? = nil) {
        guard let w = Router.tabs?.view.window ?? only?.window else { return }
        var out = ["screen \(n(w.bounds.width)) \(n(w.bounds.height)) margin \(n(sideMargin(w.bounds.width)))"]
        func box(_ f: CGRect) -> String { "\(n(f.minX)) \(n(f.minY)) \(n(f.width)) \(n(f.height))" }
        func inBar(_ v: UIView) -> Bool {
            var p = v.superview
            while let q = p { if q is UINavigationBar { return true }; p = q.superview }
            return false
        }
        func walk(_ v: UIView) {
            if v.isHidden || v.alpha < 0.01 { return }
            let f = v.convert(v.bounds, to: w)
            let onScreen = f.intersects(w.bounds)
            if let id = v.accessibilityIdentifier, !id.isEmpty, onScreen {
                var line = "\(id) \(box(f))"
                // In a row that scrolls sideways, running past the edge is
                // the point (chips, recent apps): said so the check excuses it.
                var p = v.superview
                while let q = p {
                    if let sv = q as? UIScrollView, sv.contentSize.width > sv.bounds.width + 1 { line += " sideways"; break }
                    p = q.superview
                }
                if id.hasPrefix("tap:") || id.hasPrefix("chip:") {
                    let hit = v is HitButton ? CGSize(width: max(44, f.width), height: max(44, f.height)) : f.size
                    line += " hit \(n(hit.width)) \(n(hit.height))"
                }
                // A store picture's own shape; the words on a button or a
                // heading (the check holds them to guideline 4.7).
                if let m = v as? MeasureNote, !m.note.isEmpty { line += " " + m.note }
                if let b = v as? UIButton, let t = b.configuration?.title ?? b.title(for: .normal), !t.isEmpty { line += " text \(t)" }
                else if let l = v as? UILabel, let t = l.text, !t.isEmpty { line += " text \(t)" }
                out.append(line)
            }
            if let l = v as? UILabel, let t = l.text, !t.isEmpty, onScreen {
                // The large title: in the bar, or (iOS 26) at the top of the
                // page's own list. With it, where its baseline falls.
                if (inBar(l) || l.superview.map { "\(type(of: $0))".contains("LargeTitle") } == true) && l.font.pointSize >= 28 {
                    out.append("title \(box(f)) text \(t.filter { $0 != "\u{FFFC}" })")
                    let r = l.textRect(forBounds: l.bounds, limitedToNumberOfLines: 1)
                    let base = l.convert(CGPoint(x: 0, y: r.minY + (r.height - l.font.lineHeight) / 2 + l.font.ascender), to: w).y
                    out.append("baseline \(n(base)) cap \(n(l.font.capHeight)) safe \(n(w.safeAreaInsets.top)) size \(n(l.font.pointSize))")
                }
                if l.numberOfLines == 1 && l.intrinsicContentSize.width > l.bounds.width + 1 && l.bounds.width > 0 {
                    out.append("clipped \(box(f)) need \(n(l.intrinsicContentSize.width)) text \(t)")
                }
            }
            if let c = v as? UITableViewCell, onScreen { out.append("cell \(box(f))") }
            for s in v.subviews { walk(s) }
        }
        walk(only ?? w)
        // The tab bar, and, on a list scrolled to its end, its last row:
        // the check fails a row that ends behind the bar.
        if only == nil, let tabs = Router.tabs, tabs.presentedViewController == nil, !tabs.tabBar.isHidden {
            out.append("tabbar \(box(tabs.tabBar.convert(tabs.tabBar.bounds, to: w)))")
            if let t = ((tabs.selectedViewController as? UINavigationController)?.topViewController as? UITableViewController)?.tableView,
               t.contentOffset.y >= t.contentSize.height + t.adjustedContentInset.bottom - t.bounds.height - 1,
               let last = t.visibleCells.max(by: { $0.frame.maxY < $1.frame.maxY }) {
                out.append("lastrow \(box(last.convert(last.bounds, to: w)))")
            }
        }
        if CommandLine.arguments.contains("-bar"), let bar = (Router.tabs?.selectedViewController as? UINavigationController)?.navigationBar {
            func dump(_ v: UIView, _ d: Int) {
                out.append("bar \(String(repeating: ". ", count: d))\(type(of: v)) \(box(v.convert(v.bounds, to: w))) \((v as? UILabel)?.text ?? "")")
                for s in v.subviews { dump(s, d + 1) }
            }
            dump(bar, 0)
        }
        for line in out { print("measure[\(tag)]: \(line)") }
    }

    static func n(_ x: CGFloat) -> String { String(format: "%.1f", x) }
}

setvbuf(stdout, nil, _IOLBF, 0)
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AD.self))
