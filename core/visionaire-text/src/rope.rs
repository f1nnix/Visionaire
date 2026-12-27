//! The text of a document: a tree of short pieces.
//!
//! A clone costs nothing and never changes, so a search, a save or the
//! highlighting of the rest of a file work on their own copy in another
//! thread while the user types on. Offsets are bytes; what the system wants
//! in UTF-16 is asked for by `to16` and `from16`.
//!
//! A line ends with LF, CRLF, CR, NEL, LS or PS. A CRLF never lies across
//! two pieces, so the number of line ends is a plain sum.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

const LEAF_MAX: usize = 1024;
const LEAF_MIN: usize = 384;
const KIDS_MAX: usize = 16;
const KIDS_MIN: usize = 6;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Sum {
    pub bytes: usize,
    pub utf16: usize,
    pub breaks: usize,
}

impl Sum {
    fn add(self, o: Sum) -> Sum {
        Sum { bytes: self.bytes + o.bytes, utf16: self.utf16 + o.utf16, breaks: self.breaks + o.breaks }
    }

    pub fn of(s: &str) -> Sum {
        let b = s.as_bytes();
        // Plain counting loops: the compiler makes them wide.
        let (mut lf, mut cr, mut cont, mut four, mut odd) = (0usize, 0usize, 0usize, 0usize, 0usize);
        for part in b.chunks(128) {
            let (mut l, mut c, mut k, mut f, mut o) = (0u8, 0u8, 0u8, 0u8, 0u8);
            for &x in part {
                l += (x == b'\n') as u8;
                c += (x == b'\r') as u8;
                k += (x & 0xC0 == 0x80) as u8;
                f += (x >= 0xF0) as u8;
                o += (x == 0xC2 || x == 0xE2) as u8;
            }
            lf += l as usize;
            cr += c as usize;
            cont += k as usize;
            four += f as usize;
            odd += o as usize;
        }
        let mut breaks = lf + cr;
        if cr > 0 && lf > 0 {
            breaks -= b.windows(2).filter(|w| *w == b"\r\n").count();
        }
        if odd > 0 {
            breaks += b.windows(2).filter(|w| *w == [0xC2, 0x85]).count();
            breaks += b.windows(3).filter(|w| *w == [0xE2, 0x80, 0xA8] || *w == [0xE2, 0x80, 0xA9]).count();
        }
        Sum { bytes: b.len(), utf16: b.len() - cont + four, breaks }
    }
}

/// The next line end at or after `from`: where it starts and where it ends.
pub fn next_break(b: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut at = from;
    loop {
        let i = at + memchr::memchr3(b'\n', b'\r', 0xE2, &b[at..]).unwrap_or(b.len() - at);
        // NEL is rare enough to be looked for apart.
        if let Some(n) = memchr::memchr(0xC2, &b[at..i]).map(|n| n + at) {
            if b.get(n + 1) == Some(&0x85) {
                return Some((n, n + 2));
            }
            if let Some(more) = memchr::memmem::find(&b[n + 1..i], &[0xC2, 0x85]) {
                return Some((n + 1 + more, n + 3 + more));
            }
        }
        if i >= b.len() {
            return None;
        }
        match b[i] {
            b'\n' => return Some((i, i + 1)),
            b'\r' => return Some((i, if b.get(i + 1) == Some(&b'\n') { i + 2 } else { i + 1 })),
            _ if b.get(i + 1) == Some(&0x80) && matches!(b.get(i + 2), Some(0xA8 | 0xA9)) => return Some((i, i + 3)),
            _ => at = i + 1,
        }
    }
}

/// The length of the line end that `s` finishes with, or 0.
pub fn break_len(s: &str) -> usize {
    let b = s.as_bytes();
    match b {
        [.., b'\r', b'\n'] => 2,
        [.., b'\n' | b'\r'] => 1,
        [.., 0xC2, 0x85] => 2,
        [.., 0xE2, 0x80, 0xA8 | 0xA9] => 3,
        _ => 0,
    }
}

