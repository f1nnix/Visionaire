//! Reading bytes as text and writing them back.

use std::sync::LazyLock;

use encoding_rs as er;

use crate::rope::Rope;

pub struct Encoding {
    /// Its name in files and on the net.
    pub id: &'static str,
    pub title: &'static str,
    /// Its number in the system, for the mark on a file.
    pub cf: u32,
    how: How,
}

#[derive(Clone, Copy)]
enum How {
    Utf8,
    Utf16 { be: Option<bool> },
    Utf32 { be: Option<bool> },
    Ascii,
    Latin1,
    Web(&'static er::Encoding),
    Dos(u16),
}

static ALL: LazyLock<Vec<Encoding>> = LazyLock::new(|| {
    use How::*;
    let e = |id, title, cf, how| Encoding { id, title, cf, how };
    vec![
        e("utf-8", "Unicode (UTF-8)", 0x0800_0100, Utf8),
        e("utf-16", "Unicode (UTF-16)", 0x0100, Utf16 { be: None }),
        e("utf-16be", "Unicode (UTF-16BE)", 0x1000_0100, Utf16 { be: Some(true) }),
        e("utf-16le", "Unicode (UTF-16LE)", 0x1400_0100, Utf16 { be: Some(false) }),
        e("utf-32", "Unicode (UTF-32)", 0x0C00_0100, Utf32 { be: None }),
        e("utf-32be", "Unicode (UTF-32BE)", 0x1800_0100, Utf32 { be: Some(true) }),
        e("utf-32le", "Unicode (UTF-32LE)", 0x1C00_0100, Utf32 { be: Some(false) }),
        e("us-ascii", "Western (ASCII)", 0x0600, Ascii),
        e("iso-8859-1", "Western (ISO Latin 1)", 0x0201, Latin1),
        e("windows-1252", "Western (Windows Latin 1)", 0x0500, Web(er::WINDOWS_1252)),
        e("macintosh", "Western (Mac OS Roman)", 0, Web(er::MACINTOSH)),
        e("iso-8859-15", "Western (ISO Latin 9)", 0x020F, Web(er::ISO_8859_15)),
        e("cp850", "Western (DOS Latin 1)", 0x0410, Dos(850)),
        e("cp437", "Latin-US (DOS)", 0x0400, Dos(437)),
        e("windows-1251", "Cyrillic (Windows)", 0x0502, Web(er::WINDOWS_1251)),
        e("koi8-r", "Cyrillic (KOI8-R)", 0x0A02, Web(er::KOI8_R)),
        e("koi8-u", "Ukrainian (KOI8-U)", 0x0A08, Web(er::KOI8_U)),
        e("cp866", "Cyrillic (DOS)", 0x0419, Web(er::IBM866)),
        e("iso-8859-5", "Cyrillic (ISO 8859-5)", 0x0205, Web(er::ISO_8859_5)),
        e("x-mac-cyrillic", "Cyrillic (Mac OS)", 7, Web(er::X_MAC_CYRILLIC)),
        e("shift_jis", "Japanese (Shift JIS)", 0x0A01, Web(er::SHIFT_JIS)),
        e("euc-jp", "Japanese (EUC)", 0x0920, Web(er::EUC_JP)),
        e("iso-2022-jp", "Japanese (ISO 2022-JP)", 0x0820, Web(er::ISO_2022_JP)),
        e("gb18030", "Chinese (GB 18030)", 0x0632, Web(er::GB18030)),
        e("gbk", "Simplified Chinese (GBK)", 0x0631, Web(er::GBK)),
        e("big5", "Traditional Chinese (Big 5)", 0x0A03, Web(er::BIG5)),
        e("euc-kr", "Korean (EUC)", 0x0940, Web(er::EUC_KR)),
        e("windows-1250", "Central European (Windows Latin 2)", 0x0501, Web(er::WINDOWS_1250)),
        e("iso-8859-2", "Central European (ISO Latin 2)", 0x0202, Web(er::ISO_8859_2)),
        e("cp852", "Central European (DOS Latin 2)", 0x0412, Dos(852)),
        e("iso-8859-16", "Romanian (ISO Latin 10)", 0x0210, Web(er::ISO_8859_16)),
        e("iso-8859-4", "Nordic (ISO Latin 4)", 0x0204, Web(er::ISO_8859_4)),
        e("iso-8859-10", "Nordic (ISO Latin 6)", 0x020A, Web(er::ISO_8859_10)),
        e("iso-8859-3", "South European (ISO Latin 3)", 0x0203, Web(er::ISO_8859_3)),
        e("windows-1253", "Greek (Windows)", 0x0503, Web(er::WINDOWS_1253)),
        e("iso-8859-7", "Greek (ISO 8859-7)", 0x0207, Web(er::ISO_8859_7)),
        e("cp737", "Greek (DOS)", 0x0405, Dos(737)),
        e("windows-1254", "Turkish (Windows Latin 5)", 0x0504, Web(er::WINDOWS_1254)),
        e("cp857", "Turkish (DOS)", 0x0414, Dos(857)),
        e("windows-1255", "Hebrew (Windows)", 0x0505, Web(er::WINDOWS_1255)),
        e("iso-8859-8", "Hebrew (ISO 8859-8)", 0x0208, Web(er::ISO_8859_8)),
        e("windows-1256", "Arabic (Windows)", 0x0506, Web(er::WINDOWS_1256)),
        e("iso-8859-6", "Arabic (ISO 8859-6)", 0x0206, Web(er::ISO_8859_6)),
        e("windows-1257", "Baltic (Windows)", 0x0507, Web(er::WINDOWS_1257)),
        e("iso-8859-13", "Baltic (ISO Latin 7)", 0x020D, Web(er::ISO_8859_13)),
        e("cp775", "Baltic (DOS)", 0x0406, Dos(775)),
        e("windows-1258", "Vietnamese (Windows)", 0x0508, Web(er::WINDOWS_1258)),
        e("windows-874", "Thai (Windows)", 0x041D, Web(er::WINDOWS_874)),
        e("iso-8859-14", "Celtic (ISO Latin 8)", 0x020E, Web(er::ISO_8859_14)),
    ]
});

pub fn all() -> &'static [Encoding] {
    &ALL
}

