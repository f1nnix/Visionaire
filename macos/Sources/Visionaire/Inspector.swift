import AppKit
import Islands

/// The panel on the right: facts, the outline, warnings.
final class Inspector: Area {
    private let id: UInt32
    private var pages: [(String, BarButton)] = []
    private let info = InfoView(), outline = List(), warnings = List()
    private let empty = Label(.small, \.dim), grip = Grip()
    private let edge = Area { $0.line }
    private var stamps: (UInt64, UInt64) = (0, 0)
    private var page = ""

    init(_ id: UInt32) {
        self.id = id
        super.init()
        pages = [("info", "info.circle", "Document Info"), ("outline", "list.bullet.indent", "Outline"), ("warnings", "exclamationmark.triangle", "Warnings")].map { p in
            (p.0, BarButton(p.1, L(p.2)) { App.shared.send("view.inspector-\(p.0)", "", in: id) })
        }
        addSubview(grip)
        for (_, b) in pages { addSubview(b) }
        for v in [info, outline, warnings, empty, edge] as [NSView] { addSubview(v) }
        outline.inset = Island.Row.inset
        warnings.inset = Island.Row.inset
        empty.maximumNumberOfLines = 3
        empty.lineBreakMode = .byWordWrapping
        outline.press = { i, _ in App.shared.send("find.symbol", i.id, in: id) }
        warnings.press = { i, _ in App.shared.send("find.at", i.id, in: id) }
        outline.setAccessibilityLabel(L("Outline"))
    }
    required init?(coder: NSCoder) { fatalError() }

    static func icon(_ kind: String) -> String {
        switch kind {
        case "function", "method": "function"
        case "type", "class", "struct", "enum", "interface": "cube"
        case "value", "variable", "constant": "equal"
        case "heading", "title": "number"
        case "mark": "bookmark"
        case "container", "module": "shippingbox"
        default: "circle.dotted"
        }
    }

    func show(_ s: WindowState) {
        guard !s.inspector.isEmpty else { return }
        let core = App.shared.core!
        if page != s.inspector {
            page = s.inspector
            Motion.cross(layer)
            stamps = (0, 0)
        }
        for (n, b) in pages { b.isOn = n == page }
        info.isHidden = page != "info"
        outline.isHidden = page != "outline"
        warnings.isHidden = page != "warnings"
        var none = ""
        switch page {
        case "info": info.show(core.info(window: id))
        case "outline":
            if s.outlineStamp != stamps.0 {
                stamps.0 = s.outlineStamp
                let rows = core.outline(window: id)
                outline.show(rows.map { r in
                    r.kind == "separator" ? Item(id: "s\(r.start)", title: r.title, isHead: true) : Item(id: String(r.start), title: r.title, icon: Inspector.icon(r.kind), depth: Int(r.depth))
                })
                let now = rows.first(where: \.current).map { String($0.start) }
                if outline.picked != now { outline.picked = now; outline.reveal(now) }
            }
            if outline.items.isEmpty { none = L("Functions, types and headings of this text") }
        default:
            if s.warningsStamp != stamps.1 {
                stamps.1 = s.warningsStamp
                warnings.show(core.warnings(window: id).enumerated().map { k, w in
                    w.line == 0 ? Item(id: "h\(k)", title: w.text, isHead: true) : Item(id: String(w.at), title: w.text, side: String(w.line))
                })
            }
            if warnings.items.isEmpty { none = L("Letters the encoding doesn't have, and mixed line endings") }
        }
        empty.stringValue = none
        empty.isHidden = none.isEmpty
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let w = bounds.width, bar = Island.Window.bar
        edge.frame = CGRect(x: 0, y: 0, width: Island.Stroke.line, height: bounds.height)
        grip.frame = CGRect(x: 0, y: 0, width: w, height: bar)
        var x = Island.Button.edge
        for (_, b) in pages { b.frame.origin = CGPoint(x: x, y: Island.Window.barTop); x += Island.Button.step }
        let body = CGRect(x: 1, y: bar, width: max(w - 1, 0), height: max(bounds.height - bar, 0))
        for v in [info, outline, warnings] as [NSView] { v.frame = body }
        let h = empty.sizeThatFits(NSSize(width: w - 32, height: 100)).height
        empty.frame = CGRect(x: 14, y: bar + 6, width: w - 28, height: h)
    }
}

/// Names and what they are: dim and small, then the value.
final class InfoView: Area {
    private var rows: [Pair] = []
    private var labels: [(Label, Label)] = []
    private let scroll = NSScrollView(), page = Area()

    init() {
        super.init()
        scroll.drawsBackground = false
        scroll.documentView = page
        scroll.hasVerticalScroller = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        addSubview(scroll)
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(_ new: [Pair]) {
        guard new != rows else { return }
        if new.map(\.name) != rows.map(\.name) {
            for (a, b) in labels { a.removeFromSuperview(); b.removeFromSuperview() }
            labels = new.map { p in
                let head = p.name.isEmpty
                let a = Label(head ? .caption : .small, \.dim), b = Label(.small, \.text)
                b.isSelectable = !head
                page.addSubview(a)
                page.addSubview(b)
                return (a, b)
            }
        }
        rows = new
        for (p, l) in zip(new, labels) {
            l.0.stringValue = p.name.isEmpty ? p.text : p.name
            l.1.stringValue = p.name.isEmpty ? "" : InfoView.value(p.text)
            l.1.toolTip = l.1.stringValue
        }
        needsLayout = true
    }

    /// Times come as seconds and are written the way the person's system does.
    static func value(_ s: String) -> String {
        guard s.hasPrefix("@"), let t = Double(s.dropFirst()) else { return s }
        return t == 0 ? "–" : Date(timeIntervalSince1970: t).formatted(date: .abbreviated, time: .shortened)
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        var y: CGFloat = 4
        for (i, l) in labels.enumerated() {
            if rows[i].name.isEmpty {
                y += i == 0 ? 2 : 14
                l.0.frame = CGRect(x: 14, y: y, width: bounds.width - 28, height: 16)
                y += 20
            } else {
                l.0.frame = CGRect(x: 14, y: y, width: 100, height: 17)
                l.1.frame = CGRect(x: 114, y: y, width: max(bounds.width - 128, 0), height: 17)
                y += 22
            }
        }
        page.frame = CGRect(x: 0, y: 0, width: bounds.width, height: max(y + 10, bounds.height))
    }
}
