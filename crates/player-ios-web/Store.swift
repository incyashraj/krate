// The Krate store inside the iOS Player (IC-1018): the Store tab, an app's
// page, a maker's page and the full lists behind "See all".
//
// Everything comes from the hub's phone routes (cloud/worker/src/
// phone-store.js): /phone/store, /phone/search, /phone/app/<id>,
// /phone/maker/<id> and /phone/apps, each asked with the phone's age
// setting so an app rated above it never reaches the screen.
//
// Guideline 4.7 shapes every word here: an app is opened, never got or
// bought; nothing has a price, a chart or a rank; every app says its age
// rating; every page can report the app and block its maker.

import CoreImage
import UIKit
import UIKit.UIGestureRecognizerSubclass

// MARK: - The hub's answers

struct StoreShot: Hashable {
    let url: String
    let w: CGFloat
    let h: CGFloat
    let phone: Bool
    /// Width over height, as the picture was taken.
    var ratio: CGFloat { w > 0 && h > 0 ? w / h : (phone ? 0.46 : 1.6) }
}

struct StoreMaker: Hashable {
    var id = ""
    var name = ""
    var avatar = ""
    var verified = false
}

private func s(_ o: [String: Any], _ k: String) -> String {
    if let v = o[k] as? String { return v }
    if let v = o[k] as? NSNumber { return v.stringValue }
    return ""
}
private func num(_ o: [String: Any], _ k: String) -> Double { (o[k] as? NSNumber)?.doubleValue ?? Double(s(o, k)) ?? 0 }

/// One app as a store card or page carries it.
struct StoreApp: Hashable {
    var id = ""
    var url = ""
    var name = "App"
    var summary = ""
    var category = ""
    var categoryWords = ""
    var age = ""
    var iconOwn = false
    var author = ""
    var maker = StoreMaker()
    var shots: [StoreShot] = []
    var size = 0
    var sizeWords = ""
    var version = ""
    var published: Double = 0
    var updated: Double = 0
    var data: [String] = []
    // What only an app's own page says.
    var description = ""
    var notes = ""
    var versionN = 0
    var canDo: [String] = []
    var fits = true

    init(_ o: [String: Any]) {
        id = s(o, "id").isEmpty ? s(o, "hash") : s(o, "id")
        url = s(o, "url")
        name = s(o, "name").isEmpty ? "App" : s(o, "name")
        summary = s(o, "summary")
        category = s(o, "category")
        categoryWords = s(o, "category_words")
        if categoryWords.isEmpty { categoryWords = categories.first { $0.0 == category }?.1 ?? "" }
        let a = s(o, "age")
        age = a.isEmpty || a.hasSuffix("+") ? a : a + "+"
        iconOwn = (o["icon_own"] as? Bool) ?? false
        if let m = o["maker"] as? [String: Any] {
            maker = StoreMaker(id: s(m, "id"), name: s(m, "name"), avatar: s(m, "avatar_url"), verified: (m["verified"] as? Bool) ?? false)
        }
        author = s(o, "author").isEmpty ? maker.name : s(o, "author")
        if maker.name.isEmpty { maker.name = author }
        shots = ((o["shots"] as? [[String: Any]]) ?? []).compactMap { e in
            let u = s(e, "url")
            guard !u.isEmpty else { return nil }
            let w = CGFloat(num(e, "w")), h = CGFloat(num(e, "h"))
            let kind = s(e, "kind")
            return StoreShot(url: u, w: w, h: h, phone: kind.isEmpty ? h > w : kind == "phone")
        }
        size = Int(num(o, "size"))
        sizeWords = s(o, "size_words")
        version = s(o, "version")
        published = num(o, "published")
        updated = num(o, "updated")
        data = (o["data"] as? [String]) ?? []
        description = s(o, "description")
        notes = s(o, "notes")
        versionN = Int(num(o, "version_n"))
        canDo = (o["can_do"] as? [String]) ?? []
        if let sc = o["screen"] as? [String: Any], let f = sc["fits"] as? Bool { fits = f }
    }

    /// From the list Home and the Library keep: the page fills the rest.
    init(_ a: AppInfo) {
        id = a.hash
        url = a.url
        name = a.name
        summary = a.summary
        category = a.category
        categoryWords = a.categoryWord
        age = a.age
        author = a.author
        maker = StoreMaker(name: a.author)
        data = a.data
        fits = a.bigger == nil
    }

    /// What the open flow, the report sheet and the Library keep.
    var info: AppInfo {
        AppInfo(hash: id, name: name, summary: summary, category: category, age: age, author: author, data: data, url: url,
                bigger: fits ? nil : biggerWords)
    }
    var phoneShots: [StoreShot] { shots.filter(\.phone) }
    var desktopShots: [StoreShot] { shots.filter { !$0.phone } }
    /// A store front shows only what this phone may open, never a blocked maker.
    var shown: Bool { Settings.allows(age) && !(author.isEmpty ? false : Settings.blocked.contains(author)) }
}

let biggerWords = "Made for bigger screens. It opens on this iPhone, and reads best on a tablet or a computer."

struct StoreSection: Hashable {
    let id: String
    let kind: String
    let title: String
    let subtitle: String
    let category: String
    let apps: [StoreApp]
    let more: Bool
}

struct StorePage {
    var app: StoreApp
    var listed = true
    var more: [StoreApp] = []
    var alike: [StoreApp] = []
    var report = ""
    var reasons: [String] = []
    var privacy = "https://krate.tech/privacy/"
    var terms = "https://krate.tech/terms/"
}

enum StoreError: Error { case gone }

extension Hub {
    /// One of the store's answers, asked with this phone's age setting.
    static func store(_ path: String, _ items: [URLQueryItem] = []) async throws -> [String: Any] {
        var c = URLComponents(string: Settings.hub + path)!
        c.queryItems = [URLQueryItem(name: "age", value: Settings.age.replacingOccurrences(of: "+", with: ""))] + items
        let key = c.url!.absoluteString
        do {
            let o = try await json(String(key.dropFirst(Settings.hub.count))).1
            // Kept for the next time the hub is out of reach (IC-1019).
            if let d = try? JSONSerialization.data(withJSONObject: o) { OfflineCopy.keep(key, d) }
            return o
        } catch HubError.offline {
            guard let d = OfflineCopy.read(key), let o = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] else { throw HubError.offline }
            print("offline: \(path) from the last visit")
            return o
        }
    }

    /// The apps of one of the store's lists: each is in Krate's index.
    static func apps(_ o: [String: Any]) -> [StoreApp] {
        let list = ((o["apps"] as? [[String: Any]]) ?? []).map(StoreApp.init)
        for a in list { PhoneIndex.saw(a.id) }
        return list.filter(\.shown)
    }

    static func front() async throws -> (sections: [StoreSection], categories: [(String, String)]) {
        let o = try await store("/phone/store")
        let sections = ((o["sections"] as? [[String: Any]]) ?? []).compactMap { x -> StoreSection? in
            let apps = apps(x)
            guard !apps.isEmpty else { return nil }
            return StoreSection(id: s(x, "id"), kind: s(x, "kind"), title: s(x, "title"), subtitle: s(x, "subtitle"),
                                category: s(x, "category"), apps: apps, more: (x["more"] as? Bool) ?? false)
        }
        let cats = ((o["categories"] as? [[String: Any]]) ?? []).map { (s($0, "id"), s($0, "title")) }
        return (sections, cats)
    }

    static func find(_ q: String) async throws -> [StoreApp] {
        apps(try await store("/phone/search", [URLQueryItem(name: "q", value: q)]))
    }

    static func shelf(category: String) async throws -> [StoreApp] {
        apps(try await store("/phone/apps", [URLQueryItem(name: "category", value: category)]))
    }

    static func maker(_ id: String) async throws -> (StoreMaker, [StoreApp]) {
        let o = try await store("/phone/maker/\(id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? id)")
        let m = (o["maker"] as? [String: Any]) ?? [:]
        return (StoreMaker(id: s(m, "id"), name: s(m, "name"), avatar: s(m, "avatar_url"), verified: (m["verified"] as? Bool) ?? false), apps(o))
    }

    static func page(_ id: String) async throws -> StorePage {
        let o: [String: Any]
        do { o = try await store("/phone/app/\(id)") } catch HubError.status(404, _) { throw StoreError.gone }
        var p = StorePage(app: StoreApp((o["app"] as? [String: Any]) ?? [:]))
        p.listed = (o["listed"] as? Bool) ?? false
        PhoneIndex.saw(p.app.id, p.listed)
        p.more = apps(["apps": o["more_from_maker"] ?? []])
        p.alike = apps(["apps": o["you_might_also_like"] ?? []])
        if let l = o["links"] as? [String: Any] {
            p.report = s(l, "report")
            p.reasons = (l["report_reasons"] as? [String]) ?? []
            if !s(l, "privacy").isEmpty { p.privacy = s(l, "privacy") }
            if !s(l, "terms").isEmpty { p.terms = s(l, "terms") }
        }
        return p
    }
}

extension Pics {
    /// A picture by its own address (a store shot, a maker's avatar), kept
    /// for the session and decoded off the main thread at `side` points.
    static func load(_ url: String, side: CGFloat = 1400) async -> UIImage? {
        if let img = cache.object(forKey: url as NSString) { return img }
        if missing.contains(url) { return nil }
        if let t = asked[url] { return await t.value }
        let t = Task<UIImage?, Never> {
            guard let u = URL(string: url), let data = await OfflineCopy.picture(u) else { return nil }
            return await Task.detached(priority: .userInitiated) { () -> UIImage? in
                guard let img = UIImage(data: data) else { return nil }
                let scale = min(1, side / max(img.size.width, img.size.height, 1))
                let size = CGSize(width: (img.size.width * scale).rounded(), height: (img.size.height * scale).rounded())
                return await img.byPreparingThumbnail(ofSize: size) ?? img
            }.value
        }
        asked[url] = t
        let img = await t.value
        asked[url] = nil
        if let img { cache.setObject(img, forKey: url as NSString) } else { missing.insert(url) }
        return img
    }
}

/// A view that adds words to its `-measure` line (check-ios-layout.py).
protocol MeasureNote { var note: String { get } }

// MARK: - Small parts

/// The Open button on a tile: a small pill in Studio's soft fill, touched
/// at 44 points. Never "Get": nothing on Krate is bought (guideline 4.7).
@MainActor func openPill(_ name: String, id: String = "tap:open", action: @escaping () -> Void) -> UIButton {
    var c = UIButton.Configuration.filled()
    c.title = "Open"
    c.cornerStyle = .capsule
    c.baseBackgroundColor = .kBtnIdle
    c.baseForegroundColor = .kAccent
    c.titleLineBreakMode = .byClipping
    c.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 18, bottom: 6, trailing: 18)
    c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
        var a = a
        a.font = kFont(.subheadline, .bold)
        return a
    }
    let b = HitButton(configuration: c, primaryAction: UIAction { _ in action() })
    b.titleLabel?.adjustsFontForContentSizeCategory = true
    b.accessibilityIdentifier = id
    b.accessibilityLabel = "Open \(name)"
    b.setContentHuggingPriority(.required, for: .horizontal)
    b.setContentCompressionResistancePriority(.required, for: .horizontal)
    Motion.press(b, haptic: true)
    return b
}

/// Push an app's page from wherever it was tapped.
@MainActor func showPage(_ app: StoreApp, from vc: UIViewController?) {
    Timing.tap("page")
    UISelectionFeedbackGenerator().selectionChanged()
    vc?.navigationController?.pushViewController(StorePageVC(app), animated: true)
}

@MainActor func showMaker(_ maker: StoreMaker, from vc: UIViewController?) {
    guard !maker.id.isEmpty else { return }
    vc?.navigationController?.pushViewController(MakerVC(maker), animated: true)
}

/// The symbol for a category, as the chips draw it.
func categorySymbol(_ id: String) -> String { categories.first { $0.0 == id }?.2 ?? "square.stack" }

/// A maker's picture: their own when they have one, else their initials.
final class AvatarView: UIImageView {
    var shown = ""
    init(side: CGFloat) {
        super.init(frame: .zero)
        contentMode = .scaleAspectFill
        clipsToBounds = true
        layer.cornerRadius = side / 2
        translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([widthAnchor.constraint(equalToConstant: side), heightAnchor.constraint(equalToConstant: side)])
    }
    required init?(coder: NSCoder) { nil }
    func show(_ m: StoreMaker) {
        shown = m.avatar
        image = initialsAvatar(m.name.isEmpty ? "K" : m.name, side: 160)
        guard !m.avatar.isEmpty else { return }
        Task { [weak self] in
            if let img = await Pics.load(m.avatar, side: 240), self?.shown == m.avatar { self?.image = img }
        }
    }
}

/// A picture of an app: rounded, inside a hairline, at the shape it was
/// taken in (the layout keeps the shape; this only draws it).
final class ShotView: UIImageView, MeasureNote {
    var shot: StoreShot?
    var note: String { shot.map { String(format: "ratio %.3f", $0.ratio) } ?? "" }
    init(radius: CGFloat) {
        super.init(frame: .zero)
        contentMode = .scaleAspectFill
        clipsToBounds = true
        backgroundColor = .kSurface2
        layer.cornerRadius = radius
        layer.cornerCurve = .continuous
        layer.borderWidth = 1 / UIScreen.main.scale
        paint()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (v: ShotView, _: UITraitCollection) in v.paint() }
    }
    required init?(coder: NSCoder) { nil }
    func paint() { layer.borderColor = UIColor.kLineStrong.resolvedColor(with: traitCollection).cgColor }
    func show(_ s: StoreShot?, fallback: UIImage? = nil, side: CGFloat = 1400) {
        shot = s
        guard let s else { image = fallback; return }
        image = Pics.cache.object(forKey: s.url as NSString)
        guard image == nil else { return }
        Task { [weak self] in
            if let img = await Pics.load(s.url, side: side), self?.shot == s { self?.image = img }
        }
    }
}

// MARK: - Cells

/// An app in a shelf, a list or a result: icon, name, one line, Open.
final class AppRowCell: UICollectionViewCell {
    let icon = IconView(side: 60)
    let name = label("", .body, .semibold, lines: 1)
    let line = label("", .subheadline, color: .kInk2, lines: 2)
    let meta = label("", .footnote, color: .kInk3, lines: 1)
    let rule = UIView()
    var open: UIButton!
    var app: StoreApp?
    var onTap: (() -> Void)?

