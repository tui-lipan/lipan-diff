use crate::{Edit, edits};
use std::fmt;

/// One unified diff. Formatting writes directly to the destination and
/// borrows unchanged lines. Input strings remain owned by the caller.
#[derive(Debug)]
pub struct Unified<'a> {
    old: Vec<&'a str>,
    new: Vec<&'a str>,
    changes: Vec<Edit>,
    labels: (&'a str, &'a str),
    context: usize,
}

/// A label is empty or contains control characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidLabel;

impl fmt::Display for InvalidLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("patch labels must be nonempty and contain no control characters")
    }
}
impl std::error::Error for InvalidLabel {}

impl<'a> Unified<'a> {
    /// Diff text with three lines of context. Patch records split at LF,
    /// preserving CR as payload to match Git's text patch convention.
    /// The default labels are `a/file` and `b/file`.
    pub fn new(old: &'a str, new: &'a str) -> Self {
        let old: Vec<_> = old.split_inclusive('\n').collect();
        let new: Vec<_> = new.split_inclusive('\n').collect();
        let changes = edits(&old, &new);
        Self {
            old,
            new,
            changes,
            labels: ("a/file", "b/file"),
            context: 3,
        }
    }

    /// Set how many unchanged lines to include on each side of a change.
    pub fn context(mut self, count: usize) -> Self {
        self.context = count;
        self
    }

    /// Set the two header labels verbatim. These are display strings and
    /// should be trusted paths when the patch will be applied to a filesystem.
    ///
    /// # Errors
    /// Returns [InvalidLabel] for empty labels or embedded control characters.
    pub fn labels(mut self, old: &'a str, new: &'a str) -> Result<Self, InvalidLabel> {
        if [old, new]
            .iter()
            .any(|s| s.is_empty() || s.chars().any(char::is_control))
        {
            return Err(InvalidLabel);
        }
        self.labels = (old, new);
        Ok(self)
    }

    /// Replacements in zero-based LF-delimited line indices.
    pub fn edits(&self) -> &[Edit] {
        &self.changes
    }
}

fn span(f: &mut fmt::Formatter<'_>, start: usize, len: usize) -> fmt::Result {
    match len {
        0 => write!(f, "{start},0"),
        1 => write!(f, "{}", start + 1),
        _ => write!(f, "{},{len}", start + 1),
    }
}

fn records(f: &mut fmt::Formatter<'_>, sign: char, lines: &[&str]) -> fmt::Result {
    for line in lines {
        write!(f, "{sign}{line}")?;
        if !line.ends_with('\n') {
            f.write_str("\n\\ No newline at end of file\n")?;
        }
    }
    Ok(())
}

impl fmt::Display for Unified<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.changes.is_empty() {
            return Ok(());
        }
        writeln!(f, "--- {}\n+++ {}", self.labels.0, self.labels.1)?;
        let mut pending = &self.changes[..];
        while let Some(first) = pending.first() {
            let mut count = 1;
            let mut last = first;
            for change in &pending[1..] {
                if change.old.start - last.old.end > self.context.saturating_mul(2) {
                    break;
                }
                count += 1;
                last = change;
            }
            let lead = self.context.min(first.old.start);
            let tail = self.context.min(self.old.len() - last.old.end);
            let old_start = first.old.start - lead;
            let new_start = first.new.start - lead;
            let old_end = last.old.end + tail;
            let new_end = last.new.end + tail;
            f.write_str("@@ -")?;
            span(f, old_start, old_end - old_start)?;
            f.write_str(" +")?;
            span(f, new_start, new_end - new_start)?;
            f.write_str(" @@\n")?;
            let mut cursor = old_start;
            for change in &pending[..count] {
                records(f, ' ', &self.old[cursor..change.old.start])?;
                records(f, '-', &self.old[change.old.clone()])?;
                records(f, '+', &self.new[change.new.clone()])?;
                cursor = change.old.end;
            }
            records(f, ' ', &self.old[cursor..old_end])?;
            pending = &pending[count..];
        }
        Ok(())
    }
}
