// The first run: Krate Studio's welcome card, on the phone.
//
// Studio's welcome (studio/ui/redesign.js, the kr-ob card; redesign.css,
// .kr-ob*, .kr-pv*, .kr-ts*, .kr-dots) is the design. The same card over
// the blurred Home, the same close X, mark, two-line headline and one line,
// the same preview window playing four scenes on a loop with the dots
// following, and the same footer: Skip, the dots, "Take the tour". The
// words are the phone's: what a Player does is open apps people send.
// "Take the tour" walks the real app with Studio's tour (ObTour, at the
// end of this file), and Account's "Show the tour again" brings it back.
//
// Every number below is Studio's: its sizes at 560 px and under, its
// --ease (cubic-bezier(.22, 1, .36, 1)) and --spring (.34, 1.56, .64, 1),
// its delays. Where a phone needs more (a 44 point tap target), it says so.
//
// Native throughout: UIKit views and Core Animation, the system font,
// Dynamic Type for the words, Studio's dark tokens in dark mode, VoiceOver
// labels, and Reduce Motion showing each scene's last frame without moving.

import UIKit

// MARK: - Studio's tokens (redesign.css, :root and body.light)

extension UIColor {
    static let obCard = pair(.white, UIColor(hex: 0x141417))
    static let obSurface = pair(.white, UIColor(hex: 0x18181b))
    static let obSurface2 = pair(UIColor(hex: 0xf5f5f7), UIColor(hex: 0x1f1f23))
    static let obSurface3 = pair(UIColor(hex: 0xececf0), UIColor(hex: 0x2a2a2f))
    static let obInk = pair(UIColor(hex: 0x1c1c1e), UIColor(hex: 0xf4f4f5))
    static let obInk2 = pair(UIColor(hex: 0x52525b), UIColor(hex: 0xa1a1aa))
    static let obInk3 = pair(UIColor(hex: 0x8e8e96), UIColor(hex: 0x7c7c85))
    static let obHair = pair(UIColor(hex: 0x18181b, alpha: 0.07), UIColor(white: 1, alpha: 0.08))
    static let obLineStrong = pair(UIColor(hex: 0xe2e2e6), UIColor(hex: 0x2c2c31))
    static let obAccent = pair(UIColor(hex: 0x3d6df0), UIColor(hex: 0x6f94ff))
    static let obViolet = pair(UIColor(hex: 0x7c5ce8), UIColor(hex: 0xa38dff))
    static let obPink = pair(UIColor(hex: 0xd6578f), UIColor(hex: 0xee7cad))
    /// --bg: the dark pill's words.
    static let obBg = pair(UIColor(hex: 0xfbfbfd), UIColor(hex: 0x0b0b0d))
    /// --g1..--g3: a layer before it is made.
    static let obG1 = pair(UIColor(hex: 0xececef), UIColor(hex: 0x2a2a2f))
    static let obG2 = pair(UIColor(hex: 0xdfdfe4), UIColor(hex: 0x232327))
    static let obG3 = pair(UIColor(hex: 0xd2d2d9), UIColor(hex: 0x1d1d21))
    static let obGreen = UIColor(hex: 0x22c55e)
}

/// When the process started its first run, for the console's timings.
@MainActor let obBorn = CACurrentMediaTime()

@MainActor enum Ob {
    static var ease: UICubicTimingParameters { Motion.ease }
    static var spring: UICubicTimingParameters { Motion.spring }
    static let caEase = CAMediaTimingFunction(controlPoints: 0.22, 1, 0.36, 1)
    /// A fixed-size face for the drawn preview (a picture, like Studio's).
    static func font(_ size: CGFloat, _ weight: UIFont.Weight = .regular) -> UIFont { .systemFont(ofSize: size, weight: weight) }
    static func text(_ s: String, _ size: CGFloat, _ weight: UIFont.Weight = .regular, _ color: UIColor, lines: Int = 1) -> UILabel {
        let l = UILabel()
        l.text = s
        l.font = font(size, weight)
        l.textColor = color
        l.numberOfLines = lines
        return l
    }
    /// A label sized to its own text, placed at (x, y).
    @discardableResult static func place(_ l: UILabel, x: CGFloat, y: CGFloat, maxW: CGFloat = 1000) -> CGRect {
        let s = l.sizeThatFits(CGSize(width: maxW, height: 1000))
        l.frame = CGRect(x: x, y: y, width: ceil(min(s.width, maxW)), height: ceil(s.height))
        return l.frame
    }
    /// The doc icon Studio's link card shows (krate-doc.png, 81 x 120): the
    /// Player's document icon without the square's margin around it.
    static let docPage: UIImage = {
        guard let cg = docIcon.cgImage else { return docIcon }
        let k = CGFloat(cg.width) / 1024
        let r = CGRect(x: 232 * k, y: 96 * k, width: 562 * k, height: 834 * k).integral
        guard let cut = cg.cropping(to: r) else { return docIcon }
        return UIImage(cgImage: cut, scale: docIcon.scale, orientation: .up)
    }()
    static func doc(height: CGFloat) -> UIImageView {
        let v = UIImageView(image: docPage)
        v.contentMode = .scaleAspectFit
        v.bounds = CGRect(x: 0, y: 0, width: height * 81 / 120, height: height)
        return v
    }
}

/// A shape with its own corner radii (Studio's chat bubbles: 12 12 4 12).
final class ObBubble: UIView {
    var radii: (tl: CGFloat, tr: CGFloat, br: CGFloat, bl: CGFloat) = (12, 12, 12, 12) { didSet { setNeedsLayout() } }
    var fill: UIColor = .obSurface3 { didSet { setNeedsLayout() } }
    var stroke: UIColor?
    let shape = CAShapeLayer()
    override init(frame: CGRect) {
        super.init(frame: frame)
        layer.insertSublayer(shape, at: 0)
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: ObBubble, _: UITraitCollection) in self.setNeedsLayout() }
    }
    required init?(coder: NSCoder) { nil }
    override func layoutSubviews() {
        super.layoutSubviews()
        let r = bounds, (tl, tr, br, bl) = radii
        let p = UIBezierPath()
        p.move(to: CGPoint(x: r.minX + tl, y: r.minY))
        p.addLine(to: CGPoint(x: r.maxX - tr, y: r.minY))
        p.addArc(withCenter: CGPoint(x: r.maxX - tr, y: r.minY + tr), radius: tr, startAngle: -.pi / 2, endAngle: 0, clockwise: true)
        p.addLine(to: CGPoint(x: r.maxX, y: r.maxY - br))
        p.addArc(withCenter: CGPoint(x: r.maxX - br, y: r.maxY - br), radius: br, startAngle: 0, endAngle: .pi / 2, clockwise: true)
        p.addLine(to: CGPoint(x: r.minX + bl, y: r.maxY))
        p.addArc(withCenter: CGPoint(x: r.minX + bl, y: r.maxY - bl), radius: bl, startAngle: .pi / 2, endAngle: .pi, clockwise: true)
        p.addLine(to: CGPoint(x: r.minX, y: r.minY + tl))
        p.addArc(withCenter: CGPoint(x: r.minX + tl, y: r.minY + tl), radius: tl, startAngle: .pi, endAngle: 1.5 * .pi, clockwise: true)
        p.close()
        shape.path = p.cgPath
        shape.fillColor = fill.resolvedColor(with: traitCollection).cgColor
        shape.strokeColor = stroke?.resolvedColor(with: traitCollection).cgColor
        shape.lineWidth = stroke == nil ? 0 : 1
    }
}

// MARK: - The scenes' clock

/// One run of the preview: every timer and animator it started, so leaving
/// a scene (or the card) stops them all, as Studio's pvRun counter does.
@MainActor final class ObClock {
    var gen = 0
    var animators: [UIViewPropertyAnimator] = []
    func stop() {
        gen += 1
        for a in animators where a.state == .active { a.stopAnimation(true) }
        animators.removeAll()
    }
    /// `f` after `t` seconds, unless the run moved on meanwhile.
    func at(_ t: TimeInterval, _ f: @escaping () -> Void) {
        let g = gen
        DispatchQueue.main.asyncAfter(deadline: .now() + t) { [weak self] in
            guard let self, self.gen == g else { return }
            f()
        }
    }
    /// A UIView animation on Studio's curves, tracked.
    func run(_ seconds: TimeInterval, _ timing: UITimingCurveProvider, delay: TimeInterval = 0, _ change: @escaping () -> Void) {
        if Motion.off { change(); return }
        let a = UIViewPropertyAnimator(duration: seconds, timingParameters: timing)
        a.addAnimations(change)
        animators.removeAll { $0.state != .active }
        animators.append(a)
        a.startAnimation(afterDelay: delay)
    }
    /// Studio's .kr-pv-s1..s3 arrival: 6 points up and in, 0.35 s.
    func arrive(_ v: UIView, delay: TimeInterval, seconds: TimeInterval = 0.35, dy: CGFloat = 6) {
        v.alpha = 0
        v.transform = CGAffineTransform(translationX: 0, y: dy)
        run(seconds, Ob.ease, delay: delay) { v.alpha = 1; v.transform = .identity }
    }
}

/// One scene of the preview, drawn in the phone's screen at scale `u`.
@MainActor class ObScene: UIView {
    var u: CGFloat = 1
    /// How long the scene plays before the next (Studio's sleeps).
    var seconds: TimeInterval { 3 }
    var said: String { "" }
    func lay(_ size: CGSize) {}
    /// The scene's first frame.
    func reset() {}
    /// The scene's last frame (Reduce Motion shows only this).
    func last() {}
    func play(_ c: ObClock) {}
    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
    }
    required init?(coder: NSCoder) { nil }
}

// MARK: - Scene 1: Discover, and a finger opens Query

/// One of the index's own apps for the preview: its icon once the Player
/// has fetched it, else its colours and symbol drawn the same way.
@MainActor enum ObApps {
    static let query = "d2cffc3c7ebb7efe9ecc4eac8fda823def57562d90a35c11e42e9943b8145d60"
    static let trace = "d99a25f9690bcd8f66d5cfd2337d889f9cef9f684a46c121f77d519c6626d912"
    static let aurora = "8091a2066ac2d9d5741f33eccf4bffc9f92fc9cc57cecf76691e3435fffefb3e"
    static func icon(_ hash: String) -> UIImage {
        if let own = Pics.cached("icon", hash) { return own }
        let (bg, sym, fg): (UInt32, String, UIColor) = switch hash {
        case query: (0x1f4fd1, "cylinder.split.1x2.fill", .white)
        case trace: (0x111a33, "chart.bar.fill", UIColor(hex: 0x6f94ff))
        default: (0x0c1a2c, "water.waves", UIColor(hex: 0x5eead4))
        }
        let side: CGFloat = 60
        return UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { _ in
            let r = CGRect(x: 0, y: 0, width: side, height: side)
            UIColor(hex: bg).setFill()
            UIBezierPath(roundedRect: r, cornerRadius: side * 0.225).fill()
            let g = UIImage(systemName: sym, withConfiguration: UIImage.SymbolConfiguration(pointSize: 26, weight: .semibold))?.withTintColor(fg, renderingMode: .alwaysOriginal)
            if let g { g.draw(in: CGRect(x: (side - g.size.width) / 2, y: (side - g.size.height) / 2, width: g.size.width, height: g.size.height)) }
        }
    }
    static func view(_ hash: String) -> UIImageView {
        let v = UIImageView(image: icon(hash))
        v.contentMode = .scaleAspectFill
        v.clipsToBounds = true
        return v
    }
}