pub fn named(id: &str) -> Option<&'static Encoding> {
    let id = id.trim().to_ascii_lowercase();
    let id = match id.as_str() {
        "utf8" => "utf-8",
        "ascii" => "us-ascii",
        "latin1" | "latin-1" | "iso8859-1" => "iso-8859-1",
        "cp1251" => "windows-1251",
        "cp1252" => "windows-1252",
        "ibm866" => "cp866",
        "sjis" | "shift-jis" | "x-sjis" | "cp932" => "shift_jis",
        i => i,
    };
    ALL.iter().find(|e| e.id == id).or_else(|| {
        let web = er::Encoding::for_label(id.as_bytes())?;
        ALL.iter().find(|e| matches!(e.how, How::Web(w) if w == web))
    })
}

pub fn utf8() -> &'static Encoding {
    &ALL[0]
}

impl PartialEq for Encoding {
    fn eq(&self, o: &Encoding) -> bool {
        self.id == o.id
    }
}

impl Encoding {
    pub fn is_unicode(&self) -> bool {
        matches!(self.how, How::Utf8 | How::Utf16 { .. } | How::Utf32 { .. })
    }

    /// The text without its mark, and whether every byte could be read.
    pub fn read(&self, b: &[u8]) -> (String, bool) {
        match self.how {
            How::Utf8 => {
                let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
                match std::str::from_utf8(b) {
                    Ok(s) => (s.into(), true),
                    Err(_) => (String::from_utf8_lossy(b).into(), false),
                }
            }
            How::Utf16 { be } => {
                let (be, b) = match (b, be) {
                    ([0xFE, 0xFF, rest @ ..], None | Some(true)) => (true, rest),
                    ([0xFF, 0xFE, rest @ ..], None | Some(false)) => (false, rest),
                    (b, be) => (be.unwrap_or(true), b),
                };
                let units = b.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
                let mut good = b.len().is_multiple_of(2);
                let s = char::decode_utf16(units).map(|c| c.unwrap_or_else(|_| { good = false; '\u{FFFD}' })).collect();
                (s, good)
            }
            How::Utf32 { be } => {
                let (be, b) = match (b, be) {
                    ([0, 0, 0xFE, 0xFF, rest @ ..], None | Some(true)) => (true, rest),
                    ([0xFF, 0xFE, 0, 0, rest @ ..], None | Some(false)) => (false, rest),
                    (b, be) => (be.unwrap_or(true), b),
                };
                let mut good = b.len() % 4 == 0;
                let units = b.chunks_exact(4).map(|c| {
                    let c = [c[0], c[1], c[2], c[3]];
                    char::from_u32(if be { u32::from_be_bytes(c) } else { u32::from_le_bytes(c) }).unwrap_or_else(|| { good = false; '\u{FFFD}' })
                });
                (units.collect(), good)
            }
            How::Ascii => (b.iter().map(|b| if *b < 0x80 { *b as char } else { '\u{FFFD}' }).collect(), b.is_ascii()),
            How::Latin1 => (b.iter().map(|b| *b as char).collect(), true),
            How::Web(e) => {
                let (s, bad) = e.decode_without_bom_handling(b);
                (s.into_owned(), !bad)
            }
            How::Dos(p) => {
                let table = oem_cp::code_table::DECODING_TABLE_CP_MAP.get(&p).expect("a page of the list");
                (table.decode_string_lossy(b), !b.iter().any(|x| table.decode_char_checked(*x).is_none()))
            }
        }
    }

