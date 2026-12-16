use crate::{Change, Edit, align};

/// Borrow lines including their original LF, CRLF or CR terminator.
/// No synthetic empty line is added at EOF.
pub fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    each_line(text, |line| out.push(line));
    out
}

// Each byte contributes one high bit if it equals LF. Masking the high
// bit before adding prevents carries between bytes, including adjacent LFs.
fn each_lf<'a>(text: &'a str, mut visit: impl FnMut(&'a str)) {
    const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
    let (chunks, rest) = text.as_bytes().as_chunks::<8>();
    let mut start = 0;
    for (i, &chunk) in chunks.iter().enumerate() {
        let x = u64::from_le_bytes(chunk) ^ u64::from_le_bytes([b'\n'; 8]);
        let mut matches = !(((x & LOW) + LOW) | x | LOW);
        while matches != 0 {
            let end = i * 8 + (matches.trailing_zeros() / 8) as usize + 1;
            visit(&text[start..end]);
            start = end;
            matches &= matches - 1;
        }
    }
    for (i, &byte) in rest.iter().enumerate() {
        if byte == b'\n' {
            let end = chunks.len() * 8 + i + 1;
            visit(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        visit(&text[start..]);
    }
}

// CRLF can use the LF scanner too. Fixed-size reductions let LLVM check
// entire vectors without a data-dependent branch per byte.
fn has_lone_cr(text: &str) -> bool {
    let bytes = text.as_bytes();
    let Some((&last, prefix)) = bytes.split_last() else {
        return false;
    };
    let (blocks, tail) = bytes.as_chunks::<64>();
    if !blocks
        .iter()
        .any(|b| b.iter().fold(false, |any, &c| any | (c == b'\r')))
        && !tail.contains(&b'\r')
    {
        return false;
    }
    if last == b'\r' {
        return true;
    }
    let (left, rest) = prefix.as_chunks::<64>();
    let (right, following) = bytes[1..].as_chunks::<64>();
    left.iter()
        .zip(right)
        .any(|(a, b)| (0..64).fold(false, |any, i| any | ((a[i] == b'\r') & (b[i] != b'\n'))))
        || rest
            .iter()
            .zip(following)
            .any(|(&a, &b)| a == b'\r' && b != b'\n')
}

pub(crate) fn each_line<'a>(text: &'a str, mut visit: impl FnMut(&'a str)) {
    if !has_lone_cr(text) {
        each_lf(text, visit);
        return;
    }
    let mut start = 0;
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b'\r' || c == b'\n' {
            if c == b'\r' && b.get(i) == Some(&b'\n') {
                i += 1;
            }
            visit(&text[start..i]);
            start = i;
        }
    }
    if start < text.len() {
        visit(&text[start..]);
    }
}

/// Stream a line comparison. Equal prefixes and suffixes are visited
/// directly, with line slices allocated only for the differing middle.
pub fn compare_lines<'a>(old: &'a str, new: &'a str, mut emit: impl FnMut(Change, &'a str)) {
    let (front, tail) = edges(old.as_bytes(), new.as_bytes());
    each_line(&old[..front], |line| emit(Change::Equal, line));
    let a = &old[front..old.len() - tail];
    let b = &new[front..new.len() - tail];
    // Matching outer rows are already stripped. A lone middle row on
    // either side of a one-line replacement cannot match its counterpart.
    let single = |s: &str| {
        let body = s
            .strip_suffix("\r\n")
            .or_else(|| s.strip_suffix(['\r', '\n']))
            .unwrap_or(s);
        !body.contains(['\r', '\n'])
    };
    if a.is_empty() || b.is_empty() || (single(a) && single(b)) {
        each_line(a, |line| emit(Change::Delete, line));
        each_line(b, |line| emit(Change::Insert, line));
    } else if let Some(changes) = substitutions(a, b) {
        for c in changes {
            each_lf(c.equal, |s| emit(Change::Equal, s));
            emit(Change::Delete, c.old);
            emit(Change::Insert, c.new);
        }
    } else {
        compare(&lines(a), &lines(b), &mut emit);
    }
    each_line(&old[old.len() - tail..], |line| emit(Change::Equal, line));
}

// Return the number of shared bytes in the prefix and suffix, trimmed to
// complete line boundaries on *both* sides. A mismatch can occur inside an
// UTF-8 scalar or at the boundary between lone CR and CRLF.
pub(crate) fn edges(a: &[u8], b: &[u8]) -> (usize, usize) {
    let limit = a.len().min(b.len());
    // Comparing large blocks helps long equal edges. Keep this out of
    // common_bytes, which also runs between nearby substitutions.
    const BLOCK: usize = 32 * 1024;
    let mut front = 0;
    while front + BLOCK <= limit && a[front..front + BLOCK] == b[front..front + BLOCK] {
        front += BLOCK;
    }
    front += common_bytes(&a[front..], &b[front..]);
    if front == a.len() && front == b.len() {
        return (front, 0);
    }
    let boundary = |s: &[u8], i: usize| {
        i == 0 || s[i - 1] == b'\n' || (s[i - 1] == b'\r' && s.get(i) != Some(&b'\n'))
    };
    while !boundary(a, front) || !boundary(b, front) {
        front -= 1;
    }
    let mut tail = 0;
    while tail + BLOCK <= limit - front
        && a[a.len() - tail - BLOCK..a.len() - tail] == b[b.len() - tail - BLOCK..b.len() - tail]
    {
        tail += BLOCK;
    }
    while tail + 64 <= limit - front
        && a[a.len() - tail - 64..a.len() - tail] == b[b.len() - tail - 64..b.len() - tail]
    {
        tail += 64;
    }
    while tail < limit - front && a[a.len() - tail - 1] == b[b.len() - tail - 1] {
        tail += 1;
    }
    while tail != 0 && (!boundary(a, a.len() - tail) || !boundary(b, b.len() - tail)) {
        tail -= 1;
    }
    (front, tail)
}

