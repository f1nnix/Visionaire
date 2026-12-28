import AppKit
import Islands

final class EditorWindow: NSWindow {
    let id: UInt32
    init(id: UInt32, frame: CGRect) {
        self.id = id
        super.init(contentRect: frame, styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        titlebarAppearsTransparent = true
        titleVisibility = .hidden
        titlebarSeparatorStyle = .none
        isMovableByWindowBackground = false
        isReleasedWhenClosed = false
        tabbingMode = .disallowed
        collectionBehavior = [.fullScreenPrimary]
        contentMinSize = NSSize(width: Island.Window.minWidth, height: Island.Window.minHeight)
        acceptsMouseMovedEvents = true
    }

    // Tests work in a window that never takes the keyboard from a person.
    override var isKeyWindow: Bool { App.shared.pretendsKeys || super.isKeyWindow }
    override var canBecomeKey: Bool { !App.shared.pretendsKeys }
    override var canBecomeMain: Bool { !App.shared.pretendsKeys }

    // And it keeps its size on a screen that is smaller, as a build server's is.
    override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect {
        App.shared.pretendsKeys ? frame : super.constrainFrameRect(frame, to: screen)
    }

    private(set) var lastKey: NSEvent?
    override func sendEvent(_ e: NSEvent) {
        if e.type == .keyDown { lastKey = e }
        super.sendEvent(e)
    }

    /// Keys that aren't in a menu.
    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        if super.performKeyEquivalent(with: e) { return true }
        let f = e.modifierFlags.intersection([.command, .shift, .option, .control])
        // The Latin letter of the key, whatever the layout.
        let c = e.characters(byApplyingModifiers: .command)?.lowercased() ?? ""
        if f == .command, let n = Int(c), n > 0 { App.shared.send("tab.at", c, in: id); return true }
        if f == .command, c == "t" { App.shared.send("file.new", "", in: id); return true }
        if f == .control, e.keyCode == 48 { App.shared.send("tab.next", "", in: id); return true }
        if f == [.control, .shift], e.keyCode == 48 { App.shared.send("tab.prev", "", in: id); return true }
        if f == [.command, .shift], c == "p" { App.shared.send("palette.commands", "", in: id); return true }
        return false
    }
}

/// A window and all in it. The core says what it shows; this one puts it there.
@MainActor final class WindowController: NSObject, NSWindowDelegate {
    let id: UInt32
    let window: EditorWindow
    private(set) var state: WindowState
    let root = Root()
    let side: Side
    private let sideLine = Splitter()
    private let host = Host(), bar = Area(), grip = Grip(), title = Label(.rowStrong), place_ = Label(.small, \.dim)
    private let dot = Area { $0.dim }
    private let sideButton: BarButton, splitButton: BarButton, inspectButton: BarButton
    let tabs: TabStrip
    private let find: FindBar, status: StatusBar, inspector: Inspector
    private let panesBox = Area()
    private(set) var panes: [UInt32: EditorPane] = [:]
    private var paneLines: [Splitter] = []
    private var parts: [CGFloat] = []
    /// Editors that have no place yet.
    private var fresh: Set<UInt32> = []
    private let palette: Palette
    let toast = Toast()
    private var sideWidth = CGFloat(App.shared.keeps?.object(forKey: "side") as? Double ?? Double(Island.Window.sidebar))
    private var full = false, closing = false, settled = false
    private var observers: [NSObjectProtocol] = []
    private var step: CGFloat?, placing = false
    private let lights = Lights()

    final class Root: NSView, Painted {
        var place: () -> Void = {}
        var clicked: (NSEvent) -> Void = { _ in }
        override var isFlipped: Bool { true }
        init() {
            super.init(frame: .zero)
            wantsLayer = true
            layerContentsRedrawPolicy = .never
        }
        required init?(coder: NSCoder) { fatalError() }
        override var wantsUpdateLayer: Bool { true }
        override func updateLayer() {}
        func repaint() { layer?.backgroundColor = Look.now.paint.background }
        override func layout() { super.layout(); place() }
    }

