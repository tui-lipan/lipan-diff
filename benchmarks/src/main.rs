mod cases;

use lipan_diff::{Change, Document, compare_lines};
use similar::{ChangeTag, TextDiff};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

#[cfg(feature = "stats_alloc")]
#[global_allocator]
static ALLOC: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

fn measure(label: &str, mut work: impl FnMut() -> usize) {
    let changes = black_box(work());
    #[cfg(feature = "stats_alloc")]
    {
        let region = stats_alloc::Region::new(ALLOC);
        black_box(work());
        let delta = region.change();
        println!(
            "{label:25} {} allocations, {} reallocations, {} bytes requested",
            delta.allocations, delta.reallocations, delta.bytes_allocated
        );
    }
    let mut samples = [0u128; 25];
    for ns in &mut samples {
        let now = Instant::now();
        black_box(work());
        *ns = now.elapsed().as_nanos();
    }
    samples.sort_unstable();
    println!(
        "{label:25} {:9.2} us median  {changes:6} changes",
        samples[12] as f64 / 1000.
    );
}

// Consume both original byte strings independently so equal lines must match
// on both sides. The two engines may emit different valid alignments.
fn verify(old: &str, new: &str) {
    let (mut a, mut b) = (old, new);
    compare_lines(old, new, |kind, line| {
        if kind != Change::Insert {
            a = a.strip_prefix(line).expect("old line mismatch");
        }
        if kind != Change::Delete {
            b = b.strip_prefix(line).expect("new line mismatch");
        }
    });
    assert!(a.is_empty() && b.is_empty());

    let (mut a, mut b) = (old, new);
    for change in TextDiff::from_lines(old, new).iter_all_changes() {
        if change.tag() != ChangeTag::Insert {
            a = a.strip_prefix(change.value()).expect("old line mismatch");
        }
        if change.tag() != ChangeTag::Delete {
            b = b.strip_prefix(change.value()).expect("new line mismatch");
        }
    }
    assert!(a.is_empty() && b.is_empty());
}

fn sample(name: &str, a: &str, b: &str) {
    println!("{name}: {} -> {} bytes", a.len(), b.len());
    verify(a, b);
    measure("lipan-diff", || {
        let mut count = 0;
        compare_lines(a, b, |kind, text| {
            black_box(text);
            count += usize::from(kind != Change::Equal);
        });
        count
    });
    measure("similar", || {
        let mut count = 0;
        let diff = TextDiff::from_lines(a, b);
        for change in diff.iter_all_changes() {
            black_box(change.value());
            count += usize::from(change.tag() != ChangeTag::Equal);
        }
        count
    });
}

fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(first) = args.next() {
        let second = args.next().expect("pass both file paths");
        return sample(
            "input",
            &std::fs::read_to_string(first).unwrap(),
            &std::fs::read_to_string(second).unwrap(),
        );
    }
    let base: String = (0..20000)
        .map(|i| format!("let item_{i} = {i};\n"))
        .collect();
    let sparse = base.replace("17;\n", "19;\n");
    sample(
        "single edit",
        &base,
        &base.replace("item_10000 ", "fixed_10000 "),
    );
    let baseline: Arc<str> = Arc::from(base.as_str());
    let edit: Arc<str> = base.replace("item_10000 ", "fixed_10000 ").into();
    let mut doc = Document::new(baseline.clone(), baseline.clone());
    let mut changed = false;
    measure("lipan-diff update", || {
        changed = !changed;
        let source = if changed {
            edit.clone()
        } else {
            baseline.clone()
        };
        black_box(doc.update(source));
        black_box(doc.edits()).len()
    });
    println!("{} index bytes", doc.index_bytes());
    sample("200 separated edits", &base, &sparse);
    cases::run(sample);
    sample("all changed", &"old\n".repeat(4096), &"new\n".repeat(4096));
}

#[cfg(test)]
mod tests {
    use super::*;
    use lipan_diff::minimal_edits;
    use similar::{Algorithm, DiffTag, capture_diff_slices};

    #[test]
    fn exact_distance_matches_raw_myers() {
        let mut seed = 12u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) as usize
        };
        for iteration in 0..2048 {
            let alphabet = 1 + next() % 50;
            let limit = if iteration % 128 == 0 { 600 } else { 72 };
            let mut input = || {
                (0..next() % limit)
                    .map(|_| next() % alphabet)
                    .collect::<Vec<_>>()
            };
            let a = input();
            let b = input();
            let reference = capture_diff_slices(Algorithm::RawMyers, &a, &b);
            let expected: usize = reference
                .iter()
                .filter(|op| op.tag() != DiffTag::Equal)
                .map(|op| op.old_range().len() + op.new_range().len())
                .sum();
            let actual: usize = minimal_edits(&a, &b)
                .iter()
                .map(|e| e.old.len() + e.new.len())
                .sum();
            assert_eq!(actual, expected, "case {iteration}");
        }
    }

    #[test]
    fn newline_and_unicode_replay() {
        for old in [
            "",
            "\n",
            "\r\n",
            "\r",
            "x\r\ny\n",
            "élève\nhello\nworld",
            "\u{feff}一二三\n",
        ] {
            for new in ["x\na", "\r\n", "🚀\r", "🇳🇱\n", "\r\r\r", ""] {
                verify(old, new);
            }
        }
    }

    #[test]
    fn benchmark_inputs_replay() {
        cases::run(|_, old, new| verify(old, new));
    }
}
