import Foundation

/// What the core says is on the screen: see core/visionaire-text/src/frame.rs.
struct Frame {
    struct Splice { var line, old, new: UInt32 }
    struct Mark { var x0, x1: CGFloat, kind: Int }
    struct Row {
        var line, sub, flags: UInt32
        var indent: CGFloat
        var hash: UInt64
        /// Where its pieces, signs and letters are in the data.
        var letters, pieces, marks, carets, guides, signs: Int
        var at: Int
        var endX: CGFloat
        /// How wide a row may be.
        var room = CGFloat.infinity

        var isFirst: Bool { flags & 1 > 0 }
        var isFolded: Bool { flags & 2 > 0 }
        /// The sign of what is folded is after the last row of the line.
        var hasChip: Bool { flags & 10 == 10 }
        var folds: Bool { flags & 4 > 0 }
        var isCurrent: Bool { flags & 16 > 0 }
        /// 0 none, 1 LF, 2 CR, 3 CRLF…
        var eol: Int { Int(flags >> 8) }

        var piecesAt: Int { at }
        var marksAt: Int { at + pieces * 16 }
        var caretsAt: Int { marksAt + marks * 12 }
        var guidesAt: Int { caretsAt + carets * 4 }
        var signsAt: Int { guidesAt + guides * 4 }
        var lettersAt: Int { signsAt + signs * 8 }
    }

    let data: Data
    var total = 0, first = 0, lines = 1
    var widest: CGFloat = 0
    var caretRow = 0, caretX: CGFloat = 0
    /// None when everything is new.
    var splices: [Splice]? = []
    var rows: [Row] = []

    init(_ data: Data) {
        self.data = data
        guard data.count >= 32 else { return }
        data.withUnsafeBytes { p in
            func u(_ i: Int) -> UInt32 { p.loadUnaligned(fromByteOffset: i, as: UInt32.self) }
            func f(_ i: Int) -> CGFloat { CGFloat(Float(bitPattern: u(i))) }
            total = Int(u(4))
            first = Int(u(8))
            lines = Int(u(12))
            widest = f(16)
            caretRow = Int(u(20))
            caretX = f(24)
            var i = 32
            if u(28) == .max {
                splices = nil
            } else {
                for _ in 0..<u(28) {
                    splices!.append(Splice(line: u(i), old: u(i + 4), new: u(i + 8)))
                    i += 12
                }
            }
            let n = Int(u(0))
            rows.reserveCapacity(n)
            for _ in 0..<n {
                var r = Row(line: u(i), sub: u(i + 4), flags: u(i + 8), indent: f(i + 12), hash: UInt64(u(i + 16)) | UInt64(u(i + 20)) << 32, letters: Int(u(i + 24)), pieces: Int(u(i + 28)), marks: Int(u(i + 32)), carets: Int(u(i + 36)), guides: Int(u(i + 40)), signs: Int(u(i + 44)), at: i + 48, endX: 0)
                i = r.lettersAt + (r.letters + 1) / 2 * 4
                r.endX = f(i)
                i += 4
                rows.append(r)
            }
        }
    }

    func marks(_ r: Row) -> [Mark] {
        guard r.marks > 0 else { return [] }
        return data.withUnsafeBytes { p in
            func f(_ i: Int) -> CGFloat { CGFloat(p.loadUnaligned(fromByteOffset: i, as: Float.self)) }
            return (0..<r.marks).map { k in
                let i = r.marksAt + k * 12
                return Mark(x0: f(i), x1: f(i + 4), kind: Int(p.loadUnaligned(fromByteOffset: i + 8, as: UInt32.self)))
            }
        }
    }

    func carets(_ r: Row) -> [CGFloat] {
        guard r.carets > 0 else { return [] }
        return data.withUnsafeBytes { p in (0..<r.carets).map { CGFloat(p.loadUnaligned(fromByteOffset: r.caretsAt + $0 * 4, as: Float.self)) } }
    }
}
