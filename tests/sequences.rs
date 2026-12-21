use lipan_diff::{Change, Edit, compare, compare_lines, edits, lines, minimal_edits, words};

fn distance<T: Eq>(a: &[T], b: &[T]) -> usize {
    let mut previous: Vec<_> = (0..=b.len()).collect();
    let mut next = vec![0; b.len() + 1];
    for (i, left) in a.iter().enumerate() {
        next[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            next[j + 1] = if left == right {
                previous[j]
            } else {
                next[j].min(previous[j + 1]) + 1
            };
        }
        std::mem::swap(&mut previous, &mut next);
    }
    previous[b.len()]
}

fn verify<T: Eq + std::fmt::Debug>(a: &[T], b: &[T], edits: &[Edit]) -> usize {
    let (mut x, mut y, mut count) = (0, 0, 0);
    for e in edits {
        assert!(!e.old.is_empty() || !e.new.is_empty());
        assert_eq!(&a[x..e.old.start], &b[y..e.new.start]);
        (x, y) = (e.old.end, e.new.end);
        count += e.old.len() + e.new.len();
    }
    assert_eq!(&a[x..], &b[y..]);
    count
}

#[test]
fn short_sequences_match_independent_distance_oracle() {
    let cases: Vec<Vec<u8>> = (1u32..256)
        .map(|v| (0..v.ilog2()).map(|i| ((v >> i) & 1) as u8).collect())
        .collect();
    for a in &cases {
        for b in &cases {
            assert_eq!(verify(a, b, &edits(a, b)), distance(a, b), "{a:?} {b:?}");
        }
    }
}

#[test]
fn large_inputs_and_unbalanced_lengths() {
    let mut seed = 10007u64;
    let mut sequence = |n: usize, alphabet: usize| {
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                (seed >> 32) as usize % alphabet
            })
            .collect::<Vec<_>>()
    };
    for &(n, m, k) in &[
        (600, 800, 3),
        (1300, 15, 7),
        (100, 1000, 11),
        (620, 400, 300),
        (700, 800, 100000),
    ] {
        let a = sequence(n, k);
        let b = sequence(m, k);
        let best = distance(&a, &b);
        assert_eq!(verify(&a, &b, &minimal_edits(&a, &b)), best);
        assert!(verify(&a, &b, &edits(&a, &b)) >= best);
    }
    for _ in 0..800 {
        let a = sequence(57, 7);
        let b = sequence(118, 7);
        assert_eq!(verify(&a, &b, &edits(&a, &b)), distance(&a, &b));
    }
}

#[test]
fn repeated_context_and_sparse_swaps() {
    let mut a = vec![0; 100_000];
    let mut b = vec![2; 100_000];
    for i in (0..100_000).step_by(5) {
        a[i] = 1;
        b[i + 1] = 1;
    }
    assert_eq!(verify(&a, &b, &edits(&a, &b)), 160000);
    let mut a: Vec<_> = (0..20_000).collect();
    let b = a.clone();
    a[..500].reverse();
    a[18000..].reverse();
    assert_eq!(verify(&a, &b, &edits(&a, &b)), 4996);
}

#[test]
fn borrowed_token_streams_keep_line_endings_and_order() {
    let a = "\rα\r\n\nold\nlast";
    let b = "\rα\r\n\nnew\nlast";
    assert_eq!(lines(a), ["\r", "α\r\n", "\n", "old\n", "last"]);
    assert_eq!(words(" 📦箱\u{a0}\tπ"), [" ", "📦箱", "\u{a0}\t", "π"]);
    let mut changes = Vec::new();
    compare(&lines(a), &lines(b), |k, t| changes.push((k, t)));
    assert_eq!(
        changes[3..5],
        [(Change::Delete, "old\n"), (Change::Insert, "new\n")]
    );
    for (omit, expected) in [(Change::Insert, a), (Change::Delete, b)] {
        let source: String = changes
            .iter()
            .filter(|(k, _)| *k != omit)
            .map(|(_, s)| *s)
            .collect();
        assert_eq!(source, expected);
    }
}

#[test]
fn unique_section_markers_survive_distant_reordering() {
    let x: Vec<_> = (0..160).collect();
    let y: Vec<_> = (160..320).collect();
    let body: Vec<_> = (320..960).collect();
    let divider = [1000];
    let a = [&x[..], &body, &y, &divider, &x, &body, &y].concat();
    let b = [&y[..], &body, &x, &divider, &y, &body, &x].concat();
    let changes = edits(&a, &b);
    verify(&a, &b, &changes);
    let pivot = a.iter().position(|v| *v == 1000).unwrap();
    assert!(
        changes
            .iter()
            .all(|e| !e.old.contains(&pivot) && !e.new.contains(&pivot))
    );
}

