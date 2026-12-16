//! Bidirectional edit frontiers for local changes, sparse matching for
//! larger gaps. Emit only boundaries, never store the full edit history.
use crate::Edit;
use std::collections::HashMap;
use std::hash::Hash;

const MAX_RADIUS: usize = 512;
const MAX_DEPTH: u32 = 24;

pub(crate) fn run<T: Eq + Hash>(a: &[T], b: &[T], exact: bool, mut emit: impl FnMut(Edit)) {
    let mut pending: Option<Edit> = None;
    let mut solver = Solver {
        exact,
        fronts: Vec::new(),
        output: |edit: Edit| {
            if let Some(last) = &mut pending
                && last.old.end == edit.old.start
                && last.new.end == edit.new.start
            {
                last.old.end = edit.old.end;
                last.new.end = edit.new.end;
            } else if let Some(done) = pending.replace(edit) {
                emit(done);
            }
        },
    };
    solver.visit(a, b, 0, 0, 0);
    if let Some(last) = pending {
        emit(last);
    }
}

struct Solver<F> {
    exact: bool,
    fronts: Vec<isize>,
    output: F,
}

impl<F: FnMut(Edit)> Solver<F> {
    fn visit<T: Eq + Hash>(&mut self, a: &[T], b: &[T], x: usize, y: usize, depth: u32) {
        let start = a.iter().zip(b).take_while(|(l, r)| l == r).count();
        let (x, y) = (x + start, y + start);
        let (a, b) = (&a[start..], &b[start..]);
        let end = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take_while(|(l, r)| l == r)
            .count();
        let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
        if a.is_empty() && b.is_empty() {
            return;
        }
        if !a.is_empty() && !b.is_empty() {
            if a.len() == 1 || b.len() == 1 {
                let found = if a.len() == 1 {
                    b.iter().position(|v| v == &a[0]).map(|j| (0, j))
                } else {
                    a.iter().position(|v| v == &b[0]).map(|i| (i, 0))
                };
                if let Some((i, j)) = found {
                    (self.output)(Edit {
                        old: x..x + i,
                        new: y..y + j,
                    });
                    (self.output)(Edit {
                        old: x + i + 1..x + a.len(),
                        new: y + j + 1..y + b.len(),
                    });
                    return;
                }
            } else if a.len() > 64 && a.iter().all(|v| v == &a[0]) && !b.contains(&a[0]) {
                // A homogeneous region can be ruled out in one pass.
            } else if depth < MAX_DEPTH
                && let Some((i, j)) = midpoint(a, b, &mut self.fronts)
            {
                self.visit(&a[..i], &b[..j], x, y, depth + 1);
                self.visit(&a[i..], &b[j..], x + i, y + j, depth + 1);
                return;
            } else if self.exact {
                // A fixed split on one axis keeps stack depth logarithmic
                // even for very skewed inputs.
                let i = a.len() / 2;
                let j = middle_column(a, b, i);
                self.visit(&a[..i], &b[..j], x, y, depth + 1);
                self.visit(&a[i..], &b[j..], x + i, y + j, depth + 1);
                return;
            } else if depth < MAX_DEPTH {
                let (anchors, complete) = sparse(a, b);
                if !anchors.is_empty() {
                    let (mut l, mut r) = (0, 0);
                    for (i, j) in anchors.into_iter().chain([(a.len(), b.len())]) {
                        if l < i || r < j {
                            if complete {
                                (self.output)(Edit {
                                    old: x + l..x + i,
                                    new: y + r..y + j,
                                });
                            } else {
                                self.visit(&a[l..i], &b[r..j], x + l, y + r, depth + 1);
                            }
                        }
                        l = i + 1;
                        r = j + 1;
                    }
                    return;
                }
            }
        }
        (self.output)(Edit {
            old: x..x + a.len(),
            new: y..y + b.len(),
        });
    }
}

// Each diagonal stores the furthest x reached for k = x - y. The
// opposing wave uses k' = len(a) - len(b) - k. A crossing locates a
// shortest path without saving a triangular table of predecessors.
fn midpoint<T: Eq>(a: &[T], b: &[T], storage: &mut Vec<isize>) -> Option<(usize, usize)> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let delta = n - m;
    // Grow the wavefront on longer files to avoid indexing thousands
    // of unchanged rows for a few hundred scattered changes.
    let budget = (a.len().min(b.len()) / 64).clamp(128, MAX_RADIUS);
    if delta.unsigned_abs() > 2 * budget {
        return None;
    }
    let radius = budget.min((a.len() + b.len()).div_ceil(2)) as isize;
    let center = radius + 1;
    let width = (2 * center + 1) as usize;
    storage.resize(2 * width, -1);
    let used = &mut storage[..2 * width];
    used.fill(-1);
    let (front, back) = used.split_at_mut(width);
    front[center as usize + 1] = 0;
    back[center as usize + 1] = 0;
    for d in 0..=radius {
        for reverse in [false, true] {
            let (wave, other) = if reverse {
                (&mut *back, &*front)
            } else {
                (&mut *front, &*back)
            };
            let peer_radius = if reverse { d } else { d - 1 };
            let opposite_turn = delta % 2 == 0;
            let mut k = -d;
            while k <= d {
                let idx = (center + k) as usize;
                let mut x = if k == -d || (k != d && wave[idx - 1] < wave[idx + 1]) {
                    wave[idx + 1]
                } else {
                    wave[idx - 1] + 1
                };
                let mut y = x - k;
                while x < n
                    && y < m
                    && if reverse {
                        a[(n - x - 1) as usize] == b[(m - y - 1) as usize]
                    } else {
                        a[x as usize] == b[y as usize]
                    }
                {
                    x += 1;
                    y += 1;
                }
                wave[idx] = x;
                let peer = delta - k;
                if reverse == opposite_turn
                    && peer.abs() <= peer_radius
                    && x <= n
                    && y <= m
                    && other[(center + peer) as usize] >= n - x
                {
                    let (u, v) = if reverse { (n - x, m - y) } else { (x, y) };
                    if (u != 0 || v != 0) && (u != n || v != m) {
                        return Some((u as usize, v as usize));
                    }
                }
                k += 2;
            }
        }
    }
    None
}

