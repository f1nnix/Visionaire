import AppKit
import Islands

/// The menu bar, made of the core's list of commands. Everything in it is in
/// the palette too.
@MainActor final class Menus: NSObject, NSMenuDelegate, NSMenuItemValidation {
    static let shared = Menus()

    final class What: NSObject {
        let id: String, arg: String, window: UInt32?, run: (() -> Void)?
        init(_ id: String, _ arg: String = "", window: UInt32? = nil, run: (() -> Void)? = nil) { (self.id, self.arg, self.window, self.run) = (id, arg, window, run) }
    }

    private static let standard: [String: Selector] = [
        "edit.undo": #selector(EditorSpace.undo(_:)), "edit.redo": #selector(EditorSpace.redo(_:)), "edit.cut": #selector(EditorSpace.cut(_:)),
        "edit.copy": #selector(EditorSpace.copy(_:)), "edit.paste": #selector(EditorSpace.paste(_:)), "edit.delete": #selector(EditorSpace.delete(_:)), "edit.select-all": #selector(NSResponder.selectAll(_:)),
    ]
    private var lists: [ObjectIdentifier: String] = [:]
    static func standardId(_ a: Selector) -> String? { standard.first { $0.value == a }?.key }

    func item(_ title: String, _ id: String, _ arg: String, window: UInt32? = nil, enabled: Bool = true) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: #selector(press(_:)), keyEquivalent: "")
        i.target = self
        i.representedObject = What(id, arg, window: window)
        i.isEnabled = enabled
        return i
    }

    func item(_ title: String, _ run: @escaping () -> Void) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: #selector(press(_:)), keyEquivalent: "")
        i.target = self
        i.representedObject = What("", run: run)
        return i
    }

    @objc func press(_ i: NSMenuItem) {
        guard let w = i.representedObject as? What else { return }
        if let run = w.run { return run() }
        App.shared.send(w.id, w.arg, in: w.window ?? App.shared.front?.id ?? 0)
    }

    func validateMenuItem(_ i: NSMenuItem) -> Bool {
        guard let w = i.representedObject as? What, w.run == nil, !w.id.isEmpty else { return true }
        let window = w.window ?? App.shared.front?.id ?? 0
        if window == 0 { return App.alone.contains(w.id) || App.shared.core.state(window: 0, id: w.id).enabled }
        let s = App.shared.core.state(window: window, id: w.arg.isEmpty ? w.id : "\(w.id) \(w.arg)")
        i.state = s.on ? .on : .off
        if w.id == "view.sidebar" { i.title = L(s.on ? "Hide Sidebar" : "Show Sidebar"); i.state = .off }
        if w.id == "shell.fullscreen" { i.title = L(App.shared.front?.window.styleMask.contains(.fullScreen) == true ? "Exit Full Screen" : "Enter Full Screen") }
        if w.id == "shell.on-top" { i.state = App.shared.front?.window.level == .floating ? .on : .off }
        return s.enabled
    }

    // MARK: building

    func build() {
        lists = [:]
        let main = NSMenu()
        let name = "Visionaire"
        let app = NSMenu(title: name)
        app.addItem(item(L("About {}", name)) { App.shared.about() })
        app.addItem(.separator())
        let settings = item(L("Settings…"), "shell.settings", "")
        settings.keyEquivalent = ","
        app.addItem(settings)
        app.addItem(.separator())
        let services = NSMenuItem(title: L("Services"), action: nil, keyEquivalent: "")
        services.submenu = NSMenu()
        NSApp.servicesMenu = services.submenu
        app.addItem(services)
        app.addItem(.separator())
        app.addItem(withTitle: L("Hide {}", name), action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        let others = app.addItem(withTitle: L("Hide Others"), action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        others.keyEquivalentModifierMask = [.command, .option]
        app.addItem(withTitle: L("Show All"), action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        app.addItem(.separator())
        let quit = item(L("Quit {}", name), "app.quit", "")
        quit.keyEquivalent = "q"
        app.addItem(quit)
        add(app, to: main)

        var stack: [NSMenu] = [main]
        let all = App.shared.core.menus()
        for (n, i) in all.enumerated() {
            while stack.count > Int(i.depth) + 1 { stack.removeLast() }
            let menu = stack.last!
            if i.title == "-" { menu.addItem(.separator()); continue }
            let isMenu = !i.list.isEmpty || (n + 1 < all.count && all[n + 1].depth > i.depth)
            if isMenu {
                let sub = NSMenu(title: i.title)
                if !i.list.isEmpty {
                    lists[ObjectIdentifier(sub)] = i.list
                    sub.delegate = self
                    sub.autoenablesItems = true
                    if ["snippets", "scripts"].contains(i.list) { fill(sub, i.list) }
                }
                add(sub, to: menu)
                stack.append(sub)
                if i.depth == 0, n > 0, all[..<n].last(where: { $0.depth == 0 }) != nil, i.title == L("Window") { NSApp.windowsMenu = sub }
                continue
            }
            let m = Menus.standard[i.id].map { NSMenuItem(title: i.title, action: $0, keyEquivalent: "") } ?? item(i.title, i.id, i.arg)
            Menus.key(i.key, m)
            menu.addItem(m)
        }
        let help = NSMenu(title: L("Help"))
        help.addItem(item(L("Quick Actions…"), "palette.commands", ""))
        add(help, to: main)
        NSApp.helpMenu = help
        NSApp.mainMenu = main
    }

    private func add(_ sub: NSMenu, to m: NSMenu) {
        let i = NSMenuItem(title: sub.title, action: nil, keyEquivalent: "")
        i.submenu = sub
        m.addItem(i)
    }

    func menuNeedsUpdate(_ m: NSMenu) { if let l = lists[ObjectIdentifier(m)] { fill(m, l) } }

    func fill(_ m: NSMenu, _ list: String, window: UInt32? = nil) {
        m.removeAllItems()
        var stack = [m]
        for i in App.shared.core.menu(list: list) {
            while stack.count > Int(i.depth) + 1 { stack.removeLast() }
            if i.title == "-" { stack.last!.addItem(.separator()); continue }
            if i.id.isEmpty {
                let sub = NSMenu(title: i.title)
                add(sub, to: stack.last!)
                stack.append(sub)
                continue
            }
            let x = item(i.title, i.id, i.arg, window: window)
            Menus.key(i.key, x)
            stack.last!.addItem(x)
        }
        if m.items.isEmpty {
            let none = NSMenuItem(title: L(list == "snippets" ? "Snippets are made in Settings" : "Nothing yet"), action: nil, keyEquivalent: "")
            none.isEnabled = false
            m.addItem(none)
        }
    }

    // MARK: keys

    private static let named: [String: Int] = ["up": NSUpArrowFunctionKey, "down": NSDownArrowFunctionKey, "left": NSLeftArrowFunctionKey, "right": NSRightArrowFunctionKey, "pageup": NSPageUpFunctionKey, "pagedown": NSPageDownFunctionKey, "home": NSHomeFunctionKey, "end": NSEndFunctionKey, "delete": NSDeleteFunctionKey]

    /// `shift+cmd+n` on a menu item.
    static func key(_ k: String, _ i: NSMenuItem) {
        guard !k.isEmpty else { return }
        let (mods, letter) = split(k)
        var e = letter
        if let n = named[letter] { e = String(UnicodeScalar(n)!) }
        if letter == "space" { e = " " }
        if letter == "tab" { e = "\t" }
        if letter == "return" { e = "\r" }
        if letter == "backspace" { e = "\u{8}" }
        if letter.count > 1, letter.first == "f", let n = Int(letter.dropFirst()) { e = String(UnicodeScalar(NSF1FunctionKey + n - 1)!) }
        i.keyEquivalent = e
        i.keyEquivalentModifierMask = mods
    }

    static func split(_ k: String) -> (NSEvent.ModifierFlags, String) {
        var mods: NSEvent.ModifierFlags = [], rest = k
        for (n, f) in [("ctrl+", NSEvent.ModifierFlags.control), ("alt+", .option), ("shift+", .shift), ("cmd+", .command)] where rest.contains(n) {
            mods.insert(f)
            rest = rest.replacingOccurrences(of: n, with: "")
        }
        return (mods, rest)
    }

    /// As the system writes it: ⇧⌘N.
    static func pretty(_ k: String) -> String {
        guard !k.isEmpty else { return "" }
        let (m, l) = split(k)
        let signs = ["up": "↑", "down": "↓", "left": "←", "right": "→", "space": "␣", "tab": "⇥", "return": "↩", "backspace": "⌫", "delete": "⌦", "pageup": "⇞", "pagedown": "⇟", "home": "↖", "end": "↘"]
        return (m.contains(.control) ? "⌃" : "") + (m.contains(.option) ? "⌥" : "") + (m.contains(.shift) ? "⇧" : "") + (m.contains(.command) ? "⌘" : "") + (signs[l] ?? l.uppercased())
    }

    /// The core's name for a key that was pressed.
    static func name(_ e: NSEvent) -> String? {
        let f = e.modifierFlags
        var out = ""
        if f.contains(.control) { out += "ctrl+" }
        if f.contains(.option) { out += "alt+" }
        if f.contains(.shift) { out += "shift+" }
        if f.contains(.command) { out += "cmd+" }
        let codes: [UInt16: String] = [126: "up", 125: "down", 123: "left", 124: "right", 116: "pageup", 121: "pagedown", 115: "home", 119: "end", 36: "return", 48: "tab", 49: "space", 51: "backspace", 117: "delete", 122: "f1", 120: "f2", 99: "f3", 118: "f4", 96: "f5", 97: "f6", 98: "f7", 100: "f8", 101: "f9", 109: "f10", 103: "f11", 111: "f12"]
        if let c = codes[e.keyCode] { return out + c }
        guard let c = e.characters(byApplyingModifiers: [])?.lowercased(), !c.isEmpty, c != "\u{1b}" else { return nil }
        return out + c
    }

    // MARK: on the text

    func context(_ space: EditorSpace, at: Int) -> NSMenu {
        let m = NSMenu(), core = App.shared.core!
        let w = App.shared.front?.id
        if space.pane?.state?.spell == true, let (range, words) = space.wrongWord(at: at) {
            for g in words.prefix(5) { m.addItem(item(g) { App.shared.run(core.insertAt(view: space.id, text: g, instead: Span(range))) }) }
            if words.isEmpty { let n = NSMenuItem(title: L("No guesses"), action: nil, keyEquivalent: ""); n.isEnabled = false; m.addItem(n) }
            let word = core.text(view: space.id, at: Span(range))
            m.addItem(.separator())
            m.addItem(item(L("Learn Spelling")) { NSSpellChecker.shared.learnWord(word); space.pane?.speller.forget(); space.spellAhead(); space.pane?.redraw(.scroll) })
            m.addItem(item(L("Ignore Spelling")) { NSSpellChecker.shared.ignoreWord(word, inSpellDocumentWithTag: space.pane?.speller.tag ?? 0); space.pane?.speller.forget(); space.pane?.redraw(.scroll) })
            m.addItem(.separator())
        }
        let some = core.selection(view: space.id).len > 0
        if some {
            let word = core.selected(view: space.id)
            if word.count < 60, !word.contains("\n") { m.addItem(item(L("Look Up “{}”", String(word.prefix(24)))) { self.lookUp(space, word) }); m.addItem(.separator()) }
        }
        for (t, s) in [("Cut", #selector(EditorSpace.cut(_:))), ("Copy", #selector(EditorSpace.copy(_:))), ("Paste", #selector(EditorSpace.paste(_:)))] { m.addItem(NSMenuItem(title: L(t), action: s, keyEquivalent: "")) }
        m.addItem(.separator())
        for (t, id) in [("Toggle Comment", "text.comment"), ("Select All Same Words", "select.all-same"), ("Character Info", "shell.character")] { m.addItem(item(L(t), id, "", window: w)) }
        m.addItem(.separator())
        for (t, l) in [("Surround", ""), ("Snippets", "snippets")] {
            let sub = NSMenu(title: L(t))
            if l.isEmpty {
                for p in ["\"|\"", "'|'", "`|`", "(|)", "[|]", "{|}"] { sub.addItem(item(p.replacingOccurrences(of: "|", with: " "), "surround", p, window: w)) }
            } else {
                fill(sub, l, window: w)
            }
            add(sub, to: m)
        }
        m.addItem(.separator())
        m.addItem(item(L("Share…"), "shell.share-text", "", window: w))
        return m
    }

    private func lookUp(_ space: EditorSpace, _ word: String) {
        guard let pane = space.pane else { return }
        let s = core.selection(view: space.id), p = core.place(view: space.id, at: Span(start: s.start, len: 0))
        space.showDefinition(for: NSAttributedString(string: word, attributes: [.font: pane.face.font as Any]), at: CGPoint(x: pane.gutter + CGFloat(p.x), y: EditorPane.top + CGFloat(p.row) * pane.face.height + pane.face.base))
    }
    private var core: Core { App.shared.core }
}
