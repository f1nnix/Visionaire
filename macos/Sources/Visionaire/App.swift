import AppKit
import Islands

/// The core calls from its threads; the answer waits for the main one.
final class Bridge: Shell, @unchecked Sendable {
    private let lock = NSLock()
    private var called = false

    func wake() {
        lock.lock()
        let first = !called
        called = true
        lock.unlock()
        guard first else { return }
        DispatchQueue.main.async {
            self.lock.withLock { self.called = false }
            MainActor.assumeIsolated { App.shared.pump() }
        }
    }
    func widths(font: String, mono: Bool, size: Float, page: UInt32) -> [Float] { Fonts.widths(Fonts.Key(name: font, mono: mono, size: CGFloat(size)), page: page) }
    func shape(font: String, mono: Bool, size: Float, text: String) -> [Float] { Fonts.shape(Fonts.Key(name: font, mono: mono, size: CGFloat(size)), text) }
}

@MainActor final class App: NSObject, NSApplicationDelegate {
    static let shared = App()
    /// Commands that need no window.
    static let alone: Set<String> = ["file.new", "file.new-window", "file.open", "file.open-folder", "file.reopen", "file.open-path", "shell.settings", "shell.console", "app.quit", "recent.clear", "shell.scripts-folder", "scripts.read"]

    let env = ProcessInfo.processInfo.environment
    private(set) var core: Core! // made before anything is shown
    private(set) var windows: [UInt32: WindowController] = [:]
    private var menuStamp: UInt64 = 0
    private var waiting: [URL] = []
    private var started = false, leaving = false, idling = false
    /// Tests draw as if their window had the keyboard, and leave it to the person.
    var pretendsKeys = false
    /// What is copied; tests leave the person's own alone.
    lazy var board: NSPasteboard = env["VISIONAIRE_REPORT"] == nil ? .general : .withUniqueName()
    /// Where the shell keeps its few own numbers.
    lazy var keeps: UserDefaults? = env["VISIONAIRE_SUPPORT"] == nil ? .standard : nil
    private var depth = 0, dirty = false, shows: [(UInt32, UInt32)] = []
    let dialogs = Dialogs()

    var support: String {
        if let s = env["VISIONAIRE_SUPPORT"] { return s }
        return FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Visionaire").path
    }

    var front: WindowController? {
        if let k = NSApp.keyWindow as? EditorWindow, let w = windows[k.id] { return w }
        // Not asked from the system: it would have to wait for the window server.
        return windows[ahead] ?? NSApp.orderedWindows.lazy.compactMap { ($0 as? EditorWindow).flatMap { self.windows[$0.id] } }.first ?? windows.values.first
    }
    /// The editor that had the keys last.
    var ahead: UInt32 = 0
    func window(_ id: UInt32) -> WindowController? { windows[id] }

    // MARK: beginning and end

    func applicationWillFinishLaunching(_ n: Notification) {
        UserDefaults.standard.register(defaults: ["NSAutomaticWindowAnimationsEnabled": true, "ApplePressAndHoldEnabled": false])
        // Otherwise AppKit goes on after one, and what falls then is something else.
        if env["VISIONAIRE_REPORT"] != nil { UserDefaults.standard.register(defaults: ["NSApplicationCrashOnExceptions": true]) }
        core = Core(support: support, shell: Bridge())
        NSWindow.allowsAutomaticWindowTabbing = false
    }

    func applicationDidFinishLaunching(_ n: Notification) {
        started = true
        let args = CommandLine.arguments.dropFirst().filter { !$0.hasPrefix("-") && FileManager.default.fileExists(atPath: $0) }
        let paths = waiting.filter(\.isFileURL).map(\.path) + args
        var dir: ObjCBool = false
        let folders = paths.filter { FileManager.default.fileExists(atPath: $0, isDirectory: &dir) && dir.boolValue }
        let acts = core.start(files: paths.filter { !folders.contains($0) }, folders: folders, languages: env["VISIONAIRE_LANGUAGE"].map { [$0] } ?? Locale.preferredLanguages)
        Look.now.start(core)
        Menus.shared.build()
        menuStamp = core.settingsStamp()
        run(acts)
        for u in waiting where !u.isFileURL { link(u) }
        waiting = []
        NSApp.servicesProvider = self
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { e in
            nonisolated(unsafe) let e = e
            return MainActor.assumeIsolated { (e.window as? EditorWindow).flatMap { self.windows[$0.id] }?.clicked(e) == true } ? nil : e
        }
        if env["VISIONAIRE_REPORT"] != nil { SelfTest.begin() } else { NSApp.activate() }
    }

