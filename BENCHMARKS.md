# Measuring diffs

Run the separate comparison package on an idle machine with a release build.

```sh
cd benchmarks
cargo run --release --locked
cargo run --release --locked --features stats_alloc
cargo run --release --locked -- /path/to/old /path/to/new
```

Each operation gets one warmup and 25 timed samples. Timings are medians,
excluding source loading. Both line comparisons tokenize each input, compute
a diff and visit every token. They can choose different valid alignments.
The instrumented build also counts allocations and reallocations for one
warm call. Requested bytes are cumulative allocator requests. They do not
measure peak resident memory. Use the uninstrumented binary for timings.

`cargo test --locked` from this directory compares exact-mode edit distances
against similar's RawMyers algorithm. It also checks reconstruction across
mixed line endings, Unicode and empty inputs.

## Sample run

Linux x86-64 on an Intel Core Ultra 5 338H with Rust 1.96.1, CPU affinity 3.
The full comparisons use `compare_lines` and `similar 3.3.0`'s
`TextDiff::from_lines` followed by `iter_all_changes`.

| Input | lipan-diff | similar | Rust bytes requested, lipan-diff / similar |
|---|---:|---:|---:|
| One edited line among 20,000 | 211 µs | 408 µs | 0 / 1,098,688 |
| 200 edits among 20,000 lines | 1,348 µs | 1,778 µs | 1,058,544 / 6,747,514 |
| 4,096 repetitions of one line replaced by another | 77 µs | 200 µs | 131,072 / 1,173,952 |

The first two cases use a generated 457,780-byte Rust-like file. The last
uses two 16,384-byte files. All full comparisons reported the same number
of inserted and deleted lines for these inputs.

A separate `Document::update` case alternates between the baseline and a
one-byte-longer working snapshot with a changed identifier halfway through
the 20,000-line file. Updates took 15.2 µs and zero allocator calls after
warmup. The index occupied 320,144 bytes on this target. Timing includes
comparing snapshot bytes, updating line offsets and recomputing affected
alignments. It excludes preparing input snapshots, building the initial
index and visiting unchanged output. These results are workload-specific.

## Framework compatibility

From the repository root, run `scripts/check-diff-view /path/to/tui-lipan`.
The supplied checkout must contain commit `03420e73`. The script runs the
seven original DiffView alignment tests against both implementations in a
temporary package. Framework source remains outside the published crate.
