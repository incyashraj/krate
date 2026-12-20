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
// from crates/player-ios-web/xcode. One file, so both build it the same.

import AuthenticationServices
import CryptoKit
import Security
import UIKit
import UniformTypeIdentifiers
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
    static let kButton = pair(UIColor(hex: 0x3d6df0), UIColor(hex: 0x4f7bff))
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
        c = .filled()
        c.baseBackgroundColor = .kButton
        c.baseForegroundColor = .white
    case .danger:
        c = .filled()
        c.baseBackgroundColor = .kDanger
        c.baseForegroundColor = .white
    case .dark:
        c = .filled()
        c.baseBackgroundColor = .kInk
        c.baseForegroundColor = .pair(.white, UIColor(hex: 0x0b0b0d))
    case .tinted:
        c = .filled()
        c.baseBackgroundColor = .kAccentSoft
        c.baseForegroundColor = .kAccent
    case .plain:
        c = .plain()
        c.baseForegroundColor = .kAccent
    }
    c.title = title
    c.cornerStyle = big ? .large : .capsule
    c.titleLineBreakMode = .byTruncatingTail
    c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
        var a = a
        a.font = kFont(big ? .headline : .subheadline, .semibold)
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

/// An app with no icon of its own: its first letter on its colour.
@MainActor func monogram(_ name: String, side: CGFloat = 120) -> UIImage {
    let base = paletteColor(name)
    let letter = String(name.trimmingCharacters(in: .whitespaces).first ?? "K").uppercased()
    return UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { ctx in
        let top = base.withAlphaComponent(0.78)
        let g = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [top.cgColor, base.cgColor] as CFArray,
                           locations: [0, 1])!
        ctx.cgContext.drawLinearGradient(g, start: .zero, end: CGPoint(x: 0, y: side), options: [])
        let font = UIFont.systemFont(ofSize: side * 0.5, weight: .bold)
        let a: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: UIColor.white]
        let size = (letter as NSString).size(withAttributes: a)
        (letter as NSString).draw(at: CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2), withAttributes: a)
    }
}

/// An app with no icon of its own shows the Krate document: the same
/// icon a .krate file has on every computer. Never a letter or a blank.
@MainActor let docIcon: UIImage = UIImage(named: "KrateDocument") ?? UIImage()

@MainActor let covers = NSCache<NSString, UIImage>()

/// An app's picture when it has no screenshot: a wash of its colour with
/// the Krate document on it. Drawn once per app.
@MainActor func cover(_ name: String) -> UIImage {
    if let c = covers.object(forKey: name as NSString) { return c }
    let w: CGFloat = 640, h: CGFloat = 320
    let base = paletteColor(name)
    let img = UIGraphicsImageRenderer(size: CGSize(width: w, height: h)).image { ctx in
        let g = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(),
                           colors: [base.withAlphaComponent(0.16).cgColor, base.withAlphaComponent(0.34).cgColor] as CFArray,
                           locations: [0, 1])!
        ctx.cgContext.drawLinearGradient(g, start: .zero, end: CGPoint(x: w, y: h), options: [])
        let side: CGFloat = 168
        docIcon.draw(in: CGRect(x: (w - side) / 2, y: (h - side) / 2, width: side, height: side))
    }
    covers.setObject(img, forKey: name as NSString)
    return img
}

/// An app's icon: its own from the hub, else its monogram.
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
    let l = PaddedLabel()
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
        l.bottomAnchor.constraint(equalTo: host.safeAreaLayoutGuide.bottomAnchor, constant: -24),
    ])
    UIAccessibility.post(notification: .announcement, argument: words)
    l.alpha = 0
    UIView.animate(withDuration: 0.25) { l.alpha = 1 }
    UIView.animate(withDuration: 0.3, delay: 2.4, options: []) { l.alpha = 0 } completion: { _ in l.removeFromSuperview() }
}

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
}

enum Settings {
    static let d = UserDefaults.standard
    static let ages = ["4+", "9+", "13+", "16+", "18+"]
    static let ageWords = ["4+": "For everyone", "9+": "For ages 9 and up", "13+": "For ages 13 and up",
                           "16+": "For ages 16 and up", "18+": "Every app, whatever its rating"]
    /// The hub; a launch argument `-hub <url>` points it at a local one.
    static var hub: String {
        if let i = CommandLine.arguments.firstIndex(of: "-hub"), i + 1 < CommandLine.arguments.count {
            return CommandLine.arguments[i + 1]
        }
        return d.string(forKey: "hub") ?? "https://hub.krate.tech"
    }
    static var age: String {
        get { d.string(forKey: "age") ?? "18+" }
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
    /// Testing options (the hub), shown after seven taps on the version.
    static var testing: Bool {
        get { d.bool(forKey: "testing") }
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
    /// An app with no declared rating is not held back; the phone list
    /// only shows declared apps anyway.
    static func allows(_ rating: String) -> Bool {
        guard let rated = Int(rating.dropLast()) else { return true }
        return rated <= (Int(age.dropLast()) ?? 18)
    }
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
            guard let url = URL(string: key), let (data, response) = try? await URLSession.shared.data(from: url),
                  (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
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
        vc.navigationController?.pushViewController(AppPageVC(app: app), animated: true)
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
        guard Settings.allows(app.age) else {
            print("gate: \(app.name) \(app.age) over \(Settings.age)")
            say("\(app.name) is rated \(app.age)", "This iPhone opens apps rated up to \(Settings.age). You can change that in Settings.", actions: [
                UIAlertAction(title: "Open Settings", style: .default) { _ in showSettings() },
                UIAlertAction(title: "OK", style: .cancel),
            ])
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
        if url.scheme == "krate-player" { return Account.shared.take(url) }
        guard let id = linkId(url) else { return false }
        print("link: \(id)")
        Task {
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
        Task {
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
            say("That isn't a Krate link", "Krate links look like krate.tech/a/ and a code. Ask whoever sent it for the app's link.")
            return
        }
        openLink(found)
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

// MARK: - Cells shared by Home and Search

/// One app in the list: its picture, icon, name, one line, rating, maker,
/// and Open. A tap anywhere else opens its page.
final class AppCard: UICollectionViewCell {
    let panel = Panel(radius: 20)
    let shot = UIImageView()
    let icon = IconView(side: 48)
    let name = label("", .headline, .semibold, lines: 1)
    let line = label("", .subheadline, color: .kInk2, lines: 2)
    let meta = label("", .footnote, color: .kInk3, lines: 1)
    var open: UIButton!
    var onOpen: (() -> Void)?
    var shown = ""

    override init(frame: CGRect) {
        super.init(frame: frame)
        open = button("Open", .tinted, big: false) { [weak self] in self?.onOpen?() }
        open.setContentHuggingPriority(.required, for: .horizontal)
        open.setContentCompressionResistancePriority(.required, for: .horizontal)
        shot.contentMode = .scaleAspectFill
        shot.clipsToBounds = true
        shot.backgroundColor = .kRaised
        let words = stack([name, line, meta], spacing: 2)
        let row = stack([icon, words, open], axis: .horizontal, spacing: 12, align: .center)
        let all = stack([shot, row], spacing: 0)
        all.setCustomSpacing(14, after: shot)
        all.isLayoutMarginsRelativeArrangement = true
        all.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: 0, bottom: 14, trailing: 0)
        row.isLayoutMarginsRelativeArrangement = true
        row.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: 14, bottom: 0, trailing: 14)
        panel.clipsToBounds = true
        contentView.addSubview(panel)
        panel.addSubview(all)
        for v in [panel, all] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            panel.topAnchor.constraint(equalTo: contentView.topAnchor),
            panel.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            panel.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            panel.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            all.topAnchor.constraint(equalTo: panel.topAnchor),
            all.leadingAnchor.constraint(equalTo: panel.leadingAnchor),
            all.trailingAnchor.constraint(equalTo: panel.trailingAnchor),
            all.bottomAnchor.constraint(equalTo: panel.bottomAnchor),
            shot.heightAnchor.constraint(equalTo: shot.widthAnchor, multiplier: 0.5),
        ])
        isAccessibilityElement = false
        panel.accessibilityIdentifier = "card"
        open.accessibilityIdentifier = "tap:open"
    }
    required init?(coder: NSCoder) { nil }

    func show(_ app: AppInfo) {
        shown = app.hash
        name.text = app.name
        line.text = app.summary.isEmpty ? "A Krate app" : app.summary
        meta.text = app.metaLine
        icon.show(app)
        shot.image = Pics.cached("shot", app.hash) ?? cover(app.name)
        open.accessibilityLabel = "Open \(app.name)"
        panel.isAccessibilityElement = true
        panel.accessibilityLabel = "\(app.name). \(line.text ?? ""). \(app.metaLine)"
        panel.accessibilityHint = "Shows the app's page"
        panel.accessibilityTraits = .button
        accessibilityElements = [panel, open!]
        Task { [weak self] in
            if let img = await Pics.get("shot", app.hash), self?.shown == app.hash { self?.shot.image = img }
        }
    }

    override var isHighlighted: Bool {
        didSet { UIView.animate(withDuration: 0.18) { self.panel.transform = self.isHighlighted ? CGAffineTransform(scaleX: 0.98, y: 0.98) : .identity } }
    }
}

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
        skeleton?.removeFromSuperview()
        skeleton = nil
        var c = config
        c.textProperties.font = kFont(.title3, .semibold)
        c.textProperties.color = .kInk
        c.secondaryTextProperties.color = .kInk2
        c.imageProperties.tintColor = .kInk3
        contentConfiguration = c
    }
}

final class Header: UICollectionReusableView {
    let title = label("", .title3, .bold, lines: 1)
    var more: UIButton?
    var lead: NSLayoutConstraint!
    override init(frame: CGRect) {
        super.init(frame: frame)
        title.accessibilityTraits = .header
        title.accessibilityIdentifier = "header"
        addSubview(title)
        title.translatesAutoresizingMaskIntoConstraints = false
        lead = title.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 16)
        NSLayoutConstraint.activate([
            lead,
            title.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -96),
            title.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            title.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -8),
        ])
    }
    required init?(coder: NSCoder) { nil }
    override func layoutSubviews() {
        lead.constant = sideMargin(bounds.width)
        super.layoutSubviews()
    }
    func show(_ words: String, more: (String, () -> Void)? = nil) {
        title.text = words
        self.more?.removeFromSuperview()
        self.more = nil
        guard let more else { return }
        var c = UIButton.Configuration.plain()
        c.title = more.0
        c.baseForegroundColor = .kAccent
        c.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 0)
        c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = kFont(.body)
            return a
        }
        let b = UIButton(configuration: c, primaryAction: UIAction { _ in more.1() })
        b.titleLabel?.adjustsFontForContentSizeCategory = true
        b.accessibilityIdentifier = "tap:more"
        addSubview(b)
        b.translatesAutoresizingMaskIntoConstraints = false
        let trail = b.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -16)
        trail.identifier = "more"
        NSLayoutConstraint.activate([trail, b.centerYAnchor.constraint(equalTo: title.centerYAnchor),
                                     b.heightAnchor.constraint(greaterThanOrEqualToConstant: 44)])
        self.more = b
        setNeedsLayout()
    }
    override func updateConstraints() {
        constraints.first { $0.identifier == "more" }?.constant = -sideMargin(bounds.width)
        super.updateConstraints()
    }
}

