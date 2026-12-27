//! What each command does, and when it can be done.

use std::path::{Path, PathBuf};

use crux_core::{Command, render::render};
use visionaire_text::doc::{Change, Eol, Group, Sel, map};
use visionaire_text::edit::{self, Edit, SortBy};
use visionaire_text::encoding;
use visionaire_text::extra;
use visionaire_text::find::{self, Finder, Query};
use visionaire_text::fold;
use visionaire_text::lang::{self, LangId};
use visionaire_text::pair;
use visionaire_text::view;
use visionaire_text::words;

use crate::app::*;
use crate::commands;
use crate::effects::*;
use crate::model::*;
use crate::palette;
use crate::tr::{t, tf, tn};

const THEMES: [&str; 7] = ["facets", "pine", "ice", "paper", "graphite", "night", "contrast"];

pub fn themes() -> &'static [&'static str] {
    &THEMES
}

fn perform(window: u32, what: &str, arg: &str) -> Cmd {
    shell(ShellOp::Perform { window, what: what.into(), arg: arg.into() })
}

/// Whether a command can be done now, and whether it has a mark.
pub fn state(m: &Model, window: u32, full: &str) -> (bool, bool) {
    let (id, arg) = full.split_once(' ').unwrap_or((full, ""));
    let w = m.window(window);
    let v = w.and_then(|w| w.view());
    let p = v.and_then(|v| m.views.get(&v));
    let d = p.and_then(|p| m.docs.get(&p.doc));
    let (Some(w), Some(p), Some(d)) = (w, p, d) else {
        return (matches!(id, "file.new" | "file.new-window" | "file.open" | "file.open-folder" | "file.reopen" | "file.open-path" | "file.import-settings" | "file.export-settings" | "app.quit" | "shell.console" | "set.theme"), false);
    };
    let some = p.view.sels.iter().any(|s| !s.is_caret());
    let edits = d.can_edit();
    let on = |b: bool| (true, b);
    match id {
        "file.close-others" => (w.tabs.len() > 1, false),
        "file.reopen" => (!m.closed.is_empty(), false),
        "file.revert" => (d.path.is_some() && d.is_changed(), false),
        "file.reveal" | "file.copy-path" | "shell.share" => (d.path.is_some(), false),
        "edit.undo" => (edits && d.doc.can_undo(), false),
        "edit.redo" => (edits && d.doc.can_redo(), false),
        "edit.cut" | "edit.delete" => (edits && some, false),
        "edit.copy" | "edit.copy-style" | "find.use" | "find.use-replace" | "select.split" => (some, false),
        "edit.paste" | "edit.paste-exactly" | "edit.complete" => (edits, false),
        "select.one" => (p.view.sels.len() > 1, false),
        "view.files" => (true, w.side == "files"),
        "view.folder-find" => (true, w.side == "find"),
        "view.sidebar" => (true, !w.side.is_empty()),
        "view.inspector" => (true, !w.inspector.is_empty()),
        "view.inspector-info" => (true, w.inspector == "info"),
        "view.inspector-outline" => (true, w.inspector == "outline"),
        "view.inspector-warnings" => (true, w.inspector == "warnings"),
        "view.split-close" | "view.split-next" | "view.split-prev" => (w.tab().is_some_and(|t| t.panes.len() > 1), false),
        "fold.unfold" | "fold.none" => (!p.view.folds.is_empty(), false),
        "text.comment" | "text.comment-line" | "text.comment-block" | "text.uncomment" => {
            let f = &d.doc.lang.file;
            (edits && !(f.line.is_empty() && f.lead.is_empty() && f.block.is_empty()), false)
        }
        "doc.mono" => on(d.mode.mono),
        "doc.standard" => on(!d.mode.mono),
        "doc.wrap" => on(d.mode.wrap),
        "doc.spell" => on(d.mode.spell),
        "doc.tab" => on(arg.parse() == Ok(d.mode.style.tab)),
        "doc.spaces" => on(d.mode.style.spaces),
        "doc.lock" => on(d.locked),
        "doc.eol" => on(Eol::named(arg) == Some(d.doc.eol)),
        "doc.encoding" => on(arg == d.encoding.id),
        "doc.syntax" => on(arg == d.doc.lang.name()),
        "doc.reinterpret" => (d.path.is_some(), arg == d.encoding.id),
        "set.theme" => on(m.settings.theme == arg),
        "set" => (true, false),
        _ if id.starts_with("set.") => on(m.settings.get(&id[4..]).as_bool().unwrap_or(false)),
        "find.next" | "find.prev" | "find.select-all" | "find.replace-next" => (!m.find.text.is_empty(), false),
        "find.replace" | "find.replace-all" => (edits && !m.find.text.is_empty(), false),
        "find.highlight" => (!m.find.text.is_empty() && !m.highlight, false),
        "find.unhighlight" => (m.highlight, false),
        "find.symbol-next" | "find.symbol-prev" => (!d.outline.is_empty(), false),
        "tab.next" | "tab.prev" | "tab.detach" => (w.tabs.len() > 1, false),
        "tab.merge" => (m.windows.len() > 1, false),
        "surround" | "snippet" | "edit.insert" | "shell.color" | "shell.sort" | "palette.surround" => (edits, false),
        _ if id.starts_with("text.") || id.starts_with("lines.") || id.starts_with("transform.") => (edits, false),
        _ => (true, false),
    }
}

pub fn set_lang(m: &mut Model, doc: u32, l: LangId) {
    let Some(d) = m.docs.get_mut(&doc) else { return };
    d.doc.set_lang(l);
    d.outline.clear();
    d.read_revision = u64::MAX;
    let new = m.settings.mode(&d.doc.lang.file);
    let old = std::mem::replace(&mut d.mode, new);
    if d.path.is_some() || !d.doc.text.is_empty() {
        d.mode.style = old.style;
    }
    for p in m.views.values_mut().filter(|p| p.doc == doc) {
        p.view.unfold_all();
    }
    m.reflow(doc);
}

