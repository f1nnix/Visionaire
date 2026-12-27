//! One number for each line, kept in short blocks.
//!
//! The rows a line takes on the screen are kept here, and the lexer's state
//! at its start. Lines come and go in the middle at the cost of one block;
//! sums over all lines are rebuilt from the blocks, a few thousand of them
//! for a file of millions of lines.

use std::ops::Range;

const BLOCK: usize = 1024;

/// A line inside a fold: it keeps its rows for later but takes no room now.
pub const HIDDEN: u32 = 1 << 31;

fn weight(v: u32) -> u64 {
    if v & HIDDEN != 0 { 0 } else { v as u64 }
}

#[derive(Clone, Default, Debug)]
struct Block {
    v: Vec<u32>,
    sum: u64,
}

impl Block {
    fn new(v: Vec<u32>) -> Block {
        let sum = v.iter().map(|&x| weight(x)).sum();
        Block { v, sum }
    }
}

#[derive(Clone, Default, Debug)]
pub struct LineVec {
    blocks: Vec<Block>,
    /// The lines and the sum before each block, and after the last.
    before: Vec<(usize, u64)>,
}

impl LineVec {
    pub fn filled(n: usize, value: u32) -> LineVec {
        LineVec::from_iter(std::iter::repeat_n(value, n))
    }

    fn index(&mut self, from: usize) {
        self.before.truncate(from + 1);
        if self.before.is_empty() {
            self.before.push((0, 0));
        }
        for i in self.before.len() - 1..self.blocks.len() {
            let (n, s) = self.before[i];
            self.before.push((n + self.blocks[i].v.len(), s + self.blocks[i].sum));
        }
    }

    pub fn len(&self) -> usize {
        self.before.last().map_or(0, |b| b.0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn total(&self) -> u64 {
        self.before.last().map_or(0, |b| b.1)
    }

    fn block_of(&self, i: usize) -> usize {
        self.before.partition_point(|b| b.0 <= i).saturating_sub(1).min(self.blocks.len().saturating_sub(1))
    }

    pub fn get(&self, i: usize) -> u32 {
        let b = self.block_of(i);
        self.blocks.get(b).and_then(|k| k.v.get(i - self.before[b].0)).copied().unwrap_or(0)
    }

    pub fn set(&mut self, i: usize, value: u32) {
        let b = self.block_of(i);
        let k = i - self.before[b].0;
        let old = self.blocks[b].v[k];
        if old == value {
            return;
        }
        self.blocks[b].v[k] = value;
        let (o, n) = (weight(old), weight(value));
        if o != n {
            self.blocks[b].sum = self.blocks[b].sum - o + n;
            for s in &mut self.before[b + 1..] {
                s.1 = s.1 - o + n;
            }
        }
    }

    /// Changes many values in place; the sums are made again once.
    pub fn update(&mut self, r: Range<usize>, mut f: impl FnMut(usize, u32) -> u32) {
        if r.is_empty() {
            return;
        }
        let first = self.block_of(r.start);
        let mut b = first;
        while b < self.blocks.len() && self.before[b].0 < r.end {
            let at = self.before[b].0;
            let block = &mut self.blocks[b];
            let (s, e) = (r.start.max(at) - at, (r.end - at).min(block.v.len()));
            for k in s..e {
                block.v[k] = f(at + k, block.v[k]);
            }
            block.sum = block.v.iter().map(|&x| weight(x)).sum();
            b += 1;
        }
        self.index(first);
    }

    pub fn splice(&mut self, r: Range<usize>, new: impl IntoIterator<Item = u32>) {
        let new: Vec<u32> = new.into_iter().collect();
        if self.blocks.is_empty() {
            *self = LineVec::from_iter(new);
            return;
        }
        let first = self.block_of(r.start);
        let last = if r.is_empty() { first } else { self.block_of(r.end - 1).max(first) };
        let head = r.start - self.before[first].0;
        let tail = r.end - self.before[last].0;
        if first == last && self.blocks[first].v.len() + new.len() - (tail - head) <= 2 * BLOCK {
            let more = self.blocks.len() > 1;
            let b = &mut self.blocks[first];
            b.v.splice(head..tail, new);
            if b.v.is_empty() && more {
                self.blocks.remove(first);
            } else {
                b.sum = b.v.iter().map(|&x| weight(x)).sum();
            }
        } else {
            let mut all = self.blocks[first].v[..head].to_vec();
            all.extend(new);
            all.extend_from_slice(&self.blocks[last].v[tail..]);
            self.blocks.splice(first..=last, all.chunks(BLOCK).map(|c| Block::new(c.to_vec())));
        }
        self.index(first);
    }

    /// The sum of all before line `i`.
    pub fn sum_before(&self, i: usize) -> u64 {
        if i >= self.len() {
            return self.total();
        }
        let b = self.block_of(i);
        let (at, sum) = self.before[b];
        sum + self.blocks[b].v[..i - at].iter().map(|&x| weight(x)).sum::<u64>()
    }

    /// The line that holds unit `s` of the sum, and how far inside it.
    pub fn find(&self, s: u64) -> (usize, u64) {
        if s >= self.total() {
            // The last line that takes room.
            let mut i = self.len();
            while i > 0 {
                i -= 1;
                let w = weight(self.get(i));
                if w > 0 {
                    return (i, w - 1);
                }
            }
            return (0, 0);
        }
        let b = self.before.partition_point(|b| b.1 <= s) - 1;
        let (at, mut sum) = self.before[b];
        for (k, &v) in self.blocks[b].v.iter().enumerate() {
            let w = weight(v);
            if s < sum + w {
                return (at + k, s - sum);
            }
            sum += w;
        }
        unreachable!("the sums agree with the values")
    }
}

impl FromIterator<u32> for LineVec {
    fn from_iter<T: IntoIterator<Item = u32>>(it: T) -> LineVec {
        let all: Vec<u32> = it.into_iter().collect();
        let mut s = LineVec { blocks: all.chunks(BLOCK).map(|c| Block::new(c.to_vec())).collect(), before: vec![] };
        s.index(0);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrees_with_a_plain_list() {
        let mut x = 12345u64;
        let mut rand = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n.max(1) as u64) as usize
        };
        let mut v: Vec<u32> = (0..5000).map(|i| i % 4).collect();
        let mut t = LineVec::from_iter(v.iter().copied());
        for _ in 0..3000 {
            let a = rand(v.len() + 1);
            let b = (a + if rand(30) == 0 { rand(4000) } else { rand(3) }).min(v.len());
            let n = if rand(30) == 0 { rand(5000) } else { rand(3) };
            let new: Vec<u32> = (0..n).map(|i| if i % 7 == 0 { HIDDEN | 2 } else { i as u32 % 5 }).collect();
            v.splice(a..b, new.iter().copied());
            t.splice(a..b, new);
            if v.is_empty() {
                continue;
            }
            let i = rand(v.len());
            v[i] = 3;
            t.set(i, 3);
            let (a, b) = (rand(v.len()), rand(v.len()));
            t.update(a.min(b)..a.max(b), |_, x| x ^ 1);
            v[a.min(b)..a.max(b)].iter_mut().for_each(|x| *x ^= 1);
            let total: u64 = v.iter().map(|&x| weight(x)).sum();
            assert_eq!((t.len(), t.total()), (v.len(), total));
            let i = rand(v.len());
            assert_eq!(t.get(i), v[i]);
            let before: u64 = v[..i].iter().map(|&x| weight(x)).sum();
            assert_eq!(t.sum_before(i), before);
            if weight(v[i]) > 0 {
                assert_eq!(t.find(before), (i, 0));
            }
        }
    }
}