@MainActor func cardsSection(_ env: NSCollectionLayoutEnvironment) -> NSCollectionLayoutSection {
    let width = env.container.contentSize.width
    let m = sideMargin(width)
    let columns = width > 700 ? 2 : 1
    let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(300)))
    let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(300)),
                                                   repeatingSubitem: item, count: columns)
    group.interItemSpacing = .fixed(16)
    let s = NSCollectionLayoutSection(group: group)
    s.interGroupSpacing = 16
    s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 24, trailing: m)
    return s
}

@MainActor func headerItem() -> NSCollectionLayoutBoundarySupplementaryItem {
    NSCollectionLayoutBoundarySupplementaryItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(44)),
                                                elementKind: UICollectionView.elementKindSectionHeader, alignment: .top)
}

@MainActor func offlineState(retry: @escaping () -> Void) -> UIContentUnavailableConfiguration {
    var c = UIContentUnavailableConfiguration.empty()
    c.image = UIImage(systemName: "wifi.slash")
    c.text = "Krate can't reach the internet"
    c.secondaryText = "Check Wi-Fi or mobile data, then try again."
    var b = UIButton.Configuration.filled()
    b.title = "Try again"
    b.baseBackgroundColor = .kButton
    b.cornerStyle = .capsule
    c.button = b
    c.buttonProperties.primaryAction = UIAction { _ in retry() }
    return c
}

/// The account, as the bar button at the top right of a tab: the person's
/// picture or initial once signed in, the system's person glyph before.
/// It takes you to Account.
@MainActor func accountItem() -> UIBarButtonItem {
    let b = UIButton(type: .system)
    b.accessibilityIdentifier = "tap:avatar"
    b.accessibilityLabel = "Account"
    b.addAction(UIAction { _ in Router.tabs?.selectedIndex = 3 }, for: .touchUpInside)
    b.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([b.widthAnchor.constraint(equalToConstant: 44), b.heightAnchor.constraint(equalToConstant: 44)])
    let paint = { [weak b] in
        guard let b else { return }
        let me = Account.shared.me ?? [:]
        if Account.shared.signedIn {
            let name = (me["name"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? (me["login"] as? String) ?? "K"
            b.setImage(roundAvatar(monogram(name, side: 96), side: 32).withRenderingMode(.alwaysOriginal), for: .normal)
            b.accessibilityValue = name
            if let s = me["avatar_url"] as? String, let u = URL(string: s), !s.isEmpty {
                Task { if let (d, _) = try? await URLSession.shared.data(from: u), let img = UIImage(data: d) {
                    b.setImage(roundAvatar(img, side: 32).withRenderingMode(.alwaysOriginal), for: .normal) } }
            }
        } else {
            b.setImage(UIImage(systemName: "person.crop.circle", withConfiguration: UIImage.SymbolConfiguration(pointSize: 27, weight: .regular)), for: .normal)
            b.tintColor = .kAccent
            b.accessibilityValue = "Not signed in"
        }
    }
    paint()
    NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { _ in MainActor.assumeIsolated { paint() } }
    let item = UIBarButtonItem(customView: b)
    if #available(iOS 26.0, *) { item.hidesSharedBackground = true }
    return item
}

@MainActor func roundAvatar(_ img: UIImage, side: CGFloat) -> UIImage {
    UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { _ in
        UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: side, height: side)).addClip()
        img.draw(in: CGRect(x: 0, y: 0, width: side, height: side))
    }
}

/// A root tab's title, drawn big in the bar's own row (IC-1014): the
/// system's large title sits under an empty 44-point row, so the title
/// would start about 60 points below the clock. Here it starts right under
/// it, as the App Store's Today and Music's Home do, with the search field
/// and chips stacked beneath. As the page scrolls, the big title folds into
/// a small centred one on the bar's blur.
@MainActor final class BrandBar {
    static let gap: CGFloat = 8
    /// The mark's side beside a title in `font`.
    static func side(_ font: UIFont) -> CGFloat { (font.capHeight * 1.4).rounded() }

    let big = UIStackView()
    let small = UILabel()
    /// The account button, whose 32-point circle ends on the margin.
    weak var avatar: UIView?
    let words: String

    init(_ vc: UIViewController, title: String, mark: Bool, account: Bool) {
        words = title
        // The item's title only: the view controller's would rename its tab.
        vc.navigationItem.title = title
        vc.navigationItem.largeTitleDisplayMode = .never
        // At most 34 points: bigger text sizes grow the page, and the title
        // must still fit the bar's row.
        let size = min(UIFont.preferredFont(forTextStyle: .largeTitle).pointSize, 34)
        let font = UIFont.systemFont(ofSize: size, weight: .bold)
        let label = UILabel()
        label.text = title
        label.font = font
        label.textColor = .kInk
        label.accessibilityTraits = .header
        label.accessibilityIdentifier = "title"
        big.axis = .horizontal
        big.alignment = .center
        big.spacing = BrandBar.gap
        if mark {
            let m = UIImageView(image: UIImage(named: "KrateMark"))
            m.contentMode = .scaleAspectFit
            m.isAccessibilityElement = false
            m.accessibilityIdentifier = "title:mark"
            let side = BrandBar.side(font)
            m.widthAnchor.constraint(equalToConstant: side).isActive = true
            m.heightAnchor.constraint(equalToConstant: side).isActive = true
            big.addArrangedSubview(m)
        }
        big.addArrangedSubview(label)
        let item = UIBarButtonItem(customView: big)
        if #available(iOS 26.0, *) { item.hidesSharedBackground = true }
        vc.navigationItem.leftBarButtonItem = item
        vc.navigationItem.leftItemsSupplementBackButton = false
        if account {
            let item = accountItem()
            avatar = item.customView
            vc.navigationItem.rightBarButtonItem = item
        }
        small.text = title
        small.font = .preferredFont(forTextStyle: .headline)
        small.textColor = .kInk
        small.alpha = 0
        small.isAccessibilityElement = false
        // The bar sets its title view's own alpha in transitions, so the
        // fade lives on the label inside it.
        let holder = UIView()
        holder.addSubview(small)
        small.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            small.centerXAnchor.constraint(equalTo: holder.centerXAnchor),
            small.centerYAnchor.constraint(equalTo: holder.centerYAnchor),
            holder.widthAnchor.constraint(equalTo: small.widthAnchor),
            holder.heightAnchor.constraint(equalToConstant: 44),
        ])
        vc.navigationItem.titleView = holder
    }

    /// Fold the big title into the small one over the first 24 points.
    func scrolled(_ s: UIScrollView) {
        let p = max(0, min(1, (s.contentOffset.y + s.adjustedContentInset.top) / 24))
        if abs(big.alpha - (1 - p)) > 0.01 {
            big.alpha = 1 - p
            small.alpha = p
        }
    }

    /// The bar puts its first item on its own margin; the page's search
    /// field and chips sit on `sideMargin`. Line the title up with them.
    func align() {
        guard let w = big.window else { return }
        let want = sideMargin(w.bounds.width)
        let now = big.convert(CGPoint.zero, to: w).x - big.transform.tx
        let dx = (want - now).rounded()
        if big.transform.tx != dx { big.transform = CGAffineTransform(translationX: dx, y: 0) }
        if let a = avatar {
            let drawn: CGFloat = 32
            let end = a.convert(CGPoint(x: a.bounds.midX + drawn / 2, y: 0), to: w).x - a.transform.tx
            let ax = (w.bounds.width - want - end).rounded()
            if a.transform.tx != ax { a.transform = CGAffineTransform(translationX: ax, y: 0) }
        }
    }
}

/// The root tabs draw their own title (BrandBar) and say `.never`; a page
/// pushed on them that left its mode at `.automatic` would inherit that and
/// lose its large title. It keeps the large title it had.
@MainActor final class LargeTitles: NSObject, UINavigationControllerDelegate {
    static let shared = LargeTitles()
    func navigationController(_ nav: UINavigationController, willShow vc: UIViewController, animated: Bool) {
        if vc !== nav.viewControllers.first && vc.navigationItem.largeTitleDisplayMode == .automatic {
            vc.navigationItem.largeTitleDisplayMode = .always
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

/// The category row under Home's title: pills on the shared margin, the
/// chosen one filled in the accent. It stays under the navigation bar as
/// the list scrolls.
final class ChipBar: UICollectionReusableView {
    static let kind = "chip-bar"
    let scroll = UIScrollView()
    let row = UIStackView()
    let line = UIView()
    var buttons: [(String, UIButton)] = []
    var onPick: ((String) -> Void)?
    var chosen = ""

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .kBg
        scroll.showsHorizontalScrollIndicator = false
        scroll.alwaysBounceHorizontal = true
        row.axis = .horizontal
        row.spacing = 8
        row.alignment = .center
        row.isLayoutMarginsRelativeArrangement = true
        line.backgroundColor = .kLine
        line.alpha = 0
        addSubview(scroll)
        addSubview(line)
        scroll.addSubview(row)
        for v in [scroll, row, line] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor, constant: 2),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -6),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            row.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            row.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            row.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            row.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
            line.leadingAnchor.constraint(equalTo: leadingAnchor),
            line.trailingAnchor.constraint(equalTo: trailingAnchor),
            line.bottomAnchor.constraint(equalTo: bottomAnchor),
            line.heightAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale),
        ])
        for (key, word, _) in categories {
            let b = HitButton(configuration: .filled(), primaryAction: UIAction { [weak self] _ in self?.onPick?(key) })
            b.accessibilityIdentifier = "chip:\(key.isEmpty ? "all" : key)"
            b.accessibilityLabel = word
            b.setContentCompressionResistancePriority(.required, for: .horizontal)
            b.setContentHuggingPriority(.required, for: .horizontal)
            b.heightAnchor.constraint(greaterThanOrEqualToConstant: 32).isActive = true
            b.titleLabel?.adjustsFontForContentSizeCategory = true
            row.addArrangedSubview(b)
            buttons.append((key, b))
            paint(b, word, on: false)
        }
    }
    required init?(coder: NSCoder) { nil }

    func paint(_ b: UIButton, _ word: String, on: Bool) {
        var c = UIButton.Configuration.filled()
        c.title = word
        c.cornerStyle = .capsule
        c.baseBackgroundColor = on ? .kButton : .kAccentSoft
        c.baseForegroundColor = on ? .white : .kAccent
        c.titleLineBreakMode = .byClipping
        c.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 14, bottom: 6, trailing: 14)
        c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = kFont(.subheadline, .semibold)
            return a
        }
        b.configuration = c
        b.accessibilityTraits = on ? [.button, .selected] : .button
    }

    func show(_ key: String, pick: @escaping (String) -> Void) {
        onPick = pick
        chosen = key
        for (k, b) in buttons { paint(b, categories.first { $0.0 == k }?.1 ?? k, on: k == key) }
    }

    override func layoutSubviews() {
        let m = sideMargin(bounds.width)
        row.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
        super.layoutSubviews()
    }
}

