import AppKit
import UniformTypeIdentifiers
import Islands

/// The document as the system sees it: takes keys, the pointer, input
/// methods, and answers those who read the screen aloud. Draws nothing.
final class EditorSpace: NSView, @preconcurrency NSTextInputClient, NSMenuItemValidation, @preconcurrency NSServicesMenuRequestor {
    let id: UInt32
    weak var pane: EditorPane?
    private(set) var isDragging = false
    private var waiting: NSEvent?
    private var scroller: Timer?
    private var spelling: Timer?
    private var zoomed: CGFloat = 0
    private var overLink = false

    init(_ id: UInt32) {
        self.id = id
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        registerForDraggedTypes([.string, .fileURL])
        setAccessibilityElement(true)
        setAccessibilityRole(.textArea)
        setAccessibilityIdentifier("editor")
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }
    override func updateLayer() {}
    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    /// Scrolling is drawn by us, step by step with the scroll view.
    override class var isCompatibleWithResponsiveScrolling: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { app.pretendsKeys }

    private var app: App { .shared }
    private var core: Core { App.shared.core }
    var hasKeys: Bool { window?.isKeyWindow == true && window?.firstResponder === self || app.pretendsKeys && window?.firstResponder === self }

    override func becomeFirstResponder() -> Bool {
        DispatchQueue.main.async { MainActor.assumeIsolated {
            self.pane?.keysChanged()
            self.app.send("view.focus", String(self.id), in: self.windowId)
        } }
        return true
    }

    override func resignFirstResponder() -> Bool {
        unmarkText()
        DispatchQueue.main.async { MainActor.assumeIsolated { self.pane?.keysChanged() } }
        return true
    }

    private var windowId: UInt32 { (window as? EditorWindow)?.id ?? 0 }

    // MARK: keys

    override func keyDown(with event: NSEvent) {
        NSCursor.setHiddenUntilMouseMoves(true)
        pane?.noteTyping()
        interpretKeyEvents([event])
    }

    func insertText(_ string: Any, replacementRange: NSRange) {
        let s = (string as? NSAttributedString)?.string ?? string as? String ?? ""
        if replacementRange.location != NSNotFound, !hasMarkedText() {
            app.run(core.insertAt(view: id, text: s, instead: Span(replacementRange)))
        } else {
            app.run(core.insert(view: id, text: s))
        }
        spellSoon()
    }

    override func doCommand(by s: Selector) {
        let name = NSStringFromSelector(s)
        if let m = Self.motions[name] {
            app.run(core.go(view: id, motion: m.0, extend: m.1))
        } else if let e = Self.erasers[name] {
            app.run(core.erase(view: id, what: e))
            spellSoon()
        } else {
            switch name {
            case "insertNewline:", "insertLineBreak:", "insertNewlineIgnoringFieldEditor:", "insertParagraphSeparator:":
                if app.window(windowId)?.pickCompletion() == true { return }
                app.run(core.newline(view: id))
            case "insertTab:", "insertTabIgnoringFieldEditor:":
                if app.window(windowId)?.pickCompletion() == true { return }
                app.run(core.tab(view: id, back: false))
            case "insertBacktab:": app.run(core.tab(view: id, back: true))
            case "cancelOperation:": cancel()
            case "scrollPageUp:": scroll(-1)
            case "scrollPageDown:": scroll(1)
            case "scrollToBeginningOfDocument:": pane?.scroll(to: 0, animated: true)
            case "scrollToEndOfDocument:": pane?.scroll(to: .greatestFiniteMagnitude, animated: true)
            case "transpose:", "yank:", "complete:": if name == "complete:" { app.send("edit.complete", "", in: windowId) }
            default:
                if responds(to: s) { perform(s, with: nil) } else { NSSound.beep() }
            }
        }
    }

    private func cancel() {
        guard let w = app.window(windowId) else { return }
        if w.state.palette == "complete" { return app.send("palette.close", "", in: windowId) }
        if core.selections(view: id).count > 1 { return app.send("select.one", "", in: windowId) }
        if w.state.find.bar > 0 { return app.send("find.close", "", in: windowId) }
        app.send("edit.complete", "", in: windowId)
    }

