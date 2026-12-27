import AppKit
import CoreText

/// Fonts and how wide their letters are. Asked from any thread.
enum Fonts {
    struct Key: Hashable {
        var name: String, mono: Bool, size: CGFloat
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var known: [Key: CTFont] = [:]

    static func font(_ k: Key) -> CTFont {
        lock.lock()
        defer { lock.unlock() }
        if let f = known[k] { return f }
        let f: NSFont = (k.name.isEmpty ? nil : NSFont(name: k.name, size: k.size) ?? family(k)) ?? (k.mono ? .monospacedSystemFont(ofSize: k.size, weight: .regular) : .systemFont(ofSize: k.size))
        known[k] = f as CTFont
        return f as CTFont
    }

    private static func family(_ k: Key) -> NSFont? {
        let f = NSFont(descriptor: NSFontDescriptor(fontAttributes: [.family: k.name]), size: k.size)
        return f?.familyName == k.name ? f : nil
    }

    /// The widths of the 256 letters of a page.
    static func widths(_ k: Key, page: UInt32) -> [Float] {
        let f = font(k)
        var out = [Float](repeating: 0, count: 256)
        if page < 256 {
            var units = (0..<256).map { UniChar(page << 8 | $0) }
            var glyphs = [CGGlyph](repeating: 0, count: 256)
            var sizes = [CGSize](repeating: .zero, count: 256)
            CTFontGetGlyphsForCharacters(f, &units, &glyphs, 256)
            CTFontGetAdvancesForGlyphs(f, .horizontal, glyphs, &sizes, 256)
            for i in 0..<256 {
                if glyphs[i] != 0 {
                    out[i] = Float(sizes[i].width)
                } else if let u = Unicode.Scalar(page << 8 | UInt32(i)) {
                    out[i] = other(f, u)
                }
            }
        } else {
            for i in 0..<256 {
                if let u = Unicode.Scalar(page << 8 | UInt32(i)) { out[i] = other(f, u) }
            }
        }
        return out
    }

    /// A letter that the font doesn't have is taken from another.
    private static func other(_ f: CTFont, _ u: Unicode.Scalar) -> Float {
        if u.value < 32 || u.properties.generalCategory == .unassigned || u.properties.generalCategory == .privateUse { return Float(CTFontGetSize(f) * 0.6) }
        let s = String(Character(u)) as CFString
        let g = CTFontCreateForString(f, s, CFRange(location: 0, length: CFStringGetLength(s)))
        var units = Array(String(Character(u)).utf16), glyphs = [CGGlyph](repeating: 0, count: units.count), size = CGSize.zero
        CTFontGetGlyphsForCharacters(g, &units, &glyphs, units.count)
        CTFontGetAdvancesForGlyphs(g, .horizontal, glyphs, &size, 1)
        return Float(size.width)
    }

    static func line(_ s: String, _ f: CTFont, ligatures: Bool = false, color: CGColor? = nil) -> CTLine {
        var a: [CFString: Any] = [kCTFontAttributeName: f, kCTLigatureAttributeName: ligatures ? 1 : 0, kCTKernAttributeName: 0]
        if let color { a[kCTForegroundColorAttributeName] = color }
        return CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, s as CFString, a as CFDictionary))
    }

    /// The width of each UTF-16 unit; of those that make one letter only the first has one.
    static func shape(_ k: Key, _ text: String) -> [Float] {
        var out = [Float](repeating: 0, count: text.utf16.count)
        for run in CTLineGetGlyphRuns(line(text, font(k))) as! [CTRun] {
            let n = CTRunGetGlyphCount(run)
            var at = [CFIndex](repeating: 0, count: n), sizes = [CGSize](repeating: .zero, count: n)
            CTRunGetStringIndices(run, CFRange(location: 0, length: 0), &at)
            CTRunGetAdvances(run, CFRange(location: 0, length: 0), &sizes)
            for i in 0..<n where at[i] < out.count { out[at[i]] += Float(sizes[i].width) }
        }
        return out
    }
}

/// Everything the drawing of rows needs of a font.
@MainActor final class Face {
    let key: Fonts.Key
    let font: CTFont, bold: CTFont, italic: CTFont
    /// Of a digit, and so of any letter of a font of one width.
    let cell: CGFloat
    let height: CGFloat
    /// From the top of a row to the line the letters stand on.
    let base: CGFloat
    let ligatures: Bool
    /// ASCII and what else was drawn before: glyph and width by letter.
    private(set) var glyphs = [CGGlyph](repeating: 0, count: 0x600)
    private(set) var widths = [CGFloat](repeating: 0, count: 0x600)

    init(_ key: Fonts.Key, line: CGFloat, ligatures: Bool) {
        (self.key, self.ligatures) = (key, ligatures)
        font = Fonts.font(key)
        func with(_ t: CTFontSymbolicTraits) -> CTFont {
            // Only where the widths stay the same: they are measured once.
            guard key.mono, let f = CTFontCreateCopyWithSymbolicTraits(Fonts.font(key), 0, nil, t, t) else { return Fonts.font(key) }
            return f
        }
        bold = with(.traitBold)
        italic = with(.traitItalic)
        var units = (0..<0x600).map { UniChar($0) }, sizes = [CGSize](repeating: .zero, count: 0x600)
        CTFontGetGlyphsForCharacters(font, &units, &glyphs, 0x600)
        CTFontGetAdvancesForGlyphs(font, .horizontal, glyphs, &sizes, 0x600)
        widths = sizes.map(\.width)
        cell = widths[0x30]
        let (up, down) = (CTFontGetAscent(font), CTFontGetDescent(font))
        height = max((key.size * line).rounded(), 8)
        base = ((height - up - down) / 2 + up).rounded()
    }

    func font(_ kind: Int) -> CTFont {
        switch kind {
        case 12, 13: bold
        case 14: italic
        default: font
        }
    }

    /// Letters that stand for themselves and are in the table.
    func has(_ units: UnsafeBufferPointer<UInt16>) -> Bool {
        for u in units where u >= 0x600 || (u >= 0x300 && u < 0x370) || (u >= 0x483 && u < 0x48A) || u >= 0x590 || glyphs[Int(u)] == 0 { return false }
        return true
    }
}