    /// The one card all panels are in.
    final class Host: Area {
        init() {
            super.init { $0.host }
            layer?.cornerRadius = Island.Radius.host
            layer?.cornerCurve = .continuous
            layer?.masksToBounds = true
            layer?.borderWidth = Island.Stroke.line
        }
        required init?(coder: NSCoder) { fatalError() }
        override func repaint() { super.repaint(); layer?.borderColor = Look.now.paint.line }
    }

    init(_ s: WindowState, frame: String) {
        id = s.id
        state = s
        let id = s.id
        var r = NSRectFromString(frame)
        let known = r.width > 100
        if !known { r = CGRect(x: 0, y: 0, width: 960, height: 720) }
        window = EditorWindow(id: id, frame: r)
        func send(_ c: String) -> () -> Void { { App.shared.send(c, "", in: id) } }
        side = Side(id)
        sideButton = BarButton("sidebar.left", L("Sidebar"), send("view.sidebar"))
        splitButton = BarButton("rectangle.split.2x1", L("Split Editor"), send("view.split"))
        inspectButton = BarButton("sidebar.right", L("Inspector"), send("view.inspector"))
        tabs = TabStrip(id)
        find = FindBar(id)
        status = StatusBar(id)
        inspector = Inspector(id)
        palette = Palette(id)
        super.init()
        window.delegate = self
        window.contentView = root
        for v in [side, host, sideLine] as [NSView] { root.addSubview(v) }
        for v in [bar, tabs, find, panesBox, status, inspector] as [NSView] { host.addSubview(v) }
        for v in [grip, title, place_, dot, sideButton, splitButton, inspectButton] as [NSView] { bar.addSubview(v) }
        panesBox.layer?.masksToBounds = true
        dot.layer?.cornerRadius = 3
        root.place = { [weak self] in self?.place() }
        sideLine.value = { [weak self] in self?.sideWidth ?? 0 }
        sideLine.drag = { [weak self] w in
            guard let self else { return }
            self.sideWidth = min(max(w, Island.Window.sidebarMin), Island.Window.sidebarMax)
            App.shared.keeps?.set(Double(self.sideWidth), forKey: "side")
            self.root.needsLayout = true
        }
        sideLine.reset = { [weak self] in self?.sideLine.drag(Island.Window.sidebar) }
        splitButton.menu = nil
        if known, NSScreen.screens.contains(where: { $0.visibleFrame.intersects(r) }) {
            window.setFrame(r, display: false)
        } else if let k = App.shared.front?.window, k.isVisible {
            window.setFrameTopLeftPoint(window.cascadeTopLeft(from: NSPoint(x: k.frame.minX + 24, y: k.frame.maxY - 24)))
        } else {
            window.center()
        }
        watch()
        update(s)
        root.repaintAll()
        root.layoutSubtreeIfNeeded()
        settled = true
        focusEditor()
    }

    // MARK: what is shown

