//! One field and a list under it: commands, files, symbols, lines.

use visionaire_text::encoding;
use visionaire_text::extra;
use visionaire_text::lang;

use crate::commands;
use crate::model::{Model, Palette, PaletteRow};
use crate::run::state;
use crate::tr::{t, tf};

/// How well letters fit into a name, and which of its letters they are.
pub fn fits(query: &str, name: &str) -> Option<(i32, Vec<u32>)> {
    let n: Vec<char> = name.chars().collect();
    let low: Vec<char> = n.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some((0, vec![]));
    }
    let start = |i: usize| i == 0 || !n[i - 1].is_alphanumeric() || (n[i].is_uppercase() && n[i - 1].is_lowercase());
    // A whole piece is better than letters here and there.
    let whole = low.windows(q.len()).enumerate().filter(|(_, w)| *w == &q[..]).map(|(i, _)| i).max_by_key(|i| (start(*i), std::cmp::Reverse(*i)));
    if let Some(i) = whole {
        let score = 1000 + if start(i) { 500 } else { 0 } - i as i32 - n.len() as i32 / 4;
        return Some((score, (i as u32..(i + q.len()) as u32).collect()));
    }
    let (mut at, mut score, mut hits) = (0, 0, vec![]);
    for (k, c) in q.iter().enumerate() {
        let next = (at..low.len()).filter(|i| low[*i] == *c);
        // The start of a word is taken before a nearer letter, if the rest fits.
        let first = next.clone().next()?;
        let rest = |from: usize| q[k + 1..].iter().try_fold(from, |a, c| (a..low.len()).find(|i| low[*i] == *c).map(|i| i + 1)).is_some();
        let i = next.take(200).find(|i| start(*i) && rest(*i + 1)).filter(|_| !hits.last().is_some_and(|h| *h as usize + 1 == first)).unwrap_or(first);
        score += if start(i) { 20 } else { 1 } + if hits.last().is_some_and(|h| *h as usize + 1 == i) { 15 } else { 0 };
        hits.push(i as u32);
        at = i + 1;
    }
    Some((score - n.len() as i32 / 4, hits))
}

fn best(rows: Vec<PaletteRow>, query: &str, most: usize) -> Vec<PaletteRow> {
    let mut out: Vec<(i32, usize, PaletteRow)> = rows
        .into_iter()
        .enumerate()
        .filter_map(|(i, mut r)| {
            let (score, hits) = match fits(query, &r.title) {
                Some(f) => f,
                // The menu it is in counts too, but less; and so does the English name.
                None => {
                    let menu = fits(query, &format!("{} {}", r.detail, r.title));
                    let english = || commands::all().iter().find(|c| !r.id.is_empty() && c.id == r.id).and_then(|c| fits(query, c.title));
                    (menu.or_else(english)?.0 - 500, vec![])
                }
            };
            r.hits = hits;
            Some((score, i, r))
        })
        .collect();
    out.sort_by_key(|o| (-o.0, o.1));
    out.truncate(most);
    out.into_iter().map(|o| o.2).collect()
}

pub fn open(m: &mut Model, window: u32, mode: &str, query: &str) {
    if let Some(w) = m.window_mut(window) {
        w.palette = Some(Palette { mode: mode.into(), query: query.into(), ..Palette::default() });
    }
    refresh(m, window);
}

pub fn refresh(m: &mut Model, window: u32) {
    let Some((mode, query)) = m.window(window).and_then(|w| w.palette.as_ref()).map(|p| (p.mode.clone(), p.query.clone())) else { return };
    let rows = rows(m, window, &mode, &query);
    if let Some(p) = m.window_mut(window).and_then(|w| w.palette.as_mut()) {
        p.picked = p.picked.min(rows.len().saturating_sub(1));
        p.rows = rows;
    }
}

fn row(title: String, detail: String, id: &str, arg: String) -> PaletteRow {
    PaletteRow { title, detail, id: id.into(), arg, ..PaletteRow::default() }
}

