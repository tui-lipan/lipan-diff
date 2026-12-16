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