/// Discover in the preview: three of the index's real apps, and a finger
/// pressing Query's Open.
final class ObChatScene: ObScene {
    let head = Ob.text("Discover", 13, .bold, .obInk)
    let search = UIView(), searchWords = Ob.text("Apps, makers and categories", 7, .regular, .obInk3)
    var rows: [(UIView, UIImageView, UILabel, UILabel, UIView, UILabel)] = []
    let ripple = UIView()
    override var seconds: TimeInterval { 3 }
    override var said: String { "Discover shows mini apps and games made with Krate. A finger opens Query, a SQL client" }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .obSurface
        search.backgroundColor = .obSurface3
        search.addSubview(searchWords)
        for v in [head, search] as [UIView] { addSubview(v) }
        for (hash, name, what) in [(ObApps.query, "Query", "A SQL client for a local database"),
                                   (ObApps.trace, "Trace", "Logs with latency readouts"),
                                   (ObApps.aurora, "Aurora", "Northern lights, with the live Kp")] {
            let row = UIView(), icon = ObApps.view(hash), pill = UIView()
            let n = Ob.text(name, 9.5, .semibold, .obInk), w = Ob.text(what, 7, .regular, .obInk3)
            let o = Ob.text("Open", 7.5, .semibold, .obAccent)
            pill.backgroundColor = .obSurface3
            pill.addSubview(o)
            for v in [icon, n, w, pill] as [UIView] { row.addSubview(v) }
            addSubview(row)
            rows.append((row, icon, n, w, pill, o))
        }
        ripple.backgroundColor = UIColor.obAccent.withAlphaComponent(0.22)
        addSubview(ripple)
    }
    required init?(coder: NSCoder) { nil }

    override func lay(_ size: CGSize) {
        let s = size.width, px = 10 * u
        head.font = Ob.font(13 * u, .bold)
        Ob.place(head, x: px, y: 24 * u)
        search.frame = CGRect(x: px, y: head.frame.maxY + 5 * u, width: s - 2 * px, height: 16 * u)
        search.layer.cornerRadius = 8 * u
        searchWords.font = Ob.font(7 * u)
        let sf = Ob.place(searchWords, x: 7 * u, y: 0)
        searchWords.frame.origin.y = (search.bounds.height - sf.height) / 2
        var y = search.frame.maxY + 9 * u
        for (row, icon, n, w, pill, o) in rows {
            row.frame = CGRect(x: px, y: y, width: s - 2 * px, height: 26 * u)
            let d = 22 * u
            icon.frame = CGRect(x: 0, y: (row.bounds.height - d) / 2, width: d, height: d)
            icon.layer.cornerRadius = d * 0.225
            pill.bounds = CGRect(x: 0, y: 0, width: 30 * u, height: 14 * u)
            pill.frame.origin = CGPoint(x: row.bounds.width - pill.bounds.width, y: (row.bounds.height - pill.bounds.height) / 2)
            pill.layer.cornerRadius = 7 * u
            o.font = Ob.font(7.5 * u, .semibold)
            let of = Ob.place(o, x: 0, y: 0)
            o.frame.origin = CGPoint(x: (pill.bounds.width - of.width) / 2, y: (pill.bounds.height - of.height) / 2)
            let tx = icon.frame.maxX + 6 * u, tw = pill.frame.minX - tx - 4 * u
            n.font = Ob.font(9.5 * u, .semibold)
            w.font = Ob.font(7 * u)
            let nf = Ob.place(n, x: tx, y: 0, maxW: tw)
            let wf = Ob.place(w, x: tx, y: 0, maxW: tw)
            n.frame.origin.y = (row.bounds.height - nf.height - wf.height - 1 * u) / 2
            w.frame.origin.y = n.frame.maxY + 1 * u
            y = row.frame.maxY + 6 * u
        }
        let r = 30 * u
        ripple.bounds = CGRect(x: 0, y: 0, width: r, height: r)
        ripple.layer.cornerRadius = r / 2
        if let (row, _, _, _, pill, _) = rows.first {
            ripple.center = CGPoint(x: row.frame.minX + pill.frame.midX, y: row.frame.minY + pill.frame.midY)
        }
    }

    override func reset() {
        for (row, _, _, _, pill, _) in rows {
            row.alpha = 0
            row.transform = CGAffineTransform(translationX: 0, y: 6)
            pill.transform = .identity
        }
        ripple.alpha = 0
        ripple.transform = CGAffineTransform(scaleX: 0.4, y: 0.4)
    }
    override func last() {
        for (row, _, _, _, _, _) in rows { row.alpha = 1; row.transform = .identity }
        ripple.alpha = 0
    }
    override func play(_ c: ObClock) {
        for (n, (row, _, _, _, _, _)) in rows.enumerated() { c.arrive(row, delay: 0.25 + 0.12 * Double(n)) }
        // The finger: a ring grows on Query's Open, the pill presses in, the ring lifts.
        guard let pill = rows.first?.4 else { return }
        c.run(0.4, Ob.ease, delay: 1.7) { [self] in ripple.alpha = 1; ripple.transform = .identity }
        c.run(0.15, Ob.ease, delay: 1.95) { pill.transform = CGAffineTransform(scaleX: 0.92, y: 0.92) }
        c.run(0.2, Ob.ease, delay: 2.15) { pill.transform = .identity }
        c.run(0.35, Ob.ease, delay: 2.2) { [self] in ripple.alpha = 0; ripple.transform = CGAffineTransform(scaleX: 1.3, y: 1.3) }
    }
}

// MARK: - Scene 2: Krate's three layers, made one after another

/// Studio's mark in the preview (.kr-pv-th svg, viewBox 14 30 132 126):
/// three slabs, each one filling from grey to Krate's blue (krPvT, krPvL,
/// krPvR: 2.4 s, filled by 30 %, on --ease), the bottom one first and each
/// 0.55 s after the last.
final class ObLayers: UIView {
    var faces: [[CAShapeLayer]] = []
    override init(frame: CGRect) {
        super.init(frame: frame)
        for _ in 0..<3 {
            let set = (0..<3).map { _ in CAShapeLayer() }
            set.forEach { layer.addSublayer($0) }
            faces.append(set)
        }
    }
    required init?(coder: NSCoder) { nil }
    override func layoutSubviews() {
        super.layoutSubviews()
        let k = bounds.width / 132
        func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: (x - 14) * k, y: (y - 30) * k) }
        for (i, y) in [CGFloat(104), 84, 64].enumerated() {
            let l = UIBezierPath(), r = UIBezierPath(), t = UIBezierPath()
            l.move(to: p(28, y)); l.addLine(to: p(80, y + 26)); l.addLine(to: p(80, y + 41)); l.addLine(to: p(28, y + 15)); l.close()
            r.move(to: p(80, y + 26)); r.addLine(to: p(132, y)); r.addLine(to: p(132, y + 15)); r.addLine(to: p(80, y + 41)); r.close()
            t.move(to: p(28, y)); t.addLine(to: p(80, y - 26)); t.addLine(to: p(132, y)); t.addLine(to: p(80, y + 26)); t.close()
            // faces: top, left, right
            faces[i][0].path = t.cgPath
            faces[i][1].path = l.cgPath
            faces[i][2].path = r.cgPath
        }
    }
    var greys: [UIColor] { [.obG1, .obG2, .obG3] }
    let blues = [UIColor(hex: 0x3b8cff), UIColor(hex: 0x1b6de8), UIColor(hex: 0x0f56c9)]
    func set(made: Bool) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for set in faces {
            for (f, (g, b)) in zip(set, zip(greys, blues)) {
                f.removeAllAnimations()
                f.fillColor = (made ? b : g.resolvedColor(with: traitCollection)).cgColor
            }
        }
        CATransaction.commit()
    }
    func make() {
        set(made: false)
        let now = CACurrentMediaTime()
        for (n, set) in faces.enumerated() {
            for (f, (g, b)) in zip(set, zip(greys, blues)) {
                let a = CAKeyframeAnimation(keyPath: "fillColor")
                a.values = [g.resolvedColor(with: traitCollection).cgColor, b.cgColor, b.cgColor]
                a.keyTimes = [0, 0.3, 1]
                a.timingFunctions = [Ob.caEase, Ob.caEase]
                a.duration = 2.4
                a.beginTime = now + Double(n) * 0.55
                a.fillMode = .both
                a.isRemovedOnCompletion = false
                f.add(a, forKey: "krPv")
            }
        }
    }
}

final class ObOpenScene: ObScene {
    let glow = UIView(), pink = CAGradientLayer(), blue = CAGradientLayer(), fade = CAGradientLayer()
    let layers = ObLayers()
    let name = Ob.text("Query", 11.5, .medium, .obInk), sub = Ob.text("Opening", 9.5, .regular, .obInk3)
    override var seconds: TimeInterval { 2.6 }
    override var said: String { "Krate opens Query, its three layers stacking one after another" }
    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .obSurface
        for g in [pink, blue] {
            g.type = .radial
            g.locations = [0, 0.7]
            glow.layer.addSublayer(g)
        }
        fade.colors = [UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
        fade.locations = [0, 0.6, 1]
        glow.layer.mask = fade
        for v in [glow, layers, name, sub] { addSubview(v) }
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: ObOpenScene, _: UITraitCollection) in self.recolor() }
    }
    required init?(coder: NSCoder) { nil }
    override func lay(_ size: CGSize) {
        let s = size.width
        // .kr-pv-th: 50 % x 60 % glows of --pink at 18 % and --accent at 16 %
        glow.frame = CGRect(x: 0, y: 22 * u, width: s, height: 96 * u)
        let gw = glow.bounds.width, gh = glow.bounds.height
        pink.frame = CGRect(x: gw * 0.3 - gw * 0.5, y: gh * 0.3 - gh * 0.6, width: gw, height: gh * 1.2)
        blue.frame = CGRect(x: gw * 0.75 - gw * 0.5, y: gh * 0.5 - gh * 0.6, width: gw, height: gh * 1.2)
        for g in [pink, blue] { g.startPoint = CGPoint(x: 0.5, y: 0.5); g.endPoint = CGPoint(x: 1, y: 1) }
        fade.frame = glow.bounds
        recolor()
        let w = 56 * u
        layers.frame = CGRect(x: (s - w) / 2, y: 40 * u, width: w, height: w * 126 / 132)
        name.font = Ob.font(11.5 * u, .medium)
        sub.font = Ob.font(9.5 * u)
        let nf = Ob.place(name, x: 0, y: layers.frame.maxY + 14 * u)
        name.frame.origin.x = (s - nf.width) / 2
        let sf = Ob.place(sub, x: 0, y: name.frame.maxY + 1 * u)
        sub.frame.origin.x = (s - sf.width) / 2
    }
    func recolor() {
        let t = traitCollection
        pink.colors = [UIColor.obPink.resolvedColor(with: t).withAlphaComponent(0.18).cgColor, UIColor.clear.cgColor]
        blue.colors = [UIColor.obAccent.resolvedColor(with: t).withAlphaComponent(0.16).cgColor, UIColor.clear.cgColor]
    }
    override func reset() { layers.set(made: false) }
    override func last() { layers.set(made: true) }
    override func play(_ c: ObClock) { layers.make() }
}

// MARK: - Scene 3: the app asks first

