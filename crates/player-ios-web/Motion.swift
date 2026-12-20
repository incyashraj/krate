// The Player's motion, named once and used everywhere (IC-1015): a press,
// content arriving, a crossfade, a card springing in, a toast, the gallery's
// zoom, the tab icon's bounce, and the haptics that go with them.
//
// Every curve and shape is Krate Studio's (studio/ui/redesign.css): --ease
// and --spring, `.btn:active { transform: scale(0.97) }` over 0.2 s,
// krRv's 14 point rise, krPopIn2's spring from 96%, krLgPop's from 60%.
// Studio's web durations are timed for a phone here: nothing runs past
// 0.35 s but the stacking mark that opens an app, nothing blocks a tap,
// and with Reduce Motion on a change crossfades or simply happens.

import UIKit

extension Motion {
    /// `.btn:active`: transform 0.2 s on --ease.
    static let quick: TimeInterval = 0.2
    /// `.bigbar-row .send:active`: back on --spring over 0.3 s.
    static let settle: TimeInterval = 0.3
    /// krPaneIn, krPopIn2 and krRv at a phone's pace.
    static let enter: TimeInterval = 0.35
    /// krViewIn: a crossfade.
    static let fade: TimeInterval = 0.25
    /// Between one arriving row and the next, down the page.
    static let step: TimeInterval = 0.035
    /// `.btn:active` and krPopIn: 97%.
    static let pressedScale: CGFloat = 0.97

    /// One animator that never holds a tap back.
    @discardableResult
    static func run(_ seconds: TimeInterval, _ timing: UITimingCurveProvider, delay: TimeInterval = 0,
                    _ change: @escaping () -> Void, done: (() -> Void)? = nil) -> UIViewPropertyAnimator {
        let a = UIViewPropertyAnimator(duration: seconds, timingParameters: timing)
        a.isUserInteractionEnabled = true
        a.addAnimations(change)
        if let done { a.addCompletion { _ in done() } }
        a.startAnimation(afterDelay: delay)
        return a
    }

    // MARK: press

    /// A finger on it: down to 97% on --ease, back on --spring.
    static func held(_ v: UIView, _ down: Bool) {
        guard !off else { return }
        let to: CGAffineTransform = down ? CGAffineTransform(scaleX: pressedScale, y: pressedScale) : .identity
        guard v.transform != to else { return }
        run(down ? quick : settle, down ? ease : spring) { v.transform = to }
    }

    /// Any button or control: it presses with the finger, and the main ones
    /// (Open, sign in, Try again) give a light tap as they go.
    static func press(_ c: UIControl, scaling target: UIView? = nil, haptic: Bool = false) {
        let v = target ?? c
        c.addAction(UIAction { [weak v] _ in if let v { held(v, true) } }, for: [.touchDown, .touchDragEnter])
        c.addAction(UIAction { [weak v] _ in if let v { held(v, false) } },
                    for: [.touchUpInside, .touchUpOutside, .touchCancel, .touchDragExit])
        // On touch up, never on primaryActionTriggered: a control's own
        // events stay as its code set them (the store tour asks which one a
        // button answers to, and a handler here would change the answer).
        if haptic { c.addAction(UIAction { _ in Haptic.tap() }, for: .touchUpInside) }
    }

    /// Buttons a system configuration made (an empty or offline state's
    /// Try again), found and pressed once each.
    static func pressButtons(in v: UIView) {
        for s in v.subviews {
            if let b = s as? UIButton, b.tag != pressedTag {
                b.tag = pressedTag
                press(b, haptic: true)
            }
            pressButtons(in: s)
        }
    }
    static let pressedTag = 0x4B70

    // MARK: arriving