    private func scroll(_ by: CGFloat) {
        guard let pane else { return }
        pane.scroll(to: pane.offset.y + by * (pane.viewport.height - pane.face.height * 2), animated: true)
    }

    /// The core's `Motion` in its order, and whether the selection grows.
    static let motions: [String: (UInt32, Bool)] = {
        var out: [String: (UInt32, Bool)] = [:]
        let names: [(String, UInt32)] = [
            ("moveLeft", 0), ("moveRight", 1), ("moveBackward", 0), ("moveForward", 1), ("moveWordLeft", 2), ("moveWordRight", 3), ("moveWordBackward", 2), ("moveWordForward", 3),
            ("moveUp", 4), ("moveDown", 5), ("pageUp", 6), ("pageDown", 7), ("moveToLeftEndOfLine", 8), ("moveToRightEndOfLine", 9), ("moveToBeginningOfLine", 8), ("moveToEndOfLine", 9),
            ("moveToBeginningOfParagraph", 10), ("moveToEndOfParagraph", 11), ("moveParagraphBackward", 10), ("moveParagraphForward", 11), ("moveToBeginningOfDocument", 12), ("moveToEndOfDocument", 13),
        ]
        for (n, m) in names {
            out[n + ":"] = (m, false)
            out[n + "AndModifySelection:"] = (m, true)
        }
        return out
    }()

    /// In the order of the core's `Erase`.
    static let erasers: [String: UInt32] = [
        "deleteBackward:": 0, "deleteForward:": 1, "deleteWordBackward:": 2, "deleteWordForward:": 3, "deleteToBeginningOfLine:": 4, "deleteToEndOfLine:": 5,
        "deleteToEndOfParagraph:": 5, "deleteToBeginningOfParagraph:": 4, "deleteBackwardByDecomposingPreviousCharacter:": 0,
    ]

    // MARK: the menu's own words

    @objc func undo(_ sender: Any?) { command("edit.undo") }
    @objc func redo(_ sender: Any?) { command("edit.redo") }
    @objc func cut(_ sender: Any?) { command("edit.cut") }
    @objc func copy(_ sender: Any?) { command("edit.copy") }
    @objc func paste(_ sender: Any?) { command("edit.paste") }
    @objc func delete(_ sender: Any?) { command("edit.delete") }
    override func selectAll(_ sender: Any?) { command("edit.select-all") }

    private func command(_ id: String) {
        app.send(id, "", in: windowId)
        spellSoon()
    }