// MARK: - Home

final class HomeVC: UIViewController, UICollectionViewDelegate {
    enum Sec: Hashable { case paste, recent, apps, status }
    enum Item: Hashable { case paste, recent(String), app(String), status(String) }
    enum Load { case loading, ok, offline }

    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Sec, Item>!
    var apps: [AppInfo] = []
    var byHash: [String: AppInfo] = [:]
    var recent: [Opened] = []
    var category = ""
    var load: Load = .loading
    var pasteShown = false
    weak var chipBar: ChipBar?
    let results = SearchVC(embedded: true)
    var brand: BrandBar!

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        brand = BrandBar(self, title: "Krate", mark: true, account: true)
        navigationItem.backButtonTitle = "Home"

        results.host = self
        let search = UISearchController(searchResultsController: results)
        search.searchResultsUpdater = results
        search.showsSearchResultsController = true
        search.searchBar.placeholder = "Search apps and makers"
        search.searchBar.delegate = results
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false
        navigationItem.preferredSearchBarPlacement = .stacked
        definesPresentationContext = true
        pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: [UTType.url.identifier, UTType.plainText.identifier])

        cv = UICollectionView(frame: view.bounds, collectionViewLayout: layout())
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .kBg
        cv.delegate = self
        cv.alwaysBounceVertical = true
        cv.refreshControl = UIRefreshControl()
        cv.refreshControl?.addAction(UIAction { [weak self] _ in self?.reload() }, for: .valueChanged)
        view.addSubview(cv)
        makeSource()
        // The list from the hub changes with the age limit or a block;
        // Library changes only touch the row of recent apps.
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
        reload()
        checkPasteboard()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        brand.align()
    }

    var warmed = false
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        brand.align()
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
        let cfg = UICollectionViewCompositionalLayoutConfiguration()
        let bar = NSCollectionLayoutBoundarySupplementaryItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(52)),
                                                              elementKind: ChipBar.kind, alignment: .top)
        bar.pinToVisibleBounds = true
        bar.zIndex = 10
        cfg.boundarySupplementaryItems = [bar]
        return UICollectionViewCompositionalLayout(sectionProvider: { [weak self] index, env in
            guard let self, let sec = self.ds?.sectionIdentifier(for: index) else { return cardsSection(env) }
            let m = sideMargin(env.container.contentSize.width)
            switch sec {
            case .paste, .status:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(120)))
                let group = NSCollectionLayoutGroup.vertical(layoutSize: item.layoutSize, subitems: [item])
                let s = NSCollectionLayoutSection(group: group)
                s.contentInsets = NSDirectionalEdgeInsets(top: sec == .paste ? 8 : 24, leading: m, bottom: 8, trailing: m)
                // The skeleton sits under the heading the cards will have,
                // so nothing moves when they land.
                if sec == .status && self.load == .loading {
                    s.contentInsets.top = 0
                    s.boundarySupplementaryItems = [headerItem()]
                    s.supplementaryContentInsetsReference = .none
                }
                return s
            case .recent:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .absolute(80), heightDimension: .estimated(112)))
                let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .absolute(80), heightDimension: .estimated(112)), subitems: [item])
                let s = NSCollectionLayoutSection(group: group)
                s.orthogonalScrollingBehavior = .continuous
                s.interGroupSpacing = 16
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 16, trailing: m)
                s.boundarySupplementaryItems = [headerItem()]
                s.supplementaryContentInsetsReference = .none
                return s
            case .apps:
                let s = cardsSection(env)
                s.boundarySupplementaryItems = [headerItem()]
                s.supplementaryContentInsetsReference = .none
                return s
            }
        }, configuration: cfg)
    }

    func makeSource() {
        let card = UICollectionView.CellRegistration<AppCard, String> { [weak self] cell, _, hash in
            guard let app = self?.byHash[hash] else { return }
            cell.show(app)
            cell.onOpen = { Router.run(app) }
        }
        let recentCell = UICollectionView.CellRegistration<RecentCell, String> { [weak self] cell, _, hash in
            if let o = self?.recent.first(where: { $0.app.hash == hash }) { cell.show(o.app) }
        }
        let paste = UICollectionView.CellRegistration<PasteCell, Item> { [weak self] cell, _, _ in
            cell.show(target: self)
        }
        let status = UICollectionView.CellRegistration<StatusCell, String> { [weak self] cell, _, _ in
            guard let self else { return }
            if self.load == .loading { cell.showLoading() } else { cell.show(self.statusConfig()) }
        }
        ds = UICollectionViewDiffableDataSource<Sec, Item>(collectionView: cv) { cv, path, item in
            switch item {
            case .app(let h): return cv.dequeueConfiguredReusableCell(using: card, for: path, item: h)
            case .recent(let h): return cv.dequeueConfiguredReusableCell(using: recentCell, for: path, item: h)
            case .paste: return cv.dequeueConfiguredReusableCell(using: paste, for: path, item: item)
            case .status(let s): return cv.dequeueConfiguredReusableCell(using: status, for: path, item: s)
            }
        }
        let header = UICollectionView.SupplementaryRegistration<Header>(elementKind: UICollectionView.elementKindSectionHeader) { [weak self] h, _, path in
            guard let self, let sec = self.ds.sectionIdentifier(for: path.section) else { return }
            switch sec {
            case .recent:
                h.show("Recently opened", more: ("See all", { [weak self] in self?.tabBarController?.selectedIndex = 2 }))
            case .apps, .status:
                h.show(self.category.isEmpty ? "All apps" : (categories.first { $0.0 == self.category }?.1 ?? ""))
            default: h.show("")
            }
        }
        let bar = UICollectionView.SupplementaryRegistration<ChipBar>(elementKind: ChipBar.kind) { [weak self] b, _, _ in
            guard let self else { return }
            b.show(self.category) { [weak self] key in self?.pick(key) }
            self.chipBar = b
        }
        ds.supplementaryViewProvider = { cv, kind, path in
            kind == ChipBar.kind ? cv.dequeueConfiguredReusableSupplementary(using: bar, for: path)
                : cv.dequeueConfiguredReusableSupplementary(using: header, for: path)
        }
    }

    func statusConfig() -> UIContentUnavailableConfiguration {
        if load == .offline { return offlineState { [weak self] in self?.reload() } }
        if load == .loading { return UIContentUnavailableConfiguration.loading() }
        var c = UIContentUnavailableConfiguration.empty()
        if category.isEmpty {
            c.image = UIImage(systemName: "paperplane")
            c.text = "Open an app someone sent you"
            c.secondaryText = "Tap a Krate link in Messages, WhatsApp or Mail, or open a .krate file from Files. It opens here in seconds."
            var b = UIButton.Configuration.filled()
            b.title = "Open a file"
            b.baseBackgroundColor = .kButton
            b.cornerStyle = .capsule
            c.button = b
            c.buttonProperties.primaryAction = UIAction { _ in Router.pickFile() }
        } else {
            let word = categories.first { $0.0 == category }?.1 ?? ""
            c.image = UIImage(systemName: categories.first { $0.0 == category }?.2 ?? "square.grid.2x2")
            c.text = "No \(word.lowercased()) apps yet"
            c.secondaryText = "New apps are added all the time. See everything on Krate for now."
            var b = UIButton.Configuration.tinted()
            b.title = "Show all apps"
            b.cornerStyle = .capsule
            c.button = b
            c.buttonProperties.primaryAction = UIAction { [weak self] _ in self?.pick("") }
        }
        return c
    }

    func apply() {
        var snap = NSDiffableDataSourceSnapshot<Sec, Item>()
        // A chosen category shows just its apps; the rest is for "All".
        if category.isEmpty {
            if pasteShown { snap.appendSections([.paste]); snap.appendItems([.paste]) }
            if !recent.isEmpty {
                snap.appendSections([.recent])
                snap.appendItems(recent.prefix(12).map { .recent($0.app.hash) })
            }
        }
        if apps.isEmpty {
            snap.appendSections([.status])
            let key = "\(load)-\(category)"
            snap.appendItems([.status(key)])
            snap.reconfigureItems([.status(key)])
        } else {
            snap.appendSections([.apps])
            snap.appendItems(apps.map { .app($0.hash) })
            snap.reloadSections([.apps])
        }
        ds.apply(snap, animatingDifferences: false)
        // The status section's heading follows the load state (loading has
        // one, an empty or offline list does not): ask the layout again.
        if apps.isEmpty { cv.collectionViewLayout.invalidateLayout() }
        chipBar?.show(category) { [weak self] key in self?.pick(key) }
    }

    func pick(_ key: String) {
        guard key != category else { return }
        category = key
        UISelectionFeedbackGenerator().selectionChanged()
        reload()
    }

    func refreshRecent() {
        let now = Settings.library.filter { Settings.allows($0.app.age) && !Settings.blocked.contains($0.app.author) }
        guard now.map(\.app.hash) != recent.map(\.app.hash) else { return }
        recent = now
        apply()
    }

    func reload() {
        recent = Settings.library.filter { Settings.allows($0.app.age) && !Settings.blocked.contains($0.app.author) }
        if apps.isEmpty { load = .loading }
        apply()
        let asked = category
        Task {
            do {
                let found = try await Hub.list(category: asked)
                guard asked == category else { return }
                apps = found
                load = .ok
            } catch {
                apps = []
                load = .offline
            }
            byHash = Dictionary(apps.map { ($0.hash, $0) }, uniquingKeysWith: { a, _ in a })
            cv.refreshControl?.endRefreshing()
            apply()
            print("index: \(apps.count) apps, age \(Settings.age), category \(category.isEmpty ? "all" : category)")
        }
    }

    /// A hairline under the category row once the list runs beneath it.
    func scrollViewDidScroll(_ s: UIScrollView) {
        if s === cv { brand.scrolled(s) }
        guard s === cv, let bar = chipBar else { return }
        let under = bar.frame.minY > s.contentOffset.y + s.adjustedContentInset.top + 0.5 ? 0 : (s.contentOffset.y + s.adjustedContentInset.top > 1 ? 1 : 0)
        if bar.line.alpha != CGFloat(under) { bar.line.alpha = CGFloat(under) }
    }

    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        guard let item = ds.itemIdentifier(for: path) else { return }
        switch item {
        case .app(let h): if let app = byHash[h] { Router.page(app, from: self) }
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
}