// Hirschberg split for exact mode. Compute two LCS lengths per column.
fn middle_column<T: Eq>(a: &[T], b: &[T], i: usize) -> usize {
    let row = |xs: &[T], reverse: bool| {
        let mut lengths = vec![0usize; b.len() + 1];
        for u in 0..xs.len() {
            let x = &xs[if reverse { xs.len() - 1 - u } else { u }];
            let mut last = 0;
            for v in 0..b.len() {
                let y = &b[if reverse { b.len() - 1 - v } else { v }];
                let score = if x == y {
                    last + 1
                } else {
                    lengths[v].max(lengths[v + 1])
                };
                last = std::mem::replace(&mut lengths[v + 1], score);
            }
        }
        lengths
    };
    let f = row(&a[..i], false);
    let r = row(&a[i..], true);
    (0..=b.len())
        .max_by_key(|&j| f[j] + r[b.len() - j])
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
struct Link {
    left: usize,
    right: usize,
    prev: usize,
}

// Hunt-Szymanski on rare tokens. The occurrence lists are threaded in
// one flat array, so a file with unique lines needs no per-line allocation.
// A dense match matrix gets a second pass in the gaps between anchors.
fn sparse<T: Eq + Hash>(a: &[T], b: &[T]) -> (Vec<(usize, usize)>, bool) {
    const NONE: usize = usize::MAX;
    let mut heads: HashMap<&T, (usize, usize, usize)> = HashMap::new();
    let mut prev = Vec::with_capacity(b.len());
    for (j, key) in b.iter().enumerate() {
        let head = heads.entry(key).or_insert((NONE, 0, 0));
        prev.push(head.0);
        *head = (j, head.1 + 1, 0);
    }
    // A unique divider between duplicate sections is often more useful
    // than matching a few extra lines across it. Pin unique pairs first,
    // then refine the gaps locally when repeated keys were skipped.
    let mut unique = 0;
    let mut repeated = false;
    let mut pairs = 0usize;
    for key in a {
        if let Some((_, right, left)) = heads.get_mut(key) {
            *left += 1;
            pairs = pairs.saturating_add(*right);
            match (*right, *left) {
                (1, 1) => unique += 1,
                (1, 2) => {
                    unique -= 1;
                    repeated = true;
                }
                _ => repeated = true,
            }
        }
    }
    let anchors_only = unique > 0 && repeated;
    let complete = !anchors_only && pairs <= a.len().saturating_add(b.len()).saturating_mul(4);
    let mut tails: Vec<usize> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    for (i, key) in a.iter().enumerate() {
        let Some(&(mut j, count, left_count)) = heads.get(key) else {
            continue;
        };
        if (anchors_only && (count > 1 || left_count > 1)) || (!complete && count > 4) {
            continue;
        }
        while j != NONE {
            let k = tails.partition_point(|&idx| links[idx].right < j);
            if k == tails.len() || links[tails[k]].right > j {
                let idx = links.len();
                links.push(Link {
                    left: i,
                    right: j,
                    prev: if k == 0 { NONE } else { tails[k - 1] },
                });
                if k == tails.len() {
                    tails.push(idx);
                } else {
                    tails[k] = idx;
                }
            }
            j = prev[j];
        }
    }
    if tails.is_empty() && !complete {
        // Dense repeats only. Pair occurrences monotonically in reverse.
        let mut matches = Vec::new();
        let mut bound = b.len();
        for (i, key) in a.iter().enumerate().rev() {
            let Some((j, _, _)) = heads.get_mut(key) else {
                continue;
            };
            while *j != NONE && *j >= bound {
                *j = prev[*j];
            }
            if *j != NONE {
                matches.push((i, *j));
                bound = *j;
            }
        }
        matches.reverse();
        return (matches, true);
    }
    let mut matches = Vec::with_capacity(tails.len());
    let mut idx = tails.last().copied().unwrap_or(NONE);
    while idx != NONE {
        let node = links[idx];
        matches.push((node.left, node.right));
        idx = node.prev;
    }
    matches.reverse();
    (matches, complete)
}
