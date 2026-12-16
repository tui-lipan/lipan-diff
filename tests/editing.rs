use lipan_diff::{Change, Document, compare_lines, lines};

fn check(doc: &Document) {
    let a = lines(doc.baseline());
    let b = lines(doc.current());
    assert_eq!(doc.line_counts(), (a.len(), b.len()));
    for (i, &line) in a.iter().enumerate() {
        assert_eq!(doc.old_line(i), Some(line));
    }
    for (i, &line) in b.iter().enumerate() {
        assert_eq!(doc.new_line(i), Some(line));
    }
    assert_eq!(doc.new_line(b.len()), None);
    let mut x = 0;
    let mut y = 0;
    for edit in doc.edits() {
        assert_eq!(&a[x..edit.old.start], &b[y..edit.new.start]);
        x = edit.old.end;
        y = edit.new.end;
    }
    assert_eq!(&a[x..], &b[y..]);
}

#[test]
fn update_reuses_distant_regions_and_shifts_offsets() {
    let base: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let source = base.replace("line 93", "before");
    let mut doc = Document::new(base.clone(), source.clone());
    let dirty = doc.update(source.replace("line 4\n", "new\r\nmore\n"));
    assert_eq!(dirty.old, 2..7);
    assert_eq!(dirty.new, 2..8);
    assert_eq!(doc.edits().last().unwrap().new, 94..95);
    check(&doc);
    doc.update(base);
    check(&doc);
    assert!(doc.edits().is_empty());
}

#[test]
fn arbitrary_edits_preserve_text_offsets_and_complete_line_boundaries() {
    let mut seed = 1209u64;
    let mut pick = |limit: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize % limit
    };
    let fragments = [
        "\r", "\n", "\r\n", "\n\n", "β", "🎲\n", "\r\n\r", "\nQ", "一", "q\nr\ns", "\rπ\n",
        "\u{301}", "",
    ];
    let mut text = "crlf\r\nlf\ncr\r\n".repeat(12);
    let mut doc = Document::new(text.clone(), text.clone());
    for iteration in 0..8000 {
        let before = text.clone();
        let boundaries: Vec<_> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let x = pick(boundaries.len());
        let y = if text.len() > 800 {
            x + pick(boundaries.len() - x)
        } else {
            (x + pick(4)).min(boundaries.len() - 1)
        };
        text.replace_range(
            boundaries[x]..boundaries[y],
            fragments[pick(fragments.len())],
        );
        let dirty = doc.update(text.clone());
        let mut prior = lines(&before);
        prior.splice(dirty.old, lines(&text)[dirty.new].iter().copied());
        assert_eq!(prior, lines(&text));
        check(&doc);
        let mut old = Vec::new();
        let mut new = Vec::new();
        compare_lines(&before, &text, |kind, line| {
            if kind != Change::Insert {
                old.push(line);
            }
            if kind != Change::Delete {
                new.push(line);
            }
        });
        assert_eq!(old, lines(&before));
        assert_eq!(new, lines(&text));
        if iteration % 233 == 0 {
            doc.rebuild();
            check(&doc);
        }
    }
}
