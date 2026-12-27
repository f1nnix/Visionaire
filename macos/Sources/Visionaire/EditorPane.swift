import AppKit
import Islands

/// One view of a text. The scroll view is empty and only says how far it is
/// scrolled; under it lies a canvas with a layer for each row that is seen.
final class EditorPane: NSView {
    let id: UInt32
    private(set) var state: EditorState?
    let scroll = NSScrollView()
    let space: EditorSpace
    private let canvas = Canvas()
    private let clip = Quiet(), under = Quiet(), marksUnder = Quiet(), texts = Quiet(), over = Quiet(), numbers = Quiet()
    private let currentLine = Quiet(), pageLine = Quiet()

    private(set) var face: Face
    private(set) var frame_ = Frame(Data())
    private var style: RowPainter.Style?
    /// How wide the text is when its lines are wrapped.
    private var room = CGFloat.infinity
    private var rows: [RowKey: RowLayer] = [:], nums: [RowKey: NumberLayer] = [:]
    private var pool: [RowLayer] = [], numPool: [NumberLayer] = []
    private var marks: [MarkKey: Quiet] = [:]
    private var carets: [Quiet] = []
    /// Rows are placed from here: numbers of many millions are too coarse for layers.
    private var baseRow = 0
    private var busy = false
    private var wide: CGFloat = 0
    /// Still seen while a scroll is under way.
    private var cover: (first: Int, last: Int)?
    private var coverEnds = 0
    private var hovering = false { didSet { if hovering != oldValue { arrows() } } }
    private var blink: Timer?
    private var typed = Date.distantPast
    private(set) var isActive = false
    /// Words the system's spelling doesn't know, by the text of their line.
    let speller = Speller()

    private final class Canvas: NSView { override var isFlipped: Bool { true } }

    struct MarkKey: Hashable { var row: RowKey, kind: Int, index: Int }

    static let top: CGFloat = 4, side: CGFloat = 16

