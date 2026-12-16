# Relative edit positions and viewport reads

16 December 2026 · [Experiment index](README.md) · [Timings](data/2026-12-16-relative-times.csv) · [Allocations](data/2026-12-16-relative-heap.csv) · [Short sessions](data/2026-12-16-relative-short.csv)

**Adopted in `c721b67` and `f521363`.** The control is the previous
[piece tree](2026-12-16-piece-tree.md) at `01e989e`. With 4,096 outstanding
changes, splitting or joining a row and querying a 40-row viewport fell
from 1.95 to 0.59 µs. A caller that sums the lengths of all edits after
every step still spends 4.80 µs. Use
[`edits_in`](../../README.md#maintain-a-working-copy) for visible rows.

The [hardening follow-up](2026-12-16-hardening.md) replays recorded
edits, measures tail latency and checks long-lived memory use.

## Results

Median nanoseconds per step, before → after, by outstanding change count.
The first seven rows change line counts. Every step reads a working row.
The last column divides the unrounded medians.

| Work per step | 8 | 128 | 1,024 | 4,096 | Speedup at 4,096 |
|---|---:|---:|---:|---:|---:|
| No slice read | 311 → 87 | 678 → 175 | 1,184 → 379 | 1,900 → 435 | 4.36× |
| Query 40 working rows | 316 → 103 | 688 → 198 | 1,208 → 492 | 1,946 → 587 | 3.32× |
| Burst and undo | 305 → 90 | 695 → 187 | 1,160 → 364 | 1,970 → 412 | 4.78× |
| Read every 16 steps | 308 → 86 | 678 → 170 | 1,193 → 489 | 1,886 → 846 | 2.23× |
| Insert between changes | 325 → 330 | 634 → 647 | 1,246 → 967 | 2,729 → 1,021 | 2.67× |
| Get slice every step | 308 → 88 | 675 → 170 | 1,197 → 495 | 1,884 → 1,194 | 1.58× |
| Sum all edits | 315 → 91 | 767 → 262 | 2,031 → 1,338 | 5,502 → 4,805 | 1.15× |
| Rewrite a byte | 75 → 75 | 116 → 111 | 231 → 219 | 262 → 248 | 1.06× |
| Resize with π | 71 → 73 | 113 → 113 | 251 → 246 | 284 → 278 | 1.02× |

At 4,096 changes the six process medians for viewport queries ran from
1,939 to 1,960 ns before and 581 to 603 ns after. For the burst they
ranged from 1,964 to 2,001 and 407 to 419 ns. The results combine three
changes to the engine. Relative positions help when the slice is rarely
read. Owned rows can split and rejoin without creating new snapshots.
An isolated one-row replacement can often keep its alignment. These last
two optimizations also benefit the flat representation.

There were small regressions. Inserting a separate change between
existing ones took 5–13 ns longer at 8 and 128 changes. Resizing at
eight changes added about 2 ns. Building the history was within 3% by
median at each size. The earlier [short range sessions](2026-12-16-editing.md)
gave the same changed-line totals. Typing fell from 60.2 to 54.3 ns,
rename and undo from 218.8 to 165.3 ns. Inserting lines, extending an
insertion and distant replacements each changed by less than 2%.

## Design and costs

The [index](../../src/document/changes.rs) stores each original range
and the number of inserted lines. Unchanged gaps have identical lengths
on both sides. Adding the total preceding insertions minus deletions to
the original start therefore gives the working start. A Fenwick tree
over groups of 32 replacements tracks the number of edits and net line
change. A local replacement updates one group and logarithmically many
totals. The viewport iterator finds its first group and streams forward.

A line shift with at least 256 later edits can promote a flat vector when
the caller skipped a full read. Small histories stay flat. The first
full read of an indexed history constructs a shared slice. Repeated
reads without intervening changes reuse it. A full read between successive
writes can switch back to updating the vector in place. Promotion, block
splits and merges, full materialization and changing the contiguous
slice can still involve linear work. Large alignment windows and checking
a possible return to the baseline also remain expensive.

| Index bytes at 4,096 changes | Previous | New before final read | New after final read |
|---|---:|---:|---:|
| Deferred or viewport | 793,864 | 779,120 | 910,192 |
| Full read every 16 steps | 793,864 | 910,192 | 910,192 |
| Full read every step | 793,864 | 806,664 | 806,664 |
| Insert between existing changes | 1,042,184 | 908,144 | 1,039,216 |

These are capacities reported by `index_bytes()`, excluding text. At
4,096 changes a full cached slice takes another 131,072 bytes. Dormant
storage is released after 64 index writes without a full read. Both builds
held 1,154,376 live allocator bytes immediately after creating the history,
excluding the input. The six split and join workloads excluding the
separate insertion case requested zero allocator bytes on warmed sites
in the new build. The control requested 15,424 bytes in 384 allocations
and 256 reallocations per 128 steps. Separate insertions still requested
8,704 bytes in both builds. A first visit can grow the owned row's
string and line index.

## Trials

- Rebuilding the index on every periodic full read lost to the control
  in an early trial. Keep the index for occasional reads. Allocating a
  fresh slice each time then requested 1 MiB per 128 steps with a read
  every 16 steps. Reusing the buffer removed those warm requests.
- Looking up every visible result by rank repeated searches. Seeking once
  and streaming consecutive edits reduced the exploratory viewport case
  from about 952 to 563 ns at 4,096 changes.
- Blocks of 16 had more directory overhead and no convincing speed
  advantage in a short sweep. Revisit block size and promotion thresholds
  with larger captured histories. The present figures cover generated
  sessions on one CPU. They exclude UI rendering, first promotion latency
  and the distribution of pauses within a batch.

## Reproduction

Follow the [long session commands](../../BENCHMARKS.md#long-editing-sessions)
and the [piece tree protocol](2026-12-16-piece-tree.md#reproduction).
This run used Rust 1.96.1, Linux x86-64, CPU 11 on an Intel Core Ultra 5
338H. Build the locked benchmark in two worktrees. Copy the same
[harness](../../benchmarks/src/fragmented.rs) into the control at
`01e989e`. For the control only, replace the `edits_in` loop in `local`
with the equivalent search on the old slice.

```rust
let slice = doc.edits();
let first = slice.partition_point(|e| {
    e.new.end < start || (e.new.end == start && !e.new.is_empty())
});
for edit in slice[first..].iter().take_while(|e| e.new.start < start + 40) {
    black_box(edit.clone());
}
```

Run six alternating pairs of fresh processes, starting with the control
on odd pairs. Take each version's median of the six process medians.
Each process measures 25 batches of 128 steps on 32,768 generated rows.
Instrument one separate warmed batch per workload for allocation counts.
Run the five earlier `--editing` cases with the `range` engine in the same
pair order.

- `defer`, `local`, `periodic`, `newline` and `scan` alternate inserting
  and removing an LF inside a previously changed row. Read no edits,
  query a viewport, request the full slice every 16 steps, request it
  every step or sum every edit's old and new lengths, respectively.
- `burst` splits up to 64 rows from bottom to top and rejoins in reverse.
  `gap` inserts a complete line between changes and removes it. Neither
  requests a slice during timing. `rewrite` and `resize` retain the
  previous single-row workloads.

The harness verifies full text, working lines and replay outside the
timer. The [tests](../../tests/editing.rs) compare eager and deferred
histories, boundary deletions, Unicode, CRLF, clones, snapshots and undo.
Internal tests cover concurrent slice readers, cache release and 3,000
index mutations. Two additional local runs replayed the same 30,000
seeded operations against the previous build with eager and intermittent
full reads. Both matched validity, dirty intervals and every edit range.