    func applicationShouldTerminate(_ s: NSApplication) -> NSApplication.TerminateReply {
        if leaving { return .terminateNow }
        send("app.quit", "", in: 0)
        return leaving ? .terminateNow : .terminateCancel
    }
    func applicationWillTerminate(_ n: Notification) { core.flush() }
    func applicationSupportsSecureRestorableState(_ a: NSApplication) -> Bool { true }
    func applicationShouldTerminateAfterLastWindowClosed(_ a: NSApplication) -> Bool { false }

    func applicationShouldHandleReopen(_ a: NSApplication, hasVisibleWindows seen: Bool) -> Bool {
        if windows.isEmpty { send("file.new-window", "", in: 0) }
        return true
    }

    func application(_ a: NSApplication, open urls: [URL]) {
        guard started else { waiting += urls; return }
        let files = urls.filter(\.isFileURL)
        if !files.isEmpty { open(files, in: front?.id ?? 0) }
        for u in urls where !u.isFileURL { link(u) }
    }

    /// `visionaire://open?path=…&line=…&column=…`, from the command line tool.
    private func link(_ u: URL) {
        guard u.scheme == "visionaire", let q = URLComponents(url: u, resolvingAgainstBaseURL: false)?.queryItems else { return }
        func v(_ n: String) -> String? { q.first { $0.name == n }?.value }
        guard let p = v("path"), p.hasPrefix("/") else { return }
        // One that is open already is shown where it is.
        let known = ScriptDocument.all.contains { $0.path == p }
        if v("new") == "1", !known { send("file.new-window", "", in: 0) }
        run(core.open(window: front?.id ?? 0, paths: [p], line: UInt32(v("line") ?? "") ?? 0, column: UInt32(v("column") ?? "") ?? 1))
        if !pretendsKeys { NSApp.activate() }
    }

    func applicationDockMenu(_ s: NSApplication) -> NSMenu? {
        let m = NSMenu()
        m.addItem(Menus.shared.item(L("New Window"), "file.new-window", ""))
        return m
    }

    /// From the menu Services of other programs.
    @objc func openSelection(_ p: NSPasteboard, userData: String, error: AutoreleasingUnsafeMutablePointer<NSString>) {
        guard let s = p.string(forType: .string) else { return }
        send("file.new", "", in: front?.id ?? 0)
        if let v = front?.state.active { run(core.paste(view: v, text: s, exactly: false)) }
        if !pretendsKeys { NSApp.activate() }
    }

    // MARK: to and from the core

    func send(_ id: String, _ arg: String = "", in window: UInt32) { run(core.command(window: window, id: id, arg: arg)) }
    func pump() { run(core.pump()) }

    /// Does what the core asks for. What it asks for meanwhile is drawn once.
    func run(_ acts: [Act]) {
        depth += 1
        for a in acts {
            switch a.op {
            case nil: dirty = true
            case .show(let view, let how): shows.append((view, how)); dirty = true
            case .some(let op): perform(op, a.id)
            }
        }
        depth -= 1
        guard depth == 0, dirty || !shows.isEmpty else { return }
        dirty = false
        refresh()
        let all = shows
        shows = []
        for (view, how) in all { for (_, w) in windows { w.panes[view]?.show(how) } }
    }

    private func refresh() {
        Look.now.read(core)
        if core.settingsStamp() != menuStamp {
            menuStamp = core.settingsStamp()
            Menus.shared.build()
        }
        for (id, w) in windows { if let s = core.window(id: id) { w.update(s) } }
        dialogs.refresh()
    }

