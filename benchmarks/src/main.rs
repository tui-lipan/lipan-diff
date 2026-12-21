mod cases;
mod editing;
mod engines;
mod fragmented;
mod replay;
mod soak;

use engines::{ENGINES, verify, visit};
use lipan_diff::{Change, Document};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

#[cfg(feature = "stats_alloc")]
#[global_allocator]
static ALLOC: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

fn measure(label: &str, batch: usize, mut work: impl FnMut() -> usize) -> usize {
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
        for _ in 0..batch {
            black_box(work());
        }
        *ns = now.elapsed().as_nanos();
    }
    samples.sort_unstable();
    println!(
        "{label:25} {:9.2} us median  {changes:6} changes",
        samples[12] as f64 / (1000. * batch as f64)
    );
    changes
}

fn sample(name: &str, a: &str, b: &str, engines: &[&str]) {
    println!("{name}: {} -> {} bytes", a.len(), b.len());
    // Match xdiff.c and amortize coarse clocks for sub-microsecond calls.
    let batch = if a.len() + b.len() < 4096 { 32 } else { 1 };
    for &engine in engines {
        let expected = verify(engine, a, b);
        let measured = measure(engine, batch, || {
            let mut count = 0;
            visit(engine, a, b, |kind, text| {
                black_box(text);
                count += usize::from(kind != Change::Equal);
            });
            count
        });
        assert_eq!(measured, expected);
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let files = |a: &str, b: &str, engines: &[&str]| {
        sample(
            "input",
            &std::fs::read_to_string(a).unwrap(),
            &std::fs::read_to_string(b).unwrap(),
            engines,
        )
    };
    match args.as_slice() {
        [flag, path, mode] if flag == "--replay" => return replay::run(path, mode, false),
        [flag, path, mode] if flag == "--transactions" => return replay::run(path, mode, true),
        [flag, case, count] if flag == "--soak" => return soak::run(case, count.parse().unwrap()),
        [flag, case, count] if flag == "--fragmented" => {
            return fragmented::run(case, count.parse().unwrap());
        }
        [flag, case, engine] if flag == "--editing" => return editing::run(case, engine),
        [cmd, dir] if cmd == "--export" => {
            let path = std::path::Path::new(dir);
            std::fs::create_dir(path).unwrap();
            return cases::run(|name, a, b| {
                std::fs::write(path.join(format!("{name}.old")), a).unwrap();
                std::fs::write(path.join(format!("{name}.new")), b).unwrap();
            });
        }
        [a, b] => return files(a, b, &ENGINES),
        [flag, engine, a, b] if flag == "--engine" => return files(a, b, &[engine]),
        [] => (),
        _ => panic!(
            "expected [--engine NAME] OLD NEW, --editing CASE ENGINE, --fragmented CASE COUNT, --soak CASE COUNT, --replay TRACE MODE, --transactions TRACE MODE, --export NEW_DIR, or no arguments"
        ),
    }
    cases::run(|name, a, b| sample(name, a, b, &ENGINES));
    let base = cases::base();
    let baseline: Arc<str> = Arc::from(base.as_str());
    let edit: Arc<str> = base.replace("item_10000 ", "fixed_10000 ").into();
    let mut doc = Document::new(baseline.clone(), baseline.clone());
    let mut changed = false;
    measure("lipan-diff update", 1, || {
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
                for engine in ENGINES {
                    verify(engine, old, new);
                }
            }
        }
    }

    #[test]
    fn benchmark_inputs_replay() {
        cases::run(|_, old, new| {
            for engine in ENGINES {
                verify(engine, old, new);
            }
        });
    }
}