/// "Open the link you copied", with the system's Paste button: iOS reads
/// the clipboard for the tap, and asks nothing.
final class PasteCell: UICollectionViewCell {
    var control: UIPasteControl?
    let panel = Panel(radius: 18, color: .kAccentSoft)
    override init(frame: CGRect) {
        super.init(frame: frame)
        panel.layer.borderWidth = 0
        let glyph = UIImageView(image: UIImage(systemName: "link", withConfiguration: UIImage.SymbolConfiguration(textStyle: .title3, scale: .medium)))
        glyph.tintColor = .kAccent
        glyph.setContentHuggingPriority(.required, for: .horizontal)
        let title = label("Open the link you copied", .headline, .semibold)
        let words = label("Someone sent you a Krate app? It opens right here.", .subheadline, color: .kInk2)
        var cfg = UIPasteControl.Configuration()
        cfg.displayMode = .iconAndLabel
        cfg.cornerStyle = .capsule
        cfg.baseBackgroundColor = .kButton
        cfg.baseForegroundColor = .white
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

// MARK: - Search

final class SearchVC: UIViewController, UICollectionViewDelegate, UISearchResultsUpdating, UISearchBarDelegate {
    enum Sec: Hashable { case browse, results, status }
    enum Item: Hashable { case browse(String), app(String), status(String) }
    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Sec, Item>!
    let search = UISearchController(searchResultsController: nil)
    var query = ""
    var category = ""
    var results: [AppInfo] = []
    var byHash: [String: AppInfo] = [:]
    var state = "idle"
    var pending: Task<Void, Never>?
    /// As Home's search results: Home's search bar drives it, and pages
    /// open on Home's navigation.
    let embedded: Bool
    weak var host: UIViewController?
    var brand: BrandBar?
    func scrollViewDidScroll(_ s: UIScrollView) { brand?.scrolled(s) }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        brand?.align()
    }

    init(embedded: Bool = false) {
        self.embedded = embedded
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        if !embedded {
            brand = BrandBar(self, title: "Search", mark: false, account: false)
            search.searchResultsUpdater = self
            search.obscuresBackgroundDuringPresentation = false
            search.searchBar.placeholder = "Search apps and makers"
            search.searchBar.delegate = self
            navigationItem.searchController = search
            navigationItem.hidesSearchBarWhenScrolling = false
            navigationItem.preferredSearchBarPlacement = .stacked
        }
        cv = UICollectionView(frame: view.bounds, collectionViewLayout: UICollectionViewCompositionalLayout { [weak self] index, env in
            guard let self, let sec = self.ds?.sectionIdentifier(for: index) else { return cardsSection(env) }
            switch sec {
            case .browse:
                let columns = env.container.effectiveContentSize.width > 600 ? 3 : 2
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1 / CGFloat(columns)), heightDimension: .estimated(96)))
                let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(96)),
                                                               repeatingSubitem: item, count: columns)
                group.interItemSpacing = .fixed(12)
                let s = NSCollectionLayoutSection(group: group)
                s.interGroupSpacing = 12
                let m = sideMargin(env.container.contentSize.width)
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 24, trailing: m)
                s.boundarySupplementaryItems = [headerItem()]
                s.supplementaryContentInsetsReference = .none
                return s
            case .results:
                let s = cardsSection(env)
                s.boundarySupplementaryItems = [headerItem()]
                s.supplementaryContentInsetsReference = .none
                return s
            case .status:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(300)))
                let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
                let m = sideMargin(env.container.contentSize.width)
                s.contentInsets = NSDirectionalEdgeInsets(top: 24, leading: m, bottom: 24, trailing: m)
                return s
            }
        })
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .kBg
        cv.delegate = self
        cv.keyboardDismissMode = .onDrag
        view.addSubview(cv)
        let card = UICollectionView.CellRegistration<AppCard, String> { [weak self] cell, _, hash in
            guard let app = self?.byHash[hash] else { return }
            cell.show(app)
            cell.onOpen = { Router.run(app) }
        }
        let tileCell = UICollectionView.CellRegistration<BrowseCell, String> { cell, _, key in
            if let c = categories.first(where: { $0.0 == key }) { cell.show(c.1, symbol: c.2) }
        }
        let status = UICollectionView.CellRegistration<StatusCell, String> { [weak self] cell, _, _ in
            guard let self else { return }
            cell.show(self.statusConfig())
        }
        ds = UICollectionViewDiffableDataSource<Sec, Item>(collectionView: cv) { cv, path, item in
            switch item {
            case .app(let h): return cv.dequeueConfiguredReusableCell(using: card, for: path, item: h)
            case .browse(let k): return cv.dequeueConfiguredReusableCell(using: tileCell, for: path, item: k)
            case .status(let s): return cv.dequeueConfiguredReusableCell(using: status, for: path, item: s)
            }
        }
        let header = UICollectionView.SupplementaryRegistration<Header>(elementKind: UICollectionView.elementKindSectionHeader) { [weak self] h, _, path in
            guard let self, let sec = self.ds.sectionIdentifier(for: path.section) else { return }
            if sec == .browse { h.show("Browse by category") }
            else {
                let word: String = categories.first(where: { $0.0 == self.category })?.1 ?? ""
                let title: String = self.query.isEmpty ? word : "Results"
                if self.category.isEmpty || !self.query.isEmpty {
                    h.show(title)
                } else {
                    let clear: () -> Void = { [weak self] in self?.choose("") }
                    h.show(title, more: ("Clear", clear))
                }
            }
        }
        ds.supplementaryViewProvider = { cv, _, path in cv.dequeueConfiguredReusableSupplementary(using: header, for: path) }
        NotificationCenter.default.addObserver(forName: .kList, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.find() }
        }
        apply()
    }

    func statusConfig() -> UIContentUnavailableConfiguration {
        switch state {
        case "offline": return offlineState { [weak self] in self?.find() }
        case "loading": return .loading()
        default:
            var c = UIContentUnavailableConfiguration.search()
            c.text = query.isEmpty ? "Nothing here yet" : "No apps match \u{201C}\(query)\u{201D}"
            c.secondaryText = query.isEmpty ? "New apps are added all the time." : "Check the spelling, or try a maker's name or a category."
            return c
        }
    }

    func apply() {
        var snap = NSDiffableDataSourceSnapshot<Sec, Item>()
        if query.isEmpty && category.isEmpty {
            snap.appendSections([.browse])
            snap.appendItems(categories.dropFirst().map { .browse($0.0) })
        } else if results.isEmpty {
            snap.appendSections([.status])
            let key = "\(state)-\(query)-\(category)"
            snap.appendItems([.status(key)])
        } else {
            snap.appendSections([.results])
            snap.appendItems(results.map { .app($0.hash) })
            snap.reloadSections([.results])
        }
        ds.apply(snap, animatingDifferences: false)
    }

    func choose(_ key: String) {
        category = key
        find()
    }

    func updateSearchResults(for controller: UISearchController) {
        let q = (controller.searchBar.text ?? "").trimmingCharacters(in: .whitespaces)
        guard q != query else { return }
        query = q
        pending?.cancel()
        pending = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 250_000_000)
            if Task.isCancelled { return }
            self?.find()
        }
    }

    func find() {
        guard !(query.isEmpty && category.isEmpty) else {
            results = []
            apply()
            return
        }
        state = "loading"
        if results.isEmpty { apply() }
        let q = query, c = category
        Task {
            do {
                let found = try await Hub.list(q: q, category: c)
                guard q == query, c == category else { return }
                results = found
                state = "ok"
            } catch {
                results = []
                state = "offline"
            }
            byHash = Dictionary(results.map { ($0.hash, $0) }, uniquingKeysWith: { a, _ in a })
            apply()
        }
    }

    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        switch ds.itemIdentifier(for: path) {
        case .browse(let k): choose(k)
        case .app(let h): if let app = byHash[h] { Router.page(app, from: host ?? self) }
        default: break
        }
    }
}

final class BrowseCell: UICollectionViewCell {
    let panel = Panel(radius: 18)
    let glyph = UIImageView()
    let word = label("", .headline, .semibold, lines: 2)
    override init(frame: CGRect) {
        super.init(frame: frame)
        glyph.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .title2, scale: .medium)
        glyph.tintColor = .kAccent
        glyph.contentMode = .left
        let s = stack([glyph, word], spacing: 10, align: .leading)
        contentView.addSubview(panel)
        panel.addSubview(s)
        for v in [panel, s] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            panel.topAnchor.constraint(equalTo: contentView.topAnchor),
            panel.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            panel.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            panel.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            s.topAnchor.constraint(equalTo: panel.topAnchor, constant: 16),
            s.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 16),
            s.trailingAnchor.constraint(lessThanOrEqualTo: panel.trailingAnchor, constant: -12),
            s.bottomAnchor.constraint(equalTo: panel.bottomAnchor, constant: -16),
        ])
        isAccessibilityElement = true
        accessibilityTraits = .button
    }
    required init?(coder: NSCoder) { nil }
    func show(_ text: String, symbol: String) {
        word.text = text
        glyph.image = UIImage(systemName: symbol)
        accessibilityLabel = text
    }
}

// MARK: - An app's page

final class AppPageVC: UIViewController {
    var app: AppInfo
    let scroll = UIScrollView()
    let shot = UIImageView()