    /// krRv: content arrives 14 points low and clear, then settles, one
    /// after another down the page. A skeleton's picture (`ghost`) fades
    /// out under it, so the wait crossfades into the page.
    static func cascade(_ views: [UIView], ghost: UIView? = nil) {
        if let ghost {
            run(fade, ease, { ghost.alpha = 0 }, done: { ghost.removeFromSuperview() })
        }
        guard let w = views.first(where: { $0.window != nil })?.window else { return }
        var placed: [(view: UIView, at: CGRect)] = []
        for v in views where v.window != nil && !v.isHidden {
            let f = v.convert(v.bounds, to: w)
            if f.height > 0 && f.intersects(w.bounds) { placed.append((v, f)) }
        }
        placed.sort { a, b in abs(a.at.minY - b.at.minY) > 4 ? a.at.minY < b.at.minY : a.at.minX < b.at.minX }
        let shown = placed.map { $0.view }
        print("arrive: \(shown.count) of \(views.count)\(ghost == nil ? "" : ", skeleton fading")")
        // The starting place is set outside any animation already running
        // (a tab's own crossfade calls viewIsAppearing inside one), and the
        // rise starts on the next turn of the run loop, after it.
        UIView.performWithoutAnimation {
            for v in shown {
                v.alpha = 0
                if !off { v.transform = CGAffineTransform(translationX: 0, y: 14) }
            }
        }
        DispatchQueue.main.async {
            for (i, v) in shown.enumerated() {
                run(off ? fade : enter, ease, delay: Double(min(i, 7)) * step) { v.alpha = 1; v.transform = .identity }
            }
        }
    }

    /// A picture of what is on screen now, laid over it, to fade away
    /// once the real thing lands.
    static func ghost(of v: UIView?, in space: UIView) -> UIView? {
        guard let v, v.window != nil, let pic = v.snapshotView(afterScreenUpdates: false) else { return nil }
        pic.frame = v.convert(v.bounds, to: space)
        pic.isUserInteractionEnabled = false
        space.addSubview(pic)
        return pic
    }

    /// krViewIn: one state of a view crossfades into the next. Allowed with
    /// Reduce Motion: nothing moves.
    static func crossfade(_ v: UIView, seconds: TimeInterval = 0.25, _ change: @escaping () -> Void) {
        guard v.window != nil else { return change() }
        UIView.transition(with: v, duration: seconds, options: [.transitionCrossDissolve, .allowUserInteraction, .beginFromCurrentState], animations: change)
    }

    /// krPopIn2: a card springs in from 96%, 4 points high.
    static func springIn(_ v: UIView, delay: TimeInterval = 0) {
        guard v.window != nil else { return }
        if off {
            v.alpha = 0
            run(fade, ease, delay: delay) { v.alpha = 1 }
            return
        }
        UIView.performWithoutAnimation { v.alpha = 0; v.transform = moved(0, -4, 0.96) }
        run(enter, spring, delay: delay) { v.alpha = 1; v.transform = .identity }
    }

    /// krLgPop at a phone's pace: a picture springs up from 60%.
    static func popUp(_ v: UIView, delay: TimeInterval = 0) {
        if off {
            v.alpha = 0
            run(fade, ease, delay: delay) { v.alpha = 1 }
            return
        }
        UIView.performWithoutAnimation { v.alpha = 0; v.transform = CGAffineTransform(scaleX: 0.6, y: 0.6) }
        run(enter, spring, delay: delay) { v.alpha = 1; v.transform = .identity }
    }

    // MARK: toast

    /// A small word that slides down from the top on --spring, waits, and
    /// slides back up by itself.
    static func toast(_ v: UIView, stay: TimeInterval = 2.2) {
        v.superview?.layoutIfNeeded()
        let away = CGAffineTransform(translationX: 0, y: -(v.frame.maxY + 12))
        if off {
            v.alpha = 0
            run(fade, ease) { v.alpha = 1 }
            run(fade, ease, delay: fade + stay, { v.alpha = 0 }, done: { v.removeFromSuperview() })
            return
        }
        v.transform = away
        run(enter, spring) { v.transform = .identity }
        run(settle, ease, delay: enter + stay, { v.transform = away; v.alpha = 0 }, done: { v.removeFromSuperview() })
    }

    // MARK: retrying

