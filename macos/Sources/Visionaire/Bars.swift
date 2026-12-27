import AppKit
import Islands

/// What is looked for in the text, and with what it is replaced.
final class FindBar: Area {
    let find = Field("", icon: "magnifyingglass"), with = Field("", icon: "arrow.2.squarepath")
    private let count = Label(.number, \.dim)
    private var toggles: [BarButton] = []
    private let prev, next, done: BarButton
    private let one, all: WordButton
    private var state = FindState(bar: 0, text: "", with: "", regex: false, case: false, word: false, loose: false, inSelection: false, count: 0, now: 0, error: "")
    private let window_: UInt32

    init(_ window: UInt32) {
        window_ = window
        func send(_ id: String, _ arg: String = "") -> () -> Void { { App.shared.send(id, arg, in: window) } }
        prev = BarButton("chevron.up", L("Find Previous"), send("find.prev"))
        next = BarButton("chevron.down", L("Find Next"), send("find.next"))
        done = BarButton("xmark", L("Close"), size: Island.Icon.small + 1, send("find.close"))
        one = WordButton(L("Replace"), send("find.replace-next"))
        all = WordButton(L("Replace All"), send("find.replace-all"))
        super.init()
        layer?.masksToBounds = true
        find.hint = L("Find")
        with.hint = L("Replace")
        toggles = [
            BarButton("textformat", L("Match Case")) { [weak self] in self?.flip(\.case) },
            BarButton("textformat.abc.dottedunderline", L("Whole Words")) { [weak self] in self?.flip(\.word) },
            BarButton("asterisk", L("Regular Expression")) { [weak self] in self?.flip(\.regex) },
            BarButton("text.viewfinder", L("In Selection"), send("find.in-selection")),
        ]
        for v in [find, with, count, prev, next, done, one, all] + toggles { addSubview(v) }
        find.changed = { [weak self] _ in self?.ask() }
        with.changed = { App.shared.send("find.with", $0, in: window) }
        find.key = { [weak self] k in self?.key(k, false) ?? false }
        with.key = { [weak self] k in self?.key(k, true) ?? false }
        find.input.setAccessibilityIdentifier("find")
        with.input.setAccessibilityIdentifier("replace")
    }
    required init?(coder: NSCoder) { fatalError() }

    private func key(_ k: String, _ replace: Bool) -> Bool {
        let shift = (window as? EditorWindow)?.lastKey?.modifierFlags.contains(.shift) == true
        switch k {
        case "insertNewline:": App.shared.send(replace ? "find.replace-next" : shift ? "find.prev" : "find.next", "", in: window_)
        case "insertLineBreak:", "insertNewlineIgnoringFieldEditor:": App.shared.send(replace ? "find.replace-all" : "find.select-all", "", in: window_)
        case "cancelOperation:": App.shared.send("find.close", "", in: window_)
        case "insertTab:": if state.bar == 2 { (replace ? find : with).focus() } else { return false }
        case "insertBacktab:": if state.bar == 2 { (replace ? find : with).focus() } else { return false }
        case "moveUp:", "moveDown:":
            let list = replace ? Look.now.prefs.replaceHistory : Look.now.prefs.findHistory, f = replace ? with : find
            guard !list.isEmpty else { return false }
            let m = NSMenu()
            for s in list.prefix(20) { m.addItem(Menus.shared.item(String(s.prefix(60))) { f.text = s; f.changed(s) }) }
            m.popUp(positioning: nil, at: NSPoint(x: 0, y: f.bounds.height + 4), in: f)
        default: return false
        }
        return true
    }

    private func flip(_ k: WritableKeyPath<FindState, Bool>) {
        state[keyPath: k].toggle()
        ask()
        lights()
    }

    private func ask() {
        let q: [String: Any] = ["text": find.text, "regex": state.regex, "case": state.case, "word": state.word, "loose": state.loose]
        App.shared.send("find.query", json(q), in: window_)
    }

    private func lights() {
        for (b, on) in zip(toggles, [state.case, state.word, state.regex, state.inSelection]) { b.isOn = on }
    }