final class ObAskScene: ObScene {
    let card = ObBubble(), icon = ObApps.view(ObApps.query)
    let head = Ob.text("\u{201C}Query\u{201D} wants to:", 9.5, .semibold, .obInk)
    var rows: [(UIView, UIView, UILabel, UILabel)] = []
    let allow = UIView(), allowWords = Ob.text("Allow and open", 9.5, .semibold, .obBg)
    var ticks: [CAShapeLayer] = []
    override var seconds: TimeInterval { 3 }
    override var said: String { "Query asks first: keep its own database. Allow and open" }
    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .obSurface2
        card.fill = .obSurface
        card.stroke = .obHair
        card.layer.shadowColor = UIColor.black.cgColor
        card.layer.shadowOpacity = 0.1
        card.layer.shadowRadius = 10
        card.layer.shadowOffset = CGSize(width: 0, height: 6)
        for v in [icon, head] { card.addSubview(v) }
        for (what, why) in [("Keep its own database", "The database this client reads and writes")] {
            let row = UIView(), disc = UIView()
            let b = Ob.text(what, 9, .medium, .obInk), e = Ob.text(why, 7.5, .regular, .obInk3)
            disc.backgroundColor = .obGreen
            for v in [disc, b, e] { row.addSubview(v) }
            card.addSubview(row)
            rows.append((row, disc, b, e))
        }
        allow.backgroundColor = .obInk
        allow.addSubview(allowWords)
        card.addSubview(allow)
        addSubview(card)
    }
    required init?(coder: NSCoder) { nil }
    override func lay(_ size: CGSize) {
        let s = size.width
        card.radii = (14 * u, 14 * u, 14 * u, 14 * u)
        let cw = s - 16 * u, pad = 10 * u
        icon.frame = CGRect(x: pad, y: pad, width: 18 * u, height: 18 * u)
        icon.layer.cornerRadius = 18 * u * 0.225
        head.font = Ob.font(9.5 * u, .semibold)
        let hf = Ob.place(head, x: icon.frame.maxX + 7 * u, y: 0, maxW: cw - icon.frame.maxX - 7 * u - pad)
        head.frame.origin.y = icon.frame.midY - hf.height / 2
        var y = icon.frame.maxY + 9 * u
        ticks.forEach { $0.removeFromSuperlayer() }
        ticks = []
        for (row, disc, b, e) in rows {
            row.frame = CGRect(x: pad, y: y, width: cw - 2 * pad, height: 24 * u)
            let d = 14 * u
            disc.frame = CGRect(x: 0, y: 1 * u, width: d, height: d)
            disc.layer.cornerRadius = d / 2
            b.font = Ob.font(9 * u, .medium)
            e.font = Ob.font(7.5 * u)
            Ob.place(b, x: d + 7 * u, y: 0, maxW: row.bounds.width - d - 7 * u)
            Ob.place(e, x: d + 7 * u, y: b.frame.maxY + 1 * u, maxW: row.bounds.width - d - 7 * u)
            // krLgTick: the check drawn inside the disc
            let path = UIBezierPath()
            path.move(to: CGPoint(x: d * 0.28, y: d * 0.52))
            path.addLine(to: CGPoint(x: d * 0.44, y: d * 0.68))
            path.addLine(to: CGPoint(x: d * 0.73, y: d * 0.36))
            let t = CAShapeLayer()
            t.path = path.cgPath
            t.fillColor = nil
            t.strokeColor = UIColor.white.cgColor
            t.lineWidth = 1.8 * u
            t.lineCap = .round
            t.lineJoin = .round
            disc.layer.addSublayer(t)
            ticks.append(t)
            y = row.frame.maxY + 6 * u
        }
        allow.frame = CGRect(x: pad, y: y + 2 * u, width: cw - 2 * pad, height: 26 * u)
        allow.layer.cornerRadius = 13 * u
        allowWords.font = Ob.font(9.5 * u, .semibold)
        let af = Ob.place(allowWords, x: 0, y: 0)
        allowWords.frame.origin = CGPoint(x: (allow.bounds.width - af.width) / 2, y: (allow.bounds.height - af.height) / 2)
        card.frame = CGRect(x: 8 * u, y: 26 * u, width: cw, height: allow.frame.maxY + pad)
        card.layer.shadowPath = UIBezierPath(roundedRect: card.bounds, cornerRadius: 14 * u).cgPath
    }
    override func reset() {
        card.alpha = 0
        card.transform = Motion.moved(0, 10, 0.98)
        for (row, disc, _, _) in rows {
            row.alpha = 0
            row.transform = CGAffineTransform(translationX: 0, y: -6)
            disc.alpha = 0
            disc.transform = CGAffineTransform(scaleX: 0.3, y: 0.3)
        }
        for t in ticks { t.removeAllAnimations(); t.strokeEnd = 0 }
        allow.transform = .identity
        allow.alpha = 1
    }
    override func last() {
        card.alpha = 1
        card.transform = .identity
        for (row, disc, _, _) in rows { row.alpha = 1; row.transform = .identity; disc.alpha = 1; disc.transform = .identity }
        for t in ticks { t.removeAllAnimations(); t.strokeEnd = 1 }
    }
    override func play(_ c: ObClock) {
        // krSheetIn, then krRowIn for each row, then krAsk with krLgTick.
        c.run(0.5, Ob.ease, delay: 0.15) { [self] in card.alpha = 1; card.transform = .identity }
        guard ticks.count == rows.count else { return }
        for (n, (row, disc, _, _)) in rows.enumerated() {
            let dn = Double(n) * 0.11
            c.run(0.6, Ob.ease, delay: 0.45 + dn) { row.alpha = 1; row.transform = .identity }
            c.run(0.5, Ob.spring, delay: 1.0 + dn) { disc.alpha = 1; disc.transform = .identity }
            let t = ticks[n]
            let a = CABasicAnimation(keyPath: "strokeEnd")
            a.fromValue = 0
            a.toValue = 1
            a.duration = 0.4
            a.beginTime = CACurrentMediaTime() + 1.1 + dn
            a.fillMode = .forwards
            a.isRemovedOnCompletion = false
            a.timingFunction = Ob.caEase
            t.add(a, forKey: "tick")
        }
        // Allow and open, pressed (button.kr-dark:active, scale .97, 0.15 s).
        c.run(0.15, Ob.ease, delay: 2.25) { [self] in allow.transform = CGAffineTransform(scaleX: 0.97, y: 0.97); allow.alpha = 0.86 }
        c.run(0.2, Ob.ease, delay: 2.45) { [self] in allow.transform = .identity; allow.alpha = 1 }
    }
}

// MARK: - Scene 4: the app, and Krate's menu at the top

/// Query running, drawn from its own screen (a dark SQL client: the
/// tables, then a results grid), not a picture. Its own dark colours in
/// either mode, as the app itself has.
final class ObAppScene: ObScene {
    let icon = ObApps.view(ObApps.query)
    let t = Ob.text("Query", 10.5, .semibold, UIColor(hex: 0xe8eaf0))
    let db = UIView(), dbDot = UIView(), dbWords = Ob.text("app.db", 7, .regular, UIColor(hex: 0xb4b9c6))
    var chips: [(UIView, UILabel)] = []
    let grid = UIView(), gridHead = Ob.text("email", 6.5, .regular, UIColor(hex: 0x7b8294)), gridHead2 = Ob.text("revenue", 6.5, .regular, UIColor(hex: 0x7b8294))
    var rows: [(UIView, UIView, UILabel, UILabel)] = []
    let foot = Ob.text("5 rows \u{00B7} connected to app.db", 6.5, .regular, UIColor(hex: 0x7b8294))
    let shade = UIView(), glass = UIView(), ring = UIView()
    var items: [(UIImageView, UILabel)] = []
    override var seconds: TimeInterval { 4.6 }
    override var said: String { "Query running: its tables and a results grid. Touch and hold the top for Krate's menu: Close, Restart, Share, Allowed and Report" }
    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = UIColor(hex: 0x0f1115)
        overrideUserInterfaceStyle = .dark
        db.backgroundColor = UIColor(hex: 0x1a1e26)
        dbDot.backgroundColor = UIColor(hex: 0x22c55e)
        for v in [dbDot, dbWords] as [UIView] { db.addSubview(v) }
        for v in [icon, t, db] as [UIView] { addSubview(v) }
        for (n, (name, count)) in [("users", "1,284"), ("orders", "8,912"), ("products", "342")].enumerated() {
            let c = UIView()
            c.backgroundColor = n == 0 ? UIColor(hex: 0x1e3a6e) : UIColor(hex: 0x1a1e26)
            let l = UILabel()
            let a = NSMutableAttributedString(string: name + " ", attributes: [.foregroundColor: UIColor(hex: n == 0 ? 0xdbe6ff : 0xc9cdd8)])
            a.append(NSAttributedString(string: count, attributes: [.foregroundColor: UIColor(hex: 0x7b8294)]))
            l.attributedText = a
            c.addSubview(l)
            addSubview(c)
            chips.append((c, l))
        }
        grid.backgroundColor = UIColor(hex: 0x141821)
        grid.layer.borderColor = UIColor(white: 1, alpha: 0.07).cgColor
        grid.layer.borderWidth = 1
        for v in [gridHead, gridHead2] { grid.addSubview(v) }
        for (who, money) in [("dana.whitfield@northlane.io", "$12,840.50"), ("m.okonkwo@bridgeport.co", "$11,067.20"),
                             ("sarah.lindqvist@velum.se", "$9,824.00"), ("t.nakamura@hokkaido-eng.jp", "$8,749.15"),
                             ("priya.raghavan@sundial.in", "$8,062.40")] {
            let row = UIView(), line = UIView()
            line.backgroundColor = UIColor(white: 1, alpha: 0.06)
            let l = Ob.text(who, 7, .regular, UIColor(hex: 0xe8eaf0)), r = Ob.text(money, 7, .regular, UIColor(hex: 0xe8eaf0))
            for v in [line, l, r] as [UIView] { row.addSubview(v) }
            grid.addSubview(row)
            rows.append((row, line, l, r))
        }
        addSubview(grid)
        addSubview(foot)
        shade.backgroundColor = UIColor(white: 0, alpha: 0.12)
        glass.backgroundColor = UIColor.white.withAlphaComponent(0.94)
        glass.layer.borderColor = UIColor(hex: 0x18181b, alpha: 0.07).cgColor
        glass.layer.borderWidth = 1
        glass.layer.shadowColor = UIColor.black.cgColor
        glass.layer.shadowOpacity = 0.14
        glass.layer.shadowRadius = 8
        glass.layer.shadowOffset = CGSize(width: 0, height: 4)
        for (n, (icon, word)) in [("xmark", "Close"), ("arrow.clockwise", "Restart"), ("square.and.arrow.up", "Share"),
                                  ("checkmark.shield", "Allowed"), ("exclamationmark.bubble", "Report")].enumerated() {
            let g = UIImageView(image: UIImage(systemName: icon))
            g.contentMode = .scaleAspectFit
            g.tintColor = n == 0 ? .systemRed : UIColor(hex: 0x1c1c1e)
            let l = Ob.text(word, 6.5, .regular, n == 0 ? .systemRed : UIColor(hex: 0x1c1c1e))
            glass.addSubview(g)
            glass.addSubview(l)
            items.append((g, l))
        }
        ring.backgroundColor = UIColor(hex: 0x3d6df0, alpha: 0.22)
        for v in [shade, glass, ring] { addSubview(v) }
    }
    required init?(coder: NSCoder) { nil }
    override func lay(_ size: CGSize) {
        let w = size.width, px = 9 * u
        // The app's bar: its icon and name, the database it is on.
        let d = 13 * u
        icon.frame = CGRect(x: px, y: 26 * u, width: d, height: d)
        icon.layer.cornerRadius = d * 0.225
        t.font = Ob.font(10.5 * u, .semibold)
        let tf = Ob.place(t, x: icon.frame.maxX + 5 * u, y: 0)
        t.frame.origin.y = icon.frame.midY - tf.height / 2
        dbWords.font = Ob.font(7 * u)
        let df = Ob.place(dbWords, x: 10 * u, y: 0)
        db.frame = CGRect(x: w - px - df.width - 16 * u, y: icon.frame.midY - 7 * u, width: df.width + 16 * u, height: 14 * u)
        db.layer.cornerRadius = 7 * u
        dbWords.frame.origin.y = (db.bounds.height - df.height) / 2
        dbDot.frame = CGRect(x: 5 * u, y: (db.bounds.height - 4 * u) / 2, width: 4 * u, height: 4 * u)
        dbDot.layer.cornerRadius = 2 * u
        // The tables.
        var x = px
        let cy = icon.frame.maxY + 9 * u
        for (c, l) in chips {
            l.font = Ob.font(7 * u)
            let lf = Ob.place(l, x: 6 * u, y: 0)
            c.frame = CGRect(x: x, y: cy, width: lf.width + 12 * u, height: 15 * u)
            c.layer.cornerRadius = 5 * u
            l.frame.origin.y = (c.bounds.height - lf.height) / 2
            x = c.frame.maxX + 4 * u
            c.isHidden = c.frame.maxX > w - px
        }
        // The results grid.
        grid.frame = CGRect(x: px, y: cy + 15 * u + 9 * u, width: w - 2 * px, height: 10)
        grid.layer.cornerRadius = 7 * u
        gridHead.font = Ob.font(6.5 * u)
        gridHead2.font = Ob.font(6.5 * u)
        Ob.place(gridHead, x: 7 * u, y: 6 * u)
        let hf = Ob.place(gridHead2, x: 0, y: 6 * u)
        gridHead2.frame.origin.x = grid.bounds.width - 7 * u - hf.width
        var y = gridHead.frame.maxY + 5 * u
        for (row, line, l, r) in rows {
            l.font = Ob.font(7 * u)
            r.font = .monospacedDigitSystemFont(ofSize: 7 * u, weight: .regular)
            row.frame = CGRect(x: 0, y: y, width: grid.bounds.width, height: ceil(l.font.lineHeight) + 9 * u)
            line.frame = CGRect(x: 0, y: 0, width: row.bounds.width, height: 1)
            let rf = Ob.place(r, x: 0, y: 4.5 * u)
            r.frame.origin.x = row.bounds.width - 7 * u - rf.width
            Ob.place(l, x: 7 * u, y: 4.5 * u, maxW: r.frame.minX - 14 * u)
            y = row.frame.maxY
        }
        grid.frame.size.height = y
        foot.font = Ob.font(6.5 * u)
        Ob.place(foot, x: px, y: grid.frame.maxY + 6 * u)
        // Krate's menu (AppVC.showMenu): a bar under the island, five ways.
        shade.frame = CGRect(origin: .zero, size: size)
        glass.frame = CGRect(x: 6 * u, y: 22 * u, width: w - 12 * u, height: 44 * u)
        glass.layer.cornerRadius = 14 * u
        glass.layer.shadowPath = UIBezierPath(roundedRect: glass.bounds, cornerRadius: 14 * u).cgPath
        let iw = glass.bounds.width / CGFloat(items.count)
        for (n, (g, l)) in items.enumerated() {
            g.frame = CGRect(x: CGFloat(n) * iw + (iw - 12 * u) / 2, y: 9 * u, width: 12 * u, height: 12 * u)
            l.font = Ob.font(6.5 * u)
            let lf = Ob.place(l, x: 0, y: g.frame.maxY + 4 * u)
            l.frame.origin.x = CGFloat(n) * iw + (iw - lf.width) / 2
        }
        let r = 30 * u
        ring.bounds = CGRect(x: 0, y: 0, width: r, height: r)
        ring.layer.cornerRadius = r / 2
        // The Player's hold zone: the 34 point strip right under the island,
        // so the finger sits at the island's centre.
        ring.center = CGPoint(x: w / 2, y: 20 * u + 17 * u)
    }
    var stowed: CGAffineTransform { CGAffineTransform(translationX: 0, y: -(glass.frame.maxY + 10 * u)) }
    override func reset() {
        shade.alpha = 0
        glass.transform = stowed
        glass.alpha = 0
        ring.alpha = 0
        ring.transform = CGAffineTransform(scaleX: 0.4, y: 0.4)
    }
    override func last() {
        shade.alpha = 1
        glass.alpha = 1
        glass.transform = .identity
        ring.alpha = 0
    }
    override func play(_ c: ObClock) {
        // The finger holds the top under the island: the dot grows, pulses
        // as a hold for 0.6 s, then the menu drops in on the Player's own
        // spring and the dot lifts.
        c.run(0.35, Ob.ease, delay: 1.0) { [self] in ring.alpha = 1; ring.transform = .identity }
        c.at(1.35) { [self] in
            let k = CAKeyframeAnimation(keyPath: "transform.scale")
            k.values = [1, 1.16, 1, 1.16, 1]
            k.keyTimes = [0, 0.25, 0.5, 0.75, 1]
            k.timingFunctions = Array(repeating: CAMediaTimingFunction(name: .easeInEaseOut), count: 4)
            k.duration = 0.6
            k.isAdditive = false
            ring.layer.add(k, forKey: "hold")
        }
        c.run(0.25, Ob.ease, delay: 1.95) { [self] in shade.alpha = 1 }
        c.at(1.95) { [self] in
            glass.alpha = 1
            c.run(0.32, UISpringTimingParameters(dampingRatio: 0.86)) { self.glass.transform = .identity }
        }
        c.run(0.4, Ob.ease, delay: 2.25) { [self] in ring.alpha = 0; ring.transform = CGAffineTransform(scaleX: 1.3, y: 1.3) }
    }
}