pub fn run(m: &mut Model, window: u32, full: &str, arg: &str) -> Cmd {
    // `surround (|)`: what follows the name is its argument.
    let (id, own) = full.split_once(' ').unwrap_or((full, ""));
    let arg = if arg.is_empty() { own } else { arg };
    let known = commands::all().iter().any(|c| c.id == full);
    if known && !state(m, window, full).0 {
        return shell(ShellOp::Beep);
    }
    let window = m.window(window).map_or(0, |w| w.id);
    if let Some(what) = id.strip_prefix("shell.") {
        return perform(window, what, arg);
    }
    if let Some(mode) = id.strip_prefix("palette.") {
        return palette_run(m, window, mode, arg);
    }
    if let Some(key) = id.strip_prefix("set.") {
        let new = if key == "theme" { arg.into() } else { (!m.settings.get(key).as_bool().unwrap_or(false)).into() };
        m.settings.set(key, new);
        return settings_changed(m, key);
    }
    match id {
        "app.quit" => return quit(m),
        "app.quit-now" => {
            m.quitting = true;
            let unsaved = std::mem::replace(&mut m.settings.keep_unsaved, false);
            let c = crate::session::keep(m);
            m.settings.keep_unsaved = unsaved;
            return both(c, shell(ShellOp::Quit));
        }
        // These need the pasteboard, or the screen.
        "edit.paste" | "edit.paste-exactly" | "edit.copy-style" => return perform(window, &id[5..], ""),
        "file.quick" => return palette_run(m, window, "files", ""),
        "file.new" => return new_tab(m, window),
        "file.new-window" => return new_window(m),
        "file.open" => return open_panel(window, false),
        "file.open-folder" => return open_panel(window, true),
        "file.open-path" => {
            let p = PathBuf::from(arg);
            return both(palette_close(m, window), if p.is_dir() { open_folder(m, window, p) } else { open(m, window, p, None, false) });
        }
        "file.reopen" => {
            let Some(c) = m.closed.pop() else { return done() };
            return open(m, window, c.path, None, false);
        }
        "file.import-settings" => {
            return Command::new(move |ctx| async move {
                let op = ShellOp::OpenPanel { window, folders: false, dir: String::new(), title: t("Import Settings"), kinds: vec!["json".into()] };
                if let Answer::Paths(p) = ctx.request_from_shell(op).await
                    && let Some(p) = p.first()
                {
                    let out = ctx.request_from_shell(DiskOp::ReadText { path: p.into() }).await;
                    ctx.send_event(Event::Imported(out));
                }
            });
        }
        "file.export-settings" => {
            let text = m.settings.write();
            return Command::new(move |ctx| async move {
                if let Answer::Paths(p) = ctx.request_from_shell(ShellOp::SavePanel { window, name: "Visionaire Settings.json".into(), dir: String::new() }).await
                    && let Some(p) = p.first()
                {
                    let out = ctx.request_from_shell(DiskOp::WriteText { path: p.into(), text }).await;
                    ctx.send_event(Event::Failed { window, title: t("Can't export the settings"), out });
                }
            });
        }
        // `key=value`, the value as JSON
        "set" => {
            let Some((key, v)) = arg.split_once('=') else { return done() };
            let Ok(v) = serde_json::from_str(v) else { return shell(ShellOp::Beep) };
            if !m.settings.set(key, v) {
                return shell(ShellOp::Beep);
            }
            return settings_changed(m, key);
        }
        "window.front" => {
            if m.front != window {
                m.front = window;
            }
            return done();
        }
        "window.frame" => {
            if let Some(w) = m.window_mut(window) {
                w.frame = arg.into();
            }
            return keep_soon(m);
        }
        "window.close" => return close_window(m, window, false),
        "tab.merge" => {
            let Some(to) = m.windows.iter().position(|w| w.id == window) else { return done() };
            let mut c = done();
            let mut moved = vec![];
            for (i, w) in m.windows.iter_mut().enumerate() {
                if i != to {
                    moved.append(&mut w.tabs);
                    c = both(c, shell(ShellOp::CloseWindow { window: w.id }));
                }
            }
            m.windows[to].tabs.extend(moved);
            m.windows.retain(|w| w.id == window);
            m.front = window;
            return c.and(watch(m)).and(keep_soon(m)).and(render());
        }
        _ => {}
    }
    let Some(w) = m.windows.iter().position(|w| w.id == window) else { return done() };
    let Some(tab) = m.windows[w].tab().map(|t| t.id) else { return done() };
    let Some(view) = m.windows[w].view() else { return done() };
    let doc = m.views[&view].doc;
    let number = arg.parse::<usize>().ok();

    if let Some(name) = id.strip_prefix("transform.") {
        let Some(f) = words::by_name(name) else { return done() };
        return changed(m, view, |m| m.edit(view, Group::Other, |on, _, _| on.transform(f)));
    }
    if id.starts_with("text.") || id.starts_with("lines.") {
        return edit_run(m, view, id, arg);
    }
    if id.starts_with("find.") {
        return find_run(m, window, view, id, arg);
    }
    if id.starts_with("tree.") {
        return tree_run(m, window, id, arg);
    }

    match id {
        // ----- files
        "file.close" => close_tab(m, tab, false),
        "file.close-tab" => close_tab(m, number.map_or(tab, |n| n as u32), false),
        "file.close-window" => close_window(m, window, false),
        "file.close-others" => {
            let keep = number.map_or(tab, |n| n as u32);
            let others: Vec<u32> = m.windows[w].tabs.iter().map(|t| t.id).filter(|t| *t != keep).collect();
            others.into_iter().fold(done(), |c, t| both(c, close_tab(m, t, false)))
        }
        "file.save" => save(m, doc, None, false, Then::Nothing),
        "file.save-as" => {
            let d = &m.docs[&doc];
            let dir = d.path.as_ref().and_then(|p| p.parent()).or(m.windows[w].folder.as_deref()).map_or(String::new(), |p| p.display().to_string());
            save_as(window, doc, d.name(), dir, Then::Nothing)
        }
        "file.save-all" => {
            let all: Vec<u32> = m.docs.values().filter(|d| d.is_changed()).map(|d| d.id).collect();
            all.into_iter().fold(done(), |c, d| both(c, save(m, d, None, false, Then::Nothing)))
        }
        "file.revert" => ask(window, tf("Go back to the saved {}?", &[&m.docs[&doc].name()]), t("Changes since then can still be undone."), &["Revert", "Cancel"], None, move |n| (n == 0).then(|| Event::Command { window, id: "file.reload".into(), arg: doc.to_string() })),
        "file.reload" => reload(m, number.map_or(doc, |n| n as u32), None),
        "file.reveal" => m.docs[&doc].path.as_ref().map_or(done(), |p| shell(ShellOp::Reveal { path: p.display().to_string() })),
        "file.copy-path" => m.docs[&doc].path.as_ref().map_or(done(), |p| both(shell(ShellOp::Copy { text: p.display().to_string() }), toast(window, t("Path copied")))),

        // ----- editing
        "edit.undo" | "edit.redo" => changed(m, view, |m| m.undo(view, id == "edit.redo")),
        "edit.cut" => {
            let text = m.selected(view);
            both(shell(ShellOp::Copy { text }), run(m, window, "edit.delete", ""))
        }
        "edit.copy" => shell(ShellOp::Copy { text: m.selected(view) }),
        "edit.delete" => changed(m, view, |m| m.edit(view, Group::Other, |on, _, _| on.insert(""))),
        "edit.insert" => {
            let arg = arg.to_string();
            both(palette_close(m, window), changed(m, view, |m| m.edit(view, Group::Other, |on, _, _| on.insert(&arg))))
        }
        "edit.select-all" | "select.line" | "select.word" | "select.brackets" | "select.next-same" | "select.all-same" | "select.column-up" | "select.column-down" | "select.split" | "select.one" => select_run(m, view, id),
        "edit.complete" => {
            palette::open(m, window, "complete", "");
            if m.windows[w].palette.as_ref().is_some_and(|p| p.rows.is_empty()) {
                m.windows[w].palette = None;
                return if arg == "auto" { render() } else { both(shell(ShellOp::Beep), render()) };
            }
            render()
        }
        "edit.complete-with" => {
            let word = arg.to_string();
            let c = palette_close(m, window);
            let at = m.views[&view].view.main_sel().head;
            let d = &m.docs[&doc];
            let (r, _) = extra::complete(&d.doc.text, &d.doc.lang, at, false, false);
            let r = if r.is_empty() { at..at } else { r };
            let len = r.len();
            both(
                c,
                changed(m, view, |m| {
                    m.edit(view, Group::Other, |on, _, _| {
                        // Every caret has the same letters before it, or gets the word as it is.
                        let typed = on.doc.text.slice(r.clone()).into_owned();
                        let changes: Vec<Change> = on
                            .sels
                            .iter()
                            .map(|s| {
                                let h = s.range().start;
                                let from = h.saturating_sub(len);
                                let same = on.doc.text.clamp(from) == from && on.doc.text.slice(from..h) == typed.as_str();
                                Change::new(if same { from } else { h }..s.range().end, word.as_str())
                            })
                            .collect();
                        let sels = on.sels.iter().map(|s| Sel::caret(map(&changes, s.range().end, true))).collect();
                        Edit { changes, sels, main: on.main, closers: vec![] }
                    })
                }),
            )
        }
        "surround" => {
            let (a, b) = arg.split_once('|').unwrap_or((arg, arg));
            let (a, b) = (a.to_string(), b.to_string());
            both(
                palette_close(m, window),
                changed(m, view, |m| {
                    // Without a selection it is the word at the caret.
                    let (d, p) = m.pair(view).unwrap();
                    if p.view.sels.iter().all(|s| s.is_caret()) {
                        let sels = p.view.sels.iter().map(|s| { let r = view::word_at(&d.doc, s.head); Sel::new(r.start, r.end) }).collect();
                        p.view.select(&d.doc, sels, usize::MAX);
                    }
                    m.edit(view, Group::Other, |on, _, _| on.surround(&a, &b))
                }),
            )
        }
        "snippet" => {
            let Some(s) = m.settings.snippets.iter().find(|s| s.name == arg).cloned() else { return done() };
            both(palette_close(m, window), changed(m, view, |m| snippet(m, view, &s.text, &[])))
        }
        // `row x path`: a file dropped on the text
        "drop-file" => {
            // Row, place in it, size of the picture as `20x10`, path.
            let mut p = arg.splitn(4, ' ');
            let (Some(row), Some(x), Some(size), Some(path)) = (p.next().and_then(|x| x.parse::<u64>().ok()), p.next().and_then(|x| x.parse::<f32>().ok()), p.next(), p.next()) else { return done() };
            drop_file(m, view, row, x, size, Path::new(path))
        }

        // ----- folding
        "fold.at" => {
            // The line; with `all` everything in it too.
            let mut p = arg.split(' ');
            let Some(line) = p.next().and_then(|x| x.parse().ok()) else { return done() };
            let all = p.next().is_some();
            let (d, p) = m.pair(view).unwrap();
            if p.view.is_folded(line) {
                p.view.unfold(line);
            } else if let Some(f) = fold::at(&d.doc, line) {
                if all {
                    for (g, _) in fold::all(&d.doc).into_iter().filter(|(g, _)| g.line > f.line && g.last <= f.last) {
                        p.view.fold(&d.doc, g);
                    }
                }
                p.view.fold(&d.doc, f);
            }
            both(render(), keep_soon(m))
        }
        "fold.fold" => {
            let (d, p) = m.pair(view).unwrap();
            let line = d.doc.text.line_of(p.view.main_sel().head);
            // This line's own fold, or the nearest that holds it.
            let f = fold::at(&d.doc, line).filter(|_| !p.view.is_folded(line)).or_else(|| fold::all(&d.doc).into_iter().map(|f| f.0).filter(|f| f.line < line && line <= f.last && !p.view.is_folded(f.line)).max_by_key(|f| f.line));
            let Some(f) = f else { return shell(ShellOp::Beep) };
            p.view.fold(&d.doc, f);
            both(show(view), keep_soon(m))
        }
        "fold.unfold" => {
            let (d, p) = m.pair(view).unwrap();
            let line = d.doc.text.line_of(p.view.main_sel().head);
            if !p.view.unfold(line) {
                return shell(ShellOp::Beep);
            }
            both(show(view), keep_soon(m))
        }
        "fold.all" | "fold.level" | "fold.comments" | "fold.none" => {
            let (d, p) = m.pair(view).unwrap();
            let all = if id == "fold.none" { vec![] } else { fold::all(&d.doc) };
            let level = number.unwrap_or(1).max(1);
            let folds: Vec<_> = all
                .into_iter()
                .filter(|(f, depth)| match id {
                    "fold.level" => depth + 1 == level,
                    "fold.comments" => {
                        let l = d.doc.line_text(f.line);
                        let at = d.doc.text.line_start(f.line) + l.len() - l.trim_start().len();
                        pair::kind_at(&d.doc, at) == visionaire_text::lex::Kind::Comment
                    }
                    _ => true,
                })
                .map(|f| f.0)
                .collect();
            p.view.fold_many(&d.doc, folds.into_iter());
            both(show(view), keep_soon(m))
        }

        // ----- what is shown
        "view.files" | "view.folder-find" => {
            let side = if id == "view.files" { "files" } else { "find" };
            let x = &mut m.windows[w];
            x.side = if x.side == side && arg != "show" { String::new() } else { side.into() };
            if !x.side.is_empty() {
                x.last_side = side.into();
                if x.folder.is_none() {
                    // Nothing to browse yet: the folder of this file is a good one.
                    let near = m.docs[&doc].path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
                    if let Some(f) = near {
                        m.windows[w].folder = Some(f.clone());
                        return list(window, f).and(files(m, window)).and(keep_soon(m)).and(render());
                    }
                }
                if side == "find" {
                    return both(render(), perform(window, "focus", "folder-find"));
                }
            }
            both(render(), keep_soon(m))
        }
        "view.sidebar" => {
            let x = &mut m.windows[w];
            if x.side.is_empty() {
                let last = x.last_side.clone();
                return run(m, window, if last == "find" { "view.folder-find" } else { "view.files" }, "show");
            }
            x.last_side = std::mem::take(&mut x.side);
            both(render(), keep_soon(m))
        }
        "view.inspector" => {
            let x = &mut m.windows[w];
            if x.inspector.is_empty() { x.inspector = x.last_inspector.clone() } else { x.last_inspector = std::mem::take(&mut x.inspector) }
            both(render(), keep_soon(m))
        }
        "view.inspector-info" | "view.inspector-outline" | "view.inspector-warnings" => {
            let x = &mut m.windows[w];
            x.inspector = id["view.inspector-".len()..].into();
            x.last_inspector = x.inspector.clone();
            both(render(), keep_soon(m))
        }
        "view.split" | "view.split-down" => {
            let new = m.add_view(doc, m.views[&view].width);
            let (sels, top, folds) = { let p = &m.views[&view]; (p.view.sels.clone(), p.top, p.view.folds.clone()) };
            let (d, p) = m.pair(new).unwrap();
            p.view.fold_many(&d.doc, folds.into_iter());
            p.view.select(&d.doc, sels, usize::MAX);
            p.top = top;
            let t = m.windows[w].tabs.iter_mut().find(|t| t.id == tab).unwrap();
            t.vertical = id == "view.split-down";
            t.panes.insert(t.active + 1, new);
            t.active += 1;
            both(render(), keep_soon(m))
        }
        "view.split-close" => {
            let t = m.windows[w].tabs.iter_mut().find(|t| t.id == tab).unwrap();
            let gone = t.panes.remove(t.active);
            t.active = t.active.saturating_sub(1);
            m.views.remove(&gone);
            both(render(), keep_soon(m))
        }
        "view.split-next" | "view.split-prev" => {
            let t = m.windows[w].tabs.iter_mut().find(|t| t.id == tab).unwrap();
            let n = t.panes.len();
            t.active = (t.active + if id == "view.split-next" { 1 } else { n - 1 }) % n;
            render()
        }
        "view.focus" => {
            let Some(v) = number.map(|n| n as u32) else { return done() };
            if let Some((w, t)) = m.place(v) {
                let t = &mut m.windows[w].tabs[t];
                let i = t.panes.iter().position(|p| *p == v).unwrap();
                if t.active != i {
                    t.active = i;
                    return render();
                }
            }
            done()
        }

        // ----- this document
        "doc.mono" | "doc.standard" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.mode.mono = id == "doc.mono";
            d.own.insert("mono");
            m.reflow(doc);
            render()
        }
        "doc.wrap" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.mode.wrap = !d.mode.wrap;
            d.own.insert("wrap");
            m.reflow(doc);
            show(view)
        }
        "doc.spell" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.mode.spell = !d.mode.spell;
            d.own.insert("spell");
            render()
        }
        "doc.tab" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.mode.style.tab = number.unwrap_or(4).clamp(1, 16);
            d.own.insert("style");
            m.reflow(doc);
            render()
        }
        "doc.spaces" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.mode.style.spaces = !d.mode.style.spaces;
            d.own.insert("style");
            render()
        }
        "doc.lock" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.locked = !d.locked;
            render()
        }
        // All of it at once, for AppleScript.
        "doc.text" => {
            if !m.docs[&doc].can_edit() {
                return shell(ShellOp::Beep);
            }
            m.replace_all_text(doc, arg);
            both(settle_soon(m), show(view))
        }
        "doc.syntax" => {
            let c = palette_close(m, window);
            if let Some(l) = lang::by_name(arg) {
                set_lang(m, doc, l);
            }
            c.and(settle_soon(m)).and(render())
        }
        "format.relex" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.doc.relex();
            d.read_revision = u64::MAX;
            m.reflow(doc);
            both(settle_soon(m), render())
        }
        "doc.eol" => {
            let Some(eol) = Eol::named(arg) else { return done() };
            let d = m.docs.get_mut(&doc).unwrap();
            if !d.can_edit() {
                return shell(ShellOp::Beep);
            }
            d.doc.eol = eol;
            let changes = extra::convert_eols(&d.doc.text, eol);
            d.eols.clear();
            if changes.is_empty() {
                return render();
            }
            changed(m, view, |m| {
                let sels: Vec<Sel> = m.views[&view].view.sels.iter().map(|s| Sel::new(map(&changes, s.anchor, false), map(&changes, s.head, false))).collect();
                m.apply(view, Edit { changes, sels, main: 0, closers: vec![] }, Group::Other)
            })
        }
        "doc.encoding" => {
            let c = palette_close(m, window);
            let Some(e) = encoding::named(arg) else { return c };
            let d = m.docs.get_mut(&doc).unwrap();
            if d.encoding == e {
                return both(c, render());
            }
            d.encoding = e;
            if !e.is_unicode() {
                d.bom = false;
            }
            d.missing = e.missing(&d.doc.text, 1000);
            if d.path.is_some() {
                d.doc.mark_changed();
            }
            let n = d.missing.len();
            let warn = if n > 0 { toast(window, format!("{}: {}", e.title, tn("{} letter it doesn't have|{} letters it doesn't have", n))) } else { done() };
            c.and(warn).and(keep_soon(m)).and(render())
        }
        "doc.bom" => {
            let d = m.docs.get_mut(&doc).unwrap();
            d.bom = !d.bom;
            d.doc.mark_changed();
            render()
        }
        "doc.encoding-save" => {
            let doc = number.map_or(doc, |n| n as u32);
            let Some(d) = m.docs.get_mut(&doc) else { return done() };
            d.encoding = encoding::utf8();
            d.missing.clear();
            save(m, doc, None, false, Then::Nothing)
        }
        "doc.reinterpret" => {
            let Some(e) = encoding::named(arg) else { return done() };
            let d = &m.docs[&doc];
            if d.is_changed() {
                let e = e.id;
                return ask(window, tf("Read {} from the disk again?", &[&d.name()]), t("Your changes that aren't saved go, but can be undone."), &["Read Again", "Cancel"], Some(0), move |n| (n == 0).then(|| Event::Command { window, id: "doc.reinterpret-now".into(), arg: e.into() }));
            }
            reload(m, doc, Some(e))
        }
        "doc.reinterpret-now" => encoding::named(arg).map_or(done(), |e| reload(m, doc, Some(e))),
        "format.bigger" | "format.smaller" | "format.actual" => {
            let mono = m.docs[&doc].mode.mono;
            let key = if mono { "mono_size" } else { "font_size" };
            let now = if mono { m.settings.mono_size } else { m.settings.font_size };
            let new = match id {
                "format.bigger" => serde_json::json!(now + 1.0),
                "format.smaller" => serde_json::json!(now - 1.0),
                _ => serde_json::Value::Null,
            };
            m.settings.set(key, new);
            settings_changed(m, key)
        }

        // ----- tabs
        "tab.pick" => {
            if let Some(i) = m.windows[w].tabs.iter().position(|t| Some(t.id as usize) == number) {
                m.windows[w].active = i;
            }
            both(settle_soon(m), render())
        }
        "tab.at" => {
            // ⌘9 is the last one, whatever its number.
            let n = m.windows[w].tabs.len();
            m.windows[w].active = match number { Some(9) => n - 1, Some(k) if k >= 1 && k <= n => k - 1, _ => return shell(ShellOp::Beep) };
            both(settle_soon(m), render())
        }
        "tab.next" | "tab.prev" => {
            let x = &mut m.windows[w];
            let n = x.tabs.len();
            x.active = (x.active + if id == "tab.next" { 1 } else { n - 1 }) % n;
            both(settle_soon(m), render())
        }
        // `tab place`: moves it in the strip
        "tab.move" => {
            let mut p = arg.split(' ').filter_map(|x| x.parse::<usize>().ok());
            let (Some(tab), Some(to)) = (p.next(), p.next()) else { return done() };
            let x = &mut m.windows[w];
            let Some(from) = x.tabs.iter().position(|t| t.id as usize == tab) else { return done() };
            let active = x.tabs[x.active].id;
            let t = x.tabs.remove(from);
            x.tabs.insert(to.min(x.tabs.len()), t);
            x.active = x.tabs.iter().position(|t| t.id == active).unwrap_or(0);
            both(keep_soon(m), render())
        }
        "tab.detach" => {
            let mut p = arg.splitn(2, ' ');
            let tab = p.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(tab);
            let frame = p.next().unwrap_or("").to_string();
            let Some(i) = m.windows[w].tabs.iter().position(|t| t.id == tab) else { return done() };
            if m.windows[w].tabs.len() < 2 {
                return done();
            }
            let t = m.windows[w].tabs.remove(i);
            let x = &mut m.windows[w];
            x.active = if x.active > i { x.active - 1 } else { x.active.min(x.tabs.len() - 1) };
            let new = m.add_window(None, frame.clone());
            m.window_mut(new).unwrap().tabs.push(t);
            shell(ShellOp::NewWindow { window: new, frame }).and(keep_soon(m)).and(render())
        }
        // `tab place`: a tab of another window comes here
        "tab.take" => {
            let mut p = arg.split(' ').filter_map(|x| x.parse::<usize>().ok());
            let (Some(tab), Some(to)) = (p.next(), p.next()) else { return done() };
            let Some((from, i)) = m.windows.iter().enumerate().find_map(|(k, x)| Some((k, x.tabs.iter().position(|t| t.id as usize == tab)?))) else { return done() };
            if from == w {
                return run(m, window, "tab.move", arg);
            }
            let t = m.windows[from].tabs.remove(i);
            let to = to.min(m.windows[w].tabs.len());
            m.windows[w].tabs.insert(to, t);
            m.windows[w].active = to;
            let mut c = done();
            if m.windows[from].tabs.is_empty() {
                let gone = m.windows.remove(from);
                c = shell(ShellOp::CloseWindow { window: gone.id });
            } else {
                let x = &mut m.windows[from];
                x.active = x.active.min(x.tabs.len() - 1);
            }
            c.and(shell(ShellOp::FocusWindow { window })).and(keep_soon(m)).and(render())
        }

        "script" => {
            let c = palette_close(m, window);
            both(c, script(m, window, view, Path::new(arg)))
        }
        "scripts.read" => disk(DiskOp::Scripts, Event::Scripts),
        "console.clear" => {
            m.console.clear();
            render()
        }
        "recent.clear" => {
            m.settings.recent.clear();
            settings_changed(m, "recent")
        }
        "sort" => {
            // JSON of how: see `shell.sort`.
            let v: serde_json::Value = serde_json::from_str(arg).unwrap_or_default();
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let b = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
            let n = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let by = SortBy {
                column: (!s("separator").is_empty()).then(|| (words::unescape(&s("separator")), n("column").max(1))),
                pattern: (!s("pattern").is_empty()).then(|| s("pattern")),
                group: n("group"),
                any_case: b("any_case"),
                numbers: b("numbers"),
                keep_first: b("keep_first"),
                down: b("down"),
            };
            let mut wrong = None;
            let c = changed(m, view, |m| {
                m.edit(view, Group::Other, |on, _, _| match on.sort_by(&by) {
                    Ok(e) => e,
                    Err(e) => {
                        wrong = Some(e);
                        Edit::default()
                    }
                })
            });
            match wrong { Some(e) => toast(window, e), None => c }
        }
        _ => {
            m.unknown.push(full.into());
            done()
        }
    }
}