    /// Try again's arrow turns while the retry is out; one turn is 0.8 s.
    static let turn: CFTimeInterval = 0.8
    /// The symbol a button draws (a configured button keeps its own image
    /// view, which `imageView` does not always hand back).
    static func symbol(in v: UIView) -> UIImageView? {
        if let i = v as? UIImageView, i.image?.isSymbolImage == true { return i }
        for s in v.subviews { if let i = symbol(in: s) { return i } }
        return nil
    }
    /// The arrows turning now. A configured button redraws its image view
    /// when its press lets go, which drops the view's animations: the turn
    /// is kept here and put back, in step, until the retry answers.
    static var turns: [ObjectIdentifier: Turn] = [:]
    static func spin(_ v: UIView?) {
        guard let v, !off, turns[ObjectIdentifier(v)] == nil else { return }
        let t = Turn(v)
        turns[ObjectIdentifier(v)] = t
        t.add(.infinity)
    }
    /// The retry answered: the arrow finishes the turn it is on, at least
    /// one, and stops upright.
    static func stopSpin(in v: UIView) {
        if let t = turns.removeValue(forKey: ObjectIdentifier(v)) {
            t.add(Float(max(1, ((CACurrentMediaTime() - t.begin) / turn).rounded(.up))))
        }
        for s in v.subviews { stopSpin(in: s) }
    }
    static func spinning(_ v: UIView) -> Bool {
        turns[ObjectIdentifier(v)] != nil || v.subviews.contains { spinning($0) }
    }

    // MARK: tabs

    /// A tab picked: a selection tap, and its icon bounces once (iOS 17's
    /// symbol bounce).
    static func tab(_ tabs: UITabBarController) {
        Haptic.pick()
        // -nobounce: the proof's control film, the bar as the system draws it.
        guard !off, !CommandLine.arguments.contains("-nobounce") else { return }
        // iOS 26 draws each icon twice, once under the glass lens in the
        // selected colour and once outside it: both bounce together.
        for icon in tabIcons(tabs, tabs.selectedIndex) { icon.addSymbolEffect(.bounce, options: .nonRepeating) }
    }

    /// The selected tab's drawn symbol: the bar's symbol images, the one
    /// nearest the tab's share of the bar's width.
    static func tabIcon(_ tabs: UITabBarController, _ index: Int) -> UIImageView? { tabIcons(tabs, index).last }
    static func tabIcons(_ tabs: UITabBarController, _ index: Int) -> [UIImageView] {
        let bar = tabs.tabBar
        var icons: [UIImageView] = []
        func walk(_ v: UIView) {
            for s in v.subviews where !s.isHidden && s.alpha > 0.01 {
                if let iv = s as? UIImageView, iv.image?.isSymbolImage == true, iv.bounds.width > 8, iv.bounds.width < 64 { icons.append(iv) }
                walk(s)
            }
        }
        walk(bar)
        let n = max(1, tabs.viewControllers?.count ?? 1)
        // The icons by place along the bar; the selected one is the
        // index-th place (a selected copy over a platter shares its place).
        let places = icons.map { ($0, $0.convert(CGPoint(x: $0.bounds.midX, y: $0.bounds.midY), to: bar).x) }.sorted { $0.1 < $1.1 }
        var groups: [[UIImageView]] = []
        var lastX = -CGFloat.infinity
        for (iv, x) in places {
            if x - lastX > 12 { groups.append([iv]) } else { groups[groups.count - 1].append(iv) }
            lastX = x
        }
        guard groups.count == n, index < n else { return [] }
        return groups[index]
    }
}

/// The taps a person feels, prepared once.
@MainActor enum Haptic {
    static let light = UIImpactFeedbackGenerator(style: .light)
    static let picked = UISelectionFeedbackGenerator()
    static let told = UINotificationFeedbackGenerator()
    static func tap() { light.impactOccurred() }
    static func pick() { picked.selectionChanged() }
    static func ok() { told.notificationOccurred(.success) }
    static func no() { told.notificationOccurred(.error) }
}

/// A list's content arriving for the first time: rows and cards new to the
/// screen fade and rise in turn, a skeleton under them crossfades away.
/// What has been shown once never plays again: not on scroll (no snapshot
/// is applied), not on coming back, not on a refresh with the same items.
@MainActor final class Arrival {
    private var seen = Set<AnyHashable>()
    private var seenSections = Set<AnyHashable>()
    private var ghost: UIView?
    private var primed = false
    /// A pushed page: the push is its motion, so what it shows at first
    /// just appears; only what loads after it arrives.
    let quietFirst: Bool
    init(quietFirst: Bool = false) { self.quietFirst = quietFirst }

    /// Before the content replaces a skeleton: keep its picture to fade.
    func hold(_ cv: UICollectionView) {
        guard ghost == nil, cv.window != nil,
              let cell = cv.visibleCells.first(where: { ($0 as? StatusCell)?.skeleton != nil }) else { return }
        ghost = Motion.ghost(of: cell, in: cv)
    }