// Check both streams token by token. Concatenating the output alone would
// miss a split CRLF or an extra empty token at EOF.
fn line_distance(old: &[&str], new: &[&str]) -> usize {
    let (a, b) = (old.concat(), new.concat());
    let (mut left, mut right) = (old.iter().copied(), new.iter().copied());
    let mut split = Vec::new();
    compare(old, new, |kind, line| split.push((kind, line)));
    let mut split = split.into_iter();
    let mut count = 0;
    let mut inserting = false;
    compare_lines(&a, &b, |kind, line| {
        assert_eq!(split.next(), Some((kind, line)));
        if kind != Change::Insert {
            assert_eq!(left.next(), Some(line));
        }
        if kind != Change::Delete {
            assert_eq!(right.next(), Some(line));
        }
        assert!(!(inserting && kind == Change::Delete));
        inserting = kind == Change::Insert;
        count += usize::from(kind != Change::Equal);
    });
    assert!(left.next().is_none() && right.next().is_none() && split.next().is_none());
    count
}

#[test]
fn short_line_streams_match_distance_oracle() {
    let mut cases = vec![vec![]];
    let mut start = 0;
    for _ in 0..4 {
        let end = cases.len();
        for i in start..end {
            for line in ["é\r", "é\r\n", "📦\n"] {
                let mut rows = cases[i].clone();
                rows.push(line);
                cases.push(rows);
            }
        }
        start = end;
    }
    for a in &cases {
        for b in &cases {
            assert_eq!(line_distance(a, b), distance(a, b), "{a:?} {b:?}");
        }
    }
}

#[test]
fn scattered_replacements_keep_context_and_unterminated_last_line() {
    for end in ["\n", "\r", "\r\n"] {
        let old_line = format!("café{end}");
        let new_line = format!("café 箱{end}");
        let mut a = vec!["same\n"; 4096];
        let mut b = a.clone();
        for i in (0..4096).step_by(32) {
            a[i] = &old_line;
            b[i] = &new_line;
        }
        a.push("尾");
        b.push("末");
        // Every changed row is absent from the other side.
        assert_eq!(line_distance(&a, &b), 2 * 129);
    }
}

#[test]
fn shifted_runs_with_sparse_positional_mismatches_keep_the_interior() {
    // At matching indices only every 32nd row differs. Rotating this whole
    // section by one line still costs just one deletion and one insertion.
    let mut a = vec!["before\n"];
    for _ in 0..24 {
        for row in ["a\n", "b\n", "c\n"] {
            a.extend([row; 32]);
        }
    }
    let mut b = a.clone();
    b[0] = "edited\n";
    b[1..].rotate_left(1);
    a.extend(["separator\n", "old\n"]);
    b.extend(["separator\n", "new\n"]);
    assert_eq!(line_distance(&a, &b), 6);
    b.push("extra");
    assert_eq!(line_distance(&a, &b), 7);
}

#[test]
fn sparse_alignment_checks_equality_even_when_all_hashes_collide() {
    #[derive(Debug, PartialEq, Eq)]
    struct Token(usize);
    impl std::hash::Hash for Token {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            state.write_u8(0);
        }
    }

    // The edit distance exceeds the wavefront budget. Every eighth token
    // in the second input has two possible matches in the first.
    let a: Vec<_> = (0..512).map(|i| Token(i / 2)).collect();
    let b: Vec<_> = (0..512)
        .map(|i| Token(if i % 8 == 3 { i / 2 } else { i + 512 }))
        .collect();
    let best = distance(&a, &b);
    assert_eq!(verify(&a, &b, &minimal_edits(&a, &b)), best);
    assert_eq!(verify(&a, &b, &edits(&a, &b)), best);
}

#[test]
fn one_sided_edits_keep_every_token_in_the_shorter_sequence() {
    let a: Vec<_> = (0..512).map(|i| i % 7).collect();
    let b: Vec<_> = a.iter().flat_map(|&v| [8, v, 9]).collect();
    for (old, new) in [(&a, &b), (&b, &a)] {
        assert_eq!(verify(old, new, &edits(old, new)), b.len() - a.len());
    }
}

#[test]
fn line_boundaries_across_word_and_block_edges() {
    // All eight bit positions, including runs of adjacent LFs. A vertical
    // tab next to LF can look like a second match in a borrowing byte mask.
    for pattern in 0..256 {
        let block: String = (0..8)
            .map(|i| {
                if pattern & (1 << i) == 0 {
                    '\n'
                } else {
                    '\u{b}'
                }
            })
            .collect();
        for repeat in [1, 4] {
            let text = format!("{}é\n\n尾", block.repeat(repeat));
            assert_eq!(lines(&text), text.split_inclusive('\n').collect::<Vec<_>>());
        }
    }
    for pad in 0..=128 {
        let prefix = "a".repeat(pad);
        for ending in ["\r", "\r\n", "\n"] {
            let first = format!("{prefix}{ending}");
            let second = format!("{}\n", "雪".repeat(32));
            let input = format!("{first}{second}end\r");
            assert_eq!(lines(&input), [first.as_str(), second.as_str(), "end\r"]);
            assert_eq!(
                lines(&format!("{first}{second}")),
                [first.as_str(), second.as_str()]
            );
        }
    }
}