    init(app: AppInfo) {
        self.app = app
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        DispatchQueue.main.async { MainActor.assumeIsolated { Timing.drawn("page") } }
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        Timing.shown("page")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        navigationItem.largeTitleDisplayMode = .never
        let share = UIBarButtonItem(image: UIImage(systemName: "square.and.arrow.up"), primaryAction: UIAction { [weak self] _ in self?.shareLink() })
        share.accessibilityLabel = "Share link"
        navigationItem.rightBarButtonItem = share
        scroll.alwaysBounceVertical = true
        view.addSubview(scroll)
        scroll.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.topAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        build()
        // The list carries what a card needs; the page asks for the rest.
        Task {
            if let fuller = try? await Hub.meta(app.hash) {
                var a = app
                if a.summary.isEmpty { a.summary = fuller.summary }
                if a.data.isEmpty { a.data = fuller.data }
                if a.age.isEmpty { a.age = fuller.age }
                if a.category.isEmpty { a.category = fuller.category }
                a.bigger = fuller.bigger
                if a != app { app = a; build() }
            }
        }
    }

    func build() {
        scroll.subviews.forEach { $0.removeFromSuperview() }
        let icon = IconView(side: 96)
        icon.show(app)
        let name = label(app.name, .title2, .bold)
        name.accessibilityTraits = .header
        let maker = label(app.author.isEmpty ? "Krate app" : app.author, .subheadline, color: .kInk2)
        let allowed = Settings.allows(app.age)
        let open = button(allowed ? "Open" : "Rated \(app.age)", .filled, big: false) { [weak self] in
            guard let self else { return }
            Router.run(self.app)
        }
        open.accessibilityLabel = allowed ? "Open \(app.name)" : "\(app.name) is rated \(app.age)"
        let openRow = stack([open, UIView()], axis: .horizontal)
        let words = stack([name, maker, openRow], spacing: 4, align: .fill)
        words.setCustomSpacing(12, after: maker)
        let head = stack([icon, words], axis: .horizontal, spacing: 16, align: .center)

        // Rating, category and maker in one strip, as a store page reads.
        let facts = stack([], axis: .horizontal, spacing: 0)
        facts.distribution = .fillEqually
        for (title, value) in [("Rating", app.age.isEmpty ? "Any age" : app.age), ("Category", app.categoryWord.isEmpty ? "App" : app.categoryWord),
                               ("Maker", app.author.isEmpty ? "Unknown" : app.author)] {
            let t = label(title.uppercased(), .caption2, .semibold, color: .kInk3, lines: 1, align: .center)
            let v = label(value, .headline, .semibold, color: .kInk2, lines: 1, align: .center)
            v.adjustsFontSizeToFitWidth = true
            v.minimumScaleFactor = 0.7
            let cell = stack([t, v], spacing: 4, align: .fill)
            cell.isAccessibilityElement = true
            cell.accessibilityLabel = "\(title): \(value)"
            facts.addArrangedSubview(cell)
        }
        let factsBox = Panel(radius: 16)
        factsBox.addSubview(facts)
        facts.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            facts.topAnchor.constraint(equalTo: factsBox.topAnchor, constant: 12),
            facts.leadingAnchor.constraint(equalTo: factsBox.leadingAnchor, constant: 8),
            facts.trailingAnchor.constraint(equalTo: factsBox.trailingAnchor, constant: -8),
            facts.bottomAnchor.constraint(equalTo: factsBox.bottomAnchor, constant: -12),
        ])

        shot.image = Pics.cached("shot", app.hash) ?? cover(app.name)
        shot.contentMode = .scaleAspectFill
        shot.clipsToBounds = true
        shot.layer.cornerRadius = 18
        shot.layer.cornerCurve = .continuous
        shot.isAccessibilityElement = true
        shot.accessibilityLabel = "Picture of \(app.name)"
        shot.heightAnchor.constraint(equalTo: shot.widthAnchor, multiplier: 0.56).isActive = true
        Task { [weak self] in if let img = await Pics.get("shot", self?.app.hash ?? "") { self?.shot.image = img } }

        var parts: [UIView] = [head, factsBox, shot]
        if let bigger = app.bigger {
            // Said once, plainly, before anyone opens it: it still opens.
            let note = line(symbol: "desktopcomputer", bigger, tint: .kInk2)
            note.accessibilityLabel = bigger
            parts.insert(note, at: 1)
        }
        if !allowed {
            let note = label("This iPhone opens apps rated up to \(Settings.age). You can change that in Settings.", .footnote, color: .kInk2)
            parts.insert(note, at: 1)
        }
        parts.append(section("About", [label(app.summary.isEmpty ? "\(app.name) is a Krate app by \(app.author.isEmpty ? "its maker" : app.author)." : app.summary, .body)]))

        var can: [UIView] = app.data.map { line(symbol: "checkmark.shield", $0) }
        if can.isEmpty { can = [line(symbol: "checkmark.shield", "It keeps nothing about you, and asks before it uses anything on this iPhone.")] }
        can.append(label("Before it opens, Krate shows what it wants to use, and you decide. It asks every time.", .footnote, color: .kInk3))
        parts.append(section("What it can do", can))

        let report = button("Report a problem", .tinted, image: "exclamationmark.bubble", big: true) { [weak self] in self?.report() }
        let share = button("Share link", .tinted, image: "square.and.arrow.up", big: true) { [weak self] in self?.shareLink() }
        let actions = stack([share, report], axis: .vertical, spacing: 10)
        parts.append(actions)
        parts.append(label("Every app on Krate is checked before it's listed. Report anything that looks wrong and Krate will look at it.", .footnote, color: .kInk3))

        let all = stack(parts, spacing: 20)
        all.setCustomSpacing(16, after: head)
        scroll.addSubview(all)
        all.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            all.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 12),
            all.leadingAnchor.constraint(equalTo: scroll.frameLayoutGuide.leadingAnchor, constant: 20),
            all.trailingAnchor.constraint(equalTo: scroll.frameLayoutGuide.trailingAnchor, constant: -20),
            all.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -32),
            all.widthAnchor.constraint(lessThanOrEqualToConstant: 720),
        ])
    }

    func section(_ title: String, _ body: [UIView]) -> UIView {
        let t = label(title, .title3, .bold)
        t.accessibilityTraits = .header
        return stack([t] + body, spacing: 10)
    }

    func line(symbol: String, _ words: String, tint: UIColor = .kGreen) -> UIView {
        let g = UIImageView(image: UIImage(systemName: symbol))
        g.tintColor = tint
        g.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .body)
        g.setContentHuggingPriority(.required, for: .horizontal)
        let l = label(words, .body)
        let row = stack([g, l], axis: .horizontal, spacing: 10, align: .firstBaseline)
        row.isAccessibilityElement = true
        row.accessibilityLabel = words
        return row
    }

    func shareLink() {
        guard let url = URL(string: app.link) else { return }
        let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = view
        present(sheet, animated: true)
    }

    func report() {
        let r = ReportVC(app: app)
        r.onBlocked = { [weak self] in self?.navigationController?.popToRootViewController(animated: true) }
        present(UINavigationController(rootViewController: r), animated: true)
    }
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
        content.addArrangedSubview(button("Done", .filled) { [weak self] in self?.dismiss(animated: true) })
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
        web.stopLoading()
        web.loadHTMLString("", baseURL: nil)
    }

    func close() {
        stop()
        dismiss(animated: true) { WarmWeb.prepare() }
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
        let sheet = UIActivityViewController(activityItems: [link], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = view
        present(sheet, animated: true)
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
    override func scrollViewDidScroll(_ s: UIScrollView) { brand.scrolled(s) }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        brand.align()
    }
    var items: [Opened] = []

    override func viewDidLoad() {
        super.viewDidLoad()
        brand = BrandBar(self, title: "Library", mark: false, account: false)
        tableView.backgroundColor = .kBg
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

    func reload() {
        items = Settings.library
        tableView.reloadData()
        if items.isEmpty {
            var c = UIContentUnavailableConfiguration.empty()
            c.image = UIImage(systemName: "square.stack")
            c.text = "Apps you open show up here"
            c.secondaryText = "Open a Krate link someone sent you, or a .krate file from Files, Messages or WhatsApp."
            c.textProperties.font = kFont(.title3, .semibold)
            c.secondaryTextProperties.color = .kInk2
            var b = UIButton.Configuration.filled()
            b.title = "Open a file"
            b.baseBackgroundColor = .kButton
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
        cell.onOpen = { Router.run(o.app) }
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
        open = button("Open", .tinted, big: false) { [weak self] in self?.onOpen?() }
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
    func show(_ o: Opened) {
        icon.show(o.app)
        name.text = o.app.name
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .full
        let ago = Date().timeIntervalSince(o.at) < 60 ? "just now" : f.localizedString(for: o.at, relativeTo: Date())
        // The maker is on the app's page; here it would cut the line short.
        when.text = "Opened \(ago)"
        accessibilityLabel = o.app.author.isEmpty ? "\(o.app.name), opened \(ago)" : "\(o.app.name) by \(o.app.author), opened \(ago)"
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
        reload()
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
        [FormSection(header: "Open apps rated up to",
                     footer: "Every app on Krate says who it's for when it's published: whether it has scary or violent parts, adult themes, chat with strangers, or real-money spending.",
                     rows: Settings.ages.map { a in
                         Row(title: a, detail: Settings.ageWords[a], kind: .check(Settings.age == a)) { [weak self] in
                             Settings.age = a
                             self?.reload()
                         }
                     })]
    }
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
        taps += 1
        if taps == 7 {
            Settings.testing.toggle()
            toast(Settings.testing ? "Testing options are on, in Settings" : "Testing options are off")
            taps = 0
        }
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
        guard signedIn else { return nil }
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
    var mine: [[String: Any]]?
    var appsProblem = false
    var shownSignedIn = Account.shared.signedIn
    /// Signed in while the sign-in sheet was up: the change plays once it
    /// has gone, where it can be seen.
    var pending = false

    override func viewDidLoad() {
        super.viewDidLoad()
        brand = BrandBar(self, title: "Account", mark: false, account: false)
        // A grouped list leaves 35 points over its first card when it has no
        // header; the card sits closer under the title, as Home's search does.
        let top = UIView(frame: CGRect(x: 0, y: 0, width: 0, height: 8))
        top.heightAnchor.constraint(equalToConstant: 8).isActive = true
        tableView.tableHeaderView = top
        NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.changed() }
        }
        NotificationCenter.default.addObserver(forName: .kSheetGone, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { if self?.pending == true { self?.changed() } }
        }
        refresh()
    }

    override func scrollViewDidScroll(_ s: UIScrollView) { brand.scrolled(s) }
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
            if let card = tableView.cellForRow(at: IndexPath(row: 0, section: 0)) { Motion.pop(card.contentView, delay: 0.1, seconds: 0.5) }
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
                    let (_, o) = try await Hub.json("/my/apps", signed: true)
                    mine = o["apps"] as? [[String: Any]] ?? []
                    appsProblem = false
                    for a in mine ?? [] where (a["icon_own"] as? Bool) == true {
                        if let h = a["hash"] as? String, Pics.cached("icon", h) == nil {
                            Task { if await Pics.get("icon", h) != nil { self.reload() } }
                        }
                    }
                } catch { appsProblem = true }
            }
            reload()
        }
    }

    override func build() -> [FormSection] {
        let help = FormSection(header: "Help", rows: [
            Row(title: "Help and support", icon: tile("questionmark", .systemGreen), kind: .link, id: "row:help") { openWeb("https://krate.tech/faq/") },
            Row(title: "Report a problem", icon: tile("exclamationmark.bubble.fill", .systemOrange), id: "row:problem") { [weak self] in
                self?.present(ProblemNav(), animated: true)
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
            apps = mine.map { a in
                let name = a["name"] as? String ?? "App"
                let hash = a["hash"] as? String ?? ""
                let unlisted = (a["unlisted"] as? Bool) == true
                return Row(title: name, detail: (unlisted ? "Unlisted \u{00B7} " : "") + publishedWords(a["published"]),
                           icon: appTile(hash, side: 40)) { [weak self] in self?.mineActions(a) }
            }
            if apps.isEmpty {
                apps = [Row(title: "No apps yet", detail: "Make an app at krate.tech on a computer and publish it. It shows up here, with its link.",
                            icon: tile("plus.square.dashed", .systemGray), kind: .info, id: "row:apps-empty")]
            }
        } else {
            apps = [Row(title: "Loading your apps\u{2026}", kind: .info, id: "row:apps-loading")]
        }
        let count = mine.map { $0.isEmpty ? "" : " \u{00B7} \($0.count)" } ?? ""
        return [
            FormSection(rows: [profile]),
            FormSection(header: "Your apps\(count)", rows: apps),
            settings,
            help,
            about,
            FormSection(rows: [Row(title: "Sign out", kind: .danger, centered: true, id: "row:signout") { [weak self] in self?.confirmSignOut() }]),
            FormSection(footer: "Deletes your Krate account and what's in it. You'll see exactly what goes before anything is deleted.",
                        rows: [Row(title: "Delete account", kind: .danger, centered: true, id: "row:delete") { [weak self] in self?.push(DeleteAccountVC()) }]),
        ]
    }

    func publishedWords(_ v: Any?) -> String {
        guard let n = (v as? NSNumber)?.doubleValue, n > 0 else { return "Published" }
        let when = Date(timeIntervalSince1970: n > 1e11 ? n / 1000 : n)
        return "Published \(when.formatted(date: .abbreviated, time: .omitted))"
    }

    func mineActions(_ a: [String: Any]) {
        guard let hash = a["hash"] as? String else { return }
        let name = a["name"] as? String ?? "App"
        let me = Account.shared.me ?? [:]
        let app = AppInfo(hash: hash, name: name, summary: a["description"] as? String ?? "", author: me["login"] as? String ?? "")
        let sheet = UIAlertController(title: name, message: app.link, preferredStyle: .actionSheet)
        sheet.addAction(UIAlertAction(title: "Open", style: .default) { _ in Router.run(app) })
        sheet.addAction(UIAlertAction(title: "Share link", style: .default) { [weak self] _ in
            guard let u = URL(string: app.link) else { return }
            let s = UIActivityViewController(activityItems: [u], applicationActivities: nil)
            s.popoverPresentationController?.sourceView = self?.view
            self?.present(s, animated: true)
        })
        sheet.addAction(UIAlertAction(title: "Copy link", style: .default) { _ in
            UIPasteboard.general.string = app.link
            Settings.d.set(UIPasteboard.general.changeCount, forKey: "pasteSeen")
            toast("Link copied")
        })
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        sheet.popoverPresentationController?.sourceView = view
        present(sheet, animated: true)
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

/// Studio's first run, on the phone: the same fan of real apps springing
/// open, the same rise of the words and the one dark button, the same
/// slide between steps and the same dots. Three steps say what Krate is,
/// then an optional sign-in. Skip at the top leaves at any time.
final class FirstRunVC: UIViewController {
    var onDone: (() -> Void)?
    let stage = UIView()
    let dots = StepDots(count: 4)
    var skip: UIButton!
    var at = -1
    var scene: UIView?

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask { .portrait }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        var sc = UIButton.Configuration.plain()
        sc.title = "Skip"
        sc.baseForegroundColor = .kInk2
        sc.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 14, bottom: 10, trailing: 14)
        skip = UIButton(configuration: sc, primaryAction: UIAction { [weak self] _ in self?.finish() })
        skip.accessibilityIdentifier = "tap:skip"
        for v in [stage, dots, skip!] as [UIView] {
            view.addSubview(v)
            v.translatesAutoresizingMaskIntoConstraints = false
        }
        NSLayoutConstraint.activate([
            skip.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 4),
            skip.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -8),
            skip.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            stage.topAnchor.constraint(equalTo: skip.bottomAnchor),
            stage.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            stage.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            stage.bottomAnchor.constraint(equalTo: dots.topAnchor, constant: -12),
            dots.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            dots.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -18),
        ])
        for (dir, sel) in [(UISwipeGestureRecognizer.Direction.left, #selector(swipedOn)), (.right, #selector(swipedBack))] {
            let g = UISwipeGestureRecognizer(target: self, action: sel)
            g.direction = dir
            view.addGestureRecognizer(g)
        }
        NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.at == 3, Account.shared.signedIn else { return }
                self.welcomed()
            }
        }
    }

    // Built as soon as the screen has its size, before its first frame.
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if at < 0, view.bounds.width > 0 { go(0) }
    }

    @objc func swipedOn() { if at < 3 { go(at + 1) } }
    @objc func swipedBack() { if at > 0 { go(at - 1, back: true) } }

    func forward() {
        // Signed in already: no sign-in step to show.
        if at >= 2 && Account.shared.signedIn { return finish() }
        if at >= 3 { return finish() }
        go(at + 1)
    }

    func go(_ i: Int, back: Bool = false) {
        let old = scene
        at = i
        dots.select(i)
        UIView.animate(withDuration: 0.2) { self.skip.alpha = i == 3 ? 0 : 1 }
        let next = build(i)
        stage.addSubview(next)
        next.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            next.topAnchor.constraint(equalTo: stage.topAnchor),
            next.bottomAnchor.constraint(equalTo: stage.bottomAnchor),
            next.leadingAnchor.constraint(equalTo: stage.leadingAnchor),
            next.trailingAnchor.constraint(equalTo: stage.trailingAnchor),
        ])
        stage.layoutIfNeeded()
        scene = next
        // The first step is there from the first frame; later ones slide.
        if old != nil { Motion.obIn(next, back: back) }
        if let old {
            UIView.animate(withDuration: Motion.off ? 0 : 0.22, animations: {
                old.alpha = 0
                old.transform = CGAffineTransform(translationX: back ? 24 : -24, y: 0)
            }, completion: { _ in old.removeFromSuperview() })
        }
        UIAccessibility.post(notification: .screenChanged, argument: next)
        print("first: step \(i + 1)")
    }

    /// One step: its picture, its headline and line, its button; each
    /// rises in on Studio's timings (0.35, 0.44, 0.55 s).
    func build(_ i: Int) -> UIView {
        let page = UIView()
        let w = view.bounds.width
        let picture: UIView
        let title: String, words: String
        switch i {
        case 0:
            picture = Fan(width: w)
            title = "Apps people send you open here"
            words = "Tap a Krate link or a .krate file in Messages, WhatsApp or Mail. It opens in seconds, with nothing to install."
        case 1:
            picture = AsksCard(width: w)
            title = "Every app asks first"
            words = "Before an app opens, Krate shows what it wants to use. You decide, every time."
        case 2:
            picture = MenuPicture(width: w)
            title = "You're in charge"
            words = "Touch and hold the top of any app for Krate's menu. Close it, report it, or block its maker."
        default:
            let mark = UIImageView(image: UIImage(named: "KrateMark.png") ?? UIImage(contentsOfFile: Bundle.main.path(forResource: "KrateMark", ofType: "png") ?? ""))
            mark.contentMode = .scaleAspectFit
            mark.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([mark.widthAnchor.constraint(equalToConstant: 72), mark.heightAnchor.constraint(equalToConstant: 72)])
            Motion.bootIn(mark, delay: 0.15)
            picture = mark
            title = "Keep your apps with you"
            words = "Sign in to publish your own apps and find them on every device. You don't need an account to open apps."
        }
        let h = UILabel()
        h.attributedText = NSAttributedString(string: title, attributes: [
            .font: UIFontMetrics(forTextStyle: .largeTitle).scaledFont(for: .systemFont(ofSize: 30, weight: .semibold), maximumPointSize: 40),
            .kern: -0.8, .foregroundColor: UIColor.kInk,
        ])
        h.numberOfLines = 0
        h.textAlignment = .center
        h.adjustsFontForContentSizeCategory = true
        h.accessibilityTraits = .header
        let para = NSMutableParagraphStyle()
        para.lineSpacing = 3
        para.alignment = .center
        let p = UILabel()
        p.attributedText = NSAttributedString(string: words, attributes: [
            .font: UIFontMetrics(forTextStyle: .body).scaledFont(for: .systemFont(ofSize: 16), maximumPointSize: 24),
            .foregroundColor: UIColor.kInk2, .paragraphStyle: para,
        ])
        p.numberOfLines = 0
        p.adjustsFontForContentSizeCategory = true
        let text = stack([h, p], spacing: 12, align: .fill)
        var parts: [UIView] = [picture, text]
        if i < 3 {
            let cta = PillButton(title: "Continue") { [weak self] in self?.forward() }
            cta.accessibilityIdentifier = "tap:continue"
            parts.append(cta)
            Motion.obUp(cta, delay: 0.55)
        } else {
            let buttons = SignInButtons.make()
            var qc = UIButton.Configuration.plain()
            qc.title = "Not now"
            qc.baseForegroundColor = .kInk2
            let quiet = UIButton(configuration: qc, primaryAction: UIAction { [weak self] _ in self?.finish() })
            quiet.accessibilityIdentifier = "tap:notnow"
            quiet.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            let box = stack([buttons, quiet], spacing: 10, align: .fill)
            parts.append(box)
            Motion.obUp(buttons, delay: 0.55)
            Motion.obUp(quiet, delay: 0.7)
        }
        Motion.obUp(h, delay: 0.35)
        Motion.obUp(p, delay: 0.44)
        let column = stack(parts, spacing: 0, align: .center)
        column.setCustomSpacing(i == 3 ? 28 : 34, after: picture)
        column.setCustomSpacing(30, after: text)
        page.addSubview(column)
        column.translatesAutoresizingMaskIntoConstraints = false
        let m: CGFloat = w >= 428 ? 32 : 24
        NSLayoutConstraint.activate([
            column.centerYAnchor.constraint(equalTo: page.centerYAnchor),
            column.leadingAnchor.constraint(equalTo: page.leadingAnchor, constant: m),
            column.trailingAnchor.constraint(equalTo: page.trailingAnchor, constant: -m),
            column.topAnchor.constraint(greaterThanOrEqualTo: page.topAnchor),
            text.widthAnchor.constraint(lessThanOrEqualToConstant: 360),
            text.widthAnchor.constraint(equalTo: column.widthAnchor).withPriority(.defaultHigh),
        ])
        if i == 3, let box = parts.last {
            box.widthAnchor.constraint(equalTo: column.widthAnchor).isActive = true
        }
        return page
    }

    /// Signed in on the last step: Studio's done mark, then Home.
    func welcomed() {
        guard let scene else { return }
        let mark = doneMark(side: 64)
        let said = label("You're signed in", .title3, .semibold, align: .center)
        let box = stack([mark, said], spacing: 16, align: .center)
        scene.subviews.forEach { v in UIView.animate(withDuration: 0.25) { v.alpha = 0 } }
        scene.addSubview(box)
        box.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([box.centerXAnchor.constraint(equalTo: scene.centerXAnchor),
                                     box.centerYAnchor.constraint(equalTo: scene.centerYAnchor)])
        Motion.lgIn(said, delay: 0.3)
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.4) { [weak self] in self?.finish() }
    }

    func finish() {
        Settings.onboarded = true
        if presentingViewController != nil {
            dismiss(animated: true) { [weak self] in self?.onDone?() }
        } else {
            onDone?()
        }
    }
}

