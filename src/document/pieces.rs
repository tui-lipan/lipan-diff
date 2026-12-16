//! Pieces share line-aligned slices of the original and edited snapshots.
mod tree;
use super::{Edit, InvalidRange, Snapshot, Source};
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};
use tree::Tree;

#[derive(Clone, Debug)]
struct Span {
    data: Arc<Snapshot>,
    rows: Range<usize>,
    bytes: usize,
}

impl Span {
    fn byte_range(&self) -> Range<usize> {
        self.data.starts[self.rows.start]..self.data.starts[self.rows.end]
    }

    fn text(&self) -> &str {
        &self.data.source[self.byte_range()]
    }

    fn new(data: Arc<Snapshot>, rows: Range<usize>) -> Self {
        let bytes = data.starts[rows.end] - data.starts[rows.start];
        Self { data, rows, bytes }
    }

    fn slice(&self, rows: Range<usize>) -> Self {
        Self::new(
            self.data.clone(),
            self.rows.start + rows.start..self.rows.start + rows.end,
        )
    }

    fn edit(&mut self, range: Range<usize>, text: &str) -> Option<bool> {
        if range.start > 0
            && range.end < self.bytes
            && self.data.count() == 1
            && let Some(data) = Arc::get_mut(&mut self.data)
            && let Source::Local(line) = &mut data.source
            && line.as_bytes()[range.start - 1] != b'\r'
            && let Some(old) = line.get(range.clone())
            && !old.contains(['\n', '\r'])
        {
            if old == text {
                return Some(false);
            }
            line.replace_range(range, text);
            data.starts[1] = line.len();
            self.bytes = line.len();
            return Some(true);
        }
        None
    }
}

#[derive(Clone, Debug)]
pub(super) struct Pieces {
    tree: Tree,
    joined: OnceLock<String>,
}

impl Pieces {
    pub fn new(data: Arc<Snapshot>) -> Self {
        let mut spans = Vec::new();
        let count = data.count();
        if count > 0 {
            spans.push(Span::new(data, 0..count));
        }
        Self {
            tree: Tree::leaf(spans),
            joined: OnceLock::new(),
        }
    }

    pub fn end(&self) -> (usize, usize) {
        (self.tree.lines, self.tree.bytes)
    }

    pub fn text(&self) -> &str {
        if let Some(span) = self.tree.single() {
            return span.text();
        }
        self.joined.get_or_init(|| {
            let mut s = String::with_capacity(self.tree.bytes);
            self.tree.all(&mut |span| {
                s.push_str(span.text());
                true
            });
            s
        })
    }

    pub fn equals(&self, base: &Snapshot) -> bool {
        let mut byte = 0;
        self.end() == (base.count(), base.source.len())
            && self.tree.all(&mut |span| {
                let range = byte..byte + span.bytes;
                byte = range.end;
                (std::ptr::eq(span.data.as_ref(), base) && span.byte_range() == range)
                    || base.source.get(range) == Some(span.text())
            })
    }

    pub fn index_bytes(&self, base: &Arc<Snapshot>) -> usize {
        let mut counted = std::collections::HashSet::new();
        counted.insert(Arc::as_ptr(base));
        let mut bytes = self.tree.index_bytes();
        self.tree.all(&mut |s| {
            if counted.insert(Arc::as_ptr(&s.data)) {
                bytes += s.data.index_bytes();
            }
            true
        });
        bytes
    }

    pub fn line(&self, line: usize) -> Option<&str> {
        let (span, offset) = self.tree.span(line)?;
        span.data.line(span.rows.start + offset)
    }

    pub fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
    ) -> Result<Option<Edit>, InvalidRange> {
        if range.start > range.end {
            return Err(InvalidRange);
        }
        // A single descent can validate and patch an owned row. Misses
        // use the general path, including its UTF-8 and bounds checks.
        if !text.contains(['\n', '\r'])
            && let Some((first, changed)) = self.tree.edit_line(range.clone(), text)
        {
            if !changed {
                return Ok(None);
            }
            self.joined.take();
            return Ok(Some(Edit {
                old: first..first + 1,
                new: first..first + 1,
            }));
        }
        let (mut first, offset) = self.tree.locate(range.start)?;
        let (last, end_offset) = if range.is_empty() {
            (first, offset)
        } else {
            self.tree.locate(range.end)?
        };
        let mut body = String::new();
        // An insertion can extend an unterminated last row or turn a
        // preceding lone CR into CRLF. Include that boundary in the scan.
        if offset > 0 {
            body.push_str(&self.line(first).unwrap()[..offset]);
        } else if first > 0 {
            let prev = self.line(first - 1).unwrap();
            if !prev.ends_with('\n') {
                first -= 1;
                body.push_str(prev);
            }
        }
        body.push_str(text);
        let mut end = last;
        if let Some(line) = self.line(last)
            && (end_offset != 0 || (!body.is_empty() && !body.ends_with('\n')))
        {
            body.push_str(&line[end_offset..]);
            end += 1;
        }
        let next = Snapshot::new(Source::Local(body));
        let mut from = 0;
        let mut to = next.count();
        while first < end && from < to && self.line(first) == next.line(from) {
            first += 1;
            from += 1;
        }
        while first < end && from < to && self.line(end - 1) == next.line(to - 1) {
            end -= 1;
            to -= 1;
        }
        if first == end && from == to {
            return Ok(None);
        }
        let new_end = first + (to - from);
        let insert = (from < to).then(|| Span::new(Arc::new(next), from..to));
        self.joined.take();
        self.tree.splice(first..end, insert);
        Ok(Some(Edit {
            old: first..end,
            new: first..new_end,
        }))
    }
}
