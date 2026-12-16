//! Revisit scattered changes in a long-lived document. Build the change
//! history once. Each timed batch returns to the same working text.
use lipan_diff::Document;
use std::{fmt::Write, hint::black_box, sync::Arc, time::Instant};

const LINES: usize = 32768;
const BATCH: usize = 128;

fn fixture() -> Arc<str> {
    let mut text = String::new();
    for row in 0..LINES {
        writeln!(text, "let item_{row:05} = {row:05};").unwrap();
    }
    text.into()
}

fn site(count: usize, i: usize) -> usize {
    (i.wrapping_mul(2654435761usize) & (count - 1)) * (LINES / count) + 2
}

fn verify(doc: &Document, expected: &str) {
    assert_eq!(doc.current(), expected);
    let mut x = 0;
    let mut y = 0;
    for edit in doc.edits() {
        assert_eq!(edit.old.start - x, edit.new.start - y);
        for k in 0..edit.old.start - x {
            assert_eq!(doc.old_line(x + k), doc.new_line(y + k));
        }
        (x, y) = (edit.old.end, edit.new.end);
    }
    let (a, b) = doc.line_counts();
    assert_eq!(a - x, b - y);
    for k in 0..a - x {
        assert_eq!(doc.old_line(x + k), doc.new_line(y + k));
    }
    assert!(
        expected
            .split_inclusive('\n')
            .enumerate()
            .all(|(i, l)| doc.new_line(i) == Some(l))
    );
}

fn batch(
    doc: &mut Document,
    case: &str,
    count: usize,
    stride: usize,
    offset: usize,
    mut check: Option<&mut String>,
) {
    for k in 0..BATCH {
        let (row, undo) = if case == "burst" {
            // Insert from bottom to top, then undo from top to bottom.
            // Byte offsets of the next row stay valid in both directions.
            let n = count.min(BATCH / 2);
            let j = k % (2 * n);
            let slot = if j < n { n - 1 - j } else { j - n };
            let site = slot * (count / n) + (offset / n) % (count / n);
            (site * (LINES / count) + 2, j >= n)
        } else {
            let i = if case == "viewport" { k } else { k / 2 };
            (site(count, offset + i), k % 2 != 0)
        };
        let at = if case == "gap" {
            (row + 4) * stride
        } else {
            row * stride + 5
        };
        let (old, new) = match case {
            "gap" => ("", "added\n"),
            "rewrite" => ("a", "b"),
            "resize" | "save" => ("", "π"),
            "newline" | "local" | "defer" | "periodic" | "burst" | "scan" => ("", "\n"),
            "viewport" => {
                let start = row.saturating_sub(20).min(LINES - 40);
                for i in start..start + 40 {
                    black_box(doc.new_line(i).unwrap());
                }
                continue;
            }
            _ => panic!("unknown workload"),
        };
        let (old, new) = if undo { (new, old) } else { (old, new) };
        let bytes = at..at + old.len();
        black_box(doc.replace_range(bytes.clone(), new).unwrap());
        match case {
            "defer" | "burst" | "gap" => (),
            "periodic" if k % 16 != 15 => (),
            "local" => {
                let start = row.saturating_sub(20);
                for edit in doc.edits_in(start..start + 40) {
                    black_box(edit);
                }
            }
            "scan" => {
                black_box(
                    doc.edits()
                        .iter()
                        .map(|e| e.new.len() + e.old.len())
                        .sum::<usize>(),
                );
            }
            _ => {
                black_box(doc.edits());
            }
        }
        black_box(doc.new_line(row));
        if case == "save" && k % 16 == 15 {
            black_box(doc.current());
        }
        if let Some(text) = check.as_deref_mut() {
            assert_eq!(&text[bytes.clone()], old);
            text.replace_range(bytes, new);
            assert_eq!(doc.current_byte_len(), text.len());
            if k % 16 == 0 || k + 1 == BATCH {
                verify(doc, text);
            }
        }
    }
}

pub fn run(case: &str, count: usize) {
    assert!(count.is_power_of_two() && count <= LINES / 8);
    let base = fixture();
    let stride = base.len() / LINES;
    let mut text = base.to_string();
    #[cfg(feature = "stats_alloc")]
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    #[cfg(feature = "stats_alloc")]
    let retained = stats_alloc::Region::new(crate::ALLOC);
    let mut doc = Document::new(base.clone(), base);
    let begin = Instant::now();
    for i in 0..count {
        let at = site(count, i) * stride + 4;
        doc.replace_range(at..at + 4, "name").unwrap();
    }
    let setup = begin.elapsed().as_nanos();
    #[cfg(feature = "stats_alloc")]
    let live = retained.change();
    for i in 0..count {
        let at = site(count, i) * stride + 4;
        text.replace_range(at..at + 4, "name");
    }
    verify(&doc, &text);
    assert_eq!(doc.edits().len(), count);
    batch(&mut doc, case, count, stride, 0, Some(&mut text));
    batch(&mut doc, case, count, stride, 0, None);
    #[cfg(feature = "stats_alloc")]
    {
        let region = stats_alloc::Region::new(crate::ALLOC);
        batch(&mut doc, case, count, stride, 0, None);
        let d = region.change();
        println!(
            "heap,{},{},{},{}",
            live.bytes_allocated - live.bytes_deallocated,
            d.allocations,
            d.reallocations,
            d.bytes_allocated
        );
    }
    let mut samples = [0; 25];
    for (i, ns) in samples.iter_mut().enumerate() {
        let now = Instant::now();
        batch(&mut doc, case, count, stride, i * (BATCH / 2), None);
        *ns = now.elapsed().as_nanos();
    }
    samples.sort_unstable();
    let index = doc.index_bytes();
    verify(&doc, &text);
    println!(
        "{case},{count},{setup},{:.2},{index},{}",
        samples[12] as f64 / BATCH as f64,
        doc.index_bytes()
    );
}
