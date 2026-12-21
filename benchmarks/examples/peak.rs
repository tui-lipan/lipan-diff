//! Measure one warm call in its own process, outside the timed comparison.
use lipan_diff::{Change, compare_lines};
use peak_alloc::PeakAlloc;
use std::{env, fs, hint::black_box};

#[global_allocator]
static ALLOC: PeakAlloc = PeakAlloc;

fn main() {
    let mut args = env::args_os().skip(1);
    let old = fs::read_to_string(args.next().expect("old file")).unwrap();
    let new = fs::read_to_string(args.next().expect("new file")).unwrap();
    let run = || {
        let mut changes = 0usize;
        compare_lines(&old, &new, |kind, line| {
            black_box(line);
            changes += usize::from(kind != Change::Equal);
        });
        black_box(changes)
    };
    let expected = run();
    let base = ALLOC.current_usage();
    ALLOC.reset_peak_usage();
    let actual = run();
    let peak = ALLOC.peak_usage().checked_sub(base).unwrap();
    assert_eq!(base, ALLOC.current_usage());
    assert_eq!(actual, expected);
    println!("{peak} {actual}");
}