fn rows(m: &Model, window: u32, mode: &str, query: &str) -> Vec<PaletteRow> {
    let Some(w) = m.window(window) else { return vec![] };
    let view = w.view();
    let doc = view.and_then(|v| m.doc_of(v));
    match mode {
        "commands" => {
            let mut out = vec![];
            for (i, c) in commands::all().iter().enumerate() {
                if c.id.is_empty() || c.id == "palette.commands" {
                    continue;
                }
                let (enabled, on) = state(m, window, c.id);
                if enabled {
                    let path: Vec<String> = commands::path(i).iter().map(|p| t(p)).collect();
                    let key = m.settings.keys.get(c.id).cloned().unwrap_or_else(|| c.key.into());
                    out.push(PaletteRow { key, on, ..row(t(c.title), path.join(" › "), c.id, String::new()) });
                }
            }
            for s in &m.settings.snippets {
                if !s.name.is_empty() {
                    out.push(row(s.name.clone(), t("Snippets"), "snippet", s.name.clone()));
                }
            }
            for s in m.scripts.iter().filter(|s| !s.dir) {
                out.push(PaletteRow { key: s.key.clone(), ..row(s.name.clone(), t("Scripts"), "script", s.path.display().to_string()) });
            }
            for l in lang::all() {
                out.push(row(crate::state::syntax_name(&l.name), t("Syntax"), "doc.syntax", l.name));
            }
            best(out, query, if query.is_empty() { 1000 } else { 100 })
        }
        "files" => {
            let mut out: Vec<PaletteRow> = vec![];
            let root = w.folder.clone();
            for d in m.docs.values().filter(|d| Some(d.id) != doc.map(|d| d.id)) {
                if let Some(p) = &d.path {
                    out.push(row(d.name(), short(p.parent(), root.as_deref()), "file.open-path", p.display().to_string()));
                }
            }
            for r in &m.settings.recent {
                let p = std::path::Path::new(r);
                if !out.iter().any(|o| o.arg == *r) && doc.is_none_or(|d| d.path.as_deref() != Some(p)) {
                    out.push(row(p.file_name().unwrap_or_default().to_string_lossy().into_owned(), short(p.parent(), root.as_deref()), "file.open-path", r.clone()));
                }
            }
            if query.is_empty() {
                return out;
            }
            // Of many thousands only those that fit are made to rows.
            let known: std::collections::HashSet<String> = out.iter().map(|o| o.arg.clone()).collect();
            let more = w.files.iter().filter(|p| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                fits(query, &name).is_some() || (query.contains('/') && fits(query, &p.to_string_lossy()).is_some())
            });
            for p in more.take(5000) {
                let s = p.display().to_string();
                if !known.contains(&s) {
                    out.push(row(p.file_name().unwrap_or_default().to_string_lossy().into_owned(), short(p.parent(), root.as_deref()), "file.open-path", s));
                }
            }
            best(out, query, 200)
        }
        "symbols" => {
            let Some(d) = doc else { return vec![] };
            let out = d.outline.iter().filter(|i| i.kind != "separator").map(|i| {
                let line = d.doc.text.line_of(i.start) + 1;
                row(i.title.clone(), line.to_string(), "find.symbol", i.start.to_string())
            });
            best(out.collect(), query, 1000)
        }
        "line" => {
            let Some(d) = doc else { return vec![] };
            let mut n = query.split([':', ',']).map(|x| x.trim());
            let lines = d.doc.text.lines() as i64;
            let Some(line) = n.next().and_then(|x| x.parse::<i64>().ok()) else {
                return vec![PaletteRow { title: tf("A line from 1 to {}", &[&lines.to_string()]), ..PaletteRow::default() }];
            };
            // -1 is the last line.
            let line = if line < 0 { lines + 1 + line } else { line }.clamp(1, lines);
            let column = n.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(1);
            let text: String = d.doc.line_text(line as usize - 1).trim().chars().take(80).collect();
            vec![row(tf("Line {}", &[&line.to_string()]), text, "find.go", format!("{line}:{column}"))]
        }
        "unicode" => {
            let hex = query.trim().trim_start_matches("U+").trim_start_matches("u+").trim_start_matches("0x");
            match u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                Some(c) => vec![row(c.to_string(), format!("U+{:04X}", c as u32), "edit.insert", c.to_string())],
                None => vec![PaletteRow { title: t("The number of a letter, like 1F600"), ..PaletteRow::default() }],
            }
        }
        "surround" => {
            if query.is_empty() {
                return vec![PaletteRow { title: t("What goes around: <b>|</b>, or one sign"), ..PaletteRow::default() }];
            }
            let (a, b) = query.split_once('|').unwrap_or((query, query));
            let some = view.map(|v| m.selected(v)).unwrap_or_default();
            let some: String = some.chars().take(40).collect();
            vec![row(format!("{a}{}{b}", if some.is_empty() { "…" } else { &some }), String::new(), "surround", if query.contains('|') { query.into() } else { format!("{query}|{query}") })]
        }
        "syntax" => {
            let now = doc.map(|d| d.doc.lang.name().to_string());
            best(lang::all().into_iter().map(|l| PaletteRow { on: Some(&l.name) == now.as_ref(), ..row(crate::state::syntax_name(&l.name), String::new(), "doc.syntax", l.name) }).collect(), query, 1000)
        }
        "encoding" => {
            let now = doc.map(|d| d.encoding.id);
            best(encoding::all().iter().map(|e| PaletteRow { on: Some(e.id) == now, ..row(t(e.title), String::new(), "doc.encoding", e.id.into()) }).collect(), query, 1000)
        }
        "complete" => {
            let (Some(v), Some(d)) = (view, doc) else { return vec![] };
            let at = m.views[&v].view.main_sel().head;
            let (_, words) = extra::complete(&d.doc.text, &d.doc.lang, at, m.settings.complete_text, m.settings.complete_lang);
            words.into_iter().map(|w| row(w.clone(), String::new(), "edit.complete-with", w)).collect()
        }
        _ => vec![],
    }
}

/// A folder's path, from the open folder or from home.
pub fn short(p: Option<&std::path::Path>, root: Option<&std::path::Path>) -> String {
    let Some(p) = p else { return String::new() };
    if let Some(r) = root
        && let Ok(s) = p.strip_prefix(r)
    {
        return s.display().to_string();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    match p.strip_prefix(&home) {
        Ok(s) if !home.is_empty() => format!("~/{}", s.display()),
        _ => p.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting() {
        let s = |q, n| fits(q, n).map(|f| f.0).unwrap_or(-1);
        assert!(s("save", "Save As…") > s("save", "Don't Save"));
        assert!(s("sa", "Select All") > s("sa", "Uppercase a"));
        assert_eq!(fits("sa", "Select All").unwrap().1, [0, 7]);
        assert_eq!(fits("mdl", "model.rs").unwrap().1, [0, 2, 4]);
        assert!(fits("xyz", "Save").is_none());
    }
}