// MARK: - The preview window

/// Studio's .kr-pv: a 20 point rounded well on --surface-2 inside a
/// hairline, and in it a phone (Studio's .kr-pv-phone: a 3 point #26262b
/// frame and its shadow) running off the bottom, as Studio's window runs
/// off the well. The scenes cross inside its screen as Studio's do: the
/// old one fades (0.5 s) and sinks 8 points (0.7 s), the new one rises
/// 8 points into place 0.12 s later.
final class ObPreview: UIView {
    let well = UIView(), shadow = UIView(), frameView = UIView(), screen = UIView(), island = UIView()
    let scenes: [ObScene] = [ObChatScene(), ObOpenScene(), ObAskScene(), ObAppScene()]
    let clock = ObClock()
    var at = -1
    var onScene: ((Int) -> Void)?
    var playing = false
    var laidFor: CGSize = .zero

    override init(frame: CGRect) {
        super.init(frame: frame)
        well.backgroundColor = .obSurface2
        well.layer.cornerRadius = 20
        well.layer.cornerCurve = .continuous
        well.layer.borderWidth = 1
        well.clipsToBounds = true
        addSubview(well)
        shadow.layer.shadowColor = UIColor.black.cgColor
        shadow.layer.shadowOpacity = 0.55
        shadow.layer.shadowRadius = 18
        shadow.layer.shadowOffset = CGSize(width: 0, height: 22)
        frameView.backgroundColor = UIColor(hex: 0x26262b)
        frameView.layer.borderColor = UIColor(white: 1, alpha: 0.06).cgColor
        frameView.layer.borderWidth = 1
        frameView.layer.cornerCurve = .continuous
        screen.clipsToBounds = true
        screen.layer.cornerCurve = .continuous
        screen.backgroundColor = .obSurface
        island.backgroundColor = .black
        for s in scenes { screen.addSubview(s) }
        screen.addSubview(island)
        frameView.addSubview(screen)
        shadow.addSubview(frameView)
        well.addSubview(shadow)
        isAccessibilityElement = true
        accessibilityTraits = .image
        accessibilityIdentifier = "ob:preview"
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: ObPreview, _: UITraitCollection) in
            self.well.layer.borderColor = UIColor.obHair.resolvedColor(with: self.traitCollection).cgColor
            // the slabs' greys are this mode's
            if self.at == 1 { self.scenes[1].last() }
        }
    }
    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        well.frame = bounds
        well.layer.borderColor = UIColor.obHair.resolvedColor(with: traitCollection).cgColor
        guard bounds.size != laidFor, bounds.width > 0 else { return }
        laidFor = bounds.size
        let pw = min(184, floor(bounds.width * 0.62)), u = pw / 184
        let top: CGFloat = 16
        let fw = pw + 6, fh = 340 * u
        shadow.frame = CGRect(x: (bounds.width - fw) / 2, y: top - 3, width: fw, height: fh)
        // box-shadow 0 22px 36px -16px: the spread taken off the path
        shadow.layer.shadowPath = UIBezierPath(roundedRect: shadow.bounds.insetBy(dx: 16, dy: 16), cornerRadius: 29 * u).cgPath
        frameView.frame = shadow.bounds
        frameView.layer.cornerRadius = 26 * u + 3
        screen.frame = frameView.bounds.insetBy(dx: 3, dy: 3)
        screen.layer.cornerRadius = 26 * u
        island.frame = CGRect(x: (pw - 46 * u) / 2, y: 7 * u, width: 46 * u, height: 13 * u)
        island.layer.cornerRadius = 6.5 * u
        for s in scenes {
            s.u = u
            s.frame = screen.bounds
            s.lay(screen.bounds.size)
        }
        if at < 0 {
            for s in scenes { s.alpha = 0; s.reset() }
        }
    }

    func start() {
        guard !playing, window != nil else { return }
        layoutIfNeeded()
        guard laidFor.width > 0 else { return }
        playing = true
        show(0)
    }

    func stop() {
        playing = false
        clock.stop()
    }

    func show(_ i: Int) {
        guard playing else { return }
        clock.stop()
        let old = at >= 0 ? scenes[at] : nil
        at = i
        onScene?(i)
        let s = scenes[i]
        accessibilityLabel = "Preview: \(s.said)"
        screen.bringSubviewToFront(island)
        if Motion.off {
            // Reduce Motion: each scene's last frame, crossed without moving.
            s.last()
            s.transform = .identity
            UIView.animate(withDuration: 0.3) { s.alpha = 1; if old !== s { old?.alpha = 0 } }
        } else {
            if let old, old !== s {
                let fade = UIViewPropertyAnimator(duration: 0.5, timingParameters: Ob.ease)
                fade.addAnimations { old.alpha = 0 }
                fade.startAnimation()
                let sink = UIViewPropertyAnimator(duration: 0.7, timingParameters: Ob.ease)
                sink.addAnimations { old.transform = CGAffineTransform(translationX: 0, y: 8) }
                sink.startAnimation()
            }
            s.reset()
            s.alpha = 0
            s.transform = CGAffineTransform(translationX: 0, y: 8)
            let fade = UIViewPropertyAnimator(duration: 0.5, timingParameters: Ob.ease)
            fade.addAnimations { s.alpha = 1 }
            fade.startAnimation(afterDelay: 0.12)
            let rise = UIViewPropertyAnimator(duration: 0.7, timingParameters: Ob.ease)
            rise.addAnimations { s.transform = .identity }
            rise.startAnimation(afterDelay: 0.12)
            s.play(clock)
        }
        print("first: scene \(i + 1)")
        clock.at(s.seconds) { [weak self] in self?.show((i + 1) % 4) }
    }
}

// MARK: - The dots and the buttons

/// Studio's .kr-dots: 6 point dots 6 apart on --line-strong; the current
/// one an 18 point bar of --ink (width 0.45 s on --ease, colour 0.3 s).
final class ObDots: UIView {
    var bars: [UIView] = []
    /// The lit dot: --ink on the welcome, the step's colour on the tour.
    var on: UIColor = .obInk
    var widths: [NSLayoutConstraint] = []
    init(count: Int) {
        super.init(frame: .zero)
        let row = UIStackView()
        row.spacing = 6
        row.alignment = .center
        for _ in 0..<count {
            let b = UIView()
            b.backgroundColor = .obLineStrong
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
        // The preview says what each scene is; the dots only follow it.
        isAccessibilityElement = false
        accessibilityIdentifier = "ob:dots"
    }
    required init?(coder: NSCoder) { nil }
    func select(_ i: Int) {
        let w = UIViewPropertyAnimator(duration: Motion.off ? 0.01 : 0.45, timingParameters: Ob.ease)
        w.addAnimations {
            for (k, c) in self.widths.enumerated() { c.constant = k == i ? 18 : 6 }
            self.layoutIfNeeded()
        }
        w.startAnimation()
        UIView.animate(withDuration: Motion.off ? 0 : 0.3) {
            for (k, b) in self.bars.enumerated() { b.backgroundColor = k == i ? self.on : .obLineStrong }
        }
    }
}

/// Studio's button.kr-dark (.kr-ob-go): an --ink pill, --bg words, 500
/// weight, pressed to 97 % in 0.15 s. 44 points tall here (Studio's is 42)
/// for Apple's tap size.
@MainActor func obDark(_ title: String, id: String, action: @escaping () -> Void) -> UIButton {
    var c = UIButton.Configuration.filled()
    c.cornerStyle = .capsule
    c.baseBackgroundColor = .obInk
    c.baseForegroundColor = .obBg
    c.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 20, bottom: 10, trailing: 20)
    c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
        var a = a
        a.font = UIFontMetrics(forTextStyle: .subheadline).scaledFont(for: .systemFont(ofSize: 15, weight: .medium), maximumPointSize: 24)
        return a
    }
    c.title = title
    let b = UIButton(configuration: c, primaryAction: UIAction { _ in action() })
    b.titleLabel?.adjustsFontForContentSizeCategory = true
    b.accessibilityIdentifier = id
    b.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    b.configurationUpdateHandler = { b in
        let down = b.isHighlighted
        UIView.animate(withDuration: 0.15, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
            b.transform = down ? CGAffineTransform(scaleX: 0.97, y: 0.97) : .identity
        }
    }
    return b
}

/// Studio's .kr-plain: --ink-2 words, 500 weight, 12 points either side.
@MainActor func obPlain(_ title: String, id: String, action: @escaping () -> Void) -> UIButton {
    var c = UIButton.Configuration.plain()
    c.baseForegroundColor = .obInk2
    c.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12)
    c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
        var a = a
        a.font = UIFontMetrics(forTextStyle: .subheadline).scaledFont(for: .systemFont(ofSize: 15, weight: .medium), maximumPointSize: 24)
        return a
    }
    c.title = title
    let b = UIButton(configuration: c, primaryAction: UIAction { _ in action() })
    b.titleLabel?.adjustsFontForContentSizeCategory = true
    b.accessibilityIdentifier = id
    b.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    return b
}

// MARK: - The welcome

