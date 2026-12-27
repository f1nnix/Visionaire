import AppKit
import Islands

/// The first sidebar, right on the background: the folder's files, or what
/// was found in them.
final class Side: Area {
    private let id: UInt32
    private let files = Area(), finding = Area(), foot = Area()
    private let title = WordTitle()
    let tree = List(takesKeys: true)
    private let empty = Label(.small, \.dim), choose = WordButton("")
    private let query = Field("", icon: "magnifyingglass"), with = Field("", icon: "arrow.2.squarepath")
    let results = List()
    private let count = Label(.small, \.dim), all = WordButton("")
    private var toggles: [BarButton] = []
    private var folder = FolderState(text: "", with: "", regex: false, case: false, word: false, running: false, more: false, error: "", count: 0, files: 0)
    private let gear, plus, showFiles, showFind: BarButton
    private var state: WindowState?
    private var stamps: (UInt64, UInt64) = (0, 0)
    private var asking: Timer?
    private var naming: (dir: String, isFolder: Bool)?
    private var rows: [TreeRow] = []

    /// The folder's name, with a menu.
    final class WordTitle: Pressed {
        let label = Label(.rowStrong)
        init() {
            super.init("")
            toolTip = nil
            addSubview(label)
            opensMenu = true
        }
        required init?(coder: NSCoder) { fatalError() }
        override func layout() {
            super.layout()
            let h = label.intrinsicContentSize.height
            label.frame = CGRect(x: 10, y: ((bounds.height - h) / 2).rounded(), width: max(bounds.width - 20, 0), height: h)
        }
        override func hitTest(_ p: NSPoint) -> NSView? { super.hitTest(p) == nil ? nil : self }
    }

    init(_ id: UInt32) {
        self.id = id
        func send(_ c: String) -> () -> Void { { App.shared.send(c, "", in: id) } }
        gear = BarButton("gearshape", L("Settings"), send("shell.settings"))
        plus = BarButton("plus", L("New File"))
        showFiles = BarButton("folder", L("File Browser"), { App.shared.send("view.files", "show", in: id) })
        showFind = BarButton("magnifyingglass", L("Find in Folder"), { App.shared.send("view.folder-find", "show", in: id) })
        super.init()
        for v in [files, finding, foot] { addSubview(v) }
        for v in [gear, plus, showFiles, showFind] { foot.addSubview(v) }
        for v in [title, tree, empty, choose] as [NSView] { files.addSubview(v) }
        empty.maximumNumberOfLines = 3
        empty.lineBreakMode = .byWordWrapping
        choose.text = L("Open Folder…")
        choose.press = send("file.open-folder")
        plus.press = { [weak self] in self?.new(folder: false) }
        title.press = { [weak self] in self?.titleMenu() }

        tree.press = { [weak self] i, e in self?.pressed(i, e) }
        tree.twice = { [weak self] i in self?.pressed(i, nil) }
        tree.arrowPress = { i in App.shared.send("tree.toggle", i.id, in: id) }
        tree.menuFor = { [weak self] i in self?.menu(i) }
        tree.key = { [weak self] e, _ in self?.key(e) ?? false }
        tree.dragged = { i in URL(fileURLWithPath: i.id) as NSURL }
        tree.renamed = { [weak self] i, name in self?.named(i, name) }
        tree.setAccessibilityLabel(L("File Browser"))

        query.hint = L("Find in Folder")
        with.hint = L("Replace")
        all.text = L("Replace All")
        all.press = send("find.folder-replace")
        toggles = [
            BarButton("textformat", L("Match Case")) { [weak self] in self?.folder.case.toggle(); self?.ask() },
            BarButton("textformat.abc.dottedunderline", L("Whole Words")) { [weak self] in self?.folder.word.toggle(); self?.ask() },
            BarButton("asterisk", L("Regular Expression")) { [weak self] in self?.folder.regex.toggle(); self?.ask() },
        ]
        for v in [query, with, count, all, results] as [NSView] + toggles { finding.addSubview(v) }
        query.changed = { [weak self] _ in self?.askSoon() }
        query.key = { [weak self] k in
            switch k {
            case "insertNewline:": self?.ask()
            case "cancelOperation:": App.shared.window(id)?.focusEditor()
            case "insertTab:": self?.with.focus()
            default: return false
            }
            return true
        }
        with.changed = { App.shared.send("find.folder-with", $0, in: id) }
        with.key = { [weak self] k in
            if k == "insertBacktab:" { self?.query.focus(); return true }
            if k == "cancelOperation:" { App.shared.window(id)?.focusEditor(); return true }
            return false
        }
        results.press = { i, _ in
            if i.arrow != nil { App.shared.send("find.folder-toggle", String(i.id.dropFirst(2)), in: id) } else { App.shared.send("find.folder-open", i.id, in: id) }
        }
        results.arrowPress = { i in App.shared.send("find.folder-toggle", String(i.id.dropFirst(2)), in: id) }
        query.input.setAccessibilityIdentifier("folder-find")
        registerForDraggedTypes([.fileURL])
    }
    required init?(coder: NSCoder) { fatalError() }

