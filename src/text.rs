use crate::{Change, Edit, align};

/// Borrow lines including their original LF, CRLF or CR terminator.
/// No synthetic empty line is added at EOF.
pub fn lines(text: &str) -> Vec<&str> {
    // Reserve for typical source rows but cap the estimate for long lines.
    let mut out = Vec::with_capacity((text.len() / 16).min(4096));
    push_lines(text, &mut out);
    out
}

fn push_lines<'a>(text: &'a str, out: &mut Vec<&'a str>) {
    if has_lone_cr(text) {
        each_mixed(text, |line| out.push(line));
    } else {
        each_lf::<true>(text, |line| out.push(line));
    }
}

// Each LF contributes one high bit. Masking the high bits before adding
// prevents carries between bytes, including adjacent LFs.
fn lf_bits(chunk: [u8; 8]) -> u64 {
    const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
    let x = u64::from_le_bytes(chunk) ^ u64::from_le_bytes([b'\n'; 8]);
    !(((x & LOW) + LOW) | x | LOW)
}

#[inline(never)]
fn each_lf<'a, const PACK: bool>(text: &'a str, mut visit: impl FnMut(&'a str)) {
    let (chunks, rest) = text.as_bytes().as_chunks::<8>();
    let mut start = 0;
    let mut remaining = text;
    let mut end_line = |end: usize| {
        if PACK {
            let (line, rest) = remaining.split_at(end - start);
            visit(line);
            remaining = rest;
        } else {
            visit(&text[start..end]);
        }
        start = end;
    };
    // Pack four masks for irregular line lengths when building the index.
    // For streaming unchanged runs the cheaper word loop wins.
    let mut base = 0;
    if PACK {
        let (blocks, _) = chunks.as_chunks::<4>();
        // Multiplication gathers bits 7,15,...,63 into bits 56..63.
        let mask = |chunk| lf_bits(chunk).wrapping_mul(0x0002_0408_1020_4081) >> 56;
        for (i, &[a, b, c, d]) in blocks.iter().enumerate() {
            let mut hits = (mask(a) | (mask(b) << 8) | (mask(c) << 16) | (mask(d) << 24)) as u32;
            while hits != 0 {
                end_line(i * 32 + hits.trailing_zeros() as usize + 1);
                hits &= hits - 1;
            }
        }
        base = blocks.len() * 4;
    }
    for (i, &chunk) in chunks[base..].iter().enumerate() {
        let mut hits = lf_bits(chunk);
        while hits != 0 {
            end_line((base + i) * 8 + (hits.trailing_zeros() / 8) as usize + 1);
            hits &= hits - 1;
        }
    }
    for (i, &byte) in rest.iter().enumerate() {
        if byte == b'\n' {
            end_line(chunks.len() * 8 + i + 1);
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
    let (blocks, tail) = bytes.as_chunks::<128>();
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

pub(crate) fn each_line<'a>(text: &'a str, visit: impl FnMut(&'a str)) {
    if !has_lone_cr(text) {
        each_lf::<false>(text, visit);
        return;
    }
    each_mixed(text, visit)
}

fn each_mixed<'a>(text: &'a str, mut visit: impl FnMut(&'a str)) {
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
    fn equal<'a>(s: &'a str, emit: &mut impl FnMut(Change, &'a str)) {
        each_line(s, |line| emit(Change::Equal, line));
    }
    let (front, tail) = edges(old.as_bytes(), new.as_bytes());
    if front != 0 {
        equal(&old[..front], &mut emit);
    }
    let a = &old[front..old.len() - tail];
    let b = &new[front..new.len() - tail];
    // Matching outer rows are already stripped. A lone middle row on
    // either side of a one-line replacement cannot match its counterpart.
    let single = |s: &str| {
        let bytes = s.as_bytes();
        let body = bytes
            .strip_suffix(b"\r\n")
            .or_else(|| bytes.strip_suffix(b"\n"))
            .or_else(|| bytes.strip_suffix(b"\r"))
            .unwrap_or(bytes);
        !body.iter().any(|&c| c == b'\r' || c == b'\n')
    };
    if a.is_empty() || b.is_empty() {
        each_line(a, |line| emit(Change::Delete, line));
        each_line(b, |line| emit(Change::Insert, line));
    } else if single(a) && single(b) {
        emit(Change::Delete, a);
        emit(Change::Insert, b);
    } else if let Some(changes) = substitutions(a, b) {
        for c in changes {
            each_lf::<false>(c.equal, |s| emit(Change::Equal, s));
            emit(Change::Delete, c.old);
            emit(Change::Insert, c.new);
        }
    } else if a.len() + b.len() > 128 * 1024 {
        // Grow large tables independently so that a resize of the
        // second table never has to move the first one.
        compare(&lines(a), &lines(b), &mut emit);
    } else {
        // Share the reservation across both sides. A short row on one
        // side can then use space left by a longer row on the other.
        let estimate = (a.len() + b.len()) / 24;
        let mut rows = Vec::with_capacity(estimate);
        push_lines(a, &mut rows);
        let split = rows.len();
        if split > estimate {
            // Dense lines exhausted the entire reservation on one side.
            compare(&rows, &lines(b), &mut emit);
        } else {
            push_lines(b, &mut rows);
            compare(&rows[..split], &rows[split..], &mut emit);
        }
    }
    if tail != 0 {
        equal(&old[old.len() - tail..], &mut emit);
    }
}

// Return the number of shared bytes in the prefix and suffix, trimmed to
// complete line boundaries on *both* sides. A mismatch can occur inside an
// UTF-8 scalar or at the boundary between lone CR and CRLF.
pub(crate) fn edges(a: &[u8], b: &[u8]) -> (usize, usize) {
    let limit = a.len().min(b.len());
    // Amortize comparisons on long unchanged edges. Use smaller blocks
    // around individual edits, where the next mismatch is often nearby.
    const BLOCK: usize = 16 * 1024;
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
    while tail + 1024 <= limit - front
        && a[a.len() - tail - 1024..a.len() - tail] == b[b.len() - tail - 1024..b.len() - tail]
    {
        tail += 1024;
    }
    while tail + 64 <= limit - front
        && a[a.len() - tail - 64..a.len() - tail] == b[b.len() - tail - 64..b.len() - tail]
    {
        tail += 64;
    }
    while tail + 8 <= limit - front {
        let l = u64::from_le_bytes(*a[..a.len() - tail].last_chunk().unwrap());
        let r = u64::from_le_bytes(*b[..b.len() - tail].last_chunk().unwrap());
        if l != r {
            tail += (l ^ r).leading_zeros() as usize / 8;
            break;
        }
        tail += 8;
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
// Disjoint length buckets or strictly increasing tokens each prove
// disjointness. For ambiguous cases sort and compare adjacent tokens.
fn disjoint<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)> + Clone) -> bool {
    let (mut old, mut new) = (0u64, 0u64);
    for (a, b) in pairs.clone() {
        old |= 1 << (a.len() % 64);
        new |= 1 << (b.len() % 64);
        if old & new != 0 {
            break;
        }
    }
    if old & new == 0 {
        return true;
    }
    if pairs
        .clone()
        .flat_map(|(a, b)| [a, b])
        .is_sorted_by(|a, b| a < b)
    {
        return true;
    }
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
    if a.len().min(b.len()) < 512 {
        return None;
    }
    // Edges already removed the common last rows. Each entry holds the
    // equal run before a mismatch, then one complete line from each input.
    // Defer CR detection until the candidate survives the adjacency
    // check. Most shifted files bail out on the second mismatch.
    let original = (a, b);
    let mut changes = Vec::new();
    while !a.is_empty() && !b.is_empty() {
        let common = common_bytes(a.as_bytes(), b.as_bytes());
        let mut start = common;
        while start >= 8 {
            let hits = lf_bits(*a.as_bytes()[..start].last_chunk().unwrap());
            if hits != 0 {
                start -= hits.leading_zeros() as usize / 8;
                break;
            }
            start -= 8;
        }
        while start > 0 && a.as_bytes()[start - 1] != b'\n' {
            start -= 1;
        }
        // Adjacent mismatches usually indicate a shift. Avoid speculative
        // work on unrelated files and let the general solver group deletions.
        if start == 0 && !changes.is_empty() {
            return None;
        }
        let end = |s: &str| {
            let (words, tail) = s.as_bytes()[common..].as_chunks::<8>();
            for (i, &word) in words.iter().enumerate() {
                let hits = lf_bits(word);
                if hits != 0 {
                    return common + i * 8 + hits.trailing_zeros() as usize / 8 + 1;
                }
            }
            tail.iter()
                .position(|&x| x == b'\n')
                .map_or(s.len(), |i| common + words.len() * 8 + i + 1)
        };
        let x = end(a);
        let y = end(b);
        // Differing first bytes already rule out an equal line after
        // this replacement. Bail before allocating a speculative entry.
        if x == start || y == start || a.as_bytes().get(x) != b.as_bytes().get(y) {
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
    (a.is_empty()
        && b.is_empty()
        && !has_lone_cr(original.0)
        && !has_lone_cr(original.1)
        && disjoint(changes.iter().map(|c| (c.old, c.new))))
    .then_some(changes)
}

// Skip large equal regions first. The first different byte can be inside
// a multi-byte character. Callers round back to complete line boundaries.
fn common_bytes(a: &[u8], b: &[u8]) -> usize {
    let limit = a.len().min(b.len());
    let mut front = 0;
    while front + 512 <= limit && a[front..front + 512] == b[front..front + 512] {
        front += 512;
    }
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
