#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![doc = include_str!("../README.md")]

mod align;
mod index;
mod text;
use std::hash::Hash;
use std::ops::Range;
pub use text::{compare, compare_lines, lines, words};

/// A contiguous replacement. Empty left or right ranges indicate insertion or
/// deletion. Offsets are zero-based and half-open, in the units of the caller.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// Range in the original sequence.
    pub old: Range<usize>,
    /// Range in the updated sequence.
    pub new: Range<usize>,
}

/// A single token's role in a comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    /// The token appears in both inputs at this point.
    Equal,
    /// Consume the next token in the old input.
    Delete,
    /// Consume the next token in the new input.
    Insert,
}

/// Compare two sequences. Returns ordered replacements in token indices.
/// This balances alignment quality with bounded work on large files.
/// Use [minimal_edits] if a shortest edit script is required.
pub fn edits<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Edit> {
    let mut result = Vec::new();
    align::run(old, new, false, |e| result.push(e));
    result
}

/// Minimize the number of inserted and deleted tokens exactly. This uses
/// linear scratch space and can take quadratic time on unrelated sequences.
pub fn minimal_edits<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Edit> {
    let mut result = Vec::new();
    align::run(old, new, true, |e| result.push(e));
    result
}

mod inline;
mod patch;
pub use inline::{Granularity, TokenError, inline, inline_tokens};
pub use patch::{InvalidLabel, Unified};

mod document;
pub use document::{Document, InvalidRange};