fn open_panel(window: u32, folders: bool) -> Cmd {
    Command::new(move |ctx| async move {
        let op = ShellOp::OpenPanel { window, folders, dir: String::new(), title: String::new(), kinds: vec![] };
        if let Answer::Paths(p) = ctx.request_from_shell(op).await {
            let p: Vec<PathBuf> = p.into_iter().map(PathBuf::from).collect();
            let (dirs, files) = p.into_iter().partition(|p| p.is_dir());
            ctx.send_event(Event::Open { window, files, folders: dirs, at: None });
        }
    })
}

fn quit(m: &mut Model) -> Cmd {
    let changed: Vec<u32> = m.docs.values().filter(|d| d.is_changed()).map(|d| d.id).collect();
    if (!m.settings.keep_unsaved || m.settings.startup != "restore") && !changed.is_empty() && !m.quitting {
        let first = changed[0];
        let window = m.place_of_doc(first).map_or(0, |(w, _)| m.windows[w].id);
        return ask(window, tn("{} document has changes that aren't saved|{} documents have changes that aren't saved", changed.len()), t("They are lost if you don't save them."), &["Save All", "Don't Save", "Cancel"], Some(1), move |n| match n {
            0 => Some(Event::SaveTo { doc: first, path: None, lossy: false, then: Then::Quit }),
            1 => Some(Event::Command { window, id: "app.quit-now".into(), arg: String::new() }),
            _ => None,
        });
    }
    let keep = crate::session::keep(m);
    both(keep, shell(ShellOp::Quit))
}

