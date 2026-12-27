import AppKit
import Islands

/// Takes its colours again when the theme or the look changed.
@MainActor protocol Painted: NSView { func repaint() }

extension NSView {
    func repaintAll() {
        (self as? any Painted)?.repaint()
        for v in subviews { v.repaintAll() }
    }
}

/// A plain area with a colour of the theme.
class Area: NSView, Painted {
    var color: ((Paint) -> CGColor)? { didSet { repaint() } }
    init(_ color: ((Paint) -> CGColor)? = nil) {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        self.color = color
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }
    override func updateLayer() {}
    func repaint() { layer?.backgroundColor = color?(Look.now.paint) }
}

/// The empty part of a bar: it drags the window, and two clicks do what the
/// system is set to do with a title bar.
final class Grip: Area {
    var twice: (() -> Void)?
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {
        guard let window else { return }
        guard event.clickCount == 2 else { return window.performDrag(with: event) }
        if let twice { return twice() }
        switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
        case "Minimize": window.performMiniaturize(nil)
        case "None": break
        default: window.performZoom(nil)
        }
    }
}

/// Catches the pointer over a line between two panels and moves with it.
final class Splitter: Area {
    var value: () -> CGFloat = { 0 }, drag: (CGFloat) -> Void = { _ in }, reset: () -> Void = {}
    var isVertical = true { didSet { window?.invalidateCursorRects(for: self) } }
    private var start: (at: CGFloat, value: CGFloat)?
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func resetCursorRects() { addCursorRect(bounds, cursor: isVertical ? .resizeLeftRight : .resizeUpDown) }
    private func at(_ e: NSEvent) -> CGFloat { isVertical ? e.locationInWindow.x : -e.locationInWindow.y }
    override func mouseDown(with e: NSEvent) {
        if e.clickCount == 2 { return reset() }
        start = (at(e), value())
    }
    override func mouseDragged(with e: NSEvent) { if let start { drag(start.value + at(e) - start.at) } }
    override func mouseUp(with e: NSEvent) { start = nil }
}

/// Draws from edge to edge: the system's own cell keeps 2 points at each side
/// and doesn't count them.
private final class LabelCell: NSTextFieldCell {
    private var text: NSAttributedString {
        let s = NSMutableAttributedString(attributedString: attributedStringValue), p = NSMutableParagraphStyle()
        p.alignment = alignment
        p.lineBreakMode = wraps ? .byWordWrapping : lineBreakMode
        s.addAttribute(.paragraphStyle, value: p, range: NSRange(location: 0, length: s.length))
        return s
    }
    override func drawInterior(withFrame f: NSRect, in v: NSView) { text.draw(with: f, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine]) }
    override func select(withFrame r: NSRect, in v: NSView, editor: NSText, delegate: Any?, start: Int, length: Int) {
        super.select(withFrame: r.offsetBy(dx: -2, dy: 0).insetBy(dx: 0, dy: 0), in: v, editor: editor, delegate: delegate, start: start, length: length)
    }
}

/// A line of text that isn't edited.
final class Label: NSTextField, Painted {
    override class var cellClass: AnyClass? { get { LabelCell.self } set {} }
    var ink: KeyPath<Island.Colors, Island.Ink> { didSet { repaint() } }
    init(_ role: Island.Text, _ ink: KeyPath<Island.Colors, Island.Ink> = \.text, _ text: String = "") {
        self.ink = ink
        super.init(frame: .zero)
        isEditable = false
        isSelectable = false
        isBordered = false
        drawsBackground = false
        font = role.native
        lineBreakMode = .byTruncatingTail
        cell?.truncatesLastVisibleLine = true
        maximumNumberOfLines = 1
        stringValue = text
        wantsLayer = true
        // While its place changes the letters keep their shape, and only the
        // layer moves: otherwise AppKit steps the frame itself.
        layerContentsPlacement = .left
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    func repaint() { textColor = Look.now.color(ink) }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    /// The words are cut to the new width at once, also on the way there.
    override func setFrameSize(_ s: NSSize) {
        if s != frame.size { needsDisplay = true }
        super.setFrameSize(s)
    }
    var wide: CGFloat { stringValue.isEmpty ? 0 : ceil(attributedStringValue.size().width) + 1 }
    /// Another text fades in the place of the old one.
    func say(_ s: String, fades: Bool = true) {
        guard s != stringValue else { return }
        if fades, window != nil { Motion.cross(layer) }
        stringValue = s
    }
}

/// Something to press, with a shade under the pointer.
class Pressed: NSControl, Painted {
    var press: () -> Void = {}
    var isOn = false { didSet { if isOn != oldValue { shade(); setAccessibilityValue(isOn ? 1 : 0) } } }
    private(set) var isOver = false { didSet { if isOver != oldValue { shade() } } }
    private var isDown = false { didSet { shade() } }
    /// Opens a menu: at once, not when the button is let go.
    var opensMenu = false

