use lipan_diff::{Document, Edit, InvalidRange, lines};
use std::ops::Range;

// Descending byte offsets remain valid when applied one at a time.
// Ambiguous lines may align differently, so replay both outputs.
fn apply(doc: &mut Document, text: &mut String, batch: &[(Range<usize>, &str)]) {
    let before = text.clone();
    for (range, value) in batch {
        text.replace_range(range.clone(), value);
    }
    let dirty = doc.replace_ranges(batch).unwrap();
    let mut prior = lines(&before);
    let next = lines(text);
    prior.splice(dirty.old, next[dirty.new].iter().copied());
    assert_eq!(prior, next);
    assert_eq!(doc.current_byte_len(), text.len());
    assert_eq!(doc.current(), text);

    let base = lines(doc.baseline());
    assert_eq!(doc.line_counts(), (base.len(), next.len()));
    for (i, &row) in next.iter().enumerate() {
        assert_eq!(doc.new_line(i), Some(row));
    }
    let mut old = 0;
    let mut new = 0;
    for edit in doc.edits_in(0..usize::MAX) {
        assert_eq!(&base[old..edit.old.start], &next[new..edit.new.start]);
        old = edit.old.end;
        new = edit.new.end;
    }
    assert_eq!(&base[old..], &next[new..]);
    assert!(doc.edits_in(0..usize::MAX).eq(doc.edits().iter().cloned()));
    if text == doc.baseline() {
        assert!(doc.edits().is_empty());
    }
}

#[test]
fn invalid_batches_leave_both_flat_and_fragmented_copies_untouched() {
    let mut doc = Document::new("x\nπ\na\nb\n", "x\nπ\na\nb\n");
    for pass in 0..2 {
        let saved = doc.clone();
        let text = saved.current();
        let end = text.len();
        let edits = doc.edits().to_vec();
        let bytes = doc.index_bytes();
        for bad in [3..4, 2..3, 3..3, end..end - 1, 5..end, end..end] {
            let batch = [(end..end, "more"), (5..6, "A"), (bad, "oops")];
            assert_eq!(doc.replace_ranges(&batch), Err(InvalidRange));
            assert_eq!(doc.current(), text);
            assert_eq!(doc.edits(), edits);
            assert_eq!(doc.index_bytes(), bytes);
        }
        let invalid = [(end..usize::MAX, ""), (0..1, "X")];
        assert_eq!(doc.replace_ranges(&invalid), Err(InvalidRange));
        assert_eq!(doc.replace_ranges(&[]).unwrap(), Edit::default());
        let same = [(end..end, ""), (2..4, "π"), (0..1, &text[..1])];
        assert_eq!(doc.replace_ranges(&same).unwrap(), Edit::default());
        assert_eq!(doc.edits(), edits);
        assert_eq!(doc.current(), text);
        if pass == 0 {
            doc.replace_range(0..1, "X").unwrap();
        }
    }
}

#[test]
fn touching_ranges_and_repeated_insertions_preserve_order_across_crlf() {
    let mut text = String::from("a\rb\nc\r\n");
    let mut doc = Document::new(text.as_str(), text.as_str());
    apply(
        &mut doc,
        &mut text,
        &[(6..6, "β"), (2..3, ""), (1..2, "\r")],
    );
    assert_eq!(text, "a\r\nc\rβ\n");
    apply(&mut doc, &mut text, &[(5..7, ""), (2..2, "b")]);
    assert!(doc.edits().is_empty());
    apply(&mut doc, &mut text, &[(3..7, ""), (0..3, "")]);
    apply(
        &mut doc,
        &mut text,
        &[(0..0, "終"), (0..0, "\n"), (0..0, "\r")],
    );
    assert_eq!(text, "\r\n終");
}

#[test]
fn scattered_line_shifts_refresh_an_indexed_document_and_preserve_clones() {
    let mut text: String = (0..4096).map(|i| format!("row {i:04}\r\n")).collect();
    let mut doc = Document::new(text.as_str(), text.as_str());
    for at in (0..text.len()).step_by(80) {
        doc.replace_range(at..at + 3, "new").unwrap();
        text.replace_range(at..at + 3, "new");
    }
    // A row shift with hundreds of later changes promotes the relative index.
    doc.replace_range(0..0, "π\n").unwrap();
    text.insert_str(0, "π\n");
    let saved = doc.clone();
    let batch = [(40003..40006, "X\nY"), (18003..18013, ""), (0..3, "")];
    apply(&mut doc, &mut text, &batch);
    assert_eq!(saved.edits().len(), 512);
    assert_eq!(saved.new_line(0), Some("π\n"));
    let dense: Vec<_> = (0..50).rev().map(|i| (10 * i..10 * i + 3, "   ")).collect();
    apply(&mut doc, &mut text, &dense);
}

#[test]
fn mixed_batches_match_sequential_string_edits() {
    let parts = [
        "", "a", "π", "😀", "\r", "\n", "\r\n", "\n\r", "x\ry\nz", "\u{301}",
    ];
    let mut seed = 1209u64;
    let mut pick = |limit: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize % limit
    };
    let mut text = "π\r\nabc\r😀\n".repeat(12);
    let mut doc = Document::new(text.as_str(), text.as_str());
    for _ in 0..2048 {
        let positions: Vec<_> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let mut limit = positions.len() - 1;
        let mut batch = Vec::new();
        for _ in 0..1 + pick(8) {
            let end = pick(limit + 1);
            let start = end.saturating_sub(pick(5));
            batch.push((positions[start]..positions[end], parts[pick(parts.len())]));
            limit = start;
        }
        apply(&mut doc, &mut text, &batch);
    }
}

#[test]
fn nearby_edits_reuse_a_long_owned_row() {
    let source = "a".repeat(1 << 20);
    let mut doc = Document::new(source.as_str(), source.as_str());
    doc.replace_range(0..1, "b").unwrap();
    let row = doc.new_line(0).unwrap().as_ptr();
    let at = source.len() - 64;
    doc.replace_ranges(&[(at + 16..at + 17, "C"), (at..at + 1, "D")])
        .unwrap();
    let after = doc.new_line(0).unwrap();
    assert_eq!(after.as_ptr(), row);
    assert_eq!(&after[at..at + 17], "DaaaaaaaaaaaaaaaC");
}