#[derive(Debug)]
enum Node {
    Leaf { text: String, sum: Sum },
    Inner { height: u8, sum: Sum, kids: Vec<Arc<Node>> },
}

impl Clone for Node {
    fn clone(&self) -> Node {
        match self {
            // Room for the letters that come next.
            Node::Leaf { text, sum } => {
                let mut t = String::with_capacity((text.len() + 64).min(LEAF_MAX + 64));
                t.push_str(text);
                Node::Leaf { text: t, sum: *sum }
            }
            Node::Inner { height, sum, kids } => Node::Inner { height: *height, sum: *sum, kids: kids.clone() },
        }
    }
}

impl Node {
    fn leaf(text: String) -> Arc<Node> {
        let sum = Sum::of(&text);
        Arc::new(Node::Leaf { text, sum })
    }

    fn inner(kids: Vec<Arc<Node>>) -> Arc<Node> {
        if kids.len() == 1 {
            return kids.into_iter().next().unwrap();
        }
        let sum = kids.iter().fold(Sum::default(), |s, k| s.add(k.sum()));
        Arc::new(Node::Inner { height: kids[0].height() + 1, sum, kids })
    }

    fn sum(&self) -> Sum {
        match self {
            Node::Leaf { sum, .. } | Node::Inner { sum, .. } => *sum,
        }
    }

    fn height(&self) -> u8 {
        match self {
            Node::Leaf { .. } => 0,
            Node::Inner { height, .. } => *height,
        }
    }

    fn kids(&self) -> &[Arc<Node>] {
        match self {
            Node::Leaf { .. } => &[],
            Node::Inner { kids, .. } => kids,
        }
    }

    fn full_enough(&self) -> bool {
        match self {
            Node::Leaf { text, .. } => text.len() >= LEAF_MIN,
            Node::Inner { kids, .. } => kids.len() >= KIDS_MIN,
        }
    }

    fn join_leaves(a: &str, b: &str) -> Arc<Node> {
        let mut s = String::with_capacity(a.len() + b.len());
        s.push_str(a);
        s.push_str(b);
        if s.len() <= LEAF_MAX {
            return Node::leaf(s);
        }
        let at = cut_near(&s, s.len() / 2);
        let right = s.split_off(at);
        Node::inner(vec![Node::leaf(s), Node::leaf(right)])
    }

    fn join_kids(a: &[Arc<Node>], b: &[Arc<Node>]) -> Arc<Node> {
        let mut all = Vec::with_capacity(a.len() + b.len());
        all.extend_from_slice(a);
        all.extend_from_slice(b);
        if all.len() <= KIDS_MAX {
            return Node::inner(all);
        }
        let right = all.split_off(KIDS_MAX.min(all.len() - KIDS_MIN));
        Node::inner(vec![Node::inner(all), Node::inner(right)])
    }

    fn concat(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
        if a.sum().bytes == 0 {
            return b;
        }
        if b.sum().bytes == 0 {
            return a;
        }
        let (ha, hb) = (a.height(), b.height());
        match ha.cmp(&hb) {
            std::cmp::Ordering::Less => {
                let kids = b.kids();
                if ha + 1 == hb && a.full_enough() {
                    return Node::join_kids(&[a], kids);
                }
                let first = Node::concat(a, kids[0].clone());
                if first.height() + 1 == hb { Node::join_kids(&[first], &kids[1..]) } else { Node::join_kids(first.kids(), &kids[1..]) }
            }
            std::cmp::Ordering::Greater => {
                let kids = a.kids();
                let n = kids.len() - 1;
                if hb + 1 == ha && b.full_enough() {
                    return Node::join_kids(kids, &[b]);
                }
                let last = Node::concat(kids[n].clone(), b);
                if last.height() + 1 == ha { Node::join_kids(&kids[..n], &[last]) } else { Node::join_kids(&kids[..n], last.kids()) }
            }
            std::cmp::Ordering::Equal => {
                if a.full_enough() && b.full_enough() {
                    return Node::inner(vec![a, b]);
                }
                match (&*a, &*b) {
                    (Node::Leaf { text: x, .. }, Node::Leaf { text: y, .. }) => Node::join_leaves(x, y),
                    _ => Node::join_kids(a.kids(), b.kids()),
                }
            }
        }
    }