/// Studio's dark pill with its arrow: presses in to 98%.
final class PillButton: UIButton {
    init(title: String, action: @escaping () -> Void) {
        super.init(frame: .zero)
        var c = UIButton.Configuration.filled()
        var t = AttributedString(title)
        t.font = UIFontMetrics(forTextStyle: .headline).scaledFont(for: .systemFont(ofSize: 16, weight: .semibold), maximumPointSize: 22)
        c.attributedTitle = t
        c.image = UIImage(systemName: "arrow.right", withConfiguration: UIImage.SymbolConfiguration(pointSize: 13, weight: .semibold))
        c.imagePlacement = .trailing
        c.imagePadding = 8
        c.cornerStyle = .capsule
        c.baseBackgroundColor = .kInk
        c.baseForegroundColor = .systemBackground
        c.contentInsets = NSDirectionalEdgeInsets(top: 14, leading: 28, bottom: 14, trailing: 26)
        configuration = c
        addAction(UIAction { _ in action() }, for: .primaryActionTriggered)
        heightAnchor.constraint(greaterThanOrEqualToConstant: 50).isActive = true
        configurationUpdateHandler = { b in
            let down = b.isHighlighted
            UIView.animate(withDuration: 0.16, delay: 0, usingSpringWithDamping: 0.6, initialSpringVelocity: 0) {
                b.transform = down ? CGAffineTransform(scaleX: 0.98, y: 0.98) : .identity
            }
        }
    }
    required init?(coder: NSCoder) { nil }
}