/// The first run: Studio's welcome card over the blurred Home. It has a
/// window of its own over the app's (both shown before the first frame),
/// so Home is under it from the start and closing it only takes this
/// window away: nothing under it is moved or redrawn. (Holding the tabs
/// as a child and handing them to the window later left every tab that
/// loaded afterwards drawing its bar under the status bar.)
final class OnboardingVC: UIViewController {
    static weak var shown: OnboardingVC?
    let tabs: UIViewController
    /// Called once the card is gone: the scene takes its window away.
    var onDone: (() -> Void)?
    let blur = UIVisualEffectView(effect: nil), dim = UIView()
    let shadow = UIView(), card = UIView(), scroll = UIScrollView(), body = UIView()
    var close: UIButton!
    var content: UIView?
    var contentBottom: NSLayoutConstraint?
    var preview: ObPreview?
    var dots: ObDots?
    var blurAnimator: UIViewPropertyAnimator?
    var link: CADisplayLink?
    var blurFrom: CGFloat = 0, blurGoal: CGFloat = 0, blurStart: CFTimeInterval = 0, blurSeconds: CFTimeInterval = 0.35
    var leaving = false
    var headlines: [(UILabel, String, Bool)] = []

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        traitCollection.userInterfaceIdiom == .pad ? .all : .portrait
    }
    override var childForStatusBarStyle: UIViewController? { nil }

    init(behind tabs: UIViewController) {
        _ = obBorn
        self.tabs = tabs
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    var wide: Bool { view.bounds.width >= 560 + 48 }

    override func viewDidLoad() {
        super.viewDidLoad()
        print("first: loaded \(Int((CACurrentMediaTime() - obBorn) * 1000)) ms")
        OnboardingVC.shown = self
        view.backgroundColor = .clear
        // Home stays out of VoiceOver's reach while the card is up.
        tabs.view.accessibilityElementsHidden = true

        // .kr-ob: the page under it blurred 6 px and dimmed by 38 % of #0b0b10.
        for v in [blur, dim] as [UIView] {
            v.frame = view.bounds
            v.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            view.addSubview(v)
        }
        dim.backgroundColor = UIColor(hex: 0x0b0b10, alpha: 0.38)
        dim.alpha = 0
        let a = UIViewPropertyAnimator(duration: 1, curve: .linear) { [weak self] in self?.blur.effect = UIBlurEffect(style: .regular) }
        a.pausesOnCompletion = true
        a.fractionComplete = 0
        blurAnimator = a
        let tapOut = UITapGestureRecognizer(target: self, action: #selector(tappedOut))
        dim.addGestureRecognizer(tapOut)

        // .kr-ob-card: 28 point corners on --surface (#141417 in dark), a
        // hairline and a long soft shadow (0 40px 100px -30px, 45 %).
        shadow.layer.shadowColor = UIColor.black.cgColor
        shadow.layer.shadowOpacity = 0.45
        shadow.layer.shadowRadius = 50
        shadow.layer.shadowOffset = CGSize(width: 0, height: 40)
        card.backgroundColor = .obCard
        card.layer.cornerRadius = 28
        card.layer.cornerCurve = .continuous
        card.layer.borderWidth = 1
        card.clipsToBounds = true
        card.accessibilityIdentifier = "ob:card"
        card.accessibilityViewIsModal = true
        view.addSubview(shadow)
        shadow.addSubview(card)
        card.addSubview(scroll)
        scroll.addSubview(body)
        scroll.alwaysBounceVertical = false
        scroll.showsVerticalScrollIndicator = false

        // .kr-ob-x: 14 from the top and right, 30 points; touched at 44.
        var xc = UIButton.Configuration.plain()
        xc.image = UIImage(systemName: "xmark", withConfiguration: UIImage.SymbolConfiguration(pointSize: 14, weight: .medium))
        xc.baseForegroundColor = .obInk3
        close = UIButton(configuration: xc, primaryAction: UIAction { [weak self] _ in self?.leave() })
        close.accessibilityLabel = "Close"
        close.accessibilityIdentifier = "tap:ob-close"
        card.addSubview(close)

        for v in [shadow, card, scroll, body, close!] as [UIView] { v.translatesAutoresizingMaskIntoConstraints = false }
        let g = view.safeAreaLayoutGuide
        let side = wide ? 30.0 : 20.0
        NSLayoutConstraint.activate([
            shadow.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            shadow.centerYAnchor.constraint(equalTo: g.centerYAnchor),
            shadow.widthAnchor.constraint(equalTo: view.widthAnchor, constant: -48).withPriority(.required - 1),
            shadow.widthAnchor.constraint(lessThanOrEqualToConstant: 560),
            shadow.heightAnchor.constraint(lessThanOrEqualTo: g.heightAnchor, constant: -48),
            shadow.heightAnchor.constraint(equalTo: body.heightAnchor).withPriority(.defaultHigh),
            card.topAnchor.constraint(equalTo: shadow.topAnchor),
            card.bottomAnchor.constraint(equalTo: shadow.bottomAnchor),
            card.leadingAnchor.constraint(equalTo: shadow.leadingAnchor),
            card.trailingAnchor.constraint(equalTo: shadow.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: card.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: card.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            body.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            body.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            body.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            body.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            body.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
            close.topAnchor.constraint(equalTo: card.topAnchor, constant: 7),
            close.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -7),
            close.widthAnchor.constraint(equalToConstant: 44),
            close.heightAnchor.constraint(equalToConstant: 44),
        ])
        body.directionalLayoutMargins = NSDirectionalEdgeInsets(top: wide ? 30 : 26, leading: side, bottom: wide ? 22 : 18, trailing: side)
        show(welcome(), slide: false)

        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (self: OnboardingVC, _: UITraitCollection) in self.restyle() }
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: OnboardingVC, _: UITraitCollection) in
            self.card.layer.borderColor = UIColor.obHair.resolvedColor(with: self.traitCollection).cgColor
        }
        card.layer.borderColor = UIColor.obHair.resolvedColor(with: traitCollection).cgColor
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        shadow.layer.shadowPath = UIBezierPath(roundedRect: shadow.bounds.insetBy(dx: 30, dy: 30), cornerRadius: 28).cgPath
    }

    var entered = false
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !entered else { return }
        entered = true
        print("first: shown \(Int((CACurrentMediaTime() - obBorn) * 1000)) ms")
        // krWelBg (0.35 s on --ease) under krWelIn (0.6 s on --spring:
        // from 16 points low at 96 %).
        blurTo(0.3, seconds: 0.35)
        if Motion.off { dim.alpha = 1 } else {
            UIViewPropertyAnimator(duration: 0.35, timingParameters: Ob.ease).then { a in a.addAnimations { self.dim.alpha = 1 }; a.startAnimation() }
        }
        Motion.play(shadow, 0.6, Ob.spring, from: { $0.alpha = 0; $0.transform = Motion.moved(0, 16, 0.96) })
        preview?.start()
        UIAccessibility.post(notification: .screenChanged, argument: headlines.first?.0)
        if CommandLine.arguments.contains("-measure") {
            // the card's own views: Home under the blur is measured on its own pages
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
                guard let self, !self.leaving else { return }
                Shots.measure(Shots.screen ?? "first", only: self.card)
            }
        }
        // -screen first-tour:N opens the tour at step N, for its pictures;
        // first-tour-auto plays the card's whole loop, then walks the tour.
        if let s = Shots.screen, s.hasPrefix("first-tour") {
            let auto = s == "first-tour-auto"
            let n = Int(s.split(separator: ":").last ?? "") ?? 1
            DispatchQueue.main.asyncAfter(deadline: .now() + (auto ? 14.5 : 0.8)) { [weak self] in self?.leave(tour: true, at: n - 1) }
        }
    }

    /// The blur's strength, run on a display link from where it is to `to`
    /// (a fraction of the system's regular blur: 0.3 is about Studio's 6 px).
    func blurTo(_ to: CGFloat, seconds: CFTimeInterval, done: (() -> Void)? = nil) {
        guard let a = blurAnimator else { done?(); return }
        if Motion.off || seconds == 0 { a.fractionComplete = to; done?(); return }
        blurFrom = a.fractionComplete
        blurGoal = to
        blurStart = CACurrentMediaTime()
        blurSeconds = seconds
        blurDone = done
        link?.invalidate()
        let l = CADisplayLink(target: self, selector: #selector(blurTick))
        l.add(to: .main, forMode: .common)
        link = l
    }
    var blurDone: (() -> Void)?
    @objc func blurTick() {
        let t = min(1, (CACurrentMediaTime() - blurStart) / blurSeconds)
        // --ease, near enough for a blur: 1 - (1 - t)^3
        let e = 1 - pow(1 - t, 3)
        blurAnimator?.fractionComplete = blurFrom + (blurGoal - blurFrom) * e
        if t >= 1 {
            link?.invalidate()
            link = nil
            let d = blurDone
            blurDone = nil
            d?()
        }
    }

    // MARK: the card's face

    func headline(_ s: String) -> UILabel {
        let l = UILabel()
        l.numberOfLines = 0
        l.textAlignment = .center
        l.accessibilityTraits = .header
        headlines.append((l, s, true))
        style(l, s, big: true)
        return l
    }
    func subtitle(_ s: String) -> UILabel {
        let l = UILabel()
        l.numberOfLines = 0
        l.textAlignment = .center
        headlines.append((l, s, false))
        style(l, s, big: false)
        return l
    }
    /// .kr-ob h2: 600 weight, 28 points at a phone's width, line 1.08,
    /// tracked -0.04 em. .kr-ob-s: 15 points, line 1.5, --ink-3.
    func style(_ l: UILabel, _ s: String, big: Bool) {
        let size: CGFloat = big ? (wide ? 36 : 28) : 15
        let f = UIFontMetrics(forTextStyle: big ? .title1 : .subheadline)
            .scaledFont(for: .systemFont(ofSize: size, weight: big ? .semibold : .regular), maximumPointSize: big ? 44 : 24)
        let p = NSMutableParagraphStyle()
        p.alignment = .center
        let lh = f.pointSize * (big ? 1.08 : 1.5)
        p.minimumLineHeight = lh
        p.maximumLineHeight = lh
        l.attributedText = NSAttributedString(string: s, attributes: [
            .font: f, .paragraphStyle: p, .kern: big ? -0.04 * f.pointSize : 0,
            .foregroundColor: big ? UIColor.obInk : UIColor.obInk3,
            .baselineOffset: (lh - f.lineHeight) / 4,
        ])
    }
    func restyle() {
        for (l, s, big) in headlines where l.window != nil { style(l, s, big: big) }
        if let f = content as? UIStackView { arrangeFooter(in: f) }
    }

    func mark() -> UIImageView {
        let m = UIImageView(image: UIImage(named: "KrateMark.png") ?? UIImage(contentsOfFile: Bundle.main.path(forResource: "KrateMark", ofType: "png") ?? ""))
        m.contentMode = .scaleAspectFit
        m.isAccessibilityElement = false
        m.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([m.widthAnchor.constraint(equalToConstant: 30), m.heightAnchor.constraint(equalToConstant: 30)])
        return m
    }

    var footer: UIStackView?
    var skip: UIButton?, go: UIButton?

    /// The welcome: the mark, "Mini apps and games. / Made with Krate.", one line, the
    /// preview and the footer.
    func welcome() -> UIView {
        let h = headline("Mini apps and games.\nMade with Krate.")
        let s = subtitle("Each one is checked before it is listed, and runs right here.")
        let pv = ObPreview()
        let d = ObDots(count: 4)
        pv.onScene = { [weak d] i in d?.select(i) }
        preview = pv
        dots = d
        pv.heightAnchor.constraint(equalToConstant: wide ? 236 : 216).isActive = true
        let skip = obPlain("Skip", id: "tap:ob-skip") { [weak self] in self?.leave() }
        let go = obDark("Take the tour", id: "tap:ob-go") { [weak self] in self?.leave(tour: true) }
        self.skip = skip
        self.go = go
        let f = UIStackView()
        f.alignment = .center
        footer = f
        // Guideline 1.2: the terms (no objectionable content, no abusive
        // users) are agreed to before the first app opens.
        let fine = finePrint()
        let col = UIStackView(arrangedSubviews: [mark(), h, s, pv, f, fine])
        col.axis = .vertical
        col.alignment = .center
        col.setCustomSpacing(14, after: col.arrangedSubviews[0])
        col.setCustomSpacing(10, after: h)
        col.setCustomSpacing(22, after: s)
        col.setCustomSpacing(18, after: pv)
        col.setCustomSpacing(14, after: f)
        for v in [h, pv, f, fine] { v.widthAnchor.constraint(equalTo: col.widthAnchor).isActive = true }
        s.widthAnchor.constraint(lessThanOrEqualToConstant: 380).isActive = true
        s.widthAnchor.constraint(equalTo: col.widthAnchor).withPriority(.defaultHigh).isActive = true
        arrangeFooter(in: col)
        return col
    }

    /// .kr-ob-f: Skip at the start, the dots in the middle, the pill at the
    /// end. At the largest text sizes the pill takes the width and Skip
    /// goes under it.
    func arrangeFooter(in col: UIStackView) {
        guard let f = footer, let skip, let go, let dots else { return }
        f.arrangedSubviews.forEach { $0.removeFromSuperview() }
        f.subviews.forEach { $0.removeFromSuperview() }
        let big = traitCollection.preferredContentSizeCategory.isAccessibilityCategory
        if big {
            f.axis = .vertical
            f.spacing = 10
            f.alignment = .fill
            let holder = UIView()
            holder.addSubview(dots)
            dots.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([dots.centerXAnchor.constraint(equalTo: holder.centerXAnchor), dots.topAnchor.constraint(equalTo: holder.topAnchor),
                                         dots.bottomAnchor.constraint(equalTo: holder.bottomAnchor, constant: -4)])
            for v in [holder, go, skip] { f.addArrangedSubview(v) }
        } else {
            f.axis = .horizontal
            f.alignment = .center
            f.spacing = 0
            let mid = UIView()
            mid.addSubview(dots)
            dots.translatesAutoresizingMaskIntoConstraints = false
            for v in [skip, mid, go] { f.addArrangedSubview(v) }
            // a 1fr auto 1fr grid: the dots sit in the card's middle, or as
            // near it as "Take the tour" leaves room for on a small phone
            NSLayoutConstraint.activate([dots.centerXAnchor.constraint(equalTo: f.centerXAnchor).withPriority(.defaultLow + 1),
                                         dots.leadingAnchor.constraint(greaterThanOrEqualTo: mid.leadingAnchor, constant: 4),
                                         dots.trailingAnchor.constraint(lessThanOrEqualTo: mid.trailingAnchor, constant: -12),
                                         dots.centerYAnchor.constraint(equalTo: mid.centerYAnchor),
                                         mid.heightAnchor.constraint(equalToConstant: 6), mid.widthAnchor.constraint(greaterThanOrEqualToConstant: 70)])
            skip.setContentHuggingPriority(.required, for: .horizontal)
            go.setContentHuggingPriority(.required, for: .horizontal)
            skip.setContentCompressionResistancePriority(.required, for: .horizontal)
            go.setContentCompressionResistancePriority(.required, for: .horizontal)
            mid.setContentHuggingPriority(.defaultLow, for: .horizontal)
        }
        dots.select(max(0, preview?.at ?? 0))
    }

    /// Puts a face in the card. A later face slides in 40 points from the
    /// side (krObIn, 0.8 s) as the old one leaves, and the card's height
    /// follows on --ease.
    func show(_ new: UIView, slide: Bool) {
        let old = content
        content = new
        new.translatesAutoresizingMaskIntoConstraints = false
        body.addSubview(new)
        let m = body.layoutMarginsGuide
        contentBottom?.isActive = false
        let bottom = new.bottomAnchor.constraint(equalTo: m.bottomAnchor)
        NSLayoutConstraint.activate([
            new.topAnchor.constraint(equalTo: m.topAnchor),
            new.leadingAnchor.constraint(equalTo: m.leadingAnchor),
            new.trailingAnchor.constraint(equalTo: m.trailingAnchor),
            bottom,
        ])
        contentBottom = bottom
        guard slide, let old else { old?.removeFromSuperview(); return }
        if Motion.off {
            old.removeFromSuperview()
            view.layoutIfNeeded()
        } else {
            old.isUserInteractionEnabled = false
            body.sendSubviewToBack(old)
            UIView.animate(withDuration: 0.22, animations: {
                old.alpha = 0
                old.transform = CGAffineTransform(translationX: -24, y: 0)
            }, completion: { _ in old.removeFromSuperview() })
            let a = UIViewPropertyAnimator(duration: 0.5, timingParameters: Ob.ease)
            a.addAnimations { self.view.layoutIfNeeded() }
            a.startAnimation()
            Motion.obIn(new, back: false)
        }
        UIAccessibility.post(notification: .screenChanged, argument: headlines.last?.0)
    }

    // MARK: leaving

    @objc func tappedOut() { leave() }
    override func accessibilityPerformEscape() -> Bool { leave(); return true }

    /// The card leaves as Studio's does (krWelCardOut and krWelOut, 0.28 s
    /// on --ease), then the tabs under it become the window's root, and
    /// with "Take the tour" the tour starts over them (Studio's obClose).
    func leave(tour: Bool = false, at first: Int = 0) {
        guard !leaving else { return }
        leaving = true
        Settings.onboarded = true
        print("first: done")
        if let p = presentedViewController {
            p.dismiss(animated: true) { [weak self] in self?.leaving = false; self?.leave(tour: tour, at: first) }
            leaving = true
            return
        }
        preview?.stop()
        view.isUserInteractionEnabled = false
        let out = UIViewPropertyAnimator(duration: Motion.off ? 0.01 : 0.28, timingParameters: Ob.ease)
        out.addAnimations {
            self.shadow.alpha = 0
            self.shadow.transform = Motion.moved(0, 8, 0.98)
            self.dim.alpha = 0
        }
        out.startAnimation()
        blurTo(0, seconds: Motion.off ? 0 : 0.28) { [weak self] in
            guard let self else { return }
            let tabs = self.tabs
            self.hand()
            if tour, let t = tabs as? UITabBarController { ObTour.start(over: t, at: first) }
        }
    }

    /// The card is gone: Home is back to VoiceOver, and the scene takes
    /// the card's window away.
    func hand() {
        if let a = blurAnimator { a.stopAnimation(true); blurAnimator = nil }
        blur.effect = nil
        tabs.view.accessibilityElementsHidden = false
        onDone?()
    }

    /// A link or a file arrived while the card is up: it goes now, with no
    /// animation, so what was sent opens on Home.
    func leaveNow() {
        guard !leaving else { return }
        leaving = true
        Settings.onboarded = true
        preview?.stop()
        link?.invalidate()
        presentedViewController?.dismiss(animated: false)
        hand()
    }
}

