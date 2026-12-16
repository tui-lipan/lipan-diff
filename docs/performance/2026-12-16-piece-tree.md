# Editing with thousands of scattered changes

16 December 2026 · [Experiment index](README.md) · [Timings](data/2026-12-16-tree-times.csv) · [Memory](data/2026-12-16-tree-heap.csv) · [Short sessions](data/2026-12-16-tree-short.csv)

**Adopted in `245ec1f` and `1ca1e53`.** Compared with `b6d454c`, resizing
a row among 4,096 outstanding changes took 280 ns instead of 8,194 ns.
The same operation with a full string read every 16 steps took 7,281 ns
instead of 13,731 ns. How the caller consumes the result matters.

The [relative index follow-up](2026-12-16-relative-edits.md) addresses
the remaining line shifts and compares five ways to read the result.

## Results

Median nanoseconds per step on 32,768 generated rows. Each cell gives
the earlier implementation followed by the new one. The final column
divides the unrounded medians for the largest history.

| Workload | 8 changes | 128 | 1,024 | 4,096 | Speedup at 4,096 |
|---|---:|---:|---:|---:|---:|
| Rewrite one byte | 239 → 74 | 537 → 113 | 2,317 → 228 | 8,126 → 250 | 32.53× |
| Insert or remove π | 234 → 70 | 539 → 107 | 2,328 → 250 | 8,194 → 280 | 29.25× |
| Insert or remove LF | 406 → 304 | 840 → 653 | 2,904 → 1,176 | 9,505 → 1,888 | 5.03× |
| Resize with periodic string reads | 1,356 → 1,189 | 1,934 → 1,498 | 4,277 → 2,519 | 13,731 → 7,281 | 1.89× |
| Read 40 visible rows | 624 → 335 | 1,061 → 529 | 1,445 → 994 | 1,728 → 1,478 | 1.17× |

At 4,096 changes, the six process medians for rewrites ranged from
7,938 to 8,174 ns before and 248 to 278 ns after. For periodic string
reads the ranges were 13,558–14,005 and 6,651–7,543 ns. A preliminary
run repeatedly visiting 32 locations understated tree traversal cost.
The recorded batches move across up to 1,600 edit sites.

| Changes | Build history, µs | Index bytes after resizing | Live heap after setup, bytes |
|---:|---:|---:|---:|
| 8 | 12.04 → 12.89 | 263,816 → 263,560 | 264,584 → 264,328 |
| 128 | 126.50 → 126.78 | 288,776 → 281,352 | 300,104 → 292,680 |
| 1,024 | 2,368.36 → 1,153.39 | 475,144 → 408,264 | 565,320 → 498,440 |
| 4,096 | 28,255.72 → 6,438.51 | 1,114,120 → 793,864 | 1,474,632 → 1,154,376 |

Building eight changes was about 7% slower by median, with overlapping
ranges of 9.7–17.3 and 11.4–18.1 µs. At 128 it was effectively tied.
At 4,096, setup was 4.39× faster and live memory fell 21.7%.
Both versions allocated nothing during a warmed batch of rewrites,
resizes or viewport reads. Newline edits still requested 15,424 bytes
in 384 allocations and 256 reallocations per 128 steps. Eight complete
string reads requested 6,291,456 bytes.

The [earlier five sessions](2026-12-16-editing.md) also improved on the
range path. In ns per step, typing went from 144 to 61, rename and undo
from 240 to 213, inserting rows from 185 to 165, extending an insertion
from 177 to 157 and distant edits from 352 to 314. Aggregate changed
line counts matched. Those sessions count every changed line per step.

## Decisions and limits

- The [piece tree](../../src/document/pieces/tree.rs) stores subtree byte
  and row counts. Edits update ancestors and rebalance local siblings.
  Undoing a whole-line insertion rejoins contiguous slices from the same
  snapshot, including across leaves. The root can shrink back to one leaf.
- In an exploratory fixed-site sweep of 10, 14, 16, 22, 30 and 46 entries
  per node, resizing took roughly 301–320 ns with the tree alone. We kept
  30 for its smaller index on this history (793,864 bytes versus 855,176
  at 10 and 806,024 at 46). Revisit the choice with a different distribution
  of edits or architecture. The timing differences were inconclusive.
- The tree alone took about 561 ns per rewrite in the wider traversal.
  [Owned rows](../../src/document/pieces.rs) now validate and apply an
  interior byte edit in one descent. For a single isolated replacement
  that still differs, the [aligner](../../src/align.rs) would trim both
  unchanged sides and emit the same edit. Reuse it. Undo, adjacent changes
  and line splits still take the general path.
- The [document](../../src/document.rs) exposes a contiguous slice of
  edits. Changing the number of rows or edits can still move or renumber
  later entries. A relative edit index would need to account for the cost
  of materializing this slice. Checking whether all changes cancel can
  still visit every piece. A short slice can retain a large snapshot.
- These are generated editing workloads. The save case measures assembly
  of a contiguous string and excludes disk I/O. The viewport case reads
  rows without rendering. Neither predicts full application frame times.

## Reproduction

Use Rust 1.96.1, the locked release profile and the
[long session commands](../../BENCHMARKS.md#long-editing-sessions).
This run used one Linux x86-64 CPU (11 on Intel Core Ultra 5 338H).
Make a separate worktree at `b6d454c` and copy the same
`benchmarks/src/main.rs` and [fragmented.rs](../../benchmarks/src/fragmented.rs)
from `01e989e` into it. For each workload and count run six pairs of fresh processes,
starting with the old binary on odd pairs and the new binary on even
pairs. Use the median of each version's six process medians. Pool all
30 setup times per version and history size. Run one separate instrumented
process per version and case for heap measurements.

Each process builds a shared 786,432-byte baseline before timing the
initial replacements. Setup substitutes `name` for `item` at evenly
spaced rows in a deterministic permutation. After validation and warmup,
each of 25 timed batches runs 128 steps. Each edit and inverse count
separately. Read the edits slice and one affected row after each change.
The save case also calls `current()` every 16 steps. The viewport case
only reads rows. Live heap includes document creation and excludes the
prebuilt inputs. Index bytes exclude text. Warm allocation counts repeat
the first batch of locations.

The harness verifies the entire text, every working row and unchanged
ranges between edits outside the timer. The [editing tests](../../tests/editing.rs)
exercise partial undo, shifted replacements, split UTF-8 scalars, CRLF,
clones and large deletions. The tree test grows 8,192 entries and checks
occupancy, height, totals and lookups through deletion and root collapse.
An additional local differential run compared 30,000 seeded operations
with `b6d454c`. Both versions agreed on validity, refresh intervals and
every edit range, with periodic full text and line checks.
