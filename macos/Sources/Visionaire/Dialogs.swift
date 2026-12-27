import AppKit
import AVFoundation
import Islands
import SwiftUI
import UniformTypeIdentifiers

/// Questions, panels and sheets.
@MainActor final class Dialogs: NSObject {
    /// Tests answer by themselves instead of a person.
    var answers: [(String, UInt32)] = [], paths: [[String]] = []
    private(set) var asked: [String] = []
    private(set) var sheet: NSWindow?
    private var consoleWindow: NSWindow?
    private var consoleModel: ConsoleModel?
    let model = SettingsModel()
    private var colorTarget: UInt32?, colorForm = "hex", colorPicks = false

    // MARK: questions

    func ask(_ w: NSWindow?, _ title: String, _ text: String, _ buttons: [String], _ danger: UInt32?, _ done: @escaping (UInt32) -> Void) {
        asked.append(title)
        if !answers.isEmpty, let i = answers.firstIndex(where: { $0.0.isEmpty || title.contains($0.0) }) { return done(answers.remove(at: i).1) }
        if App.shared.pretendsKeys {
            SelfTest.check(false, "a question nobody waited for", title)
            return done(UInt32(buttons.count - 1))
        }
        let a = NSAlert()
        a.messageText = title
        a.informativeText = text
        for (i, b) in buttons.enumerated() {
            let x = a.addButton(withTitle: b)
            if danger == UInt32(i) { x.hasDestructiveAction = true }
            if i == buttons.count - 1, i > 0 { x.keyEquivalent = "\u{1b}" }
        }
        let answer = { (r: NSApplication.ModalResponse) in
            let n = r.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
            done(UInt32(n >= 0 && n < buttons.count ? n : buttons.count - 1))
        }
        if let w, w.attachedSheet == nil { a.beginSheetModal(for: w, completionHandler: answer) } else { answer(a.runModal()) }
    }

