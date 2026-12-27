import AppKit
import Islands

/// The settings the shell itself needs. The core keeps them all.
struct Prefs: Decodable, Equatable {
    var theme = "facets", look = "system", motion = "always"
    var monoFont = "", monoSize: CGFloat = 13, font = "", fontSize: CGFloat = 14, lineHeight: CGFloat = 1.4
    var ligatures = false, antialias = true
    var lineNumbers = true, folding = true, invisibles = false
    var invSpace = true, invTab = true, invEol = true, invOther = true
    var pageGuide = false, pageColumn = 80, currentLine = true, overscroll = true, statusBar = true
    var links = true, completeMin = 3
    var printSize: CGFloat = 10, printNumbers = false, printHeader = "name", printFooter = "page", printColor = true
    var countUnit: UInt32 = 0, countBreaks = true, countSpaces = true
    var findHistory: [String] = [], replaceHistory: [String] = []
}

/// The colours of one look, ready for layers.
struct Paint {
    var background, host, floating, text, dim, faint, accent, line, fill, row, rowHover, selection, highlight, error: CGColor
    /// By the core's kind of a piece of text.
    var kinds: [CGColor]
    var now, chosen, chosenAway: CGColor
    var dark: Bool

    @MainActor init(_ theme: Island.Theme, dark: Bool) {
        let c = theme.colors(dark: dark)
        self.dark = dark
        background = c.background.native.cgColor
        host = c.host.native.cgColor
        floating = c.floating.native.cgColor
        text = c.text.native.cgColor
        dim = c.dim.native.cgColor
        faint = c.faint.native.cgColor
        accent = c.accent.native.cgColor
        line = c.line.native.cgColor
        fill = c.fill.native.cgColor
        row = c.row.native.cgColor
        rowHover = c.rowHover.native.cgColor
        selection = c.selection.native.cgColor
        highlight = c.highlight.native.cgColor
        error = c.error.native.cgColor
        let code = Code(dark: dark)
        // Comments are read here all day, so they are stronger than Islands' `faint`.
        let comment = c.faint.mixed(with: c.dim, 0.65).native.cgColor
        // The order of `Kind` in core/visionaire-text/src/lex.rs.
        kinds = [text, comment, code.string, code.number, code.keyword, code.type, code.function, code.property, code.number, code.property, code.type, dim, text, text, text, code.string, code.function, code.keyword, code.string, error, faint, error]
        now = NSColor.systemOrange.withAlphaComponent(0.55).cgColor
        var (a, b) = (NSColor.black.cgColor, NSColor.black.cgColor)
        (NSAppearance(named: dark ? .darkAqua : .aqua) ?? NSAppearance.currentDrawing()).performAsCurrentDrawingAppearance {
            a = NSColor.selectedTextBackgroundColor.cgColor
            b = NSColor.unemphasizedSelectedTextBackgroundColor.cgColor
        }
        (chosen, chosenAway) = (a, b)
    }

    /// Colours of code, the same in every theme: Islands has them for blocks of code.
    private struct Code {
        let keyword, string, number, type, function, property: CGColor

        init(dark: Bool) {
            func c(_ light: String, _ night: String) -> CGColor { Island.Ink(dark ? night : light)!.native.cgColor }
            keyword = c("#A3358F", "#D98AC9")
            string = c("#3D7A2A", "#9CC58B")
            number = c("#A05A12", "#D9A772")
            type = c("#1D7F7A", "#7CC4C0")
            function = c("#2A66AE", "#7FB2E5")
            property = c("#7A6413", "#C3B07A")
        }
    }
}

/// How everything looks now. Whoever draws asks `Look.now`.
@MainActor final class Look {
    static let now = Look()
    static let changed = Notification.Name("VisionaireLook")

    private(set) var prefs = Prefs()
    private(set) var theme = Island.Theme.facets
    private(set) var paint = Paint(.facets, dark: false)
    private(set) var words: [String: String] = [:]
    private var stamp: UInt64 = 0
    private var watching: NSKeyValueObservation?

