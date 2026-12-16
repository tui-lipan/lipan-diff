# A shared index for pruning and sparse matching

16 December 2026 · [Experiment index](README.md) · [Paired runs](data/2026-12-16-index-pairs.csv) · [Heap measurements](data/2026-12-16-index-memory.csv) · [Eight engines](data/2026-12-16-index-engines.csv)

**Adopted in `1b32565`.** Compared with `b09daa0`, all 25 source and
documentation pairs improved in each of eight paired rounds. The median
of their individual speedups was **3.49×**. The largest was 10.95×.
The other ten inputs are generated, with several sharing a fixture.
Counting all 35 equally gives 2.91×. These are warm full-text comparisons
on one Linux machine. They do not predict frame rate or incremental edits.

The [multiword follow-up](2026-12-16-multiword.md) revisits anchor
selection and the five files with longer scripts.

## What changed

The [text solver](../../src/align.rs) first tries the existing cheap
proofs, including whether the shorter side is a subsequence. A short
bidirectional search handles a few edits far apart. Its radius grows as
one quarter of the square root of the shorter length, clamped to the
range from eight to the existing search budget. This bounds the number
of diagonal steps before indexing.

The [index](../../src/index.rs) stores a token's first right-hand
position in a four-byte slot. Each lookup checks full content. The same
pass identifies tokens absent from the other side, unique pairs and
repeated matches. The solver maps surviving rows back to their original
positions before invoking the caller. A failed probe sequence can restart
the general solver because no provisional edits have been emitted.

- Unique matches reduce to a longest increasing subsequence. A verified
  rotation of distinct rows has two runs in reverse order. A common
  subsequence can use only one run, so keeping the longer is optimal.
- When the filtered sides fit 128 and 1,024 tokens in either order, each
  row of an exact LCS computation fits in a single 128-bit word. Keeping
  all rows costs at most 16 KiB for the trace, in addition to the index,
  masks and output positions. Backtracking recovers the actual matches.
- For larger repeated inputs the number of discarded tokens is a lower
  bound on the edit count. Only when that alone exceeds both frontiers
  combined do we pin unique anchors before solving the gaps. Other cases
  can still reach the existing bounded fallback during refinement.

## Paired results

Times are medians in microseconds. Peak columns show additional live
heap in KiB. See the linked CSVs for all cases and individual rounds.

| Input | Before | After | Speedup | Peak before | Peak after |
|---|---:|---:|---:|---:|---:|
| Image renderer | 1457.24 | 545.57 | 2.67× | 701.1 | 454.4 |
| Terminal renderer | 467.00 | 124.37 | 3.75× | 251.7 | 118.0 |
| Base64 | 35.58 | 6.38 | 5.58× | 10.0 | 11.8 |
| Provided path | 109.03 | 9.96 | 10.95× | 37.7 | 20.9 |
| DiffView renderer | 14.75 | 13.56 | 1.09× | 1.8 | 1.8 |
| Terminal replay | 237.20 | 29.91 | 7.93× | 127.4 | 64.4 |
| Move 256 rows | 585.05 | 104.47 | 5.60× | 616.1 | 180.5 |
| 256 insertions and 256 deletions | 392.76 | 173.58 | 2.26× | 524.0 | 212.4 |
| Insert validation in 512 handlers | 67.16 | 66.47 | 1.01× | 256.0 | 256.0 |
| Variable widths | 27.64 | 27.71 | 1.00× | 20.4 | 20.4 |

Peak heap decreased in 21 cases, stayed flat in eight and increased in
six. The largest increase was 9,547 bytes on `git-send-email.adoc`.
Several small comparisons previously needed just the two frontiers after
splitting the lines. A new index can cost more there. Even on faster
cases, allocation counts can rise as we refine gaps independently.

All 35 pairs replayed both inputs. Changed-line counts were the same on
34 pairs. On `replay.rs` the first index prototype kept three unique
anchors eligible for selection among many repeats and still reported the
old 1,457 changes. After pruning, just 76 and 198 rows remained between
the common edges. The bit-parallel solver recovered 28 more equal pairs
and matched Git minimal at 1,401 changes.

