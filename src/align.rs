//! Bidirectional edit frontiers for local changes, sparse matching for
//! larger gaps. Emit only boundaries, never store the full edit history.
use crate::Edit;
use std::collections::HashMap;
use std::hash::Hash;

const MAX_RADIUS: usize = 512;
const MAX_DEPTH: u32 = 24;

pub(crate) fn run<T: Eq + Hash>(a: &[T], b: &[T], exact: bool, emit: impl FnMut(Edit)) {
    solve(a, b, exact, None, emit)
}

pub(crate) fn text(a: &[&str], b: &[&str], emit: impl FnMut(Edit)) {
    solve(a, b, false, Some(crate::index::indexed), emit)
}

type Index<T> = fn(&[T], &[T], usize, &mut dyn FnMut(Edit)) -> Option<()>;

fn solve<T: Eq + Hash>(
    a: &[T],
    b: &[T],
    exact: bool,
    index: Option<Index<T>>,
    mut emit: impl FnMut(Edit),
) {
    let mut pending: Option<Edit> = None;
    let mut solver = Solver {
        exact,
        index,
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

struct Solver<T, F> {
    index: Option<Index<T>>,
    exact: bool,
    fronts: Vec<isize>,
    output: F,
}

impl<T: Eq + Hash, F: FnMut(Edit)> Solver<T, F> {
    fn visit(&mut self, a: &[T], b: &[T], x: usize, y: usize, depth: u32) {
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
        // A nonempty one-sided edit after trimming must have at least
        // two extra tokens, one at each end. This also handles a single
        // surviving token surrounded by insertions or deletions.
        if a.len().abs_diff(b.len()) >= 2 && self.one_sided(a, b, x, y) {
            return;
        }
        // With no one-sided script, a lone token cannot match. A large
        // homogeneous region can also be ruled out with one linear pass.
        if a.len().min(b.len()) > 1
            && !(a.len() > 64 && a.iter().all(|v| v == &a[0]) && !b.contains(&a[0]))
        {
            if depth < MAX_DEPTH && self.try_split(a, b, x, y, depth) {
                return;
            }
            if depth < MAX_DEPTH
                && let Some((anchors, complete)) = sparse(a, b, self.exact)
            {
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
            if self.exact {
                // A fixed split on one axis keeps stack depth logarithmic
                // even for very skewed inputs.
                let i = a.len() / 2;
                let j = middle_column(a, b, i);
                self.visit(&a[..i], &b[..j], x, y, depth + 1);
                self.visit(&a[i..], &b[j..], x + i, y + j, depth + 1);
                return;
            }
        }
        (self.output)(Edit {
            old: x..x + a.len(),
            new: y..y + b.len(),
        });
    }

    fn try_split(&mut self, a: &[T], b: &[T], x: usize, y: usize, depth: u32) -> bool {
        let shorter = a.len().min(b.len());
        let budget = (shorter / 64).clamp(128, MAX_RADIUS);
        let mut point = None;
        // Only index the trimmed root. Try a short wave first so a few
        // changes far apart don't require a table for the entire file.
        if let Some(index) = self.index.take().filter(|_| shorter >= 16) {
            // The number of diagonal steps is quadratic in the radius.
            // Keep this first attempt linear in the shorter input.
            let radius = (shorter.isqrt() / 4).clamp(4, budget);
            point = midpoint(a, b, &mut self.fronts, radius);
            if point.is_none()
                && index(a, b, budget, &mut |e| {
                    (self.output)(Edit {
                        old: x + e.old.start..x + e.old.end,
                        new: y + e.new.start..y + e.new.end,
                    });
                })
                .is_some()
            {
                return true;
            }
        }
        let Some((i, j)) = point.or_else(|| midpoint(a, b, &mut self.fronts, budget)) else {
            return false;
        };
        self.visit(&a[..i], &b[..j], x, y, depth + 1);
        self.visit(&a[i..], &b[j..], x + i, y + j, depth + 1);
        true
    }

    // If every shorter-side token survives, the length difference is both
    // a lower bound and the exact edit cost. Prove this before emitting any
    // edits, then replay greedily so there is no need to buffer matches.
    fn one_sided(&mut self, a: &[T], b: &[T], x: usize, y: usize) -> bool {
        let insertion = a.len() < b.len();
        let (short, long) = if insertion { (a, b) } else { (b, a) };
        if !subsequence(short, long) {
            return false;
        }
        let mut gap = |i, start, end| {
            (self.output)(if insertion {
                Edit {
                    old: x + i..x + i,
                    new: y + start..y + end,
                }
            } else {
                Edit {
                    old: x + start..x + end,
                    new: y + i..y + i,
                }
            });
        };
        let mut j = 0;
        for (i, token) in short.iter().enumerate() {
            let start = j;
            while token != &long[j] {
                j += 1;
            }
            if start < j {
                gap(i, start, j);
            }
            j += 1;
        }
        if j < long.len() {
            gap(short.len(), j, long.len());
        }
        true
    }
}

// A failed match can skip at most the length difference.
pub(super) fn subsequence<T: Eq>(short: &[T], long: &[T]) -> bool {
    let extra = long.len() - short.len();
    let mut skipped = 0;
    for (i, token) in short.iter().enumerate() {
        while token != &long[i + skipped] {
            skipped += 1;
            if skipped > extra {
                return false;
            }
        }
    }
    true
}

// Each diagonal stores the furthest x reached for k = x - y. The
// opposing wave uses k' = len(a) - len(b) - k. A crossing locates a
// shortest path without saving a triangular table of predecessors.
fn midpoint<T: Eq>(
    a: &[T],
    b: &[T],
    storage: &mut Vec<isize>,
    budget: usize,
) -> Option<(usize, usize)> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let delta = n - m;
    if delta.unsigned_abs() > 2 * budget {
        return None;
    }
    let radius = budget.min((a.len() + b.len()).div_ceil(2)) as isize;
    let center = radius + 1;
    let width = (2 * center + 1) as usize;
    // Every layer reads only its predecessor's diagonals. Reuse storage
    // without clearing the whole wavefront for each recursive split.
    let mut local = [-1; 2 * (2 * 8 + 3)];
    let used = if 2 * width <= local.len() {
        &mut local[..2 * width]
    } else {
        if storage.len() < 2 * width {
            storage.resize(2 * width, -1);
        }
        &mut storage[..2 * width]
    };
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

type Anchors = (Vec<(usize, usize)>, bool);

// Hunt-Szymanski on rare tokens. The occurrence lists are threaded in
// one flat array, so a file with unique lines needs no per-line allocation.
// Exact mode must see every pair, so decline dense inputs and use
// Hirschberg there. Otherwise refine only the gaps between rare anchors.
fn sparse<T: Eq + Hash>(a: &[T], b: &[T], exact: bool) -> Option<Anchors> {
    const NONE: usize = usize::MAX;
    let mut heads: HashMap<&T, (usize, usize, usize)> = HashMap::new();
    let mut prev = Vec::with_capacity(b.len());
    for (j, key) in b.iter().enumerate() {
        // Avoid repeated rehashing for high-cardinality inputs without
        // reserving a full-size map for homogeneous or repetitive text.
        if j == 64 && heads.len() > 32 {
            heads.reserve((b.len() - j).min(65_536));
        }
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
    // If the entire match matrix is already increasing, all its pairs
    // are the LCS and there is no need to build predecessor links.
    let mut ordered = Some(Vec::new());
    for (i, key) in a.iter().enumerate() {
        if let Some((j, right, left)) = heads.get_mut(key) {
            *left += 1;
            if let Some(matches) = &mut ordered {
                if *right == 1 && matches.last().is_none_or(|&(_, last)| last < *j) {
                    matches.push((i, *j));
                } else {
                    ordered = None;
                }
            }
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
    if let Some(matches) = ordered {
        return Some((matches, true));
    }
    let anchors_only = !exact && unique > 0 && repeated;
    let complete = !anchors_only && pairs <= a.len().saturating_add(b.len()).saturating_mul(4);
    if exact && !complete {
        return None;
    }
    let mut tails: Vec<usize> = Vec::with_capacity(unique);
    let mut links: Vec<Link> = Vec::with_capacity(unique);
    for (i, key) in a.iter().enumerate() {
        let Some(&(mut j, count, left_count)) = heads.get(key) else {
            continue;
        };
        if (anchors_only && (count > 1 || left_count > 1)) || (!complete && count > 4) {
            continue;
        }
        while j != NONE {
            let k = if tails.last().is_none_or(|&idx| links[idx].right < j) {
                tails.len()
            } else {
                tails.partition_point(|&idx| links[idx].right < j)
            };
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
        return Some((matches, true));
    }
    let mut matches = Vec::with_capacity(tails.len());
    let mut idx = tails.last().copied().unwrap_or(NONE);
    while idx != NONE {
        let node = links[idx];
        matches.push((node.left, node.right));
        idx = node.prev;
    }
    matches.reverse();
    Some((matches, complete))
}