/// The step dots: the current one a 22 point bar, 0.5 s on --ease.
final class StepDots: UIView {
    var bars: [UIView] = []
    var widths: [NSLayoutConstraint] = []
    init(count: Int) {
        super.init(frame: .zero)
        let row = UIStackView()
        row.spacing = 6
        row.alignment = .center
        for _ in 0..<count {
            let b = UIView()
            b.backgroundColor = .kInk3
            b.layer.cornerRadius = 3
            b.translatesAutoresizingMaskIntoConstraints = false
            let w = b.widthAnchor.constraint(equalToConstant: 6)
            NSLayoutConstraint.activate([w, b.heightAnchor.constraint(equalToConstant: 6)])
            bars.append(b)
            widths.append(w)
            row.addArrangedSubview(b)
        }
        addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([row.topAnchor.constraint(equalTo: topAnchor), row.bottomAnchor.constraint(equalTo: bottomAnchor),
                                     row.leadingAnchor.constraint(equalTo: leadingAnchor), row.trailingAnchor.constraint(equalTo: trailingAnchor)])
        isAccessibilityElement = true
        accessibilityTraits = .updatesFrequently
    }
    required init?(coder: NSCoder) { nil }
    func select(_ i: Int) {
        accessibilityLabel = "Step \(i + 1) of \(bars.count)"
        let a = UIViewPropertyAnimator(duration: Motion.off ? 0.01 : 0.5, timingParameters: Motion.ease)
        a.addAnimations {
            for (k, w) in self.widths.enumerated() {
                w.constant = k == i ? 22 : 6
                self.bars[k].backgroundColor = k == i ? .kInk : .kInk3.withAlphaComponent(0.45)
            }
            self.layoutIfNeeded()
        }
        a.startAnimation()
    }
}

/// Studio's fan: five real apps fly from a stack into a fan on the spring,
/// the middle one lifted, then breathe.
final class Fan: UIView {
    init(width: CGFloat) {
        super.init(frame: .zero)
        let k = min(1, width / 400)
        let cw = 170 * k, ch = 111 * k
        translatesAutoresizingMaskIntoConstraints = false
        heightAnchor.constraint(equalToConstant: ch * 1.08 + 56).isActive = true
        widthAnchor.constraint(equalToConstant: width).isActive = true
        // x, y, degrees, scale -- redesign.css at 760 px and under.
        let spots: [(CGFloat, CGFloat, CGFloat, CGFloat)] = [(-150, 34, -12, 0.86), (-85, 8, -6, 0.94), (0, -6, 0, 1.08), (85, 8, 6, 0.94), (150, 34, 12, 0.86)]
        let order = [0, 4, 1, 3, 2]
        isAccessibilityElement = true
        accessibilityLabel = "Five Krate apps: Aurora, a chess game, Weather, a music player and Flow Field"
        for n in order {
            let (x, y, r, s) = spots[n]
            let card = UIImageView(image: UIImage(named: "FirstRunCard\(n + 1)"))
            card.contentMode = .scaleAspectFill
            card.clipsToBounds = true
            card.layer.cornerRadius = 16 * k
            card.layer.cornerCurve = .continuous
            card.layer.borderWidth = 1 / UIScreen.main.scale
            card.layer.borderColor = UIColor.kLine.cgColor
            let shadow = UIView()
            shadow.layer.shadowColor = UIColor.black.cgColor
            shadow.layer.shadowOpacity = traitCollection.userInterfaceStyle == .dark ? 0.6 : 0.22
            shadow.layer.shadowRadius = 22
            shadow.layer.shadowOffset = CGSize(width: 0, height: 18)
            shadow.addSubview(card)
            card.frame = CGRect(x: 0, y: 0, width: cw, height: ch)
            shadow.bounds = card.frame
            shadow.layer.shadowPath = UIBezierPath(roundedRect: card.frame, cornerRadius: 16 * k).cgPath
            addSubview(shadow)
            shadow.center = CGPoint(x: width / 2, y: ch / 2 + 30)
            let place = CGAffineTransform(translationX: x * k, y: y * k).rotated(by: r * .pi / 180).scaledBy(x: s, y: s)
            // fanIn: from 30 points low at 90%, 1 s on the spring, each 70
            // ms after the last from 0.2 s (the outside pair first).
            let at = [0, 1, 2, 1, 0][n]
            Motion.play(shadow, 1, Motion.spring, delay: 0.2 + Double(at) * 0.07, from: {
                $0.alpha = 0
                $0.transform = Motion.moved(0, 30, 0.9)
            }, to: {
                $0.alpha = 1
                $0.transform = place
            })
            Motion.drift(shadow, delay: 1.4 + Double(n) * 0.4)
        }
    }
    required init?(coder: NSCoder) { nil }
}

/// The second step's picture: the sheet an app shows before it opens,
/// settling in, its rows arriving and their ticks springing up.
final class AsksCard: UIView {
    init(width: CGFloat) {
        super.init(frame: .zero)
        let card = UIView()
        card.backgroundColor = .kPanel
        card.layer.cornerRadius = 22
        card.layer.cornerCurve = .continuous
        card.layer.shadowColor = UIColor.black.cgColor
        card.layer.shadowOpacity = traitCollection.userInterfaceStyle == .dark ? 0.5 : 0.12
        card.layer.shadowRadius = 24
        card.layer.shadowOffset = CGSize(width: 0, height: 14)
        let icon = UIImageView(image: docIcon)
        icon.contentMode = .scaleAspectFit
        icon.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([icon.widthAnchor.constraint(equalToConstant: 34), icon.heightAnchor.constraint(equalToConstant: 34)])
        let head = stack([icon, label("\u{201C}Weather\u{201D} wants to:", .headline, .semibold)], axis: .horizontal, spacing: 10, align: .center)
        var rows: [UIView] = [head]
        let asks = [("see where you are", "Show the weather where you are"), ("send you notifications", "Tell you before it rains")]
        for (n, (what, why)) in asks.enumerated() {
            let disc = UIView()
            disc.backgroundColor = .kGreen
            disc.layer.cornerRadius = 11
            disc.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([disc.widthAnchor.constraint(equalToConstant: 22), disc.heightAnchor.constraint(equalToConstant: 22)])
            disc.frame = CGRect(x: 0, y: 0, width: 22, height: 22)
            Motion.tick(in: disc, width: 2.2, delay: 1.1 + Double(n) * 0.11)
            Motion.ask(disc, delay: 1.0 + Double(n) * 0.11)
            let words = stack([label(what, .subheadline, .medium), label(why, .footnote, color: .kInk2)], spacing: 2)
            let row = stack([disc, words], axis: .horizontal, spacing: 12, align: .top)
            Motion.rowIn(row, delay: 0.45 + Double(n) * 0.11)
            rows.append(row)
        }
        let allow = UILabel()
        allow.text = "Allow and open"
        allow.font = kFont(.subheadline, .semibold)
        allow.textColor = .white
        allow.textAlignment = .center
        allow.backgroundColor = .kButton
        allow.layer.cornerRadius = 12
        allow.layer.cornerCurve = .continuous
        allow.clipsToBounds = true
        allow.heightAnchor.constraint(equalToConstant: 40).isActive = true
        rows.append(allow)
        let col = stack(rows, spacing: 14, align: .fill)
        col.setCustomSpacing(16, after: head)
        card.addSubview(col)
        addSubview(card)
        for v in [card, col] { v.translatesAutoresizingMaskIntoConstraints = false }
        let cw = min(310, width - 64)
        NSLayoutConstraint.activate([
            card.widthAnchor.constraint(equalToConstant: cw),
            card.centerXAnchor.constraint(equalTo: centerXAnchor),
            card.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            card.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -8),
            col.topAnchor.constraint(equalTo: card.topAnchor, constant: 18),
            col.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -16),
            col.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 18),
            col.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -18),
            widthAnchor.constraint(equalToConstant: width),
        ])
        isAccessibilityElement = true
        accessibilityLabel = "A Weather app asking to see where you are and to send notifications, with Allow and open"
        Motion.sheetIn(card, delay: 0.2, seconds: 0.5)
    }
    required init?(coder: NSCoder) { nil }
}