#[test]
fn rotations_preserve_the_longer_run_and_recheck_repeated_rows() {
    let rows: Vec<_> = (0..128).map(|i| format!("row {i}\r\n")).collect();
    for period in [128, 16] {
        let middle: Vec<_> = rows[..period]
            .iter()
            .map(String::as_str)
            .cycle()
            .take(128)
            .collect();
        let mut old = vec!["prefix\n"];
        old.extend(&middle);
        old.push("end");
        for offset in [25, 64, 96] {
            let mut new = old.clone();
            new[1..129].rotate_left(offset);
            assert_eq!(line_distance(&old, &new), distance(&old, &new));
        }
    }
}

#[test]
fn narrow_changes_in_long_generated_rows_preserve_both_streams() {
    let rows: Vec<_> = (0..80)
        .map(|i| format!("{}{:03}{}\n", "x".repeat(20), i, "z".repeat(70)))
        .collect();
    for n in [25, 80] {
        let mut new: Vec<_> = rows[..n].iter().map(String::as_str).collect();
        let old = new.clone();
        new.reverse();
        assert_eq!(line_distance(&old, &new), 2 * (n - 1));
    }
}

#[test]
fn pruned_repeated_rows_match_the_distance_oracle() {
    let mut seed = 41_u32;
    let mut pick = |n: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) as usize % n
    };
    let pool = [
        "removed\n",
        "é\r\n",
        "📦\n",
        "\n",
        "}\n",
        "x\r\n",
        "added\n",
    ];
    for _ in 0..96 {
        let n = 24 + pick(96);
        let m = 24 + pick(96);
        let mut old: Vec<_> = (0..n).map(|_| pool[pick(6)]).collect();
        let mut new: Vec<_> = (0..m).map(|_| pool[1 + pick(6)]).collect();
        old.push("old");
        new.push("new");
        assert_eq!(line_distance(&old, &new), distance(&old, &new));
    }
}

#[test]
fn unique_anchors_project_duplicate_gaps_to_original_rows() {
    let rows: Vec<_> = (0..512).map(|i| format!("section {i}\n")).collect();
    let mut old = Vec::new();
    let mut new = Vec::new();
    for row in &rows {
        old.extend(["old\n", "removed\n", row, "}\n", "\n"]);
        new.extend(["new\n", row, "\n", "}\n", "added\n"]);
    }
    // Both sides lose two exclusive rows and one of the swapped separators
    // per section. Skipping a section marker can only recover one separator.
    assert_eq!(line_distance(&old, &new), 6 * rows.len());
}

#[test]
fn asymmetric_index_keeps_original_coordinates_across_reordered_runs() {
    // The shorter side fits a table half the size. Both directions must
    // project the unique anchors and repeated rows back onto the inputs.
    let labels: Vec<_> = (0..160).map(|i| format!("item {i}\n")).collect();
    let mut a = vec!["old\n"; 10];
    let mut b = vec!["added\n"; 320];
    for line in &labels {
        a.extend([line.as_str(), "}\n"]);
        b.extend([line.as_str(), "}\n"]);
    }
    b[320 + 80..320 + 88].rotate_left(4);
    b.push("tail\n");
    a.push("end\n");
    let expected = distance(&a, &b);
    assert_eq!(line_distance(&a, &b), expected);
    assert_eq!(line_distance(&b, &a), expected);
}

#[test]
fn overlapping_repeated_blocks_reuse_the_first_occurrence() {
    // Following the first match soon reads IDs copied earlier in the
    // same run. A repeated separator also occurs twice within the block.
    let mut a = vec!["removed\n"; 160];
    let mut b = vec!["added\n"; 160];
    for i in 0..96 {
        a.extend(["x\n", "}\n", "y\n", "}\n"]);
        if i == 31 || i == 68 {
            b.push("changed\n");
        }
        b.extend(["x\n", "}\n", "y\n", "}\n"]);
    }
    a.push("old\n");
    b.push("new\n");
    let expected = distance(&a, &b);
    assert_eq!(line_distance(&a, &b), expected);
    assert_eq!(line_distance(&b, &a), expected);
}