    /// After a snapshot is applied: what is new on screen arrives.
    func land<S: Hashable & Sendable, I: Hashable & Sendable>(_ cv: UICollectionView, _ ds: UICollectionViewDiffableDataSource<S, I>) {
        guard cv.window != nil else { return }
        cv.layoutIfNeeded()
        let quiet = quietFirst && !primed
        primed = true
        var fresh: [UIView] = []
        var freshSections = Set<Int>()
        if !quiet {
            for p in cv.indexPathsForVisibleItems {
                guard let id = ds.itemIdentifier(for: p), !seen.contains(AnyHashable(id)),
                      let c = cv.cellForItem(at: p), !(c is StatusCell) else { continue }
                // The cell's content, not the cell: the list sets each
                // cell's own alpha and transform on every layout pass.
                fresh.append(c.contentView)
                if let s = ds.sectionIdentifier(for: p.section), !seenSections.contains(AnyHashable(s)) { freshSections.insert(p.section) }
            }
            for p in cv.indexPathsForVisibleSupplementaryElements(ofKind: UICollectionView.elementKindSectionHeader) where freshSections.contains(p.section) {
                if let h = cv.supplementaryView(forElementKind: UICollectionView.elementKindSectionHeader, at: p) { fresh.append(contentsOf: h.subviews) }
            }
        }
        let snap = ds.snapshot()
        for id in snap.itemIdentifiers { seen.insert(AnyHashable(id)) }
        // A status section (a skeleton, offline) is not content: a header
        // in its place still arrives when the shelves come.
        let status = Set(cv.visibleCells.filter { $0 is StatusCell }.compactMap { cv.indexPath(for: $0)?.section })
        for (i, s) in snap.sectionIdentifiers.enumerated() where !status.contains(i) { seenSections.insert(AnyHashable(s)) }
        let g = ghost
        ghost = nil
        Motion.cascade(fresh, ghost: g)
    }
}

/// Share a link: the system's sheet, then a toast saying what happened.
@MainActor func shareSheet(_ url: URL, from vc: UIViewController?, source: UIView? = nil) {
    guard let vc else { return }
    let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
    sheet.popoverPresentationController?.sourceView = source ?? vc.view
    sheet.completionWithItemsHandler = { type, done, _, _ in
        DispatchQueue.main.async {
            MainActor.assumeIsolated { shared(type, done) }
        }
    }
    vc.present(sheet, animated: true)
}

/// The share sheet's answer, as a toast. A link copied here is not
/// offered back on Home as "the link you copied".
@MainActor func shared(_ type: UIActivity.ActivityType?, _ done: Bool) {
    guard done else { return }
    if type == .copyToPasteboard { Settings.d.set(UIPasteboard.general.changeCount, forKey: "pasteSeen") }
    toast(type == .copyToPasteboard ? "Link copied" : "Link shared")
}

// MARK: - The gallery's zoom

/// A store picture opening full screen: it grows from its thumbnail into
/// the viewer, and shrinks back into it when the viewer closes, from
/// wherever the finger left it. Without a thumbnail to fly from (the
/// proof's direct open), or with Reduce Motion, it crossfades.
final class Zoom: NSObject, UIViewControllerTransitioningDelegate, UIViewControllerAnimatedTransitioning {
    var presenting = true

    func animationController(forPresented p: UIViewController, presenting: UIViewController, source: UIViewController) -> UIViewControllerAnimatedTransitioning? {
        self.presenting = true
        return self
    }
    func animationController(forDismissed d: UIViewController) -> UIViewControllerAnimatedTransitioning? {
        presenting = false
        return self
    }
    func transitionDuration(using ctx: UIViewControllerContextTransitioning?) -> TimeInterval { Motion.enter }

    func animateTransition(using ctx: UIViewControllerContextTransitioning) {
        MainActor.assumeIsolated { go(ctx) }
    }

