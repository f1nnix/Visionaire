import AppKit
import Islands

/// The strip of tabs: there only when there is more than one.
final class TabStrip: Area {
    private var tabs: [UInt32: TabView] = [:]
    private var order: [TabState] = []
    private var active: UInt32 = 0
    private var shift: CGFloat = 0
    private var held: (tab: TabView, dx: CGFloat, to: Int)?
    private let windowId: UInt32
    private let grip = Grip()

    init(_ window: UInt32) {
        windowId = window
        super.init()
        layer?.masksToBounds = true
        grip.twice = { App.shared.send("file.new", "", in: window) }
        addSubview(grip)
        setAccessibilityRole(.tabGroup)
        setAccessibilityElement(true)
        registerForDraggedTypes([TabView.kind, .fileURL])
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(_ new: [TabState], active a: UInt32, animated: Bool) {
        guard new != order || a != active else { return }
        order = new
        active = a
        let ids = Set(new.map(\.id))
        for (id, v) in tabs where !ids.contains(id) {
            tabs[id] = nil
            Motion.fade { v.animator().alphaValue = 0 } done: { v.removeFromSuperview() }
        }
        var fresh: [TabView] = []
        for t in new {
            let v = tabs[t.id] ?? TabView(t.id, self)
            if tabs[t.id] == nil { tabs[t.id] = v; fresh.append(v); addSubview(v) }
            v.show(t, active: t.id == a)
        }
        let widths = place()
        for v in fresh { v.frame = widths[v.id] ?? .zero; if animated { v.alphaValue = 0; Motion.fade(Island.Motion.appear) { v.animator().alphaValue = 1 } } }
        if animated { Motion.move { self.put(widths) } } else { put(widths) }
    }

    /// Where each tab stands; the active one is always in sight.
    private func place() -> [UInt32: CGRect] {
        let room = bounds.width - Island.Tab.inset * 2
        guard room > 0, !order.isEmpty else { return [:] }
        let w = min(max(room / CGFloat(order.count), 90), Island.Tab.width)
        let all = w * CGFloat(order.count)
        if let i = order.firstIndex(where: { $0.id == active }), all > room {
            shift = min(max(shift, CGFloat(i + 1) * w - room), CGFloat(i) * w)
        }
        shift = min(max(shift, 0), max(all - room, 0))
        var out: [UInt32: CGRect] = [:]
        for (i, t) in order.enumerated() {
            out[t.id] = CGRect(x: Island.Tab.inset + CGFloat(i) * w - shift, y: Island.Tab.top, width: w - Island.Tab.gap, height: Island.Button.height)
        }
        return out
    }

    private func put(_ f: [UInt32: CGRect]) { for (id, v) in tabs where v !== held?.tab { if let r = f[id], v.frame != r { v.frame = r } } }

    override func layout() {
        super.layout()
        grip.frame = bounds
        put(place())
    }

    override func scrollWheel(with e: NSEvent) {
        shift -= abs(e.scrollingDeltaX) > abs(e.scrollingDeltaY) ? e.scrollingDeltaX : e.scrollingDeltaY
        let keep = active
        active = 0
        put(place())
        active = keep
    }

    // MARK: dragging a tab

    /// Along the strip it changes its place; away from it, its window.
    fileprivate func drag(_ v: TabView, from start: NSEvent) {
        let begin = convert(start.locationInWindow, from: nil).x - v.frame.minX
        var moving = false
        v.layer?.zPosition = 1
        defer { v.layer?.zPosition = 0 }
        while let e = window?.nextEvent(matching: [.leftMouseUp, .leftMouseDragged]) {
            let p = convert(e.locationInWindow, from: nil)
            if e.type == .leftMouseUp { break }
            if !moving, abs(e.locationInWindow.x - start.locationInWindow.x) < 4, abs(e.locationInWindow.y - start.locationInWindow.y) < 4 { continue }
            moving = true
            if p.y < -30 || p.y > bounds.height + 30 {
                held = nil
                put(place())
                let d = NSDraggingItem(pasteboardWriter: {
                    let i = NSPasteboardItem()
                    i.setString(String(v.id), forType: TabView.kind)
                    return i
                }())
                d.setDraggingFrame(CGRect(x: p.x - begin, y: p.y - 13, width: v.bounds.width, height: v.bounds.height), contents: v.picture())
                beginDraggingSession(with: [d], event: e, source: v)
                return
            }
            held = (v, begin, 0)
            v.frame.origin.x = min(max(p.x - begin, Island.Tab.inset - shift), bounds.width - v.frame.width)
            let from = order.firstIndex { $0.id == v.id } ?? 0, w = v.frame.width + Island.Tab.gap
            let to = min(max(Int((v.frame.midX - Island.Tab.inset + shift) / w), 0), order.count - 1)
            if to != from {
                order.insert(order.remove(at: from), at: to)
                let f = place()
                Motion.move { self.put(f) }
            }
        }
        held = nil
        guard moving, let to = order.firstIndex(where: { $0.id == v.id }) else { return }
        let f = place()
        Motion.move { self.put(f) }
        App.shared.send("tab.move", "\(v.id) \(to)", in: windowId)
    }

    override func draggingEntered(_ s: any NSDraggingInfo) -> NSDragOperation {
        layer?.backgroundColor = Look.now.paint.selection
        return s.draggingPasteboard.availableType(from: [TabView.kind]) != nil ? .move : .copy
    }
    override func draggingExited(_ s: (any NSDraggingInfo)?) { layer?.backgroundColor = nil }
    override func draggingEnded(_ s: any NSDraggingInfo) { layer?.backgroundColor = nil }
    override func performDragOperation(_ s: any NSDraggingInfo) -> Bool {
        if let id = s.draggingPasteboard.string(forType: TabView.kind) {
            let x = convert(s.draggingLocation, from: nil).x + shift - Island.Tab.inset
            let w = (tabs.values.first?.frame.width ?? 196) + Island.Tab.gap
            App.shared.send("tab.take", "\(id) \(max(Int(x / w + 0.5), 0))", in: windowId)
            return true
        }
        let urls = s.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL] ?? []
        App.shared.open(urls, in: windowId)
        return !urls.isEmpty
    }
}

