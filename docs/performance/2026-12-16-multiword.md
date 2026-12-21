# Multiword alignment and anchor selection

16 December 2026 · [Experiment index](README.md) · [Paired runs](data/2026-12-16-wide-pairs.csv) · [Heap](data/2026-12-16-wide-memory.csv) · [Edit placement](data/2026-12-16-wide-hunks.csv) · [Eight engines](data/2026-12-16-wide-engines.csv)

**Adopted in `d334345` against `45b066c`.** The five files where Git
minimal had shorter scripts now match its counts. Two of 20 additional
revisions also improved. All 55 inputs replayed correctly and matched
an independent shortest insertion/deletion distance. The default solver
still uses heuristics outside bounded gaps. Use `minimal_edits` for a
general shortest-script guarantee.

## What made the difference

A unique line can cross a better match through repeated text. Solving
the gaps on either side exactly cannot repair that choice. In the
image renderer, even a 16-row forward context check left eight excess
changes in a prototype. Requiring 32 consecutive equal filtered rows
starting at a unique candidate left a 158 by 175 gap that the former
single-word trace could not span.

The [index](../../src/index.rs) now defers isolated anchors and trims
common edges again inside each gap. A run of 32 is a heuristic. Large
reorders could still favor a different run. Oversized gaps retain the
existing bounded solver.

The [trace](../../src/index/trace.rs) encodes LCS length increases as
zero bits. Each addition carries from a match through the next zero,
including across the word boundary. We keep one 128-bit word for up to
1,024 rows or two words for up to 512 rows. Both orientations work.
The row buffer is capped at 16 KiB. Separate mask storage uses up to
8 KiB, and the slot map takes one byte per original right-side token in
the trimmed region. Storage is reused across gaps. Check that the ID
still matches before reusing a slot from an earlier gap.

## Results

Paired medians in microseconds. The two rows marked extra come from the
additional file selection. Counts include both insertions and deletions.

| Input | Changes before | Changes after | µs before | µs after |
|---|---:|---:|---:|---:|
| Image renderer | 1,372 | 1,362 | 538.92 | 506.61 |
| Input coordinator | 1,814 | 1,800 | 177.26 | 156.01 |
| Terminal screen | 1,646 | 1,644 | 762.36 | 680.53 |
| fast-import.c | 661 | 655 | 340.30 | 299.68 |
| setup.c | 682 | 676 | 199.66 | 203.39 |
| DiffView renderer, extra | 804 | 724 | 99.56 | 92.70 |
| Search palette, extra | 673 | 655 | 46.38 | 45.98 |

The other 48 counts held steady. Across the 55 pairs the median
before/after ratio was 0.999×. The sum of the 55 medians fell by
6.7%, driven by larger files. The largest relative slowdown was
`source-files.c` at 20.44 to 25.60 µs. Its 186 by 381 gap added 15,506
bytes of peak heap. Peak heap was unchanged on 46 inputs, lower on
one and higher on eight. The largest increase was 31,680 bytes on
`extra-run_tests.rs`.

Placement changed on 24 inputs. A range is a contiguous group of edits
between equal rows. Shared ranges have identical start and end offsets
in both files. With three lines of context, merge ranges separated by
at most six equal lines. Four files gained hunks, four lost hunks and
47 kept the same count. The extra DiffView case went from 30 to 33
hunks despite its 80 fewer changed rows. Shortest length alone does
not measure readability.

In a separate eight-engine run lipan-diff had the lowest median on
all 55 pairs. Across the 45 real file revisions the median ratio of
the fastest other engine to lipan-diff was 1.59×. The closest case
was `git-interpret-trailers.adoc` at 17.64 µs versus 19.53 µs for
imara Histogram. These results cover fresh full-text comparisons on
one machine. Retained interners, other architectures and interactive
editing are separate workloads. The [unseen corpus study](2026-12-21-unseen.md)
found four losses on 45 CPython and curl pairs.

## Experiments to remember

- **Subtraction with a shifted bit vector** required both a cross-word
  shift and borrow handling. The complemented representation needs one
  carry. Early runs on `source-files.c` went from roughly 30 to 24 µs.
  Revisit if compiler output or target hardware changes materially.
- **Counting only discarded rows** missed a lower bound. On
  `promisor-remote.c` pruning discarded 250 rows. A remaining imbalance
  of 147 forced at least 397 changes, already beyond the 256-change
  budget. Including that imbalance brought the paired median from
  85.61 to 46.91 µs. The initial prototype lost to imara Histogram on
  this input, which motivated the correction.
- **Extending the trace further** would require a new column
  representation. A byte currently holds indices 0 through 255. Before
  widening it, measure how often gaps exceed the limit and whether a
  longer exact trace can improve the selected anchors. A useful next
  trial would reduce scratch on asymmetric gaps while preserving the
  128, 129, 255 and 256 column cases.

## Reproduction

Follow the [benchmark guide](../../BENCHMARKS.md#compare-with-git) and
use `--validation` with `--git-history`. Keep the [previous protocol](2026-12-16-shared-index.md#reproduction)
for process rotation, warmup, allocator measurements and the two
worktree builds. Round zero starts with `45b066c`. The 35 earlier
inputs were unchanged. The 20 prefixed with `extra-` are ranks six
through ten per extension under the same selection rule. They informed
the final lower bound and are now part of the development corpus.

The eight-engine run used 3,520 processes and 88,000 timed calls on
Linux x86-64, CPU 11 of an Intel Core Ultra 5 338H, Rust 1.96.1 and
GCC 16.2.1. The paired run used eight alternating process pairs per
input. Each process median covers 25 calls after verification and warmup.

For the independent check, split each input at inclusive LF boundaries
(all 55 pairs were free of CR), intern strings by full equality and trim
only equal edges. Compute LCS with a rolling dynamic programming row,
using the previous diagonal plus one on equality and the maximum of
left and above otherwise. Subtract twice the common subsequence length
from the sum of input lengths. Separate seeded checks compared 10,000
pairs per trace width in both orientations against the distance oracle.