    // MARK: showing

    func show(_ s: WindowState) {
        let old = state
        state = s
        guard !s.side.isEmpty else { return }
        let isFind = s.side == "find"
        if old?.side != s.side || old == nil {
            showFiles.isOn = !isFind
            showFind.isOn = isFind
            files.isHidden = isFind
            finding.isHidden = !isFind
            Motion.cross(layer)
        }
        plus.isEnabled = !s.folder.isEmpty && !isFind
        if title.label.stringValue != s.folderName { title.label.say(s.folderName); title.setAccessibilityLabel(s.folderName); title.toolTip = s.folder }
        let none = s.folder.isEmpty
        title.isHidden = none
        tree.isHidden = none
        empty.isHidden = !none
        choose.isHidden = !none
        empty.stringValue = L("The files of a folder")
        if !isFind, s.treeStamp != stamps.0 {
            stamps.0 = s.treeStamp
            rows = App.shared.core.tree(window: id)
            draw_()
        }
        if isFind, s.hitsStamp != stamps.1 {
            stamps.1 = s.hitsStamp
            let core = App.shared.core!
            folder = core.folderFind(window: id)
            if !query.isEdited, query.text != folder.text { query.text = folder.text }
            if with.text != folder.with { with.text = folder.with }
            let hits = core.hits(window: id)
            results.show(hits.map { h in
                if let k = h.hit {
                    return Item(id: "\(h.file) \(k)", title: h.title, dim: true, side: String(h.line), hits: Array(Int(h.from)..<max(Int(h.to), Int(h.from))))
                }
                return Item(id: "f:" + path(h), title: h.title, detail: h.detail, arrow: h.open, strong: true, side: String(h.line))
            })
        }
        if isFind {
            for (b, on) in zip(toggles, [folder.case, folder.word, folder.regex]) { b.isOn = on }
            count.ink = folder.error.isEmpty ? \.dim : \.error
            count.say(!folder.error.isEmpty ? L("Not a pattern") : folder.text.isEmpty ? "" : folder.running && folder.count == 0 ? "…" : folder.count == 0 ? L("Nothing") : L("{} in {} files", Int(folder.count).formatted() + (folder.more ? "+" : ""), Int(folder.files).formatted()))
            all.isEnabled = folder.count > 0
        }
        needsLayout = true
    }

    private func path(_ h: HitRow) -> String {
        let d = h.detail
        let dir = d.hasPrefix("~/") ? NSHomeDirectory() + d.dropFirst(1) : d.hasPrefix("/") ? d : (state?.folder ?? "") + (d.isEmpty ? "" : "/" + d)
        return dir + "/" + h.title
    }

    private func draw_() {
        var items = rows.map { r in
            Item(id: r.path, title: r.name, icon: r.dir ? "folder" : Side.icon(r.name), depth: Int(r.depth), arrow: r.dir ? r.open : nil, strong: r.current, dim: r.hidden, dot: r.changed)
        }
        if let n = naming {
            // The new one stands where it will be, waiting for its name.
            let at = n.dir == state?.folder ? 0 : (rows.firstIndex { $0.path == n.dir } ?? -1) + 1
            let depth = n.dir == state?.folder ? 0 : Int(rows.first { $0.path == n.dir }?.depth ?? 0) + 1
            items.insert(Item(id: "new", title: "", icon: n.isFolder ? "folder" : "doc", depth: depth, arrow: n.isFolder ? false : nil), at: min(at, items.count))
        }
        tree.show(items)
        tree.picked = rows.first(where: \.picked)?.path ?? rows.first(where: \.current)?.path
    }

