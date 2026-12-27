import AppKit

/// Asks the system about the spelling of the lines that are seen.
@MainActor final class Speller {
    private var known: [String: [NSRange]] = [:]
    private var asked = Set<String>()
    private(set) var tag = NSSpellChecker.uniqueSpellDocumentTag()
    var changed: () -> Void = {}

    /// Wrong words of a row: their places, as marks.
    func marks(_ r: Frame.Row, _ f: Frame, _ view: UInt32) -> [Frame.Mark] {
        let core = App.shared.core!
        let span = core.rowSpan(view: view, row: UInt64(f.first + (f.rows.firstIndex { $0.line == r.line && $0.sub == r.sub } ?? 0)))
        guard span.len > 2, span.len < 4000 else { return [] }
        let text = core.text(view: view, at: span)
        guard let bad = known[text] else { return [] }
        return bad.map { b in
            let p = core.place(view: view, at: Span(start: span.start + UInt64(b.location), len: UInt64(b.length)))
            return Frame.Mark(x0: CGFloat(p.x), x1: CGFloat(p.endX), kind: 8)
        }
    }

    func check(_ pane: EditorPane) {
        let core = App.shared.core!, f = pane.frame_
        if known.count > 5000 { known = [:]; asked = [] }
        for i in f.rows.indices {
            let span = core.rowSpan(view: pane.id, row: UInt64(f.first + i))
            guard span.len > 2, span.len < 4000 else { continue }
            let text = core.text(view: pane.id, at: span)
            guard asked.insert(text).inserted else { continue }
            NSSpellChecker.shared.requestChecking(of: text, range: NSRange(location: 0, length: text.utf16.count), types: NSTextCheckingResult.CheckingType.spelling.rawValue, options: nil, inSpellDocumentWithTag: tag) { @Sendable [weak self] _, found, _, _ in
                let bad = found.filter { $0.resultType == .spelling }.map(\.range)
                DispatchQueue.main.async {
                    MainActor.assumeIsolated {
                        guard let self else { return }
                        self.known[text] = bad
                        if !bad.isEmpty { self.changed() }
                    }
                }
            }
        }
    }

    func forget() { known = [:]; asked = [] }
}
