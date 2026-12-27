import AppKit
import Islands
import SwiftUI
import UniformTypeIdentifiers

/// The core's settings for SwiftUI. A change goes to the core and comes back.
@MainActor @Observable final class SettingsModel {
    private(set) var all: [String: Any] = [:]
    @ObservationIgnored private var stamp: UInt64 = .max
    @ObservationIgnored private(set) lazy var languages = App.shared.core.languages()
    @ObservationIgnored private(set) lazy var encodings = App.shared.core.encodings()

    func read() {
        let core = App.shared.core!, s = core.settingsStamp()
        guard s != stamp else { return }
        stamp = s
        all = (try? JSONSerialization.jsonObject(with: Data(core.settings().utf8))) as? [String: Any] ?? [:]
    }

    func set(_ k: String, _ v: Any) { App.shared.send("set", "\(k)=\(json(v))", in: App.shared.front?.id ?? 0) }

    func bool(_ k: String) -> Binding<Bool> { Binding(get: { self.all[k] as? Bool ?? false }, set: { self.set(k, $0) }) }
    func text(_ k: String) -> Binding<String> { Binding(get: { self.all[k] as? String ?? "" }, set: { self.set(k, $0) }) }
    func int(_ k: String) -> Binding<Int> { Binding(get: { self.all[k] as? Int ?? 0 }, set: { self.set(k, $0) }) }
    func number(_ k: String) -> Binding<Double> { Binding(get: { self.all[k] as? Double ?? 0 }, set: { self.set(k, ($0 * 100).rounded() / 100) }) }

    // What differs for a kind of text or one language.
    var modes: [String: [String: Any]] { all["modes"] as? [String: [String: Any]] ?? [:] }

    func own(_ k: String, _ mode: String) -> Any? {
        if mode.isEmpty { return all[k] }
        if let v = modes[mode]?[k] { return v }
        if let l = languages.first(where: { $0.name == mode }), let v = modes[l.kind.isEmpty ? "code" : l.kind]?[k] { return v }
        return k == "mono" ? true : all[k]
    }
    func put(_ k: String, _ mode: String, _ v: Any?) {
        if mode.isEmpty { return set(k, v ?? NSNull()) }
        var m = modes
        m[mode, default: [:]][k] = v
        if m[mode]?.isEmpty == true { m[mode] = nil }
        set("modes", m)
    }
    func differs(_ k: String, _ mode: String) -> Bool { !mode.isEmpty && modes[mode]?[k] != nil }
    func bool(_ k: String, _ mode: String) -> Binding<Bool> { Binding(get: { self.own(k, mode) as? Bool ?? false }, set: { self.put(k, mode, $0) }) }
    func int(_ k: String, _ mode: String) -> Binding<Int> { Binding(get: { self.own(k, mode) as? Int ?? 4 }, set: { self.put(k, mode, $0) }) }
}

struct SettingsView: View {
    enum Page: String, CaseIterable, Identifiable {
        case general, look, editing, files, snippets, keys
        var id: String { rawValue }
        @MainActor var title: String {
            switch self {
            case .general: L("General")
            case .look: L("Look")
            case .editing: L("Editing")
            case .files: L("Files")
            case .snippets: L("Snippets")
            case .keys: L("Keys")
            }
        }
        var icon: String {
            switch self {
            case .general: "gearshape"
            case .look: "paintpalette"
            case .editing: "text.cursor"
            case .files: "doc"
            case .snippets: "text.badge.plus"
            case .keys: "keyboard"
            }
        }
    }
    @Bindable var model: SettingsModel
    @State var page: Page
    var close: () -> Void
    @Environment(\.island) private var theme

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 2) {
                ForEach(Page.allCases) { p in
                    Button { page = p } label: {
                        HStack(spacing: 6) {
                            Image(systemName: p.icon).font(.system(size: Island.Icon.row))
                            Text(p.title)
                        }
                        .foregroundStyle(theme.color(page == p ? \.text : \.dim))
                        .padding(.horizontal, 9)
                        .frame(height: Island.Row.height)
                        .islandRow(picked: page == p)
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(page == p ? .isSelected : [])
                }
                Spacer(minLength: 0)
                Button(L("Close"), systemImage: "xmark", action: close).buttonStyle(.island).keyboardShortcut(.cancelAction)
            }
            .padding(10)
            Rectangle().fill(theme.color(\.line)).frame(height: Island.Stroke.line)
            Group {
                switch page {
                case .general: GeneralPage(model: model)
                case .look: LookPage(model: model)
                case .editing: EditingPage(model: model)
                case .files: FilesPage(model: model)
                case .snippets: SnippetsPage(model: model)
                case .keys: KeysPage(model: model)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .transition(.opacity)
            .id(page)
        }
        .animation(.islandFade, value: page)
    }
}