    init(_ name: String) {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        layer?.cornerRadius = Island.Radius.control
        layer?.cornerCurve = .continuous
        toolTip = name
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(name)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .activeInKeyWindow], owner: self))
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override var isEnabled: Bool { didSet { alphaValue = isEnabled ? 1 : 0.35; shade() } }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    func repaint() { needsDisplay = true; shade() }

    var lit: Bool { isOn || isDown || (isOver && isEnabled) }
    func shade() {
        guard let layer else { return }
        CATransaction.begin()
        CATransaction.setAnimationDuration(Look.now.fades ? Island.Motion.shade : 0)
        let c = lit ? Look.now.paint.row : Look.now.paint.row.copy(alpha: 0)
        let a = CABasicAnimation(keyPath: "backgroundColor")
        a.fromValue = layer.presentation()?.backgroundColor ?? layer.backgroundColor
        layer.backgroundColor = c
        if Look.now.fades { layer.add(a, forKey: "shade") }
        CATransaction.commit()
    }

    override func mouseEntered(with e: NSEvent) { isOver = true }
    override func mouseExited(with e: NSEvent) { isOver = false }
    override func mouseDown(with e: NSEvent) {
        guard isEnabled else { return }
        if opensMenu { isDown = true; press(); isDown = false; isOver = false; return }
        isDown = true
        while let n = window?.nextEvent(matching: [.leftMouseUp, .leftMouseDragged]) {
            let inside = bounds.contains(convert(n.locationInWindow, from: nil))
            if n.type == .leftMouseUp {
                isDown = false
                if inside { press() }
                return
            }
            if isDown != inside { isDown = inside }
        }
    }
    override func accessibilityPerformPress() -> Bool {
        guard isEnabled else { return false }
        press()
        return true
    }
    override func viewDidHide() { super.viewDidHide(); isOver = false }
}

/// An icon of a bar.
final class BarButton: Pressed {
    private let image = NSImageView()
    var symbol: String { didSet { if symbol != oldValue { draw_() } } }

    init(_ symbol: String, _ name: String, size: CGFloat = Island.Icon.bar, _ press: @escaping () -> Void = {}) {
        self.symbol = symbol
        super.init(name)
        self.press = press
        image.symbolConfiguration = .init(pointSize: size, weight: .regular)
        image.imageScaling = .scaleNone
        image.layerContentsRedrawPolicy = .onSetNeedsDisplay
        image.setAccessibilityElement(false)
        addSubview(image)
        draw_()
        repaint()
        setFrameSize(NSSize(width: Island.Button.width, height: Island.Button.height))
    }
    required init?(coder: NSCoder) { fatalError() }
    private func draw_() { image.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) }
    override func layout() { super.layout(); image.frame = bounds }
    override func hitTest(_ p: NSPoint) -> NSView? { super.hitTest(p) == nil ? nil : self }
    override func repaint() { super.repaint(); image.contentTintColor = Look.now.color(\.dim) }
}

/// Words to press: in the accent in a panel, quiet in a strip.
final class WordButton: Pressed {
    let label: Label
    var pad: CGFloat = 8