#[test]
fn sparse_repeated_gaps_replay_at_and_beyond_the_short_path_limit() {
    // All tokens survive filtering and both ends differ. Each shifted
    // separator costs one deletion and one insertion. At four shifts and
    // 24 extra separators the shortest path uses all 32 edit bits.
    let rows: Vec<_> = (0..320).map(|i| format!("row {i}\n")).collect();
    for (shifts, extra) in [(4, 24), (5, 24), (4, 25)] {
        let mut a = Vec::new();
        let mut b = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let moved = i % 64 == 0 && i / 64 < shifts;
            if moved {
                a.push("}\n");
            }
            a.push(row.as_str());
            b.push(row.as_str());
            if moved {
                b.push("}\n");
            }
        }
        b.extend(std::iter::repeat_n("}\n", extra));
        let expected = distance(&a, &b);
        assert_eq!(expected, 2 * shifts + extra);
        assert_eq!(line_distance(&a, &b), expected);
        assert_eq!(line_distance(&b, &a), expected);
    }
}

#[test]
fn short_dense_matches_fill_two_words_in_both_orientations() {
    // The unique marker competes with a longer sequence of repeats.
    // Even when the original gap exceeds the search budget, pruning
    // leaves exactly 128 eligible rows on the short side.
    let mut a = vec!["old\n"; 200];
    a.push("marker\n");
    a.extend(["repeat\n"; 127]);
    let mut b = vec!["repeat\n"; 193];
    b.push("marker\n");
    b.extend(["new\n"; 200]);
    let expected = distance(&a, &b);
    assert_eq!(expected, a.len() + b.len() - 2 * 127);
    assert_eq!(line_distance(&a, &b), expected);
    assert_eq!(line_distance(&b, &a), expected);
}

#[test]
fn multiword_matches_carry_across_the_boundary_in_both_orientations() {
    // The first hit starts at bit one and must carry through bit 128.
    // Pinning the unique marker would discard every repeat match.
    for n in [129, 192, 255, 256] {
        let mut a = vec!["marker\n"];
        a.resize(n, "repeat\n");
        let mut b = vec!["repeat\n"; 511];
        b.push("marker\n");
        let expected = distance(&a, &b);
        assert_eq!(expected, a.len() + b.len() - 2 * (n - 1));
        assert_eq!(line_distance(&a, &b), expected);
        assert_eq!(line_distance(&b, &a), expected);
    }
}

#[test]
fn repeated_gaps_share_scratch_without_pinning_isolated_markers() {
    let mut a = vec!["removed\n"; 140];
    let mut b = vec!["added\n"; 140];
    a.push("A\n");
    a.extend(["x\r\n"; 149]);
    b.extend(["x\r\n"; 149]);
    b.push("A\n");
    for rows in [&mut a, &mut b] {
        rows.push("divider\n");
        rows.extend(["context\n"; 32]);
    }
    // x had a slot in the first gap but is absent on the short side
    // of the second gap. Its old slot now belongs to another ID.
    a.push("B\n");
    a.extend(["é\n"; 149]);
    b.push("x\r\n");
    b.extend(["é\n"; 149]);
    b.push("B\n");
    let expected = distance(&a, &b);
    assert_eq!(expected, 280 + 5);
    assert_eq!(line_distance(&a, &b), expected);
    assert_eq!(line_distance(&b, &a), expected);
}

#[test]
fn distant_unique_run_does_not_displace_a_longer_repeated_match() {
    let labels: Vec<_> = (0..32).map(|i| format!("label {i}\n")).collect();
    for width in [257, 512, 513, 1024, 1025, 1536, 1537, 2048] {
        let repeats = vec!["body\n"; width - labels.len()];
        let mut a = vec!["removed\n"; 160];
        a.extend(labels.iter().map(String::as_str));
        a.extend_from_slice(&repeats);
        let mut b = repeats;
        b.extend(labels.iter().map(String::as_str));
        b.extend(["added\n"; 160]);

        // No subsequence can contain both a label and a body line.
        let expected = 2 * (160 + labels.len());
        assert_eq!(line_distance(&a, &b), expected, "width {width}");
        assert_eq!(line_distance(&b, &a), expected, "width {width} reversed");
    }
}

#[test]
fn wide_dense_gaps_match_independent_distance_with_asymmetric_edges() {
    let mut seed = 43_u32;
    let mut rows = |n: usize| {
        let pool = ["a\n", "b\n", "雪\r\n", "é\n", "c\n", "d\n", "}\n"];
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                pool[(seed >> 16) as usize % pool.len()]
            })
            .collect::<Vec<_>>()
    };
    for (n, m) in [(321, 445), (651, 807), (1099, 1309), (1597, 1789)] {
        let mut a = vec!["deleted\n"; 160];
        a.extend(rows(n));
        let mut b = rows(m);
        b.extend(["added\n"; 160]);
        let expected = distance(&a, &b);
        assert_eq!(line_distance(&a, &b), expected);
        assert_eq!(line_distance(&b, &a), expected);
    }
}