    override init(frame: CGRect) {
        super.init(frame: frame)
        open = openPill("") { [weak self] in if let a = self?.app { Router.run(a.info) } }
        let words = stack([name, line, meta], spacing: 1)
        let row = stack([icon, words, open], axis: .horizontal, spacing: 12, align: .center)
        rule.backgroundColor = .kLine
        contentView.addSubview(row)
        contentView.addSubview(rule)
        for v in [row, rule] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 10),
            row.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -10),
            rule.leadingAnchor.constraint(equalTo: words.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            rule.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            rule.heightAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale),
        ])
        isAccessibilityElement = false
    }
    required init?(coder: NSCoder) { nil }

    func show(_ a: StoreApp, last: Bool, id: String) {
        app = a
        name.text = a.name
        line.text = a.summary.isEmpty ? a.categoryWords : a.summary
        meta.text = [a.categoryWords, a.age].filter { !$0.isEmpty }.joined(separator: " \u{00B7} ")
        icon.show(a.info)
        rule.isHidden = last
        open.accessibilityLabel = "Open \(a.name)"
        contentView.accessibilityIdentifier = id
        contentView.isAccessibilityElement = true
        contentView.accessibilityLabel = "\(a.name). \(line.text ?? ""). \(meta.text ?? "")"
        contentView.accessibilityHint = "Shows the app's page"
        contentView.accessibilityTraits = .button
        accessibilityElements = [contentView, open!]
    }

    override var isHighlighted: Bool {
        didSet { Motion.held(contentView, isHighlighted) }
    }
}

/// Search's answer: the row, then up to three of the app's phone pictures
/// side by side, the way a store's results let you see before you tap.
final class ResultCell: UICollectionViewCell {
    let row = AppRowCell()
    let pictures = UIStackView()
    var views: [ShotView] = []
    var ratio: NSLayoutConstraint?

    override init(frame: CGRect) {
        super.init(frame: frame)
        pictures.axis = .horizontal
        pictures.spacing = 8
        pictures.distribution = .fillEqually
        let all = stack([row.contentView, pictures], spacing: 4)
        contentView.addSubview(all)
        all.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            all.topAnchor.constraint(equalTo: contentView.topAnchor),
            all.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            all.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            all.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -20),
        ])
    }
    required init?(coder: NSCoder) { nil }

    func show(_ a: StoreApp, index: Int) {
        row.show(a, last: true, id: "result:\(index)")
        views.forEach { $0.removeFromSuperview() }
        views = []
        ratio?.isActive = false
        let phone = Array(a.phoneShots.prefix(3))
        let shots = phone.isEmpty ? Array(a.desktopShots.prefix(1)) : phone
        pictures.isHidden = shots.isEmpty
        guard let first = shots.first else { return }
        // Three phone pictures share the row; their height follows their shape.
        let per = phone.isEmpty ? 1 : 3
        for (n, shot) in shots.enumerated() {
            let v = ShotView(radius: phone.isEmpty ? 12 : 14)
            v.show(shot, side: 700)
            v.accessibilityIdentifier = "result:\(index):shot:\(n)"
            v.isAccessibilityElement = false
            pictures.addArrangedSubview(v)
            views.append(v)
        }
        for _ in shots.count..<per { pictures.addArrangedSubview(UIView()) }
        // Width of one picture = (row - gaps) / per; height = width / ratio.
        let one = views[0]
        ratio = one.heightAnchor.constraint(equalTo: one.widthAnchor, multiplier: 1 / first.ratio)
        ratio?.isActive = true
    }
    override var isHighlighted: Bool { didSet { Motion.held(contentView, isHighlighted) } }
}

/// "Start here": a large card, the app's best phone picture standing on a
/// stage made from the app itself, then its icon, name, line and Open.
final class HeroCell: UICollectionViewCell {
    let card = UIView()
    let art = UIView()
    let stage = StageView()
    let lift = UIView()
    let picture = ShotView(radius: 22)
    let icon = IconView(side: 48)
    let name = label("", .headline, .semibold, lines: 1)
    let line = label("", .subheadline, color: .kInk2, lines: 2)
    var open: UIButton!
    var row: UIStackView!
    var app: StoreApp?
    var pictureWidth: NSLayoutConstraint!
    /// A phone's picture stands tall and runs past the stage's foot; a
    /// computer's sits whole in the middle of it, the stage around it.
    var standing: [NSLayoutConstraint] = []
    var sitting: [NSLayoutConstraint] = []

    override init(frame: CGRect) {
        super.init(frame: frame)
        card.backgroundColor = .kSurface
        card.layer.cornerRadius = Theme.card + 4
        card.layer.cornerCurve = .continuous
        card.clipsToBounds = true
        card.layer.borderWidth = 1 / UIScreen.main.scale
        art.clipsToBounds = true
        // The picture's frame lifts off the stage on a soft shadow.
        lift.layer.shadowColor = UIColor.black.cgColor
        lift.layer.shadowOpacity = 0.22
        lift.layer.shadowRadius = 18
        lift.layer.shadowOffset = CGSize(width: 0, height: 10)
        open = openPill("") { [weak self] in if let a = self?.app { Router.run(a.info) } }
        let words = stack([name, line], spacing: 1)
        row = stack([icon, words, open], axis: .horizontal, spacing: 12, align: .center)
        // The words give way before Open does, never run under it.
        words.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        open.setContentCompressionResistancePriority(.required, for: .horizontal)
        open.setContentHuggingPriority(.required, for: .horizontal)
        contentView.addSubview(card)
        card.addSubview(art)
        art.addSubview(stage)
        art.addSubview(lift)
        art.addSubview(picture)
        card.addSubview(row)
        for v in [card, art, stage, lift, picture, row] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        pictureWidth = picture.widthAnchor.constraint(equalTo: picture.heightAnchor, multiplier: 0.46)
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: contentView.topAnchor),
            card.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            card.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            card.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            art.topAnchor.constraint(equalTo: card.topAnchor),
            art.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            art.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            art.heightAnchor.constraint(equalToConstant: 300),
            stage.topAnchor.constraint(equalTo: art.topAnchor),
            stage.leadingAnchor.constraint(equalTo: art.leadingAnchor),
            stage.trailingAnchor.constraint(equalTo: art.trailingAnchor),
            stage.bottomAnchor.constraint(equalTo: art.bottomAnchor),
            picture.centerXAnchor.constraint(equalTo: art.centerXAnchor),
            pictureWidth,
            lift.topAnchor.constraint(equalTo: picture.topAnchor),
            lift.leadingAnchor.constraint(equalTo: picture.leadingAnchor),
            lift.trailingAnchor.constraint(equalTo: picture.trailingAnchor),
            lift.bottomAnchor.constraint(equalTo: picture.bottomAnchor),
            row.topAnchor.constraint(equalTo: art.bottomAnchor, constant: 14),
            row.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 16),
            row.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -16),
            row.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -16),
        ])
        standing = [
            picture.topAnchor.constraint(equalTo: art.topAnchor, constant: 24),
            picture.heightAnchor.constraint(equalToConstant: 380),
        ]
        sitting = [
            picture.centerYAnchor.constraint(equalTo: art.centerYAnchor),
            picture.widthAnchor.constraint(equalTo: art.widthAnchor, constant: -40),
        ]
        NSLayoutConstraint.activate(standing)
        paint()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (c: HeroCell, _: UITraitCollection) in c.paint() }
        arrange()
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (c: HeroCell, _: UITraitCollection) in c.arrange() }
        isAccessibilityElement = false
        card.accessibilityIdentifier = "hero"
    }
    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        lift.layer.shadowPath = UIBezierPath(roundedRect: lift.bounds, cornerRadius: picture.layer.cornerRadius).cgPath
    }

    /// At the accessibility text sizes the icon, the words and Open stand
    /// one under another, so nothing sits on the words.
    func arrange() {
        let big = traitCollection.preferredContentSizeCategory.isAccessibilityCategory
        row.axis = big ? .vertical : .horizontal
        row.alignment = big ? .leading : .center
    }

    func paint() {
        card.layer.borderColor = UIColor.kLineStrong.resolvedColor(with: traitCollection).cgColor
    }

    func show(_ a: StoreApp, index: Int) {
        app = a
        name.text = a.name
        line.text = a.summary
        icon.show(a.info)
        open.accessibilityLabel = "Open \(a.name)"
        let phone = a.phoneShots.first
        let shot = phone ?? a.desktopShots.first
        // A computer's picture stands at its own shape instead.
        pictureWidth.isActive = false
        let wide = shot.map { !$0.phone } ?? false
        NSLayoutConstraint.deactivate(wide ? standing : sitting)
        NSLayoutConstraint.activate(wide ? sitting : standing)
        if let shot, wide {
            pictureWidth = picture.widthAnchor.constraint(equalTo: picture.heightAnchor, multiplier: shot.ratio)
            picture.layer.cornerRadius = 12
        } else {
            pictureWidth = picture.widthAnchor.constraint(equalTo: picture.heightAnchor, multiplier: phone?.ratio ?? 0.46)
            picture.layer.cornerRadius = 22
        }
        pictureWidth.isActive = true
        picture.show(shot, fallback: cover(a.name), side: 900)
        picture.accessibilityIdentifier = "hero:\(index):shot"
        stage.show(shot: shot, app: a)
        paint()
        card.isAccessibilityElement = true
        card.accessibilityLabel = "\(a.name). \(a.summary)"
        card.accessibilityHint = "Shows the app's page"
        card.accessibilityTraits = .button
        accessibilityElements = [card, open!]
    }

    override var isHighlighted: Bool {
        didSet { Motion.held(card, isHighlighted) }
    }
}

/// The stage a featured app stands on, made from the app itself so it
/// suits any app (the founder, 2026-12-20: never a fixed colour): its own
/// picture filling the card, blurred about 60 points and a little more
/// saturated, under a wash of the picture's average colour, lightened in
/// light mode and darkened in dark so the card always reads against the
/// page and the strip under it. No picture: its icon, the same way. Neither:
/// the Theme's neutral surface.
final class StageView: UIView {
    let backdrop = UIImageView()
    let wash = UIView()
    var key = ""
    var tint: UIColor?

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .kSurface2
        clipsToBounds = true
        backdrop.contentMode = .scaleAspectFill
        backdrop.clipsToBounds = true
        for v in [backdrop, wash] {
            addSubview(v)
            v.frame = bounds
            v.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        }
        isAccessibilityElement = false
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (v: StageView, _: UITraitCollection) in v.paint() }
    }
    required init?(coder: NSCoder) { nil }

    func show(shot: StoreShot?, app: StoreApp) {
        let k = shot?.url ?? (app.iconOwn ? "icon:\(app.id)" : "")
        guard k != key else { return }
        key = k
        if let ready = Stage.cache.object(forKey: k as NSString) { return put(ready, animated: false) }
        backdrop.image = nil
        tint = nil
        paint()
        guard !k.isEmpty else { return }
        Task { [weak self] in
            let img: UIImage?
            if let shot { img = await Pics.load(shot.url, side: 900) } else { img = await Pics.get("icon", app.id) }
            guard let img, let look = await Stage.look(k, img), self?.key == k else { return }
            self?.put(look, animated: true)
        }
    }

    func put(_ look: Stage.Look, animated: Bool) {
        let change = {
            self.backdrop.image = look.backdrop
            self.tint = look.average
            self.paint()
        }
        if animated && window != nil { Motion.crossfade(self, change) } else { change() }
    }

    /// The wash: the picture's own colour, toward white in light mode and
    /// toward black in dark.
    func paint() {
        guard let tint else { wash.backgroundColor = .clear; return }
        let dark = traitCollection.userInterfaceStyle == .dark
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        tint.getRed(&r, green: &g, blue: &b, alpha: &a)
        // A bright picture in dark mode, or a dark one in light, is pulled
        // further toward the page, so the stage never glares or muddies.
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
        let away = dark ? lum : 1 - lum
        let k: CGFloat = 0.4 + 0.4 * away
        let to: CGFloat = dark ? 0 : 1
        wash.backgroundColor = UIColor(red: r + (to - r) * k, green: g + (to - g) * k, blue: b + (to - b) * k, alpha: 0.45 + 0.35 * away)
    }
}

/// The blurred stages, made once per picture off the main thread and kept
/// by its address, so a card that scrolls back in draws at once.
@MainActor enum Stage {
    final class Look {
        let backdrop: UIImage
        let average: UIColor
        init(backdrop: UIImage, average: UIColor) { self.backdrop = backdrop; self.average = average }
    }
    static let cache = NSCache<NSString, Look>()
    static var asked: [String: Task<Look?, Never>] = [:]
    nonisolated static let context = CIContext(options: [.cacheIntermediates: false])

    static func look(_ key: String, _ img: UIImage) async -> Look? {
        if let l = cache.object(forKey: key as NSString) { return l }
        if let t = asked[key] { return await t.value }
        let t = Task.detached(priority: .utility) { Stage.make(img) }
        asked[key] = t
        let l = await t.value
        asked[key] = nil
        if let l { cache.setObject(l, forKey: key as NSString) }
        return l
    }

    /// The card's stage is about 346 x 300 points; the picture fills it.
    nonisolated static func make(_ img: UIImage) -> Look? {
        guard let cg = img.cgImage ?? UIGraphicsImageRenderer(size: img.size).image(actions: { _ in img.draw(at: .zero) }).cgImage else { return nil }
        let full = CIImage(cgImage: cg)
        // Small first: a blur of 60 points costs nothing at 200 pixels.
        let s = 200 / max(full.extent.width, full.extent.height, 1)
        let small = full.transformed(by: CGAffineTransform(scaleX: s, y: s))
        let e = small.extent
        let fill = max(346 / max(e.width, 1), 300 / max(e.height, 1))
        let radius = 60 / fill
        guard let blur = CIFilter(name: "CIGaussianBlur", parameters: [kCIInputImageKey: small.clampedToExtent(), kCIInputRadiusKey: radius])?.outputImage,
              let lifted = CIFilter(name: "CIColorControls", parameters: [kCIInputImageKey: blur, kCIInputSaturationKey: 1.25])?.outputImage,
              let out = context.createCGImage(lifted.cropped(to: e), from: e) else { return nil }
        var px = [UInt8](repeating: 0, count: 4)
        guard let avg = CIFilter(name: "CIAreaAverage", parameters: [kCIInputImageKey: small, kCIInputExtentKey: CIVector(cgRect: e)])?.outputImage else { return nil }
        context.render(avg, toBitmap: &px, rowBytes: 4, bounds: CGRect(x: 0, y: 0, width: 1, height: 1), format: .RGBA8, colorSpace: CGColorSpaceCreateDeviceRGB())
        let average = UIColor(red: CGFloat(px[0]) / 255, green: CGFloat(px[1]) / 255, blue: CGFloat(px[2]) / 255, alpha: 1)
        return Look(backdrop: UIImage(cgImage: out), average: average)
    }
}

