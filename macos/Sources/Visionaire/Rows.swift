import AppKit
import CoreText
import Islands

/// Draws one row of text: the same on the screen and on paper.
@MainActor enum RowPainter {
    struct Style {
        var face: Face
        var kinds: [CGColor]
        var plain, faint, line, fill, dim: CGColor
        var space = true, tab = true, eol = false, other = true
    }

    private static var glyphs = [CGGlyph](), places = [CGPoint]()

    /// The row's left top corner is at zero, y goes down.
    static func draw(_ r: Frame.Row, _ data: Data, _ s: Style, in c: CGContext) {
        let face = s.face
        c.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        data.withUnsafeBytes { p in
            func u(_ i: Int) -> UInt32 { p.loadUnaligned(fromByteOffset: i, as: UInt32.self) }
            func f(_ i: Int) -> CGFloat { CGFloat(Float(bitPattern: u(i))) }
            if r.guides > 0 {
                c.setFillColor(s.line)
                for k in 0..<r.guides {
                    c.fill(CGRect(x: f(r.guidesAt + k * 4).rounded(), y: 0, width: Island.Stroke.line, height: face.height))
                }
            }
            // UTF-16 letters are padded to 4 bytes, so they are aligned well enough to copy.
            let letters = [UInt16](unsafeUninitializedCapacity: r.letters) { b, n in
                if r.letters > 0 { UnsafeMutableRawPointer(b.baseAddress!).copyMemory(from: p.baseAddress! + r.lettersAt, byteCount: r.letters * 2) }
                n = r.letters
            }
            letters.withUnsafeBufferPointer { letters in
                for k in 0..<r.pieces {
                    let i = r.piecesAt + k * 16
                    let x = f(i), start = Int(u(i + 4)), len = Int(u(i + 8)), kind = Int(u(i + 12) & 255)
                    let units = UnsafeBufferPointer(rebasing: letters[start..<start + len])
                    let color = kind < s.kinds.count ? s.kinds[kind] : s.plain
                    let font = face.font(kind)
                    if !face.ligatures, font === face.font, face.has(units) {
                        glyphs.removeAll(keepingCapacity: true)
                        places.removeAll(keepingCapacity: true)
                        var at = x
                        for l in units {
                            glyphs.append(face.glyphs[Int(l)])
                            places.append(CGPoint(x: at, y: -face.base))
                            at += face.widths[Int(l)]
                        }
                        c.setFillColor(color)
                        c.textMatrix = CGAffineTransform(scaleX: 1, y: -1)  // a line drawn before left its place in it
                        CTFontDrawGlyphs(font, glyphs, places, glyphs.count, c)
                    } else {
                        c.textPosition = CGPoint(x: x, y: face.base)
                        CTLineDraw(Fonts.line(String(decoding: units, as: UTF16.self), font, ligatures: face.ligatures, color: color), c)
                    }
                }
            }
            if r.signs > 0 {
                for k in 0..<r.signs {
                    let i = r.signsAt + k * 8
                    let kind = u(i + 4)
                    let shown = kind == 2 ? s.tab : kind == 1 ? s.space : s.other
                    if shown { sign(kind == 1 ? "·" : kind == 2 ? "→" : kind == 3 ? "□" : kind == 4 ? "·" : "�", at: f(i), s, c) }
                }
            }
        }
        if r.hasChip {
            // A word of three points: a click on it unfolds.
            let box = chip(r, face)
            c.setFillColor(s.line)
            c.addPath(CGPath(roundedRect: box, cornerWidth: Island.Radius.mark, cornerHeight: Island.Radius.mark, transform: nil))
            c.fillPath()
            c.setFillColor(s.dim)
            for k in -1...1 { c.fillEllipse(in: CGRect(x: box.midX + CGFloat(k) * 5 - 1, y: box.midY - 1, width: 2, height: 2)) }
        } else if s.eol, r.eol > 0 {
            sign(r.eol == 1 ? "↩" : r.eol == 2 ? "←" : r.eol == 3 ? "↵" : "¶", at: r.endX + 2, s, c)
        }
    }

