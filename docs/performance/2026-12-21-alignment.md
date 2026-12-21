# Faster line comparisons on both development corpora

21 December 2026 · [Experiment index](README.md) · [Paired timings](data/2026-12-21-alignment-pairs.csv) · [Eight engines](data/2026-12-21-alignment-engines.csv) · [Peak heap](data/2026-12-21-alignment-memory.csv)

**Adopted against `d511f95`.** lipan-diff had the lowest median time on
all 100 pairs, including the [four earlier losses](2026-12-21-unseen.md).
The median speedup over the fastest alternative per file was **2.07×**.
In a separate paired comparison with the original build, all 100 medians
fell. The median speedup over that build was **1.17×**. Peak heap rose
on 52 pairs.

These are fresh full-text comparisons on one Linux x86-64 machine.
Both corpora informed tuning. Ten cases are synthetic, some share
templates and ten of the curl pairs change only one line. Expect
different results for other files, machines or incremental updates.

See the [six-platform follow-up](2026-12-21-native.md) for native runner results.

## Timing and script lengths

Each ratio divides the comparison time by the new lipan-diff time
on the same pair. The table gives medians of those ratios.

| Inputs | Pairs | Previous build | Fastest alternative per pair |
|---|---:|---:|---:|
| Git, tui-lipan and generated fixtures | 55 | 1.16× | 2.07× |
| CPython and curl | 45 | 1.19× | 2.08× |
| Combined | 100 | 1.17× | 2.07× |

The middle half of the speedups over the previous build spanned
1.13× to 1.21×. Summing one median per input gave 12.63 ms before
and 7.16 ms after. The smallest improvements were the single edit in
20,000 lines (43.870 to 43.165 µs) and 512 substitutions (23.160 to
22.755 µs). Both margins are under 2% and could reverse on another run.

Here are the four earlier losses, the two other files with shorter
scripts and the closest competitor. All times are in microseconds.
The first two timing columns come from alternating builds. The next
two come from rotating eight engines. Counts include insertions and
deletions.

| File | Before | After | lipan-diff in rotation | Fastest peer | Peer µs | Changes before → after |
|---|---:|---:|---:|---|---:|---:|
| `unicodedata_db.h` | 1565.020 | 273.480 | 273.405 | imara Histogram | 406.255 | 2988 → 2470 |
| `configure` | 4181.265 | 1169.210 | 1169.410 | Git patience | 2077.725 | 4760 → 4684 |
| `msi.props` | 5.835 | 4.715 | 4.710 | imara Histogram | 5.440 | 38 → 38 |
| `peg_api.c` | 0.970 | 0.660 | 0.665 | imara Histogram | 0.940 | 16 → 16 |
| `dictobject.c` | 398.950 | 293.275 | 292.405 | Git patience | 522.335 | 4137 → 4131 |
| `setopt.c` | 159.715 | 152.510 | 150.210 | imara Histogram | 219.765 | 3814 → 3724 |
| `_opcode.c.h` | 9.480 | 8.650 | 8.695 | imara Histogram | 9.920 | 635 → 635 |

Every process checked that its edit stream consumed both inputs exactly
before timing. All 100 new counts matched the independent shortest
insertion/deletion distance. The default solver can still make heuristic
choices beyond these examples. Use `minimal_edits` when shortest length
is a requirement. Hunk placement may change even if the length stays
the same.

## What changed

- **Indexing.** Both large generated files exhausted the 32-probe limit.
  Many distinct rows matched at the sampled byte positions. The
  [index](../../src/index.rs) now mixes all bytes and still compares
  content before accepting a match. Once a row matches, the next old
  row can reuse the next new row's ID after an equality check. This
  also works for repeated lines because each occurrence has the same ID.
- **Small edits.** The [initial search](../../src/align.rs) starts
  with a minimum radius of four instead of eight. Frontiers up to
  radius eight fit on the stack. The full search budget is unchanged.
  A short wave on filtered IDs can still beat a large exact trace,
  as on `git-interpret-trailers.adoc`.
- **Reordered blocks.** A run of 32 equal rows can cross a much longer
  match. Skip an anchor when the displacement exceeds the length
  difference plus a quarter of the shorter filtered side. This heuristic
  let the solver consider the competing matches together on `setopt.c`.
- **Dense edits.** The [bitset trace](../../src/index/trace.rs) uses
  up to 32 words of 64 bits each. One mask per distinct short-side ID
  keeps repeated lines cheap. Each gap resets its used slots. The largest
  eligible gap is 2,048 by 2,048. Oversized gaps retain the bounded
  fallback.