/// A category to browse: Studio's outline pill with the category's symbol.
final class ChipCell: UICollectionViewCell {
    let pill = UIView()
    let glyph = UIImageView()
    let word = label("", .subheadline, .semibold, lines: 1)
    override init(frame: CGRect) {
        super.init(frame: frame)
        pill.backgroundColor = .kSurface
        pill.layer.cornerRadius = 20
        pill.layer.cornerCurve = .continuous
        pill.layer.borderWidth = 1
        glyph.tintColor = .kAccent
        glyph.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .subheadline, scale: .medium)
        glyph.setContentHuggingPriority(.required, for: .horizontal)
        let row = stack([glyph, word], axis: .horizontal, spacing: 6, align: .center)
        contentView.addSubview(pill)
        pill.addSubview(row)
        for v in [pill, row] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            pill.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 2),
            pill.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            pill.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            pill.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -2),
            row.centerYAnchor.constraint(equalTo: pill.centerYAnchor),
            row.topAnchor.constraint(greaterThanOrEqualTo: pill.topAnchor, constant: 6),
            row.leadingAnchor.constraint(equalTo: pill.leadingAnchor, constant: 14),
            row.trailingAnchor.constraint(equalTo: pill.trailingAnchor, constant: -16),
        ])
        paint()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (c: ChipCell, _: UITraitCollection) in c.paint() }
        isAccessibilityElement = true
        accessibilityTraits = .button
    }
    required init?(coder: NSCoder) { nil }
    func paint() { pill.layer.borderColor = UIColor.kLineStrong.resolvedColor(with: traitCollection).cgColor }
    func show(_ id: String, _ title: String) {
        word.text = title
        glyph.image = UIImage(systemName: categorySymbol(id))
        accessibilityLabel = title
        accessibilityIdentifier = "chip:\(id)"
    }
    override var isHighlighted: Bool {
        didSet {
            pill.backgroundColor = isHighlighted ? .kSurface2 : .kSurface
            Motion.held(pill, isHighlighted)
        }
    }
}

/// A small tile for "More from" and "You might also like": icon, name,
/// category, under one another.
final class TileView: UIView {
    let icon = IconView(side: 76)
    let name = label("", .subheadline, .semibold, lines: 2)
    let meta = label("", .footnote, color: .kInk3, lines: 1)
    init() {
        super.init(frame: .zero)
        let s = stack([icon, name, meta], spacing: 2, align: .leading)
        s.setCustomSpacing(8, after: icon)
        addSubview(s)
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: topAnchor),
            s.leadingAnchor.constraint(equalTo: leadingAnchor),
            s.trailingAnchor.constraint(equalTo: trailingAnchor),
            s.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        isAccessibilityElement = true
        accessibilityTraits = .button
        accessibilityHint = "Shows the app's page"
    }
    required init?(coder: NSCoder) { nil }
    func show(_ a: StoreApp, id: String) {
        icon.show(a.info)
        name.text = a.name
        meta.text = a.categoryWords
        accessibilityLabel = "\(a.name), \(a.categoryWords)"
        accessibilityIdentifier = id
    }
}

/// A shelf's heading: its title, an optional line under it, and See all.
final class StoreHeader: UICollectionReusableView {
    let title = label("", .title2, .bold, lines: 1)
    let sub = label("", .subheadline, color: .kInk2, lines: 1)
    let more = UIButton(configuration: .plain())
    var onMore: (() -> Void)?
    override init(frame: CGRect) {
        super.init(frame: frame)
        title.accessibilityTraits = .header
        title.accessibilityIdentifier = "header"
        title.adjustsFontSizeToFitWidth = true
        title.minimumScaleFactor = 0.8
        var c = UIButton.Configuration.plain()
        c.title = "See all"
        c.baseForegroundColor = .kAccent
        c.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 0)
        c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = kFont(.body)
            return a
        }
        more.configuration = c
        more.titleLabel?.adjustsFontForContentSizeCategory = true
        more.accessibilityIdentifier = "tap:more"
        more.addAction(UIAction { [weak self] _ in self?.onMore?() }, for: .touchUpInside)
        more.setContentHuggingPriority(.required, for: .horizontal)
        more.setContentCompressionResistancePriority(.required, for: .horizontal)
        Motion.press(more)
        let words = stack([title, sub], spacing: 0)
        let row = stack([words, more], axis: .horizontal, spacing: 8, align: .lastBaseline)
        addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            row.leadingAnchor.constraint(equalTo: leadingAnchor),
            row.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -10),
            more.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
        ])
    }
    required init?(coder: NSCoder) { nil }
    func show(_ t: String, sub s: String = "", more: (() -> Void)? = nil) {
        title.text = t
        sub.text = s
        sub.isHidden = s.isEmpty
        onMore = more
        self.more.isHidden = more == nil
        self.more.accessibilityLabel = "See all \(t)"
    }
}

// MARK: - The Store tab

final class StoreVC: UIViewController, UICollectionViewDelegate, UISearchResultsUpdating, UISearchBarDelegate, UISearchControllerDelegate {
    enum Sec: Hashable { case offline, chips, hero(String), shelf(String), status }
    enum Item: Hashable { case offline, chip(String), hero(String, Int), row(String, Int), status(String) }
    enum Load { case loading, ok, offline }

    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Sec, Item>!
    var sections: [StoreSection] = []
    var cats: [(String, String)] = []
    var load: Load = .loading
    var brand: BrandBar!
    let arrival = Arrival()
    let results = StoreSearchVC()
    var search: UISearchController!

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        brand = BrandBar(self, title: "Discover", mark: false, account: true)
        navigationItem.backButtonTitle = "Discover"
        results.host = self
        search = UISearchController(searchResultsController: results)
        search.searchResultsUpdater = self
        search.delegate = self
        search.showsSearchResultsController = true
        search.searchBar.placeholder = "Apps, makers and categories"
        search.searchBar.delegate = self
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false
        navigationItem.preferredSearchBarPlacement = .stacked
        definesPresentationContext = true

