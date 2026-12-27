import AppKit
import Islands

/// The text on paper: the same rows as on the screen, always light.
@MainActor enum Printing {
    static func run(_ w: WindowController, to file: URL? = nil) {
        guard let v = w.pane else { return }
        let info = NSPrintInfo.shared.copy() as! NSPrintInfo
        (info.topMargin, info.bottomMargin, info.leftMargin, info.rightMargin) = (50, 50, 50, 50)
        info.horizontalPagination = .fit
        info.verticalPagination = .automatic
        info.isHorizontallyCentered = false
        info.isVerticallyCentered = false
        if let file {
            info.jobDisposition = .save
            info.dictionary()[NSPrintInfo.AttributeKey.jobSavingURL] = file
        }
        guard let page = Page(w, v, info) else { return NSSound.beep() }
        let op = NSPrintOperation(view: page, printInfo: info)
        op.jobTitle = w.state.title
        op.printPanel.options.formUnion([.showsPaperSize, .showsOrientation, .showsPreview])
        if file != nil {
            op.showsPrintPanel = false
            op.showsProgressPanel = false
            op.run()
        } else {
            op.runModal(for: w.window, delegate: nil, didRun: nil, contextInfo: nil)
        }
    }

    final class Page: NSView {
        private var sheet: Sheet!, face: Face, style: RowPainter.Style
        private var rows = 0, perPage = 1, head: CGFloat = 0, numbers: CGFloat = 0
        private var paper = CGSize.zero
        private let view: UInt32, title: String, path: String, key: Fonts.Key

        init?(_ w: WindowController, _ pane: EditorPane, _ info: NSPrintInfo) {
            let p = Look.now.prefs, mono = pane.state?.mono ?? true
            view = pane.id
            title = w.state.title
            path = w.state.path
            key = Fonts.Key(name: mono ? p.monoFont : p.font, mono: mono, size: p.printSize)
            face = Face(key, line: 1.3, ligatures: p.ligatures)
            let light = Paint(Look.now.theme, dark: false), black = NSColor.black.cgColor
            style = RowPainter.Style(face: face, kinds: p.printColor ? light.kinds : light.kinds.map { _ in black }, plain: black, faint: light.faint, line: light.line.copy(alpha: 0)!, fill: light.fill, dim: light.dim)
            super.init(frame: .zero)
            guard set(info) else { return nil }
        }
        required init?(coder: NSCoder) { fatalError() }
        override var isFlipped: Bool { true }

        /// Another paper: other lines.
        private func set(_ info: NSPrintInfo) -> Bool {
            let size = CGSize(width: info.paperSize.width - info.leftMargin - info.rightMargin, height: info.paperSize.height - info.topMargin - info.bottomMargin)
            guard size != paper else { return true }
            paper = size
            let p = Look.now.prefs
            head = p.printHeader.isEmpty ? 0 : 24
            let foot: CGFloat = p.printFooter.isEmpty ? 0 : 24
            numbers = p.printNumbers ? 40 : 0
            guard let s = App.shared.core.sheet(view: view, size: Float(key.size), width: Float(size.width - numbers)) else { return false }
            sheet = s
            rows = Int(s.rows())
            perPage = max(Int((size.height - head - foot) / face.height), 1)
            setFrameSize(NSSize(width: size.width, height: CGFloat(pages) * size.height))
            return true
        }
        private(set) var pages: Int { get { max((rows + perPage - 1) / perPage, 1) } set {} }

        override func knowsPageRange(_ r: NSRangePointer) -> Bool {
            if let i = NSPrintOperation.current?.printInfo { _ = set(i) }
            r.pointee = NSRange(location: 1, length: pages)
            return true
        }
        override func rectForPage(_ n: Int) -> NSRect { NSRect(x: 0, y: CGFloat(n - 1) * paper.height, width: paper.width, height: paper.height) }

        private func edge(_ what: String, _ n: Int) -> String {
            switch what {
            case "name": title
            case "path": path.isEmpty ? title : (path as NSString).abbreviatingWithTildeInPath
            case "date": Date().formatted(date: .long, time: .shortened)
            case "page": "\(n) / \(pages)"
            default: ""
            }
        }

        override func draw(_ dirty: NSRect) {
            guard let c = NSGraphicsContext.current?.cgContext else { return }
            let n = Int(dirty.minY / paper.height) + 1, top = CGFloat(n - 1) * paper.height, p = Look.now.prefs
            func line(_ s: String, _ y: CGFloat) {
                guard !s.isEmpty else { return }
                let t = NSAttributedString(string: s, attributes: [.font: Island.Text.small.native, .foregroundColor: NSColor.darkGray])
                t.draw(at: NSPoint(x: ((paper.width - t.size().width) / 2).rounded(), y: y))
            }
            line(edge(p.printHeader, n), top)
            line(edge(p.printFooter, n), top + paper.height - 16)
            let first = (n - 1) * perPage
            let f = Frame(sheet.frame(first: UInt64(first), count: UInt32(perPage)))
            for (i, r) in f.rows.enumerated() {
                let y = top + head + CGFloat(i) * face.height
                if numbers > 0, r.isFirst {
                    let t = NSAttributedString(string: String(r.line + 1), attributes: [.font: Island.Text.number.native, .foregroundColor: NSColor.gray])
                    t.draw(at: NSPoint(x: numbers - 10 - t.size().width, y: y + (face.height - t.size().height) / 2))
                }
                c.saveGState()
                c.translateBy(x: numbers, y: y)
                RowPainter.draw(r, f.data, style, in: c)
                c.restoreGState()
            }
        }
    }
}
