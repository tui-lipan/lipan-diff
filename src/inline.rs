use crate::{Edit, align, words};
use std::ops::Range;

/// The token boundaries used by [inline].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Granularity {
    /// Group Unicode letters, digits and underscores into identifiers.
    /// Group whitespace into runs. Treat punctuation as individual scalars.
    #[default]
    Code,
    /// Alternate runs of whitespace and non-whitespace.
    Words,
    /// Compare individual Unicode scalar values.
    Scalars,
    /// Respect extended Unicode grapheme boundaries.
    #[cfg(feature = "graphemes")]
    Graphemes,
}

/// Compare two strings at the requested granularity. Returned ranges count
/// bytes in the original UTF-8 strings and can be sliced directly.
pub fn inline(old: &str, new: &str, mode: Granularity) -> Vec<Edit> {
    if old == new {
        return Vec::new();
    }
    let split = |source| match mode {
        Granularity::Words => words(source),
        Granularity::Code => {
            let mut out = Vec::new();
            code(source, &mut out);
            out
        }
        Granularity::Scalars => source
            .char_indices()
            .map(|(i, ch)| &source[i..i + ch.len_utf8()])
            .collect(),
        #[cfg(feature = "graphemes")]
        Granularity::Graphemes => {
            unicode_segmentation::UnicodeSegmentation::graphemes(source, true).collect()
        }
    };
    byte_edits(&split(old), &split(new))
}

fn code<'a>(s: &'a str, out: &mut Vec<&'a str>) {
    let mut previous = 0;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let class = if c == '_' || c.is_alphanumeric() {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        };
        if i != 0 && (class == 0 || class != previous) {
            out.push(&s[start..i]);
            start = i;
        }
        previous = class;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
}

/// The first invalid token boundary in one of the source strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    /// Zero-based index of the invalid token in the old source.
    Old(usize),
    /// Zero-based index of the invalid token in the new source.
    New(usize),
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (side, index) = match self {
            Self::Old(i) => ("old", i),
            Self::New(i) => ("new", i),
        };
        write!(f, "invalid token {index} in {side} source")
    }
}

impl std::error::Error for TokenError {}

/// Treat supplied lexical or semantic spans as indivisible tokens and split
/// the gaps with [Granularity::Code]. Each iterator supplies ordered, disjoint,
/// nonempty UTF-8 byte ranges for one string. Returns UTF-8 byte ranges.
///
/// # Errors
/// Returns [TokenError] at the first out-of-order, empty, overlapping,
/// out-of-bounds or misaligned token.
pub fn inline_tokens(
    old: &str,
    new: &str,
    old_tokens: impl IntoIterator<Item = Range<usize>>,
    new_tokens: impl IntoIterator<Item = Range<usize>>,
) -> Result<Vec<Edit>, TokenError> {
    let a = tokenize(old, old_tokens).map_err(TokenError::Old)?;
    let b = tokenize(new, new_tokens).map_err(TokenError::New)?;
    Ok(byte_edits(&a, &b))
}

fn tokenize(s: &str, ranges: impl IntoIterator<Item = Range<usize>>) -> Result<Vec<&str>, usize> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, range) in ranges.into_iter().enumerate() {
        let Some(token) = s.get(range.clone()) else {
            return Err(i);
        };
        if range.start < start || token.is_empty() {
            return Err(i);
        }
        code(&s[start..range.start], &mut parts);
        parts.push(token);
        start = range.end;
    }
    code(&s[start..], &mut parts);
    Ok(parts)
}

fn byte_edits(old: &[&str], new: &[&str]) -> Vec<Edit> {
    fn bytes(parts: &[&str]) -> usize {
        parts.iter().map(|p| p.len()).sum()
    }
    let mut out = Vec::new();
    let (mut prior, mut x, mut y) = (0, 0, 0);
    align::run(old, new, false, |e| {
        let common = bytes(&old[prior..e.old.start]);
        prior = e.old.end;
        let old_start = x + common;
        let new_start = y + common;
        x = old_start + bytes(&old[e.old]);
        y = new_start + bytes(&new[e.new]);
        out.push(Edit {
            old: old_start..x,
            new: new_start..y,
        });
    });
    out
}