    fn take(self: &Arc<Node>, r: Range<usize>, acc: Arc<Node>) -> Arc<Node> {
        if r.is_empty() {
            return acc;
        }
        if r.start == 0 && r.end == self.sum().bytes {
            return Node::concat(acc, self.clone());
        }
        match &**self {
            Node::Leaf { text, .. } => Node::concat(acc, Node::leaf(text[r].to_owned())),
            Node::Inner { kids, .. } => {
                let (mut at, mut acc) = (0, acc);
                for k in kids {
                    let n = k.sum().bytes;
                    let (s, e) = (r.start.max(at), r.end.min(at + n));
                    if s < e {
                        acc = k.take(s - at..e - at, acc);
                    }
                    at += n;
                    if at >= r.end {
                        break;
                    }
                }
                acc
            }
        }
    }

    /// Puts `new` in place inside one leaf when it fits there. This is every
    /// typed letter, and it copies no more than the path to that leaf.
    fn patch(self: &mut Arc<Node>, r: Range<usize>, new: &str) -> bool {
        let fits = match &**self {
            Node::Leaf { text, .. } => {
                let len = text.len() + new.len() - (r.end - r.start);
                // The edges of a leaf are left to `concat`, which looks after CRLF.
                r.start > 0 && r.end < text.len() && (LEAF_MIN..=LEAF_MAX).contains(&len)
            }
            Node::Inner { .. } => true,
        };
        if !fits {
            return false;
        }
        match Arc::make_mut(self) {
            Node::Leaf { text, sum } => {
                text.replace_range(r, new);
                *sum = Sum::of(text);
                true
            }
            Node::Inner { sum, kids, .. } => {
                let mut at = 0;
                for i in 0..kids.len() {
                    let n = kids[i].sum().bytes;
                    if r.start < at + n || i + 1 == kids.len() {
                        if r.end > at + n || !kids[i].patch(r.start - at..r.end - at, new) {
                            return false;
                        }
                        *sum = kids.iter().fold(Sum::default(), |s, k| s.add(k.sum()));
                        return true;
                    }
                    at += n;
                }
                false
            }
        }
    }
}

/// A place near `at` where a piece may be cut: not inside a letter or a CRLF.
fn cut_near(s: &str, at: usize) -> usize {
    let b = s.as_bytes();
    let mut i = at.min(s.len());
    while i < s.len() && (!s.is_char_boundary(i) || (b[i] == b'\n' && i > 0 && b[i - 1] == b'\r')) {
        i += 1;
    }
    i
}

#[derive(Clone, Debug)]
pub struct Rope {
    root: Arc<Node>,
}

impl Default for Rope {
    fn default() -> Rope {
        Rope { root: Node::leaf(String::new()) }
    }
}

impl From<&str> for Rope {
    fn from(s: &str) -> Rope {
        Rope::new(s)
    }
}

impl Rope {
    pub fn new(s: &str) -> Rope {
        if s.len() <= LEAF_MAX {
            return Rope { root: Node::leaf(s.to_owned()) };
        }
        // Large files are counted on several cores.
        let cores = if s.len() < 4 << 20 { 1 } else { std::thread::available_parallelism().map_or(4, |n| n.get()).min(8) };
        let mut parts = Vec::with_capacity(cores);
        let mut at = 0;
        for i in 1..=cores {
            let end = if i == cores { s.len() } else { cut_near(s, s.len() / cores * i) };
            parts.push(&s[at..end]);
            at = end;
        }
        let mut leaves: Vec<Arc<Node>> = if cores == 1 {
            Rope::leaves(s)
        } else {
            std::thread::scope(|t| {
                let jobs: Vec<_> = parts.iter().map(|p| t.spawn(|| Rope::leaves(p))).collect();
                jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
            })
        };
        while leaves.len() > 1 {
            let n = leaves.len();
            let groups = n.div_ceil(KIDS_MAX);
            let mut up = Vec::with_capacity(groups);
            let mut rest = leaves.into_iter();
            for g in 0..groups {
                let size = n / groups + usize::from(g < n % groups);
                up.push(Node::inner(rest.by_ref().take(size).collect()));
            }
            leaves = up;
        }
        Rope { root: leaves.pop().unwrap() }
    }

