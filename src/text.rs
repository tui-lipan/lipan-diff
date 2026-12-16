use crate::{Change, align};

/// Borrow lines including their original LF, CRLF or CR terminator.
/// No synthetic empty line is added at EOF.
pub fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    each_line(text, |line| out.push(line));
    out
}

pub(crate) fn each_line<'a>(text: &'a str, mut visit: impl FnMut(&'a str)) {
    if !text.contains('\r') {
        text.split_inclusive('\n').for_each(visit);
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
    let mut front = 0;
    while front + 64 <= limit && a[front..front + 64] == b[front..front + 64] {
        front += 64;
    }
    while front < limit && a[front] == b[front] {
        front += 1;
    }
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
    align::run(old, new, false, |e| {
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
    });
    for &s in &old[previous..] {
        emit(Change::Equal, s);
    }
}
