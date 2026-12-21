//! A token shared by the two inputs gets its first right-hand position
//! as an ID. The same index tells us which tokens cannot match and which
//! are unique on both sides. All positions emitted to callers are original.
mod trace;

use crate::{Edit, align};
use trace::Trace;

const NONE: u32 = u32::MAX;
const PROBES: usize = 32;

// Generated rows can vary only in a narrow field anywhere inside the
// line. Mix every byte to avoid long probe chains on those tables.
// The fingerprint only locates a slot. Always check full equality.
fn fingerprint(text: &str) -> u32 {
    let b = text.as_bytes();
    let n = b.len();
    let (a, c) = if n >= 8 {
        let word = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        if n >= 16 {
            let mut left = word(0);
            let mut right = word(n - 8);
            let mut i = 8;
            while i + 24 <= n {
                left = (left ^ word(i)).wrapping_mul(0x9e3779b97f4a7c15);
                right = (right ^ word(i + 8)).wrapping_mul(0xd6e8feb86659fd93);
                i += 16;
            }
            (
                left ^ word(n - 16).rotate_left(17),
                right ^ word(i).rotate_left(37),
            )
        } else {
            (word(0), word(n - 8))
        }
    } else if n >= 4 {
        (
            u32::from_le_bytes(b[..4].try_into().unwrap()) as u64,
            u32::from_le_bytes(b[n - 4..].try_into().unwrap()) as u64,
        )
    } else if n != 0 {
        let bytes = [b[0], b[n / 2], b[n - 1], 0];
        (u32::from_le_bytes(bytes) as u64, 0)
    } else {
        (0, 0)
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
    // Matching rows often continue in order. Verify the next row by
    // content and reuse its canonical ID, even if it is repeated.
    let mut next = 0;
    for (i, &token) in a.iter().enumerate() {
        let id = if b.get(next) == Some(&token) {
            let id = ids[next];
            next += 1;
            id
        } else {
            let id = *lookup(&mut table, b, token)?;
            if id != NONE {
                next = id as usize + 1;
            }
            id
        };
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
        // Each excluded row costs one edit. Among the survivors, at least
        // the length difference must also be inserted or deleted.
        let lower_bound = missing + left.ids.len().abs_diff(right.ids.len());
        repeated_matches(&left, &right, &seen, lower_bound > 2 * budget, &mut matched);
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
    let a = &left.ids;
    let b = &right.ids;
    let mut pair = |i: usize, j: usize| matched(left.pos[i] as usize, right.pos[j] as usize);
    let mut scratch = Trace::default();
    // A single unique line can cross a much longer repeated match. Keep
    // anchors with substantial equal context and solve intervening gaps
    // together, leaving isolated candidates free to move.
    const RUN: usize = 32;
    // A long moved run can still cross a better match. Allow the full
    // length difference, then up to a quarter of the shorter side for
    // shifts that would have to be undone later.
    let max_shift = a.len().abs_diff(b.len()) + a.len().min(b.len()) / 4;
    let anchors = if over_budget && !Trace::small(a.len(), b.len()) && a != b {
        chain(a, seen)
    } else {
        Vec::new()
    };
    let (mut l, mut r, mut j) = (0, 0, 0);
    for i in anchors.into_iter().chain([a.len()]) {
        if i < l {
            continue;
        }
        if i == a.len() {
            j = b.len();
        } else {
            // Unique IDs are original right positions. The increasing
            // chain lets the cursor advance once over the filtered side.
            while right.pos[j] < a[i] {
                j += 1;
            }
            if j < r
                || i.abs_diff(j) > max_shift
                || a.len() - i < RUN
                || !b[j..].starts_with(&a[i..i + RUN])
            {
                continue;
            }
        }
        gap(
            &a[l..i],
            &b[r..j],
            &mut scratch,
            over_budget,
            seen.len(),
            |x, y| pair(l + x, r + y),
        );
        l = i;
        r = j;
        while l < a.len() && r < b.len() && a[l] == b[r] {
            pair(l, r);
            l += 1;
            r += 1;
        }
    }
}

fn gap(
    a: &[u32],
    b: &[u32],
    scratch: &mut Trace,
    over_budget: bool,
    domain: usize,
    mut emit: impl FnMut(usize, usize),
) {
    // Trimming can bring an otherwise oversized gap within the trace budget.
    let mut start = 0;
    while start < a.len() && start < b.len() && a[start] == b[start] {
        emit(start, start);
        start += 1;
    }
    let mut end = 0;
    while start + end < a.len().min(b.len()) && a[a.len() - 1 - end] == b[b.len() - 1 - end] {
        end += 1;
    }
    let x = &a[start..a.len() - end];
    let y = &b[start..b.len() - end];
    if !x.is_empty() && !y.is_empty() {
        // A short wave over the filtered IDs is cheaper than a large
        // trace when only a few edits remain.
        if Trace::small(x.len(), y.len()) || (over_budget && Trace::fits(x.len(), y.len())) {
            scratch.align(x, y, domain, |i, j| emit(start + i, start + j));
        } else {
            fallback(x, y, |i, j| emit(start + i, start + j));
        }
    }
    for i in (0..end).rev() {
        emit(a.len() - 1 - i, b.len() - 1 - i);
    }
}

// Convert edit ranges back to the unchanged pairs used by the index.
fn fallback(x: &[u32], y: &[u32], mut emit: impl FnMut(usize, usize)) {
    let (mut u, mut v) = (0, 0);
    align::run(x, y, false, |e| {
        while u < e.old.start {
            emit(u, v);
            u += 1;
            v += 1;
        }
        u = e.old.end;
        v = e.new.end;
    });
    while u < x.len() {
        emit(u, v);
        u += 1;
        v += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_fields_distribute_without_disabling_the_index() {
        // The original samples skipped this field and exhausted PROBES.
        let mut table = [NONE; 256];
        let rows: Vec<_> = (0..80)
            .map(|i| format!("{}{:03}{}\n", "x".repeat(20), i, "z".repeat(70)))
            .collect();
        let keys: Vec<_> = rows.iter().map(String::as_str).collect();
        for (i, &key) in keys.iter().enumerate() {
            let slot = lookup(&mut table, &keys, key).unwrap();
            assert_eq!(*slot, NONE);
            *slot = i as u32;
        }
    }

    #[test]
    fn probe_limit_rejects_mismatched_contents() {
        let mut table = [0; 64];
        assert!(lookup(&mut table, &["occupied"], "different").is_none());
    }
}