    @MainActor func go(_ ctx: UIViewControllerContextTransitioning) {
        let box = ctx.containerView
        let key: UITransitionContextViewControllerKey = presenting ? .to : .from
        guard let viewer = ctx.viewController(forKey: key) as? GalleryViewer else { return ctx.completeTransition(true) }
        if presenting {
            viewer.view.frame = ctx.finalFrame(for: viewer)
            box.addSubview(viewer.view)
            viewer.view.layoutIfNeeded()
        } else {
            viewer.reveal?(viewer.index)
        }
        let big = viewer.views[safe: viewer.index]
        let thumb = viewer.thumb?(viewer.index)
        let image = big?.image ?? (thumb as? UIImageView)?.image
        let chrome = [viewer.close, viewer.dots] as [UIView]
        let bg = UIColor.systemBackground
        guard !Motion.off, let big, let thumb, let image, thumb.window != nil,
              thumb.convert(thumb.bounds, to: box).intersects(box.bounds) else {
            // A crossfade.
            if presenting { viewer.view.alpha = 0 }
            Motion.run(Motion.fade, Motion.ease, { viewer.view.alpha = self.presenting ? 1 : 0 },
                       done: { ctx.completeTransition(!ctx.transitionWasCancelled) })
            return
        }
        let small = thumb.convert(thumb.bounds, to: box)
        let large = big.convert(big.bounds, to: box)
        let fly = UIImageView(image: image)
        fly.contentMode = .scaleAspectFill
        fly.clipsToBounds = true
        fly.layer.cornerCurve = .continuous
        fly.frame = presenting ? small : large
        fly.layer.cornerRadius = presenting ? thumb.layer.cornerRadius : big.layer.cornerRadius * (large.width / max(big.bounds.width, 1))
        box.addSubview(fly)
        big.alpha = 0
        thumb.alpha = 0
        if presenting {
            viewer.view.backgroundColor = bg.withAlphaComponent(0)
            chrome.forEach { $0.alpha = 0 }
        }
        let to = presenting
        let radius = to ? big.layer.cornerRadius : thumb.layer.cornerRadius
        Motion.run(Motion.enter, Motion.ease, {
            fly.frame = to ? large : small
            fly.layer.cornerRadius = radius
            viewer.view.backgroundColor = bg.withAlphaComponent(to ? 1 : 0)
            chrome.forEach { $0.alpha = to ? 1 : 0 }
        }, done: {
            big.alpha = 1
            thumb.alpha = 1
            fly.removeFromSuperview()
            ctx.completeTransition(!ctx.transitionWasCancelled)
        })
    }
}

// MARK: - The proof's films

/// `-screen motion:<event>`: each event played slowly enough to film, the
/// way a tap reaches it (a control's own events, a cell's highlight), and
/// `-screen motion:fps-home` / `fps-store`: a page scrolled down and back
/// for four seconds under a display link, every frame's gap counted.
@MainActor enum MotionProof {
    static func wait(_ s: Double) async { try? await Task.sleep(nanoseconds: UInt64(s * 1e9)) }
    static func nav(_ tabs: UITabBarController) -> UINavigationController? { tabs.selectedViewController as? UINavigationController }
    static func pick(_ tabs: UITabBarController, _ i: Int) {
        let vc = tabs.viewControllers?[i] ?? UIViewController()
        _ = tabs.delegate?.tabBarController?(tabs, shouldSelect: vc)
        tabs.selectedIndex = i
        tabs.delegate?.tabBarController?(tabs, didSelect: vc)
    }
    /// A finger down on a control, held, then lifted off it.
    /// What a press did, read off the screen's own layer: its drawn scale.
    static func scale(_ v: UIView?, _ what: String) {
        let t = v?.layer.presentation()?.transform ?? CATransform3DIdentity
        print(String(format: "motion: pressed %@ drawn at %.3f", what, sqrt(t.m11 * t.m11 + t.m12 * t.m12)))
    }
    static func hold(_ c: UIControl?, _ s: Double = 0.35, fire: Bool = false, what: String = "button") async {
        guard let c else { print("motion: no control"); return }
        c.sendActions(for: .touchDown)
        await wait(min(s, 0.3))
        print("motion: holding \(what)")
        await wait(max(0, s - 0.3))
        scale(c, what)
        if fire {
            // One event, as a finger's lift is: a button turns touch-up
            // into its primary action itself, so sending both runs it twice.
            c.sendActions(for: .touchUpInside)
        } else {
            c.sendActions(for: .touchCancel)
        }
    }
    static func holdCell(_ c: UICollectionViewCell?, _ s: Double = 0.35, what: String) async {
        guard let c else { print("motion: no cell"); return }
        print("motion: resting \(what)")
        await wait(1.0)
        c.isHighlighted = true
        await wait(0.3)
        print("motion: holding \(what)")
        await wait(max(0, s - 0.3))
        let pressed = (c as? HeroCell)?.card ?? (c as? ChipCell)?.pill ?? c.contentView
        scale(pressed, what)
        c.isHighlighted = false
        await wait(0.45)
        scale(pressed, what + " let go")
    }
    static func find<T: UIView>(_ t: T.Type, in v: UIView?, _ ok: (T) -> Bool = { _ in true }) -> T? {
        guard let v else { return nil }
        if let x = v as? T, ok(x), v.window != nil { return x }
        for s in v.subviews { if let f = find(t, in: s, ok) { return f } }
        return nil
    }
    static func byId(_ id: String, in v: UIView?) -> UIView? { find(UIView.self, in: v) { $0.accessibilityIdentifier == id } }
    static func collection(_ vc: UIViewController?) -> UICollectionView? { find(UICollectionView.self, in: vc?.view) }