    init(id: UInt32) {
        self.id = id
        space = EditorSpace(id)
        face = Face(Fonts.Key(name: "", mono: true, size: 13), line: 1.4, ligatures: false)
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        canvas.wantsLayer = true
        canvas.layerContentsRedrawPolicy = .never
        addSubview(canvas)
        scroll.drawsBackground = false
        scroll.contentView.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.horizontalScrollElasticity = .none
        scroll.automaticallyAdjustsContentInsets = false
        scroll.documentView = space
        space.pane = self
        addSubview(scroll)
        scroll.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(moved), name: NSView.boundsDidChangeNotification, object: scroll.contentView)
        speller.changed = { [weak self] in self?.redraw(.scroll) }
        let l = canvas.layer!
        clip.masksToBounds = true
        for x in [under, clip, numbers] { l.addSublayer(x) }
        for x in [marksUnder, texts, over] { clip.addSublayer(x) }
        under.addSublayer(currentLine)
        clip.insertSublayer(pageLine, at: 0)
        numbers.masksToBounds = true
        l.masksToBounds = true
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }
    override func updateLayer() {}

    private var core: Core { App.shared.core }
    private var prefs: Prefs { Look.now.prefs }

    // MARK: places

    private var hasNumbers: Bool { prefs.lineNumbers }
    var gutter: CGFloat {
        let digits = CGFloat(max(String(max(frame_.lines, 1)).count, 3))
        let n = hasNumbers ? 10 + digits * NumberLayer.digit : 0
        return (n + (prefs.folding ? 20 : 12)).rounded(.up)
    }
    private var numberWidth: CGFloat { gutter - (prefs.folding ? 20 : 12) }

    /// How far the text is scrolled.
    var offset: CGPoint { scroll.contentView.bounds.origin }
    var viewport: CGSize { scroll.contentView.bounds.size }

    /// A row and a place in it for a point of the document.
    func place(_ p: CGPoint) -> (row: UInt64, x: Float) {
        let y = max((p.y - Self.top) / face.height, 0)
        return (UInt64(y), Float(p.x - gutter))
    }

    func rect(row: Int, x: CGFloat, width: CGFloat = Island.Stroke.picked) -> CGRect {
        CGRect(x: gutter + x, y: Self.top + CGFloat(row) * face.height, width: width, height: face.height)
    }

    // MARK: what is shown

    func update(_ s: EditorState, active: Bool) {
        let old = state
        state = s
        isActive = active
        if old?.mono != s.mono { restyle() }
        if old == nil || old?.wrap != s.wrap || old?.mono != s.mono { tellSize() }
        if old == nil, s.top > 0 {
            redraw(.all)
            scroll(to: CGFloat(s.top) * face.height, animated: false)
        }
        redraw(.edit)
        space.spellAhead()
    }

    func restyle() {
        let p = prefs
        let mono = state?.mono ?? true
        let key = Fonts.Key(name: mono ? p.monoFont : p.font, mono: mono, size: mono ? p.monoSize : p.fontSize)
        if face.key != key || face.ligatures != p.ligatures || face.height != max((key.size * p.lineHeight).rounded(), 8) {
            // The same line stays on top when the letters grow.
            let top = offset.y / face.height
            face = Face(key, line: p.lineHeight, ligatures: p.ligatures)
            redraw(.all)
            scroll(to: top * face.height, animated: false)
        }
        let c = Look.now.paint
        style = RowPainter.Style(face: face, kinds: c.kinds, plain: c.text, faint: c.faint, line: c.line, fill: c.fill, dim: c.dim, space: p.invSpace, tab: p.invTab, eol: p.invisibles && p.invEol, other: p.invOther)
        currentLine.backgroundColor = c.rowHover
        pageLine.backgroundColor = c.line
        for x in carets { x.backgroundColor = c.accent }
        for (_, r) in rows { r.paint = style; r.setNeedsDisplay() }
        for (_, n) in nums { n.setNeedsDisplay(); tint(n) }
        for (k, m) in marks { paint(m, k.kind) }
        needsLayout = true
        if window != nil { tellSize(); redraw(.all) }
    }

    enum Why { case scroll, edit, all }

    /// Asks the core for what is seen and changes only what differs.
    func redraw(_ why: Why) {
        guard !busy, state != nil, bounds.width > 0, viewport.height > 0 else { return }
        busy = true
        defer { busy = false }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }

        let lh = face.height
        var first = max(Int((offset.y - Self.top) / lh) - 1, 0)
        var last = first + Int(viewport.height / lh) + 3
        if let c = cover {
            // Not more than it can be: the text may have become another meanwhile.
            let most = (last - first) * 2
            (first, last) = (max(min(first, c.first), first - most), min(max(last, c.last), last + most))
        }
        let left = Float(max(offset.x, 0))
        frame_ = Frame(core.frame(view: id, first: UInt64(first), count: UInt32(last - first + 1), left: left, right: left + Float(viewport.width)))
        if state?.wrap == true { for i in frame_.rows.indices where frame_.rows[i].hasChip { frame_.rows[i].room = room } }
        let f = frame_
        fit()
        if abs(first - baseRow) > 4096 { rebase(first) }
        // Where the canvas looks, in its own rows.
        let origin = CGPoint(x: offset.x, y: offset.y - Self.top - CGFloat(baseRow) * lh)
        let g = gutter, size = bounds.size
        clip.frame = CGRect(x: g, y: 0, width: max(size.width - g, 0), height: size.height)
        numbers.frame = CGRect(x: 0, y: 0, width: g, height: size.height)
        under.frame = CGRect(origin: .zero, size: size)
        for x in [marksUnder, texts, over] { x.bounds = CGRect(origin: origin, size: clip.bounds.size); x.position = CGPoint(x: clip.bounds.midX, y: clip.bounds.midY) }
        numbers.bounds.origin.y = origin.y
        under.bounds.origin.y = origin.y

        let moves = why == .edit && f.splices != nil
        var fresh = Set<RowKey>()
        if why != .scroll, let s = f.splices, !s.isEmpty { rekey(s, &fresh) }
        place(f, moves: moves, fresh: fresh)
        marks(f, moves: moves)
        carets(f, moves: why == .edit)
        if prefs.pageGuide {
            pageLine.isHidden = false
            pageLine.frame = CGRect(x: (CGFloat(prefs.pageColumn) * face.cell - offset.x).rounded(), y: 0, width: Island.Stroke.line, height: size.height)
        } else {
            pageLine.isHidden = true
        }
        core.scrolled(view: id, top: Float(offset.y / lh))
    }

    private func rebase(_ row: Int) {
        baseRow = row
        for (_, r) in rows { r.position.y = CGFloat(r.y - baseRow) * face.height }
        for (_, n) in nums { n.position.y = CGFloat(n.y - baseRow) * face.height }
        for (_, m) in marks { m.removeFromSuperlayer() }
        marks = [:]
    }

    /// Lines have other numbers after an edit: their layers go with them.
    private func rekey(_ splices: [Frame.Splice], _ fresh: inout Set<RowKey>) {
        for s in splices where s.old != s.new {
            func other(_ k: RowKey) -> RowKey? {
                if k.line < s.line + min(s.old, s.new) { return k }
                if k.line < s.line + s.old { return nil }
                return RowKey(line: k.line - s.old + s.new, sub: k.sub)
            }
            var r: [RowKey: RowLayer] = [:], n: [RowKey: NumberLayer] = [:]
            for (k, v) in rows { if let o = other(k) { r[o] = v } else { leave(v) } }
            for (k, v) in nums { if let o = other(k) { n[o] = v } else { leave(v) } }
            (rows, nums) = (r, n)
            var m: [MarkKey: Quiet] = [:]
            for (k, v) in marks { if let o = other(k.row) { m[MarkKey(row: o, kind: k.kind, index: k.index)] = v } else { v.removeFromSuperlayer() } }
            marks = m
        }
    }

    private func leave(_ l: CALayer) {
        guard Look.now.fades else { return l.removeFromSuperlayer() }
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated { l.removeFromSuperlayer() } }
        let a = CABasicAnimation(keyPath: "opacity")
        (a.fromValue, a.toValue, a.duration) = (1, 0, Island.Motion.fade)
        l.opacity = 0
        l.add(a, forKey: "leave")
        CATransaction.commit()
    }

    private func place(_ f: Frame, moves: Bool, fresh: Set<RowKey>) {
        let lh = face.height, scale = window?.backingScaleFactor ?? 2
        var seen = Set<RowKey>(minimumCapacity: f.rows.count)
        let known = !rows.isEmpty
        for (i, r) in f.rows.enumerated() {
            let key = RowKey(line: r.line, sub: r.sub), y = f.first + i
            seen.insert(key)
            let l: RowLayer, new: Bool
            if let have = rows[key] {
                (l, new) = (have, false)
            } else {
                l = pool.popLast() ?? RowLayer()
                l.anchorPoint = .zero
                l.contentsScale = scale
                l.row = nil
                l.opacity = 1
                texts.addSublayer(l)
                rows[key] = l
                new = true
            }
            let old = l.y
            l.y = y
            l.position.y = CGFloat(y - baseRow) * lh
            if new {
                if moves, known { Motion.appear(l) }
            } else if moves, old != y {
                Motion.slide(l, "position.y", from: CGFloat(old - y) * lh, spring: true, Island.Motion.move)
            }
            if l.row?.hash != r.hash || l.row?.guides != r.guides || (r.hasChip && l.row?.room != r.room) || l.contentsScale != scale {
                var x0 = r.pieces > 0 ? f.data.withUnsafeBytes { CGFloat($0.loadUnaligned(fromByteOffset: r.piecesAt, as: Float.self)) } : 0
                if x0 < 2000 { x0 = 0 }
                l.x0 = x0
                l.contentsScale = scale
                l.row = r
                l.source = f.data
                l.paint = style
                let more: CGFloat = r.hasChip ? 32 : prefs.invisibles ? 20 : 4
                l.bounds = CGRect(x: 0, y: 0, width: ((r.endX - x0 + more) / 32).rounded(.up) * 32, height: lh)
                l.position.x = x0
                l.setNeedsDisplay()
            }
            if r.isFirst { number(key, r, y, moves: moves, known: known) }
        }
        for (k, l) in rows where !seen.contains(k) {
            rows[k] = nil
            // While a fold closes its rows are seen to go.
            if moves, l.y >= f.first, l.y <= f.first + f.rows.count { leave(l) } else { recycle(l) }
        }
        for (k, n) in nums where !seen.contains(k) {
            nums[k] = nil
            if moves, n.y >= f.first, n.y <= f.first + f.rows.count { leave(n) } else { n.removeAllAnimations(); n.removeFromSuperlayer(); if numPool.count < 100 { numPool.append(n) } }
        }
    }

    private func recycle(_ l: RowLayer) {
        l.removeAllAnimations()
        l.removeFromSuperlayer()
        if pool.count < 100 { pool.append(l) }
    }

    private func number(_ key: RowKey, _ r: Frame.Row, _ y: Int, moves: Bool, known: Bool) {
        let lh = face.height
        let n: NumberLayer, new: Bool
        if let have = nums[key] {
            (n, new) = (have, false)
        } else {
            n = numPool.popLast() ?? NumberLayer()
            n.anchorPoint = .zero
            n.opacity = 1
            n.number = 0
            numbers.addSublayer(n)
            nums[key] = n
            new = true
        }
        let old = n.y
        n.y = y
        let width = hasNumbers ? numberWidth : 0
        if n.bounds.width != width || n.bounds.height != lh || n.contentsScale != window?.backingScaleFactor ?? 2 {
            n.contentsScale = window?.backingScaleFactor ?? 2
            n.bounds = CGRect(x: 0, y: 0, width: width, height: lh)
            n.number = 0
        }
        n.position = CGPoint(x: 0, y: CGFloat(y - baseRow) * lh)
        if new {
            if moves, known { Motion.appear(n) }
        } else if moves, old != y {
            Motion.slide(n, "position.y", from: CGFloat(old - y) * lh, spring: true, Island.Motion.move)
        }
        if n.number != r.line + 1 || n.current != r.isCurrent {
            n.number = r.line + 1
            n.current = r.isCurrent
            if width > 0 { n.setNeedsDisplay() } else { n.contents = nil }
        }
        arrow(n, r, turns: !new)
    }

    // MARK: folding

    private static var arrowImage: CGImage? = {
        let c = NSImage.SymbolConfiguration(pointSize: Island.Icon.small, weight: .semibold)
        let i = NSImage(systemSymbolName: "chevron.down", accessibilityDescription: nil)?.withSymbolConfiguration(c)
        var r = CGRect(x: 0, y: 0, width: 24, height: 24)
        return i?.cgImage(forProposedRect: &r, context: nil, hints: [.ctm: AffineTransform(scale: 3)])
    }()

    private func arrow(_ n: NumberLayer, _ r: Frame.Row, turns: Bool) {
        let a = n.arrow, folded = r.isFolded, shown = prefs.folding && (folded || (r.folds && hovering))
        (n.hasArrow, n.folded) = (r.folds || folded, folded)
        if a.superlayer == nil {
            guard shown, let image = Self.arrowImage else { return }
            a.anchorPoint = CGPoint(x: 0.5, y: 0.5)
            let m = Quiet()
            m.contents = image
            m.contentsGravity = .resizeAspect
            a.mask = m
            a.bounds = CGRect(x: 0, y: 0, width: 9, height: 9)
            m.frame = a.bounds
            a.opacity = 0
            n.addSublayer(a)
            tint(n)
        }
        a.position = CGPoint(x: gutter - 10, y: face.height / 2)
        let angle: CGFloat = folded ? -.pi / 2 : 0
        let was = a.value(forKeyPath: "transform.rotation.z") as? CGFloat ?? 0
        if was != angle {
            a.setValue(angle, forKeyPath: "transform.rotation.z")
            if turns { Motion.slide(a, "transform.rotation.z", from: was - angle, spring: true, Island.Motion.move) }
        }
        let see: Float = shown ? 1 : 0
        if a.opacity != see {
            if Look.now.fades {
                let f = CABasicAnimation(keyPath: "opacity")
                (f.fromValue, f.duration) = (a.presentation()?.opacity ?? a.opacity, Island.Motion.shade)
                a.add(f, forKey: "opacity")
            }
            a.opacity = see
        }
    }

    private func tint(_ n: NumberLayer) { n.arrow.backgroundColor = Look.now.paint.dim }

    private func arrows() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for r in frame_.rows where r.isFirst {
            if let n = nums[RowKey(line: r.line, sub: 0)] { arrow(n, r, turns: false) }
        }
        CATransaction.commit()
    }

    /// The pointer over the numbers shows what can be folded.
    func hover(_ p: CGPoint?) { hovering = p.map { $0.x < gutter + offset.x } ?? false }

    /// The line whose arrow or chip is at a point, if there is one.
    func foldLine(at p: CGPoint) -> UInt32? {
        let row = Int((p.y - Self.top) / face.height) - frame_.first
        guard row >= 0, row < frame_.rows.count else { return nil }
        let r = frame_.rows[row]
        if p.x - offset.x < gutter { return r.isFirst && r.folds && p.x - offset.x > gutter - 20 ? r.line : nil }
        let y = (p.y - Self.top).truncatingRemainder(dividingBy: face.height)
        return r.hasChip && RowPainter.chip(r, face).insetBy(dx: -3, dy: -4).contains(CGPoint(x: p.x - gutter, y: y)) ? r.line : nil
    }

    func line(at p: CGPoint) -> UInt32? {
        let row = Int((p.y - Self.top) / face.height) - frame_.first
        return row >= 0 && row < frame_.rows.count ? frame_.rows[row].line : nil
    }

    // MARK: marks and carets

    private func marks(_ f: Frame, moves: Bool) {
        let lh = face.height
        var seen = Set<MarkKey>()
        var currents: (Int, Int)?
        var some = false
        for (i, r) in f.rows.enumerated() {
            let y = CGFloat(f.first + i - baseRow) * lh, key = RowKey(line: r.line, sub: r.sub)
            if r.isCurrent { currents = (currents?.0 ?? f.first + i, f.first + i) }
            var counts = [Int](repeating: 0, count: 9)
            for m in f.marks(r) {
                if m.kind == 0 { some = true }
                add(key, m, y, &counts, &seen, moves)
            }
            if state?.spell == true {
                for m in speller.marks(r, f, id) { add(key, m, y, &counts, &seen, moves) }
            }
        }
        for (k, l) in marks where !seen.contains(k) {
            marks[k] = nil
            l.removeFromSuperlayer()
        }
        let shown = prefs.currentLine && !some && currents != nil
        if shown, let c = currents {
            let to = CGRect(x: 0, y: CGFloat(c.0 - baseRow) * lh, width: bounds.width, height: CGFloat(c.1 - c.0 + 1) * lh)
            let old = currentLine.frame
            currentLine.frame = to
            if moves, !currentLine.isHidden, old.height == to.height { Motion.slide(currentLine, "position.y", from: old.minY - to.minY, spring: false, quick) }
        }
        currentLine.isHidden = !shown
    }

    private func add(_ key: RowKey, _ m: Frame.Mark, _ y: CGFloat, _ counts: inout [Int], _ seen: inout Set<MarkKey>, _ moves: Bool) {
        let k = MarkKey(row: key, kind: m.kind, index: counts[m.kind])
        counts[m.kind] += 1
        guard counts[m.kind] < 400 else { return }
        seen.insert(k)
        let lh = face.height
        let r: CGRect = switch m.kind {
        case 5: CGRect(x: m.x0, y: y + lh - 3, width: m.x1 - m.x0, height: 1.5)
        case 6: CGRect(x: m.x0, y: y + face.base + 2, width: m.x1 - m.x0, height: 1)
        case 8: CGRect(x: m.x0, y: y + face.base + 2, width: m.x1 - m.x0, height: 2)
        case 0: CGRect(x: m.x0, y: y, width: m.x1 - m.x0, height: lh)
        default: CGRect(x: m.x0 - 1, y: y + 1, width: m.x1 - m.x0 + 2, height: lh - 2)
        }
        if let l = marks[k] {
            let old = l.frame
            guard old != r else { return }
            l.frame = r
            if moves, m.kind == 0, !space.isDragging, Look.now.moves {
                // Its width and its place go together.
                Motion.slide(l, "bounds.size.width", from: old.width - r.width, spring: false, Island.Motion.glide)
                Motion.slide(l, "position.x", from: old.midX - r.midX, spring: false, Island.Motion.glide)
            }
            if moves, old.minY != r.minY { Motion.slide(l, "position.y", from: old.minY - r.minY, spring: true, Island.Motion.move) }
        } else {
            let l = Quiet()
            l.frame = r
            paint(l, m.kind)
            marksUnder.addSublayer(l)
            marks[k] = l
            if moves, m.kind != 0, m.kind != 5 { Motion.appear(l, Island.Motion.shade) }
        }
    }

    private func paint(_ l: CALayer, _ kind: Int) {
        let c = Look.now.paint
        l.cornerRadius = (1...4).contains(kind) || kind == 7 ? Island.Radius.mark - 1 : 0
        l.zPosition = kind == 0 ? 0 : 1
        l.backgroundColor = switch kind {
        case 0: space.hasKeys ? c.chosen : c.chosenAway
        case 1: c.highlight
        case 2: c.now
        case 3, 4: c.line
        case 5: c.text
        case 6: c.faint
        case 7: c.error.copy(alpha: 0.35)!
        default: c.error
        }
    }

    /// Selected text is grey where the keyboard isn't.
    func keysChanged() {
        for (k, l) in marks where k.kind == 0 { CATransaction.setDisableActions(true); paint(l, 0) }
        for c in carets { c.isHidden = !space.hasKeys }
        beat()
    }

    private var quick: Double { Date().timeIntervalSince(typed) < 0.3 ? Island.Motion.typing : Island.Motion.glide }

    func noteTyping() { typed = Date() }

    private func carets(_ f: Frame, moves: Bool) {
        let lh = face.height
        var at: [CGPoint] = []
        for (i, r) in f.rows.enumerated() {
            for x in f.carets(r) {
                let p = CGPoint(x: x, y: CGFloat(f.first + i - baseRow) * lh)
                // The main one is first: its layer is the one that glides.
                if f.first + i == f.caretRow, abs(x - f.caretX) < 0.01 { at.insert(p, at: 0) } else { at.append(p) }
            }
        }
        while carets.count < at.count {
            let l = Quiet()
            l.anchorPoint = .zero
            l.backgroundColor = Look.now.paint.accent
            l.cornerRadius = 1
            over.addSublayer(l)
            carets.append(l)
        }
        while carets.count > max(at.count, 1) { carets.removeLast().removeFromSuperlayer() }
        var moved = false
        for (l, p) in zip(carets, at) {
            let p = CGPoint(x: max(p.x - 1, 0), y: p.y)
            let old = l.position, was = l.bounds.height > 0 && l.opacity > 0
            l.bounds = CGRect(x: 0, y: 0, width: Island.Stroke.picked, height: lh)
            l.opacity = 1
            guard old != p || !was else { continue }
            moved = true
            l.position = p
            if moves, was, !space.isDragging {
                Motion.slide(l, "position.x", from: old.x - p.x, spring: false, quick)
                Motion.slide(l, "position.y", from: old.y - p.y, spring: false, quick)
            }
        }
        if at.isEmpty { for l in carets { l.opacity = 0 } }
        for c in carets { c.isHidden = !space.hasKeys }
        if moved { beat() }
    }

    /// The caret stands still while it moves, then blinks.
    private func beat() {
        blink?.invalidate()
        for c in carets { c.removeAnimation(forKey: "blink") }
        guard space.hasKeys, window != nil else { return }
        blink = Timer.scheduledTimer(withTimeInterval: 0.6, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                for c in self?.carets ?? [] {
                    let a = CAKeyframeAnimation(keyPath: "opacity")
                    a.values = [1, 0, 0, 1, 1]
                    a.keyTimes = [0, 0.08, 0.45, 0.53, 1]
                    a.duration = 1.1
                    a.repeatCount = .infinity
                    c.add(a, forKey: "blink")
                }
            }
        }
        blink?.tolerance = 0.1
    }

    /// The place that was found swells for a moment, to be seen.
    func pulse() {
        guard Look.now.moves, let l = marks.first(where: { $0.key.kind == 2 })?.value else { return }
        let a = CASpringAnimation(perceptualDuration: Island.Motion.move, bounce: 0)
        a.keyPath = "transform.scale"
        (a.fromValue, a.toValue) = (1.25, 1)
        a.duration = a.settlingDuration
        l.add(a, forKey: "pulse")
    }

    // MARK: scrolling

    override func layout() {
        super.layout()
        scroll.frame = bounds
        canvas.frame = bounds
        fit()
        tellSize()
        redraw(.scroll)
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        for (_, n) in nums { n.number = 0 }
        redraw(.all)
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { restyle() } else { blink?.invalidate() }
    }

    /// The core breaks lines to this width.
    private func tellSize() {
        guard bounds.width > 0, state != nil else { return }
        let w = max(bounds.width - gutter - Self.side, 1)
        room = w
        _ = core.size(view: id, width: Float(w), rows: UInt64(max(bounds.height / face.height, 1)))
    }

    /// The document is as high as its rows; a wide one as wide as its widest.
    private func fit() {
        let view = viewport
        guard view.width > 0 else { return }
        var h = Self.top * 2 + CGFloat(max(frame_.total, 1)) * face.height
        if prefs.overscroll, h > view.height * 0.6 { h += view.height * 0.6 }
        var w = view.width
        if state?.wrap == false {
            // It grows as wider rows are seen, and never shrinks under the pointer.
            wide = max(wide, frame_.widest)
            let need = gutter + wide + Self.side * 2
            if need > w { w = need }
        } else {
            wide = 0
        }
        let size = CGSize(width: w, height: max(h, view.height))
        if space.frame.size != size { space.setFrameSize(size) }
        let left = gutter
        if scroll.scrollerInsets.left != left, state?.wrap == false { scroll.scrollerInsets = NSEdgeInsets(top: 0, left: left, bottom: 0, right: 0) }
    }

    @objc private func moved() {
        redraw(.scroll)
        space.scrolled()
    }

    func scroll(to y: CGFloat, x: CGFloat? = nil, animated: Bool) {
        let clip = scroll.contentView, old = clip.bounds.origin
        var to = CGPoint(x: x ?? old.x, y: y)
        to.y = min(max(to.y, 0), max(space.frame.height - clip.bounds.height, 0)).rounded()
        to.x = min(max(to.x, 0), max(space.frame.width - clip.bounds.width, 0)).rounded()
        guard to != old else { return }
        let far = abs(to.y - old.y) > viewport.height
        if animated, !far, Look.now.moves {
            // What is between the two places is drawn too, until it is there.
            let lh = face.height, top = min(old.y, to.y), end = max(old.y, to.y) + viewport.height
            let new = (first: max(Int(top / lh) - 2, 0), last: Int(end / lh) + 2)
            cover = cover.map { (min($0.first, new.first), max($0.last, new.last)) } ?? new
            coverEnds += 1
            let mine = coverEnds
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in
                MainActor.assumeIsolated {
                    guard let self, self.coverEnds == mine else { return }
                    self.cover = nil
                    self.redraw(.scroll)
                }
            }
        }
        clip.scroll(to: to)
        scroll.reflectScrolledClipView(clip)
        if animated, !far {
            for l in [marksUnder, texts, over, numbers, under] {
                Motion.slide(l, "bounds.origin.y", from: old.y - to.y, spring: false, quick)
            }
            for l in [marksUnder, texts, over] where old.x != to.x { Motion.slide(l, "bounds.origin.x", from: old.x - to.x, spring: false, quick) }
        }
    }

    /// Brings the caret into sight: only as far as needed, or to the middle.
    func show(_ how: UInt32) {
        let lh = face.height, view = viewport
        let caret = rect(row: frame_.caretRow, x: frame_.caretX)
        var y = offset.y, x = offset.x
        let seen = caret.minY >= y + lh * 0.5 && caret.maxY <= y + view.height - lh * 0.5
        if how == 1 {
            if !(caret.minY >= y + lh * 2 && caret.maxY <= y + view.height - lh * 3) { y = caret.midY - view.height * 0.4 }
        } else if !seen {
            if caret.minY < y + lh { y = caret.minY - lh } else if caret.maxY > y + view.height - lh { y = caret.maxY - view.height + lh }
            if frame_.caretRow == 0 { y = 0 }
        }
        if state?.wrap == false {
            if caret.minX < x + gutter + 20 { x = max(caret.minX - gutter - view.width * 0.25, 0) } else if caret.maxX > x + view.width - 30 {
                wide = max(wide, frame_.caretX + 60)
                fit()
                x = caret.maxX - view.width * 0.75
            }
        }
        scroll(to: y, x: x, animated: true)
        if how == 1 { DispatchQueue.main.async { MainActor.assumeIsolated { self.pulse() } } }
    }

    // MARK: for tests

    struct Seen { var rows: Int, first: Int, layers: Int, marks: [Int: Int], carets: Int, numbers: [UInt32] }
    var seen: Seen {
        Seen(rows: rows.count, first: frame_.first, layers: texts.sublayers?.count ?? 0, marks: Dictionary(marks.keys.map { ($0.kind, 1) }, uniquingKeysWith: +), carets: carets.filter { $0.opacity > 0 }.count, numbers: nums.values.sorted { $0.y < $1.y }.filter { $0.bounds.width > 0 }.map(\.number))
    }
}
