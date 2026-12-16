//! A flat slice for small diffs and frequent full reads, a relative index
//! for long histories where most edits only need the surrounding rows.
use super::Edit;
use std::{
    ops::Range,
    sync::{Mutex, OnceLock},
};

const BLOCK: usize = 32;
// Only build the directory when a row shift spans at least eight blocks.
const THRESHOLD: usize = 8 * BLOCK;
const RELEASE_AFTER: usize = 64;

#[derive(Clone, Debug, Default)]
pub(super) struct Changes {
    // Only one representation owns edits. The flat vector is empty
    // while indexed. A shared slice read influences the next write.
    flat: Vec<Edit>,
    read: OnceLock<()>,
    index: Option<Box<Index>>,
}

impl Changes {
    pub fn len(&self) -> usize {
        self.index.as_ref().map_or(self.flat.len(), |i| i.len)
    }

    pub fn clear(&mut self) {
        self.flat.clear();
        self.index = None;
        self.read.take();
    }

    pub fn single(&mut self) -> Option<&mut Edit> {
        if let [edit] = self.flat.as_mut_slice() {
            Some(edit)
        } else {
            None
        }
    }

    pub fn index_bytes(&self) -> usize {
        self.flat.capacity() * size_of::<Edit>() + self.index.as_ref().map_or(0, |i| i.bytes())
    }

    pub fn slice(&self) -> &[Edit] {
        if let Some(index) = &self.index {
            return index.cache.get_or_init(|| index.collect());
        }
        if self.flat.len() >= THRESHOLD {
            self.read.get_or_init(|| ());
        }
        &self.flat
    }

    pub fn visible(&self, rows: Range<usize>) -> impl Iterator<Item = Edit> + '_ {
        let start = rows.start;
        let before = move |r: &Range<usize>| r.end < start || (r.end == start && !r.is_empty());
        let rank = self.flat.partition_point(|e| before(&e.new));
        let relative = self
            .index
            .iter()
            .flat_map(move |index| index.seek(before).1);
        self.flat[rank..]
            .iter()
            .cloned()
            .chain(relative)
            .take_while(move |e| !rows.is_empty() && e.new.start < rows.end)
    }

    // Include edits touching either boundary, even zero-width deletions.
    // The prefix shifts at the two unchanged boundaries map the expanded
    // working interval back to its original rows.
    #[inline]
    pub fn window(&self, rows: Range<usize>) -> (Range<usize>, Edit, Option<Edit>) {
        if let Some(index) = &self.index {
            let (prefix, edits) = index.seek(move |r| r.end < rows.start);
            Self::scan(rows, prefix, edits)
        } else {
            let len = self.flat.partition_point(|e| e.new.end < rows.start);
            let (past, rest) = self.flat.split_at(len);
            let shift = past
                .last()
                .map_or(0, |e| e.new.end as isize - e.old.end as isize);
            Self::scan(rows, Summary { len, shift }, rest.iter().cloned())
        }
    }

    #[inline]
    fn scan(
        mut rows: Range<usize>,
        prefix: Summary,
        edits: impl Iterator<Item = Edit>,
    ) -> (Range<usize>, Edit, Option<Edit>) {
        let end = rows.end;
        let mut last = prefix.len;
        let mut shift = prefix.shift;
        let mut single = None;
        for edit in edits {
            if edit.new.start > end {
                break;
            }
            rows.start = rows.start.min(edit.new.start);
            rows.end = rows.end.max(edit.new.end);
            shift = edit.new.end as isize - edit.old.end as isize;
            single = (last == prefix.len).then_some(edit);
            last += 1;
        }
        let old =
            rows.start.wrapping_add_signed(-prefix.shift)..rows.end.wrapping_add_signed(-shift);
        (prefix.len..last, Edit { old, new: rows }, single)
    }

    pub fn replace(
        &mut self,
        changed: Range<usize>,
        added: impl Iterator<Item = Edit>,
        delta: isize,
    ) {
        // A caller asking for the entire slice on every change has to
        // observe every shifted endpoint. Keep updating that slice in place.
        if let Some(index) = &mut self.index {
            let mut cached = index.cache.take();
            if index.writes == 1
                && let Some(flat) = cached.take()
            {
                self.flat = flat;
                self.index = None;
            } else {
                if let Some(mut flat) = cached {
                    flat.clear();
                    *index.spare.get_mut().unwrap() = flat;
                    index.writes = 0;
                }
                index.replace(changed, added);
                if index.len < THRESHOLD / 2 {
                    self.flat = index.collect();
                    self.index = None;
                }
                return;
            }
        } else if self.flat.len() >= THRESHOLD
            && self.read.take().is_none()
            && delta != 0
            && self.flat.len() - changed.end >= THRESHOLD
        {
            let mut index = Index::new(&self.flat);
            index.replace(changed, added);
            self.flat = Vec::new();
            self.index = Some(Box::new(index));
            return;
        }
        let tail = self.flat.len() - changed.end;
        self.flat.splice(changed, added);
        if delta != 0 {
            let first = self.flat.len() - tail;
            for edit in &mut self.flat[first..] {
                edit.new.start = edit.new.start.wrapping_add_signed(delta);
                edit.new.end = edit.new.end.wrapping_add_signed(delta);
            }
        }
    }
}