/// A form on the theme's own colours.
private struct Sheeted<V: View>: View {
    @ViewBuilder var content: V
    @Environment(\.island) private var theme
    var body: some View {
        Form { Group { content }.listRowBackground(theme.color(\.fill)) }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .contentMargins(.top, 14, for: .scrollContent)
    }
}

private struct Note: View {
    var text: String
    init(_ t: String) { text = t }
    @Environment(\.island) private var theme
    var body: some View { Text(text).font(Island.Text.small.font).foregroundStyle(theme.color(\.dim)) }
}

private struct GeneralPage: View {
    @Bindable var model: SettingsModel
    var body: some View {
        Sheeted {
            Section {
                Picker(L("On start"), selection: model.text("startup")) {
                    Text(L("Last windows")).tag("restore")
                    Text(L("New document")).tag("new")
                    Text(L("Nothing")).tag("nothing")
                }
                Toggle(isOn: model.bool("keep_unsaved")) {
                    Text(L("Keep unsaved text when quitting"))
                    Note(L("It is there again on the next start."))
                }
                .disabled(model.all["startup"] as? String != "restore")
                Toggle(L("Open files in tabs"), isOn: model.bool("in_tabs"))
            }
            Section {
                Picker(L("File changed by another program"), selection: model.text("on_conflict")) {
                    Text(L("Ask")).tag("ask")
                    Text(L("Reload")).tag("reload")
                    Text(L("Keep mine")).tag("keep")
                }
                Toggle(L("Hidden files in the file browser"), isOn: model.bool("hidden_files"))
            }
            Section(L("Status Bar")) {
                Toggle(L("Status Bar"), isOn: model.bool("status_bar"))
                ForEach([("caret", "Line and column"), ("lines", "Lines"), ("letters", "Characters"), ("words", "Words"), ("place", "Position"), ("size", "File size"), ("indent", "Indentation"), ("eol", "Line Endings"), ("encoding", "Text Encoding"), ("syntax", "Syntax")], id: \.0) { id, name in
                    Toggle(L(name), isOn: item(id)).disabled(model.all["status_bar"] as? Bool != true)
                }
            }
            Section(L("Command Line")) {
                LabeledContent {
                    Button(L("Copy Command")) { App.shared.copy("sudo ln -sf '\(Bundle.main.bundlePath)/Contents/SharedSupport/visionaire' /usr/local/bin/visionaire") }
                } label: {
                    Text("visionaire")
                    Note(L("Opens files from Terminal: visionaire file:line"))
                }
            }
        }
    }
    private static let order = ["caret", "lines", "letters", "words", "place", "size", "indent", "eol", "encoding", "syntax"]
    private func item(_ id: String) -> Binding<Bool> {
        let now = model.all["status"] as? [String] ?? []
        return Binding(get: { now.contains(id) }, set: { on in model.set("status", Self.order.filter { $0 == id ? on : now.contains($0) }) })
    }
}

private struct LookPage: View {
    @Bindable var model: SettingsModel
    @Environment(\.island) private var theme
    private static let mono: [String] = families(true), all: [String] = families(false)
    private static func families(_ mono: Bool) -> [String] {
        let m = NSFontManager.shared
        guard mono else { return m.availableFontFamilies.filter { !$0.hasPrefix(".") } }
        let names = m.availableFontNames(with: .fixedPitchFontMask) ?? []
        return Array(Set(names.compactMap { NSFont(name: $0, size: 12)?.familyName })).filter { !$0.hasPrefix(".") }.sorted()
    }