final class TabView: Pressed, NSDraggingSource {
    static let kind = NSPasteboard.PasteboardType("dev.visionaire.tab")
    let id: UInt32
    private weak var strip: TabStrip?
    private let label = Label(.small, \.dim)
    private let close: BarButton
    private let dot = Quiet()
    private var state = TabState(id: 0, title: "", tip: "", changed: false, gone: false)

    init(_ id: UInt32, _ strip: TabStrip) {
        self.id = id
        self.strip = strip
        close = BarButton("xmark", L("Close Tab"), size: Island.Icon.small)
        super.init("")
        label.alignment = .center
        label.layerContentsPlacement = .center
        addSubview(label)
        addSubview(close)
        close.press = { App.shared.send("file.close-tab", String(id), in: (self.window as? EditorWindow)?.id ?? 0) }
        close.alphaValue = 0
        dot.cornerRadius = 3
        layer?.addSublayer(dot)
        setAccessibilityRole(.radioButton)
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(_ t: TabState, active: Bool) {
        isOn = active
        label.ink = active ? \.text : \.dim
        guard t != state else { return }
        state = t
        label.say(t.title)
        toolTip = t.gone ? L("Deleted on the disk") : t.tip.isEmpty ? nil : t.tip
        setAccessibilityLabel(t.title)
        dot.isHidden = !t.changed
        needsLayout = true
    }

    override func repaint() { super.repaint(); dot.backgroundColor = Look.now.paint.dim }

    override func layout() {
        super.layout()
        close.frame = CGRect(x: 4, y: 4, width: Island.Tab.close, height: Island.Tab.close)
        let h = label.intrinsicContentSize.height
        label.frame = CGRect(x: 24, y: ((bounds.height - h) / 2).rounded(), width: max(bounds.width - 48, 0), height: h)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        dot.frame = CGRect(x: bounds.width - 16, y: bounds.height / 2 - 3, width: 6, height: 6)
        CATransaction.commit()
    }
    override func shade() {
        super.shade()
        if close.superview != nil { Motion.fade(Island.Motion.shade) { close.animator().alphaValue = isOver ? 1 : 0 } }
    }
    override func hitTest(_ p: NSPoint) -> NSView? {
        guard let v = super.hitTest(p) else { return nil }
        return v.isDescendant(of: close) ? close : self
    }
    private var windowId: UInt32 { (window as? EditorWindow)?.id ?? 0 }
    override func mouseDown(with e: NSEvent) {
        App.shared.send("tab.pick", String(id), in: windowId)
        strip?.drag(self, from: e)
    }
    override func otherMouseDown(with e: NSEvent) { close.press() }
    override func accessibilityPerformPress() -> Bool { App.shared.send("tab.pick", String(id), in: windowId); return true }

    override func menu(for e: NSEvent) -> NSMenu? {
        let m = NSMenu()
        let w = windowId, path = state.tip.isEmpty
        func add(_ t: String, _ id: String, _ arg: String, _ on: Bool = true) { m.addItem(Menus.shared.item(L(t), id, arg, window: w, enabled: on)) }
        add("Close Tab", "file.close-tab", String(self.id))
        add("Close Other Tabs", "file.close-others", String(self.id))
        m.addItem(.separator())
        add("Move Tab to New Window", "tab.detach", String(self.id))
        if !path {
            App.shared.send("tab.pick", String(self.id), in: w)
            m.addItem(.separator())
            add("Show in Finder", "file.reveal", "")
            add("Copy Path", "file.copy-path", "")
        }
        return m
    }

    func draggingSession(_ s: NSDraggingSession, sourceOperationMaskFor c: NSDraggingContext) -> NSDragOperation { .move }
    /// Let go where nobody takes it: it gets a window of its own.
    func draggingSession(_ s: NSDraggingSession, endedAt p: NSPoint, operation: NSDragOperation) {
        guard operation == [], let size = window?.frame.size else { return }
        let r = CGRect(x: p.x - 120, y: p.y - size.height + 26, width: size.width, height: size.height)
        App.shared.send("tab.detach", "\(id) \(NSStringFromRect(r))", in: windowId)
    }
}