// ----- selecting ---------------------------------------------------------------------------

fn select_run(m: &mut Model, view: u32, id: &str) -> Cmd {
    let (d, p) = m.pair(view).unwrap();
    d.doc.close_group();
    let doc = &d.doc;
    let v = &mut p.view;
    match id {
        "edit.select-all" => {
            v.select(doc, vec![Sel::new(0, doc.text.len())], 0);
            return render();
        }
        "select.line" => {
            let sels = v
                .sels
                .iter()
                .map(|s| {
                    let r = s.range();
                    let (a, b) = (doc.text.line_of(r.start), doc.text.line_of(r.end));
                    let last = doc.text.line_full(b);
                    // Said once more, it takes the next line too.
                    let end = if !r.is_empty() && r.end == last.start { r.end.max(last.end) } else { last.end };
                    Sel::new(doc.text.line_start(a), end)
                })
                .collect();
            v.select(doc, sels, usize::MAX);
        }
        "select.word" => {
            if v.sels.iter().all(|s| s.is_caret()) {
                let sels = v.sels.iter().map(|s| { let r = view::word_at(doc, s.head); Sel::new(r.start, r.end) }).collect();
                v.select(doc, sels, usize::MAX);
            } else {
                // A word is selected already: the next one like it too.
                return select_run(m, view, "select.next-same");
            }
        }
        "select.brackets" => {
            let sels = v.sels.iter().map(|s| pair::around(doc, s.range()).map_or(*s, |r| Sel::new(r.start, r.end))).collect();
            v.select(doc, sels, usize::MAX);
        }
        "select.next-same" | "select.all-same" => {
            let mut s = v.main_sel();
            if s.is_caret() {
                let r = view::word_at(doc, s.head);
                if r.is_empty() {
                    return shell(ShellOp::Beep);
                }
                s = Sel::new(r.start, r.end);
                let i = v.main;
                v.sels[i] = s;
                if id == "select.next-same" {
                    return render();
                }
            }
            let word = doc.text.slice(s.range()).into_owned();
            let text = doc.text.text();
            let all: Vec<usize> = memmem(&text, &word);
            if id == "select.all-same" {
                let main = all.iter().position(|a| *a == s.range().start).unwrap_or(0);
                v.select(doc, all.iter().map(|a| Sel::new(*a, a + word.len())).collect(), main);
            } else {
                let from = s.range().end;
                let free = |a: &&usize| !v.sels.iter().any(|x| x.range().start == **a);
                let Some(a) = all.iter().filter(|a| **a >= from).find(free).or(all.iter().find(free)) else { return shell(ShellOp::Beep) };
                let mut sels = v.sels.clone();
                sels.push(Sel::new(*a, a + word.len()));
                let main = sels.len() - 1;
                v.select(doc, sels, main);
                v.reveal(doc, *a);
            }
        }
        "select.column-up" => v.add_row(doc, false),
        "select.column-down" => v.add_row(doc, true),
        "select.split" => {
            let mut out = vec![];
            for s in &v.sels {
                let r = s.range();
                for l in doc.text.line_of(r.start)..=doc.text.line_of(r.end) {
                    let x = doc.text.line(l);
                    let (a, b) = (x.start.max(r.start), x.end.min(r.end));
                    if a < b || (a == b && l != doc.text.line_of(r.end)) {
                        out.push(Sel::new(a, b));
                    }
                }
            }
            v.select(doc, out, usize::MAX);
        }
        _ => {
            let s = v.main_sel();
            v.select(doc, vec![s], 0);
        }
    }
    show(view)
}