    /// The bytes of a text. Letters it doesn't have become `?`; how many.
    pub fn write(&self, text: &Rope, bom: bool) -> (Vec<u8>, usize) {
        let mut out: Vec<u8> = Vec::with_capacity(text.len() + 4);
        let pieces = text.bytes(0..text.len()).map(|p| std::str::from_utf8(p).expect("pieces are cut between letters"));
        let mut bad = 0;
        match self.how {
            How::Utf8 => {
                if bom {
                    out.extend(b"\xEF\xBB\xBF");
                }
                pieces.for_each(|p| out.extend(p.as_bytes()));
            }
            How::Utf16 { be } => {
                // Without a mark nobody knows the order: the plain one always has it.
                let (mark, be) = (bom || be.is_none(), be.unwrap_or(true));
                let mut put = |u: u16| out.extend(if be { u.to_be_bytes() } else { u.to_le_bytes() });
                if mark {
                    put(0xFEFF);
                }
                pieces.for_each(|p| p.encode_utf16().for_each(&mut put));
            }
            How::Utf32 { be } => {
                let (mark, be) = (bom || be.is_none(), be.unwrap_or(true));
                let mut put = |u: u32| out.extend(if be { u.to_be_bytes() } else { u.to_le_bytes() });
                if mark {
                    put(0xFEFF);
                }
                pieces.for_each(|p| p.chars().for_each(|c| put(c as u32)));
            }
            _ => {
                if let How::Web(e) = self.how
                    && e == er::ISO_2022_JP
                {
                    let whole = text.text();
                    let (b, _, _) = e.encode(&whole);
                    return (b.into_owned(), whole.chars().filter(|c| !self.has(*c)).count());
                }
                for p in pieces {
                    if p.is_ascii() {
                        out.extend(p.as_bytes());
                        continue;
                    }
                    for c in p.chars() {
                        if !self.put(c, &mut out) {
                            bad += 1;
                            out.push(b'?');
                        }
                    }
                }
            }
        }
        (out, bad)
    }

