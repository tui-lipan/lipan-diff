//! Shared by the deterministic smoke test and the coverage-guided fuzzer.
use lipan_diff::{Document, InvalidRange};

// Independent line oracle, including bare CR and no final newline.
fn rows(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == '\n' || (c == '\r' && text.as_bytes().get(i + 1) != Some(&b'\n')) {
            result.push(&text[start..=i]);
            start = i + 1;
        }
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
}

fn verify(doc: &Document, text: &str, row: usize) {
    let old = rows(doc.baseline());
    let new = rows(text);
    assert_eq!(doc.current_byte_len(), text.len());
    assert_eq!(doc.line_counts(), (old.len(), new.len()));
    for (i, line) in new.iter().enumerate() {
        assert_eq!(doc.new_line(i), Some(*line));
    }
    assert_eq!(doc.new_line(new.len()), None);
    let mut a = 0;
    let mut b = 0;
    let mut visible = doc.edits_in(row..row + 3);
    for e in doc.edits() {
        assert!(e.old.start <= e.old.end && e.new.start <= e.new.end);
        assert!(!e.old.is_empty() || !e.new.is_empty());
        assert_eq!(&old[a..e.old.start], &new[b..e.new.start]);
        a = e.old.end;
        b = e.new.end;
        if e.new.start < row + 3 && (b > row || e.new.start == row) {
            assert_eq!(visible.next().as_ref(), Some(e));
        }
    }
    assert!(visible.next().is_none());
    assert_eq!(&old[a..], &new[b..]);
    assert_eq!(doc.current(), text);
    if text == doc.baseline() {
        assert!(doc.edits().is_empty());
    }
}

pub fn exercise(input: &[u8]) {
    const PARTS: &[&str] = &[
        "", "a", "b", "\n", "\r", "\r\n", "\n\r", "\r\r", "😀", "π", "x\r\ny\r", "\u{301}",
        "a\na\n", "中\n",
    ];
    let Some((&seed, ops)) = input.split_first() else {
        return;
    };
    let base = PARTS[seed as usize % PARTS.len()].repeat(1 + seed as usize / 16);
    let mut text = base.clone();
    let mut doc = Document::new(base.as_str(), base.as_str());
    for op in ops.as_chunks::<4>().0.iter().take(128) {
        let start = op[0] as usize % (text.len() + 1);
        let end = if op[3] & 8 == 0 {
            start + op[1] as usize % 5
        } else {
            op[1] as usize % (text.len() + 1)
        };
        let value = PARTS[op[2] as usize % PARTS.len()];
        let range = start..end;
        if text.get(range.clone()).is_none() {
            let prior = doc.edits().to_vec();
            let end = text.len();
            assert_eq!(
                doc.replace_ranges(&[(end..end, "x"), (range.clone(), value)]),
                Err(InvalidRange)
            );
            assert_eq!(doc.replace_range(range, value), Err(InvalidRange));
            assert_eq!(doc.edits(), prior);
        } else {
            let previous = text.clone();
            let saved = (op[3] & 16 != 0).then(|| doc.clone());
            text.replace_range(range.clone(), value);
            let dirty = if op[3] & 3 == 1 {
                doc.update(text.as_str())
            } else if op[3] & 3 == 2 {
                let left = start.saturating_sub((op[3] >> 5) as usize);
                let at = previous.floor_char_boundary(left);
                let extra = PARTS[op[1] as usize % PARTS.len()];
                text.insert_str(at, extra);
                doc.replace_ranges(&[(range, value), (at..at, extra)])
                    .unwrap()
            } else {
                doc.replace_range(range, value).unwrap()
            };
            let mut replay = rows(&previous);
            let next = rows(&text);
            replay.splice(dirty.old, next[dirty.new].iter().copied());
            assert_eq!(replay, next);
            if let Some(saved) = saved {
                verify(&saved, &previous, 0);
            }
        }
        let row = op[2] as usize % (doc.line_counts().1 + 1);
        verify(&doc, &text, row);
        if op[3] & 4 != 0 {
            doc.rebuild();
            verify(&doc, &text, row);
        }
    }
}