    var body: some View {
        Sheeted {
            Section {
                Picker(L("Appearance"), selection: model.text("look")) {
                    Text(L("As in the system")).tag("system")
                    Text(L("Light")).tag("light")
                    Text(L("Dark")).tag("dark")
                }
                .pickerStyle(.segmented)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 116), spacing: 10)], spacing: 10) {
                    ForEach(Island.Theme.all) { t in Swatch(theme: t, isOn: model.all["theme"] as? String == t.id) { model.set("theme", t.id) } }
                }
                .padding(.vertical, 4)
                Picker(L("Motion"), selection: model.text("motion")) {
                    Text(L("Always")).tag("always")
                    Text(L("As in the system")).tag("system")
                    Text(L("Off")).tag("off")
                }
            }
            Section(L("Font")) {
                font(L("Monospaced"), "mono_font", "mono_size", Self.mono)
                font(L("Proportional"), "font", "font_size", Self.all)
                LabeledContent(L("Line height")) {
                    HStack {
                        Slider(value: model.number("line_height"), in: 1...2.4, step: 0.05).frame(width: 160).labelsHidden()
                        Text((model.all["line_height"] as? Double ?? 1.4).formatted(.number.precision(.fractionLength(2)))).monospacedDigit().frame(width: 36, alignment: .trailing)
                    }
                }
                Toggle(L("Ligatures"), isOn: model.bool("ligatures"))
                Toggle(L("Smooth letters"), isOn: model.bool("antialias"))
            }
            Section(L("In the text")) {
                Toggle(L("Line Numbers"), isOn: model.bool("line_numbers"))
                Toggle(L("Folding arrows"), isOn: model.bool("folding"))
                Toggle(L("Current line"), isOn: model.bool("current_line"))
                Toggle(L("Indent Guides"), isOn: model.bool("guides"))
                Toggle(L("Matching brackets"), isOn: model.bool("show_pairs"))
                Toggle(L("Same words as the selected one"), isOn: model.bool("show_same"))
                Toggle(L("Links"), isOn: model.bool("links"))
                Toggle(L("Page Guide"), isOn: model.bool("page_guide"))
                Stepper(value: model.int("page_column"), in: 1...500) { LabeledContent(L("At column"), value: "\(model.all["page_column"] as? Int ?? 80)") }.disabled(model.all["page_guide"] as? Bool != true)
                Toggle(L("Scroll past the end"), isOn: model.bool("overscroll"))
            }
            Section(L("Invisibles")) {
                Toggle(L("Invisibles"), isOn: model.bool("invisibles"))
                Group {
                    Toggle(L("Spaces"), isOn: model.bool("inv_space"))
                    Toggle(L("Tabs"), isOn: model.bool("inv_tab"))
                    Toggle(L("Line Endings"), isOn: model.bool("inv_eol"))
                    Toggle(L("Others"), isOn: model.bool("inv_other"))
                }
                .disabled(model.all["invisibles"] as? Bool != true)
            }
        }
    }

    private func font(_ title: String, _ name: String, _ size: String, _ list: [String]) -> some View {
        LabeledContent(title) {
            HStack(spacing: 8) {
                Picker("", selection: model.text(name)) {
                    Text(L("System")).tag("")
                    Divider()
                    ForEach(list, id: \.self) { Text($0).tag($0) }
                }
                .labelsHidden()
                .frame(width: 190)
                Text((model.all[size] as? Double ?? 13).formatted()).monospacedDigit().frame(width: 28, alignment: .trailing)
                Stepper("", value: model.number(size), in: 5...96).labelsHidden().accessibilityLabel(L("Size"))
            }
        }
    }
}

/// A small window in the colours of a theme.
private struct Swatch: View {
    var theme: Island.Theme, isOn: Bool, pick: () -> Void
    @Environment(\.colorScheme) private var scheme
    @Environment(\.island) private var now