    fn leaves(s: &str) -> Vec<Arc<Node>> {
        let mut out = Vec::with_capacity(s.len() / 800 + 1);
        let mut at = 0;
        while at < s.len() {
            let mut end = s.len();
            if end - at > LEAF_MAX {
                let far = at + LEAF_MAX - 4;
                // At the end of a line if there is one: then most lines are in one piece.
                end = match memchr::memrchr(b'\n', &s.as_bytes()[at + LEAF_MIN..far]) {
                    Some(i) => at + LEAF_MIN + i + 1,
                    None => cut_near(s, far),
                };
                if s.len() - end < LEAF_MIN {
                    end = cut_near(s, at + (s.len() - at) / 2);
                }
            }
            out.push(Node::leaf(s[at..end].to_owned()));
            at = end;
        }
        out
    }

    pub fn sum(&self) -> Sum {
        self.root.sum()
    }

    pub fn len(&self) -> usize {
        self.root.sum().bytes
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len16(&self) -> usize {
        self.root.sum().utf16
    }

    /// Lines are counted as an editor shows them: a text that ends with a
    /// line end has one more, empty.
    pub fn lines(&self) -> usize {
        self.root.sum().breaks + 1
    }

    /// True while both are the same text without looking at it.
    pub fn same(&self, o: &Rope) -> bool {
        Arc::ptr_eq(&self.root, &o.root)
    }

    fn leaf_at(&self, at: usize) -> (&str, Sum, Sum) {
        let mut node = &self.root;
        let mut before = Sum::default();
        loop {
            match &**node {
                Node::Leaf { text, sum } => return (text, before, *sum),
                Node::Inner { kids, .. } => {
                    let last = kids.len() - 1;
                    for (i, k) in kids.iter().enumerate() {
                        let s = k.sum();
                        if at < before.bytes + s.bytes || i == last {
                            node = k;
                            break;
                        }
                        before = before.add(s);
                    }
                }
            }
        }
    }

    pub fn to16(&self, at: usize) -> usize {
        let (text, before, sum) = self.leaf_at(at);
        let i = at - before.bytes;
        before.utf16 + if sum.bytes == sum.utf16 { i } else { Sum::of(&text[..i]).utf16 }
    }

    /// Inside a pair of surrogates it gives the letter's start.
    pub fn from16(&self, at16: usize) -> usize {
        let mut node = &self.root;
        let mut before = Sum::default();
        loop {
            match &**node {
                Node::Leaf { text, sum } => {
                    let want = at16.saturating_sub(before.utf16);
                    if sum.bytes == sum.utf16 {
                        return before.bytes + want.min(sum.bytes);
                    }
                    return before.bytes + byte_of16(text, want);
                }
                Node::Inner { kids, .. } => {
                    let last = kids.len() - 1;
                    for (i, k) in kids.iter().enumerate() {
                        let s = k.sum();
                        if at16 < before.utf16 + s.utf16 || i == last {
                            node = k;
                            break;
                        }
                        before = before.add(s);
                    }
                }
            }
        }
    }

    pub fn line_of(&self, at: usize) -> usize {
        let (text, before, _) = self.leaf_at(at);
        let i = at - before.bytes;
        let b = text.as_bytes();
        let mut n = before.breaks + Sum::of(&text[..i]).breaks;
        // Between CR and LF the line has not ended yet.
        if i > 0 && b[i - 1] == b'\r' && b.get(i) == Some(&b'\n') {
            n -= 1;
        }
        n
    }

    /// Where line `n` starts; past the last line, the end of the text.
    pub fn line_start(&self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        if n > self.root.sum().breaks {
            return self.len();
        }
        let mut node = &self.root;
        let mut before = Sum::default();
        loop {
            match &**node {
                Node::Leaf { text, .. } => {
                    let b = text.as_bytes();
                    let (mut at, mut left) = (0, n - before.breaks);
                    while let Some((_, e)) = next_break(b, at) {
                        at = e;
                        left -= 1;
                        if left == 0 {
                            break;
                        }
                    }
                    return before.bytes + at;
                }
                Node::Inner { kids, .. } => {
                    for k in kids {
                        let s = k.sum();
                        if n <= before.breaks + s.breaks {
                            node = k;
                            break;
                        }
                        before = before.add(s);
                    }
                }
            }
        }
    }

    /// The line with its end.
    pub fn line_full(&self, n: usize) -> Range<usize> {
        self.line_start(n)..self.line_start(n + 1)
    }

    /// The line without its end.
    pub fn line(&self, n: usize) -> Range<usize> {
        let r = self.line_full(n);
        r.start..self.trim_break(r)
    }

    pub fn trim_break(&self, r: Range<usize>) -> usize {
        let tail = r.end.saturating_sub(3).max(r.start);
        let mut buf = [0u8; 3];
        let mut n = 0;
        for c in self.bytes(tail..r.end) {
            for &x in c {
                buf[n] = x;
                n += 1;
            }
        }
        let k = match &buf[..n] {
            [.., b'\r', b'\n'] => 2,
            [.., b'\n' | b'\r'] => 1,
            [.., 0xC2, 0x85] => 2,
            [0xE2, 0x80, 0xA8 | 0xA9] => 3,
            _ => 0,
        };
        r.end - k
    }

    pub fn line_text(&self, n: usize) -> Cow<'_, str> {
        self.slice(self.line(n))
    }

