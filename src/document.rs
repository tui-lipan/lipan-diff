use crate::{
    Edit, align,
    text::{each_line, edges},
};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Debug)]
struct Snapshot {
    source: Arc<str>,
    // Starts of real lines followed by one end-of-input sentinel.
    starts: Vec<usize>,
}

impl Snapshot {
    fn new(source: Arc<str>) -> Self {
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

    fn count(&self) -> usize {
        self.starts.len() - 1
    }

    fn line(&self, i: usize) -> Option<&str> {
        let pair = self.starts.get(i..)?.get(..2)?;
        Some(&self.source[pair[0]..pair[1]])
    }

    fn with_parts<R>(&self, range: Range<usize>, visit: impl FnOnce(&[&str]) -> R) -> R {
        let count = range.len();
        let pairs = self.starts[range.start..=range.end]
            .windows(2)
            .map(|p| &self.source[p[0]..p[1]]);
        // Most user edits need the changed row and four neighbors.
        let mut local = [""; 8];
        if count <= local.len() {
            for (slot, line) in local.iter_mut().zip(pairs) {
                *slot = line;
            }
            visit(&local[..count])
        } else {
            visit(&pairs.collect::<Vec<_>>())
        }
    }

    // Replace one middle run of old rows, preserving the prefix and all
    // starts in the common tail. Only shifted offsets need adjustment.
    fn update(&mut self, next: Arc<str>) -> Option<Edit> {
        if Arc::ptr_eq(&self.source, &next) {
            return None;
        }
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
        self.source = next;
        Some(Edit {
            old: start..end,
            new: start..new_end,
        })
    }
}

/// A fixed baseline and editable current snapshot, with cached line offsets
/// and ordered replacements. Use [Document::update] after an editor change.
/// Both sides can share existing `Arc<str>` snapshots.
#[derive(Clone, Debug)]
pub struct Document {
    base: Snapshot,
    current: Snapshot,
    changes: Vec<Edit>,
}

impl Document {
    /// Compare a baseline and working copy. Recognize LF, CRLF and CR.
    pub fn new(base: impl Into<Arc<str>>, current: impl Into<Arc<str>>) -> Self {
        let base = Snapshot::new(base.into());
        let source = current.into();
        let same = Arc::ptr_eq(&base.source, &source);
        let current = if same {
            base.clone()
        } else {
            Snapshot::new(source)
        };
        let mut doc = Self {
            base,
            current,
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

    /// The latest working copy.
    pub fn current(&self) -> &str {
        &self.current.source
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

    /// Heap capacity in bytes of the two line indices and cached edits,
    /// excluding the source snapshots and temporary alignment workspace.
    pub fn index_bytes(&self) -> usize {
        (self.base.starts.capacity() + self.current.starts.capacity())
            * std::mem::size_of::<usize>()
            + self.changes.capacity() * std::mem::size_of::<Edit>()
    }

    /// Discard historical alignment choices and compute a fresh comparison.
    pub fn rebuild(&mut self) {
        let (prefix, suffix) = edges(self.base.source.as_bytes(), self.current.source.as_bytes());
        let start = self.base.starts.partition_point(|&offset| offset < prefix);
        let old_end = self
            .base
            .starts
            .partition_point(|&offset| offset < self.base.source.len() - suffix);
        let new_end = self
            .current
            .starts
            .partition_point(|&offset| offset < self.current.source.len() - suffix);
        self.realign(0..self.changes.len(), start..old_end, start..new_end);
    }

    fn realign(&mut self, changed: Range<usize>, old: Range<usize>, new: Range<usize>) -> usize {
        let (x, y) = (old.start, new.start);
        let mut first = None;
        let mut rest = Vec::new();
        self.base.with_parts(old, |a| {
            self.current.with_parts(new, |b| {
                align::run(a, b, false, |e| {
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
        });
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
        let count = self.current.count();
        let mut lo = delta.old.start.saturating_sub(2);
        let mut hi = previous_count.min(delta.old.end.saturating_add(2));
        let first = self.changes.partition_point(|e| e.new.end < lo);
        let last = self.changes.partition_point(|e| e.new.start <= hi);
        if first < last {
            lo = lo.min(self.changes[first].new.start);
            hi = hi.max(self.changes[last - 1].new.end);
        }
        if (first > 0 || last < self.changes.len()) && self.base.source == self.current.source {
            // Rejoining two historically distinct alignments can make the
            // entire working copy equal to its baseline.
            self.changes.clear();
            return Edit {
                old: 0..previous_count,
                new: 0..count,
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
