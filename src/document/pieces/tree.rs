//! A B+ tree indexed by both lines and bytes. Positions within each node
//! are relative, so shifting a subtree never touches its descendants.
use super::{InvalidRange, Span};
use std::{ops::Range, sync::Arc};

const MAX: usize = 30;
const MIN: usize = MAX / 3;

#[derive(Clone, Debug)]
pub(super) struct Tree {
    pub lines: usize,
    pub bytes: usize,
    entries: Entries,
}

#[derive(Clone, Debug)]
enum Entries {
    Leaf(Vec<Span>),
    Branch(Vec<Tree>),
}

// A boundary belongs to the entry on its right, except at EOF.
fn find<T>(items: &[T], mut line: usize, lines: impl Fn(&T) -> usize) -> (usize, usize) {
    for (i, item) in items.iter().enumerate() {
        let n = lines(item);
        if line < n {
            return (i, line);
        }
        line -= n;
    }
    (items.len(), line)
}

// Return the child index, lines preceding it and byte within it.
fn by_byte<T>(
    items: &[T],
    mut byte: usize,
    size: impl Fn(&T) -> (usize, usize),
) -> Option<(usize, usize, usize)> {
    let mut lines = 0;
    for (i, item) in items.iter().enumerate() {
        let (n, bytes) = size(item);
        if byte < bytes {
            return Some((i, lines, byte));
        }
        lines += n;
        byte -= bytes;
    }
    None
}

impl Tree {
    pub fn leaf(spans: Vec<Span>) -> Self {
        let mut node = Self {
            lines: 0,
            bytes: 0,
            entries: Entries::Leaf(spans),
        };
        node.recount();
        node
    }

    fn recount(&mut self) {
        let mut lines = 0;
        let mut bytes = 0;
        match &self.entries {
            Entries::Leaf(spans) => {
                for s in spans {
                    lines += s.rows.len();
                    bytes += s.bytes;
                }
            }
            Entries::Branch(children) => {
                for c in children {
                    lines += c.lines;
                    bytes += c.bytes;
                }
            }
        }
        self.lines = lines;
        self.bytes = bytes;
    }

    pub fn single(&self) -> Option<&Span> {
        if let Entries::Leaf(spans) = &self.entries
            && let [span] = spans.as_slice()
        {
            Some(span)
        } else {
            None
        }
    }

    pub fn all(&self, visit: &mut impl FnMut(&Span) -> bool) -> bool {
        match &self.entries {
            Entries::Leaf(spans) => spans.iter().all(visit),
            Entries::Branch(children) => children.iter().all(|c| c.all(visit)),
        }
    }

    pub fn index_bytes(&self) -> usize {
        match &self.entries {
            Entries::Leaf(spans) => spans.capacity() * size_of::<Span>(),
            Entries::Branch(children) => {
                children.capacity() * size_of::<Tree>()
                    + children.iter().map(Self::index_bytes).sum::<usize>()
            }
        }
    }

    pub fn span(&self, line: usize) -> Option<(&Span, usize)> {
        match &self.entries {
            Entries::Branch(children) => {
                let (i, local) = find(children, line, |c| c.lines);
                children.get(i)?.span(local)
            }
            Entries::Leaf(spans) => {
                let (i, local) = find(spans, line, |s| s.rows.len());
                Some((spans.get(i)?, local))
            }
        }
    }

    // Return the owning span, preceding row count and local byte.
    fn at_byte(&self, byte: usize) -> Option<(&Span, usize, usize)> {
        match &self.entries {
            Entries::Branch(children) => {
                let (i, lines, local) = by_byte(children, byte, |c| (c.lines, c.bytes))?;
                let (span, row, offset) = children[i].at_byte(local)?;
                Some((span, lines + row, offset))
            }
            Entries::Leaf(spans) => {
                let (i, lines, local) = by_byte(spans, byte, |s| (s.rows.len(), s.bytes))?;
                Some((&spans[i], lines, local))
            }
        }
    }

    pub fn can_reuse_line(&self, range: Range<usize>, size: usize) -> bool {
        self.at_byte(range.start).is_some_and(|(span, _, local)| {
            local > 0
                && range.len() < span.bytes - local
                && size < span.bytes
                && span.data.count() == 1
                && matches!(span.data.source, super::Source::Local(_))
                && Arc::strong_count(&span.data) == 1
        })
    }

