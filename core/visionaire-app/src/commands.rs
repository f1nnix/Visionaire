//! All commands, as they stand in the menus. The palette, the shortcuts and
//! the menus are made of the same list.

use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// How deep in the menus: 0 is the menu bar.
    pub depth: usize,
    pub title: &'static str,
    /// With what follows its name: `fold.level 2`. Empty for a menu.
    pub id: &'static str,
    pub key: &'static str,
    /// A menu whose items are made while the program runs.
    pub list: &'static str,
}

impl Item {
    pub fn is_line(&self) -> bool {
        self.title == "-"
    }
}

static ALL: LazyLock<Vec<Item>> = LazyLock::new(|| {
    include_str!("menu.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let depth = l.bytes().take_while(|b| *b == b'\t').count();
            let l = l.trim();
            let mut p = l.splitn(2, " | ");
            let head = p.next().unwrap_or("");
            let rest = p.next().unwrap_or("");
            // `surround "|"` has the sign in it: a key never has a space.
            let (id, key) = match rest.rsplit_once(" | ") {
                Some((id, key)) => (id, key),
                None => (rest, ""),
            };
            let (title, list) = head.split_once(" @").unwrap_or((head, ""));
            Item { depth, title, id: id.trim(), key: key.trim(), list }
        })
        .collect()
});

pub fn all() -> &'static [Item] {
    &ALL
}

/// The menus a command is in: `Text › Lines`.
pub fn path(i: usize) -> Vec<&'static str> {
    let mut out = vec![];
    let mut depth = ALL[i].depth;
    for x in ALL[..i].iter().rev() {
        if x.depth < depth {
            out.push(x.title);
            depth = x.depth;
        }
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn well_formed() {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for (i, x) in all().iter().enumerate() {
            if x.is_line() || x.id.is_empty() {
                continue;
            }
            assert!(ids.insert(x.id), "{} twice", x.id);
            assert!(x.key.is_empty() || keys.insert(x.key), "{} twice", x.key);
            assert!(!path(i).is_empty());
        }
        let s = all().iter().find(|x| x.id.starts_with("surround (")).unwrap();
        assert_eq!((s.id, s.key), ("surround (|)", ""));
        assert!(ids.len() > 150);
    }
}
