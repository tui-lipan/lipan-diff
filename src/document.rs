use crate::{
    Edit, align,
    text::{each_line, edges},
};
use std::{fmt, ops::Range, sync::Arc};

mod pieces;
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
/// and ordered replacements. Use [Document::replace_range] for known byte
/// edits or [Document::update] for a complete snapshot.
/// Both sides can share existing `Arc<str>` snapshots.
#[derive(Clone, Debug)]
pub struct Document {
    base: Arc<Snapshot>,
    current: Working,
    changes: Vec<Edit>,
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
            changes: Vec::new(),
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
    pub fn edits(&self) -> &[Edit] {
        &self.changes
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
        self.base.index_bytes() + additional + self.changes.capacity() * size_of::<Edit>()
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
        self.realign(0..self.changes.len(), start..old_end, start..new_end);
    }

    fn realign(&mut self, changed: Range<usize>, old: Range<usize>, new: Range<usize>) -> usize {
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
        let tail = changed.start + usize::from(first.is_some()) + rest.len();
        self.changes.splice(changed, first.into_iter().chain(rest));
        tail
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
    /// Work also depends on the touched text and alignment window. A change
    /// in line or edit count can still shift subsequent cached edit ranges.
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
        let previous_count = self.current.count();
        let delta = match &mut self.current {
            Working::Flat(s) => {
                let mut pieces = Pieces::new(s.clone());
                let delta = pieces.replace(range, replacement)?;
                if delta.is_some() {
                    self.current = Working::Split(pieces);
                }
                delta
            }
            Working::Split(s) => s.replace(range, replacement)?,
        };
        let Some(delta) = delta else {
            return Ok(Edit::default());
        };
        let dirty = self.refresh(previous_count, delta);
        if self.changes.is_empty() {
            self.current = Working::Flat(self.base.clone());
        }
        Ok(dirty)
    }

    fn refresh(&mut self, previous_count: usize, delta: Edit) -> Edit {
        let count = self.current.count();
        let mut lo = delta.old.start.saturating_sub(2);
        let mut hi = previous_count.min(delta.old.end.saturating_add(2));
        // A change confined to the only inserted run cannot disturb
        // any baseline match. Resize that run without scanning it again.
        if let [insert] = self.changes.as_mut_slice()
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
        let first = self.changes.partition_point(|e| e.new.end < lo);
        let last = self.changes.partition_point(|e| e.new.start <= hi);
        if first < last {
            lo = lo.min(self.changes[first].new.start);
            hi = hi.max(self.changes[last - 1].new.end);
        }
        if (first > 0 || last < self.changes.len()) && self.current.equals(&self.base) {
            // Rejoining two historically distinct alignments can make the
            // entire working copy equal to its baseline.
            self.changes.clear();
            return Edit {
                old: 0..previous_count,
                new: 0..count,
            };
        }
        // The aligner trims identical neighbors from both ends. If an
        // isolated replacement still differs, it would emit the same edit.
        if let [edit] = &self.changes[first..last]
            && edit.new == delta.old
            && edit.old.len() == 1
            && delta.old.len() == 1
            && delta.new.len() == 1
            && self.base.line(edit.old.start) != self.current.line(edit.new.start)
        {
            return Edit {
                old: lo..hi,
                new: lo..hi,
            };
        }
        // Map the two unchanged boundaries back through the adjacent
        // edits. This handles insertions and deletions at a boundary too.
        let left = if first > 0 {
            let prev = &self.changes[first - 1];
            prev.old.end + (lo - prev.new.end)
        } else {
            lo
        };
        let right = if let Some(next) = self.changes.get(last) {
            next.old.start - (next.new.start - hi)
        } else {
            self.base.count() - (previous_count - hi)
        };
        let end = count - (previous_count - hi);
        let tail = self.realign(first..last, left..right, lo..end);
        if previous_count != count {
            for edit in &mut self.changes[tail..] {
                edit.new = count - (previous_count - edit.new.start)
                    ..count - (previous_count - edit.new.end);
            }
        }
        Edit {
            old: lo..hi,
            new: lo..end,
        }
    }
}