fn memmem(text: &str, word: &str) -> Vec<usize> {
    if word.is_empty() { vec![] } else { text.match_indices(word).map(|m| m.0).take(100_000).collect() }
}

// ----- lines and indentation ---------------------------------------------------------------

fn edit_run(m: &mut Model, view: u32, id: &str, _: &str) -> Cmd {
    let (space, at_indent, seed) = (m.settings.comment_space, m.settings.comment_at_indent, (m.time * 1000.0) as u64);
    let empty = m.settings.trim_empty;
    let c = changed(m, view, |m| {
        m.edit(view, Group::Other, |on, _, _| match id {
            "text.right" => on.shift_right(),
            "text.left" => on.shift_left(),
            "text.comment" => on.toggle_comment(space, at_indent),
            "text.comment-line" => on.comment_lines(space, at_indent),
            "text.comment-block" => on.comment_block(space, false),
            "text.uncomment" => on.uncomment(space),
            "text.to-spaces" => on.convert_indent(true),
            "text.to-tabs" => on.convert_indent(false),
            "text.trim" => on.trim(empty, false),
            "lines.up" => on.move_lines(false),
            "lines.down" => on.move_lines(true),
            "lines.sort" => on.sort(false),
            "lines.sort-down" => on.sort(true),
            "lines.reverse" => on.reverse(),
            "lines.shuffle" => on.shuffle(seed),
            "lines.unique" => on.unique(),
            "lines.duplicate" => on.duplicate(),
            "lines.delete" => on.delete_lines(),
            "lines.join" => on.join_lines(),
            _ => Edit::default(),
        })
    });
    if matches!(id, "text.to-spaces" | "text.to-tabs")
        && let Some((d, _)) = m.pair(view)
    {
        d.mode.style.spaces = id == "text.to-spaces";
        d.own.insert("style");
    }
    c
}

fn snippet(m: &mut Model, view: u32, form: &str, more: &[(&str, String)]) -> bool {
    m.edit(view, Group::Other, |on, _, _| {
        let mut changes = vec![];
        let mut sels = vec![];
        let mut moved = 0isize;
        for s in on.sels {
            let r = s.range();
            let line = on.doc.line_text(on.doc.text.line_of(r.start)).into_owned();
            let lead = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
            let (t, carets) = extra::snippet(form, &on.doc.text.slice(r.clone()), lead, on.doc.eol, more);
            let at = (r.start as isize + moved) as usize;
            sels.extend(carets.iter().map(|c| Sel::caret(at + c)));
            moved += t.len() as isize - r.len() as isize;
            changes.push(Change::new(r, t));
        }
        Edit { changes, sels, main: 0, closers: vec![] }
    })
}

/// A dropped file becomes what a snippet for its ending says, or its path.
/// What a picture becomes when nothing else is set.
fn picture(lang: &str) -> Option<&'static str> {
    match lang {
        "Markdown" => Some("![<<<FILENAME-NOSUFFIX>>>](<<<RELATIVE-PATH>>>)"),
        "HTML" => Some("<img src=\"<<<RELATIVE-PATH>>>\" alt=\"<<<FILENAME-NOSUFFIX>>>\" width=\"<<<IMAGEWIDTH>>>\" height=\"<<<IMAGEHEIGHT>>>\">"),
        _ => None,
    }
}

fn drop_file(m: &mut Model, view: u32, row: u64, x: f32, size: &str, path: &Path) -> Cmd {
    let ext = path.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
    let lang = m.doc_of(view).map_or(String::new(), |d| d.doc.lang.name().to_string());
    let form = m.settings.snippets.iter().find(|s| s.drop.split([',', ' ']).any(|e| !e.is_empty() && e.trim_start_matches('.') == ext) && (s.scope.is_empty() || s.scope == lang)).map(|s| s.text.clone());
    let (width, height) = size.split_once('x').unwrap_or_default();
    let form = form.or_else(|| picture(&lang).filter(|_| !width.is_empty()).map(str::to_string)).unwrap_or_else(|| "<<<ABSOLUTE-PATH>>>".into());
    let own = m.doc_of(view).and_then(|d| d.path.clone());
    let near = own.as_ref().and_then(|o| o.parent()).map_or(path.display().to_string(), |dir| relative(dir, path));
    let s = |x: Option<&std::ffi::OsStr>| x.map_or(String::new(), |x| x.to_string_lossy().into_owned());
    let more = [
        ("ABSOLUTE-PATH", path.display().to_string()),
        ("RELATIVE-PATH", near),
        ("FILENAME", s(path.file_name())),
        ("FILENAME-NOSUFFIX", s(path.file_stem())),
        ("FILEEXTENSION", s(path.extension())),
        ("FILEEXTENSION-LOWER", ext.clone()),
        ("FILEEXTENSION-UPPER", ext.to_uppercase()),
        ("DIRECTORY", s(path.parent().and_then(|p| p.file_name()))),
        ("IMAGEWIDTH", width.into()),
        ("IMAGEHEIGHT", height.into()),
    ];
    if let Some((d, p)) = m.pair(view) {
        let r = p.view.row_at(&d.doc, row);
        let (at, _) = p.view.at_x(&d.doc, &r, x);
        p.view.select(&d.doc, vec![Sel::caret(at)], 0);
    }
    changed(m, view, |m| snippet(m, view, &form, &more))
}

fn relative(from: &Path, to: &Path) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out: PathBuf = std::iter::repeat_n("..", a.len() - same).collect();
    out.extend(&b[same..]);
    out.display().to_string()
}

// ----- the palette ----------------------------------------------------------------------------

fn palette_close(m: &mut Model, window: u32) -> Cmd {
    match m.window_mut(window).and_then(|w| w.palette.take()) {
        Some(_) => render(),
        None => done(),
    }
}