    fn put(&self, c: char, out: &mut Vec<u8>) -> bool {
        if c.is_ascii() {
            out.push(c as u8);
            return true;
        }
        match self.how {
            How::Ascii => false,
            How::Latin1 => {
                let has = (c as u32) < 256;
                if has {
                    out.push(c as u32 as u8);
                }
                has
            }
            How::Web(e) => {
                let mut buf = [0; 4];
                let (b, _, bad) = e.encode(c.encode_utf8(&mut buf));
                if !bad {
                    out.extend(b.iter());
                }
                !bad
            }
            How::Dos(p) => match oem_cp::code_table::ENCODING_TABLE_CP_MAP.get(&p).and_then(|t| t.get(&c)) {
                Some(b) => {
                    out.push(*b);
                    true
                }
                None => false,
            },
            _ => true,
        }
    }

    pub fn has(&self, c: char) -> bool {
        c.is_ascii() || self.is_unicode() || self.put(c, &mut Vec::with_capacity(4))
    }

    /// Places of letters it doesn't have.
    pub fn missing(&self, text: &Rope, most: usize) -> Vec<(usize, char)> {
        let mut out = vec![];
        if self.is_unicode() {
            return out;
        }
        let mut known = std::collections::HashMap::new();
        let mut at = 0;
        for p in text.bytes(0..text.len()) {
            let p = std::str::from_utf8(p).expect("pieces are cut between letters");
            if !p.is_ascii() {
                for (i, c) in p.char_indices() {
                    if !c.is_ascii() && !*known.entry(c).or_insert_with(|| self.has(c)) {
                        out.push((at + i, c));
                        if out.len() >= most {
                            return out;
                        }
                    }
                }
            }
            at += p.len();
        }
        out
    }
}

/// What a file is written in: by its mark, by what the system or the file
/// itself says, by trying `order`, and at last by its letters.
pub fn detect(b: &[u8], said: Option<&'static Encoding>, declared: bool, order: &[&'static Encoding]) -> (&'static Encoding, bool) {
    let of = |id| named(id).unwrap();
    match b {
        [0xEF, 0xBB, 0xBF, ..] => return (utf8(), true),
        [0, 0, 0xFE, 0xFF, ..] | [0xFF, 0xFE, 0, 0, ..] => return (of("utf-32"), true),
        [0xFE, 0xFF, ..] | [0xFF, 0xFE, ..] => return (of("utf-16"), true),
        _ => {}
    }
    if let Some(e) = said
        && e.read(b).1
    {
        return (e, false);
    }
    // ISO-2022-JP looks like ASCII with escapes in it.
    if b.is_ascii() && memchr::memmem::find(b, b"\x1b$").is_some() && of("iso-2022-jp").read(b).1 {
        return (of("iso-2022-jp"), false);
    }
    if declared
        && let Some(e) = says(b)
        && e.read(b).1
    {
        return (e, false);
    }
    if std::str::from_utf8(b).is_ok() {
        // Every other byte zero is UTF-16 without a mark.
        let head = &b[..b.len().min(4096)];
        let zeros = |k: usize| head.iter().skip(k).step_by(2).filter(|x| **x == 0).count() * 2;
        if head.len() >= 4 && b.len().is_multiple_of(2) {
            if zeros(0) > head.len() / 2 && zeros(1) == 0 {
                return (of("utf-16be"), false);
            }
            if zeros(1) > head.len() / 2 && zeros(0) == 0 {
                return (of("utf-16le"), false);
            }
        }
        return (utf8(), false);
    }
    let mut g = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    g.feed(&b[..b.len().min(1 << 20)], true);
    let mut guess = g.guess(None, chardetng::Utf8Detection::Deny);
    // The two differ by the letters only Ukrainian has.
    if guess == er::KOI8_U && !b.iter().any(|c| matches!(c, 0xA4 | 0xA6 | 0xA7 | 0xAD | 0xB4 | 0xB6 | 0xB7 | 0xBD)) {
        guess = er::KOI8_R;
    }
    if let Some(e) = ALL.iter().find(|e| matches!(e.how, How::Web(w) if w == guess))
        && e.id != "windows-1252"
        && e.read(b).1
    {
        return (e, false);
    }
    for e in order.iter().filter(|e| !e.is_unicode()) {
        if e.read(b).1 {
            return (e, false);
        }
    }
    (of("windows-1252"), false)
}