    pub fn chunk(&self, byte: usize) -> Option<&str> {
        if byte == self.bytes {
            return Some("");
        }
        let (span, _, local) = self.at_byte(byte)?;
        span.text().get(local..)
    }

    pub fn locate(&self, byte: usize) -> Result<(usize, usize), InvalidRange> {
        if byte == self.bytes {
            return Ok((self.lines, 0));
        }
        let (span, lines, local) = self.at_byte(byte).ok_or(InvalidRange)?;
        let pos = span.data.starts[span.rows.start] + local;
        if !span.data.source.is_char_boundary(pos) {
            return Err(InvalidRange);
        }
        let starts = &span.data.starts[span.rows.clone()];
        let row = starts.partition_point(|&offset| offset <= pos) - 1;
        Ok((lines + row, pos - starts[row]))
    }

    // An owned span can change size in both dimensions without a splice.
    // Return the first row and previous span length, or zero rows for a no-op.
    pub fn edit_line(&mut self, range: Range<usize>, text: &str) -> Option<(usize, usize)> {
        match &mut self.entries {
            Entries::Leaf(spans) => {
                let (i, lines, local) = by_byte(spans, range.start, |s| (s.rows.len(), s.bytes))?;
                let span = &mut spans[i];
                let old = span.bytes;
                let rows = span.rows.len();
                if !span.edit(local..local + range.len(), text)? {
                    return Some((lines, 0));
                }
                self.bytes = self.bytes - old + span.bytes;
                if rows != span.rows.len() {
                    self.lines = self.lines - rows + span.rows.len();
                }
                Some((lines, rows))
            }
            Entries::Branch(children) => {
                let (i, lines, local) = by_byte(children, range.start, |c| (c.lines, c.bytes))?;
                let child = &mut children[i];
                let old = child.bytes;
                let rows = child.lines;
                let (row, len) = child.edit_line(local..local + range.len(), text)?;
                self.bytes = self.bytes - old + child.bytes;
                if child.lines != rows {
                    self.lines = self.lines - rows + child.lines;
                }
                Some((row + lines, len))
            }
        }
    }

    pub fn splice(&mut self, mut rows: Range<usize>, mut insert: Option<Span>) {
        // Undoing a whole-line insertion can expose contiguous slices of
        // the same snapshot on either side, even across a leaf boundary.
        if insert.is_none()
            && rows.start > 0
            && let Some((left, before)) = self.span(rows.start - 1)
            && let Some((right, after)) = self.span(rows.end)
            && Arc::ptr_eq(&left.data, &right.data)
            && left.rows.start + before + 1 == right.rows.start + after
        {
            rows.start -= before + 1;
            rows.end += right.rows.len() - after;
            insert = Some(Span::new(
                left.data.clone(),
                left.rows.start..right.rows.end,
            ));
        }
        let mut at = rows.start;
        let mut remaining = rows.len();
        loop {
            let added = insert.as_ref().map_or(0, |s| s.rows.len());
            let (removed, right) = self.splice_leaf(at, remaining, insert.take());
            if let Some(right) = right {
                let left = std::mem::replace(self, Self::leaf(Vec::new()));
                self.entries = Entries::Branch(vec![left, right]);
                self.recount();
            } else if let Entries::Branch(children) = &mut self.entries
                && children.len() == 1
            {
                *self = children.pop().unwrap();
            }
            remaining -= removed;
            if remaining == 0 {
                break;
            }
            // The rest of the deletion now starts after the inserted
            // rows. A merge may have moved it into a different leaf.
            at += added;
        }
    }

    fn splice_leaf(
        &mut self,
        at: usize,
        remove: usize,
        insert: Option<Span>,
    ) -> (usize, Option<Self>) {
        let removed;
        match &mut self.entries {
            Entries::Leaf(spans) => {
                removed = remove.min(self.lines - at);
                let (start, offset) = find(spans, at, |s| s.rows.len());
                let (end, tail) = find(spans, at + removed, |s| s.rows.len());
                let head = (offset > 0).then(|| spans[start].slice(0..offset, removed != 0));
                let rest =
                    (tail > 0).then(|| spans[end].slice(tail..spans[end].rows.len(), removed != 0));
                spans.splice(
                    start..end + usize::from(tail > 0),
                    head.into_iter().chain(insert).chain(rest),
                );
            }
            Entries::Branch(children) => {
                let (i, local) = if at == self.lines {
                    (children.len() - 1, children.last().unwrap().lines)
                } else {
                    find(children, at, |c| c.lines)
                };
                let right;
                (removed, right) = children[i].splice_leaf(local, remove, insert);
                if let Some(right) = right {
                    children.insert(i + 1, right);
                } else if children[i].len() < MIN {
                    Self::repair(children, i);
                }
            }
        }
        self.recount();
        let right = self.split();
        (removed, right)
    }