fn palette_run(m: &mut Model, window: u32, mode: &str, arg: &str) -> Cmd {
    match mode {
        "close" => return palette_close(m, window),
        "query" => {
            if let Some(p) = m.window_mut(window).and_then(|w| w.palette.as_mut()) {
                p.query = arg.into();
                p.picked = 0;
            }
            palette::refresh(m, window);
        }
        "to" | "by" => {
            if let Some(p) = m.window_mut(window).and_then(|w| w.palette.as_mut())
                && !p.rows.is_empty()
            {
                let n = p.rows.len() as i64;
                let k = arg.parse::<i64>().unwrap_or(0);
                p.picked = if mode == "to" { k.clamp(0, n - 1) } else if k.abs() > 1 { (p.picked as i64 + k).clamp(0, n - 1) } else { (p.picked as i64 + k).rem_euclid(n) } as usize;
            }
        }
        "pick" => {
            let Some(p) = m.window_mut(window).and_then(|w| w.palette.clone()) else { return done() };
            let Some(r) = p.rows.get(arg.parse().unwrap_or(p.picked)) else { return shell(ShellOp::Beep) };
            if r.id.is_empty() {
                return shell(ShellOp::Beep);
            }
            let c = palette_close(m, window);
            return both(c, run(m, window, &r.id, &r.arg));
        }
        _ => {
            let same = m.window(window).and_then(|w| w.palette.as_ref()).is_some_and(|p| p.mode == mode);
            if same {
                return palette_close(m, window);
            }
            palette::open(m, window, mode, arg);
        }
    }
    render()
}

// ----- finding -----------------------------------------------------------------------------------

fn seek(m: &mut Model, window: u32, view: u32, back: bool, from: usize) -> Cmd {
    let q = m.find.clone();
    let doc = m.views[&view].doc;
    let c = refind(m, doc, false);
    let wrap = m.settings.find_wrap;
    let d = &m.docs[&doc];
    let fresh = d.found.as_ref().filter(|f| f.query == q && f.revision == d.doc.revision);
    let hit = if let Some(f) = fresh {
        if let Some(e) = &f.error {
            return both(c, toast(window, e.clone()));
        }
        let r = &f.ranges;
        if back {
            let i = r.partition_point(|x| x.end <= from && x.start < from);
            r[..i].last().cloned().map(|x| (x, false)).or(r.last().filter(|_| wrap).cloned().map(|x| (x, true)))
        } else {
            let i = r.partition_point(|x| x.start < from);
            r.get(i).cloned().map(|x| (x, false)).or(r.first().filter(|_| wrap).cloned().map(|x| (x, true)))
        }
    } else {
        // Not all places are known yet: only the next one is looked for.
        let f = match Finder::new(&q) {
            Ok(f) => f,
            Err(e) => return both(c, toast(window, e)),
        };
        let text = d.doc.text.text();
        if back {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let r = f.all(&text, &[], &stop);
            let i = r.partition_point(|x| x.end <= from && x.start < from);
            r[..i].last().cloned().map(|x| (x, false)).or(r.last().filter(|_| wrap).cloned().map(|x| (x, true)))
        } else {
            f.next(&text, from).map(|x| (x, false)).or_else(|| if wrap { f.next(&text, 0).map(|x| (x, true)) } else { None })
        }
    };
    let Some((r, around)) = hit else {
        return c.and(shell(ShellOp::Beep)).and(toast(window, t("Nothing found"))).and(render());
    };
    let (d, p) = m.pair(view).unwrap();
    p.view.select(&d.doc, vec![Sel::new(r.start, r.end)], 0);
    p.view.reveal(&d.doc, r.start);
    d.now = Some(r);
    let around = if around { perform(window, "wrapped", if back { "up" } else { "down" }) } else { done() };
    c.and(around).and(shell(ShellOp::Show { view, how: 1 })).and(render())
}

fn history(list: &mut Vec<String>, s: &str) {
    if !s.is_empty() {
        list.retain(|x| x != s);
        list.insert(0, s.into());
        list.truncate(20);
    }
}