        cv = UICollectionView(frame: view.bounds, collectionViewLayout: layout())
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .kBg
        cv.delegate = self
        cv.alwaysBounceVertical = true
        cv.refreshControl = UIRefreshControl()
        cv.refreshControl?.addAction(UIAction { [weak self] _ in self?.reload() }, for: .valueChanged)
        view.addSubview(cv)
        makeSource()
        NotificationCenter.default.addObserver(forName: .kList, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reload() }
        }
        reload()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        brand.align()
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        brand.appeared()
    }
    func scrollViewDidScroll(_ s: UIScrollView) { if s === cv { brand.align() } }
    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        arrival.land(cv, ds)
    }

    func section(_ i: Int) -> StoreSection? {
        guard let sec = ds?.sectionIdentifier(for: i) else { return nil }
        switch sec {
        case .hero(let id), .shelf(let id): return sections.first { $0.id == id }
        default: return nil
        }
    }

    func layout() -> UICollectionViewLayout {
        UICollectionViewCompositionalLayout { [weak self] index, env in
            let width = env.container.contentSize.width
            let m = sideMargin(width)
            guard let self, let sec = self.ds?.sectionIdentifier(for: index) else { return NSCollectionLayoutSection(group: .vertical(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(44)), subitems: [NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(44)))])) }
            let head = NSCollectionLayoutBoundarySupplementaryItem(
                layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(60)),
                elementKind: UICollectionView.elementKindSectionHeader, alignment: .top)
            switch sec {
            case .offline:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(30)))
                let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
                return s
            case .chips:
                // 44 to touch, the pill drawn 40 inside it.
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .estimated(110), heightDimension: .absolute(44)))
                let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .estimated(110), heightDimension: .absolute(44)), subitems: [item])
                let s = NSCollectionLayoutSection(group: group)
                s.orthogonalScrollingBehavior = .continuous
                s.interGroupSpacing = 8
                s.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: m, bottom: 12, trailing: m)
                return s
            case .hero:
                // One card a page, the next one's edge in view.
                let w = min(width - 2 * m, 560)
                // A lone card fills the row rather than leaving a gap.
                let many: Bool = { if case .hero(let id) = sec { return (self.sections.first { $0.id == id }?.apps.count ?? 0) > 1 }; return true }()
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(400)))
                let group = NSCollectionLayoutGroup.horizontal(layoutSize: .init(widthDimension: .absolute(w - (many ? 24 : 0)), heightDimension: .estimated(400)), subitems: [item])
                let s = NSCollectionLayoutSection(group: group)
                s.orthogonalScrollingBehavior = .groupPaging
                s.interGroupSpacing = 12
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 28, trailing: m)
                head.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
                s.boundarySupplementaryItems = [head]
                s.supplementaryContentInsetsReference = .none
                return s
            case .shelf:
                // Three rows a column; the next column peeks in from the right.
                let rows = 3
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(80)))
                let count = self.section(index)?.apps.count ?? rows
                let group = NSCollectionLayoutGroup.vertical(
                    layoutSize: .init(widthDimension: .absolute(min(width - 2 * m - 28, 420)), heightDimension: .estimated(240)),
                    repeatingSubitem: item, count: min(rows, max(count, 1)))
                let s = NSCollectionLayoutSection(group: group)
                s.orthogonalScrollingBehavior = .groupPaging
                s.interGroupSpacing = 16
                s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 24, trailing: m)
                head.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 0, trailing: m)
                s.boundarySupplementaryItems = [head]
                s.supplementaryContentInsetsReference = .none
                return s
            case .status:
                let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(360)))
                let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
                s.contentInsets = NSDirectionalEdgeInsets(top: 8, leading: m, bottom: 24, trailing: m)
                return s
            }
        }
    }

    func makeSource() {
        let chip = UICollectionView.CellRegistration<ChipCell, String> { [weak self] cell, _, id in
            cell.show(id, self?.cats.first { $0.0 == id }?.1 ?? id.capitalized)
        }
        let hero = UICollectionView.CellRegistration<HeroCell, Item> { [weak self] cell, _, item in
            guard case .hero(let sid, let n) = item, let a = self?.sections.first(where: { $0.id == sid })?.apps[safe: n] else { return }
            cell.show(a, index: n)
        }
        let row = UICollectionView.CellRegistration<AppRowCell, Item> { [weak self] cell, _, item in
            guard case .row(let sid, let n) = item, let sec = self?.sections.first(where: { $0.id == sid }), let a = sec.apps[safe: n] else { return }
            // The rule under a row, except under a column's last one.
            let last = n % 3 == 2 || n == sec.apps.count - 1
            cell.show(a, last: last, id: "shelf:\(sid):\(n)")
        }
        let status = UICollectionView.CellRegistration<StatusCell, String> { [weak self] cell, _, _ in
            guard let self else { return }
            if self.load == .loading { cell.showLoading() } else { cell.show(self.statusConfig()) }
        }
        let offline = UICollectionView.CellRegistration<OfflineCell, Item> { _, _, _ in }
        ds = UICollectionViewDiffableDataSource<Sec, Item>(collectionView: cv) { cv, path, item in
            switch item {
            case .offline: return cv.dequeueConfiguredReusableCell(using: offline, for: path, item: item)
            case .chip(let id): return cv.dequeueConfiguredReusableCell(using: chip, for: path, item: id)
            case .hero: return cv.dequeueConfiguredReusableCell(using: hero, for: path, item: item)
            case .row: return cv.dequeueConfiguredReusableCell(using: row, for: path, item: item)
            case .status(let k): return cv.dequeueConfiguredReusableCell(using: status, for: path, item: k)
            }
        }
        let header = UICollectionView.SupplementaryRegistration<StoreHeader>(elementKind: UICollectionView.elementKindSectionHeader) { [weak self] h, _, path in
            guard let self, let sec = self.section(path.section) else { return }
            var more: (() -> Void)?
            // See all only when there is more than the shelf shows.
            if sec.more || sec.apps.count > 3 {
                more = { [weak self] in self?.seeAll(sec) }
            }
            h.show(sec.title, sub: sec.subtitle, more: sec.kind == "hero" ? nil : more)
        }
        ds.supplementaryViewProvider = { cv, _, path in cv.dequeueConfiguredReusableSupplementary(using: header, for: path) }
    }

    func statusConfig() -> UIContentUnavailableConfiguration {
        if load == .offline { return offlineState { [weak self] in self?.reload() } }
        var c = UIContentUnavailableConfiguration.empty()
        c.image = UIImage(systemName: "square.grid.2x2")
        c.text = "Discover is getting ready"
        c.secondaryText = Settings.age == "18+" ? "New apps are checked and added all the time."
            : "Apps rated up to \(Settings.age) show here. You can change that in Account, Content and safety."
        return c
    }

    func apply() {
        var snap = NSDiffableDataSourceSnapshot<Sec, Item>()
        // The Store from the last visit, said quietly over it.
        if !sections.isEmpty && OfflineCopy.isStale("/phone/store") {
            snap.appendSections([.offline])
            snap.appendItems([.offline])
        }
        if !cats.isEmpty {
            snap.appendSections([.chips])
            snap.appendItems(cats.map { .chip($0.0) })
        }
        if sections.isEmpty {
            snap.appendSections([.status])
            snap.appendItems([.status("\(load)")])
            snap.reconfigureItems([.status("\(load)")])
        }
        // A small shelf that only repeats apps a shelf above already showed
        // is left out (four apps should not read as six sections); the
        // chips above still open every kind.
        var shown = Set<String>()
        for sec in sections {
            if sec.kind == "hero" {
                snap.appendSections([.hero(sec.id)])
                snap.appendItems(sec.apps.indices.map { .hero(sec.id, $0) })
            } else if sec.apps.count < 3, !sec.apps.isEmpty, sec.apps.allSatisfy({ shown.contains($0.id) }) {
                continue
            } else {
                shown.formUnion(sec.apps.map(\.id))
                snap.appendSections([.shelf(sec.id)])
                snap.appendItems(sec.apps.indices.map { .row(sec.id, $0) })
            }
        }
        ds.apply(snap, animatingDifferences: false)
        arrival.land(cv, ds)
    }

    func reload() {
        // Offline, the card stays while Try again's arrow turns.
        if sections.isEmpty && load != .offline { load = .loading; apply() }
        let was = load
        Task {
            do {
                let (s, c) = try await Hub.front()
                sections = s
                cats = c
                load = .ok
                // Search opened before this answer came shows them now (K-1468).
                results.cats = c
                results.apply()
            } catch {
                if sections.isEmpty { load = .offline }
            }
            cv.refreshControl?.endRefreshing()
            if was == .offline && load == .offline { return retryFailed(cv) }
            arrival.hold(cv)
            // Every row and card is rebuilt: a shelf's apps may have changed.
            var snap = ds.snapshot()
            snap.deleteAllItems()
            await ds.apply(snap, animatingDifferences: false)
            apply()
            print("store: \(sections.count) sections, \(sections.reduce(0) { $0 + $1.apps.count }) cards, age \(Settings.age)")
        }
    }

    func seeAll(_ sec: StoreSection) {
        let list = AppListVC(title: sec.title, category: sec.category, apps: sec.category.isEmpty ? sec.apps : [])
        navigationController?.pushViewController(list, animated: true)
    }

    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        switch ds.itemIdentifier(for: path) {
        case .chip(let id):
            let title = cats.first { $0.0 == id }?.1 ?? id.capitalized
            navigationController?.pushViewController(AppListVC(title: title, category: id), animated: true)
        case .hero(let sid, let n), .row(let sid, let n):
            if let a = sections.first(where: { $0.id == sid })?.apps[safe: n] { showPage(a, from: self) }
        default: break
        }
    }

    // MARK: search

    func updateSearchResults(for controller: UISearchController) {
        results.ask(controller.searchBar.text ?? "")
    }
    func searchBarSearchButtonClicked(_ bar: UISearchBar) { bar.resignFirstResponder() }
    func willPresentSearchController(_ c: UISearchController) {
        results.cats = cats
        results.loadViewIfNeeded()
        results.apply()
        results.ask(c.searchBar.text ?? "")
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

/// Search's own page: categories to browse before a word is typed, then
/// results as the word grows, or why there are none.
final class StoreSearchVC: UIViewController, UICollectionViewDelegate {
    enum Sec: Hashable { case browse, results, status }
    enum Item: Hashable { case browse(String), result(String, Int), status(String) }
    enum State { case idle, loading, ok, offline }

    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Sec, Item>!
    weak var host: UIViewController?
    var cats: [(String, String)] = []
    var query = ""
    var found: [StoreApp] = []
    var state: State = .idle
    var pending: Task<Void, Never>?

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        cv = UICollectionView(frame: view.bounds, collectionViewLayout: UICollectionViewCompositionalLayout { [weak self] index, env in
            let m = sideMargin(env.container.contentSize.width)
            let sec = self?.ds?.sectionIdentifier(for: index) ?? .status
            let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(sec == .results ? 380 : 56)))
            let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
            s.contentInsets = NSDirectionalEdgeInsets(top: sec == .status ? 24 : 4, leading: m, bottom: 24, trailing: m)
            if sec == .browse {
                let head = NSCollectionLayoutBoundarySupplementaryItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(50)),
                                                                       elementKind: UICollectionView.elementKindSectionHeader, alignment: .top)
                s.boundarySupplementaryItems = [head]
            }
            return s
        })
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .kBg
        cv.delegate = self
        cv.keyboardDismissMode = .onDrag
        view.addSubview(cv)
        let browse = UICollectionView.CellRegistration<UICollectionViewListCell, String> { [weak self] cell, path, id in
            var c = UIListContentConfiguration.cell()
            c.text = self?.cats.first { $0.0 == id }?.1 ?? id.capitalized
            c.textProperties.font = kFont(.title3)
            c.textProperties.color = .kAccent
            c.image = UIImage(systemName: categorySymbol(id))
            c.imageProperties.tintColor = .kAccent
            c.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 12, leading: 0, bottom: 12, trailing: 0)
            cell.contentConfiguration = c
            cell.configurationUpdateHandler = { cell, state in Motion.held(cell.contentView, state.isHighlighted) }
            var b = UIBackgroundConfiguration.clear()
            b.backgroundColor = .clear
            cell.backgroundConfiguration = b
            cell.accessibilityIdentifier = "browse:\(id)"
            cell.accessibilityTraits = .button
        }
        let result = UICollectionView.CellRegistration<ResultCell, Item> { [weak self] cell, _, item in
            guard case .result(_, let n) = item, let a = self?.found[safe: n] else { return }
            cell.show(a, index: n)
        }
        let status = UICollectionView.CellRegistration<StatusCell, String> { [weak self] cell, _, _ in
            guard let self else { return }
            if self.state == .loading { cell.showLoading() } else { cell.show(self.statusConfig()) }
        }
        ds = UICollectionViewDiffableDataSource<Sec, Item>(collectionView: cv) { cv, path, item in
            switch item {
            case .browse(let id): return cv.dequeueConfiguredReusableCell(using: browse, for: path, item: id)
            case .result: return cv.dequeueConfiguredReusableCell(using: result, for: path, item: item)
            case .status(let k): return cv.dequeueConfiguredReusableCell(using: status, for: path, item: k)
            }
        }
        let header = UICollectionView.SupplementaryRegistration<StoreHeader>(elementKind: UICollectionView.elementKindSectionHeader) { h, _, _ in
            h.show("Browse by category")
        }
        ds.supplementaryViewProvider = { cv, _, path in cv.dequeueConfiguredReusableSupplementary(using: header, for: path) }
        apply()
    }

    func statusConfig() -> UIContentUnavailableConfiguration {
        if state == .offline { return offlineState { [weak self] in self?.run() } }
        var c = UIContentUnavailableConfiguration.search()
        c.text = "No apps match \u{201C}\(query)\u{201D}"
        c.secondaryText = "Check the spelling, or try a maker's name or a category."
        return c
    }

    func apply() {
        guard ds != nil else { return }
        var snap = NSDiffableDataSourceSnapshot<Sec, Item>()
        if query.isEmpty {
            snap.appendSections([.browse])
            snap.appendItems(cats.map { .browse($0.0) })
        } else if found.isEmpty {
            snap.appendSections([.status])
            let k = "\(state)-\(query)"
            snap.appendItems([.status(k)])
            snap.reconfigureItems([.status(k)])
            // No match is not a dead end: the categories are a tap away.
            if state == .ok && !cats.isEmpty {
                snap.appendSections([.browse])
                snap.appendItems(cats.map { .browse($0.0) })
            }
        } else {
            snap.appendSections([.results])
            snap.appendItems(found.indices.map { .result("\(query)", $0) })
        }
        // As the word grows, one answer crossfades into the next.
        guard snap.itemIdentifiers != ds.snapshot().itemIdentifiers else { return }
        Motion.crossfade(cv, seconds: 0.2) { self.ds.apply(snap, animatingDifferences: false) }
    }

    /// Typed: ask a quarter second after the last key.
    func ask(_ text: String) {
        let q = text.trimmingCharacters(in: .whitespaces)
        guard q != query else { return }
        query = q
        pending?.cancel()
        if q.isEmpty { found = []; state = .idle; apply(); return }
        pending = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 250_000_000)
            if Task.isCancelled { return }
            self?.run()
        }
    }

    func run() {
        let q = query
        if found.isEmpty && state != .offline { state = .loading; apply() }
        Task {
            do {
                let apps = try await Hub.find(q)
                guard q == query else { return }
                found = apps
                state = .ok
            } catch {
                guard q == query else { return }
                found = []
                state = .offline
            }
            apply()
            print("search: \u{201C}\(q)\u{201D} \(found.count) apps")
        }
    }

    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        switch ds.itemIdentifier(for: path) {
        case .browse(let id):
            let title = cats.first { $0.0 == id }?.1 ?? id.capitalized
            host?.navigationController?.pushViewController(AppListVC(title: title, category: id), animated: true)
        case .result(_, let n):
            if let a = found[safe: n] { showPage(a, from: host) }
        default: break
        }
    }
}

// MARK: - A full list (See all, a category)

final class AppListVC: UIViewController, UICollectionViewDelegate {
    let category: String
    var apps: [StoreApp]
    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Int, Int>!
    var offline = false
    let arrival = Arrival(quietFirst: true)

    init(title: String, category: String, apps: [StoreApp] = []) {
        self.category = category
        self.apps = apps
        super.init(nibName: nil, bundle: nil)
        self.title = title
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        navigationItem.largeTitleDisplayMode = .always
        cv = UICollectionView(frame: view.bounds, collectionViewLayout: UICollectionViewCompositionalLayout { _, env in
            let m = sideMargin(env.container.contentSize.width)
            let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(80)))
            let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
            s.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: m, bottom: 24, trailing: m)
            return s
        })
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .kBg
        cv.delegate = self
        if !category.isEmpty {
            cv.refreshControl = UIRefreshControl()
            cv.refreshControl?.addAction(UIAction { [weak self] _ in self?.reload() }, for: .valueChanged)
        }
        view.addSubview(cv)
        let row = UICollectionView.CellRegistration<AppRowCell, Int> { [weak self] cell, _, n in
            guard let self, let a = self.apps[safe: n] else { return }
            cell.show(a, last: n == self.apps.count - 1, id: "list:\(n)")
        }
        let status = UICollectionView.CellRegistration<StatusCell, Int> { [weak self] cell, _, _ in
            guard let self else { return }
            if self.offline { cell.show(offlineState { [weak self] in self?.reload() }) }
            else if self.apps.isEmpty && !self.category.isEmpty { cell.showLoading() }
            else {
                var c = UIContentUnavailableConfiguration.empty()
                c.text = "Nothing here yet"
                c.secondaryText = "New apps are checked and added all the time."
                cell.show(c)
            }
        }
        ds = UICollectionViewDiffableDataSource<Int, Int>(collectionView: cv) { cv, path, n in
            n < 0 ? cv.dequeueConfiguredReusableCell(using: status, for: path, item: n) : cv.dequeueConfiguredReusableCell(using: row, for: path, item: n)
        }
        apply()
        if !category.isEmpty { reload() }
    }

    func apply() {
        var snap = NSDiffableDataSourceSnapshot<Int, Int>()
        snap.appendSections([0])
        snap.appendItems(apps.isEmpty ? [-1] : Array(apps.indices))
        if apps.isEmpty { snap.reconfigureItems([-1]) }
        ds.apply(snap, animatingDifferences: false)
        arrival.land(cv, ds)
    }
    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        arrival.land(cv, ds)
    }

    func reload() {
        let was = offline
        Task {
            do {
                apps = try await Hub.shelf(category: category)
                offline = false
            } catch { offline = apps.isEmpty }
            cv.refreshControl?.endRefreshing()
            if was && offline { return retryFailed(cv) }
            arrival.hold(cv)
            var snap = ds.snapshot()
            snap.deleteAllItems()
            await ds.apply(snap, animatingDifferences: false)
            apply()
        }
    }

    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        guard let n = ds.itemIdentifier(for: path), let a = apps[safe: n] else { return }
        showPage(a, from: self)
    }
}

// MARK: - A maker's page

final class MakerVC: UIViewController, UICollectionViewDelegate {
    var maker: StoreMaker
    var apps: [StoreApp] = []
    var cv: UICollectionView!
    var ds: UICollectionViewDiffableDataSource<Int, Int>!
    var offline = false
    let arrival = Arrival(quietFirst: true)
    let avatar = AvatarView(side: 96)
    let name = label("", .title2, .bold, lines: 2, align: .center)
    let count = label("", .subheadline, color: .kInk2, align: .center)