    /// The pieces of a range, in order.
    pub fn bytes(&self, r: Range<usize>) -> Pieces<'_> {
        let mut p = Pieces { stack: Vec::with_capacity(8), at: 0, r };
        if p.r.start < p.r.end {
            p.stack.push((&self.root, 0));
        }
        p
    }

    pub fn slice(&self, r: Range<usize>) -> Cow<'_, str> {
        if r.is_empty() {
            return Cow::Borrowed("");
        }
        let (text, before, sum) = self.leaf_at(r.start);
        if r.end <= before.bytes + sum.bytes {
            return Cow::Borrowed(&text[r.start - before.bytes..r.end - before.bytes]);
        }
        let mut s = Vec::with_capacity(r.end - r.start);
        for p in self.bytes(r) {
            s.extend_from_slice(p);
        }
        Cow::Owned(String::from_utf8(s).expect("a range between letters"))
    }

    pub fn text(&self) -> String {
        self.slice(0..self.len()).into_owned()
    }

    /// Every line from `first` on, without its end, while `f` says so.
    pub fn each_line(&self, first: usize, mut f: impl FnMut(usize, &str) -> bool) {
        let start = self.line_start(first);
        let mut n = first;
        let mut carry: Vec<u8> = Vec::new();
        for piece in self.bytes(start..self.len()) {
            let mut at = 0;
            while let Some((s, e)) = next_break(piece, at) {
                let go = if carry.is_empty() {
                    // Pieces are cut between letters.
                    f(n, unsafe { std::str::from_utf8_unchecked(&piece[at..s]) })
                } else {
                    carry.extend_from_slice(&piece[at..s]);
                    let go = f(n, unsafe { std::str::from_utf8_unchecked(&carry) });
                    carry.clear();
                    go
                };
                if !go {
                    return;
                }
                n += 1;
                at = e;
            }
            carry.extend_from_slice(&piece[at..]);
        }
        f(n, unsafe { std::str::from_utf8_unchecked(&carry) });
    }

    pub fn replace(&mut self, r: Range<usize>, new: &str) {
        if r.is_empty() && new.is_empty() {
            return;
        }
        // A path may be copied and then not used: it still holds the same text.
        if new.len() <= 256 && self.root.patch(r.clone(), new) {
            return;
        }
        let empty = || Node::leaf(String::new());
        let left = Rope { root: self.root.take(0..r.start, empty()) };
        let right = Rope { root: self.root.take(r.end..self.len(), empty()) };
        *self = left.join(Rope::new(new)).join(right);
    }

    pub fn join(self, o: Rope) -> Rope {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        if self.byte_at(self.len() - 1) == Some(b'\r') && o.byte_at(0) == Some(b'\n') {
            let empty = || Node::leaf(String::new());
            let a = self.root.take(0..self.len() - 1, empty());
            let b = o.root.take(1..o.len(), empty());
            let root = Node::concat(Node::concat(a, Node::leaf("\r\n".into())), b);
            return Rope { root };
        }
        Rope { root: Node::concat(self.root, o.root) }
    }

    pub fn byte_at(&self, at: usize) -> Option<u8> {
        if at >= self.len() {
            return None;
        }
        let (text, before, _) = self.leaf_at(at);
        Some(text.as_bytes()[at - before.bytes])
    }

    pub fn char_at(&self, at: usize) -> Option<char> {
        if at >= self.len() {
            return None;
        }
        let (text, before, _) = self.leaf_at(at);
        text[at - before.bytes..].chars().next()
    }

    pub fn char_before(&self, at: usize) -> Option<char> {
        if at == 0 {
            return None;
        }
        let (text, before, _) = self.leaf_at(at - 1);
        text[..at - before.bytes].chars().next_back()
    }

    /// The nearest place between two letters at or before `at`, not inside a CRLF.
    pub fn clamp(&self, at: usize) -> usize {
        let mut i = at.min(self.len());
        while i > 0 && self.byte_at(i).is_some_and(|b| b & 0xC0 == 0x80) {
            i -= 1;
        }
        if i > 0 && self.byte_at(i) == Some(b'\n') && self.byte_at(i - 1) == Some(b'\r') {
            i -= 1;
        }
        i
    }

    #[cfg(test)]
    fn check(&self) {
        fn walk(n: &Arc<Node>, root: bool) -> (Sum, usize) {
            match &**n {
                Node::Leaf { text, sum } => {
                    assert_eq!(*sum, Sum::of(text));
                    assert!(text.len() <= LEAF_MAX);
                    (*sum, 0)
                }
                Node::Inner { height, sum, kids } => {
                    assert!(kids.len() <= KIDS_MAX && (root || kids.len() >= 2), "{}", kids.len());
                    let all: Vec<_> = kids.iter().map(|k| walk(k, false)).collect();
                    assert!(all.iter().all(|(_, h)| h + 1 == *height as usize));
                    assert_eq!(*sum, all.iter().fold(Sum::default(), |s, (k, _)| s.add(*k)));
                    (*sum, *height as usize)
                }
            }
        }
        walk(&self.root, true);
    }
}