    var body: some View {
        let c = theme.colors(dark: scheme == .dark)
        Button(action: pick) {
            VStack(spacing: 5) {
                VStack(alignment: .leading, spacing: 4) {
                    Capsule().fill(c.text.color).frame(width: 34, height: 4)
                    Capsule().fill(c.dim.color).frame(width: 52, height: 3)
                    Capsule().fill(c.accent.color).frame(width: 24, height: 3)
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(c.host.color, in: .rect(cornerRadius: Island.Radius.item, style: .continuous))
                .padding(6)
                .background(c.background.color, in: .rect(cornerRadius: Island.Radius.floating, style: .continuous))
                .overlay { RoundedRectangle(cornerRadius: Island.Radius.floating, style: .continuous).strokeBorder(isOn ? now.color(\.accent) : now.color(\.line), lineWidth: isOn ? Island.Stroke.picked : Island.Stroke.line) }
                Text(theme.name).font(Island.Text.small.font).foregroundStyle(now.color(isOn ? \.text : \.dim))
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(theme.name)
        .accessibilityAddTraits(isOn ? .isSelected : [])
        .animation(.islandShade, value: isOn)
    }
}

private struct EditingPage: View {
    @Bindable var model: SettingsModel
    @State private var mode = ""

    var body: some View {
        Sheeted {
            Section {
                Picker(selection: $mode) {
                    Text(L("All")).tag("")
                    Divider()
                    Text(L("Code")).tag("code")
                    Text(L("Markup")).tag("markup")
                    Text(L("Data")).tag("data")
                    Divider()
                    ForEach(model.languages, id: \.name) { Text(title($0.name)).tag($0.name) }
                } label: {
                    Text(L("For"))
                }
            }
            Section(L("Indentation")) {
                Stepper(value: model.int("tab", mode), in: 1...16) { row("Tab width", "tab", value: "\(model.own("tab", mode) as? Int ?? 4)") }
                toggle("Indent with Spaces", "spaces")
                if mode.isEmpty {
                    Toggle(L("Take it from the file"), isOn: model.bool("detect"))
                    Toggle(L("Indent new lines"), isOn: model.bool("auto_indent"))
                    Toggle(L("Tab key indents selected lines"), isOn: model.bool("tab_indents"))
                }
            }
            Section(L("Lines")) {
                if !mode.isEmpty { toggle("Monospaced", "mono") }
                toggle("Wrap Lines", "wrap")
                if mode.isEmpty {
                    Stepper(value: model.int("hang"), in: 0...16) { LabeledContent(L("Indent of wrapped lines"), value: "\(model.all["hang"] as? Int ?? 2)") }
                }
            }
            Section(L("While typing")) {
                toggle("Close brackets and quotes", "pairs")
                toggle("Smart Quotes", "smart_quotes")
                toggle("Smart Dashes", "smart_dashes")
                toggle("Check spelling", "spell")
                toggle("Suggest words", "complete_auto")
                if mode.isEmpty {
                    Stepper(value: model.int("complete_min"), in: 1...10) { LabeledContent(L("After letters"), value: "\(model.all["complete_min"] as? Int ?? 3)") }
                    Toggle(L("Words of the text"), isOn: model.bool("complete_text"))
                    Toggle(L("Words of the language"), isOn: model.bool("complete_lang"))
                }
            }
            if mode.isEmpty {
                Section(L("Comments")) {
                    Toggle(L("Space after the sign"), isOn: model.bool("comment_space"))
                    Toggle(L("Sign at the indent"), isOn: model.bool("comment_at_indent"))
                }
            }
        }
    }

    private func row(_ title: String, _ k: String, value: String) -> some View {
        LabeledContent {
            HStack(spacing: 6) {
                if model.differs(k, mode) { undo(k) }
                Text(value).monospacedDigit()
            }
        } label: { Text(L(title)) }
    }
    private func toggle(_ title: String, _ k: String) -> some View {
        Toggle(isOn: model.bool(k, mode)) {
            HStack(spacing: 6) {
                Text(L(title))
                if model.differs(k, mode) { undo(k) }
            }
        }
    }
    private func undo(_ k: String) -> some View {
        Button(L("As for all"), systemImage: "arrow.uturn.backward") { model.put(k, mode, nil) }.buttonStyle(.island).help(L("As for all"))
    }
}

private struct FilesPage: View {
    @Bindable var model: SettingsModel
    @Environment(\.island) private var theme
    var body: some View {
        Sheeted {
            Section(L("New document")) {
                Picker(L("Syntax"), selection: model.text("syntax")) { ForEach(model.languages, id: \.name) { Text(title($0.name)).tag($0.name) } }
                Picker(L("Line Endings"), selection: model.text("eol")) { ForEach(["LF", "CRLF", "CR"], id: \.self) { Text($0).tag($0) } }
                Picker(L("Text Encoding"), selection: model.text("encoding")) { ForEach(model.encodings, id: \.name) { Text($0.text).tag($0.name) } }
                Toggle(L("With a Byte Order Mark"), isOn: model.bool("bom")).disabled((model.all["encoding"] as? String)?.hasPrefix("utf") != true)
            }
            Section(L("Opening")) {
                LabeledContent {
                    Menu(L("Change")) {
                        ForEach(model.encodings, id: \.name) { e in
                            Toggle(e.text, isOn: Binding(get: { tried.contains(e.name) }, set: { on in model.set("encodings", on ? tried + [e.name] : tried.filter { $0 != e.name }) }))
                        }
                    }
                    .fixedSize()
                } label: {
                    Text(L("Encodings to try"))
                    Note(tried.compactMap { n in model.encodings.first { $0.name == n }?.text }.joined(separator: ", "))
                }
                Toggle(L("Encoding named in the file"), isOn: model.bool("declared"))
            }
            Section(L("Saving")) {
                Toggle(L("Remove spaces at line ends"), isOn: model.bool("trim_on_save"))
                Toggle(L("On empty lines too"), isOn: model.bool("trim_empty")).disabled(model.all["trim_on_save"] as? Bool != true)
                Toggle(L("Remember the encoding with the file"), isOn: model.bool("mark"))
            }
            Section(L("Print")) {
                Stepper(value: model.number("print_size"), in: 5...40) { LabeledContent(L("Size"), value: (model.all["print_size"] as? Double ?? 10).formatted()) }
                Toggle(L("Line Numbers"), isOn: model.bool("print_numbers"))
                Toggle(L("Colors"), isOn: model.bool("print_color"))
                edge(L("At the top"), "print_header")
                edge(L("At the bottom"), "print_footer")
            }
            Section(L("Own syntaxes")) {
                LabeledContent {
                    Button(L("Show Folder")) {
                        let u = URL(fileURLWithPath: App.shared.support).appendingPathComponent("Syntaxes")
                        try? FileManager.default.createDirectory(at: u, withIntermediateDirectories: true)
                        NSWorkspace.shared.open(u)
                    }
                } label: {
                    Text(model.languages.filter(\.own).map(\.name).joined(separator: ", ").isEmpty ? L("None yet") : model.languages.filter(\.own).map(\.name).joined(separator: ", "))
                    Note(L("JSON files, read on start"))
                }
            }
        }
    }
    private var tried: [String] { model.all["encodings"] as? [String] ?? [] }
    private func edge(_ t: String, _ k: String) -> some View {
        Picker(t, selection: model.text(k)) {
            Text(L("Nothing")).tag("")
            Text(L("File name")).tag("name")
            Text(L("Path")).tag("path")
            Text(L("Date")).tag("date")
            Text(L("Page number")).tag("page")
        }
    }
}

private struct SnippetsPage: View {
    @Bindable var model: SettingsModel
    @State private var at = 0
    @Environment(\.island) private var theme

    private var list: [[String: Any]] { model.all["snippets"] as? [[String: Any]] ?? [] }
    private func text(_ k: String) -> Binding<String> {
        Binding(get: { list.indices.contains(at) ? list[at][k] as? String ?? "" : "" }, set: { v in
            var l = list
            guard l.indices.contains(at) else { return }
            l[at][k] = v
            model.set("snippets", l)
        })
    }
    private func new() {
        var n = L("Snippet"), i = 2
        while list.contains(where: { $0["name"] as? String == n }) { n = L("Snippet") + " \(i)"; i += 1 }
        model.set("snippets", list + [["name": n, "scope": "", "text": "", "key": "", "drop": ""]])
        at = list.count
    }

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) {
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(list.indices, id: \.self) { i in
                            Button { at = i } label: {
                                Text(list[i]["name"] as? String ?? "").lineLimit(1).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 10).frame(height: Island.Row.height).islandRow(picked: i == at)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(Island.Row.inset)
                }
                HStack(spacing: 2) {
                    Button(L("New Snippet"), systemImage: "plus", action: new).buttonStyle(.island)
                    Button(L("Delete"), systemImage: "minus") {
                        var l = list
                        guard l.indices.contains(at) else { return }
                        l.remove(at: at)
                        model.set("snippets", l)
                        at = max(at - 1, 0)
                    }
                    .buttonStyle(.island)
                    .disabled(list.isEmpty)
                    Spacer()
                }
                .padding(4)
            }
            .frame(width: 170)
            Rectangle().fill(theme.color(\.line)).frame(width: Island.Stroke.line)
            if list.isEmpty {
                Note(L("Text put in by a menu, a key or a dropped file")).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                VStack(alignment: .leading, spacing: 12) {
                    TextField(L("Name"), text: text("name"))
                    Picker(L("Syntax"), selection: text("scope")) {
                        Text(L("All")).tag("")
                        Divider()
                        ForEach(model.languages, id: \.name) { Text(title($0.name)).tag($0.name) }
                    }
                    TextEditor(text: text("text"))
                        .font(.system(size: 13, design: .monospaced))
                        .scrollContentBackground(.hidden)
                        .padding(6)
                        .background(theme.color(\.fill), in: .rect(cornerRadius: Island.Radius.block, style: .continuous))
                        .accessibilityLabel(L("Text"))
                    Menu(L("Insert a Value")) {
                        ForEach([("<<<CURSOR>>>", "Caret"), ("<<<SELECTION>>>", "Selected text"), ("<<<DATE:yyyy-MM-dd>>>", "Date")], id: \.0) { v, n in Button(L(n)) { add(v) } }
                        Divider()
                        ForEach([("<<<ABSOLUTE-PATH>>>", "Path of the dropped file"), ("<<<RELATIVE-PATH>>>", "Path from this file"), ("<<<FILENAME>>>", "Its name"), ("<<<IMAGEWIDTH>>>", "Width of the picture"), ("<<<IMAGEHEIGHT>>>", "Height of the picture")], id: \.0) { v, n in Button(L(n)) { add(v) } }
                    }
                    .fixedSize()
                    HStack {
                        Text(L("Key"))
                        KeyField(key: text("key"))
                        Spacer()
                        Text(L("Dropped files"))
                        TextField("png jpg", text: text("drop")).frame(width: 110)
                    }
                }
                .padding(16)
            }
        }
    }
    private func add(_ v: String) { let t = text("text"); t.wrappedValue += v }
}