// Unchanged gaps have the same length on both sides. A working start
// therefore equals the original start plus all prior net line changes.
#[derive(Clone, Debug)]
struct Run {
    old: Range<usize>,
    inserted: usize,
}

impl From<Edit> for Run {
    fn from(edit: Edit) -> Self {
        Self {
            old: edit.old,
            inserted: edit.new.len(),
        }
    }
}

impl Run {
    fn shift(&self) -> isize {
        self.inserted as isize - self.old.len() as isize
    }

    fn at(&self, offset: isize) -> Edit {
        let start = self.old.start.wrapping_add_signed(offset);
        Edit {
            old: self.old.clone(),
            new: start..start + self.inserted,
        }
    }
}

fn shift(items: &[Run]) -> isize {
    items.iter().map(Run::shift).sum()
}

#[derive(Clone, Copy, Debug, Default)]
struct Summary {
    len: usize,
    shift: isize,
}

#[derive(Clone, Debug, Default)]
struct Block {
    items: Vec<Run>,
    // Fenwick tree node. Covers the low bit of (block index + 1)
    // consecutive blocks, ending with this block.
    sum: Summary,
}

#[derive(Debug, Default)]
struct Index {
    len: usize,
    blocks: Vec<Block>,
    // Consecutive writes since the last full read. Occasional full
    // reads reuse one allocation. Consecutive reads switch back to flat.
    writes: usize,
    cache: OnceLock<Vec<Edit>>,
    // Only the first full read after invalidation takes this lock. The
    // vector moves into the OnceLock, so returned slices need no guard.
    spare: Mutex<Vec<Edit>>,
}

impl Clone for Index {
    fn clone(&self) -> Self {
        Self {
            len: self.len,
            blocks: self.blocks.clone(),
            ..Self::default()
        }
    }
}

