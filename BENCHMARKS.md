# Measuring diffs

See the [experiment index](docs/performance/README.md) for prior decisions,
rejected approaches and open questions.

## Which numbers apply to your application?

| Workload | What the clock includes | Results |
|---|---|---|
| Compare two files | Start from text in memory and visit every output line | [Eight engines](#full-file-comparisons) |
| Edit a working copy | Apply an edit and read changes relative to a saved file | [Snapshot and range updates](docs/performance/2026-12-16-editing.md) |
| Scroll a large diff | Query a window after thousands of scattered edits | [Viewport reads](docs/performance/2026-12-16-relative-edits.md) |
| Apply a transaction | Update the text and query a simulated viewport | [Single edits and batches](docs/performance/2026-12-16-batch.md) |
| Shrink a large paste | Track the bytes held by a live document over repeated edits | [Retention tests](docs/performance/2026-12-16-hardening.md) |

## Full-file comparisons

The [100-pair study](docs/performance/2026-12-21-alignment.md) combines
both corpora below. lipan-diff had the lowest median on every pair and
a median speedup of **2.07×** over the fastest alternative per file.
A separate paired run measured **1.17×** over `d511f95`. Peak heap
grew on 52 inputs. See the [reproduction commands](docs/performance/2026-12-21-alignment.md#reproduction)
for timings, replay and memory checks.

### Native comparison workflow

The [six-runner study](docs/performance/2026-12-21-native.md) records
all 600 comparisons at `ec16be5` and the earlier losses that informed tuning.

Run [Compare diff engines](.github/workflows/performance.yml) from Actions.
It also runs on pushes to `bench/**` that touch the workflow, benchmarks,
library source or root Cargo files. Linux, macOS and Windows each run the
same 100 pairs on x64 and Arm64. Compare engines **within** a runner.
Investigate close results on an idle machine before making a speed claim.

To run one host locally, use Python 3.10+, Git, Rust 1.96.1 and a native C
compiler (`cc` or a Visual Studio Developer Command Prompt with `cl`).
Choose a new directory for the results.

```sh
python3 -B benchmarks/performance.py /tmp/lipan-results
```

The script fetches pinned Git, tui-lipan, CPython and curl commits into a
temporary directory. It compiles Git 2.56.1's six xdiff comparison sources
with a [small host header](benchmarks/compat/git-compat-util.h) and the system
allocator. It checks Git's edit counts against the [CLI-verified study](docs/performance/data/2026-12-21-alignment-engines.csv).
Each engine replays both files. An independent LCS calculation checks that
lipan-diff still reaches the minimum on this corpus. Timing losses are
reported in the job summary and never fail a run.

Each runner publishes three files.

* `timings.csv` contains 6,400 process medians, rotating all eight engines
  through every position. Each median covers 25 samples. To reduce timer
  noise, inputs under 4,096 combined bytes use 32 calls per sample in all
  engines. Times are per call in microseconds.
* `cases.csv` gives the median per pair for lipan-diff and its fastest
  competitor, their ratio, edit counts and lipan-diff's peak heap in bytes.
  A separate instrumented process measures one warm call above its starting
  live allocations and checks that usage returns to baseline. This excludes
  the inputs and stack. `peak_alloc` counts both buffers during reallocation.
* `host.txt` records the OS, processor information when available, runner
  image version, commit and Rust toolchain.

### Original development corpus

Across 45 revisions of real files, the median speedup over the fastest
alternative on each file was **1.59×**. Ten generated pairs are reported
separately because they emphasize patterns such as isolated substitutions.
The following table compares each engine with lipan-diff on the same pair.
A ratio of 2× means that engine took twice as long.

| Engine and algorithm | 45 real revisions | 10 generated pairs |
|---|---:|---:|
| lipan-diff `d334345` | 1.00× | 1.00× |
| imara-diff 0.2.0 Histogram | 1.69× | 36.67× |
| imara-diff 0.2.0 Myers | 1.94× | 8.36× |
| Git 2.56.1 Myers | 2.41× | 7.93× |
| Git 2.56.1 minimal | 2.41× | 7.88× |
| Git 2.56.1 histogram | 2.57× | 48.86× |
| Git 2.56.1 patience | 2.41× | 8.44× |
| similar 3.3.0 | 6.23× | 15.57× |

For each input, take the median of the eight process medians in the
[raw measurements](docs/performance/data/2026-12-16-wide-engines.csv).
Divide each engine's time by lipan-diff's time on that input, then take
the median of those ratios across the column. For the 1.59× figure, use
the lowest competing time on each input before taking that median.

This Linux x86-64 run used an Intel Core Ultra 5 338H and Rust 1.96.1.
It includes rebuilding imara's token index for each pair and calling
Git's xdiff library directly. Startup, file loading and terminal rendering
are outside the timing. The corpus helped tune the algorithm. The
[study](docs/performance/2026-12-16-multiword.md) also checks edit lengths,
hunk placement and peak memory. See [Compare with Git](#compare-with-git)
to repeat all 55 comparisons.

### Unseen revisions

On [45 pinned CPython and curl pairs](docs/performance/2026-12-21-unseen.md),
lipan-diff won 41 comparisons and lost four. Its median speedup over
the fastest alternative per file was 1.69×. Two generated files
accounted for 60% of its summed time. All scripts replayed correctly.
Use the [reproduction commands](docs/performance/2026-12-21-unseen.md#reproduction)
to run just this corpus or audit the checked-in CSV.

## Run the Rust benchmarks

Run the separate comparison package on an idle machine with a release build.

```sh
cd benchmarks
cargo run --release --locked
cargo run --release --locked --features stats_alloc
cargo run --release --locked -- /path/to/old /path/to/new
```

Each operation gets one warmup and 25 timed samples. Timings are medians,
excluding source loading. The full line comparisons start from source
text, compute a diff and visit every token. They cover lipan-diff, similar
and both Histogram and Myers in imara-diff. They can choose different
valid alignments.
The instrumented build also counts allocations and reallocations for one
warm call. Requested bytes are cumulative allocator requests. They do not
measure peak resident memory. Use the uninstrumented binary for timings.

`cargo test --locked` from `benchmarks/` compares exact-mode edit distances
against similar's RawMyers algorithm. It also checks reconstruction across
mixed line endings, Unicode and empty inputs.

## Editing sessions

The [incremental study](docs/performance/2026-12-16-editing.md) compares
complete shared snapshots, byte edits, byte edits followed by a full
string read, fresh line comparisons and retained imara Myers. From the
repository root run

```bash
cargo build --manifest-path benchmarks/Cargo.toml --release --locked
bin=benchmarks/target/release/diff-comparison
for session in undo typing lines distant stream; do
  for engine in snapshot range joined fresh imara; do
    taskset -c 11 "$bin" --editing "$session" "$engine"
  done
done
"$bin" --editing undo init
"$bin" --editing undo imara-init
```

Choose an available CPU. The output columns are case, engine, steps,
median nanoseconds per step and aggregate changed lines. Initialization
reports indexed rows instead. Rebuild with `--features stats_alloc` for
heap counts. See the [protocol](docs/performance/2026-12-16-editing.md#reproduction)
for process rotation and measurement boundaries. For the control, use
a worktree at `d9711d9`, copy `benchmarks/src/main.rs` and
`benchmarks/src/editing.rs` from `b6d454c` into it and replace the
unavailable `range` and `joined` match arm with
`unreachable!()`. Only run `snapshot` and `init` on that build.

## Long editing sessions

The [piece tree study](docs/performance/2026-12-16-piece-tree.md)
measures the cost of revisiting scattered changes. The
[relative index study](docs/performance/2026-12-16-relative-edits.md)
compares deferred, local and complete reads after line-count changes. Build the release
binary as above. Pick an available CPU in place of 11.

```bash
for count in 8 128 1024 4096; do
  for case in rewrite resize newline save viewport defer local burst periodic gap scan; do
    taskset -c 11 "$bin" --fragmented "$case" "$count"
  done
done
```

The columns are workload, outstanding changes, nanoseconds to apply the
initial changes, median nanoseconds per step and index bytes before
and after reading the final full slice.
With `--features stats_alloc`, the additional heap row gives live bytes
after setup, allocations, reallocations and bytes requested during one
warm 128-step batch. Use separate builds for timing and allocation counts.
See the [protocol](docs/performance/2026-12-16-relative-edits.md#reproduction)
for the baseline and validation.

## Recorded edits and retained memory

The [hardening study](docs/performance/2026-12-16-hardening.md) uses
three public sequential traces. The downloaded data stays outside this
repository. Use Python 3 and a fresh scratch directory.

```bash
scratch=$(mktemp -d)
git clone --filter=blob:none --no-checkout https://github.com/josephg/editing-traces.git "$scratch/traces"
git -C "$scratch/traces" checkout 762fa6c51605c88a05ebe5c4b9d4540caca30b97 -- sequential_traces
cargo build --manifest-path benchmarks/Cargo.toml --release --locked
bin=benchmarks/target/release/diff-comparison
for name in rustcode sveltecomponent json-crdt-patch; do
  python3 scripts/prepare-trace.py "$scratch/traces/sequential_traces/$name.json.gz" "$scratch/$name.ldt"
  for mode in verify empty local periodic full; do
    "$bin" --replay "$scratch/$name.ldt" "$mode"
  done
done
```

The converter translates Unicode positions into UTF-8 byte ranges and
checks the expected final text. The verification pass checks intermediate
states. Timing rows report read mode, transactions, patches, p50, p95,
p99, p99.9, maximum (all times in ns), zero-based slowest transaction
in the original trace, final index bytes and edit count. Read modes
and timing boundaries are in the [protocol](docs/performance/2026-12-16-hardening.md#protocol).

Prefix a read mode or `verify` with `batch-` to pass one transaction to
`Document::replace_ranges`. This requires descending, disjoint ranges
within every transaction. The batch verifier checks each transaction
against the same string oracle. Compare with the sequential verifier
above, which checks each individual patch.

```bash
for mode in batch-verify local batch-local; do
  "$bin" --replay "$scratch/sveltecomponent.ldt" "$mode"
done
for mode in local batch-local; do
  "$bin" --transactions "$scratch/sveltecomponent.ldt" "$mode" > "$scratch/$mode.csv"
done
```

`--transactions` uses the same timing loop and writes one row per timed
transaction after verification. The columns give the original zero-based
transaction number, patch count and elapsed nanoseconds. A build with
`stats_alloc` adds allocations, reallocations and requested bytes.
Use the uninstrumented build for latency. The simulated viewport follows
the start of the final refresh interval, which can differ between modes.

For allocator measurements run a separate build.

```bash
cargo build --manifest-path benchmarks/Cargo.toml --release --locked --features stats_alloc
bin=benchmarks/target/release/diff-comparison
"$bin" --soak cycle 500000
"$bin" --soak paste 250
"$bin" --soak line 250
```

Each checkpoint reports the case, completed rounds, working text length,
index capacity, live bytes and the largest end-of-round live byte count
over the run. Without `stats_alloc` the last two fields are zero.

## Compare with Git

The [eight-engine study](docs/performance/2026-12-16-engines.md) uses
[Git 2.56.1](https://github.com/git/git/tree/03b41523c576f26ad34085378717a0c1b287470f)
in a separate C executable. No Git code is linked into the Rust project.
The optional Linux run needs Python 3.10+, Git 2.56.1, a C compiler,
GNU make and zlib development headers. Build the two executables from
the lipan-diff repository root.

```bash
work=$(mktemp -d)
git clone --depth 1 --branch v2.56.1 https://github.com/git/git.git "$work/git"
make -C "$work/git" -j4 CFLAGS=-O3 NO_GETTEXT=YesPlease NO_CURL=YesPlease \
  NO_OPENSSL=YesPlease NO_RUST=YesPlease libgit.a
cc -Wall -Wextra -Werror -O3 -I"$work/git" benchmarks/xdiff.c \
  "$work/git/libgit.a" -lz -lpthread -o "$work/xdiff"
cargo build --manifest-path benchmarks/Cargo.toml --release --locked
```

For the [unseen corpus](docs/performance/2026-12-21-unseen.md#reproduction)
continue with the CPython and curl commands there. For the original
comparison, set FRAMEWORK to a tui-lipan checkout with the four
revisions in [real framework revisions](#real-framework-revisions).

```bash
export FRAMEWORK=../tui-lipan
taskset -c 11 python3 benchmarks/compare.py \
  benchmarks/target/release/diff-comparison "$work/xdiff" "$FRAMEWORK" \
  > "$work/engines.csv"
```

Choose an available CPU on your host. The runner exports the generated
fixtures and reads the real revisions via `git show` in a temporary
directory. It checks Git change counts with `git diff --no-index` and
writes one CSV row per process. Group by case and engine and take the
median of the eight `median_us` values. Keep the CSV if useful, then
remove the disposable build directory. Use the same compiler and machine
for both sides of any new comparison.

For the [shared index study](docs/performance/2026-12-16-shared-index.md)
also fetch the older Git tag and keep the build directory until the
extended run finishes. The framework checkout needs v0.55.0 in addition
to the original revisions.

```bash
git -C "$work/git" fetch --depth 1 origin tag v2.55.0
taskset -c 11 python3 benchmarks/compare.py \
  benchmarks/target/release/diff-comparison "$work/xdiff" "$FRAMEWORK" \
  --git-history "$work/git" > "$work/extended.csv"
```

This adds five files each of C, shell, AsciiDoc and Rust. The
[study](docs/performance/2026-12-16-shared-index.md#reproduction)
records the selection method, paired baseline and peak heap procedure.

For the [multiword study](docs/performance/2026-12-16-multiword.md)
add `--validation` alongside `--git-history "$work/git"` in the same
command. This keeps the original 35 inputs and adds 20 files from
the same revisions. The CSV contains 3,520 process medians.

## Paired Linux measurements

On 16 December 2026 we compared 0.1.0, the optimized implementation and
similar 3.3.0 on CPU 11 of an Intel Core Ultra 5 338H with Rust 1.96.1.
Both lipan-diff builds used the same benchmark source. For each workload
we alternated build order across ten pairs of processes and took the
median of the ten process medians. Ratios divide the two lipan-diff
medians. The similar column uses the optimized build's comparison run.

To reproduce this historical pair, use separate worktrees at `e4d0226`
and `v0.1.0`. Copy `benchmarks/src/` from `e4d0226` into the release
worktree. Run the Rust-only commands in each worktree. Run the uninstrumented executables on the same core.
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