## Eight engines

We reran the [original protocol](2026-12-16-engines.md#protocol) with
the same Rust and C adapters. lipan-diff had the lowest median on the
original 15 inputs and all 20 added pairs. On the 25 real pairs the
median ratio of the fastest peer's time to ours was 1.56×. Treat
`fast-import.c` as a tie. Its 353.2 µs and Git minimal's 355.0 µs differ
by just 0.5%. Interleaving and separate runs can change close rankings.

Git minimal found the same changed-line count on 30 inputs. It found
shorter scripts on `input_coordinator.rs` (14 fewer changes), the image
renderer (10), `fast-import.c` (6), `setup.c` (6) and `screen.rs` (2).
Matching the count does not establish identical hunk placement. Use
`minimal_edits` when shortest length is required.

## Experiments to remember

- **Two independent sets** had [regressed earlier](2026-12-16-alignment.md#fallback-experiments).
  Sharing positions and occurrence information avoids building those
  sets and then hashing the same lines again to select anchors.
- **Indexing before the subsequence check** took roughly 190 µs on the
  validation fixture in exploratory runs, up from about 67 µs. Keep the
  linear check first unless a future caller already owns an index.
- **Sampling just three eight-byte words** missed changing digits in
  generated rows. The moved block fell back to the full solver at roughly
  580 µs. Sampling both 16-byte ends and a middle word improved coverage.
  Long common prefixes can still collide. Stop after 32 probes and fall
  back safely. Test both successful collisions and overflow before
  changing the sampling scheme.
- **Caching the fingerprint per slot** doubled the slot size. Early timings
  overlapped with position-only slots. Revisit only with a corpus where
  long string comparisons dominate. Full equality remains mandatory.
- **Forcing anchors on every large original gap** loses matches on short
  dense remainders. The regression test puts one unique marker against
  127 repeat matches in both orientations. Try a multiword trace only
  with a strict space budget and an independent shortest-length oracle.

## Reproduction

Use the [extended comparison command](../../BENCHMARKS.md#compare-with-git).
The added files were selected after the first index prototype, before
measuring it against those files. For each of C, shell and AsciiDoc in
Git v2.55.0 to v2.56.1, and Rust in tui-lipan v0.55.0 to `d31c0e87`,
take the five largest modified text files by lines added plus deleted
with both counts positive. Use `git diff --numstat --diff-filter=M --no-renames`
and break ties by path. The runner freezes the paths and commit IDs.
The replay case informed the exact solver, so this is a development
corpus. Reserve fresh revisions for future validation.

Linux x86-64, Intel Core Ultra 5 338H, CPU 11, Rust 1.96.1, GCC 16.2.1,
Git 2.56.1, imara-diff 0.2.0 and similar 3.3.0. The eight-engine data
place all eight process medians for an engine in one row, ordered by
round. Each process checked replay, warmed once and timed 25 calls.
The 2,240 processes measured 56,000 comparisons. Git's counts were also
checked against its CLI. Each call includes parsing and visiting lines.
imara interns the inputs afresh. Disk access and startup are excluded.

For the separate paired run, build the benchmark package in release
mode in two worktrees at `b09daa0` and `1b32565`. Use the extended
runner's `inputs` helper to extract the same files. Run both binaries
with `--engine lipan-diff OLD NEW` eight times per file, alternating
which goes first. Round zero starts with the baseline. Take the median
of each build's eight process medians, then divide before by after.

Measure allocations separately using the benchmark's `stats_alloc`
feature. Requested bytes follow the counting allocator's accounting.
For the peak column use an isolated binary with `peak_alloc` 0.3.0 as
the global allocator. Load the inputs, warm once, save `current_usage()`,
call `reset_peak_usage()`, then run one comparison with the same counting
callback. Subtract the saved usage from `peak_usage()` and check current
usage returned to baseline. This allocator counts both buffers during
reallocation. The figures exclude stack, resident pages and input storage.
