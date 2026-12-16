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
    for use_ranges in [false, true] {
        editing_session(use_ranges);
    }
}

fn editing_session(use_ranges: bool) {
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
        let range = boundaries[x]..boundaries[y];
        let replacement = fragments[pick(fragments.len())];
        text.replace_range(range.clone(), replacement);
        let dirty = if use_ranges && iteration % 97 != 96 {
            doc.replace_range(range, replacement).unwrap()
        } else {
            doc.update(text.clone())
        };
        assert_eq!(doc.current_byte_len(), text.len());
        assert_eq!(doc.current(), text);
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

#[test]
fn rejected_byte_ranges_leave_cached_and_shared_text_untouched() {
    let mut doc = Document::new("x\n🎨y\nz", "x\n🎨y\nz");
    for pass in 0..2 {
        let saved = doc.clone();
        let before = doc.current().to_owned();
        let edits = doc.edits().to_vec();
        let end = before.len();
        for range in [3..4, 2..5, end..end - 1, end..usize::MAX] {
            assert_eq!(
                doc.replace_range(range, "oops"),
                Err(lipan_diff::InvalidRange)
            );
            assert_eq!(doc.current(), before);
            assert_eq!(doc.edits(), edits);
        }
        assert_eq!(
            doc.replace_range(2..6, "🎨").unwrap(),
            lipan_diff::Edit::default()
        );
        doc.replace_range(6..7, if pass == 0 { "z" } else { "q" })
            .unwrap();
        assert_eq!(saved.current(), before);
        check(&saved);
        check(&doc);
    }
}

#[test]
fn range_edits_share_the_baseline_and_rejoin_on_undo() {
    use std::sync::Arc;
    let base: Arc<str> = (0..20000)
        .map(|i| format!("item {i}\r\n"))
        .collect::<String>()
        .into();
    let mut doc = Document::new(base.clone(), base.clone());
    let original = doc.index_bytes();
    assert_eq!(original, 20001 * size_of::<usize>());
    let at = base.find("item 10000").unwrap() + 5;
    let dirty = doc.replace_range(at..at + 5, "test").unwrap();
    assert_eq!(dirty.old, 9998..10003);
    assert_eq!(dirty.new, dirty.old);
    for i in 0..1000 {
        doc.replace_range(at..at + 1, if i % 2 == 0 { "a" } else { "t" })
            .unwrap();
    }
    assert_eq!(doc.new_line(10000), Some("item test\r\n"));
    assert!(doc.index_bytes() < original + 1024);
    let mut branch = doc.clone();
    branch.replace_range(at..at + 4, "10000").unwrap();
    assert_eq!(branch.current(), base.as_ref());
    assert!(branch.edits().is_empty());
    assert_ne!(doc.current(), base.as_ref());
    check(&doc);
    check(&branch);
}

#[test]
fn range_edits_join_and_split_crlf_across_piece_boundaries() {
    let mut doc = Document::new("a\rb\nc", "a\rb\nc");
    for (range, replacement, expected) in [
        (2..3, "", "a\r\nc"),
        (2..2, "β", "a\rβ\nc"),
        (5..6, "", "a\rβ\n"),
        (5..5, "🎲", "a\rβ\n🎲"),
        (0..9, "", ""),
        (0..0, "a\rb\nc", "a\rb\nc"),
    ] {
        doc.replace_range(range, replacement).unwrap();
        assert_eq!(doc.current(), expected);
        check(&doc);
    }
    assert!(doc.edits().is_empty());
}

#[test]
fn distant_ranges_survive_snapshot_switch_and_rebuild() {
    use std::sync::Arc;
    let base: Arc<str> = (0..4096)
        .map(|i| format!("let item_{i:04};\n"))
        .collect::<String>()
        .into();
    let mut text = base.to_string();
    let mut doc = Document::new(base.clone(), base.clone());
    for i in (0..4096).step_by(8).rev() {
        let start = 14 * i + 4;
        doc.replace_range(start..start + 4, "value").unwrap();
        text.replace_range(start..start + 4, "value");
    }
    assert_eq!(doc.edits().len(), 512);
    assert_eq!(doc.current(), text);
    check(&doc);
    let saved = doc.clone();
    let cut = text.find("item_0017").unwrap()..text.find("item_4021").unwrap();
    doc.replace_range(cut.clone(), "π\r\n新").unwrap();
    text.replace_range(cut, "π\r\n新");
    assert_eq!(doc.current(), text);
    assert_eq!(doc.current_byte_len(), text.len());
    assert_eq!(saved.edits().len(), 512);
    check(&saved);
    check(&doc);
    doc.rebuild();
    check(&doc);
    let cloned = doc.clone();
    text.replace_range(0..15, "é\r\n");
    doc.update(text.clone());
    assert_eq!(doc.current(), text);
    check(&doc);
    doc.replace_range(0..text.len(), &base).unwrap();
    assert!(doc.edits().is_empty());
    assert_eq!(doc.current(), base.as_ref());
    check(&cloned);
}

#[test]
fn snapshot_blocks_round_back_to_scalar_and_crlf_boundaries() {
    for n in [32767, 32768, 32769, 65536] {
        let run = "a".repeat(n);
        let before = format!("{run}🎲\r\n{run}");
        let after = format!("{run}🎨\rX\n{run}");
        let mut doc = Document::new(before.clone(), before.clone());
        doc.update(after.clone());
        assert_eq!(doc.current(), after);
        check(&doc);
        doc.update(before);
        assert!(doc.edits().is_empty());
        check(&doc);
    }
}

#[test]
fn edits_confined_to_an_insertion_keep_its_unchanged_neighbors() {
    let base = "head\ntail\n";
    let mut working = format!("head\n{}tail\n", "item\n".repeat(4096));
    let mut doc = Document::new(base, working.clone());
    let at = working.find("tail").unwrap();
    let dirty = doc.replace_range(at..at, "more\r\n").unwrap();
    working.insert_str(at, "more\r\n");
    assert_eq!(dirty.old, 1..4098);
    assert_eq!(dirty.new, 1..4099);
    assert_eq!(doc.edits()[0].old, 1..1);
    assert_eq!(doc.edits()[0].new, 1..4098);
    check(&doc);
    working.replace_range(5..15, "different\n");
    doc.update(working.clone());
    assert_eq!(doc.edits()[0].new, 1..4097);
    check(&doc);
    let at = working.find("tail").unwrap();
    doc.replace_range(5..at, "").unwrap();
    assert_eq!(doc.current(), base);
    assert!(doc.edits().is_empty());
}

#[test]
fn undoing_temporary_rows_rejoins_shared_slices_with_other_edits_active() {
    let base: std::sync::Arc<str> = (0..2048)
        .map(|i| format!("row {i:04}\r\n"))
        .collect::<String>()
        .into();
    let mut doc = Document::new(base.clone(), base.clone());
    doc.replace_range(0..3, "new").unwrap();
    let initial = doc.index_bytes();
    for row in 8..2048 {
        let at = row * 10;
        let temp = "試\r\n";
        doc.replace_range(at..at, temp).unwrap();
        doc.replace_range(at..at + temp.len(), "").unwrap();
    }
    assert_eq!(doc.current(), base.replacen("row", "new", 1));
    assert_eq!(doc.edits().len(), 1);
    assert!(doc.index_bytes() < initial + 1024);
    check(&doc);
}

#[test]
fn isolated_rewrites_validate_owned_rows_and_undo_after_a_line_shift() {
    let base: String = (0..32).map(|i| format!("row {i:02}\n")).collect();
    let mut doc = Document::new(base.clone(), base.clone());
    doc.replace_range(0..0, "added\n").unwrap();
    let at = doc.current().find("15").unwrap();
    doc.replace_range(at..at + 2, "π").unwrap();
    let prior = doc.edits().to_vec();
    assert_eq!(prior[1].old, 15..16);
    assert_eq!(prior[1].new, 16..17);
    for range in [at + 1..at + 1, at..at + 1, at..usize::MAX] {
        assert_eq!(doc.replace_range(range, "x"), Err(lipan_diff::InvalidRange));
        assert_eq!(doc.edits(), prior);
        assert_eq!(doc.new_line(16), Some("row π\n"));
    }
    let dirty = doc.replace_range(at..at + 2, "長").unwrap();
    assert_eq!(dirty.old, 14..19);
    assert_eq!(dirty.old, dirty.new);
    assert_eq!(doc.edits(), prior);
    assert_eq!(doc.new_line(16), Some("row 長\n"));
    check(&doc);
    doc.replace_range(at..at + 3, "15").unwrap();
    assert_eq!(doc.edits(), &prior[..1]);
    doc.replace_range(0..6, "").unwrap();
    assert!(doc.edits().is_empty());
    assert_eq!(doc.current(), base);
    check(&doc);
}