extension UIViewPropertyAnimator {
    @discardableResult func then(_ f: (UIViewPropertyAnimator) -> Void) -> UIViewPropertyAnimator { f(self); return self }
}

// MARK: - The tour

/// Studio's tour (redesign.js tourStart / tourShow, .kr-tour in
/// redesign.css), over the real app: the page dimmed 48 % around a cut-out
/// that moves from control to control (0.55 s on --ease), a white edge and
/// a ring pinging out of it in the step's colour (krTrPing), and a bubble
/// beside it that springs in each time (krTrCard: 0.5 s on --spring, 0.12 s
/// late) with "1 of 5", the words, the dots, Back and Next. Skip at the top
/// of every step ends it. The last step is practice: a sample app, where
/// touching and holding the top really opens Krate's menu, and the tour
/// waits until it has.
@MainActor final class ObTour: UIView {
    struct Step {
        let c: UIColor
        let tab: Int?
        let t: String
        let p: String
        var practice = false
    }
    static weak var shown: ObTour?

    /// Starts the tour over the tabs (from the welcome, or Account's "Show
    /// the tour again"), on Home.
    static func start(over tabs: UITabBarController, at first: Int = 0) {
        guard shown == nil, let w = tabs.view.window else { return }
        let t = ObTour(tabs: tabs)
        t.frame = w.bounds
        t.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        w.addSubview(t)
        shown = t
        print("tour: start")
        t.begin(at: max(0, min(first, t.steps.count - 1)))
    }

    let tabs: UITabBarController
    var steps: [Step] = []
    var i = -1
    let dimLayer = CAShapeLayer(), edge = CAShapeLayer(), ping = CAShapeLayer()
    /// The dim, the edge and the ring: over the practice app, under the bubble.
    let veil = UIView()
    var hole = CGRect.zero, holeR: CGFloat = 16
    let card = UIView(), arrow = CAShapeLayer()
    let count = UILabel(), title = UILabel(), words = UILabel()
    var skip: UIButton!, back: UIButton!, nextB: UIButton!
    var dots: ObDots!
    var practice: ObPractice?
    var practiced = false
    var cardW: NSLayoutConstraint!