    init(_ text: String, quiet: Bool = false, _ press: @escaping () -> Void = {}) {
        label = Label(.small, quiet ? \.dim : \.accent, text)
        super.init(text)
        toolTip = nil
        self.press = press
        addSubview(label)
        fit()
    }
    required init?(coder: NSCoder) { fatalError() }
    var text: String {
        get { label.stringValue }
        set { if newValue != label.stringValue { label.stringValue = newValue; setAccessibilityLabel(newValue); fit() } }
    }
    private func fit() { setFrameSize(NSSize(width: label.wide + pad * 2, height: Island.Button.height)); needsLayout = true }
    override func layout() {
        super.layout()
        let h = label.intrinsicContentSize.height
        label.frame = CGRect(x: pad, y: ((bounds.height - h) / 2).rounded(), width: max(bounds.width - pad * 2, 0), height: h)
    }
    override func hitTest(_ p: NSPoint) -> NSView? { super.hitTest(p) == nil ? nil : self }
}

/// A field without a border, on a shade.
final class Field: Area, NSTextFieldDelegate {
    let input = Input()
    var changed: (String) -> Void = { _ in }
    /// The selectors of keys that aren't letters; true if it was taken.
    var key: (String) -> Bool = { _ in false }
    private let icon: NSImageView?
    var room: CGFloat = 0 { didSet { needsLayout = true } }

    final class Input: NSTextField {
        override func becomeFirstResponder() -> Bool {
            let ok = super.becomeFirstResponder()
            (currentEditor() as? NSTextView)?.insertionPointColor = Look.now.color(\.accent)
            return ok
        }
    }

    init(_ hint: String, icon symbol: String? = nil, plain: Bool = false, role: Island.Text = .row) {
        icon = symbol.map { NSImageView(image: NSImage(systemSymbolName: $0, accessibilityDescription: nil)!) }
        super.init(plain ? nil : { $0.row })
        layer?.cornerRadius = Island.Radius.control
        layer?.cornerCurve = .continuous
        input.isBordered = false
        input.drawsBackground = false
        input.focusRingType = .none
        input.font = role.native
        input.delegate = self
        input.cell?.isScrollable = true
        input.cell?.wraps = false
        input.cell?.usesSingleLineMode = true
        input.setAccessibilityLabel(hint)
        self.hint = hint
        addSubview(input)
        if let icon {
            icon.symbolConfiguration = .init(pointSize: plain ? Island.Icon.field : Island.Icon.row, weight: .regular)
            addSubview(icon)
        }
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    var hint = "" { didSet { repaint() } }
    override func repaint() {
        super.repaint()
        input.textColor = Look.now.color(\.text)
        input.placeholderAttributedString = NSAttributedString(string: hint, attributes: [.foregroundColor: Look.now.color(\.faint), .font: input.font as Any])
        icon?.contentTintColor = Look.now.color(\.dim)
    }

    var text: String {
        get { input.stringValue }
        set { if input.stringValue != newValue { input.stringValue = newValue } }
    }
    var isEdited: Bool { input.currentEditor() != nil }
    /// Room left of the text; the palette's field needs more.
    var lead: CGFloat = 8 { didSet { needsLayout = true } }

    override func layout() {
        super.layout()
        let h = input.intrinsicContentSize.height
        var x = lead
        if let icon {
            icon.frame = CGRect(x: lead == 8 ? 6 : 16, y: 0, width: 18, height: bounds.height)
            x = lead == 8 ? 28 : lead
        }
        input.frame = CGRect(x: x - 2, y: ((bounds.height - h) / 2).rounded(), width: max(bounds.width - x - 6 - room, 10), height: h)
    }

    func focus() {
        window?.makeFirstResponder(input)
        input.currentEditor()?.selectAll(nil)
    }

    func controlTextDidChange(_ n: Notification) {
        if (input.currentEditor() as? NSTextView)?.hasMarkedText() == true { return }
        changed(input.stringValue)
    }
    func control(_ c: NSControl, textView: NSTextView, doCommandBy s: Selector) -> Bool { key(NSStringFromSelector(s)) }
    override func mouseDown(with e: NSEvent) { window?.makeFirstResponder(input) }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .iBeam) }
}

/// What one row of a list shows.
struct Item: Equatable {
    var id: String
    var title: String
    var detail = ""
    var icon = ""
    var depth = 0
    /// Folds, and whether it is open.
    var arrow: Bool?
    var strong = false, dim = false, accent = false, on = false
    /// At the right edge: a key or a number.
    var side = ""
    /// Letters of the title that stand out: places in UTF-16.
    var hits: [Int] = []
    /// A heading of a group.
    var isHead = false
    var dot = false
}

