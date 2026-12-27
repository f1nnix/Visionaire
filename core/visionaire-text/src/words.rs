//! What can be made of a piece of text: other letters, other forms of the
//! same letters, a web address.

use unicode_normalization::UnicodeNormalization;

pub fn capitalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        if c.is_alphanumeric() || (inside && (c == '\'' || c == '’')) {
            if inside { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) }
            inside = true;
        } else {
            out.push(c);
            inside = false;
        }
    }
    out
}

/// Parts of a name: `someName`, `some_name`, `some-name`, `some name`.
fn parts(s: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let c: Vec<char> = s.chars().collect();
    for i in 0..c.len() {
        if !c[i].is_alphanumeric() {
            out.push(String::new());
            continue;
        }
        let new = c[i].is_uppercase() && i > 0 && (c[i - 1].is_lowercase() || (c[i - 1].is_uppercase() && c.get(i + 1).is_some_and(|n| n.is_lowercase())));
        if new {
            out.push(String::new());
        }
        out.last_mut().unwrap().extend(c[i].to_lowercase());
    }
    out.retain(|p| !p.is_empty());
    out
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Each name in a text, apart from what is around it.
fn names(s: &str, f: impl Fn(&[String]) -> String) -> String {
    let part = |l: &str| {
        let core = l.trim_matches(|c: char| !c.is_alphanumeric());
        let at = l.find(core).unwrap_or(0);
        if core.is_empty() { l.to_string() } else { format!("{}{}{}", &l[..at], f(&parts(core)), &l[at + core.len()..]) }
    };
    s.split_inclusive('\n').map(part).collect()
}

pub fn camel(s: &str) -> String {
    names(s, |p| p.iter().enumerate().map(|(i, w)| if i == 0 { w.clone() } else { upper_first(w) }).collect())
}
pub fn pascal(s: &str) -> String {
    names(s, |p| p.iter().map(|w| upper_first(w)).collect())
}
pub fn snake(s: &str) -> String {
    names(s, |p| p.join("_"))
}

pub fn half_width(s: &str) -> String {
    s.chars()
        .map(|c| match c as u32 {
            n @ 0xFF01..=0xFF5E => char::from_u32(n - 0xFEE0).unwrap(),
            0x3000 => ' ',
            _ => c,
        })
        .collect()
}
pub fn full_width(s: &str) -> String {
    s.chars()
        .map(|c| match c as u32 {
            n @ 0x21..=0x7E => char::from_u32(n + 0xFEE0).unwrap(),
            0x20 => '\u{3000}',
            _ => c,
        })
        .collect()
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}
pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = |k: usize| b.get(k).and_then(|c| (*c as char).to_digit(16));
        if b[i] == b'%'
            && let (Some(x), Some(y)) = (hex(i + 1), hex(i + 2))
        {
            out.push((x * 16 + y) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    // What isn't text when it is decoded stays as it was.
    String::from_utf8(out).unwrap_or_else(|_| s.into())
}

/// Letters the file system of the Mac leaves alone when it takes others apart.
fn kept(c: char) -> bool {
    matches!(c as u32, 0x2000..=0x2FFF | 0xF900..=0xFAFF | 0x2F800..=0x2FAFF)
}
fn except(s: &str, f: impl Fn(&str) -> String) -> String {
    let (mut out, mut part) = (String::new(), String::new());
    for c in s.chars() {
        if kept(c) {
            out.push_str(&f(&part));
            part.clear();
            out.push(c);
        } else {
            part.push(c);
        }
    }
    out + &f(&part)
}

pub fn normalize(s: &str, form: &str) -> String {
    match form {
        "nfc" => s.nfc().collect(),
        "nfd" => s.nfd().collect(),
        "nfkc" => s.nfkc().collect(),
        "nfkd" => s.nfkd().collect(),
        "nfkc-casefold" => s.nfkc().collect::<String>().to_lowercase().nfkc().filter(|c| !matches!(*c as u32, 0xAD | 0x200B..=0x200F | 0x2060..=0x2064 | 0xFE00..=0xFE0F | 0xFEFF)).collect(),
        "modified-nfd" => except(s, |p| p.nfd().collect()),
        "modified-nfc" => except(s, |p| p.nfc().collect()),
        _ => s.into(),
    }
}

/// What a command does to a piece of text, by the command's name.
pub fn by_name(name: &str) -> Option<fn(&str) -> String> {
    Some(match name {
        "upper" => |s| s.to_uppercase(),
        "lower" => |s| s.to_lowercase(),
        "capitalize" => capitalize,
        "camel" => camel,
        "pascal" => pascal,
        "snake" => snake,
        "half-width" => half_width,
        "full-width" => full_width,
        "url-encode" => url_encode,
        "url-decode" => url_decode,
        "nfc" => |s| normalize(s, "nfc"),
        "nfd" => |s| normalize(s, "nfd"),
        "nfkc" => |s| normalize(s, "nfkc"),
        "nfkd" => |s| normalize(s, "nfkd"),
        "nfkc-casefold" => |s| normalize(s, "nfkc-casefold"),
        "modified-nfc" => |s| normalize(s, "modified-nfc"),
        "modified-nfd" => |s| normalize(s, "modified-nfd"),
        _ => return None,
    })
}

/// Reads `\n`, `\t`, `\u{…}` and so on as what they stand for.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut c = s.chars().peekable();
    while let Some(x) = c.next() {
        if x != '\\' {
            out.push(x);
            continue;
        }
        match c.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some(y @ ('"' | '\'')) => out.push(y),
            Some(y) => out.extend(['\\', y]),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms() {
        assert_eq!(capitalize("don't STOP it"), "Don't Stop It");
        assert_eq!(camel("some_name HTTPServer"), "someNameHttpServer");
        assert_eq!(pascal("  some-name;\nother name"), "  SomeName;\nOtherName");
        assert_eq!(snake("parseHTTPResponse2"), "parse_http_response2");
        assert_eq!(half_width(&full_width("a B!")), "a B!");
        assert_eq!(url_encode("a b/ё"), "a%20b%2F%D1%91");
        assert_eq!(url_decode("a%20b%2F%D1%91 100%"), "a b/ё 100%");
        assert_eq!(url_decode("%FF"), "%FF");
        assert_eq!(normalize("é", "nfd"), "e\u{301}");
        assert_eq!(normalize("ﬁ", "nfkc"), "fi");
        assert_eq!(normalize("\u{2126}é", "modified-nfd"), "\u{2126}e\u{301}");
        assert_eq!(unescape("a\\n\\\\n\\q"), "a\n\\n\\q");
    }
}