    func start(_ core: Core) {
        words = core.words()
        read(core)
        repaint()
        watching = NSApp.observe(\.effectiveAppearance) { _, _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { Look.now.repaint() } }
        }
    }

    /// Takes the settings in when they changed.
    func read(_ core: Core) {
        let new = core.settingsStamp()
        guard new != stamp else { return }
        stamp = new
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard let p = try? decoder.decode(Prefs.self, from: Data(core.settings().utf8)), p != prefs else { return }
        prefs = p
        theme = Island.Theme.all.first { $0.id == p.theme } ?? .facets
        let look: NSAppearance? = switch p.look {
        case "light": NSAppearance(named: .aqua)
        case "dark": NSAppearance(named: .darkAqua)
        default: nil
        }
        if NSApp.appearance?.name != look?.name { NSApp.appearance = look }
        repaint()
    }

    private func repaint() {
        paint = Paint(theme, dark: NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua)
        NotificationCenter.default.post(name: Look.changed, object: nil)
    }

    func word(_ s: String) -> String {
        if let w = words[s] { return w }
        // Tests look for these.
        if !words.isEmpty, App.shared.pretendsKeys, s.contains(where: \.isASCII), s.contains(where: \.isLetter) { FileHandle.standardError.write(Data("NO WORD: \(s)\n".utf8)) }
        return s
    }

    /// Places change at once, or with a spring.
    var moves: Bool {
        switch prefs.motion {
        case "off": false
        case "system": !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        default: true
        }
    }
    var fades: Bool { prefs.motion != "off" }

    func color(_ key: KeyPath<Island.Colors, Island.Ink>) -> NSColor { theme.native(key) }
}

/// A word of the interface in the language of the system.
@MainActor func L(_ s: String, _ with: String...) -> String {
    var out = Look.now.word(s)
    for w in with {
        if let r = out.range(of: "{}") { out.replaceSubrange(r, with: w) }
    }
    return out
}

@MainActor enum Motion {
    /// Things go to their new places. Sizes change once and only the picture
    /// moves: AppKit's own springs lay everything out again for each frame, and
    /// a text would be broken into lines a dozen times.
    static func move(_ body: () -> Void, done: (@MainActor () -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = Look.now.moves ? Island.Motion.move * 1.4 : 0
            c.timingFunction = spring
            c.allowsImplicitAnimation = Look.now.moves
            body()
        } completionHandler: {
            MainActor.assumeIsolated { done?() }
        }
    }
    /// The way a spring without a bounce goes.
    private static let spring = CAMediaTimingFunction(controlPoints: 0.2, 0.85, 0.25, 1)

    /// What is new stands in its place from the start.
    static func still(_ body: () -> Void) {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = 0
            c.allowsImplicitAnimation = false
            body()
        }
    }

    static func fade(_ seconds: Double = Island.Motion.fade, _ body: () -> Void, done: (@MainActor () -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = Look.now.fades ? seconds : 0
            c.timingFunction = CAMediaTimingFunction(name: .easeOut)
            c.allowsImplicitAnimation = true
            body()
        } completionHandler: {
            MainActor.assumeIsolated { done?() }
        }
    }

    static let curve = CAMediaTimingFunction(controlPoints: Float(Island.Motion.curve[0]), Float(Island.Motion.curve[1]), Float(Island.Motion.curve[2]), Float(Island.Motion.curve[3]))

    /// Adds the way from an old place to one already taken; several add up.
    static func slide(_ l: CALayer, _ key: String, from delta: CGFloat, spring: Bool, _ seconds: Double) {
        guard delta != 0, Look.now.moves else { return }
        let a: CABasicAnimation
        if spring {
            let s = CASpringAnimation(perceptualDuration: seconds, bounce: 0)
            s.duration = s.settlingDuration
            a = s
        } else {
            a = CABasicAnimation()
            a.duration = seconds
            a.timingFunction = curve
        }
        a.keyPath = key
        a.fromValue = delta
        a.toValue = 0
        a.isAdditive = true
        l.add(a, forKey: nil)
    }

    static func appear(_ l: CALayer, _ seconds: Double = Island.Motion.fade) {
        guard Look.now.fades else { return }
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = 0
        a.duration = seconds
        a.timingFunction = CAMediaTimingFunction(name: .easeOut)
        l.add(a, forKey: "appear")
    }

    /// One look of a layer for another.
    static func cross(_ l: CALayer?, _ seconds: Double = Island.Motion.fade) {
        guard Look.now.fades, let l else { return }
        let a = CATransition()
        a.type = .fade
        a.duration = seconds
        l.add(a, forKey: "cross")
    }
}

/// A layer that changes at once unless it is told how.
class Quiet: CALayer {
    override init() { super.init() }
    override init(layer: Any) { super.init(layer: layer) }
    required init?(coder: NSCoder) { fatalError() }
    override func action(forKey event: String) -> (any CAAction)? { nil }
}