    func show(_ s: FindState) {
        let old = state
        state = s
        if s.text != find.text, !(find.isEdited && old.text == s.text) { find.text = s.text }
        if s.with != with.text { with.text = s.with }
        lights()
        let n = Int(s.count).formatted()
        count.ink = s.error.isEmpty ? \.dim : \.error
        count.say(!s.error.isEmpty ? L("Not a pattern") : s.text.isEmpty ? "" : s.count == 0 ? L("Nothing") : s.now > 0 ? L("{} of {}", Int(s.now).formatted(), n) : n, fades: false)
        count.toolTip = s.error.isEmpty ? nil : s.error
        prev.isEnabled = s.count > 0 || !s.text.isEmpty && s.error.isEmpty
        next.isEnabled = prev.isEnabled
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let w = bounds.width, y: CGFloat = 6, h = Island.Button.height
        done.frame.origin = CGPoint(x: w - Island.Button.edge - Island.Button.width, y: y)
        next.frame.origin = CGPoint(x: done.frame.minX - Island.Button.step, y: y)
        prev.frame.origin = CGPoint(x: next.frame.minX - Island.Button.step, y: y)
        let field = min(max(prev.frame.minX - Island.Find.inset - 12 - CGFloat(toggles.count) * Island.Button.step, 120), Island.Find.fieldMax)
        find.frame = CGRect(x: Island.Find.inset, y: y, width: field, height: h)
        with.frame = CGRect(x: Island.Find.inset, y: y + 34, width: field, height: h)
        var x = find.frame.maxX + 6
        for t in toggles {
            t.frame.origin = CGPoint(x: x, y: y)
            t.isHidden = x + Island.Button.width > prev.frame.minX
            x += Island.Button.step
        }
        // The number stands in the field, at its end.
        let c = count.wide, ch = count.intrinsicContentSize.height
        find.room = c > 0 ? c + 8 : 0
        count.frame = CGRect(x: find.frame.maxX - c - 8, y: y + ((h - ch) / 2).rounded(), width: c + 2, height: ch)
        one.frame.origin = CGPoint(x: with.frame.maxX + 6, y: y + 34)
        all.frame.origin = CGPoint(x: one.frame.maxX + 2, y: y + 34)
    }
}

/// Facts about the text under it. A click on one changes it.
final class StatusBar: Area {
    private var buttons: [String: WordButton] = [:]
    private var items: [StatusItem] = []
    private let window_: UInt32
    private let line = Area { $0.line }

    init(_ window: UInt32) {
        window_ = window
        super.init()
        addSubview(line)
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(_ new: [StatusItem]) {
        guard new != items else { return }
        let sameSet = new.map(\.id) == items.map(\.id)
        items = new
        for (id, b) in buttons where !new.contains(where: { $0.id == id }) { b.removeFromSuperview(); buttons[id] = nil }
        for i in new {
            let b = buttons[i.id] ?? {
                let b = WordButton("", quiet: true)
                b.label.font = Island.Text.number.native
                b.press = { [weak self] in self?.press(i.id) }
                b.opensMenu = ["indent", "eol", "encoding"].contains(i.id)
                buttons[i.id] = b
                addSubview(b)
                return b
            }()
            if b.text != i.text { b.text = i.text; needsLayout = true }
            b.toolTip = i.tip.isEmpty ? nil : i.tip
        }
        if !sameSet { needsLayout = true }
    }

    private func press(_ id: String) {
        guard let b = buttons[id] else { return }
        func menu(_ list: String) {
            let m = NSMenu()
            Menus.shared.fill(m, list, window: window_)
            m.popUp(positioning: nil, at: NSPoint(x: 0, y: -4), in: b)
        }
        switch id {
        case "caret", "lines", "place": App.shared.send("palette.line", "", in: window_)
        case "letters", "words", "size": App.shared.send("view.inspector-info", "", in: window_)
        case "syntax": App.shared.send("palette.syntax", "", in: window_)
        case "encoding": menu("encodings")
        case "eol": menu("eols")
        case "indent":
            let m = NSMenu()
            for n in [2, 3, 4, 8] { m.addItem(Menus.shared.item(L("{} wide", String(n)), "doc.tab \(n)", "", window: window_)) }
            m.addItem(.separator())
            m.addItem(Menus.shared.item(L("Indent with Spaces"), "doc.spaces", "", window: window_))
            m.addItem(.separator())
            m.addItem(Menus.shared.item(L("To Spaces"), "text.to-spaces", "", window: window_))
            m.addItem(Menus.shared.item(L("To Tabs"), "text.to-tabs", "", window: window_))
            m.popUp(positioning: nil, at: NSPoint(x: 0, y: -4), in: b)
        default: break
        }
    }

    override func layout() {
        super.layout()
        line.frame = CGRect(x: 0, y: 0, width: bounds.width, height: Island.Stroke.line)
        let right = ["indent", "eol", "encoding", "syntax"]
        var x: CGFloat = 4, end = bounds.width - 4
        let y = ((bounds.height - Island.Button.height) / 2).rounded()
        for i in items.reversed() where right.contains(i.id) {
            guard let b = buttons[i.id] else { continue }
            end -= b.frame.width
            b.isHidden = end < 0
            b.frame.origin = CGPoint(x: end, y: y)
        }
        for i in items where !right.contains(i.id) {
            guard let b = buttons[i.id] else { continue }
            b.frame.origin = CGPoint(x: x, y: y)
            b.isHidden = x + b.frame.width > end - 8
            x += b.frame.width
        }
    }
}

func json(_ v: Any) -> String { (try? JSONSerialization.data(withJSONObject: v, options: [.fragmentsAllowed])).map { String(decoding: $0, as: UTF8.self) } ?? "null" }