    static func icon(_ name: String) -> String {
        switch (name as NSString).pathExtension.lowercased() {
        case "png", "jpg", "jpeg", "gif", "svg", "webp", "icns", "heic", "tiff", "pdf": "photo"
        case "md", "txt", "rst", "adoc", "tex": "doc.text"
        case "json", "yaml", "yml", "toml", "ini", "plist", "conf", "lock", "env": "slider.horizontal.3"
        case "sh", "zsh", "bash", "fish", "command": "terminal"
        case "html", "xml", "vue", "svelte": "chevron.left.forwardslash.chevron.right"
        case "css", "scss", "less": "paintbrush"
        case "zip", "gz", "tar", "xz", "7z", "dmg": "archivebox"
        default: "doc"
        }
    }

    // MARK: doing

    private func pressed(_ i: Item, _ e: NSEvent?) {
        guard i.id != "new" else { return }
        if i.arrow != nil { App.shared.send("tree.toggle", i.id, in: id) } else { App.shared.send("tree.open", i.id, in: id) }
    }

    private func key(_ e: NSEvent) -> Bool {
        let now = tree.picked.flatMap { p in rows.first { $0.path == p } }
        func pick(_ i: Item?) { if let i { App.shared.send("tree.pick", i.id, in: id); tree.reveal(i.id) } }
        switch e.keyCode {
        case 125: pick(tree.near(1))
        case 126: pick(tree.near(-1))
        case 124: if let now, now.dir, !now.open { App.shared.send("tree.toggle", now.path, in: id) } else { pick(tree.near(1)) }
        case 123:
            if let now, now.dir, now.open { App.shared.send("tree.toggle", now.path, in: id) } else if let now, let up = rows.first(where: { $0.path == (now.path as NSString).deletingLastPathComponent }) { pick(tree.items.first { $0.id == up.path }) }
        case 36, 76: if let now { if now.dir { App.shared.send("tree.toggle", now.path, in: id) } else { App.shared.send("tree.open", now.path, in: id); App.shared.window(id)?.focusEditor() } }
        case 53: App.shared.window(id)?.focusEditor()
        case 120: if let now { tree.rename(now.path) }
        case 51 where e.modifierFlags.contains(.command): if let now { trash(now.path) }
        default:
            // Letters look for a name.
            guard let c = e.characters, !c.isEmpty, e.modifierFlags.isDisjoint(with: [.command, .control]), c.unicodeScalars.allSatisfy({ $0.properties.isAlphabetic || $0.properties.numericType != nil }) else { return false }
            typed = Date().timeIntervalSince(typedAt) < 0.8 ? typed + c : c
            typedAt = Date()
            pick(tree.items.first { $0.title.localizedLowercase.hasPrefix(typed.localizedLowercase) })
        }
        return true
    }
    private var typed = "", typedAt = Date.distantPast

    private func trash(_ path: String) { App.shared.send("tree.trash", path, in: id) }

    func new(folder: Bool, in dir: String? = nil) {
        guard let s = state, !s.folder.isEmpty else { return }
        let near = tree.picked.flatMap { p in rows.first { $0.path == p } }
        let to = dir ?? near.map { $0.dir ? $0.path : ($0.path as NSString).deletingLastPathComponent } ?? s.folder
        if let r = rows.first(where: { $0.path == to }), !r.open { App.shared.send("tree.toggle", to, in: id) }
        naming = (to, folder)
        draw_()
        tree.rename("new")
    }

    private func named(_ i: Item, _ name: String) {
        if i.id == "new" {
            guard let n = naming else { return }
            naming = nil
            draw_()
            if !name.isEmpty { App.shared.send(n.isFolder ? "tree.new-folder" : "tree.new-file", n.dir + "\n" + name, in: id) }
        } else if !name.isEmpty, name != i.title {
            App.shared.send("tree.rename", i.id + "\n" + name, in: id)
        }
    }

    private func titleMenu() {
        let m = NSMenu(), s = state?.folder ?? ""
        add(m, s, dir: true)
        m.addItem(.separator())
        let h = Menus.shared.item(L("Hidden Files"), "tree.hidden", "", window: id)
        m.addItem(h)
        m.addItem(Menus.shared.item(L("Open Folder…"), "file.open-folder", "", window: id))
        m.addItem(Menus.shared.item(L("Close Folder"), "tree.close", "", window: id))
        m.popUp(positioning: nil, at: NSPoint(x: 0, y: title.bounds.height + 2), in: title)
    }