    fn len(&self) -> usize {
        match &self.entries {
            Entries::Leaf(v) => v.len(),
            Entries::Branch(v) => v.len(),
        }
    }

    // An underfilled node and its sibling have at most MAX + MIN - 1
    // entries. Combine them and split evenly if one node cannot hold both.
    fn repair(children: &mut Vec<Tree>, i: usize) {
        let left = i.saturating_sub(1);
        let right = children.remove(left + 1);
        let node = &mut children[left];
        match (&mut node.entries, right.entries) {
            (Entries::Leaf(a), Entries::Leaf(b)) => a.extend(b),
            (Entries::Branch(a), Entries::Branch(b)) => a.extend(b),
            _ => unreachable!("siblings have equal height"),
        }
        node.lines += right.lines;
        node.bytes += right.bytes;
        if let Some(right) = node.split() {
            children.insert(left + 1, right);
        }
    }

    fn split(&mut self) -> Option<Self> {
        let len = self.len();
        if len <= MAX {
            return None;
        }
        let entries = match &mut self.entries {
            Entries::Leaf(v) => Entries::Leaf(v.split_off(len / 2)),
            Entries::Branch(v) => Entries::Branch(v.split_off(len / 2)),
        };
        let mut right = Self {
            lines: 0,
            bytes: 0,
            entries,
        };
        right.recount();
        self.lines -= right.lines;
        self.bytes -= right.bytes;
        Some(right)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Snapshot, Source};
    use super::*;

    fn check_node(node: &Tree, root: bool) -> usize {
        assert!(node.len() <= MAX);
        assert!(root || node.len() >= MIN);
        let mut lines = 0;
        let mut bytes = 0;
        let height = match &node.entries {
            Entries::Leaf(spans) => {
                for span in spans {
                    assert!(!span.rows.is_empty());
                    assert_eq!(span.bytes, span.text().len());
                    lines += span.rows.len();
                    bytes += span.bytes;
                }
                0
            }
            Entries::Branch(children) => {
                assert!(children.len() >= 2);
                let mut height = None;
                for child in children {
                    let h = check_node(child, false);
                    assert_eq!(*height.get_or_insert(h), h);
                    lines += child.lines;
                    bytes += child.bytes;
                }
                height.unwrap() + 1
            }
        };
        assert_eq!((node.lines, node.bytes), (lines, bytes));
        height
    }

    #[test]
    fn splits_merges_and_root_collapse_preserve_both_indices() {
        let data = Arc::new(Snapshot::new(Source::Local("π\r\nx\n".into())));
        let mut tree = Tree::leaf(Vec::new());
        let mut rows = Vec::new();
        for i in 0..8192 {
            let at = match i % 3 {
                0 => 0,
                1 => i,
                _ => i / 2,
            };
            let row = i % 2;
            tree.splice(at..at, Some(Span::new(data.clone(), row..row + 1)));
            rows.insert(at, data.line(row).unwrap());
            if i % 101 == 0 {
                check_node(&tree, true);
            }
        }
        assert!(check_node(&tree, true) >= 2);
        tree.splice(113..8001, Some(Span::new(data.clone(), 0..2)));
        rows.splice(113..8001, [data.line(0).unwrap(), data.line(1).unwrap()]);
        loop {
            check_node(&tree, true);
            let mut pos = 0;
            for (i, &text) in rows.iter().enumerate() {
                let (s, offset) = tree.span(i).unwrap();
                assert_eq!(s.data.line(s.rows.start + offset), Some(text));
                assert_eq!(tree.locate(pos), Ok((i, 0)));
                pos += text.len();
            }
            assert_eq!(tree.locate(pos), Ok((rows.len(), 0)));
            if rows.is_empty() {
                break;
            }
            let at = if rows.len() % 2 == 0 {
                0
            } else {
                rows.len() - 1
            };
            tree.splice(at..at + 1, None);
            rows.remove(at);
        }
        assert_eq!(tree.len(), 0);
    }
}