private struct KeysPage: View {
    @Bindable var model: SettingsModel
    @State private var query = ""
    @State private var taken = ""
    @Environment(\.island) private var theme

    private struct Line: Identifiable { var id, title, path, key: String }
    private var lines: [Line] {
        var path: [String] = [], out: [Line] = []
        let all = App.shared.core.menus()
        for i in all {
            if path.count > Int(i.depth) { path.removeLast(path.count - Int(i.depth)) }
            if i.id.isEmpty { if i.title != "-", i.list.isEmpty { path.append(i.title) }; continue }
            if query.isEmpty || i.title.localizedStandardContains(query) || Menus.pretty(i.key).localizedStandardContains(query) { out.append(Line(id: i.id, title: i.title, path: path.joined(separator: " › "), key: i.key)) }
        }
        return out
    }
    private var own: [String: String] { model.all["keys"] as? [String: String] ?? [:] }

    var body: some View {
        let lines = lines
        VStack(spacing: 0) {
            HStack {
                Image(systemName: "magnifyingglass").foregroundStyle(theme.color(\.dim))
                TextField(L("Command or key"), text: $query).textFieldStyle(.plain)
                if !taken.isEmpty { Note(taken) }
                if !own.isEmpty { Button(L("Reset All")) { model.set("keys", [String: String]()) } }
            }
            .padding(.horizontal, 16)
            .frame(height: 38)
            Rectangle().fill(theme.color(\.line)).frame(height: Island.Stroke.line)
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(lines) { l in
                        HStack {
                            Text(l.title)
                            Text(l.path).font(Island.Text.small.font).foregroundStyle(theme.color(\.dim)).lineLimit(1)
                            Spacer()
                            if own[l.id] != nil {
                                Button(L("Reset"), systemImage: "arrow.uturn.backward") { var k = own; k[l.id] = nil; model.set("keys", k) }.buttonStyle(.island)
                            }
                            KeyField(key: Binding(get: { l.key }, set: { put($0, l.id) }))
                        }
                        .padding(.horizontal, 16)
                        .frame(height: 32)
                    }
                }
                .padding(.vertical, 6)
            }
        }
    }

    private func put(_ key: String, _ id: String) {
        var k = own
        k[id] = key
        taken = ""
        // A key does one thing: the other command gives it up.
        if !key.isEmpty, let o = App.shared.core.menus().first(where: { $0.key == key && $0.id != id }) {
            k[o.id] = ""
            taken = L("Taken from “{}”", o.title)
        }
        model.set("keys", k)
    }
}

