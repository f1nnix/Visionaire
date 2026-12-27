import AppKit

// What Visionaire.sdef names. AppKit calls all of it on the main thread.

private func main<T: Sendable>(_ f: @MainActor () -> T) -> T { MainActor.assumeIsolated(f) }

@objc(VisionaireDocument) final class ScriptDocument: NSObject, @unchecked Sendable {
    let window: UInt32, tab: UInt32
    init(window: UInt32, tab: UInt32) { (self.window, self.tab) = (window, tab) }

    @MainActor static var all: [ScriptDocument] {
        let front = App.shared.front?.id
        let ids = App.shared.core.windows()
        return (ids.filter { $0 == front } + ids.filter { $0 != front }).flatMap { w -> [ScriptDocument] in
            guard let s = App.shared.core.window(id: w) else { return [] }
            return (s.tabs.filter { $0.id == s.tab } + s.tabs.filter { $0.id != s.tab }).map { ScriptDocument(window: w, tab: $0.id) }
        }
    }

    override var objectSpecifier: NSScriptObjectSpecifier? {
        guard let app = NSScriptClassDescription(for: NSApplication.self) else { return nil }
        return NSUniqueIDSpecifier(containerClassDescription: app, containerSpecifier: nil, key: "scriptDocuments", uniqueID: NSNumber(value: tab))
    }

    private var state: DocumentState? { main { App.shared.core.document(window: window, tab: tab) } }
    /// Commands are for the tab in front.
    @MainActor func comeForward() { if App.shared.core.window(id: window)?.tab != tab { App.shared.send("tab.pick", "\(tab)", in: window) } }
    func send(_ id: String, _ arg: String = "") { main { comeForward(); App.shared.send(id, arg, in: window) } }
    private func view<T: Sendable>(_ f: @MainActor (UInt32) -> T) -> T? { main { comeForward(); return App.shared.core.window(id: window).map { f($0.active) } } }

    @objc var uniqueID: Int { Int(tab) }
    @objc var name: String { state?.name ?? "" }
    @objc var path: String { state?.path ?? "" }
    @objc var modified: Bool { state?.changed ?? false }
    @objc var textEncoding: String { state?.encoding ?? "" }
    @objc var contents: String {
        get { main { App.shared.core.documentText(window: window, tab: tab) } }
        set { send("doc.text", newValue) }
    }
    @objc var selectedText: String {
        get { view { App.shared.core.selected(view: $0) } ?? "" }
        set { _ = view { App.shared.run(App.shared.core.paste(view: $0, text: newValue, exactly: true)) } }
    }
    @objc var selectedRange: [Int] {
        get { view { let s = App.shared.core.selection(view: $0); return [Int(s.start), Int(s.len)] } ?? [] }
        set {
            guard newValue.count == 2, newValue[0] >= 0, newValue[1] >= 0 else { return fail("Two numbers are needed: where it begins and how long it is") }
            _ = view { App.shared.run(App.shared.core.select(view: $0, at: Span(start: UInt64(newValue[0]), len: UInt64(newValue[1])))) }
        }
    }
    @objc var syntax: String {
        get { state?.syntax ?? "" }
        set {
            guard main({ App.shared.core.languages().contains { $0.name == newValue } }) else { return fail("There is no syntax “\(newValue)”") }
            send("doc.syntax", newValue)
        }
    }
    @objc var lineEnding: String { get { state?.eol ?? "" } set { send("doc.eol", newValue) } }
    @objc var tabWidth: Int { get { Int(state?.tab ?? 4) } set { send("doc.tab", "\(newValue)") } }
    @objc var spaces: Bool { get { state?.spaces ?? true } set { if newValue != spaces { send("doc.spaces") } } }
    @objc var wraps: Bool { get { state?.wrap ?? true } set { if newValue != wraps { send("doc.wrap") } } }

    @objc func saveByScript(_ c: NSScriptCommand) { send("file.save") }
    @objc func closeByScript(_ c: NSScriptCommand) { send("file.close") }

    private func fail(_ s: String) {
        NSScriptCommand.current()?.scriptErrorNumber = errOSACantAssign
        NSScriptCommand.current()?.scriptErrorString = s
    }
}

extension App {
    func application(_ s: NSApplication, delegateHandlesKey key: String) -> Bool { key == "scriptDocuments" || key == "version" }
    @objc var version: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "" }
    @objc var scriptDocuments: [ScriptDocument] { ScriptDocument.all }
    @objc func valueInScriptDocuments(withUniqueID id: NSNumber) -> ScriptDocument? { ScriptDocument.all.first { $0.uniqueID == id.intValue } }
}

/// One document, a list of them, or the one in front.
private func documents(_ of: Any?) -> [ScriptDocument] {
    let v = (of as? NSScriptObjectSpecifier)?.objectsByEvaluatingSpecifier ?? of
    return (v as? [ScriptDocument]) ?? (v as? ScriptDocument).map { [$0] } ?? []
}

@objc(VisionaireMake) final class ScriptMake: NSCreateCommand {
    override func performDefaultImplementation() -> Any? {
        main { App.shared.send("file.new", "", in: App.shared.front?.id ?? 0) }
        guard let d = main({ ScriptDocument.all.first }) else { return nil }
        for (k, v) in resolvedKeyDictionary { d.setValue(v, forKey: k) }
        return d.objectSpecifier
    }
}
@objc(VisionaireRun) final class ScriptRun: NSScriptCommand {
    override func performDefaultImplementation() -> Any? {
        guard let id = directParameter as? String else { return nil }
        guard let d = documents(evaluatedArguments?["Document"]).first ?? main({ ScriptDocument.all.first }) else { return nil }
        // Only what the menus have.
        guard main({ App.shared.core.menus().contains { $0.id == id } }) else {
            (scriptErrorNumber, scriptErrorString) = (errAEEventNotHandled, "There is no command “\(id)”")
            return nil
        }
        d.send(id, evaluatedArguments?["Argument"] as? String ?? "")
        return nil
    }
}
