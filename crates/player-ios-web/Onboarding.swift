// The first run: Krate Studio's welcome card, on the phone.
//
// Studio's welcome (studio/ui/redesign.js, the kr-ob card; redesign.css,
// .kr-ob*, .kr-pv*, .kr-ts*, .kr-dots) is the design. The same card over
// the blurred Home, the same close X, mark, two-line headline and one line,
// the same preview window playing four scenes on a loop with the dots
// following, and the same footer: Skip, the dots, the dark pill. The words
// are the phone's: what a Player does is open apps people send.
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

// MARK: - Scene 1: a friend's link arrives, and a finger taps it

final class ObChatScene: ObScene {
    let avatar = UIView(), initial = Ob.text("M", 10, .semibold, .white), name = Ob.text("Maya", 8, .regular, .obInk3)
    let typing = ObBubble(), dots = [UIView(), UIView(), UIView()]
    let said1 = ObBubble(), words = Ob.text("Made us a splitter for Bali", 10.5, .regular, .obInk, lines: 2)
    let card = ObBubble(), icon = Ob.doc(height: 24)
    let title = Ob.text("Trip splitter", 10.5, .semibold, .obInk), sub = Ob.text("Opens in Krate", 8.5, .regular, .obInk3)
    let ripple = UIView()
    let grad = CAGradientLayer()
    override var seconds: TimeInterval { 3.4 }
    override var said: String { "A friend sends a Trip splitter link in a chat, and you tap it" }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .obSurface
        grad.colors = [UIColor(hex: 0xf59e0b).cgColor, UIColor(hex: 0xee7cad).cgColor]
        grad.startPoint = CGPoint(x: 0, y: 0)
        grad.endPoint = CGPoint(x: 1, y: 1)
        avatar.layer.addSublayer(grad)
        avatar.clipsToBounds = true
        avatar.addSubview(initial)
        initial.textAlignment = .center
        typing.fill = .obSurface3
        for (d, c) in zip(dots, [UIColor.obAccent, .obViolet, .obPink]) { d.backgroundColor = c; typing.addSubview(d) }
        said1.fill = .obSurface3
        said1.addSubview(words)
        card.fill = .obSurface2
        card.stroke = .obHair
        for v in [icon, title, sub] { card.addSubview(v) }
        ripple.backgroundColor = UIColor.obAccent.withAlphaComponent(0.22)
        for v in [avatar, name, typing, said1, card, ripple] { addSubview(v) }
    }
    required init?(coder: NSCoder) { nil }

    override func lay(_ size: CGSize) {
        let s = size.width
        let d = 22 * u
        avatar.frame = CGRect(x: (s - d) / 2, y: 26 * u, width: d, height: d)
        avatar.layer.cornerRadius = d / 2
        grad.frame = avatar.bounds
        initial.font = Ob.font(10 * u, .semibold)
        initial.frame = avatar.bounds
        name.font = Ob.font(8 * u)
        let nf = Ob.place(name, x: 0, y: 0)
        name.frame.origin = CGPoint(x: (s - nf.width) / 2, y: avatar.frame.maxY + 3 * u)
        let top = name.frame.maxY + 10 * u
        // the typing dots: Studio's .kr-kdots, 14 14 14 5, three 6 px dots
        typing.radii = (14 * u, 14 * u, 14 * u, 5 * u)
        typing.frame = CGRect(x: 10 * u, y: top, width: 46 * u, height: 26 * u)
        let dd = 5.5 * u, gap = 4.5 * u, x0 = (typing.bounds.width - 3 * dd - 2 * gap) / 2
        for (i, v) in dots.enumerated() {
            v.bounds = CGRect(x: 0, y: 0, width: dd, height: dd)
            v.center = CGPoint(x: x0 + dd / 2 + CGFloat(i) * (dd + gap), y: typing.bounds.midY)
            v.layer.cornerRadius = dd / 2
        }
        // the friend's words: an incoming bubble, Studio's .kr-pv-u turned
        words.font = Ob.font(10.5 * u)
        let wf = Ob.place(words, x: 10 * u, y: 6.5 * u, maxW: 120 * u)
        said1.radii = (12 * u, 12 * u, 12 * u, 4 * u)
        said1.frame = CGRect(x: 10 * u, y: top, width: wf.width + 20 * u, height: wf.height + 13 * u)
        // the link: Studio's .kr-pv-lk
        card.radii = (12 * u, 12 * u, 12 * u, 12 * u)
        card.frame = CGRect(x: 10 * u, y: said1.frame.maxY + 6 * u, width: 132 * u, height: 40 * u)
        icon.bounds = CGRect(x: 0, y: 0, width: 24 * u * 81 / 120, height: 24 * u)
        icon.frame.origin = CGPoint(x: 9 * u, y: 8 * u)
        title.font = Ob.font(10.5 * u, .semibold)
        sub.font = Ob.font(8.5 * u)
        let tf = Ob.place(title, x: icon.frame.maxX + 8 * u, y: 0)
        let sf = Ob.place(sub, x: tf.minX, y: 0)
        let h = tf.height + 1 * u + sf.height
        title.frame.origin.y = (card.bounds.height - h) / 2
        sub.frame.origin.y = title.frame.maxY + 1 * u
        let r = 34 * u
        ripple.bounds = CGRect(x: 0, y: 0, width: r, height: r)
        ripple.layer.cornerRadius = r / 2
        ripple.center = CGPoint(x: card.frame.minX + card.bounds.width * 0.62, y: card.frame.midY)
    }

    override func reset() {
        for v in [typing, said1, card] { v.alpha = 0; v.transform = CGAffineTransform(translationX: 0, y: 6) }
        ripple.alpha = 0
        ripple.transform = CGAffineTransform(scaleX: 0.4, y: 0.4)
        for d in dots { d.layer.removeAllAnimations() }
    }
    override func last() {
        typing.alpha = 0
        for v in [said1, card] { v.alpha = 1; v.transform = .identity }
        ripple.alpha = 0
    }
    override func play(_ c: ObClock) {
        // The dots arrive the way Studio's do (krItIn, 0.4 s) and squash
        // (krSq, 1.15 s on --ease, each 0.14 s after the last).
        c.arrive(typing, delay: 0.3, seconds: 0.4, dy: 4)
        for (i, d) in dots.enumerated() {
            let k = CAKeyframeAnimation(keyPath: "transform")
            let up = CATransform3DScale(CATransform3DMakeTranslation(0, -4.5 * u, 0), 0.88, 1.12, 1)
            let squash = CATransform3DMakeScale(1.18, 0.84, 1)
            k.values = [CATransform3DIdentity, up, squash, CATransform3DIdentity, CATransform3DIdentity].map { NSValue(caTransform3D: $0) }
            k.keyTimes = [0, 0.22, 0.44, 0.62, 1]
            k.timingFunctions = Array(repeating: Ob.caEase, count: 4)
            k.duration = 1.15
            k.repeatCount = .infinity
            k.beginTime = CACurrentMediaTime() + Double(i) * 0.14
            d.layer.add(k, forKey: "krSq")
        }
        c.at(1.3) { [self] in
            c.run(0.2, Ob.ease) { self.typing.alpha = 0 }
            c.arrive(said1, delay: 0.05)
        }
        c.arrive(card, delay: 1.9)
        // The finger: a ring grows under it, the card presses in, the ring lifts.
        c.run(0.4, Ob.ease, delay: 2.55) { [self] in ripple.alpha = 1; ripple.transform = .identity }
        c.run(0.15, Ob.ease, delay: 2.7) { [self] in card.transform = CGAffineTransform(scaleX: 0.97, y: 0.97) }
        c.run(0.2, Ob.ease, delay: 2.9) { [self] in card.transform = .identity }
        c.run(0.35, Ob.ease, delay: 2.95) { [self] in ripple.alpha = 0; ripple.transform = CGAffineTransform(scaleX: 1.3, y: 1.3) }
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
    let name = Ob.text("Trip splitter", 11.5, .medium, .obInk), sub = Ob.text("Opening", 9.5, .regular, .obInk3)
    override var seconds: TimeInterval { 2.6 }
    override var said: String { "Krate opens Trip splitter, its three layers stacking one after another" }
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
    let card = ObBubble(), icon = Ob.doc(height: 20)
    let head = Ob.text("\u{201C}Trip splitter\u{201D} wants to:", 9.5, .semibold, .obInk)
    var rows: [(UIView, UIView, UILabel, UILabel)] = []
    let allow = UIView(), allowWords = Ob.text("Allow and open", 9.5, .semibold, .obBg)
    var ticks: [CAShapeLayer] = []
    override var seconds: TimeInterval { 3 }
    override var said: String { "Trip splitter asks first: keep its own data, and share with your group. Allow and open" }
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
        for (what, why) in [("Keep its own data", "Saves your trips on this phone"), ("Share with your group", "Sends the totals to your friends")] {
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
        icon.bounds = CGRect(x: 0, y: 0, width: 20 * u * 81 / 120, height: 20 * u)
        icon.frame.origin = CGPoint(x: pad, y: pad)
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

/// Studio's trip splitter (.kr-ts): a useful app, drawn, not a picture.
/// Its own light colours in either mode, as on Studio's phone.
final class ObAppScene: ObScene {
    let t = Ob.text("Bali trip", 10.5, .semibold, UIColor(hex: 0x17171a))
    let s = Ob.text("4 friends \u{00B7} $1,284", 7.5, .regular, UIColor(hex: 0x6b6b73))
    var rows: [(UIView, UIView, UILabel, UILabel)] = []
    let back = UIView(), backWords = UILabel()
    let shade = UIView(), glass = UIView(), ring = UIView()
    var items: [(UIImageView, UILabel)] = []
    override var seconds: TimeInterval { 4.6 }
    override var said: String { "Trip splitter running. Touch and hold the top for Krate's menu: Close, Restart, Share, Allowed and Report" }
    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = UIColor(hex: 0xfbfbfd)
        overrideUserInterfaceStyle = .light
        addSubview(t)
        addSubview(s)
        for (c, what, cost) in [(0xf59e0b, "Villa", "$720"), (0x3b82f6, "Scooters", "$136"), (0x10b981, "Dinner", "$94"), (0xa855f7, "Boat day", "$334")] {
            let row = UIView(), dot = UIView()
            dot.backgroundColor = UIColor(hex: UInt32(c))
            let l = Ob.text(what, 8, .regular, UIColor(hex: 0x17171a)), r = Ob.text(cost, 8, .regular, UIColor(hex: 0x3a3a40))
            r.font = .monospacedDigitSystemFont(ofSize: 8, weight: .regular)
            let line = UIView()
            line.backgroundColor = UIColor(hex: 0xececf0)
            line.tag = 1
            for v in [line, dot, l, r] { row.addSubview(v) }
            addSubview(row)
            rows.append((row, dot, l, r))
        }
        back.backgroundColor = UIColor(hex: 0xdcf5e6)
        back.addSubview(backWords)
        addSubview(back)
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
        let w = size.width, k = 1.2 * u, px = 9 * k
        t.font = Ob.font(10.5 * k, .semibold)
        s.font = Ob.font(7.5 * k)
        Ob.place(t, x: px, y: 24 * u)
        Ob.place(s, x: px, y: t.frame.maxY + 1 * k)
        var y = s.frame.maxY + 6 * k
        for (row, dot, l, r) in rows {
            l.font = Ob.font(8 * k)
            r.font = .monospacedDigitSystemFont(ofSize: 8 * k, weight: .regular)
            let lh = ceil(l.font.lineHeight)
            row.frame = CGRect(x: px, y: y, width: w - 2 * px, height: lh + 8 * k)
            row.subviews.first { $0.tag == 1 }?.frame = CGRect(x: 0, y: 0, width: row.bounds.width, height: 1)
            dot.frame = CGRect(x: 0, y: (row.bounds.height - 7 * k) / 2, width: 7 * k, height: 7 * k)
            dot.layer.cornerRadius = 3.5 * k
            Ob.place(l, x: 12 * k, y: 4 * k)
            let rf = Ob.place(r, x: 0, y: 4 * k)
            r.frame.origin.x = row.bounds.width - rf.width
            y = row.frame.maxY
        }
        let f = Ob.font(7.5 * k), fb = Ob.font(7.5 * k, .semibold)
        let a = NSMutableAttributedString(string: "You get back ", attributes: [.font: f, .foregroundColor: UIColor(hex: 0x0f5132)])
        a.append(NSAttributedString(string: "$86", attributes: [.font: fb, .foregroundColor: UIColor(hex: 0x0f5132)]))
        backWords.attributedText = a
        let bf = backWords.sizeThatFits(CGSize(width: 500, height: 100))
        back.frame = CGRect(x: px, y: y + 6 * k, width: w - 2 * px, height: ceil(bf.height) + 12 * k)
        back.layer.cornerRadius = 8 * k
        backWords.frame = CGRect(x: 7 * k, y: 6 * k, width: ceil(bf.width), height: ceil(bf.height))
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
            for (k, b) in self.bars.enumerated() { b.backgroundColor = k == i ? .obInk : .obLineStrong }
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

/// The first run: Studio's welcome card over the blurred Home. The tabs
/// sit under it from the first frame (the window's root is this, set
/// before the window shows), so closing it shows Home already there: the
/// card leaves as Studio's does and the tabs become the window's root
/// with nothing redrawn.
final class OnboardingVC: UIViewController {
    let tabs: UIViewController
    /// Called once the card is gone: the scene makes the tabs its root.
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
    var step = 0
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
        view.backgroundColor = .kBg
        addChild(tabs)
        tabs.view.frame = view.bounds
        tabs.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(tabs.view)
        tabs.didMove(toParent: self)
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
            shadow.widthAnchor.constraint(equalTo: view.widthAnchor, constant: -48).withPriority(.defaultHigh),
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
        if Shots.screen == "first-signin" { show(signIn(), slide: false); step = 1 }

        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (self: OnboardingVC, _: UITraitCollection) in self.restyle() }
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: OnboardingVC, _: UITraitCollection) in
            self.card.layer.borderColor = UIColor.obHair.resolvedColor(with: self.traitCollection).cgColor
        }
        card.layer.borderColor = UIColor.obHair.resolvedColor(with: traitCollection).cgColor
        NotificationCenter.default.addObserver(forName: .kAccount, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.step == 1, Account.shared.signedIn else { return }
                self.welcomed()
            }
        }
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
        // Only the welcome plays it (a first run opened on the sign-in has
        // the preview out of the window, never laid out).
        if step == 0 { preview?.start() }
        UIAccessibility.post(notification: .screenChanged, argument: headlines.first?.0)
        if CommandLine.arguments.contains("-measure") {
            // the card's own views: Home under the blur is measured on its own pages
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in Shots.measure(Shots.screen ?? "first", only: self?.card) }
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

    // MARK: the card's two faces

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

    /// The welcome: the mark, "Tap a link. / Get the app.", one line, the
    /// preview and the footer.
    func welcome() -> UIView {
        let h = headline("Tap a link.\nGet the app.")
        let s = subtitle("Apps people send you open right here, with nothing to install.")
        let pv = ObPreview()
        let d = ObDots(count: 4)
        pv.onScene = { [weak d] i in d?.select(i) }
        preview = pv
        dots = d
        pv.heightAnchor.constraint(equalToConstant: wide ? 236 : 216).isActive = true
        let skip = obPlain("Skip", id: "tap:ob-skip") { [weak self] in self?.leave() }
        let go = obDark("Get started", id: "tap:ob-go") { [weak self] in self?.started() }
        self.skip = skip
        self.go = go
        let f = UIStackView()
        f.alignment = .center
        footer = f
        let col = UIStackView(arrangedSubviews: [mark(), h, s, pv, f])
        col.axis = .vertical
        col.alignment = .center
        col.setCustomSpacing(14, after: col.arrangedSubviews[0])
        col.setCustomSpacing(10, after: h)
        col.setCustomSpacing(22, after: s)
        col.setCustomSpacing(18, after: pv)
        for v in [h, pv, f] { v.widthAnchor.constraint(equalTo: col.widthAnchor).isActive = true }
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
            // a 1fr auto 1fr grid: the dots sit in the card's middle
            NSLayoutConstraint.activate([dots.centerXAnchor.constraint(equalTo: f.centerXAnchor), dots.centerYAnchor.constraint(equalTo: mid.centerYAnchor),
                                         mid.heightAnchor.constraint(equalToConstant: 6), mid.widthAnchor.constraint(greaterThanOrEqualToConstant: 54)])
            skip.setContentHuggingPriority(.required, for: .horizontal)
            go.setContentHuggingPriority(.required, for: .horizontal)
            mid.setContentHuggingPriority(.defaultLow, for: .horizontal)
        }
        dots.select(max(0, preview?.at ?? 0))
    }

    /// The sign-in, in the same card: optional, and Not now leaves.
    func signIn() -> UIView {
        let h = headline("Your apps,\non every device.")
        let s = subtitle("Sign in to publish apps you make and find them on all your devices. Opening apps never needs an account.")
        let buttons = obSignInWays { [weak self] in
            guard let self, self.view.window != nil else { return }
            UIView.animate(withDuration: Motion.off ? 0 : 0.3) { self.view.layoutIfNeeded() }
        }
        let quiet = obPlain("Not now", id: "tap:ob-notnow") { [weak self] in self?.leave() }
        let col = UIStackView(arrangedSubviews: [mark(), h, s, buttons, quiet])
        col.axis = .vertical
        col.alignment = .center
        col.setCustomSpacing(14, after: col.arrangedSubviews[0])
        col.setCustomSpacing(10, after: h)
        col.setCustomSpacing(22, after: s)
        col.setCustomSpacing(8, after: buttons)
        for v in [h, buttons, quiet] { v.widthAnchor.constraint(equalTo: col.widthAnchor).isActive = true }
        s.widthAnchor.constraint(lessThanOrEqualToConstant: 380).isActive = true
        s.widthAnchor.constraint(equalTo: col.widthAnchor).withPriority(.defaultHigh).isActive = true
        Motion.obUp(buttons, delay: 0.3)
        Motion.obUp(quiet, delay: 0.4)
        return col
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

    /// Get started: the sign-in, unless they are signed in already.
    func started() {
        if Account.shared.signedIn { return leave() }
        step = 1
        preview?.stop()
        show(signIn(), slide: true)
        print("first: sign-in")
    }

    /// Signed in from the card: Studio's done mark, then Home.
    func welcomed() {
        guard step == 1 else { return }
        step = 2
        let mark = doneMark(side: 64)
        let said = label("You're signed in", .title3, .semibold, align: .center)
        let box = UIStackView(arrangedSubviews: [mark, said])
        box.axis = .vertical
        box.alignment = .center
        box.spacing = 16
        box.isLayoutMarginsRelativeArrangement = true
        box.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 40, leading: 0, bottom: 40, trailing: 0)
        show(box, slide: true)
        Motion.lgIn(said, delay: 0.3)
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.4) { [weak self] in self?.leave() }
    }

    /// The card leaves as Studio's does (krWelCardOut and krWelOut, 0.28 s
    /// on --ease), then the tabs under it become the window's root.
    func leave() {
        guard !leaving else { return }
        leaving = true
        Settings.onboarded = true
        print("first: done")
        if let p = presentedViewController {
            p.dismiss(animated: true) { [weak self] in self?.leaving = false; self?.leave() }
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
        blurTo(0, seconds: Motion.off ? 0 : 0.28) { [weak self] in self?.hand() }
    }

    /// Gives the tabs to the window: taken out from under the card and made
    /// its root in one turn of the run loop, so no frame shows between.
    func hand() {
        if let a = blurAnimator { a.stopAnimation(true); blurAnimator = nil }
        blur.effect = nil
        tabs.view.accessibilityElementsHidden = false
        tabs.willMove(toParent: nil)
        tabs.view.removeFromSuperview()
        tabs.removeFromParent()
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

/// The ways to sign in, drawn by the app's one shared sign-in component
/// (the same as the Account tab's): the card only places it. `refit` is
/// called when its height changes, so the card follows.
@MainActor func obSignInWays(refit: @escaping () -> Void) -> UIView {
    let b = SignInButtons.make()
    b.onChange = refit
    return b
}

extension UIViewPropertyAnimator {
    @discardableResult func then(_ f: (UIViewPropertyAnimator) -> Void) -> UIViewPropertyAnimator { f(self); return self }
}