/// Click, press the keys, done. Backspace takes the key away.
struct KeyField: NSViewRepresentable {
    @Binding var key: String

    func makeNSView(context: Context) -> Box { Box() }
    func updateNSView(_ v: Box, context: Context) {
        v.set = { key = $0 }
        v.key = key
    }
    func sizeThatFits(_ p: ProposedViewSize, nsView: Box, context: Context) -> CGSize? { CGSize(width: 96, height: 22) }

    final class Box: NSView {
        var set: (String) -> Void = { _ in }
        var key = "" { didSet { needsDisplay = true; setAccessibilityValue(Menus.pretty(key)) } }
        private var isOn = false { didSet { needsDisplay = true } }
        override var acceptsFirstResponder: Bool { true }
        override var isFlipped: Bool { true }
        override func becomeFirstResponder() -> Bool { isOn = true; return true }
        override func resignFirstResponder() -> Bool { isOn = false; return true }
        override func mouseDown(with e: NSEvent) { window?.makeFirstResponder(isOn ? nil : self) }
        override func isAccessibilityElement() -> Bool { true }
        override func accessibilityRole() -> NSAccessibility.Role? { .button }
        override func accessibilityLabel() -> String? { L("Key") }

        override func draw(_ r: NSRect) {
            let l = Look.now
            l.color(\.row).setFill()
            let p = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: Island.Radius.key, yRadius: Island.Radius.key)
            p.fill()
            if isOn { l.color(\.accent).setStroke(); p.lineWidth = Island.Stroke.check; p.stroke() }
            let s = NSAttributedString(string: isOn ? L("Press keys") : key.isEmpty ? "–" : Menus.pretty(key), attributes: [.font: Island.Text.small.native, .foregroundColor: l.color(isOn || key.isEmpty ? \.dim : \.text)])
            let z = s.size()
            s.draw(at: NSPoint(x: (bounds.width - z.width) / 2, y: (bounds.height - z.height) / 2))
        }

        override func performKeyEquivalent(with e: NSEvent) -> Bool {
            guard isOn, e.type == .keyDown else { return false }
            take(e)
            return true
        }
        override func keyDown(with e: NSEvent) { take(e) }
        private func take(_ e: NSEvent) {
            let bare = e.modifierFlags.intersection([.command, .control, .option]).isEmpty
            if e.keyCode == 53, bare { window?.makeFirstResponder(nil); return }
            if e.keyCode == 51, bare { set(""); window?.makeFirstResponder(nil); return }
            guard let n = Menus.name(e) else { return }
            // Without ⌘ or ⌃ only the keys on top do something.
            if bare, n.range(of: #"^(shift\+)?f\d+$"#, options: .regularExpression) == nil { return NSSound.beep() }
            set(n)
            window?.makeFirstResponder(nil)
        }
    }
}

/// Names of languages are the same everywhere, but this one is a word.
@MainActor private func title(_ syntax: String) -> String { syntax == "Plain Text" ? L("Plain Text") : syntax }
