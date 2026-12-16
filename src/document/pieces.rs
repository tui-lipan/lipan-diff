//! A span always starts and ends on complete logical lines. Only its
//! position moves when an edit shifts the following text.
use super::{Edit, InvalidRange, Snapshot, Source};
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Debug)]
struct Span {
    data: Arc<Snapshot>,
    rows: Range<usize>,
    line: usize,
    byte: usize,
}

impl Span {
    fn bytes(&self) -> Range<usize> {
        self.data.starts[self.rows.start]..self.data.starts[self.rows.end]
    }

    fn text(&self) -> &str {
        &self.data.source[self.bytes()]
    }

    fn row(&self, line: usize) -> usize {
        self.rows.start + (line - self.line)
    }

    fn end(&self) -> (usize, usize) {
        (self.line + self.rows.len(), self.byte + self.bytes().len())
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Pieces {
    spans: Vec<Span>,
    joined: OnceLock<String>,
}

impl Pieces {
    pub fn new(data: Arc<Snapshot>) -> Self {
        let mut pieces = Self::default();
        if data.count() != 0 {
            pieces.spans.push(Span {
                rows: 0..data.count(),
                data,
                line: 0,
                byte: 0,
            });
        }
        pieces
    }

    pub fn end(&self) -> (usize, usize) {
        self.spans.last().map_or((0, 0), Span::end)
    }

    pub fn text(&self) -> &str {
        if let [span] = &self.spans[..] {
            return span.text();
        }
        self.joined.get_or_init(|| {
            let mut s = String::with_capacity(self.end().1);
            for span in &self.spans {
                s.push_str(span.text());
            }
            s
        })
    }

    pub fn equals(&self, base: &Snapshot) -> bool {
        self.end() == (base.count(), base.source.len())
            && self.spans.iter().all(|span| {
                let range = span.byte..span.end().1;
                (std::ptr::eq(span.data.as_ref(), base) && span.bytes() == range)
                    || base.source.get(range) == Some(span.text())
            })
    }

    pub fn index_bytes(&self, base: &Arc<Snapshot>) -> usize {
        // Splitting a span shares its line offsets with both halves.
        let mut counted = std::collections::HashSet::new();
        counted.insert(Arc::as_ptr(base));
        self.spans.capacity() * size_of::<Span>()
            + self
                .spans
                .iter()
                .filter(|s| counted.insert(Arc::as_ptr(&s.data)))
                .map(|s| s.data.index_bytes())
                .sum::<usize>()
    }

    fn span_at(&self, line: usize) -> usize {
        self.spans
            .partition_point(|s| s.line + s.rows.len() <= line)
    }

    pub fn line(&self, line: usize) -> Option<&str> {
        let span = self.spans.get(self.span_at(line))?;
        span.data.line(span.row(line))
    }

    // Return the line containing the byte and the offset within it.
    // The end of input has its own sentinel, including for an empty file.
    fn locate(&self, byte: usize) -> Result<(usize, usize), InvalidRange> {
        let (lines, len) = self.end();
        if byte > len {
            return Err(InvalidRange);
        }
        if byte == len {
            return Ok((lines, 0));
        }
        let idx = self.spans.partition_point(|span| span.byte <= byte) - 1;
        let span = &self.spans[idx];
        let pos = span.bytes().start + (byte - span.byte);
        if !span.data.source.is_char_boundary(pos) {
            return Err(InvalidRange);
        }
        let row = span.data.starts.partition_point(|&offset| offset <= pos) - 1;
        Ok((
            span.line + (row - span.rows.start),
            pos - span.data.starts[row],
        ))
    }

    pub fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
    ) -> Result<Option<Edit>, InvalidRange> {
        if range.start > range.end {
            return Err(InvalidRange);
        }
        let (mut first, offset) = self.locate(range.start)?;
        let (last, end_offset) = self.locate(range.end)?;
        // The common typing case owns a single row. Keep its allocation
        // while edits stay inside the row and away from CRLF boundaries.
        if first == last && offset > 0 && !text.contains(['\n', '\r']) {
            let at = self.span_at(first);
            let span = &mut self.spans[at];
            if let Some(data) = Arc::get_mut(&mut span.data)
                && data.count() == 1
                && let Source::Local(line) = &mut data.source
                && line.as_bytes()[offset - 1] != b'\r'
                && !line[offset..end_offset].contains(['\n', '\r'])
            {
                if &line[offset..end_offset] == text {
                    return Ok(None);
                }
                line.replace_range(offset..end_offset, text);
                data.starts[1] = line.len();
                self.joined.take();
                self.reposition(at + 1);
                return Ok(Some(Edit {
                    old: first..first + 1,
                    new: first..first + 1,
                }));
            }
        }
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
        let insert = (from < to).then(|| Span {
            data: Arc::new(next),
            rows: from..to,
            line: 0,
            byte: 0,
        });
        self.splice(first..end, insert);
        Ok(Some(Edit {
            old: first..end,
            new: first..new_end,
        }))
    }

    fn splice(&mut self, rows: Range<usize>, insert: Option<Span>) {
        let start = self.span_at(rows.start);
        let mut stop = self.span_at(rows.end);
        let mut prefix = None;
        let mut suffix = None;
        if let Some(span) = self.spans.get(start)
            && span.line < rows.start
        {
            let mut head = span.clone();
            head.rows.end = span.row(rows.start);
            prefix = Some(head);
        }
        if let Some(span) = self.spans.get(stop)
            && span.line < rows.end
        {
            let mut tail = span.clone();
            tail.rows.start = span.row(rows.end);
            suffix = Some(tail);
            stop += 1;
        }
        self.joined.take();
        self.spans
            .splice(start..stop, prefix.into_iter().chain(insert).chain(suffix));
        self.reposition(start);
    }

    fn reposition(&mut self, start: usize) {
        let mut pos = if start == 0 {
            (0, 0)
        } else {
            self.spans[start - 1].end()
        };
        for span in &mut self.spans[start..] {
            (span.line, span.byte) = pos;
            pos = span.end();
        }
    }
}
