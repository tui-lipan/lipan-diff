//! A token shared by the two inputs gets its first right-hand position
//! as an ID. The same index tells us which tokens cannot match and which
//! are unique on both sides. All positions emitted to callers are original.
use crate::{Edit, align};

const NONE: u32 = u32::MAX;
const PROBES: usize = 32;

// Sample both ends and the middle. This is only a table locator. Every
// candidate is checked by content, and long probe chains abort the attempt.
fn fingerprint(text: &str) -> u32 {
    let b = text.as_bytes();
    let n = b.len();
    let (a, c) = if n >= 8 {
        let word = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        if n >= 16 {
            let middle = if n > 32 { word((n - 8) / 2) } else { 0 };
            (
                word(0) ^ word(n - 16).rotate_left(17),
                word(n - 8) ^ word(8).rotate_left(37) ^ middle.rotate_left(11),
            )
        } else {
            (word(0), word(n - 8))
        }
    } else if n >= 4 {
        (
            u32::from_le_bytes(b[..4].try_into().unwrap()) as u64,
            u32::from_le_bytes(b[n - 4..].try_into().unwrap()) as u64,
        )
    } else {
        (b.iter().fold(0u64, |acc, &c| acc << 8 | u64::from(c)), 0)
    };
    let mixed = u128::from(a ^ 0x9e3779b97f4a7c15) * u128::from(c ^ 0xd6e8feb86659fd93 ^ n as u64);
    (mixed ^ (mixed >> 64)) as u32
}