    static func run(_ name: String, _ tabs: UITabBarController) async {
        print("motion: start \(name)")
        switch name {
        case "home":
            await wait(3)
        case "tabdump":
            await wait(1.5)
            pick(tabs, 1)
            await wait(0.6)
            func dump(_ v: UIView, _ d: Int) {
                let f = v.convert(v.bounds, to: tabs.tabBar)
                let img = (v as? UIImageView)?.image
                print("tabdump: \(String(repeating: ". ", count: d))\(type(of: v)) \(Int(f.minX)) \(Int(f.minY)) \(Int(f.width))x\(Int(f.height)) a\(String(format: "%.2f", v.alpha))\(v.isHidden ? " hidden" : "")\(img.map { " symbol \($0.isSymbolImage)" } ?? "")")
                for s in v.subviews { dump(s, d + 1) }
            }
            dump(tabs.tabBar, 0)
        case "tabs":
            await wait(1.5)
            for i in [1, 2, 3, 0] {
                pick(tabs, i)
                print("motion: tab \(i) icon \(Motion.tabIcon(tabs, i) != nil)")
                await wait(1.2)
            }
        case "store":
            await wait(1)
            pick(tabs, 1)
            await wait(3)
        case "press":
            pick(tabs, 1)
            await wait(3)
            let cv = collection(nav(tabs)?.topViewController)
            await holdCell(cv?.visibleCells.first { $0 is ChipCell }, 1.6, what: "chip")
            await wait(0.3)
            await holdCell(cv?.visibleCells.first { $0 is HeroCell }, 1.6, what: "hero card")
            await wait(0.3)
            await hold((cv?.visibleCells.first { $0 is HeroCell } as? HeroCell)?.open, 1.6, what: "Open pill")
            await wait(0.5)
            if let cv, let s = (0..<cv.numberOfSections).first(where: { cv.numberOfItems(inSection: $0) > 0 && cv.cellForItem(at: IndexPath(item: 0, section: $0)) is AppRowCell }) {
                cv.scrollToItem(at: IndexPath(item: 0, section: s), at: .centeredVertically, animated: true)
                await wait(0.8)
                await holdCell(cv.cellForItem(at: IndexPath(item: 0, section: s)), 1.6, what: "shelf row")
            }
            await wait(1)
        case let n where n.hasPrefix("open:") || n.hasPrefix("page:") || n.hasPrefix("gallery:") || n.hasPrefix("toast:"):
            let parts = n.split(separator: ":", maxSplits: 1).map(String.init)
            pick(tabs, 1)
            let hits = (try? await Hub.find(parts[1])) ?? []
            guard let app = hits.first(where: { $0.name.lowercased() == parts[1].lowercased() }) ?? hits.first else { print("motion: no app"); break }
            await wait(1)
            if parts[0] == "toast" {
                if !app.author.isEmpty, !Settings.blocked.contains(app.author) { Settings.blocked.append(app.author) }
            }
            let page = StorePageVC(app)
            nav(tabs)?.pushViewController(page, animated: true)
            await wait(2.5)
            switch parts[0] {
            case "open":
                await hold(byId("tap:page-open", in: page.view) as? UIControl, 0.3, fire: true)
                await wait(6)
            case "gallery":
                guard let g = page.column.arrangedSubviews.compactMap({ $0 as? GalleryRow }).first else { print("motion: no gallery"); break }
                g.onTap?(0)
                await wait(1.6)
                guard let viewer = page.presentedViewController as? GalleryViewer else { print("motion: no viewer"); break }
                // A finger pulls it down, slowly, then lets go.
                for i in 1...24 {
                    viewer.drag(CGPoint(x: CGFloat(i) * 0.6, y: CGFloat(i) * 9))
                    await wait(1.0 / 60 * 2)
                }
                await wait(0.4)
                viewer.release(CGPoint(x: 14, y: 216), velocity: CGPoint(x: 0, y: 300))
                await wait(1.2)
                // Again, this time let back: it springs back into place.
                g.onTap?(min(1, g.shots.count - 1))
                await wait(1.4)
                if let v2 = page.presentedViewController as? GalleryViewer {
                    for i in 1...10 { v2.drag(CGPoint(x: 0, y: CGFloat(i) * 7)); await wait(1.0 / 30) }
                    v2.release(CGPoint(x: 0, y: 70), velocity: .zero)
                    await wait(1.0)
                    v2.close.sendActions(for: .touchUpInside)
                    v2.dismiss(animated: true)
                }
                await wait(1.2)
            case "toast":
                // Unblock (it was blocked above), then a link copied.
                page.scroll.setContentOffset(CGPoint(x: 0, y: max(0, page.scroll.contentSize.height - page.scroll.bounds.height)), animated: true)
                await wait(1)
                page.block()
                await wait(3)
                shared(.copyToPasteboard, true)
                await wait(3)
            default:
                await wait(2)
            }
        case "search":
            pick(tabs, 1)
            await wait(1.5)
            guard let sc = nav(tabs)?.viewControllers.first?.navigationItem.searchController else { break }
            sc.isActive = true
            await wait(0.8)
            for word in ["aurora", "zzqxv"] {
                sc.searchBar.text = ""
                sc.searchResultsUpdater?.updateSearchResults(for: sc)
                await wait(0.6)
                for ch in word {
                    sc.searchBar.text = (sc.searchBar.text ?? "") + String(ch)
                    sc.searchResultsUpdater?.updateSearchResults(for: sc)
                    await wait(0.35)
                }
                await wait(2)
            }
        case "offline":
            // Launched with -hub at a port nothing answers.
            pick(tabs, 1)
            await wait(2.5)
            let cv = collection(nav(tabs)?.topViewController)
            let retry = find(UIButton.self, in: cv) { $0.configuration?.title == "Try again" }
            print("motion: retry \(retry != nil)")
            await hold(retry, 0.25, fire: true)
            for _ in 0..<8 {
                await wait(0.12)
                let arrow = retry.flatMap { Motion.symbol(in: $0) }
                let r = arrow?.layer.presentation()?.value(forKeyPath: "transform.rotation.z") as? CGFloat
                print(String(format: "motion: arrow at %.2f turns, spinning %@, in window %@", (r ?? 0) / (2 * .pi), arrow?.layer.animation(forKey: "spin") != nil ? "yes" : "no", retry?.window != nil ? "yes" : "no"))
            }
            await wait(2)
        case "library":
            let all = (try? await Hub.list()) ?? []
            Settings.library = all.prefix(4).enumerated().map { Opened(app: $1, at: Date().addingTimeInterval(Double(-$0 * 3600)), store: nil, allowed: nil) }
            await wait(1)
            pick(tabs, 2)
            await wait(2)
            if var l = Optional(Settings.library), l.count > 1 {
                let gone = l.remove(at: 1)
                Settings.library = l
                await wait(1.5)
                l.insert(gone, at: 0)
                Settings.library = l
                await wait(1.5)
            }
        case "signin":
            // The sheet up, then signed in as the hub would answer (a token
            // for no account, with -hub at a port nothing answers): the
            // done mark, the sheet closing, Account changing under it.
            pick(tabs, 3)
            await wait(1.2)
            Keychain.set(nil)
            presentSignIn(from: tabs)
            await wait(2)
            Account.shared.me = ["name": "Ada Lovelace", "email": "ada@example.com", "login": "ada"]
            Keychain.set("proof-only")
            Settings.post(.kAccount)
            await wait(4)
            Keychain.set(nil)
            Account.shared.me = nil
        case "fps-home", "fps-store":
            if name == "fps-store" { pick(tabs, 1) }
            await wait(4)
            guard let cv = collection(nav(tabs)?.topViewController) else { print("fps: no list"); break }
            // The first pass meets every card for the first time (pictures
            // still decoding); the second is the page as it is used after.
            for pass in ["first", "again"] {
                let r = await FrameClock.scroll(cv, seconds: 4)
                print(String(format: "fps: %@ %@ %.1f frames a second over %.1f s, %d of %d frames late (over 1.5 frames), worst %.1f ms",
                             name, pass, r.fps, r.seconds, r.late, r.frames, r.worst * 1000))
                await wait(0.5)
            }
        default:
            print("motion: unknown \(name)")
        }
        print("motion: done \(name)")
    }
}