    private func menu(_ i: Item?) -> NSMenu? {
        guard let s = state, !s.folder.isEmpty else { return nil }
        let m = NSMenu()
        guard let i, i.id != "new" else { add(m, s.folder, dir: true); return m }
        App.shared.send("tree.pick", i.id, in: id)
        if i.arrow == nil {
            m.addItem(Menus.shared.item(L("Open"), "tree.open", i.id, window: id))
            m.addItem(Menus.shared.item(L("Open in New Window")) { App.shared.openInNewWindow(i.id) })
            m.addItem(.separator())
        }
        add(m, i.arrow != nil ? i.id : (i.id as NSString).deletingLastPathComponent, dir: false, item: i.id)
        m.addItem(.separator())
        m.addItem(Menus.shared.item(L("Rename")) { [weak self] in self?.tree.rename(i.id) })
        m.addItem(Menus.shared.item(L("Duplicate"), "tree.duplicate", i.id, window: id))
        m.addItem(Menus.shared.item(L("Move to Trash")) { [weak self] in self?.trash(i.id) })
        return m
    }

    private func add(_ m: NSMenu, _ dir: String, dir _: Bool, item: String? = nil) {
        m.addItem(Menus.shared.item(L("New File")) { [weak self] in self?.new(folder: false, in: dir) })
        m.addItem(Menus.shared.item(L("New Folder")) { [weak self] in self?.new(folder: true, in: dir) })
        m.addItem(.separator())
        let p = item ?? dir
        m.addItem(Menus.shared.item(L("Show in Finder")) { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: p)]) })
        m.addItem(Menus.shared.item(L("Copy Path")) { App.shared.copy(p) })
    }

    private func askSoon() {
        asking?.invalidate()
        asking = Timer.scheduledTimer(withTimeInterval: 0.15, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.ask() } }
    }
    private func ask() {
        asking?.invalidate()
        App.shared.send("find.folder-query", json(["text": query.text, "regex": folder.regex, "case": folder.case, "word": folder.word]), in: id)
    }

    func focusFind() {
        if let f = state.map({ _ in App.shared.core.folderFind(window: id) }), !query.isEdited { query.text = f.text }
        query.focus()
        if !query.text.isEmpty { ask() }
    }
    func focusTree() { window?.makeFirstResponder(tree.table) }

    override func draggingEntered(_ s: any NSDraggingInfo) -> NSDragOperation { .copy }
    override func performDragOperation(_ s: any NSDraggingInfo) -> Bool {
        let urls = s.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL] ?? []
        App.shared.open(urls, in: id)
        return !urls.isEmpty
    }

    // MARK: places

    override func layout() {
        super.layout()
        let w = bounds.width, top = Island.Window.bar, foot_ = Island.Row.foot
        foot.frame = CGRect(x: 0, y: bounds.height - foot_, width: w, height: foot_)
        gear.frame.origin = CGPoint(x: 0, y: 4)
        plus.frame.origin = CGPoint(x: Island.Button.step, y: 4)
        showFind.frame.origin = CGPoint(x: w - Island.Button.width, y: 4)
        showFiles.frame.origin = CGPoint(x: w - Island.Button.width - Island.Button.step, y: 4)
        let body = CGRect(x: 0, y: top, width: w, height: max(bounds.height - top - foot_, 0))
        files.frame = body
        finding.frame = body
        title.frame = CGRect(x: 0, y: 0, width: w, height: Island.Row.height)
        tree.frame = CGRect(x: 0, y: Island.Row.height + 2, width: w, height: max(body.height - Island.Row.height - 2, 0))
        let e = empty.sizeThatFits(NSSize(width: w - 20, height: 100))
        empty.frame = CGRect(x: 8, y: 4, width: w - 16, height: e.height)
        choose.frame.origin = CGPoint(x: 2, y: e.height + 8)
        let h = Island.Button.height
        query.frame = CGRect(x: 0, y: 2, width: w, height: h)
        with.frame = CGRect(x: 0, y: 32, width: w, height: h)
        var x: CGFloat = 0
        for t in toggles { t.frame.origin = CGPoint(x: x, y: 62); x += Island.Button.step }
        all.frame.origin = CGPoint(x: w - all.frame.width, y: 62)
        count.frame = CGRect(x: 10, y: 94, width: w - 20, height: 16)
        results.frame = CGRect(x: 0, y: 114, width: w, height: max(body.height - 114, 0))
    }
}