- **Scanning.** When collecting lines, the [splitter](../../src/text.rs)
  packs four eight-byte masks before visiting boundaries. The streaming
  path keeps the cheaper one-word loop. Speculative substitutions check
  for lone CR only after ruling out adjacent mismatches. Disjoint length
  buckets or a strictly increasing stream of changed tokens prove there
  is no overlap without sorting. Ambiguous cases still compare full text.

### Memory and rejected alternatives

Peak heap fell on 12 inputs and stayed level on 36. The largest savings
were on `configure` (5,045,032 to 3,110,775 bytes) and
`unicodedata_db.h` (1,050,264 to 594,099). The largest increase was
on `setopt.c` (287,982 to 668,923) where the solver traces a wider
gap to recover 45 more equal lines. The single edit remained at zero
heap allocations. Line vector reservations and wider slots can raise
peak heap even for short comparisons.

Widening the trace indiscriminately regressed comparisons with few
remaining changes. Raising the anchor run to 48 also expanded several
unrelated gaps. Filtering on displacement kept shorter runs useful.
Packing masks on every path slowed the single-edit case. A byte-array
comparison followed by bit packing produced expensive scalar code on
this compiler. Revisit that approach with different compiler output.
To reduce peak heap, try storing periodic trace rows and recomputing
the intermediate rows during backtracking.

## Reproduction

Linux x86-64, AMD Ryzen 7 9700X, performance governor, CPU 11,
Rust 1.96.1, GCC 16.2.1, Python 3.14.10 and Git 2.56.1. Use a free
CPU on your machine. Follow the [build commands](../../BENCHMARKS.md#compare-with-git)
through the Cargo build. Fetch Git v2.55.0 in the same checkout and
use the [CPython and curl fetch commands](2026-12-21-unseen.md#reproduction).
Set `FRAMEWORK` to a tui-lipan checkout with the revisions listed in
the [runner](../../benchmarks/compare.py). Run from the repository root.

```bash
git -C "$work/git" fetch --depth 1 origin tag v2.55.0
bin=benchmarks/target/release/diff-comparison
taskset -c 11 python3 -B benchmarks/compare.py "$bin" "$work/xdiff" \
  --unseen "$work/cpython" "$work/curl" > "$work/unseen.csv"
taskset -c 11 python3 -B benchmarks/compare.py "$bin" "$work/xdiff" \
  "$FRAMEWORK" --git-history "$work/git" --validation > "$work/original.csv"
mkdir "$work/control"
git archive d511f95 | tar -x -C "$work/control"
cargo build --manifest-path "$work/control/benchmarks/Cargo.toml" --release --locked
```

The [eight-engine protocol](2026-12-16-engines.md#protocol) rotates
each implementation through all eight positions. It includes parsing,
diffing and visiting every output line. Each of the 6,400 processes
verifies replay, warms up once and takes the median of 25 timed calls.
The CSV groups rows by case and engine, with `us_0` through `us_7`
in round order. Take the median across those eight columns.

For the paired run, export the two corpora and alternate the baseline
and current binaries. The following also checks the independent
[distance calculation](../../benchmarks/summarize-unseen.py) used for
the published results.

```bash
PYTHONPATH=benchmarks taskset -c 11 python3 -B - "$work" "$FRAMEWORK" "$bin" <<'PY'
from pathlib import Path
import runpy, subprocess, sys
from compare import extract, inputs
from unseen import pairs

work, framework, current = map(Path, sys.argv[1:])
control = work / "control" / current
distance = runpy.run_path("benchmarks/summarize-unseen.py")["distance"]
inputs(work / "old", current, framework, work / "git", True)
(work / "new").mkdir()
for name, repo, revisions in pairs(work / "cpython", work / "curl"):
    extract(work / "new", repo, name, revisions)
for old in sorted(work.glob("*/*.old")):
    new = old.with_suffix(".new")
    minimum = distance(old.read_bytes(), new.read_bytes())
    for i in range(8):
        for exe in ((control, current) if i % 2 == 0 else (current, control)):
            cmd = [exe, "--engine", "lipan-diff", old, new]
            row = subprocess.check_output(cmd, text=True).splitlines()[-1]
            print(old.stem, i, exe, row, minimum)
PY
```

The paired run adds 1,600 processes. All 8,000 timed processes together
cover 200,000 calls. Measure peak heap in separate builds using
[the isolated peak_alloc procedure](2026-12-16-shared-index.md#reproduction).
The peak excludes loaded inputs, stack space and process startup.
