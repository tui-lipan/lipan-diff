# Recorded editing sessions and memory retention

16 December 2026 · [Experiment index](README.md) · [Transaction latency](data/2026-12-16-replay.csv) · [Heap checkpoints](data/2026-12-16-soak.csv)

**Adopted in `37a7cc7`.** The previous build is `98c688a`. A tiny
surviving slice could retain a large paste and its line index. An
individual row could also keep its peak string capacity after deletion.
Both cases grew with the number of pastes, even if the visible text
barely changed. Dropping the document freed the allocations in both
builds.

The [native follow-up](2026-12-16-native.md) repeated the replay and
memory checks on Apple silicon and Windows x64.

## Sustained memory use

Live allocator bytes at the last checkpoint. The prebuilt input, oracle
and reporting storage are excluded. The initial text is 786,432 bytes.

| Workload | Final text bytes | Before | After |
|---|---:|---:|---:|
| Keep five bytes from each of 250 pastes | 787,682 | 98,596,554 | 292,554 |
| Grow and shrink 250 distinct rows | 786,432 | 65,841,496 | 305,496 |
| 500,000 edit and undo pairs | 786,432 | 1,527,056 | 1,527,056 |

The [soak test](../../benchmarks/src/soak.rs) uses a 256 KiB payload.
The paste case retains one line from each insertion. The single-row
case replaces an identifier and inserts and removes the entire payload
inside it. The cycle case starts with 4,096 scattered replacements.
It rotates through LF, Unicode, temporary rows and CRLF, periodically
reading the full slice and text. Its ten checkpoints ranged from
1,527,056 to 1,658,128 bytes in both builds. The largest end-of-round
sample was 2,444,560 bytes. No tracked bytes remained after drop.
These figures describe live allocations at sample points and exclude
transient peaks inside an operation, allocator overhead and process RSS.

[Local pieces](../../src/document/pieces.rs) now copy surviving text
and rebase its offsets when the source is at least 64 KiB and at most
one eighth remains in that slice. The same size rule lets a shrunken
owned row release its spare capacity. The thresholds leave ordinary
typing room to grow. Copying can add work on a large deletion. Shared
baselines and clones keep their original data. Pure insertions keep
slices joinable so repeated temporary edits can undo cleanly. The
policy is local to affected pieces. It cannot bound storage retained by
all other slices, snapshots or application undo histories.

## Recorded sessions

The [sequential editing traces](https://github.com/josephg/editing-traces/tree/762fa6c51605c88a05ebe5c4b9d4540caca30b97/sequential_traces)
include Joseph Gentle's Rust and Svelte VS Code recordings and Vadim
Dalecky's JSON CRDT Patch specification session from JSON Joy. The
[trace notes](https://github.com/josephg/editing-traces/blob/762fa6c51605c88a05ebe5c4b9d4540caca30b97/sequential_traces/README.md)
describe the authors, format and CC BY 4.0 terms. The converter changes
code point offsets to UTF-8 byte ranges and drops timestamps. This
repository contains only measurements and replay code.

The verification pass checked all 78,645 patches across 73,955
transactions. Each step compared the working text and all lines to
a flat string, applied the dirty interval to the previous rows, checked
every unchanged range and compared the streamed and contiguous edits.
Each trace ended at its supplied final text. Read policies below are
simulated. The traces record edits, without application reads or renders.

Median of six process percentiles, in microseconds per transaction.
A local read queries edits in a 40-row window and fetches one working
line. A full read requests both the entire text and the edit slice.

| Trace | Local p50 | Local p95 | Local p99 before → after | Local p99.9 | Full p99 | Largest local sample |
|---|---:|---:|---:|---:|---:|---:|
| Rust | 0.65 | 6.29 | 12.41 → 12.35 | 35.60 | 16.82 | 209.28 |
| Svelte | 0.94 | 8.08 | 9.54 → 9.59 | 35.01 | 12.15 | 276.27 |
| JSON CRDT Patch | 3.49 | 19.76 | 26.70 → 26.67 | 29.03 | 28.57 | 81.19 |

The small movements went in both directions. These runs give no clear
evidence of a speed change on typical edits. They do show the cost
of the read policy. In the Rust trace, for example, the new median rose
from 0.65 µs locally to 4.29 µs with a full read after each transaction.
The three local runs ended with 165, 56 and 27 edits respectively.
For thousands of outstanding edits also see the
[relative index study](2026-12-16-relative-edits.md).

## Protocol

Follow the [benchmark commands](../../BENCHMARKS.md#recorded-edits-and-retained-memory).
Copy the benchmark main, replay and soak modules into a separate worktree
at the control revision. Build both with the locked release profile.
Use `stats_alloc` only for the memory run. The timing runs used Rust
1.96.1 on Linux x86-64, Intel Core Ultra 5 338H. Processes were pinned
to CPU 10. Concurrent fuzz jobs were pinned to CPUs 0 and 1. Treat the
maximum as a single-machine observation. Other workloads may take longer.

For each trace and policy, run six fresh process pairs with the control
first on odd pairs. The [harness](../../benchmarks/src/replay.rs) times
every transaction individually with `Instant`, including all patches
and the selected read. It uses nearest-rank percentiles. File parsing,
baseline creation, sorting, final verification and disk I/O are outside
the timed region. The maximum's transaction number in the CSV is
zero-based in the original recording.

- `verify` checks each patch and resets the baseline one quarter through
  the recording. It is untimed.
- `empty` starts with the supplied initial text and plays the entire
  session with local reads. These traces start empty, so this mode
  exercises a single insertion.
- `local`, `periodic` and `full` use the first quarter of transactions
  to build a fixed reference snapshot. They time the remaining edits.
  Periodic reads add the full text and slice every 256 transactions.
  Full reads fetch both every transaction. No mode writes a file.

## Further checks

The [fuzz targets](../../CONTRIBUTING.md#fuzz-editing-sessions) exercise
mixed Unicode sessions and a separate history with 384 changes. The
first target uses a separate CR, LF and CRLF parser. The indexed target
compares local reads with an eager reader and a flat text oracle.
The fixed library passed 1,000,000 mixed inputs (seed 8122, maximum
513 bytes) and 100,000 indexed inputs (seed 1104, maximum 128 bytes)
on Linux with LLVM coverage, debug assertions and overflow checks.
These are libFuzzer execution counts. Mutations may repeat inputs.
Large retention cases have explicit regressions in the test suite,
since short fuzz inputs do not reach the allocation threshold.

A useful follow-up would capture actual viewport and save requests,
then measure the distribution of pauses during large deletions, index
promotion and application undo. Keep trace contents outside the repository.
