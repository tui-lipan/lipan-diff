use crate::{
    Edit, align,
    text::{each_line, edges},
};
use std::{fmt, ops::Range, sync::Arc};

mod batch;
mod changes;
mod pieces;
use changes::Changes;
use pieces::Pieces;

/// A reversed byte range, out-of-bounds offset or split UTF-8 scalar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidRange;

impl fmt::Display for InvalidRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected an ordered byte range on UTF-8 boundaries in the working copy")
    }
}
impl std::error::Error for InvalidRange {}

#[derive(Clone, Debug)]
enum Source {
    Shared(Arc<str>),
    Local(String),
}

impl std::ops::Deref for Source {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Self::Shared(s) => s,
            Self::Local(s) => s,
        }
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    source: Source,
    // Starts of real lines followed by one end-of-input sentinel.
    starts: Vec<usize>,
}

impl Snapshot {
    fn new(source: Source) -> Self {
        let mut starts = Vec::new();
        let mut pos = 0;
        starts.push(pos);
        each_line(&source, |part| {
            pos += part.len();
            starts.push(pos);
        });
        starts.shrink_to_fit();
        Self { source, starts }
    }

    fn index_bytes(&self) -> usize {
        self.starts.capacity() * size_of::<usize>()
    }

    fn count(&self) -> usize {
        self.starts.len() - 1
    }

    fn line(&self, i: usize) -> Option<&str> {
        let pair = self.starts.get(i..)?.get(..2)?;
        Some(&self.source[pair[0]..pair[1]])
    }

    // Replace one middle run of old rows, preserving the prefix and all
    // starts in the common tail. Only shifted offsets need adjustment.
    fn update(&mut self, next: Arc<str>) -> Option<Edit> {
        let (prefix, suffix) = edges(self.source.as_bytes(), next.as_bytes());
        if prefix == self.source.len() && prefix == next.len() {
            return None;
        }
        let start = self.starts.partition_point(|&v| v < prefix);
        let end = self
            .starts
            .partition_point(|&v| v < self.source.len() - suffix);
        let mut pos = prefix;
        let mut head = None;
        let mut extra = Vec::new();
        each_line(&next[prefix..next.len() - suffix], |part| {
            if head.is_none() {
                head = Some(pos);
            } else {
                extra.push(pos);
            }
            pos += part.len();
        });
        let new_end = start + usize::from(head.is_some()) + extra.len();
        if new_end > end && self.starts.capacity() - self.starts.len() < new_end - end {
            // Reserve room for nearby insertions without doubling a large index.
            self.starts
                .reserve_exact((new_end - end).max(self.starts.len() / 16).max(8));
        }
        self.starts
            .splice(start..end, head.into_iter().chain(extra));
        if next.len() != self.source.len() {
            let delta = next.len() as isize - self.source.len() as isize;
            for offset in &mut self.starts[new_end..] {
                *offset = offset.wrapping_add_signed(delta);
            }
        }
        self.source = Source::Shared(next);
        Some(Edit {
            old: start..end,
            new: start..new_end,
        })
    }
}

#[derive(Clone, Debug)]
enum Working {
    Flat(Arc<Snapshot>),
    Split(Pieces),
}

impl Working {
    fn count(&self) -> usize {
        match self {
            Self::Flat(s) => s.count(),
            Self::Split(s) => s.end().0,
        }
    }

    fn line(&self, i: usize) -> Option<&str> {
        match self {
            Self::Flat(s) => s.line(i),
            Self::Split(s) => s.line(i),
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Flat(s) => &s.source,
            Self::Split(s) => s.text(),
        }
    }

    fn equals(&self, base: &Snapshot) -> bool {
        match self {
            Self::Flat(s) => *s.source == *base.source,
            Self::Split(s) => s.equals(base),
        }
    }

    fn update(&mut self, next: Arc<str>) -> Option<Edit> {
        match self {
            Self::Flat(s) => {
                if std::ptr::eq(&*s.source, &*next) {
                    return None;
                }
                Arc::make_mut(s).update(next)
            }
            Self::Split(s) => {
                let (prefix, suffix) = edges(s.text().as_bytes(), next.as_bytes());
                let (count, len) = s.end();
                if prefix == len && prefix == next.len() {
                    return None;
                }
                let flat = Snapshot::new(Source::Shared(next));
                let start = flat.starts.partition_point(|&offset| offset < prefix);
                let end = flat
                    .starts
                    .partition_point(|&offset| offset < flat.source.len() - suffix);
                let old_end = count - (flat.count() - end);
                *self = Self::Flat(Arc::new(flat));
                Some(Edit {
                    old: start..old_end,
                    new: start..end,
                })
            }
        }
    }

    fn with_parts<R>(&self, range: Range<usize>, visit: impl FnOnce(&[&str]) -> R) -> R {
        with_parts(range, |i| self.line(i).unwrap(), visit)
    }
}