    static let standard: [Selector: String] = [
        #selector(undo(_:)): "edit.undo", #selector(redo(_:)): "edit.redo", #selector(cut(_:)): "edit.cut", #selector(copy(_:)): "edit.copy",
        #selector(paste(_:)): "edit.paste", #selector(delete(_:)): "edit.delete", #selector(selectAll(_:)): "edit.select-all",
    ]

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        guard let a = item.action, let id = Self.standard[a] else { return true }
        return core.state(window: windowId, id: id).enabled
    }

    func pasteNow(exactly: Bool) {
        guard let s = App.shared.board.string(forType: .string) else { return NSSound.beep() }
        app.run(core.paste(view: id, text: s, exactly: exactly))
        spellSoon()
    }

    // MARK: input methods

    func hasMarkedText() -> Bool { core.marked(view: id) != nil }
    func markedRange() -> NSRange { core.marked(view: id).map(NSRange.init) ?? NSRange(location: NSNotFound, length: 0) }
    func selectedRange() -> NSRange { NSRange(core.selection(view: id)) }
    func validAttributesForMarkedText() -> [NSAttributedString.Key] { [] }

    func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        let s = (string as? NSAttributedString)?.string ?? string as? String ?? ""
        let at = selectedRange.location == NSNotFound ? Span(start: UInt64(s.utf16.count), len: 0) : Span(selectedRange)
        app.run(core.compose(view: id, text: s, at: at, instead: replacementRange.location == NSNotFound ? nil : Span(replacementRange)))
    }

    func unmarkText() {
        guard hasMarkedText() else { return }
        app.run(core.composed(view: id))
        inputContext?.discardMarkedText()
    }

    func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?) -> NSAttributedString? {
        let n = Int(core.length(view: id))
        guard range.location != NSNotFound, range.location <= n else { return nil }
        let r = NSRange(location: range.location, length: min(range.length, n - range.location, 100_000))
        actualRange?.pointee = r
        return NSAttributedString(string: core.text(view: id, at: Span(r)), attributes: [.font: pane?.face.font as Any])
    }

    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
        guard let pane, let window, range.location != NSNotFound else { return .zero }
        let p = core.place(view: id, at: Span(range))
        let r = pane.rect(row: Int(p.row), x: CGFloat(p.x), width: max(CGFloat(p.endX - p.x), 1))
        return window.convertToScreen(convert(r, to: nil))
    }

    func characterIndex(for point: NSPoint) -> Int {
        guard let pane, let window else { return NSNotFound }
        let p = pane.place(convert(window.convertPoint(fromScreen: point), from: nil))
        return Int(core.at(view: id, row: p.row, x: p.x))
    }

    // MARK: the pointer

    override func mouseDown(with e: NSEvent) {
        window?.makeFirstResponder(self)
        unmarkText()
        let p = convert(e.locationInWindow, from: nil)
        guard let pane else { return }
        if e.clickCount == 1, let line = pane.foldLine(at: p) {
            return app.send("fold.at", e.modifierFlags.contains(.option) ? "\(line) all" : "\(line)", in: windowId)
        }
        // A number selects its line, and dragging over them more lines.
        if p.x - pane.offset.x < pane.gutter - 20 || (p.x - pane.offset.x < pane.gutter && !Look.now.prefs.folding) {
            isDragging = true
            return point(e, 0, clicks: 3)
        }
        let at = pane.place(p)
        if e.modifierFlags.contains(.command), let link = core.linkAt(view: id, row: at.row, x: at.x), let url = URL(string: link), Look.now.prefs.links {
            return app.openLink(url)
        }
        if e.clickCount == 1, e.modifierFlags.isDisjoint(with: [.shift, .command, .option]), core.isInSelection(view: id, row: at.row, x: at.x) {
            // It may be taken and dragged: wait to see.
            waiting = e
            return
        }
        isDragging = true
        point(e, 0)
    }

    override func mouseDragged(with e: NSEvent) {
        if let start = waiting {
            let d = hypot(e.locationInWindow.x - start.locationInWindow.x, e.locationInWindow.y - start.locationInWindow.y)
            if d > 3 { waiting = nil; drag(start) }
            return
        }
        guard isDragging else { return }
        point(e, 1)
        // Beyond the edge it goes on by itself.
        let y = convert(e.locationInWindow, from: nil).y, seen = visibleRect
        if y < seen.minY || y > seen.maxY {
            if scroller == nil {
                scroller = Timer.scheduledTimer(withTimeInterval: 1 / 60, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.roll() } }
            }
        } else {
            scroller?.invalidate()
            scroller = nil
        }
        last = e
    }
    private var last: NSEvent?

    private func roll() {
        guard isDragging, let e = last, let pane, let window else { scroller?.invalidate(); scroller = nil; return }
        let p = convert(window.mouseLocationOutsideOfEventStream, from: nil), seen = visibleRect
        let by = p.y < seen.minY ? p.y - seen.minY : p.y > seen.maxY ? p.y - seen.maxY : 0
        guard by != 0 else { return }
        pane.scroll(to: pane.offset.y + max(min(by * 0.4, 60), -60), animated: false)
        point(e, 1, at: convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    override func mouseUp(with e: NSEvent) {
        scroller?.invalidate()
        scroller = nil
        if let start = waiting {
            waiting = nil
            point(start, 0)
            return point(e, 2)
        }
        guard isDragging else { return }
        isDragging = false
        point(e, 2)
    }

    private func point(_ e: NSEvent, _ phase: UInt32, clicks: Int? = nil, at: CGPoint? = nil) {
        guard let pane else { return }
        let p = pane.place(at ?? convert(e.locationInWindow, from: nil))
        let f = e.modifierFlags
        let keys: UInt32 = (f.contains(.shift) ? 1 : 0) | (f.contains(.command) ? 2 : 0) | (f.contains(.option) ? 4 : 0)
        app.run(core.point(view: id, row: p.row, x: p.x, phase: phase, clicks: UInt32(clicks ?? max(e.clickCount, 1)), keys: keys))
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .cursorUpdate], owner: self))
    }

    override func mouseMoved(with e: NSEvent) { look(e) }
    override func mouseEntered(with e: NSEvent) { look(e) }
    override func mouseExited(with e: NSEvent) { pane?.hover(nil) }
    override func cursorUpdate(with e: NSEvent) { look(e) }
    override func flagsChanged(with e: NSEvent) {
        super.flagsChanged(with: e)
        look(e)
    }

    private func look(_ e: NSEvent) {
        guard let pane, let window else { return }
        let p = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        pane.hover(visibleRect.contains(p) ? p : nil)
        guard visibleRect.contains(p) else { return }
        let at = pane.place(p)
        if p.x - pane.offset.x < pane.gutter || pane.foldLine(at: p) != nil {
            NSCursor.arrow.set()
        } else if e.modifierFlags.contains(.command), Look.now.prefs.links, core.linkAt(view: id, row: at.row, x: at.x) != nil {
            NSCursor.pointingHand.set()
        } else {
            NSCursor.iBeam.set()
        }
    }

    override func magnify(with e: NSEvent) {
        zoomed += e.magnification
        if abs(zoomed) > 0.12 {
            app.send(zoomed > 0 ? "format.bigger" : "format.smaller", "", in: windowId)
            zoomed = 0
        }
    }

    override func quickLook(with e: NSEvent) {
        guard let pane else { return }
        let p = pane.place(convert(e.locationInWindow, from: nil))
        let at = Int(core.at(view: id, row: p.row, x: p.x))
        let line = core.lineSpan(view: id, line: core.lineOf(view: id, at: UInt64(at)))
        guard line.len < 10_000 else { return }
        let text = core.text(view: id, at: line)
        let word = NSAttributedString(string: text).doubleClick(at: min(max(at - Int(line.start), 0), max(text.utf16.count - 1, 0)))
        guard word.length > 0 else { return }
        let s = NSAttributedString(string: (text as NSString).substring(with: word), attributes: [.font: pane.face.font as Any])
        let r = core.place(view: id, at: Span(start: line.start + UInt64(word.location), len: 0))
        showDefinition(for: s, at: CGPoint(x: pane.gutter + CGFloat(r.x), y: EditorPane.top + CGFloat(r.row) * pane.face.height + pane.face.base))
    }

    // MARK: dragging text

    private func drag(_ e: NSEvent) {
        guard let pane else { return }
        let text = core.selected(view: id)
        let item = NSDraggingItem(pasteboardWriter: text as NSString)
        let short = String(text.prefix(200)).split(separator: "\n").prefix(6).joined(separator: "\n")
        let s = NSAttributedString(string: short, attributes: [.font: pane.face.font as Any, .foregroundColor: Look.now.color(\.text)])
        let size = s.size()
        let image = NSImage(size: NSSize(width: max(size.width, 1), height: max(size.height, 1)), flipped: true) { r in s.draw(in: r); return true }
        let p = convert(e.locationInWindow, from: nil)
        item.setDraggingFrame(CGRect(x: p.x - 10, y: p.y - size.height / 2, width: size.width, height: size.height), contents: image)
        beginDraggingSession(with: [item], event: e, source: self)
    }

    override func draggingEntered(_ s: any NSDraggingInfo) -> NSDragOperation { draggingUpdated(s) }

    override func draggingUpdated(_ s: any NSDraggingInfo) -> NSDragOperation {
        guard pane?.state?.locked == false else { return [] }
        dropAt(convert(s.draggingLocation, from: nil))
        let mine = s.draggingSource as? EditorSpace === self
        return mine && !NSEvent.modifierFlags.contains(.option) ? .move : .copy
    }

    override func draggingExited(_ s: (any NSDraggingInfo)?) { dropMark.removeFromSuperlayer() }
    override func draggingEnded(_ s: any NSDraggingInfo) { dropMark.removeFromSuperlayer() }

    private let dropMark = Quiet()
    private func dropAt(_ p: CGPoint) {
        guard let pane, let l = pane.layer else { return }
        let at = pane.place(p)
        let i = core.at(view: id, row: at.row, x: at.x)
        let q = core.place(view: id, at: Span(start: i, len: 0))
        let r = convert(pane.rect(row: Int(q.row), x: CGFloat(q.x)), to: pane)
        if dropMark.superlayer == nil { l.addSublayer(dropMark) }
        dropMark.zPosition = 10
        dropMark.backgroundColor = Look.now.paint.accent
        dropMark.frame = r
    }

    override func performDragOperation(_ s: any NSDraggingInfo) -> Bool {
        dropMark.removeFromSuperlayer()
        guard let pane else { return false }
        let p = pane.place(convert(s.draggingLocation, from: nil))
        window?.makeFirstResponder(self)
        if let urls = s.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL], !urls.isEmpty {
            for u in urls { app.send("drop-file", "\(p.row) \(p.x) \(Self.size(u)) \(u.path)", in: windowId) }
            return true
        }
        guard let text = s.draggingPasteboard.string(forType: .string) else { return false }
        let mine = s.draggingSource as? EditorSpace === self
        app.run(core.dropText(view: id, row: p.row, x: p.x, text: text, moves: mine && !NSEvent.modifierFlags.contains(.option)))
        return true
    }

    /// Of a picture, as `20x10`; `-` of anything else.
    private static func size(_ u: URL) -> String {
        guard UTType(filenameExtension: u.pathExtension)?.conforms(to: .image) == true, let s = CGImageSourceCreateWithURL(u as CFURL, nil),
              let p = CGImageSourceCopyPropertiesAtIndex(s, 0, nil) as? [CFString: Any], let w = p[kCGImagePropertyPixelWidth] as? Int, let h = p[kCGImagePropertyPixelHeight] as? Int else { return "-" }
        return "\(w)x\(h)"
    }

    // MARK: the context menu, services, spelling

    override func menu(for e: NSEvent) -> NSMenu? {
        guard let pane else { return nil }
        window?.makeFirstResponder(self)
        let p = pane.place(convert(e.locationInWindow, from: nil))
        let at = core.at(view: id, row: p.row, x: p.x)
        if !core.isInSelection(view: id, row: p.row, x: p.x) { app.run(core.select(view: id, at: Span(start: at, len: 0))) }
        return Menus.shared.context(self, at: Int(at))
    }

    /// The word at a place, if its spelling is wrong.
    func wrongWord(at: Int) -> (NSRange, [String])? {
        let line = core.lineSpan(view: id, line: core.lineOf(view: id, at: UInt64(at)))
        guard line.len < 10_000 else { return nil }
        let text = core.text(view: id, at: line)
        var from = 0
        while from < text.utf16.count {
            let r = NSSpellChecker.shared.checkSpelling(of: text, startingAt: from, language: nil, wrap: false, inSpellDocumentWithTag: pane?.speller.tag ?? 0, wordCount: nil)
            guard r.length > 0 else { return nil }
            let mine = at - Int(line.start)
            if r.location <= mine, mine <= r.upperBound {
                let words = NSSpellChecker.shared.guesses(forWordRange: r, in: text, language: nil, inSpellDocumentWithTag: pane?.speller.tag ?? 0) ?? []
                return (NSRange(location: r.location + Int(line.start), length: r.length), words)
            }
            from = r.upperBound
        }
        return nil
    }

    func spellSoon() {
        guard pane?.state?.spell == true else { return }
        spelling?.invalidate()
        spelling = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.spellAhead() } }
    }

    func spellAhead() { if pane?.state?.spell == true, let pane { pane.speller.check(pane) } }
    func scrolled() { spellSoon() }

    override func validRequestor(forSendType send: NSPasteboard.PasteboardType?, returnType: NSPasteboard.PasteboardType?) -> Any? {
        let gives = send == nil || (send == .string && core.selection(view: id).len > 0)
        let takes = returnType == nil || (returnType == .string && pane?.state?.locked == false)
        return gives && takes ? self : super.validRequestor(forSendType: send, returnType: returnType)
    }

    func writeSelection(to p: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
        p.declareTypes([.string], owner: nil)
        return p.setString(core.selected(view: id), forType: .string)
    }

    func readSelection(from p: NSPasteboard) -> Bool {
        guard let s = p.string(forType: .string) else { return false }
        app.run(core.paste(view: id, text: s, exactly: false))
        return true
    }

    // MARK: read aloud

    override func accessibilityValue() -> Any? { core.text(view: id, at: Span(start: 0, len: 1_000_000)) }
    override func setAccessibilityValue(_ v: Any?) {
        guard let s = v as? String else { return }
        app.run(core.insertAt(view: id, text: s, instead: Span(start: 0, len: core.length(view: id))))
    }
    override func accessibilityNumberOfCharacters() -> Int { Int(core.length(view: id)) }
    override func accessibilitySelectedText() -> String? { core.selected(view: id) }
    override func setAccessibilitySelectedText(_ s: String?) { app.run(core.insert(view: id, text: s ?? "")) }
    override func accessibilitySelectedTextRange() -> NSRange { selectedRange() }
    override func setAccessibilitySelectedTextRange(_ r: NSRange) { app.run(core.select(view: id, at: Span(r))) }
    override func accessibilitySelectedTextRanges() -> [NSValue]? { core.selections(view: id).map { NSValue(range: NSRange($0)) } }
    override func accessibilityInsertionPointLineNumber() -> Int { Int(core.lineOf(view: id, at: core.selection(view: id).start)) }
    override func accessibilityVisibleCharacterRange() -> NSRange {
        guard let f = pane?.frame_, !f.rows.isEmpty else { return NSRange(location: 0, length: 0) }
        let a = core.rowSpan(view: id, row: UInt64(f.first)), b = core.rowSpan(view: id, row: UInt64(f.first + f.rows.count - 1))
        return NSRange(location: Int(a.start), length: Int(b.start + b.len - a.start))
    }
    override func accessibilityString(for r: NSRange) -> String? { core.text(view: id, at: Span(r)) }
    override func accessibilityLine(for i: Int) -> Int { Int(core.lineOf(view: id, at: UInt64(max(i, 0)))) }
    override func accessibilityRange(forLine l: Int) -> NSRange { NSRange(core.lineSpan(view: id, line: UInt64(max(l, 0)))) }
    override func accessibilityFrame(for r: NSRange) -> NSRect { firstRect(forCharacterRange: r, actualRange: nil) }
    override func accessibilityRange(for p: NSPoint) -> NSRange { NSRange(location: characterIndex(for: p), length: 1) }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityLabel() -> String? { app.window(windowId)?.state.title }
}

extension EditorSpace: NSDraggingSource {
    func draggingSession(_ s: NSDraggingSession, sourceOperationMaskFor c: NSDraggingContext) -> NSDragOperation { c == .withinApplication ? [.copy, .move] : .copy }
}

extension Span {
    init(_ r: NSRange) { self.init(start: UInt64(max(r.location, 0)), len: UInt64(max(r.length, 0))) }
}
extension NSRange {
    init(_ s: Span) { self.init(location: Int(s.start), length: Int(s.len)) }
}