fn lookup<'a>(table: &'a mut [u32], right: &[&str], key: &str) -> Option<&'a mut u32> {
    let mask = table.len() - 1;
    let mut idx = fingerprint(key) as usize & mask;
    // Triangular probing visits each slot in a power-of-two table.
    for step in 1..=PROBES {
        let slot = table[idx];
        if slot == NONE || right[slot as usize] == key {
            return Some(&mut table[idx]);
        }
        idx = idx.wrapping_add(step) & mask;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Occurrence {
    RightOnly,
    RightRepeated,
    Unique,
    Repeated,
}

struct Kept {
    ids: Vec<u32>,
    pos: Vec<u32>,
}

impl Kept {
    fn new(n: usize) -> Self {
        Self {
            ids: Vec::with_capacity(n),
            pos: Vec::with_capacity(n),
        }
    }

    // Compact the right-hand IDs in place once both sides have been seen.
    fn filter(mut ids: Vec<u32>, seen: &[Occurrence]) -> Self {
        let mut pos = Vec::with_capacity(ids.len());
        for j in 0..ids.len() {
            let id = ids[j];
            if matches!(seen[id as usize], Occurrence::Unique | Occurrence::Repeated) {
                ids[pos.len()] = id;
                pos.push(j as u32);
            }
        }
        ids.truncate(pos.len());
        Self { ids, pos }
    }

    fn push(&mut self, i: usize, id: u32) {
        self.ids.push(id);
        self.pos.push(i as u32);
    }
}

// A rotation of distinct tokens consists of two increasing runs in the
// opposite order. No subsequence can span both. Retain the longer one.
fn rotation(a: &[&str], b: &[&str], offset: usize, emit: &mut dyn FnMut(Edit)) -> bool {
    let split = a.len() - offset;
    if a[..split] != b[offset..] || a[split..] != b[..offset] {
        return false;
    }
    if split >= offset {
        emit(Edit {
            old: 0..0,
            new: 0..offset,
        });
        emit(Edit {
            old: split..a.len(),
            new: b.len()..b.len(),
        });
    } else {
        emit(Edit {
            old: 0..split,
            new: 0..0,
        });
        emit(Edit {
            old: a.len()..a.len(),
            new: offset..b.len(),
        });
    }
    true
}

pub(super) fn indexed(
    a: &[&str],
    b: &[&str],
    budget: usize,
    emit: &mut dyn FnMut(Edit),
) -> Option<()> {
    if a.len().max(b.len()) > u32::MAX as usize {
        return None;
    }
    let capacity = b.len().checked_mul(2)?.checked_next_power_of_two()?;
    if capacity > isize::MAX as usize / size_of::<u32>() {
        return None;
    }
    let mut table = vec![NONE; capacity];
    let mut ids = Vec::with_capacity(b.len());
    let mut seen = vec![Occurrence::RightOnly; b.len()];
    let mut distinct = true;
    for (j, &token) in b.iter().enumerate() {
        let slot = lookup(&mut table, b, token)?;
        if *slot == NONE {
            *slot = j as u32;
        } else {
            seen[*slot as usize] = Occurrence::RightRepeated;
            distinct = false;
        }
        ids.push(*slot);
    }
    if distinct && a.len() == b.len() {
        let offset = *lookup(&mut table, b, a[0])?;
        if offset != NONE && offset != 0 && rotation(a, b, offset as usize, emit) {
            return Some(());
        }
    }

    let mut left = Kept::new(a.len());
    let mut repeated = false;
    for (i, &token) in a.iter().enumerate() {
        let id = *lookup(&mut table, b, token)?;
        if id != NONE {
            left.push(i, id);
            let occurrence = &mut seen[id as usize];
            if *occurrence == Occurrence::RightOnly {
                *occurrence = Occurrence::Unique;
            } else {
                *occurrence = Occurrence::Repeated;
                repeated = true;
            }
        }
    }
    drop(table);
    // No failure beyond this point. Probes must all succeed before
    // committing to any alignment, since a callback cannot be undone.
    let (mut x, mut y) = (0, 0);
    let mut matched = |u: usize, v: usize| {
        if x != u || y != v {
            emit(Edit {
                old: x..u,
                new: y..v,
            });
        }
        x = u + 1;
        y = v + 1;
    };
    if !repeated {
        // Every possible match is a unique pair. The increasing chain
        // is the complete LCS, including when there are no matches.
        if left.ids.windows(2).all(|p| p[0] < p[1]) {
            for (&u, &v) in left.pos.iter().zip(&left.ids) {
                matched(u as usize, v as usize);
            }
        } else {
            for i in chain(&left.ids, &seen) {
                matched(left.pos[i] as usize, left.ids[i] as usize);
            }
        }
    } else {
        let right = Kept::filter(ids, &seen);
        let missing = (a.len() - left.ids.len()) + (b.len() - right.ids.len());
        repeated_matches(&left, &right, &seen, missing > 2 * budget, &mut matched);
    }
    matched(a.len(), b.len());
    Some(())
}

fn repeated_matches(
    left: &Kept,
    right: &Kept,
    seen: &[Occurrence],
    over_budget: bool,
    matched: &mut impl FnMut(usize, usize),
) {
    let n = left.ids.len();
    let m = right.ids.len();
    let mut pair = |i: usize, j: usize| matched(left.pos[i] as usize, right.pos[j] as usize);
    if left.ids == right.ids {
        for i in 0..n {
            pair(i, i);
        }
    } else if n.min(m) <= u128::BITS as usize && n.max(m) <= 1024 {
        // A single word spans the shorter side. Bound the trace at 16 KiB.
        if n <= m {
            bit_matches(&left.ids, &right.ids, seen.len(), pair);
        } else {
            bit_matches(&right.ids, &left.ids, seen.len(), |j, i| pair(i, j));
        }
    } else {
        // Every discarded token requires an edit. Only pin unique anchors
        // if even this lower bound exhausts the original search budget.
        let anchors = if over_budget {
            chain(&left.ids, seen)
        } else {
            Vec::new()
        };
        refine(left, right, anchors, matched);
    }
}

// Longest increasing subsequence of right positions with a unique
// counterpart. Skip binary search for matches already in order.
fn chain(ids: &[u32], seen: &[Occurrence]) -> Vec<usize> {
    let mut tails = Vec::<usize>::new();
    let mut predecessor = Vec::with_capacity(ids.len());
    for (i, &id) in ids.iter().enumerate() {
        if seen[id as usize] != Occurrence::Unique {
            predecessor.push(usize::MAX);
            continue;
        }
        let slot = if tails.last().is_none_or(|&prev| ids[prev] < id) {
            tails.len()
        } else {
            tails.partition_point(|&prev| ids[prev] < id)
        };
        predecessor.push(if slot == 0 {
            usize::MAX
        } else {
            tails[slot - 1]
        });
        if slot == tails.len() {
            tails.push(i);
        } else {
            tails[slot] = i;
        }
    }
    let mut prev = tails.last().copied().unwrap_or(usize::MAX);
    for idx in tails.iter_mut().rev() {
        *idx = prev;
        prev = predecessor[prev];
    }
    tails
}

// The left ID of an anchor is its original right position. Walk the
// filtered right positions monotonically to find each corresponding gap.
fn refine(left: &Kept, right: &Kept, anchors: Vec<usize>, matched: &mut impl FnMut(usize, usize)) {
    let (mut l, mut r) = (0, 0);
    for i in anchors.into_iter().chain([left.ids.len()]) {
        let stop = left.ids.get(i).copied().unwrap_or(NONE);
        let mut j = r;
        while j < right.pos.len() && right.pos[j] < stop {
            j += 1;
        }
        if l < i && r < j {
            let (mut x, mut y) = (l, r);
            align::run(&left.ids[l..i], &right.ids[r..j], false, |e| {
                while x < l + e.old.start {
                    matched(left.pos[x] as usize, right.pos[y] as usize);
                    x += 1;
                    y += 1;
                }
                x = l + e.old.end;
                y = r + e.new.end;
            });
            while x < i {
                matched(left.pos[x] as usize, right.pos[y] as usize);
                x += 1;
                y += 1;
            }
        }
        if i < left.ids.len() {
            matched(left.pos[i] as usize, stop as usize);
        }
        l = i + 1;
        r = j + 1;
    }
}

// A bit in column i means that extending the short prefix through i
// increases the LCS length by one. Subtraction borrows through each run
// up to the first possible match, advancing all prefix lengths at once.
// Save one word per row so the resulting matches can be traced backwards.
fn bit_matches(short: &[u32], long: &[u32], domain: usize, mut emit: impl FnMut(usize, usize)) {
    // Slot zero means absent. Reuse the first occurrence for each mask.
    let mut masks = [0_u128; 129];
    let mut slot = vec![0_u8; domain];
    for (i, &id) in short.iter().enumerate() {
        let entry = &mut slot[id as usize];
        if *entry == 0 {
            *entry = (i + 1) as u8;
        }
        masks[*entry as usize] |= 1 << i;
    }
    let mut state = 0_u128;
    let mut rows = Vec::with_capacity(long.len());
    for &id in long {
        let candidates = state | masks[slot[id as usize] as usize];
        state = candidates & !candidates.wrapping_sub((state << 1) | 1);
        rows.push(state);
    }
    let mut allowed = u128::MAX;
    let mut matches = Vec::with_capacity(state.count_ones() as usize);
    for (j, row) in rows.into_iter().enumerate().rev() {
        let active = row & allowed;
        if active == 0 {
            break;
        }
        // Columns beyond the last increase add no matches. At that
        // column we may take an equal pair, or skip this row on mismatch.
        let i = 127 - active.leading_zeros() as usize;
        if short[i] == long[j] {
            matches.push((i, j));
            allowed = (1 << i) - 1;
        }
    }
    for (i, j) in matches.into_iter().rev() {
        emit(i, j);
    }
}