/// A display link that scrolls a list down and back on a smooth curve
/// and counts every frame that came late.
@MainActor final class FrameClock: NSObject {
    var link: CADisplayLink?
    var start: CFTimeInterval = 0
    var last: CFTimeInterval = 0
    var gaps: [CFTimeInterval] = []
    var expected: CFTimeInterval = 1.0 / 60
    weak var list: UIScrollView?
    var seconds: Double = 4
    var top: CGFloat = 0
    var span: CGFloat = 0
    var finished: CheckedContinuation<Void, Never>?

    struct Result { let fps: Double; let seconds: Double; let late: Int; let frames: Int; let worst: Double }

    static func scroll(_ s: UIScrollView, seconds: Double) async -> Result {
        let c = FrameClock()
        c.list = s
        c.seconds = seconds
        c.top = -s.adjustedContentInset.top
        c.span = max(0, min(2400, s.contentSize.height + s.adjustedContentInset.bottom - s.bounds.height - c.top))
        await withCheckedContinuation { k in
            c.finished = k
            let l = CADisplayLink(target: c, selector: #selector(tick(_:)))
            l.add(to: .main, forMode: .common)
            c.link = l
        }
        let total = c.gaps.reduce(0, +)
        let late = c.gaps.filter { $0 > c.expected * 1.5 }.count
        return Result(fps: total > 0 ? Double(c.gaps.count) / total : 0, seconds: total, late: late, frames: c.gaps.count, worst: c.gaps.max() ?? 0)
    }

    @objc func tick(_ l: CADisplayLink) {
        if start == 0 { start = l.timestamp; last = l.timestamp; expected = max(1.0 / 120, l.targetTimestamp - l.timestamp); return }
        gaps.append(l.timestamp - last)
        last = l.timestamp
        let t = (l.timestamp - start) / seconds
        // Down and back on a sine: as fast as a flick in the middle.
        list?.contentOffset.y = top + span * CGFloat(0.5 - 0.5 * cos(2 * .pi * min(1, t)))
        if t >= 1 {
            l.invalidate()
            link = nil
            finished?.resume()
            finished = nil
        }
    }
}

/// A retry that failed again: the offline card stays where it is (no
/// rebuild, which would cut the arrow off mid-turn) and its arrow finishes
/// the turn it is on.
@MainActor func retryFailed(_ cv: UICollectionView) {
    for c in cv.visibleCells { if let c = c as? StatusCell { Motion.stopSpin(in: c.contentView) } }
}

/// One arrow's turning, from the moment Try again was pressed.
@MainActor final class Turn: NSObject, CAAnimationDelegate {
    weak var view: UIView?
    let begin = CACurrentMediaTime()
    init(_ v: UIView) { view = v }
    func add(_ count: Float) {
        guard let v = view else { return }
        let a = CABasicAnimation(keyPath: "transform.rotation.z")
        a.fromValue = 0
        a.toValue = CGFloat.pi * 2
        a.duration = Motion.turn
        a.repeatCount = count
        a.beginTime = v.layer.convertTime(begin, from: nil)
        a.timingFunction = CAMediaTimingFunction(name: .linear)
        if count == .infinity { a.delegate = self }
        v.layer.add(a, forKey: "spin")
    }
    nonisolated func animationDidStop(_ anim: CAAnimation, finished: Bool) {
        MainActor.assumeIsolated {
            // Dropped while the retry is still out: back on, in step.
            guard let v = view, Motion.turns[ObjectIdentifier(v)] === self else { return }
            DispatchQueue.main.async { if Motion.turns[ObjectIdentifier(v)] === self, v.layer.animation(forKey: "spin") == nil { self.add(.infinity) } }
        }
    }
}
