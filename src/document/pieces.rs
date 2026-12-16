//! Pieces share line-aligned slices of the original and edited snapshots.
mod tree;
use super::{Edit, InvalidRange, Snapshot, Source};
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};
use tree::Tree;

// Keep slack for typing and undo. Reclaim only a large allocation that
// now holds a small fraction of its original content.
fn oversized(capacity: usize, used: usize) -> bool {
    capacity >= 64 * 1024 && used <= capacity / 8
}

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

    // Tiny survivors of a large paste otherwise pin the whole string
    // and every line offset. Never copy slices from the shared baseline.
    fn compact(self) -> Self {
        if let Source::Local(source) = &self.data.source
            && oversized(source.len(), self.bytes)
        {
            let start = self.data.starts[self.rows.start];
            let source = Source::Local(self.text().to_owned());
            let starts = self.data.starts[self.rows.start..=self.rows.end]
                .iter()
                .map(|pos| pos - start)
                .collect();
            Self {
                data: Arc::new(Snapshot { source, starts }),
                rows: 0..self.rows.len(),
                bytes: self.bytes,
            }
        } else {
            self
        }
    }

    fn slice(&self, rows: Range<usize>, removing: bool) -> Self {
        let span = Self::new(
            self.data.clone(),
            self.rows.start + rows.start..self.rows.start + rows.end,
        );
        // A pure insertion can be undone by rejoining the shared slices.
        if removing { span.compact() } else { span }
    }

    fn edit(&mut self, range: Range<usize>, text: &str) -> Option<bool> {
        if range.start == 0
            || range.end >= self.bytes
            || self.rows.start != 0
            || self.rows.end != self.data.count()
        {
            return None;
        }
        let data = Arc::get_mut(&mut self.data)?;
        let Source::Local(line) = &mut data.source else {
            return None;
        };
        let old = line.get(range.clone())?;
        if old == text {
            return Some(false);
        }
        if line.as_bytes()[range.start - 1] == b'\r' {
            return None;
        }
        // Split or rejoin an owned row only at an interior boundary.
        // Leave ambiguous CRLF and unchanged first/last rows to the scanner.
        let interior = !matches!(line.as_bytes()[range.end], b'\r' | b'\n');
        match self.rows.end {
            1 if !old.contains(['\n', '\r']) && !text.contains(['\n', '\r']) => (),
            1 if interior && old.is_empty() && matches!(text, "\n" | "\r\n") => {
                data.starts.reserve_exact(1);
                data.starts.push(0);
                data.starts[1] = range.start + text.len();
                self.rows.end = 2;
            }
            2 if interior
                && text.is_empty()
                && matches!(old, "\n" | "\r\n")
                && range.end == data.starts[1] =>
            {
                data.starts.pop();
                self.rows.end = 1;
            }
            _ => return None,
        }
        line.replace_range(range, text);
        if oversized(line.capacity(), line.len()) {
            line.shrink_to_fit();
        }
        data.starts[self.rows.end] = line.len();
        self.bytes = line.len();
        Some(true)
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

    pub fn chunk(&self, byte: usize) -> Option<&str> {
        self.tree.chunk(byte)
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
        let previous = self.tree.lines;
        if let Some((first, rows)) = self.tree.edit_line(range.clone(), text) {
            if rows == 0 {
                return Ok(None);
            }
            self.joined.take();
            let end = first + rows;
            return Ok(Some(Edit {
                old: first..end,
                new: first..self.tree.lines - (previous - end),
            }));
        }
        self.replace_with(range, text.len(), |_, body| body.push_str(text))
    }

    pub fn replace_group(
        &mut self,
        group: &[(Range<usize>, &str)],
    ) -> Result<Option<Edit>, InvalidRange> {
        let start = group.last().unwrap().0.start;
        let end = group[0].0.end;
        let size = group
            .iter()
            .fold(end - start, |len, (r, s)| len - r.len() + s.len());
        let fill = |source: &Self, body: &mut String| {
            let mut pos = start;
            for (range, text) in group.iter().rev() {
                source.append_gap(body, pos..range.start);
                body.push_str(text);
                pos = range.end;
            }
        };
        // Preserve the in-place path for small edits inside a long row.
        // Otherwise write directly into the new piece, even on large pastes.
        if self.tree.can_reuse_line(start..end, size) {
            let mut body = String::with_capacity(size);
            fill(self, &mut body);
            return self.replace(start..end, &body);
        }
        self.replace_with(start..end, size, fill)
    }

    fn append_gap(&self, out: &mut String, mut gap: Range<usize>) {
        while !gap.is_empty() {
            let chunk = self.chunk(gap.start).unwrap();
            let n = chunk.len().min(gap.len());
            out.push_str(&chunk[..n]);
            gap.start += n;
        }
    }

    fn replace_with(
        &mut self,
        range: Range<usize>,
        size: usize,
        fill: impl FnOnce(&Self, &mut String),
    ) -> Result<Option<Edit>, InvalidRange> {
        let (mut first, offset) = self.tree.locate(range.start)?;
        let (last, end_offset) = if range.is_empty() {
            (first, offset)
        } else {
            self.tree.locate(range.end)?
        };
        let last_line = self.line(last);
        let suffix = if end_offset == 0 {
            0
        } else {
            last_line.unwrap().len() - end_offset
        };
        let mut body = String::with_capacity(offset + size + suffix);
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
        fill(self, &mut body);
        let mut end = last;
        if let Some(line) = last_line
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
        let insert = (from < to).then(|| Span::new(Arc::new(next), from..to).compact());
        self.joined.take();
        self.tree.splice(first..end, insert);
        Ok(Some(Edit {
            old: first..end,
            new: first..new_end,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_owned_line_releases_capacity_after_shrinking() {
        let line = format!("a{}終\r\n", "x".repeat(262144));
        let data = Arc::new(Snapshot::new(Source::Local(line)));
        let mut span = Span::new(data, 0..1);
        assert_eq!(span.edit(1..262145, "β"), Some(true));
        assert_eq!(span.text(), "aβ終\r\n");
        let Source::Local(line) = &span.data.source else {
            unreachable!()
        };
        assert!(!oversized(line.capacity(), line.len()));
    }
}