/// Rows of one kind for the whole program: files, symbols, places, commands.
final class List: Area, NSTableViewDataSource, NSTableViewDelegate {
    private(set) var items: [Item] = []
    let table = Table()
    let scroll = NSScrollView()
    private let shadeLayer = Quiet()
    var rowHeight: CGFloat = Island.Row.height
    /// From the edges to the shade of a row.
    var inset: CGFloat = 0
    /// From the shade to the text of rows without icons.
    var textAt: CGFloat = 10
    var picked: String? { didSet { if picked != oldValue { shade(animated: true) } } }
    var press: (Item, NSEvent) -> Void = { _, _ in }
    var twice: (Item) -> Void = { _ in }
    var arrowPress: ((Item) -> Void)?
    var menuFor: ((Item?) -> NSMenu?)?
    var key: (NSEvent, List) -> Bool = { _, _ in false }
    var dragged: ((Item) -> NSPasteboardWriting?)?
    var renamed: ((Item, String) -> Void)?

    final class Table: NSTableView {
        weak var list: List?
        override var acceptsFirstResponder: Bool { list?.takesKeys ?? false }
        override func keyDown(with e: NSEvent) { if let list, list.key(e, list) { return } else { super.keyDown(with: e) } }
        override func menu(for e: NSEvent) -> NSMenu? {
            let r = row(at: convert(e.locationInWindow, from: nil))
            guard let list else { return nil }
            return list.menuFor?(r >= 0 && r < list.items.count ? list.items[r] : nil)
        }
        override func mouseDown(with e: NSEvent) {
            let p = convert(e.locationInWindow, from: nil), r = row(at: p)
            guard let list, r >= 0, r < list.items.count else { if list?.takesKeys == true { window?.makeFirstResponder(self) }; return }
            let i = list.items[r]
            guard !i.isHead else { return }
            if list.takesKeys { window?.makeFirstResponder(self) }
            if i.arrow != nil, let f = list.arrowPress, p.x < list.inset + CGFloat(i.depth) * Island.Row.indent + Island.Row.icon + 2 { return f(i) }
            if e.clickCount == 2 { return list.twice(i) }
            // Taken and dragged away, or only pressed.
            if let give = list.dragged {
                while let n = window?.nextEvent(matching: [.leftMouseUp, .leftMouseDragged]) {
                    if n.type == .leftMouseUp { break }
                    if hypot(n.locationInWindow.x - e.locationInWindow.x, n.locationInWindow.y - e.locationInWindow.y) > 4 {
                        guard let w = give(i), let v = view(atColumn: 0, row: r, makeIfNecessary: false) else { return }
                        let d = NSDraggingItem(pasteboardWriter: w)
                        d.setDraggingFrame(rect(ofRow: r), contents: v.picture())
                        beginDraggingSession(with: [d], event: e, source: list)
                        return
                    }
                }
            }
            list.press(i, e)
        }
    }

