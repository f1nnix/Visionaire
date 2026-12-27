import AppKit
import Islands

/// The way to everything: a field and rows, over the window. The words that
/// complete what is typed are the same rows in a small menu at the caret.
final class Palette: NSView, Painted {
    private let id: UInt32
    private let field = Field("", icon: "magnifyingglass", plain: true, role: .field)
    private let box = Area { $0.floating }, list = List(), line = Area { $0.line }
    private let shadow_ = Quiet()
    private(set) var state: PaletteState?
    private var anchor = CGRect.zero

    init(_ id: UInt32) {
        self.id = id
        super.init(frame: .zero)
        wantsLayer = true
        layer?.addSublayer(shadow_)
        box.layer?.masksToBounds = true
        box.layer?.cornerCurve = .continuous
        box.layer?.borderWidth = Island.Stroke.hairline
        addSubview(box)
        for v in [field, line, list] as [NSView] { box.addSubview(v) }
        list.textAt = 14
        field.lead = Island.Palette.text
        field.changed = { App.shared.send("palette.query", $0, in: id) }
        field.key = { [weak self] k in self?.key(k) ?? false }
        field.input.setAccessibilityIdentifier("palette")
        list.press = { [weak self] i, _ in
            guard let self, let n = self.list.items.firstIndex(where: { $0.id == i.id }) else { return }
            App.shared.send("palette.pick", String(n), in: id)
        }
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    private var small: Bool { state?.mode == "complete" }
    var isSmall: Bool { small }

    func repaint() {
        shadow_.shadowColor = NSColor.black.cgColor
        shadow_.backgroundColor = Look.now.paint.floating
        box.layer?.borderColor = Look.now.paint.line
    }

    private func key(_ k: String) -> Bool {
        switch k {
        case "moveDown:": App.shared.send("palette.by", "1", in: id)
        case "moveUp:": App.shared.send("palette.by", "-1", in: id)
        case "pageDown:", "scrollPageDown:": App.shared.send("palette.by", "10", in: id)
        case "pageUp:", "scrollPageUp:": App.shared.send("palette.by", "-10", in: id)
        case "moveToBeginningOfDocument:": App.shared.send("palette.to", "0", in: id)
        case "moveToEndOfDocument:": App.shared.send("palette.to", "100000", in: id)
        case "insertNewline:", "insertTab:": App.shared.send("palette.pick", "", in: id)
        case "cancelOperation:": App.shared.send("palette.close", "", in: id)
        default: return false
        }
        return true
    }

    static func hint(_ mode: String) -> String {
        switch mode {
        case "commands": L("What to do")
        case "files": L("Name of a file")
        case "symbols": L("Name of a symbol")
        case "line": L("Line, or line:column")
        case "unicode": L("Number of a letter")
        case "surround": L("What goes around")
        case "syntax": L("Syntax")
        case "encoding": L("Text Encoding")
        default: ""
        }
    }

    func show(_ s: PaletteState, at caret: CGRect) {
        let fresh = state == nil || state?.mode != s.mode
        state = s
        anchor = caret
        field.isHidden = small
        line.isHidden = small
        if fresh {
            field.hint = Palette.hint(s.mode)
            field.text = s.query
        }
        list.rowHeight = small ? Island.Menu.row : Island.Palette.row
        list.inset = small ? Island.Menu.pad : Island.Palette.inset
        list.textAt = small ? 9 : Island.Palette.text - Island.Palette.inset
        list.show(s.rows.enumerated().map { i, r in
            // Letters by their place among characters, as the core counts them.
            var at: [Int] = []
            if !r.hits.isEmpty {
                var units = 0
                let wanted = Set(r.hits)
                for (k, c) in r.title.unicodeScalars.enumerated() {
                    if wanted.contains(UInt32(k)) { at.append(units) }
                    units += c.utf16.count
                }
            }
            return Item(id: String(i), title: r.title, detail: r.detail, dim: r.id.isEmpty, on: r.on, side: Menus.pretty(r.key), hits: at)
        }, animated: false)
        list.picked = String(s.picked)
        place(fresh: fresh)
        list.reveal(list.picked)
        if fresh {
            alphaValue = 0
            Motion.fade(Island.Motion.appear) { animator().alphaValue = 1 }
            if let l = layer, Look.now.moves, !small {
                Motion.slide(l, "position.y", from: -6, spring: false, Island.Motion.appear)
            }
            if !small { field.focus() }
        }
    }

    func hide() {
        state = nil
        Motion.fade { animator().alphaValue = 0 } done: { [weak self] in if self?.state == nil { self?.removeFromSuperview() } }
    }

    private func place(fresh: Bool) {
        guard let s = state, let all = superview?.bounds else { return }
        let r: CGRect
        if small {
            let h = min(CGFloat(s.rows.count) * Island.Menu.row, Island.Menu.max - Island.Menu.pad * 2) + Island.Menu.pad * 2
            var y = anchor.maxY + Island.Menu.away
            if y + h > all.height - 8 { y = anchor.minY - Island.Menu.away - h }
            r = CGRect(x: min(max(anchor.minX - 14, 8), all.width - Island.Menu.width - 8), y: y, width: Island.Menu.width, height: h)
        } else {
            let w = min(Island.Palette.width, all.width - 40), top = max(min(all.height * 0.12, 90), 46)
            let most = min(Island.Palette.listMax, all.height - top - Island.Palette.head - 40)
            let h = min(CGFloat(s.rows.count) * Island.Palette.row, most)
            r = CGRect(x: ((all.width - w) / 2).rounded(), y: top, width: w, height: Island.Palette.head + (h > 0 ? h + Island.Palette.inset * 2 : 0))
        }
        let apply = {
            self.frame = r
            self.needsLayout = true
            self.layoutSubtreeIfNeeded()
        }
        if fresh || small { apply() } else { Motion.move(apply) }
    }

    override func layout() {
        super.layout()
        let radius = small ? Island.Radius.floating : Island.Radius.palette
        box.frame = bounds
        box.layer?.cornerRadius = radius
        let s = small ? Island.Shadow.menu : Island.Shadow.palette
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        shadow_.frame = bounds
        shadow_.cornerRadius = radius
        shadow_.shadowOpacity = Float(s.opacity)
        shadow_.shadowRadius = s.radius
        shadow_.shadowOffset = CGSize(width: 0, height: s.y)
        CATransaction.commit()
        let head: CGFloat = small ? 0 : Island.Palette.head, pad = small ? Island.Menu.pad : Island.Palette.inset
        field.frame = CGRect(x: 0, y: 0, width: bounds.width, height: head)
        line.frame = CGRect(x: 0, y: head - 0.5, width: bounds.width, height: list.items.isEmpty ? 0 : Island.Stroke.hairline)
        list.frame = CGRect(x: 0, y: head + (list.items.isEmpty ? 0 : pad), width: bounds.width, height: max(bounds.height - head - pad * 2, 0))
    }
}

/// Says what happened where it can't be seen.
final class Toast: NSView, Painted {
    private let label = Label(.small)
    private var ends: Timer?

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Island.Radius.floating
        layer?.cornerCurve = .continuous
        layer?.borderWidth = Island.Stroke.hairline
        let s = Island.Shadow.menu
        shadow = NSShadow()
        layer?.shadowOpacity = Float(s.opacity)
        layer?.shadowRadius = s.radius
        layer?.shadowOffset = CGSize(width: 0, height: -s.y)
        addSubview(label)
        setAccessibilityIdentifier("toast")
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override func hitTest(_ p: NSPoint) -> NSView? { nil }
    func repaint() {
        layer?.backgroundColor = Look.now.paint.floating
        layer?.borderColor = Look.now.paint.line
    }
    var text: String { label.stringValue }

    func say(_ s: String, in v: NSView) {
        let new = superview == nil || alphaValue == 0
        label.stringValue = s
        let h = label.intrinsicContentSize.height, w = min(label.wide + 1 + Island.Toast.pad * 2, Island.Toast.max, v.bounds.width - 40)
        label.frame = CGRect(x: Island.Toast.pad, y: 9, width: w - Island.Toast.pad * 2, height: h)
        let r = CGRect(x: ((v.bounds.width - w) / 2).rounded(), y: v.bounds.height - Island.Toast.bottom - h - 18, width: w, height: h + 18)
        if new {
            frame = r
            v.addSubview(self)
            alphaValue = 0
            Motion.fade(Island.Motion.appear) { animator().alphaValue = 1 }
        } else {
            Motion.move { self.frame = r }
        }
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [.announcement: s, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        ends?.invalidate()
        ends = Timer.scheduledTimer(withTimeInterval: 1.6 + Double(s.count) * 0.03, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                Motion.fade(Island.Motion.leave) { self?.animator().alphaValue = 0 } done: { if self?.alphaValue == 0 { self?.removeFromSuperview() } }
            }
        }
    }
}
