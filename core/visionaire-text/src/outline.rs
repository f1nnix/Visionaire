//! The headings, functions and types of a file.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::lang::{Engine, Lang};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// function, container, value, heading, mark, separator…
    pub kind: String,
    pub title: String,
    pub start: usize,
    pub end: usize,
    pub depth: usize,
}

const MOST: usize = 20_000;
/// A file larger than this has no outline.
pub const LARGE: usize = 30 << 20;

pub fn read(lang: &Lang, text: &str, stop: &AtomicBool) -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    if text.len() > LARGE {
        return out;
    }
    for rule in lang.outline() {
        for (n, c) in rule.re.captures_iter(text).enumerate() {
            let Ok(c) = c else { break };
            if n % 256 == 0 && stop.load(Ordering::Relaxed) {
                return vec![];
            }
            let whole = c.get(0).unwrap();
            let mut title = if rule.template.is_empty() { whole.as_str().to_string() } else { String::new() };
            c.expand(&rule.template, &mut title);
            let lead: usize = title.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum();
            let marks = title.trim_start().bytes().take_while(|b| *b == b'#').count();
            let heads = lang.engine == Engine::Markdown && marks > 0;
            let (depth, name) = if heads { ((marks - 1) * 2, title.trim_start().trim_start_matches('#')) } else { (lead, title.as_str()) };
            let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() && rule.kind != "separator" {
                continue;
            }
            // From the first letter, not from the spaces before it.
            let start = whole.start() + whole.as_str().len() - whole.as_str().trim_start().len();
            let end = whole.start() + whole.as_str().trim_end().len();
            out.push(Item { kind: if heads { "heading".into() } else { rule.kind.clone() }, title: name, start, end: end.max(start), depth });
            if out.len() >= MOST {
                break;
            }
        }
    }
    out.sort_by_key(|i| (i.start, std::cmp::Reverse(i.end)));
    out.dedup_by(|b, a| b.start == a.start);
    // Spaces to steps: each deeper than the one it is under.
    let mut over: Vec<usize> = vec![];
    for i in &mut out {
        while over.last().is_some_and(|d| *d >= i.depth) {
            over.pop();
        }
        let d = i.depth;
        i.depth = over.len();
        over.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang;

    #[test]
    fn files() {
        let o = |l: &str, t: &str| read(&lang::get(lang::by_name(l).unwrap()), t, &AtomicBool::new(false)).into_iter().map(|i| format!("{}{}", "-".repeat(i.depth), i.title)).collect::<Vec<_>>();
        assert_eq!(o("Rust", "pub struct A;\nimpl A {\n    pub fn go(&self) {}\n}\nfn b() {}"), ["A", "impl A", "-go", "b"]);
        assert_eq!(o("Markdown", "# A\n\n## B\n#### C\n## D"), ["A", "-B", "--C", "-D"]);
        assert_eq!(o("Python", "class A:\n    def b(self):\n        pass\n\ndef c(): pass"), ["A", "-b", "c"]);
    }
}