    func open(_ w: NSWindow?, _ folders: Bool, _ dir: String, _ title: String, _ kinds: [String], _ done: @escaping ([String]) -> Void) {
        if !paths.isEmpty || App.shared.pretendsKeys { return done(paths.isEmpty ? [] : paths.removeFirst()) }
        let p = NSOpenPanel()
        p.canChooseDirectories = true
        p.canChooseFiles = !folders
        p.allowsMultipleSelection = !folders
        p.treatsFilePackagesAsDirectories = true
        if !dir.isEmpty { p.directoryURL = URL(fileURLWithPath: dir) }
        if !title.isEmpty { p.message = title }
        if !kinds.isEmpty { p.allowedContentTypes = kinds.compactMap { UTType(filenameExtension: $0) } }
        let hidden = NSButton(checkboxWithTitle: L("Hidden Files"), target: self, action: #selector(hiddenFiles(_:)))
        let box = NSView(frame: NSRect(x: 0, y: 0, width: hidden.intrinsicContentSize.width + 40, height: 36))
        hidden.frame = NSRect(x: 20, y: 9, width: hidden.intrinsicContentSize.width, height: 18)
        box.addSubview(hidden)
        p.accessoryView = box
        p.isAccessoryViewDisclosed = true
        let answer = { (r: NSApplication.ModalResponse) in done(r == .OK ? p.urls.map(\.path) : []) }
        if let w, w.attachedSheet == nil { p.beginSheetModal(for: w, completionHandler: answer) } else { p.begin(completionHandler: answer) }
    }
    @objc private func hiddenFiles(_ b: NSButton) { (b.window as? NSOpenPanel)?.showsHiddenFiles = b.state == .on }

    func save(_ w: NSWindow?, _ name: String, _ dir: String, _ done: @escaping (String?) -> Void) {
        if !paths.isEmpty || App.shared.pretendsKeys { return done(paths.isEmpty ? nil : paths.removeFirst().first) }
        let p = NSSavePanel()
        p.nameFieldStringValue = name
        p.canCreateDirectories = true
        p.isExtensionHidden = false
        p.allowsOtherFileTypes = true
        if !dir.isEmpty { p.directoryURL = URL(fileURLWithPath: dir) }
        let answer = { (r: NSApplication.ModalResponse) in done(r == .OK ? p.url?.path : nil) }
        if let w, w.attachedSheet == nil { p.beginSheetModal(for: w, completionHandler: answer) } else { p.begin(completionHandler: answer) }
    }

    // MARK: sheets

    /// A sheet in the program's own colours.
    private func show<V: View>(_ on: NSWindow?, _ size: CGSize?, _ v: V) {
        let host = NSHostingController(rootView: Themed { v }.frame(width: size?.width, height: size?.height))
        host.sizingOptions = size == nil ? [.preferredContentSize] : []
        let w = NSWindow(contentViewController: host)
        w.styleMask = [.titled, .fullSizeContentView]
        w.titleVisibility = .hidden
        w.titlebarAppearsTransparent = true
        w.isReleasedWhenClosed = false
        if let size { w.setContentSize(size) }
        close()
        sheet = w
        if let on, on.attachedSheet == nil {
            on.beginSheet(w)
        } else {
            w.center()
            w.makeKeyAndOrderFront(nil)
        }
    }

    func close() {
        guard let s = sheet else { return }
        sheet = nil
        if let p = s.sheetParent { p.endSheet(s) } else { s.close() }
    }

    func settings(_ on: NSWindow?, page: SettingsView.Page = .general) {
        model.read()
        show(on, CGSize(width: Island.Window.sheetWidth, height: Island.Window.sheetHeight), SettingsView(model: model, page: page) { self.close() })
    }
    func sort(_ w: WindowController) { show(w.window, nil, SortView(window: w.id) { self.close() }) }
    func multi(_ w: WindowController) { model.read(); show(w.window, CGSize(width: 620, height: 420), MultiView(model: model, window: w.id) { self.close() }) }
    func count(_ w: WindowController) { show(w.window, nil, CountView(view: w.state.active) { self.close() }) }

    func character(_ w: WindowController) {
        guard let p = w.pane else { return }
        let core = App.shared.core!, s = core.selection(view: p.id)
        // The whole letter after the caret, however many signs it is made of.
        guard let c = core.text(view: p.id, at: Span(start: s.start, len: 40)).first else { return NSSound.beep() }
        let pop = NSPopover()
        pop.behavior = .transient
        pop.animates = Look.now.fades
        pop.contentViewController = NSHostingController(rootView: Themed { CharacterView(letter: c) })
        let f = p.frame_
        pop.show(relativeTo: p.rect(row: f.caretRow, x: f.caretX, width: 8), of: p.space, preferredEdge: .maxY)
        popover = pop
    }
    private(set) var popover: NSPopover?

    func refresh() {
        model.read()
        consoleModel?.read()
    }

    // MARK: console

    func console(show: Bool?) {
        if let w = consoleWindow, w.isVisible, show != true { return w.close() }
        let m = consoleModel ?? ConsoleModel()
        consoleModel = m
        m.read()
        let w = consoleWindow ?? {
            let w = NSPanel(contentViewController: NSHostingController(rootView: Themed { ConsoleView(model: m) }))
            w.styleMask = [.titled, .closable, .resizable, .utilityWindow, .nonactivatingPanel]
            w.title = L("Console")
            w.isReleasedWhenClosed = false
            w.setContentSize(NSSize(width: 520, height: 260))
            w.center()
            consoleWindow = w
            return w
        }()
        w.orderFront(nil)
    }
    var consoleIsOpen: Bool { consoleWindow?.isVisible == true }
    func closeConsole() { consoleWindow?.close() }

    // MARK: colour

    /// The system's colours: what is picked goes where the caret is.
    func color(_ w: WindowController?, _ arg: String) {
        guard let w, let p = w.pane else { return }
        let panel = NSColorPanel.shared, text = App.shared.core.selected(view: p.id)
        colorTarget = p.id
        colorPicks = false
        panel.showsAlpha = true
        if let c = App.shared.core.color(text: text), c.count == 4 {
            panel.color = NSColor(srgbRed: c[0], green: c[1], blue: c[2], alpha: c[3])
            colorForm = text.hasPrefix("hsl") ? (c[3] < 1 ? "hsla" : "hsl") : text.hasPrefix("rgb") ? (c[3] < 1 ? "rgba" : "rgb") : c[3] < 1 ? "hexa" : "hex"
        }
        let forms = ["hex", "hexa", "rgb", "rgba", "hsl", "hsla"]
        let pop = NSPopUpButton(frame: NSRect(x: 12, y: 8, width: 110, height: 24))
        pop.addItems(withTitles: ["#rrggbb", "#rrggbbaa", "rgb()", "rgba()", "hsl()", "hsla()"])
        pop.selectItem(at: forms.firstIndex(of: colorForm) ?? 0)
        pop.target = self
        pop.action = #selector(form(_:))
        let put = NSButton(title: L("Insert"), target: self, action: #selector(putColor))
        put.frame = NSRect(x: 128, y: 6, width: max(put.intrinsicContentSize.width, 80), height: 28)
        let box = NSView(frame: NSRect(x: 0, y: 0, width: 230, height: 40))
        box.addSubview(pop)
        box.addSubview(put)
        panel.accessoryView = box
        panel.orderFront(nil)
    }
    @objc private func form(_ p: NSPopUpButton) { colorForm = ["hex", "hexa", "rgb", "rgba", "hsl", "hsla"][max(p.indexOfSelectedItem, 0)] }
    @objc func putColor() {
        guard let v = colorTarget, let c = NSColorPanel.shared.color.usingColorSpace(.sRGB) else { return }
        let core = App.shared.core!
        let s = core.selection(view: v)
        let text = core.colorText(color: [c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent].map(Double.init), form: colorForm)
        App.shared.run(core.insert(view: v, text: text))
        // It stays chosen, so another one can take its place.
        App.shared.run(core.select(view: v, at: Span(start: s.start, len: UInt64(text.utf16.count))))
    }
}

@MainActor final class Speech {
    private let voice = AVSpeechSynthesizer()
    func speak(_ s: AVSpeechUtterance) { voice.speak(s) }
    func stopSpeaking(at b: AVSpeechBoundary) { voice.stopSpeaking(at: b) }
}

/// SwiftUI on the theme's colours.
struct Themed<V: View>: View {
    @ViewBuilder var content: V
    @State private var turn = 0

    var body: some View {
        let _ = turn
        let t = Look.now.theme
        content
            .environment(\.island, t)
            .tint(t.color(\.accent))
            .foregroundStyle(t.color(\.text))
            .font(Island.Text.row.font)
            .background(t.color(\.background))
            .onReceive(NotificationCenter.default.publisher(for: Look.changed)) { _ in turn += 1 }
    }
}

/// The bottom of a dialog.
struct Foot: View {
    var verb: String, on = true, run: () -> Void, close: () -> Void
    var body: some View {
        HStack {
            Spacer()
            Button(L("Cancel"), action: close).keyboardShortcut(.cancelAction)
            Button(verb, action: run).keyboardShortcut(.defaultAction).disabled(!on)
        }
    }
}

// MARK: sorting

struct SortView: View {
    let window: UInt32, close: () -> Void
    @State private var by = "line"
    @State private var separator = ","
    @State private var column = 1
    @State private var pattern = ""
    @State private var group = 0
    @State private var anyCase = true
    @State private var numbers = true
    @State private var keepFirst = false
    @State private var down = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(L("Sort by Pattern")).font(Island.Text.rowStrong.font)
            Picker(L("Sort by"), selection: $by) {
                Text(L("Whole line")).tag("line")
                Text(L("Column")).tag("column")
                Text(L("Regular Expression")).tag("pattern")
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            if by == "column" {
                HStack {
                    TextField(L("Separator"), text: $separator).frame(width: 120)
                    Stepper(L("Column {}", String(column)), value: $column, in: 1...999)
                }
            }
            if by == "pattern" {
                HStack {
                    TextField(L("Regular Expression"), text: $pattern).font(.system(size: 13, design: .monospaced))
                    Stepper(L("Group {}", String(group)), value: $group, in: 0...99)
                }
            }
            VStack(alignment: .leading, spacing: 6) {
                Toggle(L("Ignore case"), isOn: $anyCase)
                Toggle(L("Compare numbers by value"), isOn: $numbers)
                Toggle(L("Leave the first line"), isOn: $keepFirst)
                Toggle(L("Descending"), isOn: $down)
            }
            Foot(verb: L("Sort"), on: by != "pattern" || !pattern.isEmpty, run: run, close: close)
        }
        .padding(20)
        .frame(width: 400)
    }

    private func run() {
        close()
        App.shared.send("sort", json(["separator": by == "column" ? separator : "", "column": column, "pattern": by == "pattern" ? pattern : "", "group": group, "any_case": anyCase, "numbers": numbers, "keep_first": keepFirst, "down": down]), in: window)
    }
}

// MARK: counting

struct CountView: View {
    let view: UInt32, close: () -> Void
    @State private var unit = Look.now.prefs.countUnit
    @State private var breaks = Look.now.prefs.countBreaks
    @State private var spaces = Look.now.prefs.countSpaces
    @State private var one = false

