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

`cargo test --locked` from `benchmarks/` compares exact-mode edit distances
against similar's RawMyers algorithm. It also checks reconstruction across
mixed line endings, Unicode and empty inputs.

## Paired Linux measurements

On 16 December 2026 we compared 0.1.0, the optimized implementation and
similar 3.3.0 on CPU 11 of an Intel Core Ultra 5 338H with Rust 1.96.1.
Both lipan-diff builds used the same benchmark source. For each workload
we alternated build order across ten pairs of processes and took the
median of the ten process medians. Ratios divide the two lipan-diff
medians. The similar column uses the optimized build's comparison run.

To rerun the baseline, check out tag `v0.1.0` in a separate worktree,
copy the current `benchmarks/src/` into it, and use the commands above
in both worktrees. Run the uninstrumented executables on the same core.
The benchmark verifies replay outside the timed region.

### Full line comparison

| Input | 0.1.0, µs | Optimized, µs | Speedup | similar, µs | Requested bytes, before → after |
|---|---:|---:|---:|---:|---:|
| One edit in 20,000 lines | 257.76 | 78.80 | 3.27× | 522.13 | 0 → 0 |
| 200 edits in 20,000 lines | 1,821.01 | 103.84 | 17.54× | 3,173.79 | 1,058,544 → 21,888 |
| 128 replacements | 446.06 | 26.75 | 16.67× | 524.80 | 135,216 → 12,288 |
| 129 replacements | 972.94 | 27.89 | 34.88× | 523.45 | 902,516 → 18,480 |
| 512 replacements | 949.88 | 41.14 | 23.09× | 577.85 | 896,964 → 49,152 |
| Variable-width replacements | 955.97 | 27.97 | 34.18× | 533.20 | 902,436 → 20,880 |
| 256 inserts and 256 deletes | 947.60 | 394.93 | 2.40× | 1,082.72 | 901,060 → 512,452 |
| Move first 256 lines to end | 927.08 | 505.23 | 1.83× | 827.04 | 901,228 → 643,580 |
| Insert validation in 512 handlers | 501.25 | 75.50 | 6.64× | 989.89 | 417,724 → 196,800 |
| Replace all 4,096 identical rows | 91.93 | 35.77 | 2.57× | 275.77 | 131,072 → 131,296 |

The first two files start with 457,780 bytes of Rust-like text. The next
six use [the 4,096-line fixture](benchmarks/src/cases.rs), 135,168 bytes
per original file. The 128 and 129 cases straddle the bidirectional
frontier budget for this size. Isolated replacements with disjoint old
and new token sets now bypass the frontier and sparse index. Equal row
counts alone cannot establish that property. The shifted and moved cases
exercise the fallback. The last two cases use repeated code and fully
disjoint files. The latter requested slightly more memory.

All three implementations produced the same number of changed lines on
these generated inputs. For the incremental test, `Document::update`
alternated a single identifier change halfway through 20,000 lines. It
measured 18.69 µs before and 17.54 µs after with no allocator calls after warmup.
It excludes constructing the snapshots and visiting unchanged output.

### Real framework revisions

The same harness accepts two source files. For the first two rows, compare
`src/backend/ratatui_backend/renderers/<name>.rs` at `472d73eb` with
`src/render/renderers/<name>.rs` at `ffeeea16` in tui-lipan. For the
remaining rows compare the named paths at `03420e73` and `d31c0e87`.

| Input | 0.1.0, µs | Optimized, µs | Speedup | similar, µs | Requested bytes, before → after |
|---|---:|---:|---:|---:|---:|
| `image` | 1,990.11 | 1,460.12 | 1.36× | 3,322.28 | 761,660 → 722,380 |
| `terminal` | 662.39 | 477.97 | 1.39× | 1,234.23 | 264,988 → 266,380 |
| `src/dnd/base64.rs` | 37.83 | 35.02 | 1.08× | 66.34 | 10,288 → 10,480 |
| `src/widgets/file_tree/provided_path.rs` | 139.19 | 107.77 | 1.29× | 356.44 | 56,036 → 42,756 |
| `src/widgets/diff_view/render.rs` | 45.35 | 14.84 | 3.05× | 64.36 | 1,808 → 2,000 |

The two lipan-diff builds emitted the same change counts for each file.
Different alignments affect comparisons with similar. For image the counts
were 1,372 vs 1,362, and for terminal they were 662 vs 666. Neither speed
nor alignment quality on these inputs predicts all workloads.

## Framework compatibility

From the repository root, run `scripts/check-diff-view /path/to/tui-lipan`.
The supplied checkout must contain commit `03420e73`. The script runs the
seven original DiffView alignment tests against both implementations in a
temporary package. Framework source remains outside the published crate.