    init(takesKeys: Bool = false) {
        self.takesKeys = takesKeys
        super.init()
        table.list = self
        table.headerView = nil
        table.backgroundColor = .clear
        table.style = .plain
        table.intercellSpacing = .zero
        table.selectionHighlightStyle = .none
        table.focusRingType = .none
        table.addTableColumn(NSTableColumn(identifier: .init("one")))
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        table.wantsLayer = true
        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        addSubview(scroll)
        shadeLayer.cornerRadius = Island.Radius.row
        shadeLayer.cornerCurve = .continuous
        shadeLayer.zPosition = -1
        table.layer?.addSublayer(shadeLayer)
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    let takesKeys: Bool

    override func repaint() {
        super.repaint()
        shadeLayer.backgroundColor = Look.now.paint.row
        table.enumerateAvailableRowViews { v, _ in v.repaintAll(); for s in v.subviews { s.needsDisplay = true } }
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        table.tableColumns[0].width = bounds.width
        shade(animated: false)
    }

    var height: CGFloat { CGFloat(items.count) * rowHeight }

    /// Rows that stay move to their new places, new ones fade in.
    func show(_ new: [Item], animated: Bool = true) {
        guard new != items else { return }
        let old = items
        items = new
        let calm = !animated || window == nil || !Look.now.moves || old.isEmpty || new.isEmpty || max(old.count, new.count) > 3000
        if old.map(\.id) == new.map(\.id) {
            for i in new.indices where old[i] != new[i] { (table.view(atColumn: 0, row: i, makeIfNecessary: false) as? Row)?.item = new[i] }
        } else if calm {
            table.reloadData()
        } else {
            let d = new.map(\.id).difference(from: old.map(\.id))
            if d.count > 400 {
                table.reloadData()
            } else {
                NSAnimationContext.runAnimationGroup { c in
                    c.duration = Island.Motion.move
                    c.timingFunction = Motion.curve
                    table.beginUpdates()
                    for x in d {
                        switch x {
                        case .remove(let o, _, _): table.removeRows(at: [o], withAnimation: .effectFade)
                        case .insert(let o, _, _): table.insertRows(at: [o], withAnimation: .effectFade)
                        }
                    }
                    table.endUpdates()
                }
                for i in new.indices { if let v = table.view(atColumn: 0, row: i, makeIfNecessary: false) as? Row, v.item != new[i] { v.item = new[i] } }
            }
        }
        shade(animated: animated)
    }

    private func shade(animated: Bool) {
        guard let i = picked.flatMap({ p in items.firstIndex { $0.id == p } }) else { shadeLayer.opacity = 0; return }
        let r = table.rect(ofRow: i).insetBy(dx: inset, dy: 0)
        let old = shadeLayer.frame, seen = shadeLayer.opacity > 0
        shadeLayer.frame = r
        shadeLayer.opacity = 1
        if animated, seen, old.height == r.height { Motion.slide(shadeLayer, "position.y", from: old.minY - r.minY, spring: false, Island.Motion.glide) }
    }

    func reveal(_ id: String?) {
        guard let id, let i = items.firstIndex(where: { $0.id == id }) else { return }
        table.scrollRowToVisible(i)
    }

    /// The item so many rows from the picked one.
    func near(_ by: Int) -> Item? {
        let all = items.indices.filter { !items[$0].isHead }
        guard !all.isEmpty else { return nil }
        guard let now = picked.flatMap({ p in all.firstIndex { items[$0].id == p } }) else { return items[by > 0 ? all.first! : all.last!] }
        return items[all[min(max(now + by, 0), all.count - 1)]]
    }

    func numberOfRows(in t: NSTableView) -> Int { items.count }
    func tableView(_ t: NSTableView, heightOfRow r: Int) -> CGFloat { rowHeight }
    func tableView(_ t: NSTableView, shouldSelectRow r: Int) -> Bool { false }
    func tableView(_ t: NSTableView, viewFor c: NSTableColumn?, row: Int) -> NSView? {
        let v = t.makeView(withIdentifier: .init("row"), owner: nil) as? Row ?? Row()
        v.identifier = .init("row")
        v.list = self
        v.item = items[row]
        return v
    }

    /// The name is written over in the row itself.
    func rename(_ id: String) {
        guard let i = items.firstIndex(where: { $0.id == id }) else { return }
        table.scrollRowToVisible(i)
        (table.view(atColumn: 0, row: i, makeIfNecessary: true) as? Row)?.rename()
    }

    final class Row: NSView, NSTextFieldDelegate {
        weak var list: List?
        private var over = false { didSet { if over != oldValue { needsDisplay = true } } }
        private var field: NSTextField?
        private var arrowLayer: Quiet?
        var item = Item(id: "", title: "") {
            didSet {
                guard item != oldValue else { return }
                needsDisplay = true
                setAccessibilityLabel(item.title)
                setAccessibilityHelp(item.detail.isEmpty ? nil : item.detail)
                turn(from: oldValue)
            }
        }

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            layerContentsRedrawPolicy = .onSetNeedsDisplay
            addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .activeInKeyWindow], owner: self))
            setAccessibilityElement(true)
            setAccessibilityRole(.row)
        }
        required init?(coder: NSCoder) { fatalError() }
        override var isFlipped: Bool { true }
        override func mouseEntered(with e: NSEvent) { over = !item.isHead }
        override func mouseExited(with e: NSEvent) { over = false }
        override func prepareForReuse() { super.prepareForReuse(); over = false; field?.removeFromSuperview(); field = nil }
        override func accessibilityPerformPress() -> Bool {
            list?.press(item, NSEvent())
            return true
        }

        /// The arrow turns together with the rows under it.
        private func turn(from old: Item) {
            guard item.arrow != nil else { arrowLayer?.isHidden = true; return }
            let l = arrowLayer ?? Quiet()
            if arrowLayer == nil {
                arrowLayer = l
                let m = Quiet()
                l.bounds = CGRect(x: 0, y: 0, width: 9, height: 9)
                m.frame = l.bounds
                m.contentsGravity = .resizeAspect
                m.contents = Row.arrow
                l.mask = m
                layer?.addSublayer(l)
            }
            l.isHidden = false
            l.backgroundColor = Look.now.paint.dim
            l.position = CGPoint(x: (list?.inset ?? 0) + Island.Row.arrow + 8 + CGFloat(item.depth) * Island.Row.indent, y: (list?.rowHeight ?? 28) / 2)
            let to: CGFloat = item.arrow == true ? .pi / 2 : 0
            let was = l.value(forKeyPath: "transform.rotation.z") as? CGFloat ?? 0
            l.setValue(to, forKeyPath: "transform.rotation.z")
            if old.id == item.id, was != to { Motion.slide(l, "transform.rotation.z", from: was - to, spring: true, Island.Motion.move) }
        }

        private static let arrow: CGImage? = {
            let i = NSImage(systemSymbolName: "chevron.right", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: Island.Icon.small, weight: .semibold))
            var r = CGRect(x: 0, y: 0, width: 24, height: 24)
            return i?.cgImage(forProposedRect: &r, context: nil, hints: [.ctm: AffineTransform(scale: 3)])
        }()

        private static var icons: [String: NSImage] = [:]
        private static func icon(_ name: String, _ color: NSColor) -> NSImage? {
            let k = "\(name) \(color.usingColorSpace(.sRGB)?.description ?? "")"
            if let i = icons[k] { return i }
            let i = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: Island.Icon.row, weight: .regular).applying(.init(paletteColors: [color])))
            icons[k] = i
            return i
        }

        private var textX: CGFloat {
            guard let list else { return 0 }
            let x = list.inset + CGFloat(item.depth) * Island.Row.indent
            return x + (item.icon.isEmpty ? (item.arrow == nil ? list.textAt : Island.Row.icon + 2) : (item.arrow == nil && list.textAt < 20 ? 32 : Island.Row.label))
        }

        override func draw(_ dirty: NSRect) {
            guard let list, field == nil || true else { return }
            let look = Look.now, h = bounds.height
            if arrowLayer != nil { arrowLayer?.backgroundColor = look.paint.dim }
            if over, item.id != list.picked {
                look.color(\.rowHover).setFill()
                NSBezierPath(roundedRect: bounds.insetBy(dx: list.inset, dy: 0), xRadius: Island.Radius.row, yRadius: Island.Radius.row).fill()
            }
            let x = textX
            if !item.icon.isEmpty, let i = Row.icon(item.icon, look.color(\.dim).usingColorSpace(.sRGB) ?? .gray) {
                let mid = x - (Island.Row.label - Island.Row.icon - Island.Row.iconBox / 2)
                i.draw(in: CGRect(x: (mid - i.size.width / 2).rounded(), y: ((h - i.size.height) / 2).rounded(), width: i.size.width, height: i.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
            let role: Island.Text = item.isHead ? .caption : item.strong ? .rowStrong : .row
            let color = item.isHead || item.dim ? look.color(\.dim) : item.accent ? look.color(\.accent) : look.color(\.text)
            var end = bounds.width - list.inset - Island.Row.count
            if item.on {
                if let i = Row.icon("checkmark", look.color(\.accent).usingColorSpace(.sRGB) ?? .gray) {
                    end -= i.size.width
                    i.draw(in: CGRect(x: end, y: ((h - i.size.height) / 2).rounded(), width: i.size.width, height: i.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
                    end -= 8
                }
            }
            if item.dot {
                look.color(\.dim).setFill()
                NSBezierPath(ovalIn: CGRect(x: end - 6, y: h / 2 - 3, width: 6, height: 6)).fill()
                end -= 14
            }
            func write(_ s: NSAttributedString, x: CGFloat, width: CGFloat) {
                let size = s.size()
                s.draw(with: CGRect(x: x, y: ((h - size.height) / 2).rounded(), width: width, height: size.height), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
            }
            let cut = NSMutableParagraphStyle()
            cut.lineBreakMode = .byTruncatingTail
            if !item.side.isEmpty {
                let s = NSAttributedString(string: item.side, attributes: [.font: Island.Text.number.native, .foregroundColor: look.color(\.dim)])
                let w = ceil(s.size().width)
                write(s, x: end - w, width: w + 1)
                end -= w + 10
            }
            let t = NSMutableAttributedString(string: item.title, attributes: [.font: role.native, .foregroundColor: color, .paragraphStyle: cut])
            for r in item.hits where r < t.length { t.addAttributes([.font: Island.Text.rowStrong.native], range: NSRange(location: r, length: 1)) }
            let w = min(ceil(t.size().width) + 1, max(end - x, 0))
            if field == nil { write(t, x: x, width: w) }
            if !item.detail.isEmpty, end - x - w > 40 {
                let d = NSAttributedString(string: item.detail, attributes: [.font: Island.Text.small.native, .foregroundColor: look.color(\.dim), .paragraphStyle: cut])
                write(d, x: x + w + 8, width: end - x - w - 8)
            }
        }

        func rename() {
            guard let list, field == nil else { return }
            let f = NSTextField(string: item.title)
            f.isBordered = false
            f.focusRingType = .none
            f.drawsBackground = true
            f.backgroundColor = Look.now.color(\.host)
            f.textColor = Look.now.color(\.text)
            f.font = Island.Text.row.native
            f.wantsLayer = true
            f.layer?.cornerRadius = Island.Radius.mark
            f.layer?.borderWidth = Island.Stroke.line
            f.layer?.borderColor = Look.now.paint.accent
            f.cell?.isScrollable = true
            f.cell?.usesSingleLineMode = true
            f.delegate = self
            let h = f.intrinsicContentSize.height
            f.frame = CGRect(x: textX - 3, y: ((bounds.height - h - 2) / 2).rounded(), width: max(bounds.width - textX - list.inset - 4, 40), height: h + 2)
            addSubview(f)
            field = f
            needsDisplay = true
            window?.makeFirstResponder(f)
            // The name without its ending is chosen.
            let stem = (item.title as NSString).deletingPathExtension.utf16.count
            f.currentEditor()?.selectedRange = NSRange(location: 0, length: stem)
        }

        private func finish(_ take: Bool) {
            guard let f = field else { return }
            field = nil
            let s = f.stringValue
            f.delegate = nil
            f.removeFromSuperview()
            needsDisplay = true
            if let list, list.takesKeys { window?.makeFirstResponder(list.table) }
            if take, !s.isEmpty { list?.renamed?(item, s) } else { list?.renamed?(item, "") }
        }
        func controlTextDidEndEditing(_ n: Notification) { finish(true) }
        func control(_ c: NSControl, textView: NSTextView, doCommandBy s: Selector) -> Bool {
            if s == #selector(cancelOperation(_:)) { finish(false); return true }
            if s == #selector(insertNewline(_:)) { finish(true); return true }
            return false
        }
    }
}

extension List: NSDraggingSource {
    func draggingSession(_ s: NSDraggingSession, sourceOperationMaskFor c: NSDraggingContext) -> NSDragOperation { [.copy, .move, .generic] }
}

extension NSView {
    /// What it looks like now, as a picture.
    func picture(_ scale: CGFloat = 2) -> NSImage {
        let i = NSImage(size: bounds.size)
        guard bounds.width > 0, bounds.height > 0, let r = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(bounds.width * scale), pixelsHigh: Int(bounds.height * scale), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0), let c = NSGraphicsContext(bitmapImageRep: r) else { return i }
        r.size = bounds.size
        c.cgContext.scaleBy(x: scale, y: scale)
        if isFlipped {
            c.cgContext.translateBy(x: 0, y: bounds.height)
            c.cgContext.scaleBy(x: 1, y: -1)
        }
        layer?.render(in: c.cgContext)
        i.addRepresentation(r)
        return i
    }
}
