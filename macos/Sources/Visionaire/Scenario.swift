import AppKit
import Islands
import PDFKit

@MainActor enum Scenario {
    typealias T = SelfTest

    static let code = """
    import Foundation

    /// Keeps what was asked for and gives it back.
    final class Cache<Key: Hashable, Value> {
        private var kept: [Key: Value] = [:]
        private let limit = 1_000

        func value(for key: Key, make: () throws -> Value) rethrows -> Value {
            if let v = kept[key] {
                return v
            }
            let v = try make()
            if kept.count >= limit {
                kept.removeAll()  // simple, and fast enough
            }
            kept[key] = v
            return v
        }
    }

    let names = ["one", "two", "three"].map { "\\($0)\\n" }
    print(names.count, 0xFF, "https://example.com/path?q=1")

    """

    @discardableResult static func folder() -> URL {
        let u = URL(fileURLWithPath: T.env["VISIONAIRE_FOLDER"]!)
        let f = FileManager.default
        try? f.removeItem(at: u)
        for (p, t) in [("Sources/Cache.swift", code), ("Sources/main.rs", "fn main() {\n    println!(\"hello\");\n}\n"), ("README.md", "# Notes\n\nSome *text* with a [link](https://example.com).\n\n## Second\n\n- one\n- two\n"), ("style.css", "body {\n  color: #336699;\n}\n"), ("data.json", "{\n  \"name\": \"value\",\n  \"list\": [1, 2, 3]\n}\n"), (".hidden", "x\n")] { write(p, t, in: u, f) }
        return u
    }
    static func write(_ p: String, _ t: String, in u: URL? = nil, _ f: FileManager = .default) {
        let x = (u ?? root).appendingPathComponent(p)
        try? f.createDirectory(at: x.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? t.write(to: x, atomically: true, encoding: .utf8)
    }
    static func read(_ p: String) -> String { (try? String(contentsOf: root.appendingPathComponent(p), encoding: .utf8)) ?? "" }
    static var root: URL { URL(fileURLWithPath: T.env["VISIONAIRE_FOLDER"]!) }

    static func open(_ p: String...) async {
        T.app.open(p.map { root.appendingPathComponent($0) }, in: T.w.id)
        await T.wait { !T.w.state.panes.contains { $0.loading } }
        await T.settle(40)
    }

    /// One window with one empty text, whatever was before.
    static func fresh(_ text: String = "", _ syntax: String = "Plain Text") async {
        T.app.dialogs.answers = (0..<20).map { _ in ("", 1) }
        for w in T.app.windows.values where w !== T.w { T.app.send("file.close-window", "", in: w.id) }
        await T.command("file.new")
        await T.command("file.close-others")
        T.app.dialogs.answers = []
        if !T.w.state.palette.isEmpty { await T.command("palette.close") }
        if T.w.state.find.bar > 0 { await T.command("find.close") }
        await T.command("doc.syntax", syntax)
        if !text.isEmpty { T.app.run(T.core.paste(view: T.view, text: text, exactly: true)); T.app.run(T.core.select(view: T.view, at: Span(start: 0, len: 0))) }
        T.w.focusEditor()
        await T.settle(30)
    }

    static let parts: [(String, () async -> Void)] = [
        ("typing", typing), ("drawing", drawing), ("keys", keys), ("pointer", pointer), ("composing", composing), ("folding", folding), ("tabs", tabs), ("windows", windows), ("files", files),
        ("find", find), ("folder", folderPart), ("tree", tree), ("inspector", inspector), ("palette", palette), ("completion", completion), ("splits", splits),
        ("status", status), ("outside", outside), ("drops", drops), ("spelling", spelling), ("full", full), ("again", again), ("settings", settings), ("looks", looks), ("options", options), ("dialogs", dialogs), ("scrolling", scrolling), ("menusa", { await menus(0) }), ("menusb", { await menus(1) }), ("menusc", { await menus(2) }), ("scripts", scripts), ("printing", printing), ("sizes", sizes), ("names", names), ("lights", lights),
    ]

    static func all(only: String?) async {
        if only == "again", FileManager.default.fileExists(atPath: root.appendingPathComponent("run.txt").path) {
            T.note("again")
            return await again()
        }
        folder()
        if let only { T.check(parts.contains { $0.0 == only }, "there is a part \(only)") }
        for (n, f) in parts where only == nil || only == n {
            T.note(n)
            let t = Date()
            await fresh()
            await f()
            T.note("  \(Int(Date().timeIntervalSince(t) * 1000)) ms")
        }
    }

    // MARK: the text

    static func typing() async {
        await fresh("", "Swift")
        await T.type("func a() {\n")
        T.equal(T.text, "func a() {\n    \n}", "Return between brackets opens them")
        await T.type("let s = \"x")
        T.equal(T.text, "func a() {\n    let s = \"x\"\n}", "a quote is closed")
        await T.type("\"")
        T.equal(T.text, "func a() {\n    let s = \"x\"\n}", "typing over the closing quote")
        T.equal(T.pane.seen.rows, 3, "a layer for each row")
        T.equal(T.pane.seen.numbers, [1, 2, 3], "numbers")
        T.equal(T.pane.seen.carets, 1, "one caret")
        await T.key("return")
        await T.type("if x {")
        T.equal(T.text, "func a() {\n    let s = \"x\"\n    if x {}\n}", "the indent goes on")
        await T.key("backspace")
        T.equal(T.text, "func a() {\n    let s = \"x\"\n    if x \n}", "an empty pair goes at once")
        await T.key("cmd+z", 20)
        T.equal(T.text, "", "all undone")
        await T.key("shift+cmd+z", 20)
        T.equal(T.text, "func a() {\n    let s = \"x\"\n    if x \n}", "all done again")
        await T.key("cmd+a")
        T.equal(T.chosen.length, T.text.utf16.count, "everything chosen")
        await T.key("tab")
        T.check(T.text.hasPrefix("    func a() {\n        let"), "Tab indents what is chosen", T.text)
        await T.key("shift+tab")
        T.check(T.text.hasPrefix("func a() {\n    let"), "Shift-Tab takes it back", T.text)
        await T.key("cmd+/")
        T.check(T.text.hasPrefix("// func a() {\n//     let"), "commented", T.text)
        await T.key("cmd+/")
        T.check(T.text.hasPrefix("func a() {\n    let"), "and not", T.text)
        await T.key("cmd+x")
        T.equal(T.text, "", "cut")
        T.check(T.app.board.string(forType: .string)?.hasPrefix("func a()") == true, "it is on the clipboard")
        await T.key("cmd+v", 2)
        T.equal(T.text.components(separatedBy: "func a()").count, 3, "pasted twice")
        await fresh()
        await T.type("Привет, мир 👩‍👧 e")
        T.equal(T.text, "Привет, мир 👩‍👧 e", "other letters")
        await T.key("backspace", 3)
        T.equal(T.text, "Привет, мир ", "a letter of many signs goes at once")
    }

    /// What is drawn is where it should be.
    static func drawing() async {
        let x = T.letter
        for (t, syntax, name) in [("a \u{1F44D} plain words", "Plain Text", "after an emoji"), ("a *b* plain words", "Markdown", "after italics"), ("日本 plain words", "Plain Text", "after ideographs"), ("**ab** plain words", "Markdown", "after bold")] {
            await fresh("x\n" + t + "\nx", syntax)
            await T.settle(60)
            T.check(T.ink(row: 1, from: x * 8, to: x * 17) > 60, "letters \(name) are drawn", "\(T.ink(row: 1, from: x * 8, to: x * 17))")
            T.check(T.ink(row: 1, from: x * 20, to: x * 30) == 0, "and nothing beyond them")
            T.check(T.ink(row: 2, from: x * 2, to: x * 30) == 0, "nor under them")
        }
        T.shot("drawing")
        await fresh("", "Plain Text")
        await T.type("abc")
        await T.calm()
        T.check(T.ink(row: 0, from: 0, to: x * 3) > 20, "typed letters are drawn")
    }

    static func keys() async {
        await fresh("one two three\nfour five\n\nsix seven", "Plain Text")
        await T.key("alt+right")
        T.equal(T.chosen, NSRange(location: 3, length: 0), "to the end of the word")
        await T.key("alt+shift+right")
        T.equal(T.chosen, NSRange(location: 3, length: 4), "a word chosen")
        await T.key("cmd+right")
        T.equal(T.chosen.location, 13, "to the end of the line")
        await T.key("down")
        T.equal(T.chosen.location, 23, "down to a shorter line")
        await T.key("cmd+down")
        T.equal(T.chosen.location, T.text.utf16.count, "to the end")
        await T.key("cmd+up")
        T.equal(T.chosen.location, 0, "to the beginning")
        await T.key("ctrl+cmd+down")
        T.check(T.text.hasPrefix("four five\none two three"), "a line moved down", T.text)
        await T.key("ctrl+cmd+up")
        await T.key("shift+cmd+d")
        T.check(T.text.hasPrefix("one two three\none two three\n"), "a line twice", T.text)
        await T.key("shift+cmd+k")
        T.check(T.text.hasPrefix("one two three\nfour"), "a line gone", T.text)
        await T.key("cmd+up")
        await T.key("ctrl+shift+down")
        T.equal(T.core.selections(view: T.view).count, 2, "a second caret below")
        T.equal(T.pane.seen.carets, 2, "and it is seen")
        await T.type("- ")
        T.check(T.text.hasPrefix("- one two three\n- four five"), "typing at both", T.text)
        await T.key("esc")
        T.equal(T.core.selections(view: T.view).count, 1, "Esc leaves one")
        await T.key("cmd+up")
        await T.key("alt+right", 1)
        await T.key("cmd+d")
        let word = T.core.selected(view: T.view)
        T.equal(word, "one", "⌘D takes the word")
        await T.key("alt+backspace")
        await T.key("ctrl+k")
        T.check(T.text.hasPrefix("- \n"), "Control-K takes the rest of the line", T.text)
    }

    static func pointer() async {
        await fresh("alpha beta gamma\nsecond line here\nthird\n    indented { x }\n", "Swift")
        let x = T.letter
        await T.press(T.at(row: 1, x: x * 7.1))
        T.equal(T.chosen, NSRange(location: 24, length: 0), "a click puts the caret")
        await T.press(T.at(row: 0, x: x * 7.5), clicks: 2)
        T.equal(T.core.selected(view: T.view), "beta", "two clicks take a word")
        await T.press(T.at(row: 1, x: x * 3), clicks: 3)
        T.equal(T.core.selected(view: T.view), "second line here\n", "three take a line")
        await T.press(T.at(row: 0, x: x * 6), [T.at(row: 0, x: x * 9), T.at(row: 1, x: x * 6)])
        T.equal(T.core.selected(view: T.view), "beta gamma\nsecond", "dragging chooses")
        T.check((T.pane.seen.marks.values.reduce(0, +)) >= 2, "the choice is drawn", "\(T.pane.seen.marks)")
        await T.press(T.at(row: 2, x: x * 2), mods: .shift)
        T.equal(T.core.selected(view: T.view), "beta gamma\nsecond line here\nth", "with Shift it grows")
        await T.press(T.at(row: 0, x: 0))
        await T.press(T.at(row: 1, x: 0), mods: .command)
        await T.press(T.at(row: 2, x: 0), mods: .command)
        T.equal(T.core.selections(view: T.view).count, 3, "⌘ adds carets")
        await T.type(">")
        T.check(T.text.hasPrefix(">alpha beta gamma\n>second line here\n>third"), "typed in three places", T.text)
        await T.key("cmd+z")
        await T.key("esc")
        await T.press(T.at(row: 0, x: x * 1), [T.at(row: 1, x: x * 2), T.at(row: 2, x: x * 4)], mods: .option)
        T.equal(T.core.selections(view: T.view).count, 3, "⌥ chooses a column")
        T.equal(T.core.selected(view: T.view), "lph\neco\nhir", "its letters")
        await T.press(T.at(row: 3, x: x * 13), clicks: 2)
        T.equal(T.core.selected(view: T.view), "{ x }", "two clicks on a bracket take all inside")
        // A number of a line.
        await T.press(T.pane.space.convert(CGPoint(x: 8, y: EditorPane.top + 1.5 * T.pane.face.height), to: nil))
        T.equal(T.core.selected(view: T.view), "second line here\n", "a click on a number takes its line")
        // Text dragged elsewhere.
        T.app.run(T.core.select(view: T.view, at: Span(start: 0, len: 6)))
        T.app.run(T.core.dropText(view: T.view, row: 2, x: Float(x * 5), text: "alpha ", moves: true))
        await T.settle()
        T.check(T.text.hasPrefix("beta gamma\nsecond line here\nthirdalpha \n"), "dropped text moves", T.text)
        let before = Look.now.prefs.monoSize
        await T.key("cmd+=")
        T.equal(Look.now.prefs.monoSize, before + 1, "bigger letters")
        await T.key("cmd+0")
        T.equal(Look.now.prefs.monoSize, before, "usual letters")
        let m = Menus.shared.context(T.pane.space, at: 2)
        T.check(m.items.count > 8 && m.items.contains { $0.title == L("Toggle Comment") }, "a menu on the text", "\(m.items.map(\.title))")
    }

    static func composing() async {
        await fresh("ab", "Plain Text")
        let s = T.pane.space
        T.app.run(T.core.select(view: T.view, at: Span(start: 1, len: 0)))
        s.setMarkedText("ｋ", selectedRange: NSRange(location: 1, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
        s.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
        T.equal(T.text, "aかb", "what is composed is in the text")
        T.equal(s.markedRange(), NSRange(location: 1, length: 1), "and marked")
        await T.settle()
        T.check(T.pane.seen.marks.values.reduce(0, +) > 0, "a line under it")
        s.insertText("可", replacementRange: NSRange(location: NSNotFound, length: 0))
        T.equal(T.text, "a可b", "chosen")
        T.check(!s.hasMarkedText(), "nothing is marked any more")
        await T.key("cmd+z")
        T.equal(T.text, "ab", "undone at once")
        let r = s.firstRect(forCharacterRange: NSRange(location: 1, length: 0), actualRange: nil)
        T.check(T.w.window.frame.contains(CGPoint(x: r.midX, y: r.midY)), "input windows know the place", "\(r)")
        s.insertText("é", replacementRange: NSRange(location: 0, length: 1))
        T.equal(T.text, "éb", "a held key puts an accent on the letter")
    }

    static func folding() async {
        await fresh(code, "Swift")
        let all = T.pane.frame_.total
        await T.press(T.pane.space.convert(CGPoint(x: T.pane.gutter - 9, y: EditorPane.top + 7.5 * T.pane.face.height), to: nil))
        T.equal(T.pane.frame_.total, all - 9, "the arrow folds")
        T.check(T.pane.frame_.rows[7].isFolded, "a sign of it")
        T.equal(T.pane.seen.numbers.prefix(9).map { Int($0) }, [1, 2, 3, 4, 5, 6, 7, 8, 18], "numbers go on after it")
        await T.calm()
        T.shot("folded")
        let r = T.pane.frame_.rows[7], chip = RowPainter.chip(r, T.pane.face)
        await T.press(T.pane.space.convert(CGPoint(x: T.pane.gutter + chip.midX, y: EditorPane.top + 7 * T.pane.face.height + chip.midY), to: nil))
        T.equal(T.pane.frame_.total, all, "a click on the sign unfolds")
        // A line that takes several rows has the sign after its last one.
        await fresh("func long(" + String(repeating: "word: Int, ", count: 20) + "x: Int) {\n    a()\n}\n", "Swift")
        await T.key("alt+shift+cmd+[")
        let wrapped = T.pane.frame_.rows.filter { $0.line == 0 }
        T.check(wrapped.count > 1, "a line of several rows")
        T.equal(wrapped.map(\.hasChip), wrapped.indices.map { $0 == wrapped.count - 1 }, "the sign is on the last of them")
        for n in 60...120 {
            T.app.send("doc.text", String(repeating: "a", count: n) + " {\n  b\n}\n", in: T.w.id)
            if !T.pane.frame_.rows[0].isFolded { T.app.send("fold.at", "0", in: T.w.id) }
            guard let r = T.pane.frame_.rows.first(where: \.hasChip) else { T.check(false, "a sign with \(n) letters"); continue }
            if T.pane.gutter + RowPainter.chip(r, T.pane.face).maxX > T.pane.bounds.width { T.check(false, "the sign is inside with \(n) letters") }
        }
        T.shot("folded-wrapped")
        await fresh(code, "Swift")
        T.app.run(T.core.select(view: T.view, at: Span(start: 420, len: 0)))
        await T.key("alt+cmd+[")
        T.check(T.pane.frame_.total < all, "folded by a key")
        await T.key("alt+cmd+]")
        T.equal(T.pane.frame_.total, all, "and unfolded")
        await T.key("alt+shift+cmd+[")
        T.equal(T.pane.frame_.total, all - 14, "all folded")
        await T.key("cmd+f")
        await T.type("removeAll")
        await T.settle(80)
        await T.key("return")
        T.check(T.pane.frame_.total > all - 14, "what is found unfolds")
        await T.key("esc")
        await T.key("alt+shift+cmd+]")
        T.equal(T.pane.frame_.total, all, "all unfolded")
        // Many at once, quickly.
        for _ in 0..<6 { await T.command("fold.level", "1"); await T.command("fold.none") }
        await T.calm()
        T.equal(T.pane.seen.layers, T.pane.seen.rows, "no layer is left behind")
        T.equal(T.pane.seen.rows, min(all, T.pane.seen.rows), "rows")
    }

    // MARK: tabs and windows

    static var tabs_: TabStrip { T.all(TabStrip.self).first! }
    static func tab(_ i: Int) -> TabView { T.all(TabView.self).filter { $0.alphaValue > 0.9 }.sorted { $0.frame.minX < $1.frame.minX }[i] }
    static var titles: [String] { T.w.state.tabs.map(\.title) }

    static func tabs() async {
        T.equal(tabs_.alphaValue, 0, "one tab has no strip")
        await open("Sources/Cache.swift", "README.md", "data.json")
        T.equal(titles, ["Cache.swift", "README.md", "data.json"], "three tabs; the empty one gave its place")
        await T.calm()
        T.equal(tabs_.alphaValue, 1, "the strip")
        await T.click(tab(0))
        T.equal(T.w.state.title, "Cache.swift", "a click picks a tab")
        await T.key("cmd+2")
        T.equal(T.w.state.title, "README.md", "⌘2")
        await T.key("ctrl+tab")
        T.equal(T.w.state.title, "data.json", "⌃Tab")
        await T.key("shift+cmd+[")
        T.equal(T.w.state.title, "README.md", "back")
        T.check(T.w.window.firstResponder === T.pane.space, "the text has the keys")
        let a = T.center(tab(0)), c = T.center(tab(2))
        await T.press(a, [NSPoint(x: a.x + 30, y: a.y), NSPoint(x: c.x, y: c.y), NSPoint(x: c.x + 20, y: c.y)])
        await T.calm()
        T.equal(titles, ["README.md", "data.json", "Cache.swift"], "dragged to another place")
        T.equal(tab(2).accessibilityLabel(), "Cache.swift", "and stands there")
        let close = T.all(BarButton.self, in: tab(1)).first!
        await T.press(T.center(close))
        await T.calm()
        T.equal(titles, ["README.md", "Cache.swift"], "closed by its cross")
        await T.key("shift+cmd+t")
        await T.wait { titles.contains("data.json") }
        T.check(titles.contains("data.json"), "and back again", "\(titles)")
        await T.key("cmd+1")
        await T.type("x")
        await T.settle()
        T.check(T.w.state.tabs[0].changed, "a point says it is changed")
        T.shot("tabs")
        T.app.dialogs.answers = [("", 2)]
        await T.key("cmd+w")
        T.equal(titles.count, 3, "asked before a change is lost, and kept")
        T.app.dialogs.answers = [("", 1)]
        await T.key("cmd+w")
        T.equal(titles.count, 2, "closed without saving")
        T.equal(read("README.md").hasPrefix("# Notes"), true, "the file is as it was")
        for _ in 0..<12 { await T.key("cmd+t") }
        await T.calm()
        T.equal(titles.count, 14, "many tabs")
        T.check(tab(13).frame.width >= 80 || tab(13).frame.maxX > tabs_.bounds.width - 220, "they don't get too narrow", "\(tab(13).frame)")
        T.shot("many-tabs")
        T.equal(T.w.state.tabs.firstIndex { $0.id == T.w.state.tab }, 12, "each came after the one before, and the newest is picked")
        await T.command("file.close-others")
        T.equal(titles.count, 1, "the others closed")
    }

    static func windows() async {
        await open("Sources/Cache.swift", "README.md")
        let first = T.w.id
        await T.command("tab.detach")
        await T.calm()
        T.equal(T.app.windows.count, 2, "a tab in its own window")
        let second = T.app.windows.values.first { $0.id != first }!
        T.equal([T.app.windows[first]!.state.tabs.count, second.state.tabs.count], [1, 1], "each has one")
        T.app.send("tab.merge", "", in: first)
        await T.calm()
        T.equal(T.app.windows.count, 1, "merged again")
        T.equal(T.w.state.tabs.count, 2, "with both tabs")
        T.app.send("file.new-window", "", in: first)
        await T.settle(50)
        T.equal(T.app.windows.count, 2, "a new window")
        let other = T.app.windows.values.first { $0.id != first }!
        let t = T.app.windows[first]!.state.tabs[0].id
        T.app.send("tab.take", "\(t) 0", in: other.id)
        await T.settle(50)
        T.equal(other.state.tabs.map(\.title).first, "Cache.swift", "a tab goes over to another window")
        T.app.send("file.close-window", "", in: other.id)
        await T.settle(50)
        T.equal(T.app.windows.count, 1, "closed")
        // The three buttons stay where the design has them.
        let b = T.w.window.standardWindowButton(.closeButton)!
        let p = b.superview!.convert(CGPoint(x: b.frame.midX, y: b.frame.midY), to: nil)
        T.equal(CGPoint(x: p.x, y: T.w.window.frame.height - p.y), CGPoint(x: 26, y: 26), "the window's buttons")
    }

    // MARK: files

    static func files() async {
        await T.type("hello")
        T.app.dialogs.paths = [[root.appendingPathComponent("new.txt").path]]
        await T.key("cmd+s")
        await T.wait { !T.w.state.changed }
        T.equal(read("new.txt"), "hello", "saved under a name")
        T.equal(T.w.state.title, "new.txt", "it has the name")
        await T.type(" there")
        T.check(T.w.state.changed, "changed")
        await T.key("cmd+s")
        await T.wait { !T.w.state.changed }
        T.equal(read("new.txt"), "hello there", "saved")
        write("new.txt", "from outside")
        await T.wait { T.text == "from outside" }
        T.equal(T.text, "from outside", "a change by another program is taken")
        await T.type("mine ")
        T.app.dialogs.answers = [("", 1)]
        let asked = T.app.dialogs.asked.count
        write("new.txt", "theirs")
        await T.wait { T.app.dialogs.asked.count > asked }
        T.check(T.app.dialogs.asked.count > asked, "asked which one to keep")
        await T.settle(100)
        T.app.dialogs.answers = [("", 0)]
        await T.command("file.revert")
        await T.wait { T.text == "theirs" }
        T.equal(T.text, "theirs", "back to the saved one")
        await T.key("cmd+a")
        await T.type("Привет")
        await T.command("doc.encoding", "windows-1251")
        await T.command("doc.eol", "CRLF")
        await T.type("\nмир")
        await T.key("cmd+s")
        await T.wait { !T.w.state.changed }
        T.equal((try? Data(contentsOf: root.appendingPathComponent("new.txt")))?.count, 11, "written in another encoding, with CRLF")
        await T.command("file.new")
        await T.command("file.close-others")
        await open("new.txt")
        T.equal(T.text.replacingOccurrences(of: "\r\n", with: "\n"), "Привет\nмир", "read again")
        T.check(T.w.state.status.contains { $0.text == "CRLF" }, "and its ends of lines", "\(T.w.state.status.map(\.text))")
        try? FileManager.default.removeItem(at: root.appendingPathComponent("new.txt"))
        await T.wait { T.w.state.tabs.contains { $0.gone } || T.w.state.changed }
        T.check(T.w.state.tabs.contains { $0.gone }, "it is known that the file is gone")
        await T.command("doc.lock")
        let was = T.text
        await T.type("x")
        T.equal(T.text, was, "a locked text doesn't change")
        await T.command("doc.lock")
    }

    // MARK: finding

    static func find() async {
        await fresh(code, "Swift")
        await T.key("cmd+f")
        T.check(T.field("find")?.currentEditor() != nil, "the field has the keys")
        await T.type("kept")
        await T.wait { T.w.state.find.count > 0 }
        T.equal(Int(T.w.state.find.count), 5, "found")
        await T.calm()
        T.shot("find")
        await T.key("return")
        T.equal(T.core.selected(view: T.view), "kept", "Return goes to it")
        let a = T.chosen.location
        await T.key("return")
        T.check(T.chosen.location > a, "and to the next")
        await T.key("shift+return")
        T.equal(T.chosen.location, a, "and back")
        await T.key("cmd+g")
        T.check(T.chosen.location > a, "⌘G")
        await T.click(T.button("Match Case")!)
        T.check(T.w.state.find.case, "big and small letters")
        await T.key("cmd+a")
        await T.type("KEPT")
        await T.settle(60)
        T.equal(Int(T.w.state.find.count), 0, "nothing in capitals")
        await T.click(T.button("Match Case")!)
        await T.click(T.button("Regular Expression")!)
        await T.key("cmd+a")
        await T.type("(k\\w+)\\[")
        await T.wait { T.w.state.find.count == 2 }
        T.equal(Int(T.w.state.find.count), 2, "a pattern")
        await T.key("alt+cmd+f")
        await T.calm()
        T.equal(Int(T.w.state.find.bar), 2, "the second line")
        await T.click(T.field("replace")!)
        await T.type("held.$1[")
        T.shot("replace")
        await T.click(T.button("Replace All")!)
        await T.settle(50)
        T.equal(T.text.components(separatedBy: "held.kept[").count, 3, "replaced by the pattern")
        await T.key("esc")
        T.equal(Int(T.w.state.find.bar), 0, "Esc closes")
        await T.key("cmd+z")
        T.check(!T.text.contains("held."), "undone at once")
        await T.key("cmd+f")
        await T.command("find.query", "{\"text\":\"(\",\"regex\":true}")
        await T.settle(50)
        T.check(!T.w.state.find.error.isEmpty, "a wrong pattern says so")
        T.shot("find-wrong")
        await T.command("find.query", "{\"text\":\"\"}")
        await T.key("esc")
        T.check(T.w.window.firstResponder === T.pane.space, "the text has the keys again")
        T.app.run(T.core.select(view: T.view, at: Span(start: 125, len: 4)))
        await T.key("cmd+e")
        T.check(!T.w.state.find.text.isEmpty, "⌘E takes what is chosen")
        await T.command("find.query", "{\"text\":\"\"}")
    }

    static func folderPart() async {
        T.app.open([root], in: T.w.id)
        await T.settle(100)
        await T.key("shift+cmd+f")
        await T.calm()
        T.equal(T.w.state.side, "find", "the panel")
        T.check(T.field("folder-find")?.currentEditor() != nil, "its field has the keys")
        await T.type("value")
        await T.wait { !T.core.hits(window: T.w.id).isEmpty && !T.core.folderFind(window: T.w.id).running }
        await T.calm()
        T.shot("folder-find")
        let hits = T.core.hits(window: T.w.id)
        T.check(hits.contains { $0.title == "Cache.swift" } && hits.contains { $0.title == "data.json" }, "found in two files", "\(hits.map(\.title))")
        let l = T.all(List.self).first { $0.items.contains { $0.title == "Cache.swift" } && !$0.isHiddenOrHasHiddenAncestor }
        T.check(l != nil, "rows")
        if let l, let i = l.items.firstIndex(where: { $0.arrow == nil }) {
            await T.press(l.table.convert(CGPoint(x: 60, y: l.table.rect(ofRow: i).midY), to: nil))
            await T.wait { T.w.state.title != "Untitled" && T.chosen.length > 0 }
            T.equal(T.core.selected(view: T.view).lowercased(), "value", "a click goes there")
        }
        await T.command("find.folder-with", "thing")
        T.app.dialogs.answers = [("", 0)]
        await T.command("find.folder-query", "{\"text\":\"hello\"}")
        await T.wait { T.core.folderFind(window: T.w.id).count == 1 && !T.core.folderFind(window: T.w.id).running }
        await T.command("find.folder-replace")
        await T.wait { read("Sources/main.rs").contains("thing") }
        T.check(read("Sources/main.rs").contains("println!(\"thing\")"), "replaced in the files", read("Sources/main.rs"))
        write("Sources/main.rs", "fn main() {\n    println!(\"hello\");\n}\n")
        await T.command("view.sidebar")
        await T.calm()
        T.equal(T.w.state.side, "", "put away")
    }

    static func tree() async {
        T.app.open([root], in: T.w.id)
        await open("Sources/Cache.swift")
        await T.calm()
        T.check(T.all(Label.self).contains { $0.stringValue == "folder/Sources" && !$0.isHidden }, "the place of a file is told from the open folder")
        T.app.open([root], in: T.w.id)
        await T.command("view.files", "show")
        await T.wait { !T.core.tree(window: T.w.id).isEmpty }
        await T.calm()
        let l = T.all(List.self).first { $0.takesKeys }!
        T.equal(l.items.map(\.title), ["Sources", "data.json", "README.md", "style.css"], "folders first, no hidden ones")
        func row(_ n: String) -> NSPoint { l.table.convert(CGPoint(x: 90, y: l.table.rect(ofRow: l.items.firstIndex { $0.title == n } ?? 0).midY), to: nil) }
        await T.press(row("Sources"))
        await T.wait { l.items.count > 4 }
        T.equal(l.items.map(\.title).prefix(3).map { $0 }, ["Sources", "Cache.swift", "main.rs"], "a click opens a folder")
        await T.press(row("main.rs"))
        await T.wait { T.w.state.title == "main.rs" }
        T.equal(T.w.state.title, "main.rs", "and a file")
        await T.calm()
        T.shot("tree")
        await T.key("down")
        T.equal(l.items.first { $0.id == l.picked }?.title, "data.json", "down")
        await T.key("up", 3)
        T.equal(l.items.first { $0.id == l.picked }?.title, "Sources", "up")
        await T.key("left")
        await T.wait { l.items.count == 4 }
        T.equal(l.items.count, 4, "left folds")
        await T.type("st")
        T.equal(l.items.first { $0.id == l.picked }?.title, "style.css", "letters find a name")
        await T.key("return")
        await T.wait { T.w.state.title == "style.css" }
        T.equal(T.w.state.title, "style.css", "Return opens")
        T.check(T.w.window.firstResponder === T.pane.space, "and gives the keys to the text")
        // A new one, renamed, thrown away.
        T.all(Side.self).first!.new(folder: false, in: root.path)
        await T.settle(50)
        T.check(T.w.window.firstResponder is NSTextView, "a name is asked for in the row")
        await T.type("made.txt")
        T.shot("naming")
        await T.key("return")
        await T.wait { FileManager.default.fileExists(atPath: root.appendingPathComponent("made.txt").path) && l.items.contains { $0.title == "made.txt" } }
        T.check(l.items.contains { $0.title == "made.txt" }, "made", "\(l.items.map(\.title))")
        l.rename(root.appendingPathComponent("made.txt").path)
        await T.settle(30)
        await T.key("cmd+a")
        await T.type("other.md")
        await T.key("return")
        await T.wait { l.items.contains { $0.title == "other.md" } }
        T.check(FileManager.default.fileExists(atPath: root.appendingPathComponent("other.md").path), "renamed")
        T.app.dialogs.answers = [("", 0)]
        await T.command("tree.trash", root.appendingPathComponent("other.md").path)
        await T.wait { !l.items.contains { $0.title == "other.md" } }
        T.check(!FileManager.default.fileExists(atPath: root.appendingPathComponent("other.md").path), "thrown away")
        await T.command("tree.hidden")
        await T.wait { l.items.contains { $0.title == ".hidden" } }
        T.check(l.items.contains { $0.title == ".hidden" }, "hidden ones on demand")
        await T.command("tree.hidden")
        write("outside.txt", "x")
        await T.wait { l.items.contains { $0.title == "outside.txt" } }
        T.check(l.items.contains { $0.title == "outside.txt" }, "a file made by others appears")
        try? FileManager.default.removeItem(at: root.appendingPathComponent("outside.txt"))
        await T.command("view.sidebar")
        await T.calm()
    }

    // MARK: panels

    static func inspector() async {
        await open("Sources/Cache.swift")
        await T.key("cmd+i")
        await T.calm()
        T.equal(T.w.state.inspector, "info", "facts")
        let i = T.core.info(window: T.w.id)
        T.check(i.count > 10, "about the file and the text", "\(i.count)")
        T.shot("info")
        await T.click(T.button("Outline")!)
        await T.calm()
        let l = T.all(List.self).first { !$0.isHiddenOrHasHiddenAncestor && $0.items.contains { $0.title == "value" } }
        T.check(l != nil, "the outline has the method")
        if let l, let k = l.items.firstIndex(where: { $0.title == "value" }) {
            await T.press(l.table.convert(CGPoint(x: 60, y: l.table.rect(ofRow: k).midY), to: nil))
            T.check(T.core.selected(view: T.view).contains("value"), "a click goes to it", T.core.selected(view: T.view))
            T.equal(l.items.first { $0.id == l.picked }?.title, "value", "and it is lit")
        }
        await T.command("doc.encoding", "windows-1252")
        T.app.run(T.core.insert(view: T.view, text: "Ж"))
        await T.click(T.button("Warnings")!)
        await T.wait { !T.core.warnings(window: T.w.id).isEmpty }
        T.check(T.core.warnings(window: T.w.id).contains { $0.line > 0 }, "a letter the encoding doesn't have")
        await T.calm()
        T.shot("warnings")
        await T.key("cmd+z")
        await T.key("cmd+i")
        await T.calm()
        T.equal(T.w.state.inspector, "", "put away")
    }

    static func palette() async {
        await open("Sources/Cache.swift")
        await T.key("cmd+k")
        await T.calm()
        T.equal(T.w.state.palette, "commands", "the palette")
        T.check(T.field("palette")?.currentEditor() != nil, "it has the keys")
        await T.type("upp")
        T.shot("palette")
        T.equal(T.core.palette(window: T.w.id)?.rows.first?.id, "transform.upper", "found by a few letters")
        await T.key("esc")
        await T.calm()
        T.equal(T.w.state.palette, "", "Esc closes")
        T.check(T.w.window.firstResponder === T.pane.space, "the text has the keys")
        T.app.run(T.core.select(view: T.view, at: Span(start: 0, len: 6)))
        await T.key("cmd+k")
        await T.type("upp")
        await T.key("return")
        T.check(T.text.hasPrefix("IMPORT "), "Return does it", String(T.text.prefix(10)))
        await T.key("cmd+z")
        await T.key("cmd+l")
        await T.type("8:10")
        await T.key("return")
        T.equal(T.w.state.status.first?.text, "8:10", "to a line and column")
        await T.key("shift+cmd+r")
        await T.settle(30)
        T.check(T.core.palette(window: T.w.id)?.rows.contains { $0.title == "value" } == true, "symbols")
        await T.key("down")
        T.equal(Int(T.core.palette(window: T.w.id)?.picked ?? 9), 1, "arrows pick")
        await T.press(NSPoint(x: 20, y: 60))
        T.equal(T.w.state.palette, "", "a click beside closes it")
        T.app.open([root], in: T.w.id)
        await T.settle(50)
        await T.key("shift+cmd+o")
        await T.type("css")
        await T.wait { T.core.palette(window: T.w.id)?.rows.first?.title == "style.css" }
        T.equal(T.core.palette(window: T.w.id)?.rows.first?.title, "style.css", "files of the folder")
        await T.calm()
        T.shot("quick-open")
        await T.key("return")
        await T.wait { T.w.state.title == "style.css" }
        T.equal(T.w.state.title, "style.css", "opened")
        await T.command("palette.surround")
        await T.key("esc")
        await T.command("palette.unicode")
        await T.type("1F600")
        await T.key("return")
        T.check(T.text.contains("😀"), "a letter by its number", T.text)
        await T.key("cmd+z")
    }

    static func completion() async {
        await fresh("let something = 1\nlet somewhere = 2\n", "Swift")
        await T.key("cmd+down")
        await T.type("some")
        await T.key("ctrl+space")
        await T.settle(40)
        T.equal(T.w.state.palette, "complete", "words at the caret")
        await T.calm()
        T.shot("complete")
        let menu = T.all(Palette.self).first!
        T.check(abs(menu.frame.minY - (T.w.root.convert(T.at(row: 2, x: 0), from: nil).y + T.pane.face.height / 2)) < 12, "it is under the caret", "\(menu.frame)")
        T.check(T.w.window.firstResponder === T.pane.space, "the text keeps the keys")
        await T.type("w")
        T.equal(T.core.palette(window: T.w.id)?.rows.first?.title, "somewhere", "typing goes on and narrows them")
        await T.key("return")
        T.check(T.text.hasSuffix("\nsomewhere"), "Return takes it", T.text)
        T.equal(T.w.state.palette, "", "and closes")
        await T.command("set", "complete_auto=true")
        await T.type("\nsom")
        await T.wait(1) { T.w.state.palette == "complete" }
        T.equal(T.w.state.palette, "complete", "by itself, if asked for")
        await T.key("esc")
        T.equal(T.w.state.palette, "", "Esc closes it")
        await T.command("set", "complete_auto=null")
    }

    static func splits() async {
        await open("Sources/Cache.swift")
        await T.command("view.split")
        await T.calm()
        T.equal(T.w.panes.count, 2, "two editors")
        let p = T.w.state.panes.map { T.w.panes[$0.view]! }
        T.check(abs(p[0].frame.width - p[1].frame.width) < 2, "of the same width")
        T.shot("split")
        let from = T.view
        await T.key("ctrl+cmd+right")
        T.check(T.view != from, "the other one")
        T.check(T.w.window.firstResponder === T.pane.space, "has the keys")
        await T.type("zz")
        T.equal(T.core.text(view: from, at: Span(start: 0, len: 2)), "zz", "both show one text")
        await T.key("cmd+z")
        let s = T.all(Splitter.self).first { $0.superview === p[0].superview }!
        let c = T.center(s), w0 = p[0].frame.width
        await T.dragSplitter(s, by: 80)
        T.equal(p[0].frame.width, w0 + 80, "the line between them moves")
        _ = c
        await T.command("view.split-down")
        await T.calm()
        T.check(T.w.state.vertical, "one over another")
        await T.command("view.split-close")
        await T.command("view.split-close")
        await T.calm()
        T.equal(T.w.panes.count, 1, "one again")
        T.equal(T.pane.frame.size, T.pane.superview!.bounds.size, "it has all the room")
    }

    static func drops() async {
        await fresh("one two\nthree\n", "Plain Text")
        let x = T.letter, space = T.pane.space
        func drop(_ v: NSView, _ d: Dragged) -> Bool {
            let can = v.draggingEntered(d)
            // Not every view has this one.
            defer { if v.responds(to: #selector(NSDraggingDestination.draggingEnded(_:))) { v.draggingEnded(d) } }
            return !can.isEmpty && v.performDragOperation(d)
        }
        let at = space.convert(T.at(row: 1, x: x * 5.1), from: nil)
        T.check(drop(space, Dragged(space, at) { $0.setString("!", forType: .string) }), "text is taken")
        T.equal(T.text, "one two\nthree!\n", "where it was let go")
        let picture = root.appendingPathComponent("a.png")
        write("notes.md", "")
        await open("notes.md")
        try? Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAAEUlEQVR4nGP4z8DwH4QZYAwAR8oH+Rq28akAAAAASUVORK5CYII=")!.write(to: picture)
        let s2 = T.pane.space
        T.check(drop(s2, Dragged(s2, CGPoint(x: 60, y: 10)) { $0.writeObjects([picture as NSURL]) }), "a file is taken")
        await T.settle(60)
        T.equal(T.text, "![a](a.png)", "a picture in Markdown is a link to it")
        write("page.html", "")
        await open("page.html")
        let s4 = T.pane.space
        T.check(drop(s4, Dragged(s4, CGPoint(x: 60, y: 10)) { $0.writeObjects([picture as NSURL]) }), "a file in a page")
        await T.settle(60)
        T.equal(T.text, "<img src=\"a.png\" alt=\"a\" width=\"2\" height=\"3\">", "with its size")
        let strip = T.w.tabs
        T.check(drop(strip, Dragged(strip, CGPoint(x: 5, y: 5)) { $0.writeObjects([root.appendingPathComponent("style.css") as NSURL]) }), "a file on the tabs")
        await T.wait { T.w.state.title == "style.css" }
        T.equal(T.w.state.title, "style.css", "is opened")
        // A tab of another window.
        let first = T.w, t = first.state.tab
        T.app.send("file.new-window", "", in: first.id)
        await T.calm()
        let second = T.w
        T.check(second !== first, "another window")
        T.check(drop(second.tabs, Dragged(second.tabs, CGPoint(x: 0, y: 5)) { $0.setString("\(t)", forType: TabView.kind) }), "a tab is taken")
        await T.calm()
        T.equal(second.state.tabs.first?.title, "style.css", "it is in the other window")
        T.check(!first.state.tabs.contains { $0.title == "style.css" }, "and no more in the first")
        T.app.send("file.close-window", "", in: second.id)
        await T.calm()
        T.app.open([root], in: T.w.id)
        await T.calm()
        let side = T.w.side
        T.check(drop(side, Dragged(side, CGPoint(x: 20, y: 100)) { $0.writeObjects([root.appendingPathComponent("Sources") as NSURL]) }), "a folder on the sidebar")
        await T.wait { T.w.state.folderName == "Sources" }
        T.equal(T.w.state.folderName, "Sources", "is shown")
        T.pane.state.map { T.check(!$0.locked, "not locked") }
        await T.command("doc.lock")
        let s3 = T.pane.space
        T.check(!drop(s3, Dragged(s3, CGPoint(x: 60, y: 10)) { $0.setString("!", forType: .string) }), "a locked text takes nothing")
    }

    static func spelling() async {
        await fresh("A sentence with a mistaek in it.\nAll of this is right.\n", "Plain Text")
        T.equal(T.pane.seen.marks[8] ?? 0, 0, "nothing is marked before")
        await T.command("doc.spell")
        await T.wait(10) { (T.pane.seen.marks[8] ?? 0) > 0 }
        T.equal(T.pane.seen.marks[8] ?? 0, 1, "the wrong word is marked")
        T.shot("spelling")
        let p = T.at(row: 0, x: T.letter * 20)
        let e = NSEvent.mouseEvent(with: .rightMouseDown, location: p, modifierFlags: [], timestamp: 0, windowNumber: T.w.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        let m = T.pane.space.menu(for: e)
        let guess = m?.items.first { $0.title == "mistake" }
        T.check(guess != nil, "it is guessed", "\(m?.items.map(\.title) ?? [])")
        if let guess, let a = guess.action { NSApp.sendAction(a, to: guess.target ?? T.pane.space, from: guess) }
        await T.settle(100)
        T.check(T.text.hasPrefix("A sentence with a mistake in it."), "and put in", T.text)
        await T.wait(5) { (T.pane.seen.marks[8] ?? 0) == 0 }
        T.equal(T.pane.seen.marks[8] ?? 0, 0, "no mark is left")
        await T.command("doc.spell")
    }

    /// As the system says it; the screen of the person isn't taken for a test.
    static func full() async {
        await open("Sources/Cache.swift", "README.md")
        let x = T.w.titleX
        T.w.windowWillEnterFullScreen(Notification(name: NSWindow.willEnterFullScreenNotification))
        await T.calm()
        T.check(T.w.titleX < x, "the bar goes to the left, where the buttons were", "\(x) \(T.w.titleX)")
        T.shot("full")
        T.w.windowWillExitFullScreen(Notification(name: NSWindow.willExitFullScreenNotification))
        await T.calm()
        T.equal(T.w.titleX, x, "and back")
    }

    /// Two runs, one after another: what was open is there again.
    static func again() async {
        let kept = root.appendingPathComponent("run.txt")
        if !FileManager.default.fileExists(atPath: kept.path) {
            await open("Sources/Cache.swift", "README.md")
            await T.command("file.new")
            await T.type("never saved")
            T.app.send("tab.pick", "\(T.w.state.tabs[0].id)", in: T.w.id)
            await T.settle()
            T.app.run(T.core.select(view: T.view, at: Span(start: 100, len: 5)))
            await T.type("changed")
            T.app.send("fold.all", "", in: T.w.id)
            await T.command("view.split")
            T.app.run(T.core.select(view: T.view, at: Span(start: 3, len: 4)))
            await T.command("view.inspector")
            await T.settle(200)
            try? T.w.state.tabs.map(\.title).joined(separator: ",").write(to: kept, atomically: true, encoding: .utf8)
            T.shot("again-1")
            T.app.send("app.quit", "", in: T.w.id)
            await T.settle(3000)
            T.check(false, "it quits")
            return
        }
        await T.wait { !T.w.state.panes.contains { $0.loading } }
        await T.calm()
        T.shot("again-2")
        T.equal(T.w.state.tabs.map(\.title).joined(separator: ","), (try? String(contentsOf: kept, encoding: .utf8)) ?? "", "the tabs")
        T.equal(T.w.state.title, "Cache.swift", "the one in front")
        T.check(T.text.contains("changed"), "what wasn't saved is there")
        T.check(!read("Sources/Cache.swift").contains("changed"), "but not in the file")
        T.check(T.w.state.changed, "and it is known")
        T.equal(T.w.panes.count, 2, "both editors")
        let two = T.w.state.panes.map { T.core.selection(view: $0.view) }
        T.equal(two.map(\.start), [107, 3], "each at its place")
        T.equal(T.w.state.inspector, "info", "the inspector")
        T.check(T.pane.frame_.total < 24, "what was folded", "\(T.pane.frame_.total)")
        T.app.send("tab.pick", "\(T.w.state.tabs.last!.id)", in: T.w.id)
        await T.settle(60)
        T.equal(T.text, "never saved", "a text without a file")
        await T.command("edit.undo")
        T.check(true, "undo does no harm")
    }

    /// What comes from other programs: files, addresses, services, AppleScript.
    static func outside() async {
        await fresh("one\n", "Plain Text")
        let file = root.appendingPathComponent("a b%ü.txt")
        try? "first\nsecond line\n".write(to: file, atomically: true, encoding: .utf8)
        var u = URLComponents(string: "visionaire://open")!
        u.queryItems = [URLQueryItem(name: "path", value: file.path), URLQueryItem(name: "line", value: "2"), URLQueryItem(name: "column", value: "3"), URLQueryItem(name: "new", value: "")]
        T.app.application(NSApp, open: [u.url!])
        await T.calm()
        T.equal(T.w.state.path.hasSuffix("a b%ü.txt"), true, "an address opens a file")
        T.equal(T.chosen, NSRange(location: 8, length: 0), "at its line and column")
        let count = T.app.windows.count
        u.queryItems![3].value = "1"
        T.app.application(NSApp, open: [u.url!])
        await T.calm()
        T.equal(T.app.windows.count, count, "a file that is open needs no new window")
        write("other.txt", "other")
        u.queryItems![0].value = root.appendingPathComponent("other.txt").path
        T.app.application(NSApp, open: [u.url!])
        await T.calm()
        T.equal(T.app.windows.count, count + 1, "in a new window")
        await T.command("file.close-window")
        await T.calm()
        let before = T.w.state.tabs.count
        T.app.application(NSApp, open: [URL(string: "visionaire://open?path=relative")!, URL(string: "visionaire://other")!])
        await T.calm()
        T.equal(T.w.state.tabs.count, before, "an address without a path does nothing")

        let board = NSPasteboard(name: .init("visionaire.test.service"))
        board.clearContents()
        board.setString("from a service", forType: .string)
        var error: NSString = ""
        T.app.openSelection(board, userData: "", error: &error)
        await T.calm()
        T.equal(T.text, "from a service", "a service opens text")

        guard Bundle.main.bundleIdentifier != nil else { return T.note("  AppleScript is tried only in the bundle") }
        func say(_ s: String) -> String {
            var e: NSDictionary?
            let r = NSAppleScript(source: "using terms from application \"\(Bundle.main.bundlePath)\"\ntell current application\n\(s)\nend tell\nend using terms from")?.executeAndReturnError(&e)
            return e.map { "ERROR \($0[NSAppleScript.errorMessage] ?? $0)" } ?? r?.stringValue ?? "\(r?.int32Value ?? -1)"
        }
        T.equal(say("get name of document 1"), T.w.state.title, "the first document is in front")
        T.equal(say("get contents of document 1"), "from a service", "its text")
        T.equal(say("count documents"), "\(T.w.state.tabs.count)", "all tabs are documents")
        _ = say("set contents of document 1 to \"let a = 1\nlet b = 2\n\"")
        T.equal(T.text, "let a = 1\nlet b = 2\n", "a new text")
        _ = say("set syntax of document 1 to \"Swift\"")
        T.equal(T.w.state.status.last?.text, "Swift", "the syntax")
        T.check(say("set syntax of document 1 to \"Nonsense\"").hasPrefix("ERROR"), "a syntax there is not is an error")
        _ = say("set selected range of document 1 to {4, 1}")
        T.equal(say("get selected text of document 1"), "a", "the selection")
        _ = say("set selected text of document 1 to \"long\"")
        T.check(T.text.hasPrefix("let long = 1"), "is replaced", T.text)
        _ = say("run command \"text.comment\"")
        T.check(T.text.hasPrefix("// let long"), "a command", T.text)
        T.check(say("run command \"no.such\"").hasPrefix("ERROR"), "a command there is not is an error")
        _ = say("set tab width of document 1 to 3")
        T.equal(say("get tab width of document 1"), "3", "the width of tabs")
        T.equal(say("make new document with properties {contents:\"made\"}\nget contents of document 1"), "made", "a new document")
        T.equal(say("get contents of (first document whose name is \"a b%ü.txt\")"), "first\nsecond line\n", "a document by its name")
        T.equal(say("get modified of document 1"), "true", "changed")
        T.equal(say("get version"), Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "", "the version")
        let tabs = T.w.state.tabs.count
        _ = say("close (first document whose name is \"a b%ü.txt\")")
        await T.calm()
        T.equal(T.w.state.tabs.count, tabs - 1, "closed")
    }

    static func status() async {
        await open("Sources/Cache.swift")
        T.equal(T.w.state.status.map(\.text), Look.now.words.isEmpty ? ["1:1", "Lines: 23", "Characters: 604", "4 spaces", "LF", "UTF-8", "Swift"] : ["1:1", "Строк: 23", "Символов: 604", "4 пробела", "LF", "UTF-8", "Swift"], "facts")
        let words = T.all(WordButton.self).filter { !$0.isHiddenOrHasHiddenAncestor }
        T.check(words.contains { $0.text == "Swift" }, "seen in the bar")
        await T.click(words.first { $0.text == "Swift" }!)
        T.equal(T.w.state.palette, "syntax", "a click on the syntax asks for another")
        await T.type("rust")
        await T.key("return")
        T.equal(T.w.state.status.last?.text, "Rust", "chosen")
        await T.command("doc.syntax", "Swift")
        await T.command("set", "status_bar=false")
        await T.calm()
        T.equal(T.w.state.status.count, 0, "hidden")
        await T.command("set", "status_bar=null")
    }

    // MARK: settings and dialogs

    static func settings() async {
        await open("Sources/Cache.swift")
        for p in SettingsView.Page.allCases {
            T.app.dialogs.settings(T.w.window, page: p)
            await T.calm()
            T.check(T.app.dialogs.sheet != nil, "page \(p.rawValue)")
            T.shot("settings-\(p.rawValue)", T.app.dialogs.sheet)
        }
        T.app.dialogs.close()
    }

    static func looks() async {
        await open("Sources/Cache.swift")
        for t in Island.Theme.all {
            await T.command("set.theme", t.id)
            T.equal(Look.now.theme.id, t.id, "theme \(t.id)")
        }
        for l in ["light", "dark"] {
            await T.command("set", "look=\"\(l)\"")
            for t in ["facets", "pine"] {
                await T.command("set.theme", t)
                await T.calm()
                T.equal(T.pane.space.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua, l == "dark", "\(l)")
                T.shot("look-\(t)-\(l)")
            }
        }
        await T.command("set", "look=null")
        await T.command("set", "theme=null")
    }

    static func options() async {
        await open("Sources/Cache.swift")
        let m = T.app.dialogs.model
        m.read()
        m.bool("line_numbers").wrappedValue = false
        await T.settle(30)
        T.equal(T.pane.seen.numbers, [], "no numbers")
        m.bool("line_numbers").wrappedValue = true
        await T.settle(30)
        T.check(!T.pane.seen.numbers.isEmpty, "numbers")
        m.put("wrap", "Swift", false)
        await T.settle(30)
        T.equal(T.w.state.panes[0].wrap, false, "one language differs")
        m.put("wrap", "Swift", nil)
        await T.settle(30)
        T.equal(T.w.state.panes[0].wrap, true, "and not any more")
        await T.command("set", "keys={\"text.trim\":\"ctrl+cmd+t\"}")
        await fresh("a   \nb", "Plain Text")
        await T.key("ctrl+cmd+t")
        T.equal(T.text, "a\nb", "a key of one's own")
        await T.command("set", "keys=null")
        await T.command("set", "snippets=[{\"name\":\"Loop\",\"text\":\"for <<<CURSOR>>> in x {}\",\"key\":\"ctrl+cmd+l\",\"scope\":\"\",\"drop\":\"\"}]")
        await fresh()
        await T.key("ctrl+cmd+l")
        T.equal(T.text, "for  in x {}", "a snippet by its key")
        T.equal(T.chosen.location, 4, "the caret is at its place")
        await T.command("set", "snippets=null")
        await T.command("set", "font_size=24")
        await T.command("set", "mono_size=24")
        await T.calm()
        T.check(T.pane.face.height > 30, "bigger letters, higher rows")
        await T.command("set", "font_size=null")
        await T.command("set", "mono_size=null")
        await T.command("set", "invisibles=true")
        await fresh("a\tb c\n", "Plain Text")
        await T.calm()
        T.shot("invisibles")
        await T.command("set", "invisibles=null")
    }

    static func dialogs() async {
        await fresh("b,2\na,10\nc,1", "Plain Text")
        T.app.dialogs.sort(T.w)
        await T.calm()
        T.shot("sort", T.app.dialogs.sheet)
        T.app.dialogs.close()
        await T.command("sort", "{\"separator\":\",\",\"column\":2,\"numbers\":true}")
        T.equal(T.text, "c,1\nb,2\na,10", "sorted by the second column")
        T.app.dialogs.count(T.w)
        await T.calm()
        T.shot("count", T.app.dialogs.sheet)
        T.app.dialogs.close()
        await T.command("set", "multi={\"List\":[{\"on\":true,\"find\":\"a\",\"with\":\"b\"},{\"on\":true,\"find\":\"b\",\"with\":\"x\"}]}")
        T.app.dialogs.multi(T.w)
        await T.calm()
        T.shot("multi", T.app.dialogs.sheet)
        T.app.dialogs.close()
        await T.command("find.multi", "List")
        T.equal(T.text, "c,1\nx,2\nx,10", "one replacement after another")
        await T.command("set", "multi=null")
        await fresh("👩‍👧é", "Plain Text")
        T.app.dialogs.character(T.w)
        await T.calm()
        T.check(T.app.dialogs.popover?.isShown == true, "about a character")
        T.shot("character", T.app.dialogs.popover?.contentViewController?.view.window)
        T.app.dialogs.popover?.close()
        await fresh("#336699", "CSS")
        await T.key("cmd+a")
        T.app.dialogs.color(T.w, "")
        NSColorPanel.shared.color = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)
        T.app.dialogs.putColor()
        await T.settle(30)
        T.equal(T.text, "#ff0000", "another colour in its place")
        NSColorPanel.shared.close()
        T.app.dialogs.console(show: true)
        await T.calm()
        T.check(T.app.dialogs.consoleIsOpen, "the console")
        T.app.dialogs.closeConsole()
        T.w.toast.say("A few words", in: T.w.root)
        await T.settle(150)
        T.shot("toast")
        T.check(T.w.toast.superview != nil, "a toast")
        await T.wait(4) { T.w.toast.superview == nil }
        T.check(T.w.toast.superview == nil, "goes by itself")
    }

    // MARK: moving about

    static func scrolling() async {
        let long = (1...5000).map { "line \($0) " + String(repeating: "word ", count: $0 % 40) }.joined(separator: "\n")
        await fresh(long, "Plain Text")
        T.pane.scroll(to: 10000, animated: false)
        await T.settle(30)
        T.check(T.pane.seen.first > 200, "far down")
        let rows = T.pane.seen.rows
        T.check(rows < 80, "only what is seen has layers", "\(rows)")
        T.equal(T.pane.seen.layers, rows, "one for each")
        await T.key("cmd+down")
        await T.calm()
        T.check(T.pane.seen.numbers.last == 5000, "the caret brings the end into sight", "\(T.pane.seen.numbers.suffix(2))")
        await T.key("cmd+up")
        await T.calm()
        T.equal(T.pane.offset.y, 0, "and the beginning")
        await T.key("pagedown")
        T.check(T.pane.offset.y > 100, "a page")
        await T.command("doc.wrap")
        await T.calm()
        T.check(T.pane.space.frame.width > T.pane.viewport.width, "long lines go to the side")
        await T.key("cmd+up")
        await T.key("down", 38)
        await T.key("cmd+right")
        await T.calm()
        T.check(T.pane.offset.x > 0, "it follows the caret to the side")
        T.shot("sideways")
        await T.command("doc.wrap")
        await T.calm()
        T.equal(T.pane.offset.x, 0, "and comes back")
        for y in stride(from: 0, to: 60000, by: 900) { T.pane.scroll(to: CGFloat(y), animated: true); await T.settle(8) }
        await T.calm()
        T.equal(T.pane.seen.layers, T.pane.seen.rows, "nothing left behind after fast scrolling")
    }

    // MARK: every command

    /// A third of all items.
    static func menus(_ part: Int) async {
        T.app.open([root], in: T.w.id)
        await open("Sources/Cache.swift")
        // What opens a window of the system, or leaves the program.
        let skip: Set<String> = ["shell.print", "shell.share", "shell.speak", "shell.spelling-panel", "shell.fullscreen", "file.open", "file.open-folder", "file.save-as", "file.import-settings", "file.export-settings", "file.close-window", "shell.scripts-folder", "file.reveal", "app.quit", "recent.clear", "tree.trash", "shell.settings"]
        var n = 0, off: [String] = []
        for (k, i) in T.core.menus().enumerated() where k % 3 == part && !i.id.isEmpty && !skip.contains(i.id) {
            T.app.dialogs.answers = (0..<4).map { _ in ("", 1) }
            if T.w.state.tabs.isEmpty || !T.w.state.path.hasSuffix("Cache.swift") { await open("Sources/Cache.swift") }
            T.app.run(T.core.select(view: T.view, at: Span(start: 60, len: 40)))
            let ok = await T.pick(find(NSApp.mainMenu!, i.id))
            if ok { n += 1 } else { off.append(i.id) }
            if T.app.dialogs.sheet != nil { T.app.dialogs.close() }
            T.app.dialogs.popover?.close()
            if !T.w.state.palette.isEmpty { await T.command("palette.close") }
            for _ in 0..<3 where T.w.state.path.hasSuffix("Cache.swift") && T.w.state.changed { await T.command("edit.undo") }
        }
        T.app.dialogs.answers = []
        NSColorPanel.shared.close()
        T.app.dialogs.closeConsole()
        T.check(n > 40, "every item of the menus was picked", "\(n), off: \(off)")
        T.note("       off then: \(off.joined(separator: ", "))")
        for l in ["set.line_numbers", "set.status_bar", "set.guides", "set.links"] where T.core.state(window: T.w.id, id: l).on == false { await T.command(l) }
        T.app.run(T.core.command(window: 0, id: "set", arg: "ligatures=null"))
        for k in ["invisibles", "page_guide", "smart_quotes", "smart_dashes", "wrap", "mono_size", "font_size"] { await T.command("set", "\(k)=null") }
        // Two items with one key would hide each other.
        var keys: [String: String] = [:], twice: [String] = []
        for i in T.core.menus() where !i.key.isEmpty { if let o = keys[i.key] { twice.append("\(i.key): \(o), \(i.id)") }; keys[i.key] = i.id }
        T.equal(twice, [], "each key does one thing")
    }
    private static func find(_ m: NSMenu, _ id: String) -> NSMenuItem? {
        for i in m.items {
            if (i.representedObject as? Menus.What)?.id == id { return i }
            if let a = i.action, Menus.standardId(a) == id { return i }
            if let s = i.submenu, let f = find(s, id) { return f }
        }
        return nil
    }

    static func scripts() async {
        let dir = URL(fileURLWithPath: T.app.support).appendingPathComponent("Scripts")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let f = dir.appendingPathComponent("Shout.sh")
        try? "#!/bin/sh\n# %%%{CotEditorXInput=Selection}%%%\n# %%%{CotEditorXOutput=ReplaceSelection}%%%\ntr a-z A-Z\necho done >&2\n".write(to: f, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: f.path)
        await T.command("scripts.read")
        await T.wait { T.core.menu(list: "scripts").contains { $0.title == "Shout" } }
        T.check(T.core.menu(list: "scripts").contains { $0.title == "Shout" }, "a script in the menu", "\(T.core.menu(list: "scripts").map(\.title))")
        await fresh("say it", "Plain Text")
        await T.key("cmd+a")
        await T.command("script", f.path)
        await T.wait { T.text.hasPrefix("SAY IT") }
        T.check(T.text.hasPrefix("SAY IT"), "it changed the text", T.text)
        await T.wait { T.app.dialogs.consoleIsOpen }
        await T.calm()
        T.check(T.core.console().contains { $0.text.contains("done") }, "what it said is in the console")
        T.shot("console", NSApp.windows.first { $0.title == L("Console") })
        T.app.dialogs.closeConsole()
    }

    static func printing() async {
        await fresh((1...200).map { "let line\($0) = \"text\"" }.joined(separator: "\n"), "Swift")
        let to = root.appendingPathComponent("out.pdf")
        Printing.run(T.w, to: to)
        await T.settle(100)
        let pdf = PDFDocument(url: to)
        T.check((pdf?.pageCount ?? 0) >= 4, "pages", "\(pdf?.pageCount ?? 0)")
        let all = pdf?.string ?? ""
        T.check(all.contains("line1 ") && all.contains("line200 "), "from the first line to the last", String(all.prefix(80)))
        if let p = pdf?.page(at: 0), let d = T.env["VISIONAIRE_SHOTS"] {
            let i = p.thumbnail(of: CGSize(width: 900, height: 1200), for: .mediaBox)
            if let t = i.tiffRepresentation, let r = NSBitmapImageRep(data: t) { try? r.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: d + "/paper.png")) }
        }
    }

    static func sizes() async {
        await open("Sources/Cache.swift", "README.md")
        let old = T.w.window.frame
        await T.command("view.files", "show")
        await T.command("view.inspector-outline")
        T.w.window.setContentSize(NSSize(width: 480, height: 360))
        await T.calm()
        T.shot("small")
        T.check(T.pane.frame.width >= 300, "the text keeps its room in the smallest window", "\(T.pane.frame.width)")
        T.w.window.setContentSize(NSSize(width: 1400, height: 860))
        await T.calm()
        T.shot("large")
        await T.command("view.sidebar")
        await T.command("view.inspector")
        T.w.window.setFrame(old, display: true)
        await T.calm()
    }

    /// Everything that can be pressed has a name, and nothing overlaps.
    static func lights() async {
        // The window's buttons never leave their places, whatever changes the title.
        await fresh("func a() {\n  b\n}\n", "Swift")
        await T.calm()
        func places() -> [CGPoint] {
            [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton].map { let b = T.w.window.standardWindowButton($0)!; return b.superview!.convert(b.layer?.presentation()?.position ?? b.frame.origin, to: nil) }
        }
        let still = places()
        var moved: [String] = []
        for (n, c) in [("doc.text", "x"), ("edit.undo", ""), ("file.new", ""), ("tab.prev", ""), ("view.sidebar", ""), ("view.sidebar", ""), ("view.inspector", ""), ("view.inspector", ""), ("fold.all", ""), ("view.split", ""), ("view.split-close", ""), ("find.open", ""), ("find.close", ""), ("file.close-others", "")] {
            T.app.send(n, c, in: T.w.id)
            for k in 0..<16 {
                if places() != still { moved.append("\(n) \(k): \(places())") }
                await T.settle(6)
            }
        }
        T.check(moved.isEmpty, "the window's buttons stay", "\(still)\n" + moved.prefix(12).joined(separator: "\n"))
    }

    static func names() async {
        await open("Sources/Cache.swift", "README.md")
        await T.command("view.files", "show")
        await T.command("view.inspector-info")
        await T.command("find.replace-open")
        await T.calm()
        let all = T.all(Pressed.self).filter { !$0.isHiddenOrHasHiddenAncestor && $0.alphaValue > 0 }
        let none = all.filter { ($0.accessibilityLabel() ?? "").isEmpty }
        T.check(none.isEmpty && all.count > 15, "buttons have names", "\(none)")
        for a in all { for b in all where a !== b && a.superview === b.superview && !a.isHidden && !b.isHidden && a.frame.insetBy(dx: 1, dy: 1).intersects(b.frame) { T.check(false, "apart", "\(a.accessibilityLabel() ?? "") and \(b.accessibilityLabel() ?? "")") } }
        T.equal(T.pane.space.accessibilityRole(), .textArea, "the text is a text for VoiceOver")
        T.check((T.pane.space.accessibilityValue() as? String)?.contains("# Notes") == true, "and can be read")
        T.shot("everything")
        for l in T.all(Label.self) where !l.isHiddenOrHasHiddenAncestor && !l.stringValue.contains("/") {
            T.check(l.frame.width >= min(l.wide, l.superview!.bounds.width - l.frame.minX) - 1, "whole words", "\(l.stringValue) \(l.frame) of \(l.wide)")
        }
        await T.key("esc")
        await T.command("view.sidebar")
        await T.command("view.inspector")
        await T.calm()
    }

    // MARK: pictures only

    /// The picture for the README.
    static func shots() async {
        let dir = folder()
        T.app.open([dir], in: T.w.id)
        await T.calm()
        await open("Sources/Cache.swift", "README.md", "style.css")
        T.app.send("tree.toggle", dir.appendingPathComponent("Sources").path, in: T.w.id)
        await T.command("tab.at", "1")
        await T.command("view.inspector-outline")
        T.app.run(T.core.select(view: T.view, at: Span(start: 415, len: 0)))
        T.app.send("fold.at", "12", in: T.w.id)
        T.app.windows.values.forEach { $0.window.setContentSize(CGSize(width: 1080, height: 620)) }
        await T.calm()
        T.shot("readme")
    }

    // MARK: numbers

    /// Milliseconds until the picture is with the system.
    private static func took(_ body: () -> Void) -> Double {
        let t = CACurrentMediaTime()
        body()
        T.w.root.layoutSubtreeIfNeeded()
        T.w.window.displayIfNeeded()
        CATransaction.flush()
        return (CACurrentMediaTime() - t) * 1000
    }
    private static func say(_ name: String, _ t: [Double]) {
        if T.env["VERBOSE"] != nil { T.note("    " + t.map { String(format: "%.1f", $0) }.joined(separator: " ")) }
        let s = t.sorted()
        func f(_ x: Double) -> String { String(format: "%.2f", x) }
        T.note("  \(name.padding(toLength: 44, withPad: " ", startingAt: 0)) median \(f(s[s.count / 2])), 95% \(f(s[min(s.count * 95 / 100, s.count - 1)])), most \(f(s.last!)) ms")
    }
    private static func say(_ name: String, _ ms: Double) { T.note("  \(name.padding(toLength: 44, withPad: " ", startingAt: 0)) \(String(format: "%.1f", ms)) ms") }
    private static func until(_ name: String, _ f: () -> Bool, _ body: () -> Void) async {
        let t = CACurrentMediaTime()
        body()
        let first = (CACurrentMediaTime() - t) * 1000
        while !f(), CACurrentMediaTime() - t < 30 { await T.settle(1) }
        say(name, (CACurrentMediaTime() - t) * 1000)
        if first > 8 { say("  of it the window stood still for", first) }
    }
    private static var memory: String {
        var i = task_vm_info_data_t(), n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / 4)
        _ = withUnsafeMutablePointer(to: &i) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
        return "\(i.phys_footprint / 1_000_000) MB"
    }

    private static func measure(_ name: String, typing: Int = 200) async {
        T.note("\(name): \(T.pane.frame_.total) rows")
        func middle() { T.pane.scroll(to: T.pane.space.frame.height / 2, animated: false) }
        middle()
        await T.settle(50)
        var t: [Double] = []
        for _ in 0..<150 { t.append(took { T.pane.scroll(to: T.pane.offset.y + 40, animated: false) }); await T.settle(1) }
        say("scrolling by 40 points", t)
        t = []
        for _ in 0..<100 { t.append(took { T.pane.scroll(to: T.pane.offset.y + T.pane.viewport.height, animated: false) }); await T.settle(1) }
        say("scrolling by a page", t)
        t = []
        let h = T.pane.space.frame.height
        for k in 0..<60 { t.append(took { T.pane.scroll(to: h * CGFloat((k * 37) % 60) / 60, animated: false) }); await T.settle(1) }
        say("jumping anywhere", t)
        middle()
        await T.press(T.at(row: Int((T.pane.offset.y + 200) / T.pane.face.height), x: 30))
        t = []
        for k in 0..<typing { let e = T.event(k % 9 == 8 ? "space" : "e", in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(1) }
        say("a letter typed", t)
        t = []
        for _ in 0..<40 { let e = T.event("return", in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(1) }
        say("a line added", t)
        t = []
        for _ in 0..<100 { let e = T.event("down", in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(1) }
        say("the caret moved", t)
        T.note("  memory \(memory)")
    }

    static func perf(_ what: String) async {
        folder()
        var k = kinfo_proc(), n = MemoryLayout<kinfo_proc>.stride, mib = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        sysctl(&mib, 4, &k, &n, nil, 0)
        let s = k.kp_proc.p_starttime
        say("from the start of the process to here", (Date().timeIntervalSince1970 - Double(s.tv_sec) - Double(s.tv_usec) / 1e6) * 1000)
        T.note("  memory \(memory)")
        switch what {
        case "small":
            write("a.swift", code)
            await open("a.swift")
            await measure("a file of 600 letters")
            var t: [Double] = []
            await T.command("view.files", "show")
            await T.calm()
            for _ in 0..<20 { t.append(took { T.app.send("view.inspector-info", "", in: T.w.id) }); await T.settle(1); t.append(took { T.app.send("view.inspector", "", in: T.w.id) }); await T.settle(1) }
            say("the inspector opened and closed", t)
            await open("Sources/Cache.swift")
            t = []
            for _ in 0..<60 { t.append(took { T.app.send("tab.next", "", in: T.w.id) }); await T.settle(1) }
            say("another tab", t)
            t = []
            for _ in 0..<30 { t.append(took { T.app.send("palette.commands", "", in: T.w.id) }); await T.settle(1); t.append(took { T.app.send("palette.close", "", in: T.w.id) }); await T.settle(1) }
            say("the palette opened and closed", t)
        case "code":
            write("a.swift", String(repeating: code, count: 2000))
            await until("a file of 1.2 MB, 44,000 lines, is shown", { T.w.state.path.hasSuffix("a.swift") && T.pane.seen.rows > 20 }) { T.app.open([root.appendingPathComponent("a.swift")], in: T.w.id) }
            await until("all of it is coloured", { !T.w.state.panes.contains { $0.lexing } }) {}
            await measure("code")
            say("all folded", took { T.app.send("fold.all", "", in: T.w.id) })
            await T.settle(300)
            say("all unfolded", took { T.app.send("fold.none", "", in: T.w.id) })
            await T.settle(300)
            say("all chosen", took { T.app.send("edit.select-all", "", in: T.w.id) })
            say("all indented", took { T.app.send("text.right", "", in: T.w.id) })
            say("undone", took { T.app.send("edit.undo", "", in: T.w.id) })
            await T.command("find.open")
            await until("10,000 places found", { T.w.state.find.count > 1000 }) { T.app.send("find.query", "{\"text\":\"value\"}", in: T.w.id) }
            T.note("  \(T.w.state.find.count) places")
            say("all replaced", took { T.app.send("find.replace-with", "thing", in: T.w.id); T.app.send("find.replace-all", "", in: T.w.id) })
        case "big":
            let row = "2026-12-27 10:15:42.123 INFO  worker[17] handled request /api/v1/items/42 in 12 ms, status=200, bytes=5120\n"
            write("a.log", String(repeating: row, count: 100_000_000 / row.utf8.count))
            await until("a file of 100 MB is shown", { T.w.state.path.hasSuffix("a.log") && T.pane.seen.rows > 20 }) { T.app.open([root.appendingPathComponent("a.log")], in: T.w.id) }
            await measure("100 MB of a log")
            await T.command("find.open")
            await until("935,000 places found", { T.w.state.find.count > 1000 }) { T.app.send("find.query", "{\"text\":\"status\"}", in: T.w.id) }
            T.note("  \(T.w.state.find.count) places")
            await until("saved", { !T.w.state.changed }) { T.app.send("file.save", "", in: T.w.id) }
        case "words":
            write("a.txt", String(repeating: "Одна длинная строка, в которой cafe\u{301} и слова. ", count: 60_000))
            await until("one line of 5 MB of any letters is shown", { T.w.state.path.hasSuffix("a.txt") && T.pane.seen.rows > 20 }) { T.app.open([root.appendingPathComponent("a.txt")], in: T.w.id) }
            await measure("one line of 5 MB of any letters", typing: 60)
        case "line":
            write("a.json", "[" + (0..<400_000).map { "{\"id\":\($0),\"n\":1}" }.joined(separator: ",") + "]")
            await until("one line of 9 MB is shown", { T.w.state.path.hasSuffix("a.json") && T.pane.seen.rows > 20 }) { T.app.open([root.appendingPathComponent("a.json")], in: T.w.id) }
            await measure("one line of 9 MB", typing: 60)
            await T.command("doc.wrap")
            await T.settle(100)
            var t: [Double] = []
            for _ in 0..<50 { let e = T.event("e", in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(1) }
            say("a letter typed without wrapping", t)
        default: break
        }
    }
}