fn find_run(m: &mut Model, window: u32, view: u32, id: &str, arg: &str) -> Cmd {
    let doc = m.views[&view].doc;
    let sel = m.views[&view].view.main_sel().range();
    let one_line = |s: &str| !s.contains(['\n', '\r']);
    match id {
        "find.open" | "find.replace-open" => {
            m.find_from = sel.start;
            // A short selection is what is looked for, but not one that finding made.
            let some = m.selected(view);
            let open = m.window(window).is_some_and(|w| w.bar > 0);
            let made = open && m.docs[&doc].found.as_ref().is_some_and(|f| f.ranges.contains(&sel));
            if !made && !some.is_empty() && some.len() < 300 && one_line(&some) && m.views[&view].view.sels.len() == 1 {
                m.find.text = if m.find.regex { regex_escape(&some) } else { some };
            }
            let w = m.window_mut(window).unwrap();
            w.bar = if id == "find.open" { w.bar.max(1) } else { 2 };
            refind(m, doc, true).and(render()).and(perform(window, "focus", "find"))
        }
        "find.close" => {
            m.window_mut(window).unwrap().bar = 0;
            let d = m.docs.get_mut(&doc).unwrap();
            d.now = None;
            refind(m, doc, true).and(render()).and(perform(window, "focus", "editor"))
        }
        // The question, as JSON; the first place after the caret is shown at once.
        "find.query" => {
            let q: Query = serde_json::from_str(arg).unwrap_or_default();
            let new = q != m.find;
            m.find = q.clone();
            m.settings.find = Query { text: String::new(), ..q };
            let c = refind(m, doc, true);
            if !new || m.find.text.is_empty() {
                return both(c, render());
            }
            let d = &m.docs[&doc];
            let from = m.find_from.min(d.doc.text.len());
            if let Some(f) = d.found.as_ref().filter(|f| f.revision == d.doc.revision && f.query == m.find) {
                let hit = f.ranges.get(f.ranges.partition_point(|r| r.start < from)).or(f.ranges.first()).cloned();
                let (d, p) = m.pair(view).unwrap();
                if let Some(r) = hit {
                    p.view.select(&d.doc, vec![Sel::new(r.start, r.end)], 0);
                    p.view.reveal(&d.doc, r.start);
                    d.now = Some(r);
                    return c.and(shell(ShellOp::Show { view, how: 1 })).and(render());
                }
                d.now = None;
            }
            both(c, render())
        }
        "find.with" => {
            m.with = arg.into();
            render()
        }
        "find.in-selection" => {
            m.in_selection = !m.in_selection;
            m.within = if m.in_selection { m.views[&view].view.sels.iter().filter(|s| !s.is_caret()).map(|s| s.range()).collect() } else { vec![] };
            m.in_selection &= !m.within.is_empty();
            both(refind(m, doc, true), render())
        }
        "find.next" | "find.prev" => {
            let text = m.find.text.clone();
            history(&mut m.settings.find_history, &text);
            let back = id == "find.prev";
            seek(m, window, view, back, if back { sel.start } else { sel.end })
        }
        "find.use" => {
            let s = m.selected(view);
            m.find.text = if m.find.regex { regex_escape(&s) } else { s };
            m.find_from = sel.start;
            both(refind(m, doc, true), render())
        }
        "find.use-replace" => {
            m.with = m.selected(view);
            render()
        }
        "find.reveal" => show_middle(view),
        "find.highlight" | "find.unhighlight" => {
            m.highlight = id == "find.highlight";
            both(refind(m, doc, true), render())
        }
        "find.select-all" => {
            let c = refind(m, doc, true);
            let q = m.find.clone();
            let (d, p) = m.pair(view).unwrap();
            let all = match d.found.as_ref().filter(|f| f.query == q && f.revision == d.doc.revision) {
                Some(f) => f.ranges.clone(),
                None => match Finder::new(&q) {
                    Ok(f) => f.all(&d.doc.text.text(), &[], &std::sync::atomic::AtomicBool::new(false)),
                    Err(e) => return toast(window, e),
                },
            };
            if all.is_empty() {
                return both(shell(ShellOp::Beep), toast(window, t("Nothing found")));
            }
            p.view.select(&d.doc, all.iter().take(100_000).map(|r| Sel::new(r.start, r.end)).collect(), 0);
            c.and(render()).and(perform(window, "focus", "editor"))
        }
        "find.replace" | "find.replace-next" => {
            let (q, with) = (m.find.clone(), m.with.clone());
            history(&mut m.settings.replace_history, &with);
            let f = match Finder::new(&q) {
                Ok(f) => f,
                Err(e) => return toast(window, e),
            };
            let text = m.docs[&doc].doc.text.text();
            if f.next(&text, sel.start) != Some(sel.clone()) || sel.is_empty() && !q.regex {
                return seek(m, window, view, false, sel.start);
            }
            let new = f.replacement(&q, &text, &sel, &with);
            let end = sel.start + new.len();
            let c = changed(m, view, |m| {
                let e = Edit { changes: vec![Change::new(sel.clone(), new.as_str())], sels: vec![Sel::new(sel.start, end)], main: 0, closers: vec![] };
                m.apply(view, e, Group::Other)
            });
            if id == "find.replace" { c } else { both(c, seek(m, window, view, false, end)) }
        }
        "find.replace-all" => {
            let (q, with) = (m.find.clone(), m.with.clone());
            history(&mut m.settings.find_history, &q.text);
            history(&mut m.settings.replace_history, &with);
            let f = match Finder::new(&q) {
                Ok(f) => f,
                Err(e) => return toast(window, e),
            };
            if !m.docs[&doc].can_edit() {
                return shell(ShellOp::Beep);
            }
            let within = if m.in_selection { m.within.clone() } else { vec![] };
            let text = m.docs[&doc].doc.text.text();
            let found = f.all(&text, &within, &std::sync::atomic::AtomicBool::new(false));
            let n = found.len();
            if n == 0 {
                return both(shell(ShellOp::Beep), toast(window, t("Nothing found")));
            }
            let changes = f.changes(&q, &text, &found, &with);
            drop(text);
            let c = changed(m, view, |m| {
                let sels = m.views[&view].view.sels.iter().map(|s| Sel::caret(map(&changes, s.head, true))).take(1).collect();
                let within: Vec<_> = m.within.iter().map(|r| map(&changes, r.start, false)..map(&changes, r.end, true)).collect();
                m.within = within;
                m.apply(view, Edit { changes, sels, main: 0, closers: vec![] }, Group::Other)
            });
            both(c, toast(window, tn("{} replaced|{} replaced", n)))
        }
        // The name of a list of the settings.
        "find.multi" => {
            let Some(list) = m.settings.multi.get(arg).cloned() else { return done() };
            let within = if m.in_selection { m.within.clone() } else { vec![] };
            match find::replace_list(&m.docs[&doc].doc.text, &list, &within) {
                Ok((changes, n)) => {
                    let c = if changes.is_empty() {
                        done()
                    } else {
                        changed(m, view, |m| {
                            let sels = m.views[&view].view.sels.iter().map(|s| Sel::caret(map(&changes, s.head, true))).take(1).collect();
                            m.apply(view, Edit { changes, sels, main: 0, closers: vec![] }, Group::Other)
                        })
                    };
                    both(c, toast(window, tn("{} replaced|{} replaced", n)))
                }
                Err(e) => toast(window, e),
            }
        }
        "find.folder" => {
            let some = m.selected(view);
            if !some.is_empty() && some.len() < 300 && one_line(&some) {
                m.window_mut(window).unwrap().hits.query.text = some;
            }
            run(m, window, "view.folder-find", "show")
        }
        "find.folder-query" => {
            let q: Query = serde_json::from_str(arg).unwrap_or_default();
            m.window_mut(window).unwrap().hits.query = q;
            folder_find(m, window)
        }
        "find.folder-with" => {
            m.window_mut(window).unwrap().hits.with = arg.into();
            render()
        }
        "find.folder-toggle" => {
            let h = &mut m.window_mut(window).unwrap().hits;
            let p = PathBuf::from(arg);
            if !h.closed.remove(&p) {
                h.closed.insert(p);
            }
            render()
        }
        // `file hit`: numbers in the list
        "find.folder-open" => {
            let mut p = arg.split(' ').filter_map(|x| x.parse::<usize>().ok());
            let w = m.window(window).unwrap();
            let Some(f) = p.next().and_then(|i| w.hits.hits.get(i)) else { return done() };
            let Some(h) = p.next().and_then(|i| f.hits.get(i)) else { return done() };
            let (path, start, end) = (f.path.clone(), h.start, h.end);
            let place = crate::session::Place { sels: vec![(start, end)], ..Default::default() };
            let c = open(m, window, path, Some(place), false);
            let v = m.window(window).and_then(|w| w.view()).unwrap_or(view);
            both(c, show_middle(v))
        }
        "find.folder-replace" => {
            let w = m.window(window).unwrap();
            let files: Vec<PathBuf> = w.hits.hits.iter().map(|f| f.path.clone()).collect();
            let n: usize = w.hits.hits.iter().map(|f| f.hits.len()).sum();
            if n == 0 {
                return shell(ShellOp::Beep);
            }
            let title = format!("{} {}?", tn("Replace {} place|Replace {} places", n), tn("in {} file|in {} files", files.len()));
            ask(window, title, t("Files that aren't open are changed on the disk. That can't be undone."), &["Replace", "Cancel"], Some(0), move |k| (k == 0).then(|| Event::Command { window, id: "find.folder-replace-now".into(), arg: String::new() }))
        }
        "find.folder-replace-now" => {
            let w = m.window(window).unwrap();
            let (q, with) = (w.hits.query.clone(), w.hits.with.clone());
            let files: Vec<PathBuf> = w.hits.hits.iter().map(|f| f.path.clone()).collect();
            let Ok(f) = Finder::new(&q) else { return done() };
            let (mut c, mut rest) = (done(), vec![]);
            for p in files {
                // An open file is changed where it is open, and can be undone.
                let Some(d) = m.by_path(&p) else {
                    rest.push(p);
                    continue;
                };
                let Some(v) = m.views.iter().find(|(_, x)| x.doc == d).map(|(i, _)| *i) else { continue };
                let text = m.docs[&d].doc.text.text();
                let found = f.all(&text, &[], &std::sync::atomic::AtomicBool::new(false));
                let changes = f.changes(&q, &text, &found, &with);
                if !changes.is_empty() {
                    c = both(c, changed(m, v, |m| {
                        let sels = m.views[&v].view.sels.iter().map(|s| Sel::caret(map(&changes, s.head, true))).take(1).collect();
                        m.apply(v, Edit { changes, sels, main: 0, closers: vec![] }, Group::Other)
                    }));
                }
            }
            both(c, work(WorkOp::ReplaceIn { files: rest, query: q, with }, move |out| Event::Replaced { window, out }))
        }
        "find.go" => {
            let mut n = arg.split(':').filter_map(|x| x.parse::<usize>().ok());
            let (line, column) = (n.next().unwrap_or(1), n.next().unwrap_or(1));
            let c = palette_close(m, window);
            let (d, p) = m.pair(view).unwrap();
            crate::session::Place { line: Some((line, column)), ..Default::default() }.put(&d.doc, p);
            c.and(show_middle(view)).and(perform(window, "focus", "editor"))
        }
        "find.symbol" => {
            let at: usize = arg.parse().unwrap_or(0);
            let c = palette_close(m, window);
            let (d, p) = m.pair(view).unwrap();
            let end = d.outline.iter().find(|i| i.start == at).map_or(at, |i| i.end);
            p.view.select(&d.doc, vec![Sel::new(at, end)], 0);
            p.view.reveal(&d.doc, at);
            c.and(show_middle(view)).and(perform(window, "focus", "editor"))
        }
        "find.symbol-next" | "find.symbol-prev" => {
            let list: Vec<usize> = m.docs[&doc].outline.iter().filter(|i| i.kind != "separator").map(|i| i.start).collect();
            let to = if id == "find.symbol-next" { list.iter().find(|s| **s > sel.start) } else { list.iter().rev().find(|s| **s < sel.start) };
            to.map_or(shell(ShellOp::Beep), |at| find_run(m, window, view, "find.symbol", &at.to_string()))
        }
        "find.bracket" => {
            let (d, p) = m.pair(view).unwrap();
            let h = p.view.main_sel().head;
            let Some((a, b)) = pair::touched(&d.doc, h) else { return shell(ShellOp::Beep) };
            // To the other side of the other one.
            let to = if h == a || h == a + 1 { if h == a { b + 1 } else { b } } else if h == b { a + 1 } else { a };
            p.view.select(&d.doc, vec![Sel::caret(to)], 0);
            show(view)
        }
        // A letter or a line end the inspector warns of.
        "find.at" => {
            let at: usize = arg.parse().unwrap_or(0);
            let (d, p) = m.pair(view).unwrap();
            let end = view::next(&d.doc, at.min(d.doc.text.len()));
            p.view.select(&d.doc, vec![Sel::new(at, end)], 0);
            p.view.reveal(&d.doc, at);
            show_middle(view)
        }
        _ => done(),
    }
}