// Most user edits need the changed row and four neighbors.
fn with_parts<'a, R>(
    range: Range<usize>,
    mut line: impl FnMut(usize) -> &'a str,
    visit: impl FnOnce(&[&'a str]) -> R,
) -> R {
    let count = range.len();
    let mut local = [""; 8];
    if count <= local.len() {
        for (slot, i) in local.iter_mut().zip(range) {
            *slot = line(i);
        }
        visit(&local[..count])
    } else {
        visit(&range.map(&mut line).collect::<Vec<_>>())
    }
}

/// A fixed baseline and editable current snapshot, with cached line offsets
/// and ordered replacements. Use [Document::replace_range] for one known
/// byte edit, [Document::replace_ranges] for a batch or [Document::update]
/// for a complete snapshot.
/// Both sides can share existing `Arc<str>` snapshots.
#[derive(Clone, Debug)]
pub struct Document {
    base: Arc<Snapshot>,
    current: Working,
    changes: Changes,
}

impl Document {
    /// Compare a baseline and working copy. Recognize LF, CRLF and CR.
    pub fn new(base: impl Into<Arc<str>>, current: impl Into<Arc<str>>) -> Self {
        let base = base.into();
        let source = current.into();
        let same = Arc::ptr_eq(&base, &source);
        let base = Arc::new(Snapshot::new(Source::Shared(base)));
        let current = if same {
            base.clone()
        } else {
            Arc::new(Snapshot::new(Source::Shared(source)))
        };
        let mut doc = Self {
            base,
            current: Working::Flat(current),
            changes: Changes::default(),
        };
        if !same {
            doc.rebuild();
        }
        doc
    }

    /// The fixed source being compared against.
    pub fn baseline(&self) -> &str {
        &self.base.source
    }

    /// The latest working copy. After range edits the first call may
    /// join the pieces into a contiguous string. [Self::new_line] avoids this.
    pub fn current(&self) -> &str {
        self.current.text()
    }

    /// Length in UTF-8 bytes without joining the working copy. Use this
    /// as both range bounds to append with [Self::replace_range].
    pub fn current_byte_len(&self) -> usize {
        match &self.current {
            Working::Flat(s) => s.source.len(),
            Working::Split(s) => s.end().1,
        }
    }

    /// Baseline and working line counts, respectively.
    pub fn line_counts(&self) -> (usize, usize) {
        (self.base.count(), self.current.count())
    }

    /// Fetch a baseline line, including its original terminator.
    pub fn old_line(&self, index: usize) -> Option<&str> {
        self.base.line(index)
    }

    /// Fetch a working line, including its original terminator.
    pub fn new_line(&self, index: usize) -> Option<&str> {
        self.current.line(index)
    }

    /// Replacements from baseline to working copy in line indices.
    /// After local updates the first call can take linear time and
    /// cache a contiguous slice. Use [Self::edits_in] for a viewport.
    pub fn edits(&self) -> &[Edit] {
        self.changes.slice()
    }

    /// Replacements touching a half-open range of working line indices.
    /// Yields whole edits in order. A deletion belongs to the row at
    /// its insertion point. Include the end-of-input position to see
    /// deletions after the final row. Empty ranges yield no edits.
    ///
    /// This does not materialize the full [Self::edits] slice.
    pub fn edits_in(&self, rows: Range<usize>) -> impl Iterator<Item = Edit> + '_ {
        self.changes.visible(rows)
    }

    /// Heap capacity in bytes of the line indices, piece tree and
    /// cached edits. Shared indices count once. Excludes strings, reference
    /// counting overhead and temporary alignment workspace.
    pub fn index_bytes(&self) -> usize {
        let additional = match &self.current {
            Working::Flat(s) if Arc::ptr_eq(&self.base, s) => 0,
            Working::Flat(s) => s.index_bytes(),
            Working::Split(s) => s.index_bytes(&self.base),
        };
        self.base.index_bytes() + additional + self.changes.index_bytes()
    }

    /// Discard historical alignment choices and compute a fresh comparison.
    pub fn rebuild(&mut self) {
        let (prefix, suffix) = edges(self.base.source.as_bytes(), self.current().as_bytes());
        let start = self.base.starts.partition_point(|&offset| offset < prefix);
        let old_end = self
            .base
            .starts
            .partition_point(|&offset| offset < self.base.source.len() - suffix);
        let new_end = self.current.count() - (self.base.count() - old_end);
        self.realign(0..self.changes.len(), start..old_end, start..new_end, 0);
    }

    fn realign(
        &mut self,
        changed: Range<usize>,
        old: Range<usize>,
        new: Range<usize>,
        delta: isize,
    ) {
        let (x, y) = (old.start, new.start);
        let mut first = None;
        let mut rest = Vec::new();
        with_parts(
            old,
            |i| self.base.line(i).unwrap(),
            |a| {
                self.current.with_parts(new, |b| {
                    align::text(a, b, |e| {
                        let edit = Edit {
                            old: x + e.old.start..x + e.old.end,
                            new: y + e.new.start..y + e.new.end,
                        };
                        if first.is_none() {
                            first = Some(edit);
                        } else {
                            rest.push(edit);
                        }
                    })
                })
            },
        );
        self.changes
            .replace(changed, first.into_iter().chain(rest), delta);
    }

    /// Replace the working snapshot. Returns the line interval to refresh,
    /// with `old` in the previous working copy and `new` in the updated one.
    ///
    /// The alignment window includes two rows on either side of the edit
    /// and all touched change blocks. Distant alignments remain stable, so
    /// ambiguous repeated text may align differently than after [Self::rebuild].
    /// Comparing snapshot bytes and shifting offsets can take linear time.
    pub fn update(&mut self, next: impl Into<Arc<str>>) -> Edit {
        let previous_count = self.current.count();
        let Some(delta) = self.current.update(next.into()) else {
            return Edit::default();
        };
        self.refresh(previous_count, delta)
    }

    /// Replace a UTF-8 byte range in the working copy. Returns the same
    /// kind of line refresh interval as [Self::update]. An unchanged range
    /// returns an empty interval. Unchanged text is shared between pieces.
    /// A balanced tree locates the affected pieces by byte and line count.
    /// Work also depends on the touched text and alignment window.
    /// Large edit histories can use relative line counts. Reorganizing
    /// the index or maintaining a frequently read slice can take linear time.
    ///
    /// # Errors
    /// Returns [InvalidRange] without changing the document if either
    /// offset splits a scalar, exceeds the text length, or the end precedes
    /// the start. The offsets refer to the current text before this call.
    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) -> Result<Edit, InvalidRange> {
        self.apply(|pieces| pieces.replace(range, replacement))
    }

    fn apply(
        &mut self,
        replace: impl FnOnce(&mut Pieces) -> Result<Option<Edit>, InvalidRange>,
    ) -> Result<Edit, InvalidRange> {
        let previous_count = self.current.count();
        let delta = match &mut self.current {
            Working::Flat(s) => {
                let mut pieces = Pieces::new(s.clone());
                let delta = replace(&mut pieces)?;
                if delta.is_some() {
                    self.current = Working::Split(pieces);
                }
                delta
            }
            Working::Split(s) => replace(s)?,
        };
        let Some(delta) = delta else {
            return Ok(Edit::default());
        };
        let dirty = self.refresh(previous_count, delta);
        if self.changes.len() == 0 {
            self.current = Working::Flat(self.base.clone());
        }
        Ok(dirty)
    }

    fn refresh(&mut self, previous_count: usize, delta: Edit) -> Edit {
        let count = self.current.count();
        let mut lo = delta.old.start.saturating_sub(2);
        let mut hi = previous_count.min(delta.old.end.saturating_add(2));
        // With identical surrounding text, the only possible edit is
        // this replacement. Undoing it restores the baseline.
        if delta.old.len() == 1 && delta.new.len() == 1 {
            if self.changes.len() == 0 {
                self.changes.replace(0..0, std::iter::once(delta), 0);
                return Edit {
                    old: lo..hi,
                    new: lo..hi,
                };
            }
            if let Some(edit) = self.changes.single()
                && edit.new == delta.old
                && edit.old.len() == 1
            {
                if self.base.line(edit.old.start) == self.current.line(edit.new.start) {
                    self.changes.clear();
                }
                return Edit {
                    old: lo..hi,
                    new: lo..hi,
                };
            }
        }
        // A change confined to the only inserted run cannot disturb
        // any baseline match. Resize that run without scanning it again.
        if let Some(insert) = self.changes.single()
            && insert.old.is_empty()
            && insert.new.start <= delta.old.start
            && delta.old.end <= insert.new.end
        {
            lo = lo.min(insert.new.start);
            hi = hi.max(insert.new.end);
            insert.new.end = count - (previous_count - insert.new.end);
            if insert.new.is_empty() {
                self.changes.clear();
            }
            return Edit {
                old: lo..hi,
                new: lo..count - (previous_count - hi),
            };
        }
        let (changed, window, single) = self.changes.window(lo..hi);
        let shift = count as isize - previous_count as isize;
        let dirty = Edit {
            new: window.new.start..window.new.end.wrapping_add_signed(shift),
            old: window.new,
        };
        // After trimming equal neighbors, a single original row can
        // only match the first or last of one or two new rows.
        if let Some(edit) = single
            && edit.new == delta.old
            && edit.old.len() == 1
            // A mismatch at the same row also proves the whole text
            // cannot have returned to its baseline.
            && (edit.old.start == edit.new.start || self.base.count() != count)
            && (1..=2).contains(&delta.new.len())
            && self.base.line(edit.old.start) != self.current.line(delta.new.start)
            && (delta.new.len() == 1
                || self.base.line(edit.old.start) != self.current.line(delta.new.end - 1))
        {
            if shift != 0 {
                self.changes.replace(
                    changed,
                    std::iter::once(Edit {
                        old: edit.old,
                        new: delta.new,
                    }),
                    shift,
                );
            }
        } else if (changed.start > 0 || changed.end < self.changes.len())
            && self.current.equals(&self.base)
        {
            // Rejoining two historically distinct alignments can make the
            // entire working copy equal to its baseline.
            self.changes.clear();
            return Edit {
                old: 0..previous_count,
                new: 0..count,
            };
        } else {
            self.realign(changed, window.old, dirty.new.clone(), shift);
        }
        dirty
    }
}