    /// Colours far from what is seen are found out while nothing else happens.
    func goOnIdle() {
        guard !idling else { return }
        idling = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.005) {
            MainActor.assumeIsolated {
                self.idling = false
                self.run(self.core.idle())
            }
        }
    }

    private func answer(_ id: UInt64?, _ a: Answer) { if let id { run(core.answer(id: id, answer: a)) } }

    private func perform(_ op: ShellOp, _ id: UInt64?) {
        switch op {
        case .newWindow(let w, let frame):
            guard windows[w] == nil, let s = core.window(id: w) else { return }
            let c = WindowController(s, frame: frame)
            windows[w] = c
            ahead = w
            if pretendsKeys || env["VISIONAIRE_REPORT"] != nil { c.window.orderBack(nil) } else { c.window.makeKeyAndOrderFront(nil) }
        case .focusWindow(let w):
            ahead = w
            guard let c = windows[w], !pretendsKeys else { return }
            c.window.makeKeyAndOrderFront(nil)
        case .closeWindow(let w):
            windows[w]?.close()
            windows[w] = nil
        case .toast(let w, let text): if let c = windows[w] ?? front { c.toast.say(text, in: c.root) }
        case .beep: if !pretendsKeys { NSSound.beep() }
        case .copy(let text): copy(text)
        case .reveal(let p): NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: p)])
        case .openUrl(let u): if let u = URL(string: u) { openLink(u) }
        case .trash(let p) where env["VISIONAIRE_REPORT"] != nil:
            // Tests have a trash of their own.
            let to = support + "/Trash"
            try? FileManager.default.createDirectory(atPath: to, withIntermediateDirectories: true)
            try? FileManager.default.moveItem(atPath: p, toPath: to + "/" + (p as NSString).lastPathComponent)
        case .trash(let p):
            NSWorkspace.shared.recycle([URL(fileURLWithPath: p)]) { @Sendable _, e in
                let text = e?.localizedDescription
                DispatchQueue.main.async { MainActor.assumeIsolated { if let text, let c = App.shared.front { c.toast.say(text, in: c.root) } } }
            }
        case .show, .quit:
            if case .quit = op {
                leaving = true
                if NSApp.isRunning { DispatchQueue.main.async { MainActor.assumeIsolated { NSApp.terminate(nil) } } }
            }
        case .ask(let w, let title, let text, let buttons, let danger): dialogs.ask(windows[w]?.window, title, text, buttons, danger) { self.answer(id, .button($0)) }
        case .openPanel(let w, let folders, let dir, let title, let kinds): dialogs.open(windows[w]?.window, folders, dir, title, kinds) { self.answer(id, $0.isEmpty ? .none : .paths($0)) }
        case .savePanel(let w, let name, let dir): dialogs.save(windows[w]?.window, name, dir) { self.answer(id, $0.map { .paths([$0]) } ?? .none) }
        case .perform(let w, let what, let arg): extra(windows[w] ?? front, what, arg)
        }
    }

    func copy(_ s: String) {
        let p = App.shared.board
        p.clearContents()
        p.setString(s, forType: .string)
    }

    func openLink(_ u: URL) {
        guard ["http", "https", "ftp", "ssh", "file"].contains(u.scheme ?? "") else { return }
        if u.isFileURL { NSWorkspace.shared.activateFileViewerSelecting([u]) } else { NSWorkspace.shared.open(u) }
    }

    func open(_ urls: [URL], in window: UInt32) {
        let p = urls.filter(\.isFileURL).map(\.path)
        guard !p.isEmpty else { return }
        run(core.open(window: window, paths: p, line: 0, column: 0))
    }

    func openInNewWindow(_ path: String) {
        send("file.new-window", "", in: 0)
        let new = core.windows().max() ?? 0
        run(core.open(window: new, paths: [path], line: 0, column: 0))
    }

    // MARK: what only a shell can do

    private func extra(_ w: WindowController?, _ what: String, _ arg: String) {
        let pane = w?.pane, view = pane?.id ?? 0
        switch what {
        case "focus": w?.focus(arg)
        case "wrapped": if let w { w.toast.say(L(arg == "up" ? "On from the end" : "On from the beginning"), in: w.root) }
        case "paste": pane?.space.pasteNow(exactly: false)
        case "paste-exactly": pane?.space.pasteNow(exactly: true)
        case "copy-style": copyStyled(view)
        case "complete":
            let r = core.selection(view: view)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) {
                MainActor.assumeIsolated {
                    // Only if nothing was typed since.
                    if self.core.selection(view: view) == r, let w, w.state.palette.isEmpty { self.send("edit.complete", "auto", in: w.id) }
                }
            }
        case "settings": dialogs.settings(w?.window)
        case "share": if let p = w?.state.path, !p.isEmpty, let v = pane { NSSharingServicePicker(items: [URL(fileURLWithPath: p)]).show(relativeTo: v.bounds, of: v, preferredEdge: .minY) }
        case "share-text": if let v = pane { NSSharingServicePicker(items: [core.selected(view: view)]).show(relativeTo: v.space.visibleRect, of: v.space, preferredEdge: .minY) }
        case "print": if let w { Printing.run(w) }
        case "color": dialogs.color(w, arg)
        case "sort": if let w { dialogs.sort(w) }
        case "multi": if let w { dialogs.multi(w) }
        case "character": if let w { dialogs.character(w) }
        case "count": if let w { dialogs.count(w) }
        case "console": dialogs.console(show: arg == "show" ? true : nil)
        case "scripts-folder":
            let u = URL(fileURLWithPath: support).appendingPathComponent("Scripts")
            try? FileManager.default.createDirectory(at: u, withIntermediateDirectories: true)
            NSWorkspace.shared.open(u)
        case "fullscreen": w?.window.toggleFullScreen(nil)
        case "on-top": if let x = w?.window { x.level = x.level == .floating ? .normal : .floating }
        case "spelling-panel":
            NSSpellChecker.shared.spellingPanel.makeKeyAndOrderFront(nil)
            nextWrong(w)
        case "spelling-next": nextWrong(w)
        case "speak":
            let s = core.selected(view: view)
            speech.stopSpeaking(at: .immediate)
            speech.speak(.init(string: s.isEmpty ? core.text(view: view, at: Span(start: 0, len: 1_000_000)) : s))
        case "speak-stop": speech.stopSpeaking(at: .immediate)
        default: NSSound.beep()
        }
    }
    private lazy var speech = Speech()

    /// Goes to the next word that isn't known.
    private func nextWrong(_ w: WindowController?) {
        guard let w, let p = w.pane else { return }
        let n = core.length(view: p.id)
        guard n < 5_000_000 else { return }
        let s = core.selection(view: p.id), text = core.text(view: p.id, at: Span(start: 0, len: n))
        let r = NSSpellChecker.shared.checkSpelling(of: text, startingAt: Int(s.start + s.len), language: nil, wrap: true, inSpellDocumentWithTag: p.speller.tag, wordCount: nil)
        guard r.length > 0 else { return w.toast.say(L("No spelling mistakes"), in: w.root) }
        run(core.select(view: p.id, at: Span(r)))
        NSSpellChecker.shared.updateSpellingPanel(withMisspelledWord: (text as NSString).substring(with: r))
    }

    private func copyStyled(_ view: UInt32) {
        guard let face = windows.values.compactMap({ $0.panes[view] }).first?.face else { return }
        let light = Paint(Look.now.theme, dark: false)
        let out = NSMutableAttributedString()
        for p in core.selectedPieces(view: view) {
            let c = Int(p.kind) < light.kinds.count ? light.kinds[Int(p.kind)] : light.text
            out.append(NSAttributedString(string: p.text, attributes: [.font: face.font(Int(p.kind)) as Any, .foregroundColor: NSColor(cgColor: c) ?? .black]))
        }
        guard out.length > 0 else { return NSSound.beep() }
        let p = App.shared.board
        p.clearContents()
        p.writeObjects([out])
    }

    func about() {
        if !pretendsKeys { NSApp.activate() }
        NSApp.orderFrontStandardAboutPanel(options: [.credits: NSAttributedString(string: "")])
    }
}

/// The spelling panel changes the word that is chosen.
extension EditorSpace: @preconcurrency NSChangeSpelling, @preconcurrency NSIgnoreMisspelledWords {
    func changeSpelling(_ sender: Any?) {
        guard let c = sender as? NSControl else { return }
        App.shared.run(App.shared.core.insert(view: id, text: c.selectedCell()?.stringValue ?? ""))
    }
    func ignoreSpelling(_ sender: Any?) {
        guard let c = sender as? NSControl else { return }
        NSSpellChecker.shared.ignoreWord(c.stringValue, inSpellDocumentWithTag: pane?.speller.tag ?? 0)
        pane?.speller.forget()
    }
    @objc func checkSpelling(_ sender: Any?) { App.shared.send("shell.spelling-next", "", in: (window as? EditorWindow)?.id ?? 0) }
}
