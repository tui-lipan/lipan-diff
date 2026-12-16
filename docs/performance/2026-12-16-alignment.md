# Alignment decisions and unsuccessful experiments

16 December 2026 · [Experiment index](README.md) · [Baseline measurements](../../BENCHMARKS.md#paired-linux-measurements)

## Isolated replacements

**Adopted in `f8baf11`.** In a 4,096-line file, replacing 128 independent
rows costs 256 insertions and deletions. The next replacement exhausted
the two search frontiers of radius 128 and triggered sparse indexing.
The 0.1.0 median jumped from 446 to 973 µs. The optimized medians were
27 and 28 µs. The second case requested 18,480 allocator bytes instead
of 902,516. The [paired run](../../BENCHMARKS.md#full-line-comparison)
includes shifts and variable-width replacements.

The proof is a multiset bound. Remove every pair of equal tokens at the
same position from both multisets. If the remaining multisets are
disjoint, no common subsequence can contain more tokens than the ones
already matched. Those matches are in order, so the bound is attained.
The [implementation](../../src/text.rs) sorts borrowed tokens tagged by
side and checks adjacent entries. It can discard speculative positions
before calling the consumer.

**Rejected shortcut.** Equal line counts and long equal runs alone are
insufficient. Rotate long runs of repeated lines by one position. Few
rows differ by position, but the entire rotation costs just one deletion
and one insertion. Keep `shifted_runs_with_sparse_positional_mismatches_keep_the_interior`
in the [sequence tests](../../tests/sequences.rs) when changing this path.

## Finding line endings

**Adopted.** Inspect eight bytes at a time. Mask the high bits before
adding so carries cannot cross byte boundaries. This matters when an LF
sits next to a vertical tab. A separate scan checks for bare CR, letting
CRLF use the same LF scanner. Boundary tests cover all 256 arrangements
of LF and vertical tab within a word and offsets spanning two 64-byte
blocks. The mixed-ending path preserves lone CR.

**Inconclusive.** Early prototypes combined four word masks into one
32-byte mask, or special-cased a single match per 32 bytes. On the first
substitution prototype, 129 replacements took about 44 µs with each
scanner. The wider variants had six measured batches each and ran during
other builds. They did not justify extra code. Reconsider them with
dedicated CPU time, a different architecture or a corpus of very long
lines. These exploratory values are separate from the final paired run.

**Superseded.** The first proof sorted tagged hashes. Equal hashes from
opposite sides required fallback to keep collisions harmless. Sorting
borrowed tokens directly removed the hashing pass and the possibility
of a spurious fallback. For long, nearly identical tokens, measure bytes
compared during sorting before revisiting fingerprints.

## General alignment

**Adopted in `c3274cb`.** If the shorter side is a subsequence, the
length difference proves the minimum cost. Verify first and replay
greedily without storing matches. For sparse exact mode, enumerate the
full match matrix only within a linear pair budget, then fall back to
Hirschberg for dense input. This can spend more memory on the index and
predecessors. Exact mode must never discard repeated matches solely to
meet the budget. The sequence tests include deliberately colliding hashes.

## Fallback experiments

The later [shared index experiment](2026-12-16-shared-index.md) tested
pruning with a single occurrence table and retained the full fallback.

**Both variants stayed out of the library.** After the [engine comparison](2026-12-16-engines.md),
we tested two changes independently in a disposable checkout of
`e4d0226`. Use the same input pairs and CPU as that comparison. Compile
the library and a line-stream consumer with `rustc --edition 2024 -O`.
Replay both sources before timing, then count non-equal lines and pass
each borrowed slice to `black_box`. Run each of the six possible orders
of the three executables once. Each cell below is the median of six
process medians, 25 trials each, in microseconds. The [raw observations](data/2026-12-16-fallback.csv)
use nanoseconds. Compare within this table because the harness differs
from the engine comparison.

| Input | Unmodified | Radius 32 | Two sets |
|---|---:|---:|---:|
| Image renderer | 1,468.7 | 1,418.5 | 2,783.5 |
| Terminal renderer | 472.2 | 409.1 | 601.6 |
| Base64 | 35.9 | 24.8 | 23.1 |
| Provided path | 109.3 | 52.7 | 48.1 |
| DiffView renderer | 14.8 | 15.5 | 15.4 |
| 256 insertions and deletions each | 387.6 | 321.8 | 597.2 |
| Move 256 lines | 583.7 | 519.2 | 1,146.2 |
| Replace every identical row | 36.8 | 37.8 | 274.3 |

- **Radius 32.** In `midpoint`, change the lower clamp from 128 to 32.
  Run `cargo test --locked --release --test sequences large_inputs_and_unbalanced_lengths`.
  Default mode produced 145 edits on a short repeated sequence whose
  oracle distance was 99. Terminal changes also rose from 662 to 664.
  Revisit only with a way to protect small or ambiguous inputs.
- **Two sets.** In the pre-split fallback of `compare`, when both sides
  have at least 16 tokens, build a `HashSet<&str>` per side. Keep tokens
  found on the opposite side and their original indices. Run the existing
  solver on those filtered lists and project equal matches back to the
  original positions. All eight change counts matched the control. The
  small-file wins came with large losses on moves and repeated input.
  Profile index reuse before attempting a similar design.

## OpenCode

The local OpenCode experiment at `7be9fe1b` held tui-lipan `d31c0e87`,
the renderer, highlighter and app constant. Only the dependency source
changed from crates.io 0.1.0 to the optimized library. The offscreen
fixture used 4,096 lines and 128 replacements. Across 16 alternating
process pairs, unified updates fell from 10.22 to 9.10 ms and split
updates from 20.09 to 19.19 ms. Each update sample was the median of
11 revisions. All 48 separately captured frames matched on visible text
across builds. Peak RSS differed by less than 0.2%. Full frames also
include styling, layout and painting.
