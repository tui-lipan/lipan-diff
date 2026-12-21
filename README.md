<h1 align="center">lipan-diff</h1>

<p align="center">
  Show what changed between two files and keep the diff up to date as you type.
</p>

<p align="center">
  <a href="https://crates.io/crates/lipan-diff">crates.io</a>
  ·
  <a href="https://docs.rs/lipan-diff/latest/lipan_diff/">API reference</a>
  ·
  <a href="https://github.com/tui-lipan/lipan-diff/blob/main/README.md#performance">Performance</a>
  ·
  <a href="https://github.com/tui-lipan/lipan-diff/actions/workflows/ci.yml">CI</a>
  ·
  <a href="https://github.com/tui-lipan/lipan-diff/blob/main/README.md#license">MIT or Apache-2.0</a>
</p>

A code review needs a patch. An editor needs to know which rows to repaint after a
keystroke. A word processor might just need the letters that changed. lipan-diff
handles all three in safe Rust, with no dependencies by default.

![In app.conf the second line changes from port = 3000 to port = 8080.](https://raw.githubusercontent.com/tui-lipan/lipan-diff/7e896022c3fb51f1b279b3fa302cf4c88fd1b8c6/docs/figures/example.svg)

## Create unified patches

Run `cargo add lipan-diff` with Rust 1.96 or later. Give `Unified` the old and new
text, then print it or write it straight to a file.

```rust
use lipan_diff::Unified;

let before = "host = localhost\nport = 3000\n";
let after  = "host = localhost\nport = 8080\n";
let patch = Unified::new(before, after).labels("a/app.conf", "b/app.conf").unwrap();
print!("{patch}");
```

```diff
--- a/app.conf
+++ b/app.conf
@@ -1,2 +1,2 @@
 host = localhost
-port = 3000
+port = 8080
```

Use `.context(1)` to show one unchanged line on either side. Patches split at LF,
preserve CR bytes and mark missing final newlines. Labels appear verbatim, so
choose trusted paths if someone will apply the patch.

## Performance

**Comparing two files.** In the [six-platform run](https://github.com/tui-lipan/lipan-diff/actions/runs/50879778525)
at `ec16be5`, lipan-diff had the lowest median time on **100 of 100 pairs**
on each Linux, macOS and Windows runner, covering x64 and Arm64.
The median speedup over the fastest of seven alternatives per file and
runner was **1.76×**. All scripts replayed correctly. These files helped
tune the library, and close results can vary with runner load. See the
[measurements and limitations](https://github.com/tui-lipan/lipan-diff/blob/main/docs/performance/2026-12-21-native.md).

The [earlier study](https://github.com/tui-lipan/lipan-diff/blob/main/docs/performance/2026-12-16-multiword.md#results)
at revision `d334345` measured 45 real file revisions on a different CPU.
Here are four results from that run, in median microseconds per comparison.

| File | lipan-diff | imara Histogram | imara Myers | Git Myers | similar |
|---|---:|---:|---:|---:|---:|
| Git `git-interpret-trailers.adoc` | **17.64** | 19.53 | 22.50 | 30.43 | 66.02 |
| tui-lipan terminal renderer | **115.89** | 189.03 | 190.20 | 236.94 | 1,279.66 |
| Git `fast-import.c` | **298.09** | 444.24 | 403.28 | 373.74 | 1,504.70 |
| tui-lipan image renderer | **509.52** | 948.75 | 808.69 | 931.06 | 3,389.77 |

![The terminal renderer comparison took 116 microseconds with lipan-diff and 189 to 1,280 microseconds with the four other engines shown.](https://raw.githubusercontent.com/tui-lipan/lipan-diff/7e896022c3fb51f1b279b3fa302cf4c88fd1b8c6/docs/figures/performance.svg)

In both studies each engine started from text in memory and visited every
output line. Git ran through its xdiff library. File I/O, process startup
and rendering were excluded.

**Editing a file.** A recorded Svelte transaction changed whitespace in 50 places.
Grouping the changes let the editor realign the affected rows once. The figures
include a simulated 40-row viewport read.

| Host | 50 separate calls | One batch | Speedup |
|---|---:|---:|---:|
| Linux x64 | 274.52 µs | 10.57 µs | **26.0×** |
| macOS ARM64 | 253.44 µs | 8.75 µs | **29.0×** |
| Windows x64 | 339.55 µs | 15.60 µs | **21.8×** |

Across the timed portions of three recordings on Linux, batching saved **26%**
for Svelte, **8%** for Rust and less than 1% for JSON. Widely spaced edits can
be faster as individual calls. See the [batch study](https://github.com/tui-lipan/lipan-diff/blob/main/docs/performance/2026-12-16-batch.md)
and [benchmark commands](https://github.com/tui-lipan/lipan-diff/blob/main/BENCHMARKS.md) for the inputs, trade-offs and raw results.

## Choose an API

| What you have | What to use | What you get |
|---|---|---|
| Two files | `compare_lines` | Borrowed lines marked equal, deleted or inserted |
| Two slices of tokens | `edits` or `minimal_edits` | Ranges in **token indices** |
| Two versions of a line | `inline` or `inline_tokens` | Ranges in **UTF-8 bytes** |
| A saved file and a working copy | `Document` | Changes in **line indices** |
| A patch to print or save | `Unified` | Unified diff text |

All ranges start at zero and exclude the end. Use `minimal_edits` when you need
the shortest sequence of insertions and deletions. It can take quadratic time.
The default algorithm limits work on difficult inputs and can return a longer
sequence.

## Compare lines

```rust
use lipan_diff::{Change, compare_lines, edits, lines};

let before = "red\ngreen\nblue\n";
let after = "red\nyellow\nblue\n";
compare_lines(before, after, |change, line| {
    if change == Change::Insert {
        assert_eq!(line, "yellow\n");
    }
});

let changes = edits(&lines(before), &lines(after));
assert_eq!(changes[0].old, 1..2);
assert_eq!(changes[0].new, 1..2);
```

Both `lines` and `compare_lines` preserve LF, CRLF and bare CR endings. If
you already have tokens, `compare` streams changes over slices. Within a
replacement, deletions come first.

## Maintain a working copy

Keep the saved text as a baseline. Each call to `update` returns the old rows to
remove from your display and the new rows to put in their place. `edits()` always
compares the working copy with the saved baseline.

```rust
use lipan_diff::Document;
use std::sync::Arc;

let saved: Arc<str> = "red\ngreen\nblue\n".into();
let mut doc = Document::new(saved.clone(), saved);
let dirty = doc.update("red\nyellow\nblue\n");
assert!(dirty.new.contains(&1));
assert_eq!(doc.new_line(1), Some("yellow\n"));
assert_eq!(doc.edits()[0].old, 1..2);
```

### Apply edits as you type

When you know the edited byte range, `replace_range` updates the working
copy without joining the entire file. Use `edits_in` to read just the
changes in view. Both methods are available from version 0.1.1.

```rust
use lipan_diff::Document;

let text = "red\ngreen\nblue\n";
let mut doc = Document::new(text, text);
let dirty = doc.replace_range(4..9, "café").unwrap();
assert!(dirty.new.contains(&1));
assert_eq!(doc.edits_in(0..3).next().unwrap().new, 1..2);

let end = doc.current_byte_len();
doc.replace_range(end..end, "violet\n").unwrap();
```

Pass byte offsets to `replace_range` and line numbers to `edits_in`. The latter
returns whole changes touching the visible rows. Include the position after
the last row to catch deletions at the end of the file.

For multiple cursors, pass disjoint ranges in **descending byte order**. All
offsets refer to the same working copy before the call.

```rust
use lipan_diff::Document;

let text = "red\ngreen\nblue\n";
let mut doc = Document::new(text, text);
let dirty = doc.replace_ranges(&[(10..14, "sky"), (0..3, "rose")]).unwrap();
assert_eq!(doc.current(), "rose\ngreen\nsky\n");
assert_eq!(dirty.new, 0..3);
```

The whole batch is checked before writing. Overlaps, reversed or out-of-order
ranges, out-of-bounds offsets and split UTF-8 characters leave the document
unchanged. Touching ranges are valid. Inserts at the same offset appear in
reverse order, just as they would with successive `replace_range` calls.

## Highlight changes within lines

Choose how much to highlight. A scalar comparison marks just the changed
digit. Passing a syntax highlighter's token ranges marks the whole number.

```rust
use lipan_diff::{Granularity, inline, inline_tokens};

let before = "let π = 3.14;";
let after = "let π = 3.15;";
let digit = inline(before, after, Granularity::Scalars);
assert_eq!(&after[digit[0].new.clone()], "5");

let number = std::iter::once(9..13);
let spans = inline_tokens(before, after, number.clone(), number).unwrap();
assert_eq!(&after[spans[0].new.clone()], "3.15");
```

`Granularity::Code` groups identifiers and separates punctuation. `Words`
splits runs at whitespace boundaries. Enable the optional `graphemes` feature
to keep emoji sequences and other user-perceived characters together.

## Documentation

- [Editing and alignment](https://github.com/tui-lipan/lipan-diff/blob/main/docs/working-copies.md) covers storage, redraws and repeated lines.
- [The experiment index](https://github.com/tui-lipan/lipan-diff/blob/main/docs/performance/README.md) records accepted and rejected optimizations.
- [Contributing](https://github.com/tui-lipan/lipan-diff/blob/main/CONTRIBUTING.md) explains the test suite and editing fuzzers.

## License

Use lipan-diff under either the [MIT license](https://github.com/tui-lipan/lipan-diff/blob/main/LICENSE-MIT)
or the [Apache License 2.0](https://github.com/tui-lipan/lipan-diff/blob/main/LICENSE-APACHE).