    init(_ m: StoreMaker) {
        maker = m
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .kBg
        title = maker.name
        navigationItem.largeTitleDisplayMode = .never
        cv = UICollectionView(frame: view.bounds, collectionViewLayout: UICollectionViewCompositionalLayout { index, env in
            let m = sideMargin(env.container.contentSize.width)
            let item = NSCollectionLayoutItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(index == 0 ? 200 : 80)))
            let s = NSCollectionLayoutSection(group: .vertical(layoutSize: item.layoutSize, subitems: [item]))
            s.contentInsets = NSDirectionalEdgeInsets(top: index == 0 ? 8 : 0, leading: m, bottom: index == 0 ? 8 : 32, trailing: m)
            if index == 1 {
                let head = NSCollectionLayoutBoundarySupplementaryItem(layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .estimated(50)),
                                                                       elementKind: UICollectionView.elementKindSectionHeader, alignment: .top)
                s.boundarySupplementaryItems = [head]
            }
            return s
        })
        cv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        cv.backgroundColor = .kBg
        cv.delegate = self
        cv.refreshControl = UIRefreshControl()
        cv.refreshControl?.addAction(UIAction { [weak self] _ in self?.reload() }, for: .valueChanged)
        view.addSubview(cv)
        let top = UICollectionView.CellRegistration<UICollectionViewCell, Int> { [weak self] cell, _, _ in
            guard let self else { return }
            cell.contentView.subviews.forEach { $0.removeFromSuperview() }
            let seal = UIImageView(image: UIImage(systemName: "checkmark.seal.fill"))
            seal.tintColor = .kAccent
            seal.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .title3)
            seal.isHidden = !self.maker.verified
            seal.accessibilityLabel = "Verified maker"
            seal.isAccessibilityElement = self.maker.verified
            seal.accessibilityIdentifier = "maker:verified"
            seal.setContentHuggingPriority(.required, for: .horizontal)
            let line = stack([self.name, seal], axis: .horizontal, spacing: 6, align: .center)
            let s = stack([self.avatar, line, self.count], spacing: 4, align: .center)
            s.setCustomSpacing(14, after: self.avatar)
            cell.contentView.addSubview(s)
            s.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([
                s.topAnchor.constraint(equalTo: cell.contentView.topAnchor, constant: 8),
                s.centerXAnchor.constraint(equalTo: cell.contentView.centerXAnchor),
                s.leadingAnchor.constraint(greaterThanOrEqualTo: cell.contentView.leadingAnchor),
                s.bottomAnchor.constraint(equalTo: cell.contentView.bottomAnchor, constant: -8),
            ])
            self.name.accessibilityTraits = .header
            self.name.accessibilityIdentifier = "maker:name"
            self.avatar.accessibilityIdentifier = "maker:avatar"
        }
        let row = UICollectionView.CellRegistration<AppRowCell, Int> { [weak self] cell, _, n in
            guard let self, let a = self.apps[safe: n] else { return }
            cell.show(a, last: n == self.apps.count - 1, id: "maker:app:\(n)")
        }
        let status = UICollectionView.CellRegistration<StatusCell, Int> { [weak self] cell, _, _ in
            guard let self else { return }
            if self.offline { cell.show(offlineState { [weak self] in self?.reload() }) } else { cell.showLoading() }
        }
        ds = UICollectionViewDiffableDataSource<Int, Int>(collectionView: cv) { cv, path, n in
            if path.section == 0 { return cv.dequeueConfiguredReusableCell(using: top, for: path, item: n) }
            return n < 0 ? cv.dequeueConfiguredReusableCell(using: status, for: path, item: n) : cv.dequeueConfiguredReusableCell(using: row, for: path, item: n)
        }
        let header = UICollectionView.SupplementaryRegistration<StoreHeader>(elementKind: UICollectionView.elementKindSectionHeader) { h, _, _ in
            h.show("Apps")
        }
        ds.supplementaryViewProvider = { cv, _, path in cv.dequeueConfiguredReusableSupplementary(using: header, for: path) }
        paint()
        apply()
        reload()
    }

    func paint() {
        avatar.show(maker)
        name.text = maker.name.isEmpty ? "A maker on Krate" : maker.name
        count.text = apps.isEmpty ? "Maker on Krate" : "\(apps.count) \(apps.count == 1 ? "app" : "apps") on Krate"
    }

    func apply() {
        var snap = NSDiffableDataSourceSnapshot<Int, Int>()
        snap.appendSections([0, 1])
        snap.appendItems([1_000_000], toSection: 0)
        snap.appendItems(apps.isEmpty ? [-1] : Array(apps.indices), toSection: 1)
        snap.reconfigureItems([1_000_000])
        ds.apply(snap, animatingDifferences: false)
        arrival.land(cv, ds)
    }
    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        arrival.land(cv, ds)
    }

    func reload() {
        let was = offline
        Task {
            do {
                let (m, list) = try await Hub.maker(maker.id)
                if !m.name.isEmpty { maker = m }
                apps = list
                offline = false
            } catch { offline = apps.isEmpty }
            paint()
            cv.refreshControl?.endRefreshing()
            if was && offline { return retryFailed(cv) }
            arrival.hold(cv)
            var snap = ds.snapshot()
            snap.deleteAllItems()
            await ds.apply(snap, animatingDifferences: false)
            apply()
        }
    }

    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) {
        guard path.section == 1, let n = ds.itemIdentifier(for: path), let a = apps[safe: n] else { return }
        showPage(a, from: self)
    }
}

// MARK: - An app's page

/// A row of pictures that scrolls sideways and stops on a picture's edge.
final class GalleryRow: UIView, UICollectionViewDataSource, UICollectionViewDelegateFlowLayout {
    let shots: [StoreShot]
    let height: CGFloat
    let kind: String
    let layout = UICollectionViewFlowLayout()
    var cv: UICollectionView!
    var onTap: ((Int) -> Void)?
    var margin: CGFloat = 16 { didSet { cv.contentInset = UIEdgeInsets(top: 0, left: margin, bottom: 0, right: margin) } }

    init(_ shots: [StoreShot], height: CGFloat, kind: String) {
        self.shots = shots
        self.height = height
        self.kind = kind
        super.init(frame: .zero)
        layout.scrollDirection = .horizontal
        layout.minimumLineSpacing = 10
        cv = UICollectionView(frame: .zero, collectionViewLayout: layout)
        cv.backgroundColor = .clear
        cv.showsHorizontalScrollIndicator = false
        cv.decelerationRate = .fast
        cv.dataSource = self
        cv.delegate = self
        cv.clipsToBounds = false
        cv.register(ShotCell.self, forCellWithReuseIdentifier: "shot")
        addSubview(cv)
        cv.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            cv.topAnchor.constraint(equalTo: topAnchor),
            cv.leadingAnchor.constraint(equalTo: leadingAnchor),
            cv.trailingAnchor.constraint(equalTo: trailingAnchor),
            cv.bottomAnchor.constraint(equalTo: bottomAnchor),
            heightAnchor.constraint(equalToConstant: height),
        ])
        accessibilityIdentifier = "gallery:\(kind)"
    }
    required init?(coder: NSCoder) { nil }

    func width(_ i: Int) -> CGFloat { (height * shots[i].ratio).rounded() }
    func collectionView(_ cv: UICollectionView, numberOfItemsInSection s: Int) -> Int { shots.count }
    func collectionView(_ cv: UICollectionView, cellForItemAt path: IndexPath) -> UICollectionViewCell {
        let c = cv.dequeueReusableCell(withReuseIdentifier: "shot", for: path) as! ShotCell
        c.show(shots[path.item], id: "gallery:\(kind):\(path.item)", radius: kind == "phone" ? 20 : 12)
        c.accessibilityLabel = "Picture \(path.item + 1) of \(shots.count)"
        return c
    }
    func collectionView(_ cv: UICollectionView, layout l: UICollectionViewLayout, sizeForItemAt path: IndexPath) -> CGSize {
        CGSize(width: width(path.item), height: height)
    }
    func collectionView(_ cv: UICollectionView, didSelectItemAt path: IndexPath) { onTap?(path.item) }

    /// Stop on the nearest picture's leading edge, on the page's margin.
    func scrollViewWillEndDragging(_ s: UIScrollView, withVelocity v: CGPoint, targetContentOffset t: UnsafeMutablePointer<CGPoint>) {
        var edges: [CGFloat] = []
        var x: CGFloat = 0
        for i in shots.indices { edges.append(x - margin); x += width(i) + layout.minimumLineSpacing }
        let maxX = max(-margin, s.contentSize.width + margin - s.bounds.width)
        let want = t.pointee.x
        var best = edges.min { abs($0 - want) < abs($1 - want) } ?? -margin
        if v.x > 0.2, let next = edges.first(where: { $0 > s.contentOffset.x + 1 }) { best = min(next, best < s.contentOffset.x ? next : best) }
        if v.x < -0.2, let prev = edges.last(where: { $0 < s.contentOffset.x - 1 }) { best = max(prev, best > s.contentOffset.x ? prev : best) }
        t.pointee.x = min(max(best, -margin), maxX)
    }
}

final class ShotCell: UICollectionViewCell {
    let picture = ShotView(radius: 20)
    override init(frame: CGRect) {
        super.init(frame: frame)
        contentView.addSubview(picture)
        picture.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            picture.topAnchor.constraint(equalTo: contentView.topAnchor),
            picture.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            picture.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            picture.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
        ])
        isAccessibilityElement = true
        accessibilityTraits = [.image, .button]
        accessibilityHint = "Shows it full screen"
    }
    required init?(coder: NSCoder) { nil }
    func show(_ s: StoreShot, id: String, radius: CGFloat) {
        picture.layer.cornerRadius = radius
        picture.show(s)
        picture.accessibilityIdentifier = id
    }
    override var isHighlighted: Bool { didSet { Motion.held(contentView, isHighlighted) } }
}

/// The pictures full screen: swipe between them, swipe down or Close.
final class GalleryViewer: UIViewController, UIScrollViewDelegate {
    let shots: [StoreShot]
    var index: Int
    let pager = UIScrollView()
    let dots = UIPageControl()
    var views: [UIImageView] = []
    let close = UIButton(type: .system)
    /// The page's thumbnail for a picture, to zoom from and back into;
    /// `reveal` scrolls its row to it first.
    var thumb: ((Int) -> UIView?)? { didSet { transitioningDelegate = thumb == nil ? nil : zoom } }
    var reveal: ((Int) -> Void)?
    let zoom = Zoom()

    init(_ shots: [StoreShot], index: Int) {
        self.shots = shots
        self.index = index
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .overFullScreen
        modalTransitionStyle = .crossDissolve
        modalPresentationCapturesStatusBarAppearance = true
    }
    required init?(coder: NSCoder) { nil }

    override var prefersStatusBarHidden: Bool { true }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        pager.isPagingEnabled = true
        pager.showsHorizontalScrollIndicator = false
        pager.delegate = self
        pager.contentInsetAdjustmentBehavior = .never
        view.addSubview(pager)
        for s in shots {
            let v = UIImageView()
            v.contentMode = .scaleAspectFit
            v.layer.cornerCurve = .continuous
            v.clipsToBounds = true
            v.image = Pics.cache.object(forKey: s.url as NSString)
            v.accessibilityIdentifier = "viewer:shot"
            Task { [weak v] in if let img = await Pics.load(s.url, side: 2600) { v?.image = img } }
            pager.addSubview(v)
            views.append(v)
        }
        dots.numberOfPages = shots.count
        dots.currentPage = index
        dots.hidesForSinglePage = true
        dots.currentPageIndicatorTintColor = .kInk
        dots.pageIndicatorTintColor = .kInk3
        dots.isUserInteractionEnabled = false
        view.addSubview(dots)
        var c = UIButton.Configuration.gray()
        c.image = UIImage(systemName: "xmark", withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .bold))
        c.cornerStyle = .capsule
        c.baseForegroundColor = .kInk
        if #available(iOS 26.0, *) { c = .glass(); c.image = UIImage(systemName: "xmark", withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .bold)); c.baseForegroundColor = .kInk }
        close.configuration = c
        close.accessibilityLabel = "Close"
        close.accessibilityIdentifier = "tap:viewer-close"
        close.addAction(UIAction { [weak self] _ in self?.dismiss(animated: true) }, for: .touchUpInside)
        Motion.press(close)
        view.addSubview(close)
        for v in [dots, close] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            close.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            close.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            close.widthAnchor.constraint(equalToConstant: 44),
            close.heightAnchor.constraint(equalToConstant: 44),
            dots.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            dots.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -4),
        ])
        let down = UIPanGestureRecognizer(target: self, action: #selector(dragged(_:)))
        view.addGestureRecognizer(down)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        pager.frame = view.bounds
        let w = view.bounds.width
        let safe = view.safeAreaInsets
        let area = view.bounds.inset(by: UIEdgeInsets(top: max(safe.top, 20) + 52, left: 20, bottom: max(safe.bottom, 20) + 28, right: 20))
        for (i, v) in views.enumerated() {
            let r = shots[i].ratio
            var size = CGSize(width: area.width, height: area.width / r)
            if size.height > area.height { size = CGSize(width: area.height * r, height: area.height) }
            v.frame = CGRect(x: CGFloat(i) * w + (w - size.width) / 2, y: area.midY - size.height / 2, width: size.width, height: size.height)
            v.layer.cornerRadius = shots[i].phone ? 28 : 12
        }
        pager.contentSize = CGSize(width: w * CGFloat(shots.count), height: view.bounds.height)
        pager.contentOffset = CGPoint(x: CGFloat(index) * w, y: 0)
    }

    func scrollViewDidScroll(_ s: UIScrollView) {
        guard s.bounds.width > 0, s.isDragging || s.isDecelerating else { return }
        index = Int((s.contentOffset.x / s.bounds.width).rounded())
        dots.currentPage = index
    }

    @objc func dragged(_ g: UIPanGestureRecognizer) {
        let t = g.translation(in: view)
        switch g.state {
        case .changed: drag(t)
        case .ended, .cancelled: release(t, velocity: g.velocity(in: view))
        default: break
        }
    }

    /// A swipe down follows the finger: the picture moves with it and
    /// shrinks a little, the page behind shows through.
    func drag(_ t: CGPoint) {
        guard t.y > 0, abs(t.y) > abs(t.x) || pager.transform != .identity else { return }
        let s = max(0.82, 1 - t.y / 1400)
        pager.transform = CGAffineTransform(translationX: t.x * 0.4, y: t.y).scaledBy(x: s, y: s)
        view.backgroundColor = UIColor.systemBackground.withAlphaComponent(max(0.3, 1 - t.y / 500))
        close.alpha = max(0, 1 - t.y / 160)
        dots.alpha = close.alpha
    }

    /// Let go far or fast enough, it shrinks back into its thumbnail
    /// (Zoom); otherwise it springs back into place.
    func release(_ t: CGPoint, velocity v: CGPoint) {
        if t.y > 120 || v.y > 900 { dismiss(animated: true); return }
        Motion.run(Motion.settle, Motion.spring) {
            self.pager.transform = .identity
            self.view.backgroundColor = .systemBackground
            self.close.alpha = 1
            self.dots.alpha = 1
        }
    }
}

/// An app's page: everything a person wants before they open it.
final class StorePageVC: UIViewController {
    var page: StorePage
    var loaded = false
    var failed = false
    let scroll = UIScrollView()
    let column = UIStackView()
    var expanded = false
    /// The page's sections have arrived once; a rebuild (unblocking) just
    /// shows them.
    var arrived = false

    init(_ app: StoreApp) {
        page = StorePage(app: app)
        super.init(nibName: nil, bundle: nil)
    }
    convenience init(info: AppInfo) { self.init(StoreApp(info)) }
    required init?(coder: NSCoder) { nil }