fn regex_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn folder_find(m: &mut Model, window: u32) -> Cmd {
    let hidden = m.settings.hidden_files;
    let Some(w) = m.window_mut(window) else { return done() };
    let id = w.id;
    let Some(root) = w.folder.clone() else { return done() };
    let stop = w.hits.stop.next();
    let query = w.hits.query.clone();
    if query.text.is_empty() {
        (w.hits.hits, w.hits.error, w.hits.running, w.hits.more) = (vec![], None, false, false);
        return render();
    }
    w.hits.running = true;
    both(work(WorkOp::Folder { root, query, hidden, stop }, move |out| Event::FolderFound { window: id, out }), render())
}

// ----- the file browser ----------------------------------------------------------------------------

fn tree_run(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let mut p = arg.splitn(2, '\n');
    let path = PathBuf::from(p.next().unwrap_or(""));
    let name = p.next().unwrap_or("").to_string();
    let failed = move |title: &str| {
        let title = t(title);
        move |out| Event::Failed { window, title, out }
    };
    match id {
        "tree.toggle" => {
            let w = m.window_mut(window).unwrap();
            w.tree.picked = Some(path.clone());
            if w.tree.open.remove(&path) {
                return both(render(), keep_soon(m));
            }
            w.tree.open.insert(path.clone());
            list(window, path).and(keep_soon(m)).and(render())
        }
        "tree.pick" => {
            m.window_mut(window).unwrap().tree.picked = Some(path);
            render()
        }
        "tree.open" => {
            m.window_mut(window).unwrap().tree.picked = Some(path.clone());
            open(m, window, path, None, false)
        }
        "tree.close" => {
            let w = m.window_mut(window).unwrap();
            w.folder = None;
            w.tree = Tree::default();
            w.files.clear();
            w.hits = Folder::default();
            w.side.clear();
            watch(m).and(keep_soon(m)).and(render())
        }
        "tree.hidden" => {
            m.settings.hidden_files = !m.settings.hidden_files;
            let c = files(m, window);
            c.and(settings_changed(m, "hidden_files"))
        }
        "tree.new-file" | "tree.new-folder" => {
            let to = path.join(&name);
            let w = m.window_mut(window).unwrap();
            if w.folder.as_ref() != Some(&path) {
                w.tree.open.insert(path.clone());
            }
            w.tree.picked = Some(to.clone());
            if id == "tree.new-folder" {
                return both(disk(DiskOp::NewFolder { path: to }, failed("Can't make this folder")), list(window, path));
            }
            Command::new(move |ctx| async move {
                let out = ctx.request_from_shell(DiskOp::NewFile { path: to.clone() }).await;
                if matches!(out, DiskOut::Failed(_)) {
                    ctx.send_event(Event::Failed { window, title: t("Can't make this file"), out });
                } else {
                    ctx.send_event(Event::Open { window, files: vec![to], folders: vec![], at: None });
                }
            })
        }
        "tree.rename" => {
            let Some(dir) = path.parent() else { return done() };
            let to = dir.join(&name);
            if to == path || name.is_empty() {
                return render();
            }
            let from = path.clone();
            Command::new(move |ctx| async move {
                let out = ctx.request_from_shell(DiskOp::Rename { from: from.clone(), to: to.clone() }).await;
                if matches!(out, DiskOut::Failed(_)) {
                    ctx.send_event(Event::Failed { window, title: t("Can't rename it"), out });
                } else {
                    ctx.send_event(Event::Command { window, id: "tree.renamed".into(), arg: format!("{}\n{}", from.display(), to.display()) });
                }
            })
        }
        "tree.renamed" => {
            // Open files go on under their new names.
            let to = PathBuf::from(name);
            for d in m.docs.values_mut() {
                if let Some(rest) = d.path.as_ref().and_then(|p| p.strip_prefix(&path).ok()) {
                    d.path = Some(if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) });
                }
            }
            m.window_mut(window).unwrap().tree.picked = Some(to.clone());
            let dir = to.parent().unwrap_or(Path::new("/")).to_path_buf();
            list(window, dir).and(watch(m)).and(keep_soon(m)).and(render())
        }
        "tree.duplicate" => {
            let (stem, ext) = (path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
            let to = (1..).map(|n| path.with_file_name(format!("{stem} {}{}{ext}", t("copy"), if n > 1 { format!(" {n}") } else { String::new() }))).find(|p| !p.exists()).unwrap();
            disk(DiskOp::Copy { from: path, to }, failed("Can't copy it"))
        }
        "tree.trash" => {
            let dir = path.parent().map(|p| p.to_path_buf());
            let c = shell(ShellOp::Trash { path: path.display().to_string() });
            both(c, dir.map_or(done(), |d| list(window, d)))
        }
        _ => done(),
    }
}

// ----- scripts ---------------------------------------------------------------------------------------

/// `%%%{VisionaireInput=Selection}%%%`, or CotEditor's name for the same.
fn directive(text: &str, what: &str) -> String {
    for name in ["Visionaire", "CotEditorX"] {
        let head = format!("%%%{{{name}{what}=");
        if let Some(i) = text.find(&head) {
            let rest = &text[i + head.len()..];
            return rest.split("}%%%").next().unwrap_or("").to_string();
        }
    }
    String::new()
}

fn script(m: &mut Model, window: u32, view: u32, path: &Path) -> Cmd {
    let head = std::fs::read(path).map(|b| String::from_utf8_lossy(&b[..b.len().min(8000)]).into_owned()).unwrap_or_default();
    let input = match directive(&head, "Input").as_str() {
        "Selection" => m.selected(view),
        "AllText" => m.doc_of(view).map_or(String::new(), |d| d.doc.text.text()),
        _ => String::new(),
    };
    let how = directive(&head, "Output");
    let args = m.doc_of(view).and_then(|d| d.path.as_ref()).map(|p| p.display().to_string()).into_iter().collect();
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    work(WorkOp::Run { path: path.into(), input, args }, move |out| Event::Ran { window, view, name, how, out })
}

pub fn ran(m: &mut Model, window: u32, view: u32, name: String, how: &str, out: WorkOut) -> Cmd {
    let WorkOut::Ran { output, error, ok } = out else { return done() };
    let mut c = done();
    if !error.is_empty() || !ok {
        m.console.push((name.clone(), if error.is_empty() { t("The script failed") } else { error }, false));
        c = perform(window, "console", "show");
    }
    if output.is_empty() && how != "ReplaceSelection" && how != "ReplaceAllText" || !ok {
        return both(c, render());
    }
    let Some(d) = m.doc_of(view) else { return c };
    let (len, eol) = (d.doc.text.len(), d.doc.eol);
    let text = extra::with_eol(&output, eol);
    let put = |m: &mut Model, r: std::ops::Range<usize>, text: String| {
        let end = r.start + text.len();
        let start = r.start;
        changed(m, view, |m| m.apply(view, Edit { changes: vec![Change::new(r, text)], sels: vec![Sel::new(start, end)], main: 0, closers: vec![] }, Group::Other))
    };
    let next = match how {
        "ReplaceSelection" => {
            let r = m.views[&view].view.main_sel().range();
            put(m, r, text)
        }
        "ReplaceAllText" => put(m, 0..len, text),
        "InsertAfterSelection" => {
            let e = m.views[&view].view.main_sel().range().end;
            put(m, e..e, text)
        }
        "AppendToAllText" => put(m, len..len, text),
        "Pasteboard" => shell(ShellOp::Copy { text: output }),
        "NewDocument" => {
            let c = new_tab(m, window);
            let Some(v) = m.window(m.front).and_then(|w| w.view()) else { return c };
            both(c, changed(m, v, |m| m.edit(v, Group::Other, |on, _, _| on.insert(&output))))
        }
        _ => {
            m.console.push((name, output, true));
            render()
        }
    };
    both(c, next)
}

pub fn style_text(s: edit::Style) -> String {
    if s.spaces { tn("{} space|{} spaces", s.tab) } else { tf("Tabs, {} wide", &[&s.tab.to_string()]) }
}