impl Index {
    fn new(edits: &[Edit]) -> Self {
        let mut blocks = Vec::with_capacity(edits.len().div_ceil(BLOCK));
        for group in edits.chunks(BLOCK) {
            blocks.push(Block {
                items: group.iter().cloned().map(Run::from).collect(),
                ..Block::default()
            });
        }
        let mut index = Self {
            blocks,
            len: edits.len(),
            ..Self::default()
        };
        index.rebuild();
        index
    }

    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.blocks.capacity() * size_of::<Block>()
            + self
                .blocks
                .iter()
                .map(|b| b.items.capacity() * size_of::<Run>())
                .sum::<usize>()
            + self
                .cache
                .get()
                .map_or_else(|| self.spare.lock().unwrap().capacity(), Vec::capacity)
                * size_of::<Edit>()
    }

    fn collect(&self) -> Vec<Edit> {
        let mut result = std::mem::take(&mut *self.spare.lock().unwrap());
        result.reserve_exact(self.len);
        let mut offset = 0;
        for block in &self.blocks {
            for item in &block.items {
                result.push(item.at(offset));
                offset += item.shift();
            }
        }
        result
    }

    // Locate the first relevant edit once, then stream consecutive items.
    fn seek(
        &self,
        before: impl Fn(&Range<usize>) -> bool,
    ) -> (Summary, impl Iterator<Item = Edit> + '_) {
        let mut skip = 0;
        let (block, mut prefix) = self.find(|sum, last| {
            let end = last.old.end.wrapping_add_signed(sum.shift);
            before(&(end - last.inserted..end))
        });
        let blocks = &self.blocks[block..];
        if let Some(b) = blocks.first() {
            for item in &b.items {
                if !before(&item.at(prefix.shift).new) {
                    break;
                }
                skip += 1;
                prefix.len += 1;
                prefix.shift += item.shift();
            }
        }
        let mut offset = prefix.shift;
        let relative = blocks
            .iter()
            .flat_map(|b| &b.items)
            .skip(skip)
            .map(move |item| {
                let edit = item.at(offset);
                offset += item.shift();
                edit
            });
        (prefix, relative)
    }

    // Largest prefix of whole blocks satisfying a monotone test.
    fn find(&self, test: impl Fn(Summary, &Run) -> bool) -> (usize, Summary) {
        let mut step = self.blocks.len().next_power_of_two();
        let mut prefix = Summary::default();
        let mut count = 0;
        while step > 0 {
            if let Some(block) = self.blocks.get(count + step - 1) {
                let next = Summary {
                    len: prefix.len + block.sum.len,
                    shift: prefix.shift + block.sum.shift,
                };
                if test(next, block.items.last().unwrap()) {
                    count += step;
                    prefix = next;
                }
            }
            step >>= 1;
        }
        (count, prefix)
    }

    fn rebuild(&mut self) {
        for b in &mut self.blocks {
            b.sum = Summary {
                len: b.items.len(),
                shift: shift(&b.items),
            };
        }
        for i in 0..self.blocks.len() {
            let sum = self.blocks[i].sum;
            if let Some(parent) = self.blocks.get_mut(i | (i + 1)) {
                parent.sum.len += sum.len;
                parent.sum.shift += sum.shift;
            }
        }
    }

    fn replace(&mut self, changed: Range<usize>, added: impl Iterator<Item = Edit>) {
        self.writes = self.writes.saturating_add(1);
        // Release a dormant full slice after a run of local-only edits.
        if self.writes == RELEASE_AFTER {
            *self.spare.get_mut().unwrap() = Vec::new();
        }
        let (first, prefix) = self.find(|s, _| s.len <= changed.start && s.len < self.len);
        let start = changed.start - prefix.len;
        let mut end = start + changed.len();
        let mut last = first;
        while end > self.blocks[last].items.len() {
            end -= self.blocks[last].items.len();
            last += 1;
        }
        let items = &mut self.blocks[first].items;
        if first == last {
            let old_len = items.len();
            let old_shift = shift(&items[start..end]);
            // Leave modest slack for a temporary hunk without doubling
            // every block visited by a sequence of insertions and undos.
            if changed.is_empty() && items.len() == items.capacity() {
                items.reserve_exact(BLOCK / 4);
            }
            items.splice(start..end, added.map(Run::from));
            let inserted = items.len() - (old_len - changed.len());
            self.len = self.len - changed.len() + inserted;
            if (BLOCK / 2..=2 * BLOCK).contains(&items.len()) {
                let delta = shift(&items[start..start + inserted]) - old_shift;
                let mut i = first;
                while let Some(b) = self.blocks.get_mut(i) {
                    b.sum.len = b.sum.len - changed.len() + inserted;
                    b.sum.shift += delta;
                    i |= i + 1;
                }
                return;
            }
        } else {
            items.truncate(start);
            items.extend(added.map(Run::from));
            self.len = self.len - changed.len() + (items.len() - start);
            let mut tail = self.blocks[last].items.split_off(end);
            self.blocks[first].items.append(&mut tail);
            self.blocks.drain(first + 1..=last);
        }
        // Repack the affected block and a neighbor when occupancy falls
        // too low. Directory positions change only on splits and merges.
        let mut first = first;
        if self.blocks[first].items.len() < BLOCK / 2 && self.blocks.len() > 1 {
            first = first.saturating_sub(1);
            let next = self.blocks.remove(first + 1);
            self.blocks[first].items.extend(next.items);
        }
        if self.blocks[first].items.len() > 2 * BLOCK {
            let rest = self.blocks[first].items.split_off(BLOCK);
            self.blocks[first].items.shrink_to(2 * BLOCK);
            let groups = rest.chunks(BLOCK).map(|g| Block {
                items: g.to_vec(),
                ..Block::default()
            });
            self.blocks.splice(first + 1..first + 1, groups);
        }
        self.rebuild();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replacement(i: usize, n: usize) -> Edit {
        Edit {
            old: i..i + 1,
            new: i..i + n,
        }
    }

    #[test]
    fn concurrent_full_reads_share_the_slice_and_local_writes_release_it() {
        let n = 2 * THRESHOLD;
        let mut changes = Changes::default();
        changes.replace(0..0, (0..n).map(|i| replacement(2 * i, 1)), 0);
        let write = |changes: &mut Changes, inserted: usize| {
            let delta = if inserted == 2 { 1 } else { -1 };
            changes.replace(0..1, [replacement(0, inserted)].into_iter(), delta);
        };
        write(&mut changes, 2);
        write(&mut changes, 1);
        let bytes = changes.index_bytes();
        std::thread::scope(|scope| {
            let shared = &changes;
            let reader = scope.spawn(move || shared.slice());
            let other = changes.slice();
            assert!(std::ptr::eq(other, reader.join().unwrap()));
            assert_eq!(other.len(), n);
        });
        assert!(changes.index_bytes() >= bytes + n * size_of::<Edit>());
        for i in 0..RELEASE_AFTER {
            write(&mut changes, 2 - i % 2);
        }
        assert_eq!(changes.index_bytes(), bytes);
        for i in 0..4 {
            write(&mut changes, 2 - i % 2);
            let final_row = 2 * (n - 1) + 1 - i % 2;
            assert_eq!(changes.slice()[n - 1].new, final_row..final_row + 1);
        }
        assert!(changes.index.is_none());
    }

    #[test]
    fn relative_offsets_survive_splits_merges_and_slice_reads() {
        let mut changes = Changes::default();
        let mut reference: Vec<_> = (0..4096).step_by(8).map(|i| replacement(i, 1)).collect();
        changes.replace(0..0, reference.iter().cloned(), 0);
        // Keep the right half in place while churn in the left half
        // changes block membership and moves every later working range.
        let mut seed = 41_u64;
        for step in 0..3000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let start = ((seed >> 32) as usize % 1024) * 2;
            let end = start + if step % 101 == 100 { 180 } else { 2 };
            let first = reference.partition_point(|e| e.old.start < start);
            let last = reference.partition_point(|e| e.old.start < end);
            let n = step % 4;
            let added = replacement(start, n);
            let prior: isize = reference[first..last]
                .iter()
                .map(|e| e.new.len() as isize - 1)
                .sum();
            reference.splice(first..last, [added.clone()]);
            changes.replace(first..last, [added].into_iter(), n as isize - 1 - prior);
            assert!(changes.index.is_some());
            let mut offset = 0;
            for e in &mut reference {
                let pos = e.old.start.wrapping_add_signed(offset);
                e.new = pos..pos + e.new.len();
                offset += e.new.len() as isize - 1;
            }
            assert!(changes.visible(0..usize::MAX).eq(reference.iter().cloned()));
            if step % 37 == 36 {
                assert_eq!(changes.slice(), reference);
            }
        }
        let clone = changes.clone();
        let n = changes.len();
        changes.replace(0..n, std::iter::empty(), 0);
        assert!(changes.index.is_none());
        assert!(changes.slice().is_empty());
        assert_eq!(clone.slice(), reference);
    }
}