    var body: some View {
        let some = App.shared.core.selection(view: view).len > 0
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                Text(some ? L("In the selection") : L("In the whole text")).font(Island.Text.rowStrong.font)
                Spacer()
                Text(App.shared.core.count(view: view, unit: unit, noBreaks: !breaks, noSpaces: !spaces, oneSpace: one).formatted()).font(Island.Text.rowStrong.font).monospacedDigit().contentTransition(.numericText())
            }
            Picker(L("Unit"), selection: $unit) {
                Text(L("Characters")).tag(UInt32(0))
                Text(L("Unicode scalars")).tag(UInt32(1))
                Text("UTF-16").tag(UInt32(2))
                Text("UTF-8").tag(UInt32(3))
            }
            VStack(alignment: .leading, spacing: 6) {
                Toggle(L("Count line endings"), isOn: $breaks)
                Toggle(L("Count spaces"), isOn: $spaces)
                Toggle(L("Several spaces are one"), isOn: $one).disabled(!spaces)
            }
            HStack {
                Spacer()
                Button(L("Done"), action: close).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 340)
        .onChange(of: unit) { set("count_unit", unit) }
        .onChange(of: breaks) { set("count_breaks", breaks) }
        .onChange(of: spaces) { set("count_spaces", spaces) }
    }
    private func set(_ k: String, _ v: Any) { App.shared.send("set", "\(k)=\(json(v))", in: 0) }
}