    init(tabs: UITabBarController) {
        self.tabs = tabs
        super.init(frame: .zero)
        let signedIn = Account.shared.signedIn
        steps = [
            Step(c: .obAccent, tab: 0, t: "Start here",
                 p: "Home shows mini apps and games made with Krate, and once you open some, they wait for you here. A Krate link you tap opens here too."),
            Step(c: .obViolet, tab: 1, t: "Find apps in Discover",
                 p: "Tap an app's picture to see its page, with what it does and what it can use. Open runs it."),
            Step(c: .obOrange, tab: 2, t: "Your apps stay here",
                 p: "Every app you open is kept in Library, so it's one tap away next time."),
            signedIn
                ? Step(c: .obGreen, tab: 3, t: "Your account",
                       p: "The apps you publish are here, with every version, and Krate can tell you when one is listed.")
                : Step(c: .obGreen, tab: 3, t: "Sign in, if you like",
                       p: "With an account you see the apps you publish, and hear when one is listed. Opening apps never needs one."),
            Step(c: .obPink, tab: nil, t: "Krate's menu", p: "", practice: true),
        ]
        isAccessibilityElement = false
        accessibilityViewIsModal = true

        dimLayer.fillRule = .evenOdd
        dimLayer.fillColor = UIColor(hex: 0x0a0a10, alpha: 0.48).cgColor
        edge.fillColor = nil
        edge.strokeColor = UIColor(white: 1, alpha: 0.7).cgColor
        edge.lineWidth = 2
        ping.fillColor = nil
        ping.lineWidth = 2
        veil.isUserInteractionEnabled = false
        veil.layer.addSublayer(dimLayer)
        veil.layer.addSublayer(edge)
        veil.layer.addSublayer(ping)
        addSubview(veil)

        // .kr-tr-card: 16 18 14 padding, 20 point corners, --surface
        // (#18181c in dark), a hairline and a long shadow.
        card.backgroundColor = .obTourCard
        card.layer.cornerRadius = 20
        card.layer.cornerCurve = .continuous
        card.layer.borderWidth = 1
        card.layer.shadowColor = UIColor.black.cgColor
        card.layer.shadowOpacity = 0.45
        card.layer.shadowRadius = 30
        card.layer.shadowOffset = CGSize(width: 0, height: 30)
        card.accessibilityIdentifier = "tour:card"
        card.layer.insertSublayer(arrow, at: 0)
        addSubview(card)

        count.font = UIFontMetrics(forTextStyle: .caption1).scaledFont(for: .systemFont(ofSize: 12, weight: .medium), maximumPointSize: 20)
        count.adjustsFontForContentSizeCategory = true
        count.accessibilityIdentifier = "tour:n"
        title.numberOfLines = 0
        title.accessibilityTraits = .header
        title.accessibilityIdentifier = "tour:title"
        words.numberOfLines = 0
        words.accessibilityIdentifier = "tour:words"
        var sc = UIButton.Configuration.plain()
        sc.baseForegroundColor = .obInk3
        sc.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 10, bottom: 10, trailing: 10)
        sc.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: .systemFont(ofSize: 13, weight: .medium), maximumPointSize: 22)
            return a
        }
        sc.title = "Skip"
        skip = UIButton(configuration: sc, primaryAction: UIAction { [weak self] _ in self?.end(done: false) })
        skip.accessibilityLabel = "Skip the tour"
        skip.accessibilityIdentifier = "tap:tour-skip"
        skip.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        back = obPlain("Back", id: "tap:tour-back") { [weak self] in self?.go(-1) }
        nextB = obDark("Next", id: "tap:tour-next") { [weak self] in self?.go(1) }
        dots = ObDots(count: steps.count)
        dots.accessibilityIdentifier = "tour:dots"

        let top = UIStackView(arrangedSubviews: [count, UIView(), skip])
        top.alignment = .center
        let foot = UIStackView(arrangedSubviews: [dots, UIView(), back, nextB])
        foot.alignment = .center
        foot.spacing = 6
        foot.setCustomSpacing(0, after: foot.arrangedSubviews[1])
        let col = UIStackView(arrangedSubviews: [top, title, words, foot])
        col.axis = .vertical
        col.setCustomSpacing(0, after: top)
        col.setCustomSpacing(5, after: title)
        col.setCustomSpacing(12, after: words)
        col.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(col)
        cardW = card.widthAnchor.constraint(equalToConstant: 320)
        NSLayoutConstraint.activate([
            cardW,
            col.topAnchor.constraint(equalTo: card.topAnchor, constant: 6),
            col.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 18),
            col.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -8),
            col.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -10),
            title.trailingAnchor.constraint(equalTo: col.trailingAnchor, constant: -10),
            words.trailingAnchor.constraint(equalTo: col.trailingAnchor, constant: -10),
        ])
        for v in [col.arrangedSubviews[1], col.arrangedSubviews[2]] { v.translatesAutoresizingMaskIntoConstraints = false }
        accessibilityElements = [card]
        card.accessibilityElements = [count, title, words, back!, nextB!, skip!]

        registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitPreferredContentSizeCategory.self]) { (self: ObTour, _: UITraitCollection) in
            self.paint()
            if self.i >= 0 { self.place(animated: false) }
        }
    }
    required init?(coder: NSCoder) { nil }

    var step: Step { steps[i] }

    // The tour takes every touch: its bubble's, and the practice app's.
    override func point(inside p: CGPoint, with e: UIEvent?) -> Bool { true }
    override func accessibilityPerformEscape() -> Bool { end(done: false); return true }

    override func layoutSubviews() {
        super.layoutSubviews()
        veil.frame = bounds
        if let p = practice {
            p.bounds = CGRect(origin: .zero, size: bounds.size)
            p.center = CGPoint(x: bounds.midX, y: bounds.midY)
        }
    }

    func paint() {
        let tc = traitCollection
        card.layer.borderColor = UIColor.obHair.resolvedColor(with: tc).cgColor
        arrow.fillColor = UIColor.obTourCard.resolvedColor(with: tc).cgColor
        guard i >= 0 else { return }
        let c = step.c.resolvedColor(with: tc)
        ping.strokeColor = c.withAlphaComponent(0.6).cgColor
        count.textColor = c
        dots.on = c
        let tf = UIFontMetrics(forTextStyle: .headline).scaledFont(for: .systemFont(ofSize: 17, weight: .semibold), maximumPointSize: 28)
        title.attributedText = NSAttributedString(string: title.text ?? "", attributes: [.font: tf, .kern: -0.02 * tf.pointSize, .foregroundColor: UIColor.obInk])
        let pf = UIFontMetrics(forTextStyle: .subheadline).scaledFont(for: .systemFont(ofSize: 14), maximumPointSize: 24)
        let ps = NSMutableParagraphStyle()
        ps.minimumLineHeight = pf.pointSize * 1.5
        ps.maximumLineHeight = pf.pointSize * 1.5
        words.attributedText = NSAttributedString(string: words.text ?? "", attributes: [.font: pf, .paragraphStyle: ps, .foregroundColor: UIColor.obInk2,
                                                                                         .baselineOffset: (pf.pointSize * 1.5 - pf.lineHeight) / 4])
    }

    func begin(at first: Int) {
        // krTrIn: the dim comes up over 0.4 s.
        if !Motion.off {
            let a = CABasicAnimation(keyPath: "opacity")
            a.fromValue = 0
            a.duration = 0.4
            a.timingFunction = Ob.caEase
            for l in [dimLayer, edge] { l.add(a, forKey: "in") }
        }
        i = first
        show()
    }

    func go(_ d: Int) {
        if d > 0, step.practice, !practiced { return }
        if d > 0, i == steps.count - 1 { return end(done: true) }
        let n = i + d
        guard n >= 0, n < steps.count else { return }
        if step.practice { stopPractice() }
        i = n
        show()
    }

    /// One step: its tab, its words, then the cut-out and the bubble move
    /// to what it points at.
    func show() {
        let st = step
        print("tour: step \(i + 1) of \(steps.count)")
        if let t = st.tab, tabs.selectedIndex != t {
            tabs.selectedIndex = t
            (tabs.selectedViewController as? UINavigationController)?.popToRootViewController(animated: false)
        }
        count.text = "\(i + 1) of \(steps.count)"
        title.text = st.t
        words.text = st.p
        if st.practice { startPractice() }
        back.isHidden = i == 0
        nextB.configuration?.title = i == steps.count - 1 ? "Done" : "Next"
        nextB.isEnabled = !(st.practice && !practiced)
        paint()
        dots.select(i)
        accessibilityIdentifier = "tour:\(i + 1)"
        // The tab's page lays out first, then the cut-out finds its target.
        tabs.view.layoutIfNeeded()
        DispatchQueue.main.async { [weak self] in self?.place(animated: true, tries: 8) }
        if Shots.screen == "first-tour-auto" {
            // Pictures only: Next after 3.5 s; on the practice the menu is
            // opened for it (a real hold is proved by hand, not here).
            let n = i, practice = st.practice
            DispatchQueue.main.asyncAfter(deadline: .now() + (practice ? 2.5 : 3.5)) { [weak self] in
                guard let self, self.i == n else { return }
                if practice {
                    self.practice?.showMenu()
                    DispatchQueue.main.asyncAfter(deadline: .now() + 3.5) { [weak self] in if self?.i == n { self?.go(1) } }
                } else { self.go(1) }
            }
        }
        if CommandLine.arguments.contains("-measure") {
            let n = i
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                guard let self, self.i == n else { return }
                Shots.measure("tour-\(n + 1)", only: self.card)
            }
        }
    }

    /// What the step points at, in the tour's own coordinates.
    func target() -> (CGRect, CGFloat)? {
        let st = step
        if st.practice, let p = practice { return practiced ? p.menuHole() : p.bandHole() }
        let page = tabs.selectedViewController?.view
        func find(_ id: String, in v: UIView?) -> UIView? {
            guard let v, !v.isHidden, v.alpha > 0.01 else { return nil }
            if v.accessibilityIdentifier == id, v.bounds.width > 0 { return v }
            for s in v.subviews { if let f = find(id, in: s) { return f } }
            return nil
        }
        switch st.tab {
        case 0:
            if let v = find("welcome", in: page) {
                let r = v.convert(v.bounds, to: self)
                if r.minY > 0, r.maxY < bounds.height - 120 { return (r, max(v.layer.cornerRadius, 16)) }
            }
        case 3:
            if let v = find("account:signin", in: page) ?? find("account:profile", in: page) {
                var cell: UIView = v
                while let s = cell.superview, !(cell is UITableViewCell) { cell = s }
                let box = cell is UITableViewCell ? cell : v
                return (box.convert(box.bounds, to: self), 22)
            }
        default: break
        }
        return tabButton(st.tab ?? 0).map { ($0, $0.height / 2) }
    }

    /// The tab bar's button for tab `n`: the view the system draws for its
    /// item, found by its label, or the bar's nth part if the system
    /// draws it some other way.
    func tabButton(_ n: Int) -> CGRect? {
        let bar = tabs.tabBar
        guard let items = bar.items, n < items.count else { return nil }
        let want = items[n].title ?? ""
        var best: UIView?
        func walk(_ v: UIView) {
            if v !== bar, !v.isHidden, v.bounds.width > 20, v.bounds.width < bar.bounds.width / 2,
               v.accessibilityLabel == want || (v.isAccessibilityElement && v.accessibilityLabel?.hasPrefix(want) == true) {
                if best == nil || v.bounds.width * v.bounds.height > best!.bounds.width * best!.bounds.height { best = v }
            }
            v.subviews.forEach(walk)
        }
        walk(bar)
        if let b = best {
            let r = b.convert(b.bounds, to: self)
            return r.insetBy(dx: max(0, (r.width - 96) / 2), dy: 0)
        }
        let r = bar.convert(bar.bounds, to: self)
        let w = r.width / CGFloat(items.count)
        return CGRect(x: r.minX + w * CGFloat(n), y: r.minY, width: w, height: min(r.height, 60))
    }

    /// Moves the cut-out and the bubble to the step's target. Studio pads
    /// the target by 8 points and rounds the hole to its corners plus 8.
    func place(animated: Bool, tries: Int = 0) {
        guard i >= 0 else { return }
        guard let (r0, rad) = target() else {
            if tries > 0 { DispatchQueue.main.asyncAfter(deadline: .now() + 0.06) { [weak self] in self?.place(animated: animated, tries: tries - 1) } }
            return
        }
        let pad: CGFloat = step.practice ? 0 : 8
        let r = r0.insetBy(dx: -pad, dy: -pad)
        let rr = min(rad + pad, r.height / 2, r.width / 2)
        moveHole(to: r, radius: rr, animated: animated && hole != .zero && !Motion.off)
        hole = r
        holeR = rr
        placeCard(near: r, animated: animated)
        startPing()
    }

    func holePath(_ r: CGRect, _ rad: CGFloat) -> CGPath { CGPath(roundedRect: r, cornerWidth: rad, cornerHeight: rad, transform: nil) }

    func moveHole(to r: CGRect, radius: CGFloat, animated: Bool) {
        let all = UIBezierPath(rect: bounds.insetBy(dx: -40, dy: -40))
        all.append(UIBezierPath(cgPath: holePath(r, radius)))
        let dimTo = all.cgPath, edgeTo = holePath(r, radius)
        if animated {
            for (l, to) in [(dimLayer, dimTo), (edge, edgeTo)] {
                let a = CABasicAnimation(keyPath: "path")
                a.fromValue = l.presentation()?.path ?? l.path
                a.toValue = to
                a.duration = 0.55
                a.timingFunction = Ob.caEase
                l.add(a, forKey: "move")
            }
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        dimLayer.path = dimTo
        edge.path = edgeTo
        CATransaction.commit()
    }

    /// krTrPing: a ring 6 points out from the hole, from 98 % at 0.9 to
    /// 104 % and gone by 70 % of every 2 seconds.
    func startPing() {
        ping.removeAllAnimations()
        let r = hole.insetBy(dx: -6, dy: -6)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        ping.frame = r
        ping.path = holePath(CGRect(origin: .zero, size: r.size), holeR + 6)
        ping.opacity = 0
        CATransaction.commit()
        guard !Motion.off else { return }
        let s = CAKeyframeAnimation(keyPath: "transform.scale")
        s.values = [0.98, 1.04, 1.04]
        let o = CAKeyframeAnimation(keyPath: "opacity")
        o.values = [0.9, 0, 0]
        for k in [s, o] { k.keyTimes = [0, 0.7, 1]; k.timingFunctions = [Ob.caEase, Ob.caEase] }
        let g = CAAnimationGroup()
        g.animations = [s, o]
        g.duration = 2
        g.repeatCount = .infinity
        g.beginTime = CACurrentMediaTime() + (hole == .zero ? 0 : 0.55)
        g.fillMode = .backwards
        ping.add(g, forKey: "ping")
    }

    /// Studio's placement: under the target, centred on it and kept 16
    /// points in from the sides; over it if there is no room under. The
    /// arrow points at the target's middle.
    func placeCard(near r: CGRect, animated: Bool) {
        let W = bounds.width, H = bounds.height
        let cw = min(320, W - 32)
        cardW.constant = cw
        card.transform = .identity
        let ch = card.systemLayoutSizeFitting(CGSize(width: cw, height: 0), withHorizontalFittingPriority: .required,
                                              verticalFittingPriority: .fittingSizeLevel).height
        let x = min(max(16, r.midX - cw / 2), W - cw - 16)
        var y = r.maxY + 18, below = true
        if y + ch > H - 16 - safeAreaInsets.bottom * 0.5 { y = max(16 + safeAreaInsets.top, r.minY - ch - 18); below = false }
        card.frame = CGRect(x: x, y: y, width: cw, height: ch)
        card.layoutIfNeeded()
        card.layer.shadowPath = UIBezierPath(roundedRect: card.bounds.insetBy(dx: 20, dy: 20), cornerRadius: 20).cgPath
        let ax = min(cw - 24, max(18, r.midX - x - 6)) + 6
        let ay: CGFloat = below ? 0 : ch
        let d = UIBezierPath()
        d.move(to: CGPoint(x: ax, y: ay - 7))
        d.addLine(to: CGPoint(x: ax + 7, y: ay))
        d.addLine(to: CGPoint(x: ax, y: ay + 7))
        d.addLine(to: CGPoint(x: ax - 7, y: ay))
        d.close()
        arrow.path = d.cgPath
        guard animated, !Motion.off else { card.alpha = 1; return }
        // krTrCard: from 6 points low at 97 %, 0.5 s on --spring, 0.12 s late.
        card.alpha = 0
        card.transform = Motion.moved(0, 6, 0.97)
        let a = UIViewPropertyAnimator(duration: 0.5, timingParameters: Ob.spring)
        a.addAnimations { self.card.alpha = 1; self.card.transform = .identity }
        a.startAnimation(afterDelay: 0.12)
        UIAccessibility.post(notification: .screenChanged, argument: title)
    }

    // MARK: practice

    func practiceWords() {
        let island = (window?.safeAreaInsets.top ?? 0) > 40
        if practiced {
            title.text = "That's Krate's menu"
            words.text = "Close, Restart, Share, what the app can use, and Report. Every app has it, at the top."
        } else {
            title.text = "Krate's menu"
            words.text = island
                ? "While an app runs, Krate's menu is at the top. Touch and hold just under the island to open it. Try it now."
                : "While an app runs, Krate's menu is at the top. Touch and hold the very top of the screen to open it. Try it now."
        }
        paint()
    }

    func startPractice() {
        if practice == nil {
            let p = ObPractice(frame: bounds)
            p.onMenu = { [weak self] in self?.didPractise() }
            insertSubview(p, belowSubview: veil)
            practice = p
            // VoiceOver reaches the sample's top strip too (a double tap
            // there opens the menu, as a hold does).
            accessibilityElements = [card, p.band]
            p.layoutIfNeeded()
            p.enter()
        }
        practiceWords()
    }

    func stopPractice() {
        guard let p = practice else { return }
        practice = nil
        accessibilityElements = [card]
        practiced = false
        UIView.animate(withDuration: Motion.off ? 0 : 0.3, animations: { p.alpha = 0 }, completion: { _ in p.removeFromSuperview() })
    }

    func didPractise() {
        guard step.practice, !practiced else { return }
        practiced = true
        print("tour: practised")
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        nextB.isEnabled = true
        practiceWords()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in self?.place(animated: true) }
    }

    /// Next on the last step, or Skip: the tour fades, Home comes back.
    func end(done: Bool) {
        guard i >= 0 else { return }
        i = -1
        print(done ? "tour: done" : "tour: skipped")
        isUserInteractionEnabled = false
        if tabs.selectedIndex != 0 { tabs.selectedIndex = 0 }
        UIView.animate(withDuration: Motion.off ? 0 : 0.28, delay: 0, options: [], animations: { self.alpha = 0 }) { _ in
            self.removeFromSuperview()
            if done { toast("You're all set. Open a link, or find an app in Discover.", in: self.tabs.view) }
        }
    }
}