    func update(_ s: WindowState) {
        let old = state
        state = s
        Motion.still {
            window.title = s.title
            window.representedURL = s.path.isEmpty ? nil : URL(fileURLWithPath: s.path)
            window.standardWindowButton(.documentIconButton)?.isHidden = true
            window.isDocumentEdited = s.changed
        }
        window.backgroundColor = Look.now.color(\.background)
        let named = title.stringValue != s.title || dot.isHidden == (s.changed && s.tabs.count <= 1)
        title.say(s.title, fades: settled)
        let dir = s.path.isEmpty ? "" : shorten((s.path as NSString).deletingLastPathComponent, s)
        place_.say(s.locked ? L("Editing is prevented") : dir, fades: settled)
        dot.isHidden = !s.changed || s.tabs.count > 1
        sideButton.isOn = false
        inspectButton.isOn = !s.inspector.isEmpty
        tabs.show(s.tabs, active: s.tab, animated: settled)
        find.show(s.find)
        side.show(s)
        inspector.show(s)
        status.show(s.status)

        // The editors of the tab that is seen.
        let ids = Set(s.panes.map(\.view))
        var swapped = false
        fresh = []
        for (v, p) in panes where !ids.contains(v) { p.removeFromSuperview(); panes[v] = nil; swapped = true }
        for e in s.panes where panes[e.view] == nil {
            let p = EditorPane(id: e.view)
            panes[e.view] = p
            fresh.insert(e.view)
            panesBox.addSubview(p)
            swapped = true
        }
        if parts.count != s.panes.count { parts = [CGFloat](repeating: 1 / CGFloat(max(s.panes.count, 1)), count: s.panes.count) }
        let shape = old.side.isEmpty != s.side.isEmpty || old.inspector.isEmpty != s.inspector.isEmpty || old.find.bar != s.find.bar || (old.tabs.count > 1) != (s.tabs.count > 1) || old.status.isEmpty != s.status.isEmpty || (old.panes.count != s.panes.count && old.tab == s.tab) || old.vertical != s.vertical
        if swapped || shape || !settled {
            if settled, shape {
                widen(old, s)
                Motion.move { self.place(); self.root.layoutSubtreeIfNeeded() }
            } else {
                place()
                panesBox.layoutSubtreeIfNeeded()
            }
        } else if named || old.path != s.path || old.locked != s.locked {
            Motion.still { placeTitle() }
        }
        for e in s.panes { panes[e.view]?.update(e, active: e.view == s.active) }
        if swapped { focusEditor(unlessField: true) } else if old.active != s.active { focusEditor(unlessField: true) }
        overlay(s)
        if s.panes.contains(where: { $0.lexing }) { App.shared.goOnIdle() }
    }

    private func overlay(_ s: WindowState) {
        guard !s.palette.isEmpty, let p = App.shared.core.palette(window: id) else {
            if palette.state != nil {
                let small = palette.isSmall
                palette.hide()
                if !small { focusEditor() }
            }
            return
        }
        if palette.superview == nil { root.addSubview(palette) }
        palette.show(p, at: caret)
    }

    private var caret: CGRect {
        guard let e = panes[state.active] else { return .zero }
        return root.convert(e.space.convert(e.rect(row: e.frame_.caretRow, x: e.frame_.caretX), to: nil), from: nil)
    }

    /// A panel that was asked for gets its room, if the screen has it.
    private func widen(_ old: WindowState, _ s: WindowState) {
        guard !full else { return }
        var need: CGFloat = 0
        if old.side.isEmpty, !s.side.isEmpty { need = Island.Window.gap * 3 + sideWidth + Island.Window.contentMin + (s.inspector.isEmpty ? 0 : Island.Window.inspector) }
        if old.inspector.isEmpty, !s.inspector.isEmpty { need = max(need, Island.Window.gap * 2 + Island.Window.contentMin + Island.Window.inspector + (s.side.isEmpty ? 0 : sideWidth + Island.Window.gap)) }
        let most = window.screen?.visibleFrame ?? window.frame
        guard need > window.frame.width, need <= most.width else { return }
        var f = window.frame
        f.size.width = need
        f.origin.x = min(f.origin.x, most.maxX - need)
        window.setFrame(f, display: true, animate: false)
    }

    /// From the folder that is open, or from home.
    private func shorten(_ p: String, _ s: WindowState) -> String {
        if !s.folder.isEmpty, p == s.folder || p.hasPrefix(s.folder + "/") { return s.folderName + p.dropFirst(s.folder.count) }
        return (p as NSString).abbreviatingWithTildeInPath
    }

    // MARK: places