// MARK: a character

struct CharacterView: View {
    let letter: Character

    private func name(_ s: Unicode.Scalar) -> String {
        if let n = s.properties.name { return n }
        return ["\n": "LINE FEED", "\r": "CARRIAGE RETURN", "\t": "CHARACTER TABULATION", "\u{1b}": "ESCAPE", "\0": "NULL"][String(s)] ?? s.properties.nameAlias ?? L("Without a name")
    }

    var body: some View {
        let all = Array(letter.unicodeScalars), dim = Look.now.theme.color(\.dim)
        HStack(alignment: .top, spacing: 14) {
            Text(String(letter)).font(.system(size: 44)).frame(minWidth: 52)
            VStack(alignment: .leading, spacing: 8) {
                ForEach(all.indices, id: \.self) { i in
                    VStack(alignment: .leading, spacing: 1) {
                        Text(name(all[i])).font(Island.Text.rowStrong.font).fixedSize(horizontal: false, vertical: true)
                        Text("U+" + String(format: "%04X", all[i].value) + (all[i].value > 0xFFFF ? "   " + all[i].utf16.map { String(format: "%04X", $0) }.joined(separator: " ") : "")).font(Island.Text.small.font).monospacedDigit().foregroundStyle(dim)
                    }
                }
                if all.count > 1 { Text(L("{} signs make one letter", String(all.count))).font(Island.Text.small.font).foregroundStyle(dim) }
            }
            .textSelection(.enabled)
        }
        .padding(14)
        .frame(maxWidth: 340)
        .fixedSize()
    }
}

// MARK: many replacements

struct MultiView: View {
    @Bindable var model: SettingsModel
    let window: UInt32, close: () -> Void
    @State private var list = ""

    private var lists: [String: [[String: Any]]] { model.all["multi"] as? [String: [[String: Any]]] ?? [:] }
    private var names: [String] { lists.keys.sorted { $0.localizedStandardCompare($1) == .orderedAscending } }
    private var rows: [[String: Any]] { lists[list] ?? [] }

