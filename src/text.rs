use crate::{Change, align};

/// Borrow lines including their original LF, CRLF or CR terminator.
/// No synthetic empty line is added at EOF.
pub fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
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
            lines.push(&text[start..i]);
            start = i;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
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