/// The third step's picture: the top of a phone, a finger holding it, and
/// Krate's menu springing open there.
final class MenuPicture: UIView {
    init(width: CGFloat) {
        super.init(frame: .zero)
        let phone = UIView()
        phone.layer.cornerRadius = 46
        phone.layer.cornerCurve = .continuous
        phone.layer.borderWidth = 2
        phone.layer.borderColor = UIColor.kLine.cgColor
        phone.backgroundColor = .kPanel
        phone.clipsToBounds = true
        let island = UIView()
        island.backgroundColor = .black
        island.layer.cornerRadius = 13
        let ring = UIView()
        ring.backgroundColor = UIColor.kAccent.withAlphaComponent(0.22)
        ring.layer.cornerRadius = 22
        let menu = UIView()
        menu.backgroundColor = .kRaised
        menu.layer.cornerRadius = 20
        menu.layer.cornerCurve = .continuous
        let items: [(String, String)] = [("xmark", "Close"), ("arrow.clockwise", "Restart"), ("square.and.arrow.up", "Share"),
                                         ("checkmark.shield", "Allowed"), ("exclamationmark.bubble", "Report")]
        let row = UIStackView()
        row.distribution = .fillEqually
        for (n, (icon, word)) in items.enumerated() {
            let g = UIImageView(image: UIImage(systemName: icon, withConfiguration: UIImage.SymbolConfiguration(pointSize: 15)))
            g.tintColor = n == 0 ? .systemRed : .kInk
            g.contentMode = .center
            let l = label(word, .caption2, color: n == 0 ? .systemRed : .kInk)
            l.textAlignment = .center
            l.adjustsFontSizeToFitWidth = true
            l.minimumScaleFactor = 0.8
            row.addArrangedSubview(stack([g, l], spacing: 4, align: .center))
        }
        menu.addSubview(row)
        for v in [island, ring, menu] { phone.addSubview(v) }
        addSubview(phone)
        for v in [phone, island, ring, menu, row] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        let pw = min(300, width - 72)
        NSLayoutConstraint.activate([
            widthAnchor.constraint(equalToConstant: width),
            heightAnchor.constraint(equalToConstant: 200),
            phone.centerXAnchor.constraint(equalTo: centerXAnchor),
            phone.widthAnchor.constraint(equalToConstant: pw),
            phone.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            phone.heightAnchor.constraint(equalToConstant: 260),
            island.topAnchor.constraint(equalTo: phone.topAnchor, constant: 12),
            island.centerXAnchor.constraint(equalTo: phone.centerXAnchor),
            island.widthAnchor.constraint(equalToConstant: 86),
            island.heightAnchor.constraint(equalToConstant: 26),
            ring.centerXAnchor.constraint(equalTo: phone.centerXAnchor, constant: pw * 0.22),
            ring.topAnchor.constraint(equalTo: island.bottomAnchor, constant: 4),
            ring.widthAnchor.constraint(equalToConstant: 44),
            ring.heightAnchor.constraint(equalToConstant: 44),
            menu.topAnchor.constraint(equalTo: island.bottomAnchor, constant: 14),
            menu.leadingAnchor.constraint(equalTo: phone.leadingAnchor, constant: 12),
            menu.trailingAnchor.constraint(equalTo: phone.trailingAnchor, constant: -12),
            row.topAnchor.constraint(equalTo: menu.topAnchor, constant: 10),
            row.bottomAnchor.constraint(equalTo: menu.bottomAnchor, constant: -10),
            row.leadingAnchor.constraint(equalTo: menu.leadingAnchor, constant: 4),
            row.trailingAnchor.constraint(equalTo: menu.trailingAnchor, constant: -4),
        ])
        // The bottom of the phone fades into the page.
        let fade = CAGradientLayer()
        fade.colors = [UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
        fade.locations = [0, 0.55, 0.78]
        fade.frame = CGRect(x: 0, y: 0, width: width, height: 200)
        layer.mask = fade
        isAccessibilityElement = true
        accessibilityLabel = "Krate's menu at the top of a running app: Close, Restart, Share, Allowed and Report"
        // The finger presses (a ring grows and settles), then the menu
        // springs open under it (krPopIn2) and the ring lifts.
        Motion.play(ring, 0.5, Motion.ease, delay: 0.3, from: { $0.alpha = 0; $0.transform = CGAffineTransform(scaleX: 0.4, y: 0.4) },
                    to: { $0.alpha = 1; $0.transform = .identity })
        Motion.popIn(menu, delay: 0.95)
        Motion.play(ring, 0.4, Motion.ease, delay: 1.25, from: { _ in }, to: { $0.alpha = 0; $0.transform = CGAffineTransform(scaleX: 1.3, y: 1.3) })
    }
    required init?(coder: NSCoder) { nil }
}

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
    func tabBarController(_ t: UITabBarController, shouldSelect vc: UIViewController) -> Bool {
        Timing.tap("tab")
        return true
    }
    func tabBarController(_ t: UITabBarController, didSelect vc: UIViewController) {
        DispatchQueue.main.async { MainActor.assumeIsolated { Timing.drawn("tab"); Timing.shown("tab") } }
    }
}
@MainActor let tabTimer = TabTimer()

@MainActor func makeTabs() -> UITabBarController {
    let tabs = PortraitTabs()
    let pages: [(UIViewController, String, String)] = [
        (HomeVC(), "Home", "house"),
        (SearchVC(), "Search", "magnifyingglass"),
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

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let ws = scene as? UIWindowScene else { return }
        let w = UIWindow(windowScene: ws)
        let tabs = makeTabs()
        Router.tabs = tabs
        let urls = options.urlContexts.map(\.url)
        let later = {
            for u in urls { self.open(u) }
            for activity in options.userActivities { self.take(activity) }
            Shots.go()
        }
        // A first open shows what Krate is, unless it opened from a link or
        // a file: then the app comes first. The first run is the window's
        // own root from the start, so the launch screen goes straight to
        // it (same background) and Home never shows underneath.
        let firstRun = (!Settings.onboarded && urls.isEmpty && options.userActivities.isEmpty && Shots.screen == nil)
            || Shots.screen == "first"
        if firstRun {
            let first = FirstRunVC()
            first.onDone = { [weak w] in
                guard let w else { return }
                UIView.transition(with: w, duration: Motion.off ? 0 : 0.45, options: [.transitionCrossDissolve, .allowAnimatedContent]) {
                    w.rootViewController = tabs
                } completion: { _ in later() }
            }
            w.rootViewController = first
        } else {
            w.rootViewController = tabs
        }
        w.tintColor = .kAccent
        w.makeKeyAndVisible()
        window = w
        applyAppearance()
        if !firstRun { DispatchQueue.main.async { later() } }
    }

    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
        if let ctx = contexts.first { open(ctx.url) }
    }

    func scene(_ scene: UIScene, continue activity: NSUserActivity) { take(activity) }

    func open(_ url: URL) {
        if url.isFileURL { Router.openFile(url) } else { Router.openLink(url) }
    }

    func take(_ activity: NSUserActivity) {
        guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL else { return }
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
            case "search": _ = nav(1)
            case "search-games": _ = nav(1); (tabs.selectedViewController as? UINavigationController)?.viewControllers.first.flatMap { $0 as? SearchVC }?.choose("games")
            case "library": _ = nav(2)
            case "account": _ = nav(3)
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
                if let first = try? await Hub.list().first { nav(0)?.pushViewController(AppPageVC(app: first), animated: false) }
            case "report":
                if let first = try? await Hub.list().first { tabs.present(UINavigationController(rootViewController: ReportVC(app: first)), animated: false) }
            case let s where s.hasPrefix("page:"):
                if let app = try? await Hub.meta(String(s.dropFirst(5))) { nav(0)?.pushViewController(AppPageVC(app: app), animated: false) }
            case let s where s.hasPrefix("run:"):
                let id = String(s.dropFirst(4))
                if let app = try? await Hub.meta(id) { Router.run(app) }
            case "run":
                if let app = sample { Router.run(app) }
            default: break
            }
            // -bottom: the page scrolled to its end, to see that its last
            // row clears the tab bar.
            if CommandLine.arguments.contains("-bottom") {
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                if let t = ((tabs.selectedViewController as? UINavigationController)?.topViewController as? UITableViewController)?.tableView {
                    let end = max(-t.adjustedContentInset.top, t.contentSize.height + t.adjustedContentInset.bottom - t.bounds.height)
                    t.setContentOffset(CGPoint(x: 0, y: end), animated: false)
                }
            }
            if CommandLine.arguments.contains("-measure") {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                measure(s)
            }
        }
    }

    /// -measure: every key view's frame in window points, each tap target's
    /// touch size, and any one-line label too narrow for its own text, for
    /// scripts/check-ios-layout.py to judge. Placement by measurement.
    static func measure(_ tag: String) {
        guard let w = Router.tabs?.view.window else { return }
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
                out.append(line)
            }
            if let l = v as? UILabel, let t = l.text, !t.isEmpty, onScreen {
                if inBar(l) && l.font.pointSize >= 28 { out.append("title \(box(f)) text \(t.filter { $0 != "\u{FFFC}" })") }
                if l.numberOfLines == 1 && l.intrinsicContentSize.width > l.bounds.width + 1 && l.bounds.width > 0 {
                    out.append("clipped \(box(f)) need \(n(l.intrinsicContentSize.width)) text \(t)")
                }
            }
            if let c = v as? UITableViewCell, onScreen { out.append("cell \(box(f))") }
            for s in v.subviews { walk(s) }
        }
        walk(w)
        // The tab bar, and, on a list scrolled to its end, its last row:
        // the check fails a row that ends behind the bar.
        if let tabs = Router.tabs, tabs.presentedViewController == nil, !tabs.tabBar.isHidden {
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