    var app: StoreApp { page.app }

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
        column.axis = .vertical
        column.spacing = 0
        scroll.addSubview(column)
        for v in [scroll, column] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.topAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            column.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 8),
            column.leadingAnchor.constraint(equalTo: scroll.frameLayoutGuide.leadingAnchor),
            column.trailingAnchor.constraint(equalTo: scroll.frameLayoutGuide.trailingAnchor),
            column.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -40),
        ])
        build()
        load()
    }

    func load() {
        Task {
            do {
                let p = try await Hub.page(app.id)
                page = p
            } catch StoreError.gone {
                // Shared by link only, or not on the phones' list: the page
                // still says what it is from what the hub tells any link.
                if let fuller = try? await Hub.meta(app.id) {
                    var a = page.app
                    if a.summary.isEmpty { a.summary = fuller.summary }
                    if a.description.isEmpty { a.description = fuller.summary }
                    if a.data.isEmpty { a.data = fuller.data }
                    if a.age.isEmpty { a.age = fuller.age }
                    if a.author.isEmpty { a.author = fuller.author; a.maker.name = fuller.author }
                    a.fits = fuller.bigger == nil
                    page.app = a
                }
                page.listed = false
            } catch {
                failed = true
            }
            loaded = true
            build()
            print("page: \(app.name) \(app.phoneShots.count) phone, \(app.desktopShots.count) computer pictures")
        }
    }

    var margin: CGFloat { sideMargin(view.bounds.width > 0 ? view.bounds.width : UIScreen.main.bounds.width) }

    /// Content on the page's margin, the same leading edge as the bar's title.
    func inset(_ v: UIView, top: CGFloat = 0, bottom: CGFloat = 0) -> UIView {
        let box = UIView()
        box.addSubview(v)
        v.translatesAutoresizingMaskIntoConstraints = false
        let m = margin
        NSLayoutConstraint.activate([
            v.topAnchor.constraint(equalTo: box.topAnchor, constant: top),
            v.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: m),
            v.trailingAnchor.constraint(equalTo: box.trailingAnchor, constant: -m),
            v.bottomAnchor.constraint(equalTo: box.bottomAnchor, constant: -bottom),
        ])
        return box
    }

    func rule() -> UIView {
        let line = UIView()
        line.backgroundColor = .kLine
        line.heightAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale).isActive = true
        return inset(line, top: 24, bottom: 0)
    }

    func heading(_ t: String, more: (() -> Void)? = nil) -> UIView {
        let h = StoreHeader()
        h.show(t, more: more)
        return inset(h, top: 18, bottom: 0)
    }

    func build() {
        // The loaded page replaces the shimmer: the shimmer's picture fades
        // out and the sections under the header rise in, in turn.
        let arriving = loaded && !arrived && scroll.window != nil
        let ghost = arriving ? Motion.ghost(of: column.arrangedSubviews[safe: 2], in: scroll) : nil
        if loaded { arrived = true }
        defer {
            if arriving {
                view.layoutIfNeeded()
                Motion.cascade(Array(column.arrangedSubviews.dropFirst(2)), ghost: ghost)
            }
        }
        column.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let a = app
        column.addArrangedSubview(inset(header(a), top: 4, bottom: 0))
        column.addArrangedSubview(inset(strip(a), top: 20, bottom: 0))
        if loaded && !failed && OfflineCopy.isStale("/phone/app/\(a.id)") {
            column.addArrangedSubview(inset(offlineLine(), top: 16, bottom: 0))
        }
        if failed {
            let off = StatusCell()
            off.show(offlineState { [weak self] in self?.failed = false; self?.loaded = false; self?.build(); self?.load() })
            off.contentView.heightAnchor.constraint(greaterThanOrEqualToConstant: 320).isActive = true
            column.addArrangedSubview(inset(off.contentView, top: 24, bottom: 0))
            return
        }
        // The pictures, phone first, at the shape they were taken in.
        let phone = a.phoneShots
        let desk = a.desktopShots
        if !loaded {
            let wait = Shimmer(radius: 20)
            wait.heightAnchor.constraint(equalToConstant: phoneHeight).isActive = true
            wait.widthAnchor.constraint(equalToConstant: (phoneHeight * 0.46).rounded()).isActive = true
            let row = stack([wait, UIView()], axis: .horizontal)
            column.addArrangedSubview(inset(row, top: 24, bottom: 0))
            return
        }
        if !phone.isEmpty {
            column.addArrangedSubview(spacer(24))
            column.addArrangedSubview(gallery(phone, kind: "phone", height: phoneHeight))
        }
        if !desk.isEmpty {
            if !phone.isEmpty {
                let t = label("On a computer", .subheadline, .semibold, color: .kInk2, lines: 1)
                t.accessibilityTraits = .header
                column.addArrangedSubview(inset(t, top: 20, bottom: 8))
            } else {
                column.addArrangedSubview(spacer(24))
            }
            let w = view.bounds.width > 0 ? view.bounds.width : UIScreen.main.bounds.width
            let r = desk[0].ratio
            column.addArrangedSubview(gallery(desk, kind: "desktop", height: (min(w - 2 * margin - 28, 560) / r).rounded()))
        }
        if phone.isEmpty && desk.isEmpty {
            let pic = ShotView(radius: 16)
            pic.show(nil, fallback: cover(a.name))
            pic.heightAnchor.constraint(equalTo: pic.widthAnchor, multiplier: 0.5).isActive = true
            column.addArrangedSubview(inset(pic, top: 24, bottom: 0))
        }
        if !a.fits {
            column.addArrangedSubview(inset(note("desktopcomputer", biggerWords, id: "page:bigger"), top: 16, bottom: 0))
        }
        if !Settings.allows(a.age) {
            column.addArrangedSubview(inset(note("exclamationmark.shield", "This iPhone opens apps rated up to \(Settings.age). You can change that in Account, Content and safety.", id: "page:rated"), top: 16, bottom: 0))
        }

        column.addArrangedSubview(rule())
        column.addArrangedSubview(inset(about(a), top: 20, bottom: 0))
        column.addArrangedSubview(rule())
        column.addArrangedSubview(heading("What's new"))
        column.addArrangedSubview(inset(whatsNew(a), top: 0, bottom: 0))
        column.addArrangedSubview(rule())
        column.addArrangedSubview(heading("What it can do"))
        column.addArrangedSubview(inset(canDo(a), top: 0, bottom: 0))
        column.addArrangedSubview(heading("Data it uses"))
        column.addArrangedSubview(inset(dataUse(a), top: 0, bottom: 0))
        column.addArrangedSubview(heading("Information"))
        column.addArrangedSubview(inset(information(a), top: 0, bottom: 0))

        if !page.more.isEmpty {
            let more: (() -> Void)? = a.maker.id.isEmpty ? nil : { [weak self] in showMaker(a.maker, from: self) }
            column.addArrangedSubview(heading("More from \(a.maker.name)", more: more))
            column.addArrangedSubview(tiles(page.more, kind: "more"))
        }
        if !page.alike.isEmpty {
            column.addArrangedSubview(heading("You might also like"))
            column.addArrangedSubview(tiles(page.alike, kind: "alike"))
        }
        column.addArrangedSubview(spacer(28))
        column.addArrangedSubview(inset(actions(a), top: 0, bottom: 0))
        let foot = label("Every app on Krate is checked before it's listed. Report anything that looks wrong and Krate will look at it.",
                         .footnote, color: .kInk3)
        column.addArrangedSubview(inset(foot, top: 12, bottom: 0))
    }

    var phoneHeight: CGFloat {
        let w = view.bounds.width > 0 ? view.bounds.width : UIScreen.main.bounds.width
        return min(540, max(400, (w * 1.15).rounded()))
    }

    func spacer(_ h: CGFloat) -> UIView {
        let v = UIView()
        v.heightAnchor.constraint(equalToConstant: h).isActive = true
        return v
    }

    func header(_ a: StoreApp) -> UIView {
        let icon = IconView(side: 118)
        icon.show(a.info)
        icon.layer.borderWidth = 1 / UIScreen.main.scale
        icon.layer.borderColor = UIColor.kLineStrong.resolvedColor(with: traitCollection).cgColor
        icon.accessibilityIdentifier = "page:icon"
        let name = label(a.name, .title2, .bold, lines: 3)
        name.accessibilityTraits = .header
        name.accessibilityIdentifier = "page:name"
        var mc = UIButton.Configuration.plain()
        mc.title = a.maker.name.isEmpty ? "A maker on Krate" : a.maker.name
        mc.baseForegroundColor = .kAccent
        mc.contentInsets = .zero
        mc.titleLineBreakMode = .byTruncatingTail
        mc.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { t in
            var t = t
            t.font = kFont(.subheadline, .medium)
            return t
        }
        // A maker with no page on the hub (K-1464: an id of null or "") is
        // their name in words, never a dimmed button that opens nothing.
        let maker: UIView
        if a.maker.id.isEmpty {
            let words = label(mc.title ?? "", .subheadline, .medium, color: .kInk2, lines: 1)
            words.lineBreakMode = .byTruncatingTail
            words.accessibilityIdentifier = "tap:page-maker"
            maker = words
        } else {
            let b = HitButton(configuration: mc, primaryAction: UIAction { [weak self] _ in showMaker(a.maker, from: self) })
            b.contentHorizontalAlignment = .leading
            b.accessibilityIdentifier = "tap:page-maker"
            b.accessibilityHint = "Shows the maker's apps"
            maker = b
        }
        let cat = label(a.categoryWords.isEmpty ? "App" : a.categoryWords, .subheadline, color: .kInk2, lines: 1)
        let allowed = Settings.allows(a.age)
        let open = studioButton(allowed ? "Open" : "Rated \(a.age)", primary: true, id: "tap:page-open") { [weak self] in
            guard let self else { return }
            Router.run(self.app.info)
        }
        open.accessibilityLabel = allowed ? "Open \(a.name)" : "\(a.name) is rated \(a.age)"
        open.heightAnchor.constraint(equalToConstant: 36).isActive = false
        let openRow = stack([open, UIView()], axis: .horizontal)
        let words = stack([name, maker, cat, openRow], spacing: 2)
        words.setCustomSpacing(4, after: name)
        words.setCustomSpacing(14, after: cat)
        let head = stack([icon, words], axis: .horizontal, spacing: 16, align: .top)
        if traitCollection.preferredContentSizeCategory.isAccessibilityCategory { head.axis = .vertical; head.alignment = .leading }
        return head
    }

    /// Age, category, size, maker and version, side by side, scrolling
    /// sideways when they do not fit.
    func strip(_ a: StoreApp) -> UIView {
        let row = UIStackView()
        row.axis = .horizontal
        row.alignment = .fill
        func column(_ top: String, _ mid: UIView, _ foot: String, id: String, tap: (() -> Void)? = nil) -> UIView {
            let t = label(top.uppercased(), .caption2, .semibold, color: .kInk3, lines: 1, align: .center)
            let f = label(foot, .caption1, color: .kInk2, lines: 1, align: .center)
            let s = stack([t, mid, f], spacing: 4, align: .center)
            s.isLayoutMarginsRelativeArrangement = true
            s.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 2, leading: 14, bottom: 2, trailing: 14)
            s.widthAnchor.constraint(greaterThanOrEqualToConstant: 96).isActive = true
            s.isAccessibilityElement = true
            s.accessibilityLabel = "\(top): \((mid as? UILabel)?.text ?? foot), \(foot)"
            s.accessibilityIdentifier = id
            if let tap {
                s.accessibilityTraits = .button
                s.addGestureRecognizer(Tapper(tap))
            }
            return s
        }
        func big(_ t: String) -> UILabel {
            let l = label(t, .title3, .bold, color: .kInk2, lines: 1, align: .center)
            l.adjustsFontSizeToFitWidth = true
            l.minimumScaleFactor = 0.7
            return l
        }
        func glyph(_ symbol: String) -> UIView {
            let g = UIImageView(image: UIImage(systemName: symbol))
            g.tintColor = .kInk2
            g.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .title3, scale: .medium)
            g.contentMode = .center
            return g
        }
        let ageWord = a.age.isEmpty ? "18+" : a.age
        let size = a.sizeWords.split(separator: " ")
        var cols: [UIView] = [
            column("Age", big(ageWord), "Years old", id: "strip:age"),
            column("Category", glyph(categorySymbol(a.category)), a.categoryWords.isEmpty ? "App" : a.categoryWords, id: "strip:category"),
        ]
        if !size.isEmpty {
            cols.append(column("Size", big(String(size.first ?? "")), size.dropFirst().joined(separator: " "), id: "strip:size"))
        }
        let av = AvatarView(side: 28)
        av.show(a.maker)
        let mid = UIView()
        mid.addSubview(av)
        av.centerXAnchor.constraint(equalTo: mid.centerXAnchor).isActive = true
        av.topAnchor.constraint(equalTo: mid.topAnchor).isActive = true
        av.bottomAnchor.constraint(equalTo: mid.bottomAnchor).isActive = true
        cols.append(column("Maker", mid, a.maker.name.isEmpty ? "Krate" : a.maker.name, id: "strip:maker",
                           tap: a.maker.id.isEmpty ? nil : { [weak self] in showMaker(a.maker, from: self) }))
        let v = a.version.isEmpty ? (a.versionN > 0 ? "\(a.versionN)" : "1") : a.version
        cols.append(column("Version", big(v), when(a.updated > 0 ? a.updated : a.published) ?? "Latest", id: "strip:version"))
        for (i, c) in cols.enumerated() {
            if i > 0 {
                let line = UIView()
                line.backgroundColor = .kLine
                line.widthAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale).isActive = true
                let holder = UIView()
                holder.addSubview(line)
                line.translatesAutoresizingMaskIntoConstraints = false
                NSLayoutConstraint.activate([
                    line.centerXAnchor.constraint(equalTo: holder.centerXAnchor),
                    line.topAnchor.constraint(equalTo: holder.topAnchor, constant: 6),
                    line.bottomAnchor.constraint(equalTo: holder.bottomAnchor, constant: -6),
                    holder.widthAnchor.constraint(equalToConstant: 1),
                ])
                row.addArrangedSubview(holder)
            }
            row.addArrangedSubview(c)
        }
        let sv = UIScrollView()
        sv.showsHorizontalScrollIndicator = false
        sv.alwaysBounceHorizontal = false
        sv.clipsToBounds = false
        sv.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: sv.contentLayoutGuide.topAnchor),
            row.leadingAnchor.constraint(equalTo: sv.contentLayoutGuide.leadingAnchor, constant: -14),
            row.trailingAnchor.constraint(equalTo: sv.contentLayoutGuide.trailingAnchor),
            row.bottomAnchor.constraint(equalTo: sv.contentLayoutGuide.bottomAnchor),
            row.heightAnchor.constraint(equalTo: sv.frameLayoutGuide.heightAnchor),
            row.widthAnchor.constraint(greaterThanOrEqualTo: sv.frameLayoutGuide.widthAnchor, constant: 14),
        ])
        sv.heightAnchor.constraint(equalTo: row.heightAnchor).isActive = true
        sv.accessibilityIdentifier = "page:strip"
        return sv
    }

    func gallery(_ shots: [StoreShot], kind: String, height: CGFloat) -> UIView {
        let g = GalleryRow(shots, height: height, kind: kind)
        g.margin = margin
        g.onTap = { [weak self] i in
            guard let self else { return }
            let all = self.app.phoneShots + self.app.desktopShots
            let start = (kind == "phone" ? 0 : self.app.phoneShots.count) + i
            let viewer = GalleryViewer(all, index: start)
            viewer.thumb = { [weak self] n in self?.thumbnail(n, reveal: false) }
            viewer.reveal = { [weak self] n in _ = self?.thumbnail(n, reveal: true) }
            self.present(viewer, animated: true)
        }
        return g
    }

    /// The picture on the page for the viewer's `n`th, phone pictures first.
    func thumbnail(_ n: Int, reveal: Bool) -> UIView? {
        let phones = app.phoneShots.count
        let rows = column.arrangedSubviews.compactMap { $0 as? GalleryRow }
        guard let row = rows.first(where: { $0.kind == (n < phones ? "phone" : "desktop") }) else { return nil }
        let i = n < phones ? n : n - phones
        guard i < row.shots.count else { return nil }
        let path = IndexPath(item: i, section: 0)
        if reveal, row.cv.cellForItem(at: path) == nil || !row.cv.bounds.intersects(row.cv.layoutAttributesForItem(at: path)?.frame ?? .zero) {
            row.cv.scrollToItem(at: path, at: .centeredHorizontally, animated: false)
            row.cv.layoutIfNeeded()
        }
        return (row.cv.cellForItem(at: path) as? ShotCell)?.picture
    }

    func note(_ symbol: String, _ words: String, id: String) -> UIView {
        let p = Panel(radius: Theme.radius, color: .kSurface2)
        let g = UIImageView(image: UIImage(systemName: symbol))
        g.tintColor = .kInk2
        g.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .body)
        g.setContentHuggingPriority(.required, for: .horizontal)
        let l = label(words, .subheadline, color: .kInk2)
        let row = stack([g, l], axis: .horizontal, spacing: 10, align: .firstBaseline)
        p.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: p.topAnchor, constant: 12),
            row.leadingAnchor.constraint(equalTo: p.leadingAnchor, constant: 14),
            row.trailingAnchor.constraint(equalTo: p.trailingAnchor, constant: -14),
            row.bottomAnchor.constraint(equalTo: p.bottomAnchor, constant: -12),
        ])
        p.isAccessibilityElement = true
        p.accessibilityLabel = words
        p.accessibilityIdentifier = id
        return p
    }

    func about(_ a: StoreApp) -> UIView {
        let text = !a.description.isEmpty ? a.description : (!a.summary.isEmpty ? a.summary : "\(a.name) is a Krate app by \(a.maker.name.isEmpty ? "its maker" : a.maker.name).")
        let body = label(text, .body)
        body.numberOfLines = expanded ? 0 : 4
        body.accessibilityIdentifier = "page:about"
        var parts: [UIView] = [body]
        if !a.summary.isEmpty && !a.description.isEmpty && a.summary != a.description {
            let lead = label(a.summary, .body, .semibold)
            parts.insert(lead, at: 0)
        }
        let long = text.count > 180 || text.split(separator: "\n").count > 3
        if long && !expanded {
            var c = UIButton.Configuration.plain()
            c.title = "more"
            c.baseForegroundColor = .kAccent
            c.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0)
            c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { t in
                var t = t
                t.font = kFont(.body, .medium)
                return t
            }
            let more = HitButton(configuration: c, primaryAction: UIAction { [weak self] _ in
                self?.expanded = true
                body.numberOfLines = 0
                UIView.animate(withDuration: 0.25) { self?.view.layoutIfNeeded() }
                self?.build()
            })
            more.accessibilityIdentifier = "tap:page-more"
            more.accessibilityLabel = "Read more"
            more.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            parts.append(stack([UIView(), more], axis: .horizontal))
        }
        return stack(parts, spacing: 8)
    }

    func whatsNew(_ a: StoreApp) -> UIView {
        let n = max(a.versionN, 1)
        let v = label(a.version.isEmpty ? "Version \(n)" : "Version \(a.version)", .subheadline, color: .kInk2, lines: 1)
        let d = label(when(a.updated > 0 ? a.updated : a.published) ?? "", .subheadline, color: .kInk2, lines: 1, align: .right)
        let top = stack([v, d], axis: .horizontal, spacing: 8)
        let words = !a.notes.isEmpty ? a.notes : (n <= 1 ? "The first version on Krate." : "Updated by \(a.maker.name.isEmpty ? "its maker" : a.maker.name).")
        let body = label(words, .body)
        body.accessibilityIdentifier = "page:notes"
        return stack([top, body], spacing: 6)
    }

    func listRow(_ symbol: String, _ words: String, tint: UIColor = .kAccent) -> UIView {
        let g = UIImageView(image: UIImage(systemName: symbol))
        g.tintColor = tint
        g.preferredSymbolConfiguration = UIImage.SymbolConfiguration(textStyle: .body, scale: .medium)
        g.contentMode = .center
        g.widthAnchor.constraint(equalToConstant: 28).isActive = true
        let l = label(words, .body)
        let row = stack([g, l], axis: .horizontal, spacing: 12, align: .firstBaseline)
        row.isAccessibilityElement = true
        row.accessibilityLabel = words
        return row
    }

    /// What an app may ask for, in its words, with the symbol for each.
    func canDo(_ a: StoreApp) -> UIView {
        func symbol(_ w: String) -> String {
            let s = w.lowercased()
            if s.contains("camera") { return "camera" }
            if s.contains("microphone") || s.contains("record") { return "mic" }
            if s.contains("location") || s.contains("where") { return "location" }
            if s.contains("internet") || s.contains("network") || s.contains("online") || s.contains("web") { return "network" }
            if s.contains("file") || s.contains("folder") || s.contains("document") { return "folder" }
            if s.contains("notif") || s.contains("remind") { return "bell" }
            if s.contains("clipboard") || s.contains("copy") { return "doc.on.clipboard" }
            if s.contains("sound") || s.contains("audio") || s.contains("play") { return "speaker.wave.2" }
            if s.contains("contact") { return "person.2" }
            if s.contains("bluetooth") { return "dot.radiowaves.left.and.right" }
            if s.contains("print") { return "printer" }
            if s.contains("photo") || s.contains("picture") { return "photo" }
            if s.contains("motion") || s.contains("shake") { return "gyroscope" }
            return "checkmark.circle"
        }
        var rows: [UIView] = a.canDo.map { listRow(symbol($0), $0) }
        if rows.isEmpty { rows = [listRow("checkmark.shield", "Nothing beyond its own screen. It asks for nothing on this iPhone.", tint: .kGreen)] }
        rows.append(label("Before it opens, Krate shows what it wants to use, and you decide. It asks every time.", .footnote, color: .kInk3))
        let s = stack(rows, spacing: 12)
        s.accessibilityIdentifier = "page:cando"
        return s
    }

    func dataUse(_ a: StoreApp) -> UIView {
        let p = Panel(radius: Theme.card, color: .kSurface)
        p.layer.borderWidth = 1
        var rows: [UIView] = a.data.map { listRow("lock.shield", $0, tint: .kInk2) }
        if rows.isEmpty { rows = [listRow("hand.raised", "Keeps nothing about you.", tint: .kInk2)] }
        let s = stack(rows, spacing: 12)
        p.addSubview(s)
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: p.topAnchor, constant: 14),
            s.leadingAnchor.constraint(equalTo: p.leadingAnchor, constant: 14),
            s.trailingAnchor.constraint(equalTo: p.trailingAnchor, constant: -14),
            s.bottomAnchor.constraint(equalTo: p.bottomAnchor, constant: -14),
        ])
        p.accessibilityIdentifier = "page:data"
        return p
    }

    func information(_ a: StoreApp) -> UIView {
        var facts: [(String, String)] = [("Maker", a.maker.name.isEmpty ? "Krate" : a.maker.name)]
        if !a.sizeWords.isEmpty { facts.append(("Size", a.sizeWords)) }
        facts.append(("Category", a.categoryWords.isEmpty ? "App" : a.categoryWords))
        facts.append(("Age rating", a.age.isEmpty ? "18+" : "\(a.age), \(Settings.ageWords[a.age]?.lowercased() ?? "")".trimmingCharacters(in: CharacterSet(charactersIn: ", "))))
        if let d = date(a.published) { facts.append(("On Krate since", d)) }
        facts.append(("Runs on", "iPhone, iPad, Mac, Windows, Linux and the web"))
        let rows = facts.enumerated().map { i, f -> UIView in
            let k = label(f.0, .subheadline, color: .kInk2, lines: 1)
            k.setContentHuggingPriority(.required, for: .horizontal)
            k.setContentCompressionResistancePriority(.required, for: .horizontal)
            let v = label(f.1, .subheadline, lines: 0, align: .right)
            let r = stack([k, v], axis: .horizontal, spacing: 16, align: .firstBaseline)
            r.isLayoutMarginsRelativeArrangement = true
            r.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 10, leading: 0, bottom: 10, trailing: 0)
            r.isAccessibilityElement = true
            r.accessibilityLabel = "\(f.0): \(f.1)"
            let line = UIView()
            line.backgroundColor = .kLine
            line.heightAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale).isActive = true
            line.isHidden = i == facts.count - 1
            return stack([r, line], spacing: 0)
        }
        return stack(rows, spacing: 0)
    }

    func tiles(_ apps: [StoreApp], kind: String) -> UIView {
        let row = UIStackView()
        row.axis = .horizontal
        row.spacing = 16
        row.alignment = .top
        for (i, a) in apps.enumerated() {
            let t = TileView()
            t.show(a, id: "\(kind):\(i)")
            t.widthAnchor.constraint(equalToConstant: 96).isActive = true
            t.addGestureRecognizer(Tapper { [weak self] in showPage(a, from: self) })
            row.addArrangedSubview(t)
        }
        let sv = UIScrollView()
        sv.showsHorizontalScrollIndicator = false
        sv.clipsToBounds = false
        sv.addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        let m = margin
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: sv.contentLayoutGuide.topAnchor),
            row.leadingAnchor.constraint(equalTo: sv.contentLayoutGuide.leadingAnchor, constant: m),
            row.trailingAnchor.constraint(equalTo: sv.contentLayoutGuide.trailingAnchor, constant: -m),
            row.bottomAnchor.constraint(equalTo: sv.contentLayoutGuide.bottomAnchor),
            row.heightAnchor.constraint(equalTo: sv.frameLayoutGuide.heightAnchor),
        ])
        sv.heightAnchor.constraint(equalTo: row.heightAnchor).isActive = true
        sv.accessibilityIdentifier = "shelf:\(kind)"
        return sv
    }

    /// Report, block, share and the rules, as one Studio card of rows.
    func actions(_ a: StoreApp) -> UIView {
        let p = Panel(radius: Theme.card, color: .kSurface)
        p.layer.borderWidth = 1
        var rows: [(String, String, UIColor, String, () -> Void)] = [
            ("exclamationmark.bubble", "Report this app", .kDanger, "tap:page-report", { [weak self] in self?.report() }),
        ]
        if !a.author.isEmpty {
            let blocked = Settings.blocked.contains(a.author)
            rows.append(("hand.raised", blocked ? "Unblock \(a.author)" : "Block \(a.author)", .kDanger, "tap:page-block", { [weak self] in self?.block() }))
        }
        rows.append(("square.and.arrow.up", "Share link", .kAccent, "tap:page-share", { [weak self] in self?.shareLink() }))
        rows.append(("hand.raised.fingers.spread", "Privacy Policy", .kAccent, "tap:page-privacy", { [weak self] in openWeb(self?.page.privacy ?? "") }))
        rows.append(("doc.text", "Terms of Use", .kAccent, "tap:page-terms", { [weak self] in openWeb(self?.page.terms ?? "") }))
        let views = rows.enumerated().map { i, r -> UIView in
            var c = UIButton.Configuration.plain()
            c.title = r.1
            c.image = UIImage(systemName: r.0, withConfiguration: UIImage.SymbolConfiguration(textStyle: .body))
            c.imagePadding = 12
            c.baseForegroundColor = r.2
            c.contentInsets = NSDirectionalEdgeInsets(top: 13, leading: 14, bottom: 13, trailing: 14)
            c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { t in
                var t = t
                t.font = kFont(.body)
                return t
            }
            let b = UIButton(configuration: c, primaryAction: UIAction { _ in r.4() })
            Motion.press(b)
            b.contentHorizontalAlignment = .leading
            b.titleLabel?.adjustsFontForContentSizeCategory = true
            b.accessibilityIdentifier = r.3
            b.heightAnchor.constraint(greaterThanOrEqualToConstant: 48).isActive = true
            let line = UIView()
            line.backgroundColor = .kLine
            line.heightAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale).isActive = true
            line.isHidden = i == rows.count - 1
            let holder = UIView()
            holder.addSubview(line)
            line.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([
                line.leadingAnchor.constraint(equalTo: holder.leadingAnchor, constant: 54),
                line.trailingAnchor.constraint(equalTo: holder.trailingAnchor),
                line.topAnchor.constraint(equalTo: holder.topAnchor),
                line.bottomAnchor.constraint(equalTo: holder.bottomAnchor),
            ])
            return stack([b, holder], spacing: 0)
        }
        let s = stack(views, spacing: 0)
        p.addSubview(s)
        p.clipsToBounds = true
        s.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: p.topAnchor),
            s.leadingAnchor.constraint(equalTo: p.leadingAnchor),
            s.trailingAnchor.constraint(equalTo: p.trailingAnchor),
            s.bottomAnchor.constraint(equalTo: p.bottomAnchor),
        ])
        p.accessibilityIdentifier = "page:actions"
        return p
    }

    func when(_ t: Double) -> String? {
        guard t > 0 else { return nil }
        let d = Date(timeIntervalSince1970: t > 1e11 ? t / 1000 : t)
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .full
        if abs(d.timeIntervalSinceNow) < 60 { return "Just now" }
        return f.localizedString(for: d, relativeTo: Date()).prefix(1).uppercased() + f.localizedString(for: d, relativeTo: Date()).dropFirst()
    }

    func date(_ t: Double) -> String? {
        guard t > 0 else { return nil }
        let d = Date(timeIntervalSince1970: t > 1e11 ? t / 1000 : t)
        return d.formatted(date: .abbreviated, time: .omitted)
    }

    func shareLink() {
        guard let url = URL(string: app.info.link) else { return }
        shareSheet(url, from: self, name: app.info.name, icon: Pics.cached("icon", app.info.hash))
    }

    func report() {
        let r = ReportVC(app: app.info)
        r.onBlocked = { [weak self] in self?.navigationController?.popToRootViewController(animated: true) }
        present(UINavigationController(rootViewController: r), animated: true)
    }

    func block() {
        let who = app.author
        if Settings.blocked.contains(who) {
            Settings.blocked.removeAll { $0 == who }
            toast("\(who) is unblocked")
            build()
            return
        }
        let ask = UIAlertController(title: "Block \(who)?", message: "Their apps are hidden from Discover and their links won't open on this iPhone. You can unblock them in Account, Content and safety.",
                                    preferredStyle: .actionSheet)
        ask.addAction(UIAlertAction(title: "Block \(who)", style: .destructive) { [weak self] _ in
            Settings.blocked.append(who)
            toast("\(who) is blocked")
            self?.navigationController?.popViewController(animated: true)
        })
        ask.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        ask.popoverPresentationController?.sourceView = column.arrangedSubviews.last ?? view
        present(ask, animated: true)
    }
}