    private func put(_ rows: [[String: Any]]?, _ name: String? = nil) {
        var all = lists
        all[name ?? list] = rows
        model.set("multi", all)
    }
    private func text(_ i: Int, _ k: String) -> Binding<String> { Binding(get: { rows.indices.contains(i) ? rows[i][k] as? String ?? "" : "" }, set: { v in change(i, k, v) }) }
    private func flag(_ i: Int, _ k: String) -> Binding<Bool> { Binding(get: { rows.indices.contains(i) ? rows[i][k] as? Bool ?? false : false }, set: { v in change(i, k, v) }) }
    private func change(_ i: Int, _ k: String, _ v: Any) {
        var r = rows
        guard r.indices.contains(i) else { return }
        r[i][k] = v
        put(r)
    }
    private func new() {
        var n = L("List"), i = 2
        while lists[n] != nil { n = L("List") + " \(i)"; i += 1 }
        put([["on": true, "find": "", "with": ""]], n)
        list = n
    }

    var body: some View {
        let t = Look.now.theme
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(L("Multiple Replace")).font(Island.Text.rowStrong.font)
                Spacer()
                if !names.isEmpty {
                    Picker("", selection: $list) { ForEach(names, id: \.self) { Text($0).tag($0) } }.labelsHidden().fixedSize()
                }
                Button(L("New List"), systemImage: "plus", action: new).buttonStyle(.island)
                Button(L("Delete List"), systemImage: "trash") { put(nil); list = names.first ?? "" }.buttonStyle(.island).disabled(list.isEmpty)
            }
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(rows.indices, id: \.self) { i in
                        HStack(spacing: 8) {
                            Toggle("", isOn: flag(i, "on")).labelsHidden().accessibilityLabel(L("Use"))
                            TextField(L("Find"), text: text(i, "find")).textFieldStyle(.plain)
                            Image(systemName: "arrow.right").font(.system(size: Island.Icon.small)).foregroundStyle(t.color(\.faint))
                            TextField(L("Replace"), text: text(i, "with")).textFieldStyle(.plain)
                            Toggle(".*", isOn: flag(i, "regex")).toggleStyle(.button).help(L("Regular Expression"))
                            Toggle("Aa", isOn: flag(i, "case")).toggleStyle(.button).help(L("Match Case"))
                            Button(L("Delete"), systemImage: "xmark") { var r = rows; r.remove(at: i); put(r) }.buttonStyle(.island)
                        }
                        .controlSize(.small)
                        .padding(.horizontal, 12)
                        .frame(height: 36)
                        .overlay(alignment: .bottom) { if i < rows.count - 1 { Rectangle().fill(t.color(\.line)).frame(height: Island.Stroke.hairline) } }
                    }
                }
                .background(t.color(\.fill), in: .rect(cornerRadius: Island.Radius.host, style: .continuous))
            }
            .overlay { if names.isEmpty { Text(L("A list of replacements made one after another")).font(Island.Text.small.font).foregroundStyle(t.color(\.dim)) } }
            HStack {
                Button(L("Add Line")) { if list.isEmpty { new() } else { put(rows + [["on": true, "find": "", "with": ""]]) } }
                Spacer()
                Button(L("Cancel"), action: close).keyboardShortcut(.cancelAction)
                Button(L("Replace All")) { close(); App.shared.send("find.multi", list, in: window) }.keyboardShortcut(.defaultAction).disabled(rows.isEmpty)
            }
        }
        .padding(20)
        .onAppear { if list.isEmpty { list = names.first ?? "" } }
    }
}

// MARK: console

@MainActor @Observable final class ConsoleModel {
    var lines: [Said] = []
    func read() {
        let new = App.shared.core.console()
        if new != lines { lines = new }
    }
}

struct ConsoleView: View {
    var model: ConsoleModel
    var body: some View {
        let t = Look.now.theme
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(model.lines.indices, id: \.self) { i in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(model.lines[i].from).font(Island.Text.small.font).foregroundStyle(t.color(\.dim))
                            Text(model.lines[i].text).font(.system(size: 12, design: .monospaced)).foregroundStyle(model.lines[i].good ? t.color(\.text) : t.color(\.error)).textSelection(.enabled)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
            }
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .defaultScrollAnchor(.bottom, for: .sizeChanges)
            .defaultScrollAnchor(.top, for: .alignment)
            .overlay { if model.lines.isEmpty { Text(L("What scripts say")).font(Island.Text.small.font).foregroundStyle(t.color(\.dim)) } }
            HStack {
                Spacer()
                Button(L("Clear"), systemImage: "trash") { App.shared.send("console.clear", "", in: 0) }.buttonStyle(.island).disabled(model.lines.isEmpty)
            }
            .padding(4)
        }
    }
}