/// `charset=…`, `encoding="…"`, `coding: …` in the first lines.
fn says(b: &[u8]) -> Option<&'static Encoding> {
    static RE: LazyLock<regex::bytes::Regex> = LazyLock::new(|| regex::bytes::Regex::new(r#"(?i)(?:charset|encoding|coding)\s*[=:]\s*["']?([-_.a-z0-9]+)"#).unwrap());
    let c = RE.captures(&b[..b.len().min(2000)])?;
    named(std::str::from_utf8(c.get(1)?.as_bytes()).ok()?)
}

/// The mark on a file: `utf-8;134217984`.
pub fn from_mark(b: &[u8]) -> Option<&'static Encoding> {
    let s = std::str::from_utf8(b).ok()?;
    let (name, number) = s.split_once(';').unwrap_or((s, ""));
    named(name).or_else(|| {
        let n: u32 = number.trim().parse().ok()?;
        ALL.iter().find(|e| e.cf == n)
    })
}

pub fn to_mark(e: &Encoding) -> String {
    format!("{};{}", e.id, e.cf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let t = "Hello, мир";
        for e in all() {
            let s = if t.chars().all(|c| e.has(c)) { t } else { "Hello" };
            for bom in [false, true] {
                let (b, bad) = e.write(&Rope::new(s), bom);
                assert_eq!((e.read(&b), bad), ((s.to_string(), true), 0), "{}", e.id);
            }
            assert_eq!(named(e.id).unwrap().id, e.id);
        }
        assert!(["koi8-r", "cp866", "windows-1251", "gb18030", "shift_jis"].iter().all(|e| named(e).unwrap().has('м')));
        let e = named("koi8-r").unwrap();
        assert_eq!(e.write(&Rope::new("я→"), false), (vec![0xD1, b'?'], 1));
        assert_eq!(e.missing(&Rope::new("я→"), 9), [(2, '→')]);
        assert!(named("cp437").unwrap().has('é'));
    }

    #[test]
    fn detected() {
        let d = |b: &[u8]| {
            let (e, bom) = detect(b, None, true, &[]);
            (e.id, bom)
        };
        assert_eq!(d(b"abc"), ("utf-8", false));
        assert_eq!(d("\u{FEFF}abc".as_bytes()), ("utf-8", true));
        assert_eq!(d(b"\xFF\xFEa\0"), ("utf-16", true));
        assert_eq!(d(b"a\0b\0c\0\n\0"), ("utf-16le", false));
        let ru = "Широкая электрификация южных губерний даст мощный толчок подъёму сельского хозяйства.";
        for id in ["windows-1251", "koi8-r", "cp866"] {
            assert_eq!(d(&named(id).unwrap().write(&Rope::new(ru), false).0).0, id);
        }
        let ja = "日本語の文章を書きます。これはテストです。";
        for id in ["shift_jis", "euc-jp", "iso-2022-jp"] {
            assert_eq!(d(&named(id).unwrap().write(&Rope::new(ja), false).0).0, id);
        }
        assert_eq!(d(b"<meta charset=\"koi8-r\">\xC1").0, "koi8-r");
        assert_eq!(from_mark(b"UTF-8;134217984").unwrap().id, "utf-8");
        assert_eq!(from_mark(b";1282").unwrap().id, "windows-1251");
    }
}