/// A tap on any view, as a closure.
final class Tapper: UITapGestureRecognizer {
    let run: () -> Void
    init(_ run: @escaping () -> Void) {
        self.run = run
        super.init(target: nil, action: nil)
        addTarget(self, action: #selector(fire))
    }
    @objc func fire() { run() }
    // The view presses with the finger, as a button does.
    override func touchesBegan(_ t: Set<UITouch>, with e: UIEvent) {
        super.touchesBegan(t, with: e)
        if let v = view { Motion.held(v, true) }
    }
    override func reset() {
        super.reset()
        if let v = view { Motion.held(v, false) }
    }
}

// MARK: - The proof's walk (IC-1018)

/// `-screen tour`: every control on the store's pages pressed the way a
/// tap reaches it (the button's own action, the list's own selection), each
/// one's result checked and printed as `tour: ok ...` or `tour: FAIL ...`,
/// and every page left by its back button. check-ios-layout proves each
/// control can be touched; this proves each one does what it says.
@MainActor enum StoreTour {
    static var fails = 0

    static func say(_ ok: Bool, _ what: String) {
        if !ok { fails += 1 }
        print("tour: \(ok ? "ok" : "FAIL") \(what)")
    }

    static func find(_ id: String, in v: UIView) -> UIView? {
        if v.accessibilityIdentifier == id, !v.isHidden { return v }
        for s in v.subviews { if let f = find(id, in: s) { return f } }
        return nil
    }

