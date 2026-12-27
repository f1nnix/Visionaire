//! Words of the interface. English is the key; the others are in `strings`.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

static NOW: RwLock<String> = RwLock::new(String::new());

static ALL: LazyLock<HashMap<&'static str, HashMap<String, String>>> = LazyLock::new(|| {
    let read = |s: &str| serde_json::from_str(s).expect("strings are well formed");
    HashMap::from([("ru", read(include_str!("../strings/ru.json")))])
});

/// The first of the languages there are words for.
pub fn use_first(wanted: &[String]) {
    let pick = wanted.iter().map(|w| w.split(['-', '_']).next().unwrap_or("").to_string()).find(|w| w == "en" || ALL.contains_key(w.as_str()));
    *NOW.write().unwrap() = pick.unwrap_or_else(|| "en".into());
}

pub fn t(s: &str) -> String {
    let now = NOW.read().unwrap();
    let Some(words) = ALL.get(now.as_str()) else { return s.to_string() };
    words.get(s).cloned().unwrap_or_else(|| {
        // Tests look for these.
        if cfg!(debug_assertions) && s.contains(|c: char| c.is_ascii_alphabetic()) {
            eprintln!("NO WORD: {s}");
        }
        s.to_string()
    })
}

/// With `{}` filled in, one after another.
pub fn tf(s: &str, with: &[&str]) -> String {
    let mut out = t(s);
    for w in with {
        out = out.replacen("{}", w, 1);
    }
    out
}

/// A number with its word: `{} place|{} places`. Russian has three forms.
pub fn tn(s: &str, n: usize) -> String {
    let all = t(s);
    let forms: Vec<&str> = all.split('|').collect();
    let i = match (forms.len(), n % 10, n % 100) {
        (3, 1, h) if h != 11 => 0,
        (3, 2..=4, h) if !(12..=14).contains(&h) => 1,
        (3, _, _) => 2,
        (_, _, _) => (n != 1) as usize,
    };
    forms.get(i).or(forms.last()).unwrap_or(&"").replace("{}", &n.to_string())
}

pub fn words() -> HashMap<String, String> {
    ALL.get(NOW.read().unwrap().as_str()).cloned().unwrap_or_default()
}