    /// What isn't seen isn't there for the pointer and VoiceOver either, once it has gone.
    private func seen(_ v: NSView, _ on: Bool) {
        if on { v.isHidden = false }
        v.alphaValue = on ? 1 : 0
        guard !on, !v.isHidden else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + Island.Motion.move * 1.4) { MainActor.assumeIsolated { if v.alphaValue == 0 { v.isHidden = true } } }
    }

    private func place() {
        let all = root.bounds, gap = Island.Window.gap
        guard all.width > 0 else { return }
        let hasInspector = !state.inspector.isEmpty && all.width >= gap * 2 + Island.Window.contentMin + Island.Window.inspector
        let inspect = hasInspector ? Island.Window.inspector : 0
        // The sidebar gives way, then goes.
        let room = all.width - gap * 3 - inspect - Island.Window.contentMin
        let hasSide = !state.side.isEmpty && room >= Island.Window.sidebarMin
        let sw = min(sideWidth, max(room, Island.Window.sidebarMin))
        side.frame = CGRect(x: hasSide ? gap : -sw - gap, y: gap, width: sw, height: all.height - gap * 2)
        seen(side, hasSide)
        let x = hasSide ? gap * 2 + sw : gap
        let h = CGSize(width: all.width - x - gap, height: all.height - gap * 2)
        host.frame = CGRect(origin: CGPoint(x: x, y: gap), size: h)
        sideLine.frame = CGRect(x: x - gap - 1, y: Island.Window.lightsCenter * 2, width: hasSide ? Island.Window.splitter : 0, height: max(all.height - Island.Window.lightsCenter * 2, 0))

        let barH = Island.Window.bar
        inspector.frame = CGRect(x: hasInspector ? h.width - inspect : h.width, y: 0, width: Island.Window.inspector, height: h.height)
        seen(inspector, hasInspector)
        let w = h.width - inspect
        bar.frame = CGRect(x: 0, y: 0, width: w, height: barH)
        grip.frame = CGRect(x: 0, y: 0, width: w, height: barH)
        var bx = Island.Button.edge
        if !hasSide, !full { bx = max(bx, Island.Window.lightsRoom - gap) }
        let by = Island.Window.barTop
        sideButton.frame = CGRect(x: bx, y: by, width: Island.Button.width, height: Island.Button.height)
        inspectButton.frame = CGRect(x: w - Island.Button.edge - Island.Button.width, y: by, width: Island.Button.width, height: Island.Button.height)
        splitButton.frame = CGRect(x: w - Island.Button.edge - Island.Button.width - Island.Button.step, y: by, width: Island.Button.width, height: Island.Button.height)
        placeTitle()

        var y = barH
        let strip = state.tabs.count > 1 ? Island.Tab.strip : 0
        tabs.frame = CGRect(x: 0, y: y, width: w, height: Island.Tab.strip)
        seen(tabs, strip > 0)
        y += strip
        let finding: CGFloat = state.find.bar == 0 ? 0 : state.find.bar == 1 ? Island.Find.bar : Island.Find.barTwo
        find.frame = CGRect(x: 0, y: y, width: w, height: finding)
        seen(find, finding > 0)
        y += finding
        let foot: CGFloat = state.status.isEmpty ? 0 : Island.Row.height
        status.frame = CGRect(x: 0, y: h.height - foot, width: w, height: Island.Row.height)
        seen(status, foot > 0)
        panesBox.frame = CGRect(x: 0, y: y, width: w, height: max(h.height - y - foot, 0))
        split()
        buttons()
        if palette.superview != nil, palette.state != nil, let p = palette.state { palette.show(p, at: caret) }
    }

    /// Where the name begins.
    var titleX: CGFloat { title.frame.minX }

    /// The name, whether it is changed, and where the file is.
    private func placeTitle() {
        let by = Island.Window.barTop
        let tx = sideButton.frame.maxX + 8, end = splitButton.frame.minX - 8
        let th = title.intrinsicContentSize.height, tw = min(title.wide + 2, max(end - tx, 0))
        title.frame = CGRect(x: tx, y: by + ((Island.Button.height - th) / 2).rounded(), width: tw, height: th)
        var px = tx + tw + 6
        dot.frame = CGRect(x: px, y: by + Island.Button.height / 2 - 3, width: 6, height: 6)
        if !dot.isHidden { px += 14 }
        let ph = place_.intrinsicContentSize.height
        place_.frame = CGRect(x: px, y: by + ((Island.Button.height - ph) / 2).rounded(), width: max(min(place_.wide + 2, end - px), 0), height: ph)
        place_.isHidden = end - px < 60
    }

    /// Editors beside each other, or one over another.
    private func split() {
        let b = panesBox.bounds, n = state.panes.count, down = state.vertical
        while paneLines.count < n - 1 {
            let s = Splitter()
            let line = Area { $0.line }
            s.addSubview(line)
            let i = paneLines.count
            s.value = { [weak self] in self.map { $0.parts[...i].reduce(0, +) * ($0.state.vertical ? $0.panesBox.bounds.height : $0.panesBox.bounds.width) } ?? 0 }
            s.drag = { [weak self] v in self?.pull(i, v) }
            s.reset = { [weak self] in
                guard let self else { return }
                self.parts = self.parts.map { _ in 1 / CGFloat(self.parts.count) }
                Motion.move { self.split() }
            }
            panesBox.addSubview(s)
            paneLines.append(s)
        }
        while paneLines.count > max(n - 1, 0) { paneLines.removeLast().removeFromSuperview() }
        let whole = down ? b.height : b.width
        var at: CGFloat = 0
        for (i, e) in state.panes.enumerated() {
            let size = i == n - 1 ? whole - at : (whole * parts[i]).rounded()
            if let p = panes[e.view] {
                let r = down ? CGRect(x: 0, y: at, width: b.width, height: size) : CGRect(x: at, y: 0, width: size, height: b.height)
                if fresh.contains(e.view) { Motion.still { p.frame = r; p.layoutSubtreeIfNeeded() }; fresh.remove(e.view) } else if p.frame != r { p.frame = r }
            }
            at += size
            if i < n - 1 {
                let s = paneLines[i], half = (Island.Window.splitter / 2).rounded(.down)
                s.isVertical = !down
                s.frame = down ? CGRect(x: 0, y: at - half, width: b.width, height: Island.Window.splitter) : CGRect(x: at - half, y: 0, width: Island.Window.splitter, height: b.height)
                s.subviews[0].frame = down ? CGRect(x: 0, y: half, width: b.width, height: Island.Stroke.line) : CGRect(x: half, y: 0, width: Island.Stroke.line, height: b.height)
                panesBox.addSubview(s)
            }
        }
    }

    private func pull(_ i: Int, _ v: CGFloat) {
        let whole = state.vertical ? panesBox.bounds.height : panesBox.bounds.width
        guard whole > 0 else { return }
        let before = parts[..<i].reduce(0, +), both = parts[i] + parts[i + 1], least = min(80 / whole, both / 2)
        parts[i] = min(max(v / whole - before, least), both - least)
        parts[i + 1] = both - parts[i]
        split()
    }

    // MARK: the window's own three buttons

    private func watch() {
        lights.place = { [weak self] in self?.buttons() }
        window.standardWindowButton(.closeButton)?.superview?.superview?.superview?.addSubview(lights)
        let c = NotificationCenter.default
        func on(_ n: Notification.Name, _ o: AnyObject?, _ f: @escaping @MainActor () -> Void) {
            observers.append(c.addObserver(forName: n, object: o, queue: nil) { _ in MainActor.assumeIsolated(f) })
        }
        let all = [.closeButton, .miniaturizeButton, .zoomButton].compactMap { window.standardWindowButton($0) }
        for v in all + [all.first?.superview, all.first?.superview?.superview].compactMap({ $0 }) {
            v.postsFrameChangedNotifications = true
            on(NSView.frameDidChangeNotification, v) { [weak self] in
                guard let self, !self.placing else { return }
                self.buttons()
                // The one that is being placed now gets its layer moved after this.
                self.lights.needsLayout = true
            }
        }
        on(Look.changed, nil) { [weak self] in self?.repaint() }
    }

    private func buttons() {
        guard !placing, !window.styleMask.contains(.fullScreen) else { return }
        let all = [.closeButton, .miniaturizeButton, .zoomButton].compactMap { window.standardWindowButton($0) }
        guard all.count == 3, let bar = all[0].superview, let box = bar.superview, let whole = box.superview else { return }
        placing = true
        defer { placing = false }
        // AppKit places them anew at every change of the title, and would let them slide back.
        Motion.still {
        // The box they are in grows with them, or their lower part takes no clicks.
        let mid = Island.Window.lightsCenter
        let f = NSRect(x: box.frame.minX, y: whole.bounds.height - 2 * mid, width: box.frame.width, height: 2 * mid)
        if box.frame != f { box.frame = f }
        if bar.frame != box.bounds { bar.frame = box.bounds }
        let step = step ?? all[1].frame.midX - all[0].frame.midX
        self.step = step
        for (i, b) in all.enumerated() {
            let o = NSPoint(x: mid + CGFloat(i) * step - b.frame.width / 2, y: mid - b.frame.height / 2)
            if let l = b.layer, abs(l.frame.minX - o.x) > 0.1 || b.frame.origin != o {
                b.setFrameOrigin(NSPoint(x: o.x + 1, y: o.y))
                b.setFrameOrigin(o)
            }
            b.layer?.removeAllAnimations()
        }
        }
    }

    private func repaint() {
        if window.isVisible { Motion.cross(root.layer, Island.Motion.leave) }
        window.backgroundColor = Look.now.color(\.background)
        root.repaintAll()
        palette.repaintAll()
        for (_, p) in panes { p.restyle() }
        root.needsLayout = true
    }

    // MARK: doing

    func focusEditor(unlessField: Bool = false) {
        if unlessField, window.firstResponder is List.Table { return }
        if unlessField, window.firstResponder is NSTextView, palette.superview != nil || state.find.bar > 0 || !state.side.isEmpty { return }
        guard let p = panes[state.active] else { return }
        if window.firstResponder !== p.space { window.makeFirstResponder(p.space) }
    }

    func pickCompletion() -> Bool {
        guard state.palette == "complete" else { return false }
        App.shared.send("palette.pick", "", in: id)
        return true
    }

    var pane: EditorPane? { panes[state.active] }

    func focus(_ what: String) {
        switch what {
        case "find": find.find.focus()
        case "folder-find": side.focusFind()
        case "files": side.focusTree()
        default: focusEditor()
        }
    }

    func windowDidBecomeKey(_ n: Notification) {
        App.shared.ahead = id
        App.shared.send("window.front", "", in: id)
        for (_, p) in panes { p.keysChanged() }
        buttons()
    }
    func windowDidResignKey(_ n: Notification) {
        for (_, p) in panes { p.keysChanged() }
        if state.palette == "complete" { App.shared.send("palette.close", "", in: id) }
        buttons()
    }
    func windowDidResize(_ n: Notification) { buttons(); keepFrame() }
    func windowDidMove(_ n: Notification) { keepFrame() }
    func windowWillEnterFullScreen(_ n: Notification) { full = true; Motion.move { self.place() } }
    func windowWillExitFullScreen(_ n: Notification) { full = false; Motion.move { self.place() } }
    func windowDidExitFullScreen(_ n: Notification) { buttons() }

    private var framing: Timer?
    private func keepFrame() {
        guard settled, !full else { return }
        framing?.invalidate()
        framing = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.closing else { return }
                App.shared.send("window.frame", NSStringFromRect(self.window.frame), in: self.id)
            }
        }
    }

    func windowShouldClose(_ w: NSWindow) -> Bool {
        if closing { return true }
        App.shared.send("file.close-window", "", in: id)
        return false
    }

    func close() {
        closing = true
        framing?.invalidate()
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        window.delegate = nil
        window.close()
    }

    /// A click beside the palette closes it.
    func clicked(_ e: NSEvent) -> Bool {
        guard palette.superview != nil, palette.state != nil else { return false }
        let p = root.convert(e.locationInWindow, from: nil)
        if palette.frame.contains(p) { return false }
        let small = palette.isSmall
        App.shared.send("palette.close", "", in: id)
        return !small
    }
}

/// Is laid out after AppKit has placed the window's buttons, and before that is seen.
private final class Lights: NSView {
    var place: () -> Void = {}
    override func layout() { super.layout(); place() }
}