pub struct Pieces<'a> {
    stack: Vec<(&'a Arc<Node>, usize)>,
    at: usize,
    r: Range<usize>,
}

impl<'a> Iterator for Pieces<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        while let Some((node, i)) = self.stack.pop() {
            match &**node {
                Node::Leaf { text, .. } => {
                    let start = self.at;
                    self.at += text.len();
                    if start >= self.r.end {
                        self.stack.clear();
                        return None;
                    }
                    let (s, e) = (self.r.start.max(start), self.r.end.min(self.at));
                    if s < e {
                        return Some(&text.as_bytes()[s - start..e - start]);
                    }
                }
                Node::Inner { kids, .. } => {
                    let mut i = i;
                    while i < kids.len() && self.at + kids[i].sum().bytes <= self.r.start {
                        self.at += kids[i].sum().bytes;
                        i += 1;
                    }
                    if i < kids.len() && self.at < self.r.end {
                        self.stack.push((node, i + 1));
                        self.stack.push((&kids[i], 0));
                    }
                }
            }
        }
        None
    }
}

/// The byte where the `want`th UTF-16 unit of `s` is.
pub fn byte_of16(s: &str, want: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n + c.len_utf16() > want {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

pub fn len16(s: &str) -> usize {
    Sum::of(s).utf16
}

#[cfg(test)]
mod tests {
    use super::*;

    pub struct Rand(pub u64);
    impl Rand {
        pub fn next(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    fn breaks(s: &str) -> Vec<(usize, usize)> {
        let (mut v, mut at) = (vec![], 0);
        while let Some(b) = next_break(s.as_bytes(), at) {
            v.push(b);
            at = b.1;
        }
        v
    }

    #[test]
    fn breaks_of_every_kind() {
        assert_eq!(breaks("a\nb\r\nc\rd\u{85}e\u{2028}f\u{2029}g«»—"), [(1, 2), (3, 5), (6, 7), (8, 10), (11, 14), (15, 18)]);
        assert_eq!(breaks("Â\u{85}"), [(2, 4)]);
    }

    #[test]
    fn random_edits_agree_with_a_string() {
        let bits = ["a", "bc ", "\n", "\r\n", "\r", "привет", "日本", "👩‍👧", "\u{2028}", "\u{85}", "«x»", "    ", "long word here and there, "];
        for seed in 1..40u64 {
            let mut r = Rand(seed * 7919);
            let mut s = String::new();
            for _ in 0..r.next(3000) {
                s.push_str(bits[r.next(bits.len())]);
            }
            let mut rope = Rope::new(&s);
            for step in 0..300 {
                let pick = |r: &mut Rand, s: &str| {
                    let mut i = r.next(s.len() + 1);
                    while !s.is_char_boundary(i) {
                        i -= 1;
                    }
                    i
                };
                let (a, b) = (pick(&mut r, &s), pick(&mut r, &s));
                let (a, mut b) = (a.min(b), a.max(b));
                if r.next(4) > 0 {
                    b = a.max((a + r.next(4)).min(b));
                    while !s.is_char_boundary(b) {
                        b += 1;
                    }
                }
                let mut new = String::new();
                let most = if r.next(20) == 0 { 900 } else { 4 };
                for _ in 0..r.next(most) {
                    new.push_str(bits[r.next(bits.len())]);
                }
                s.replace_range(a..b, &new);
                rope.replace(a..b, &new);
                assert_eq!(rope.len(), s.len());
                if step % 20 == 0 {
                    rope.check();
                    assert_eq!(rope.text(), s);
                    assert_eq!(rope.sum(), Sum::of(&s));
                    let all = breaks(&s);
                    assert_eq!(rope.lines(), all.len() + 1);
                    let n = r.next(all.len() + 1);
                    let start = if n == 0 { 0 } else { all[n - 1].1 };
                    let end = all.get(n).map_or(s.len(), |b| b.0);
                    assert_eq!(rope.line(n), start..end);
                    assert_eq!(rope.line_of(start), n);
                    assert_eq!(rope.line_of(end), n);
                    let at = pick(&mut r, &s);
                    let u = s[..at].encode_utf16().count();
                    assert_eq!((rope.to16(at), rope.from16(u)), (u, at));
                    let mut seen = vec![];
                    rope.each_line(n, |i, l| {
                        seen.push((i, l.to_owned()));
                        true
                    });
                    assert_eq!(seen.len(), rope.lines() - n);
                    assert_eq!(seen[0].1, s[start..end]);
                    assert!(seen.iter().all(|(i, l)| *l == rope.line_text(*i)));
                }
            }
        }
    }

    #[test]
    fn a_large_text_is_cut_on_several_cores() {
        let s = "строка text \r\n".repeat(700_000);
        let r = Rope::new(&s);
        r.check();
        assert_eq!(r.sum(), Sum::of(&s));
        assert_eq!(r.lines(), 700_001);
        assert_eq!(r.line_text(699_999), "строка text ");
    }
}
