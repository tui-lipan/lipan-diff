use super::{Document, Edit, InvalidRange, Working};
use std::ops::Range;

// Bound the cost of copying unchanged text between neighboring patches.
// Widely spaced cursors should still share the intervening pieces.
const MAX_GAP: usize = 512;

impl Working {
    // At a piece boundary read from the right, with an empty chunk at EOF.
    fn chunk(&self, byte: usize) -> Option<&str> {
        match self {
            Self::Flat(s) => s.source.get(byte..),
            Self::Split(s) => s.chunk(byte),
        }
    }
}

impl Document {
    /// Apply disjoint replacements in descending byte order, returning one
    /// line refresh interval in the previous and final working copies.
    ///
    /// All ranges refer to the text before the call. Each range must end
    /// at or before the preceding range's start. Touching ranges are valid.
    /// The resulting text matches calling [Self::replace_range] in slice
    /// order, so the last insertion at a shared position appears first.
    /// Nearby changes can realign together and produce different hunks.
    /// An empty batch returns an empty interval.
    ///
    /// # Errors
    /// Returns [InvalidRange] without applying any changes if a range
    /// overlaps, is out of order, is reversed, exceeds the working text,
    /// or splits a UTF-8 scalar.
    pub fn replace_ranges(
        &mut self,
        patches: &[(Range<usize>, &str)],
    ) -> Result<Edit, InvalidRange> {
        match patches {
            [] => return Ok(Edit::default()),
            [(range, text)] => return self.replace_range(range.clone(), text),
            _ => {}
        }

        // Validate every endpoint before the first write. Edits to the
        // right leave all remaining byte positions and boundaries intact.
        let mut limit = self.current_byte_len();
        for (range, _) in patches {
            if range.start > range.end || range.end > limit {
                return Err(InvalidRange);
            }
            let chunk = self.current.chunk(range.start).ok_or(InvalidRange)?;
            if range.len() > chunk.len() {
                self.current.chunk(range.end).ok_or(InvalidRange)?;
            } else if !chunk.is_char_boundary(range.len()) {
                return Err(InvalidRange);
            }
            limit = range.start;
        }

        let before = self.current.count();
        let mut prefix = usize::MAX;
        let mut suffix = usize::MAX;
        for group in patches.chunk_by(|(right, _), (left, _)| right.start - left.end <= MAX_GAP) {
            let dirty = if let [(range, text)] = group {
                self.replace_range(range.clone(), text)?
            } else {
                self.apply(|pieces| pieces.replace_group(group))?
            };
            if dirty != Edit::default() {
                // Lines preserved by every refresh stay unchanged even
                // when earlier groups added or removed rows.
                prefix = prefix.min(dirty.old.start);
                suffix = suffix.min(self.current.count() - dirty.new.end);
            }
        }
        Ok(if prefix == usize::MAX {
            Edit::default()
        } else {
            Edit {
                old: prefix..before - suffix,
                new: prefix..self.current.count() - suffix,
            }
        })
    }
}