/// Borrow alternating runs of Unicode whitespace and non-whitespace.
pub fn words(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut previous = false;
    for (i, ch) in text.char_indices() {
        let next = ch.is_whitespace();
        if previous != next && i != 0 {
            parts.push(&text[start..i]);
            start = i;
        }
        previous = next;
    }
    if start < text.len() {
        parts.push(&text[start..]);
    }
    parts
}

/// Visit equal, deleted and inserted tokens in order. Within replacements
/// all deletions come before insertions. The slices can use any segmentation.
pub fn compare<'a>(old: &[&'a str], new: &[&'a str], mut emit: impl FnMut(Change, &'a str)) {
    let mut previous = 0;
    let mut replace = |e: Edit| {
        for &s in &old[previous..e.old.start] {
            emit(Change::Equal, s);
        }
        previous = e.old.end;
        for &s in &old[e.old] {
            emit(Change::Delete, s);
        }
        for &s in &new[e.new] {
            emit(Change::Insert, s);
        }
    };
    if let Some(positions) = isolated_positions(old, new) {
        for i in positions {
            replace(Edit {
                old: i..i + 1,
                new: i..i + 1,
            });
        }
    } else {
        align::text(old, new, replace);
    }
    for &s in &old[previous..] {
        emit(Change::Equal, s);
    }
}

struct Replacement<'a> {
    equal: &'a str,
    old: &'a str,
    new: &'a str,
}

// A run of substitutions at corresponding positions is shortest if the
// deleted and inserted multisets have no tokens in common. The equal rows
// then exhaust the multiset intersection, an upper bound on every LCS.
// Sort references by token and side. An overlap puts the same token
// with opposite tags in adjacent slots. No hash or copied strings.
fn disjoint<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>) -> bool {
    let mut keys: Vec<_> = pairs.flat_map(|(a, b)| [(a, false), (b, true)]).collect();
    keys.sort_unstable();
    !keys
        .windows(2)
        .any(|p| p[0].1 != p[1].1 && p[0].0 == p[1].0)
}

// Apply the same rule to pre-split tokens so both entry points pick
// the same alignment even when repeated lines allow several shortest paths.
fn isolated_positions(old: &[&str], new: &[&str]) -> Option<Vec<usize>> {
    if old.len() != new.len() || old.len() < 3 {
        return None;
    }
    let mut positions = Vec::new();
    for (i, (a, b)) in old.iter().zip(new).enumerate() {
        if a != b {
            if positions.last().is_some_and(|&last| last + 1 == i) {
                return None;
            }
            positions.push(i);
        }
    }
    (positions.len() < 2 || disjoint(positions.iter().map(|&i| (old[i], new[i]))))
        .then_some(positions)
}

fn substitutions<'a>(mut a: &'a str, mut b: &'a str) -> Option<Vec<Replacement<'a>>> {
    // Let short inputs use the pre-split version below the setup cost
    // of two additional scans. A bare CR needs the mixed-ending splitter.
    if a.len().min(b.len()) < 512 || has_lone_cr(a) || has_lone_cr(b) {
        return None;
    }
    // Edges already removed the common last rows. Each entry holds the
    // equal run before a mismatch, then one complete line from each input.
    let mut changes = Vec::new();
    while !a.is_empty() && !b.is_empty() {
        let common = common_bytes(a.as_bytes(), b.as_bytes());
        let start = a.as_bytes()[..common]
            .iter()
            .rposition(|&x| x == b'\n')
            .map_or(0, |i| i + 1);
        // Adjacent mismatches usually indicate a shift. Avoid speculative
        // work on unrelated files and let the general solver group deletions.
        if start == 0 && !changes.is_empty() {
            return None;
        }
        let end = |s: &str| {
            s.as_bytes()[common..]
                .iter()
                .position(|&x| x == b'\n')
                .map_or(s.len(), |i| common + i + 1)
        };
        let x = end(a);
        let y = end(b);
        if x == start || y == start {
            return None;
        }
        changes.push(Replacement {
            equal: &a[..start],
            old: &a[start..x],
            new: &b[start..y],
        });
        a = &a[x..];
        b = &b[y..];
    }
    (a.is_empty() && b.is_empty() && disjoint(changes.iter().map(|c| (c.old, c.new))))
        .then_some(changes)
}

// Skip large equal regions first. The first different byte can be inside
// a multi-byte character. Callers round back to complete line boundaries.
fn common_bytes(a: &[u8], b: &[u8]) -> usize {
    let limit = a.len().min(b.len());
    let mut front = 0;
    while front + 64 <= limit && a[front..front + 64] == b[front..front + 64] {
        front += 64;
    }
    while let (Some(&l), Some(&r)) = (a[front..].first_chunk(), b[front..].first_chunk()) {
        let l = u64::from_le_bytes(l);
        let r = u64::from_le_bytes(r);
        if l != r {
            return front + (l ^ r).trailing_zeros() as usize / 8;
        }
        front += 8;
    }
    while front < limit && a[front] == b[front] {
        front += 1;
    }
    front
}