extension UIColor {
    static let obOrange = pair(UIColor(hex: 0xe8873f), UIColor(hex: 0xf39c5b))
    static let obTourCard = pair(.white, UIColor(hex: 0x18181c))
}

/// The tour's practice: a sample app, drawn full screen as the Player runs
/// one, with the Player's hold strip at the top (the system's area, then
/// 20 points under it) and the Player's own menu (AppVC.showMenu: one
/// glass bar, five ways, on its 0.86 spring).
final class ObPractice: UIView {
    var onMenu: (() -> Void)?
    let page = UIView(), band = ObBand(), dot = UIView()
    let shade = UIView()
    var glass: UIVisualEffectView!
    var menuShown = false
    let t = UILabel(), s = UILabel(), total = UILabel()
    var rows: [(UIView, UIView, UILabel, UILabel)] = []
    let back = UIView(), backWords = UILabel()

    override init(frame: CGRect) {
        super.init(frame: frame)
        overrideUserInterfaceStyle = .light
        backgroundColor = UIColor(hex: 0xfbfbfd)
        addSubview(page)
        t.text = "Bali trip"
        t.font = .systemFont(ofSize: 28, weight: .bold)
        t.textColor = UIColor(hex: 0x17171a)
        s.text = "4 friends \u{00B7} $1,284"
        s.font = .systemFont(ofSize: 15)
        s.textColor = UIColor(hex: 0x6b6b73)
        page.addSubview(t)
        page.addSubview(s)
        for (c, what, cost) in [(0xf59e0b, "Villa", "$720"), (0x3b82f6, "Scooters", "$136"), (0x10b981, "Dinner", "$94"), (0xa855f7, "Boat day", "$334")] {
            let row = UIView(), d = UIView()
            d.backgroundColor = UIColor(hex: UInt32(c))
            d.layer.cornerRadius = 6
            let l = Ob.text(what, 17, .regular, UIColor(hex: 0x17171a))
            let r = Ob.text(cost, 17, .regular, UIColor(hex: 0x3a3a40))
            r.font = .monospacedDigitSystemFont(ofSize: 17, weight: .regular)
            let line = UIView()
            line.backgroundColor = UIColor(hex: 0xececf0)
            line.tag = 1
            for v in [line, d, l, r] { row.addSubview(v) }
            page.addSubview(row)
            rows.append((row, d, l, r))
        }
        back.backgroundColor = UIColor(hex: 0xdcf5e6)
        back.layer.cornerRadius = 14
        let a = NSMutableAttributedString(string: "You get back ", attributes: [.font: UIFont.systemFont(ofSize: 17), .foregroundColor: UIColor(hex: 0x0f5132)])
        a.append(NSAttributedString(string: "$86", attributes: [.font: UIFont.systemFont(ofSize: 17, weight: .semibold), .foregroundColor: UIColor(hex: 0x0f5132)]))
        backWords.attributedText = a
        back.addSubview(backWords)
        page.addSubview(back)
        page.isAccessibilityElement = true
        page.accessibilityLabel = "A sample app: Trip splitter, Bali trip, 4 friends. You get back $86."

        // The finger's spot: right under the island, at its centre.
        dot.backgroundColor = UIColor(hex: 0x3d6df0, alpha: 0.28)
        dot.layer.borderColor = UIColor(hex: 0x3d6df0, alpha: 0.55).cgColor
        dot.layer.borderWidth = 1.5
        dot.isUserInteractionEnabled = false
        band.accessibilityIdentifier = "tour:band"
        band.isAccessibilityElement = true
        band.accessibilityLabel = "Top of the app"
        band.accessibilityHint = "Touch and hold for Krate's menu"
        band.accessibilityTraits = .button
        band.onActivate = { [weak self] in self?.showMenu() }
        band.onDown = { [weak self] down in self?.press(down) }
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(held(_:)))
        hold.minimumPressDuration = 0.5
        hold.allowableMovement = 14
        band.addGestureRecognizer(hold)
        addSubview(band)
        addSubview(dot)

        shade.backgroundColor = UIColor(white: 0, alpha: 0.12)
        shade.alpha = 0
        shade.isUserInteractionEnabled = false
        addSubview(shade)
        let effect: UIVisualEffect
        if #available(iOS 26.0, *) { effect = UIGlassEffect() } else { effect = UIBlurEffect(style: .systemMaterial) }
        glass = UIVisualEffectView(effect: effect)
        glass.layer.cornerRadius = 26
        glass.clipsToBounds = true
        glass.isUserInteractionEnabled = false
        glass.isHidden = true
        let row = UIStackView()
        row.axis = .horizontal
        row.distribution = .fillEqually
        row.translatesAutoresizingMaskIntoConstraints = false
        for (n, (icon, word)) in [("xmark", "Close"), ("arrow.clockwise", "Restart"), ("square.and.arrow.up", "Share"),
                                  ("checkmark.shield", "Allowed"), ("exclamationmark.bubble", "Report")].enumerated() {
            var c = UIButton.Configuration.plain()
            c.image = UIImage(systemName: icon, withConfiguration: UIImage.SymbolConfiguration(pointSize: 20))
            c.imagePlacement = .top
            c.imagePadding = 6
            var w = AttributedString(word)
            w.font = .systemFont(ofSize: 12)
            c.attributedTitle = w
            c.baseForegroundColor = n == 0 ? .systemRed : .label
            row.addArrangedSubview(UIButton(configuration: c))
        }
        glass.contentView.addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: glass.contentView.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: glass.contentView.trailingAnchor),
            row.topAnchor.constraint(equalTo: glass.contentView.topAnchor),
            row.bottomAnchor.constraint(equalTo: glass.contentView.bottomAnchor),
        ])
        glass.accessibilityIdentifier = "tour:menu"
        glass.isAccessibilityElement = true
        glass.accessibilityLabel = "Krate's menu: Close, Restart, Share, Allowed and Report"
        addSubview(glass)
        accessibilityElements = [band, page]
    }
    required init?(coder: NSCoder) { nil }

    var safeTop: CGFloat { window?.safeAreaInsets.top ?? 20 }

    override func layoutSubviews() {
        super.layoutSubviews()
        let W = bounds.width, px: CGFloat = 20
        page.frame = bounds
        band.frame = CGRect(x: 0, y: 0, width: W, height: safeTop + AppVC.bandBelowSafe)
        Ob.place(t, x: px, y: safeTop + AppVC.bandBelowSafe + 24)
        Ob.place(s, x: px, y: t.frame.maxY + 2)
        var y = s.frame.maxY + 18
        for (row, d, l, r) in rows {
            row.frame = CGRect(x: px, y: y, width: W - 2 * px, height: 52)
            row.subviews.first { $0.tag == 1 }?.frame = CGRect(x: 0, y: 0, width: row.bounds.width, height: 1)
            d.frame = CGRect(x: 0, y: 20, width: 12, height: 12)
            Ob.place(l, x: 24, y: 15)
            let rf = Ob.place(r, x: 0, y: 15)
            r.frame.origin.x = row.bounds.width - rf.width
            y = row.frame.maxY
        }
        let bf = backWords.sizeThatFits(CGSize(width: 500, height: 100))
        back.frame = CGRect(x: px, y: y + 14, width: W - 2 * px, height: ceil(bf.height) + 28)
        backWords.frame = CGRect(x: 16, y: 14, width: ceil(bf.width), height: ceil(bf.height))
        dot.bounds = CGRect(x: 0, y: 0, width: 34, height: 34)
        dot.layer.cornerRadius = 17
        dot.center = CGPoint(x: W / 2, y: safeTop + AppVC.bandBelowSafe / 2)
        shade.frame = bounds
        let mw = min(W - 32, 380), top = safeTop + AppVC.bandBelowSafe + 6
        glass.frame = CGRect(x: (W - mw) / 2, y: top, width: mw, height: 80)
    }

    /// The hold strip's middle, where a finger can land: a pill around the
    /// dot, as wide as the island's neighbourhood.
    func bandHole() -> (CGRect, CGFloat) {
        let c = dot.center
        let r = CGRect(x: c.x - 90, y: c.y - 24, width: 180, height: 48)
        return (convert(r, to: superview), 24)
    }
    func menuHole() -> (CGRect, CGFloat) {
        (convert(glass.frame.insetBy(dx: -8, dy: -8), to: superview), 34)
    }

    func enter() {
        // The sample opens as an app does: up from 3 % low and in.
        Motion.play(self, 0.45, Ob.ease, from: { $0.alpha = 0; $0.transform = Motion.moved(0, 18, 0.97) })
        breathe()
    }

    /// The dot breathes until a finger comes.
    func breathe() {
        guard !Motion.off else { return }
        let k = CAKeyframeAnimation(keyPath: "transform.scale")
        k.values = [1, 1.18, 1]
        k.keyTimes = [0, 0.5, 1]
        k.timingFunctions = [CAMediaTimingFunction(name: .easeInEaseOut), CAMediaTimingFunction(name: .easeInEaseOut)]
        k.duration = 1.6
        k.repeatCount = .infinity
        dot.layer.add(k, forKey: "breathe")
    }

    /// A finger down on the strip: the dot comes under it and grows; let
    /// go early and it settles back.
    func press(_ down: Bool) {
        guard !menuShown else { return }
        if down {
            dot.layer.removeAnimation(forKey: "breathe")
            UIView.animate(withDuration: Motion.off ? 0 : 0.5, delay: 0, options: [.beginFromCurrentState, .curveEaseOut]) {
                self.dot.transform = CGAffineTransform(scaleX: 1.5, y: 1.5)
                self.dot.backgroundColor = UIColor(hex: 0x3d6df0, alpha: 0.4)
            }
        } else {
            UIView.animate(withDuration: Motion.off ? 0 : 0.25, delay: 0, options: [.beginFromCurrentState]) {
                self.dot.transform = .identity
                self.dot.backgroundColor = UIColor(hex: 0x3d6df0, alpha: 0.28)
            } completion: { _ in if !self.menuShown { self.breathe() } }
        }
    }

    @objc func held(_ g: UILongPressGestureRecognizer) {
        if g.state == .began { showMenu() }
    }

    /// AppVC.showMenu, drawn: the glass slides down from above the screen
    /// on the 0.86 spring (glass that fades in is not drawn), the page
    /// dims 12 %, and the dot lifts.
    func showMenu() {
        guard !menuShown else { return }
        menuShown = true
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        // The sample app is light; Krate's menu over it follows the phone.
        glass.overrideUserInterfaceStyle = superview?.traitCollection.userInterfaceStyle ?? .unspecified
        glass.isHidden = false
        glass.transform = CGAffineTransform(translationX: 0, y: -(glass.frame.minY + 90))
        UIView.animate(withDuration: Motion.off ? 0 : 0.32, delay: 0, usingSpringWithDamping: 0.86, initialSpringVelocity: 0) {
            self.glass.transform = .identity
        }
        UIView.animate(withDuration: Motion.off ? 0 : 0.25) { self.shade.alpha = 1 }
        UIView.animate(withDuration: Motion.off ? 0 : 0.4, delay: 0.1, options: []) {
            self.dot.alpha = 0
            self.dot.transform = CGAffineTransform(scaleX: 1.9, y: 1.9)
        }
        accessibilityElements = [glass!, page]
        UIAccessibility.post(notification: .layoutChanged, argument: glass)
        print("tour: menu shown")
        onMenu?()
    }
}

/// The practice's hold strip: it says when a finger is down, and VoiceOver
/// can open the menu from it with a double tap.
final class ObBand: UIView {
    var onDown: ((Bool) -> Void)?
    var onActivate: (() -> Void)?
    override func touchesBegan(_ t: Set<UITouch>, with e: UIEvent?) { super.touchesBegan(t, with: e); onDown?(true) }
    override func touchesEnded(_ t: Set<UITouch>, with e: UIEvent?) { super.touchesEnded(t, with: e); onDown?(false) }
    override func touchesCancelled(_ t: Set<UITouch>, with e: UIEvent?) { super.touchesCancelled(t, with: e); onDown?(false) }
    override func accessibilityActivate() -> Bool { onActivate?(); return true }
}