    static func chip(_ r: Frame.Row, _ face: Face) -> CGRect {
        CGRect(x: min(r.endX + 6, r.room - 24), y: (face.height / 2 - 6).rounded(), width: 24, height: 12)
    }

    private static func sign(_ t: String, at x: CGFloat, _ s: Style, _ c: CGContext) {
        c.textPosition = CGPoint(x: x, y: s.face.base)
        CTLineDraw(Fonts.line(t, s.face.font, color: s.faint), c)
    }
}

struct RowKey: Hashable { var line, sub: UInt32 }

/// One row on the screen. It is drawn again only when its text is another.
final class RowLayer: Quiet {
    var row: Frame.Row?
    var source = Data()
    var paint: RowPainter.Style?
    var x0: CGFloat = 0
    /// Where it stands, in rows.
    var y = 0

    override func draw(in c: CGContext) {
        nonisolated(unsafe) let (me, c) = (self, c)
        MainActor.assumeIsolated { me.paint(c) }
    }

    @MainActor private func paint(_ c: CGContext) {
        guard let row, let paint else { return }
        c.setAllowsFontSmoothing(true)
        c.setShouldSmoothFonts(false)
        c.setShouldAntialias(Look.now.prefs.antialias)
        c.setShouldSubpixelPositionFonts(true)
        c.setShouldSubpixelQuantizeFonts(false)
        if !contentsAreFlipped() {
            c.translateBy(x: 0, y: bounds.height)
            c.scaleBy(x: 1, y: -1)
        }
        c.translateBy(x: -x0, y: 0)
        RowPainter.draw(row, source, paint, in: c)
    }
}

/// A line's number, and the arrow that folds it.
final class NumberLayer: Quiet {
    var number: UInt32 = 0
    var current = false
    var y = 0
    let arrow = Quiet()
    var hasArrow = false, folded = false

    override func draw(in c: CGContext) {
        nonisolated(unsafe) let (me, c) = (self, c)
        MainActor.assumeIsolated { me.paint(c) }
    }

    @MainActor private func paint(_ c: CGContext) {
        let paint = Look.now.paint
        if contentsAreFlipped() {
            c.translateBy(x: 0, y: bounds.height)
            c.scaleBy(x: 1, y: -1)
        }
        c.setShouldSmoothFonts(false)
        // Digits of one width, from the right.
        var glyphs = [CGGlyph](), places = [CGPoint](), n = number, x = bounds.width
        repeat {
            x -= NumberLayer.digit
            glyphs.append(NumberLayer.digits[Int(n % 10)])
            places.append(CGPoint(x: x, y: bounds.height / 2 - 4))
            n /= 10
        } while n > 0
        c.setFillColor(current ? paint.dim : paint.faint)
        c.textMatrix = .identity
        CTFontDrawGlyphs(NumberLayer.font, glyphs, places, glyphs.count, c)
    }

    @MainActor static let digits: [CGGlyph] = {
        // As the system draws them: with the font's own feature for one width.
        glyphs(Fonts.line("0123456789", font))
    }()
    @MainActor private static func glyphs(_ l: CTLine) -> [CGGlyph] {
        (CTLineGetGlyphRuns(l) as! [CTRun]).flatMap { r in
            var g = [CGGlyph](repeating: 0, count: CTRunGetGlyphCount(r))
            CTRunGetGlyphs(r, CFRange(location: 0, length: 0), &g)
            return g
        }
    }

    @MainActor static let font = NSFont.monospacedDigitSystemFont(ofSize: Island.Text.caption.size, weight: .regular) as CTFont
    @MainActor static let digit = NSAttributedString(string: "0", attributes: [.font: font]).size().width
}