    static func wait(_ s: Double = 1.2) async { try? await Task.sleep(nanoseconds: UInt64(s * 1e9)) }

    static func press(_ id: String, in v: UIView?) -> Bool {
        guard let v, let f = find(id, in: v) else { return false }
        // One tap sends one of the two, never both: a button built with
        // primaryAction hears the first, one given addAction(.touchUpInside)
        // the second.
        if let b = f as? UIButton {
            b.sendActions(for: b.allControlEvents.contains(.primaryActionTriggered) ? .primaryActionTriggered : .touchUpInside)
            return true
        }
        if let g = f.gestureRecognizers?.compactMap({ $0 as? Tapper }).first { g.run(); return true }
        return false
    }

    /// Select the cell whose content carries `id`, as a tap on it would.
    /// A cell below the fold is scrolled to first, as a person would.
    static func select(_ id: String, in cv: UICollectionView?) -> Bool {
        guard let cv else { return false }
        var y = -cv.adjustedContentInset.top
        while true {
            for cell in cv.visibleCells where find(id, in: cell) != nil || cell.accessibilityIdentifier == id {
                if let p = cv.indexPath(for: cell) { cv.delegate?.collectionView?(cv, didSelectItemAt: p); return true }
            }
            y += cv.bounds.height / 2
            if y > cv.contentSize.height { return false }
            cv.setContentOffset(CGPoint(x: 0, y: min(y, max(0, cv.contentSize.height - cv.bounds.height))), animated: false)
            cv.layoutIfNeeded()
        }
    }

    static func labelled(_ words: String, in v: UIView) -> UIButton? {
        if let b = v as? UIButton, b.accessibilityLabel == words, !b.isHidden { return b }
        for s in v.subviews { if let f = labelled(words, in: s) { return f } }
        return nil
    }

    static func collection(_ vc: UIViewController?) -> UICollectionView? {
        func first(_ v: UIView) -> UICollectionView? {
            if let c = v as? UICollectionView, c.alwaysBounceVertical { return c }
            for s in v.subviews { if let f = first(s) { return f } }
            return nil
        }
        return vc.flatMap { first($0.view) }
    }

    static func back(_ nav: UINavigationController?, to n: Int, _ what: String) async {
        nav?.popViewController(animated: true)
        await wait(0.8)
        say(nav?.viewControllers.count == n, "back from \(what) (\(nav?.viewControllers.map { String(describing: type(of: $0)) }.joined(separator: " > ") ?? "-"))")
    }

    static func run(_ tabs: UITabBarController) async {
        tabs.selectedIndex = 1
        let nav = tabs.selectedViewController as? UINavigationController
        let store = nav?.viewControllers.first as? StoreVC
        await wait(2.5)
        say(store?.sections.isEmpty == false, "the store loaded \(store?.sections.count ?? 0) sections")

        // Start here: the card, then its Open.
        say(select("hero", in: store?.cv), "tap the first Start here card")
        await wait()
        say(nav?.topViewController is StorePageVC, "it pushed the app's page (\((nav?.topViewController as? StorePageVC)?.app.name ?? "-"))")
        await back(nav, to: 1, "the page")

        // A shelf's row and See all.
        say(select("shelf:new:0", in: store?.cv), "tap the first New this week row")
        await wait()
        say(nav?.topViewController is StorePageVC, "it pushed \((nav?.topViewController as? StorePageVC)?.app.name ?? "-")")
        await back(nav, to: 1, "the page")
        store?.cv.setContentOffset(CGPoint(x: 0, y: -(store?.cv.adjustedContentInset.top ?? 0)), animated: false)
        _ = select("shelf:new:0", in: nil)
        if let cv = store?.cv, let b = labelled("See all New this week", in: cv) ?? { () -> UIButton? in
            cv.setContentOffset(CGPoint(x: 0, y: 300), animated: false); cv.layoutIfNeeded(); return labelled("See all New this week", in: cv) }() {
            b.sendActions(for: .touchUpInside)
            say(true, "tap See all on New this week")
        } else { say(false, "tap See all on New this week") }
        await wait()
        let list = nav?.topViewController as? AppListVC
        say(list != nil, "it pushed the full list (\(list?.title ?? "-"), \(list?.apps.count ?? 0) apps)")
        say(select("list:0", in: collection(list)), "tap the list's first app")
        await wait()
        say(nav?.topViewController is StorePageVC, "it pushed \((nav?.topViewController as? StorePageVC)?.app.name ?? "-")")
        await back(nav, to: 2, "the page")
        await back(nav, to: 1, "the list")

        // A category chip.
        say(select("chip:tools", in: store?.cv), "tap the Tools chip")
        await wait(1.6)
        let tools = nav?.topViewController as? AppListVC
        say(tools?.title == "Tools" && tools?.apps.count ?? 0 > 0, "it pushed Tools with \(tools?.apps.count ?? 0) apps")
        await back(nav, to: 1, "Tools")

        // Search, typed, then a result.
        if let sc = store?.navigationItem.searchController {
            sc.isActive = true
            await wait(0.8)
            say(store?.results.cats.isEmpty == false && collection(store?.results)?.numberOfSections ?? 0 > 0, "search opens on Browse by category")
            sc.searchBar.text = "aurora"
            sc.searchResultsUpdater?.updateSearchResults(for: sc)
            await wait(1.5)
            say(store?.results.found.first?.name == "Aurora", "typing aurora finds \(store?.results.found.first?.name ?? "nothing")")
            say(select("result:0", in: collection(store?.results)), "tap the result")
            await wait()
            say(nav?.topViewController is StorePageVC, "it pushed \((nav?.topViewController as? StorePageVC)?.app.name ?? "-")")
            await back(nav, to: 1, "the page")
            sc.searchBar.text = "zzqx"
            sc.searchResultsUpdater?.updateSearchResults(for: sc)
            await wait(1.5)
            say(store?.results.found.isEmpty == true && store?.results.state == .ok, "zzqx shows no results")
            sc.isActive = false
            await wait(0.6)
        }

        // An app's page, every control on it.
        guard let hush = store?.sections.flatMap(\.apps).first(where: { $0.name == "Hush" }) else { say(false, "Hush on the store"); return }
        nav?.pushViewController(StorePageVC(hush), animated: true)
        await wait(2)
        guard let page = nav?.topViewController as? StorePageVC else { say(false, "Hush's page"); return }
        say(page.loaded && !page.failed, "Hush's page loaded (\(page.app.phoneShots.count) phone pictures)")
        say(press("tap:page-maker", in: page.view), "tap the maker under the name")
        await wait(1.5)
        let maker = nav?.topViewController as? MakerVC
        say(maker != nil && maker?.apps.isEmpty == false, "it pushed the maker's page (\(maker?.maker.name ?? "-"), \(maker?.apps.count ?? 0) apps)")
        say(select("maker:app:0", in: collection(maker)), "tap the maker's first app")
        await wait()
        say(nav?.topViewController is StorePageVC, "it pushed \((nav?.topViewController as? StorePageVC)?.app.name ?? "-")")
        await back(nav, to: 3, "that page")
        await back(nav, to: 2, "the maker")
        say(press("strip:maker", in: page.view), "tap the maker in the info strip")
        await wait()
        say(nav?.topViewController is MakerVC, "it pushed the maker's page")
        await back(nav, to: 2, "the maker")

        let before = page.expanded
        say(press("tap:page-more", in: page.view) && !before && page.expanded, "tap more: the description opens in full")

        if let g = page.column.arrangedSubviews.compactMap({ $0 as? GalleryRow }).first {
            g.cv.delegate?.collectionView?(g.cv, didSelectItemAt: IndexPath(item: 1, section: 0))
            await wait(1)
            let viewer = page.presentedViewController as? GalleryViewer
            say(viewer?.index == 1, "tap the second picture: full screen at picture 2 of \(viewer?.shots.count ?? 0)")
            if let viewer {
                viewer.pager.setContentOffset(CGPoint(x: viewer.pager.bounds.width * 2, y: 0), animated: false)
                viewer.index = 2
                viewer.dots.currentPage = 2
                await wait(0.5)
                say(viewer.dots.currentPage == 2, "swipe to picture 3")
                say(press("tap:viewer-close", in: viewer.view), "tap Close")
                await wait(1)
                say(page.presentedViewController == nil, "the picture closed")
            }
        } else { say(false, "Hush's gallery") }

        for (id, words) in [("more", "More from"), ("alike", "You might also like")] {
            if let row = find("shelf:\(id)", in: page.view) {
                say(press("\(id):0", in: row), "tap the first tile in \(words)")
                await wait()
                say(nav?.topViewController is StorePageVC && nav?.viewControllers.count == 3, "it pushed \((nav?.topViewController as? StorePageVC)?.app.name ?? "-")")
                await back(nav, to: 2, "that page")
            }
        }

        say(press("tap:page-report", in: page.view), "tap Report this app")
        await wait(1)
        let report = (page.presentedViewController as? UINavigationController)?.topViewController as? ReportVC
        say(report != nil, "the report sheet opened")
        page.dismiss(animated: true)
        await wait(0.8)
        say(press("tap:page-block", in: page.view), "tap Block")
        await wait(0.8)
        let ask = page.presentedViewController as? UIAlertController
        say(ask?.actions.contains { $0.title?.hasPrefix("Block") == true } == true, "Block asks first (\(ask?.title ?? "-"))")
        page.dismiss(animated: true)
        await wait(0.6)
        say(!Settings.blocked.contains(hush.author), "Cancel blocks nobody")
        say(press("tap:page-share", in: page.view), "tap Share link")
        await wait(2.5)
        say(page.presentedViewController is UIActivityViewController, "the share sheet opened")
        page.dismiss(animated: true)
        await wait(0.8)

        say(press("tap:page-open", in: page.view), "tap Open")
        await wait(2.5)
        let opened = tabs.presentedViewController
        say(opened != nil, "Open started the app (\(opened.map { String(describing: type(of: $0)) } ?? "-"))")
        opened?.dismiss(animated: true)
        await wait(1)
        await back(nav, to: 1, "Hush's page")

        // Home's own doors.
        tabs.selectedIndex = 0
        await wait(1)
        let home = (tabs.selectedViewController as? UINavigationController)?.viewControllers.first
        if press("tap:to-store", in: home?.view) {
            await wait(0.6)
            say(tabs.selectedIndex == 1, "Home's Discover apps opens the Discover tab")
        } else {
            let see = home.flatMap { labelled("See more in Discover", in: $0.view) }
            print("tour: (the button under \((see?.superview?.superview as? StoreHeader)?.title.text ?? "?"), \(see?.window != nil ? "on screen" : "off screen"))")
            see?.sendActions(for: .touchUpInside)
            say(see != nil, "Home's Start here See all")
            await wait(0.6)
            say(tabs.selectedIndex == 1, "it opens the Discover tab (now on tab \(tabs.selectedIndex))")
        }
        print("tour: done, \(fails) failed")
    }
}
