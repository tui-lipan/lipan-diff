# lipan-diff

Compare text and ordered token sequences in safe Rust. The default library
has no external dependencies. It requires Rust 1.96 or later.

```toml
[dependencies]
lipan-diff = "0.1"
```

## Compare lines

```rust
use lipan_diff::{Change, compare, edits, lines};

let old = lines("alpha\nold\nend");
let new = lines("alpha\nnew\nend");
let changes = edits(&old, &new);
assert_eq!(changes[0].old, 1..2);
assert_eq!(changes[0].new, 1..2);

let mut output = String::new();
compare(&old, &new, |kind, token| {
    if kind != Change::Delete {
        output.push_str(token);
    }
});
assert_eq!(output, "alpha\nnew\nend");
```

`lines` recognizes LF, CRLF and CR and preserves the original terminators.
`words` groups adjacent Unicode whitespace and non-whitespace characters.
`compare` streams the borrowed tokens in order. Within replacements it emits
all deletions before insertions.

`edits` accepts slices of comparable, hashable elements. Every edit replaces
`old` in the original sequence with `new` in the updated sequence. Indices
are zero-based, half-open and refer to the unmodified inputs.

For pure insertions or deletions the solver can verify that the shorter
sequence is a subsequence and emit edits in linear time. For other local
changes it follows edit frontiers from both ends.
Distant changes can use sparse matching on low-frequency tokens. On dense
repeated input it may choose a longer alignment to limit work. Use
`minimal_edits` for a shortest insertion and deletion script when quadratic
time is acceptable. Exact mode can also use sparse matching when every
matching pair fits the work budget. This can trade extra scratch memory
for time. Both modes use linear auxiliary space.

For large files, `compare_lines(old, new, callback)` visits the shared
prefix and suffix directly. The callback receives the same `Change` values
and line slices as `compare` with pre-split lines.

For isolated replacements, both functions check whether any deleted token
also occurs among the inserted tokens. If there is no overlap, the equal
rows already form a longest common subsequence. On LF and CRLF files
`compare_lines` can verify this while storing only the changed rows and
the ranges between them.

For larger shifts and mixed edits, both comparison functions can build a
single index of the changed middle. They check matches by content, skip
tokens absent from the other side and align the remaining positions.
Unique matches use a longest increasing subsequence. For repeated tokens,
the solver can align gaps of up to 128 by 1,024 or 256 by 512 tokens
exactly in either orientation, using at most 16 KiB for the traceback
rows. Larger regions can use unique anchors supported by surrounding
matches. Hunk placement can change, and the complete comparison can
still be nonminimal. Use `minimal_edits` when a shortest script is required.

## Maintain a working copy

```rust
use lipan_diff::Document;
use std::sync::Arc;

let base: Arc<str> = "red\ngreen\nblue\n".into();
let mut doc = Document::new(base.clone(), base);
let refresh = doc.update("red\nyellow\nblue\n");
assert_eq!(doc.edits()[0].old, 1..2);
assert_eq!(doc.new_line(1), Some("yellow\n"));
assert!(refresh.new.contains(&1));
```

Pass an existing `Arc<str>` for each complete snapshot to share input
storage. If the editor already has the changed byte range, apply it
directly to avoid comparing or copying the rest of the text.

```rust
use lipan_diff::{Document, InvalidRange};
use std::sync::Arc;

let base: Arc<str> = "red\ngreen\nblue\n".into();
let mut doc = Document::new(base.clone(), base);
let dirty = doc.replace_range(4..9, "café")?;
assert_eq!(doc.new_line(1), Some("café\n"));
assert!(dirty.new.contains(&1));
let visible: Vec<_> = doc.edits_in(0..3).collect();
assert_eq!(visible[0].new, 1..2);
let end = doc.current_byte_len();
doc.replace_range(end..end, "violet\n")?;
# Ok::<(), InvalidRange>(())
```

`replace_range` takes half-open UTF-8 byte offsets in the current text.
Reversed ranges, out-of-bounds offsets and split scalars return
`InvalidRange` without modifying the document. All update methods
return **line intervals** in the old and new working copies, including
local context. `edits()` always compares the baseline to the current text.

For multi-cursor edits, pass disjoint ranges in **descending byte order**.
Every offset refers to the same working copy before the call. A range
may end where the preceding one starts. Insertions at the same offset
appear in reverse order, as with successive `replace_range` calls.

```rust
use lipan_diff::{Document, InvalidRange};

let text = "red\ngreen\nblue\n";
let mut doc = Document::new(text, text);
let dirty = doc.replace_ranges(&[(10..14, "sky"), (0..3, "rose")])?;
assert_eq!(doc.current(), "rose\ngreen\nsky\n");
assert_eq!(dirty.new, 0..3);
# Ok::<(), InvalidRange>(())
```

`replace_ranges` checks the whole batch before writing. Overlapping,
out-of-order or invalid ranges leave the document untouched. Nearby
patches can share alignment work, so hunk placement may differ from
sequential edits. The returned line interval covers all affected rows,
including unchanged rows between distant edits.

Range edits share unchanged text and line indices. A balanced piece tree
tracks byte and line counts, so resizing a row leaves later pieces in
place. Read visible rows with `new_line`. The first `current()` after an
edit may join and cache the entire string. Switching back to a complete
snapshot with `update` can also rebuild the line index. After large
deletions the document can copy small surviving pieces into smaller
buffers and release spare capacity in an edited row. Existing clones
keep their original snapshots.

For a viewport, use `edits_in(start..end)` to stream whole edits touching
those working rows. A deletion belongs to the position where its rows
were removed. Include `line_count..line_count + 1` to see a deletion
at the end. Empty ranges yield no edits.

When many later edits would shift, the document can track relative line
counts. The first `edits()` after a change may then build and cache the
full slice. Frequent full reads favor updating that slice in place.
`index_bytes()` includes the index and any retained slice capacity.

Editing a single changed row or undoing it skips realignment when
everything else matches the baseline. Splitting or rejoining an owned
row can reuse its string. When all
changes form one insertion, edits inside it preserve every baseline
match and can resize it directly. Large changes can require substantial
realignment or rebuilding the edit index.
Distant alignments remain stable, so repeated text may align differently
from a fresh comparison. Call `rebuild` to discard those historical choices.

## Highlight changes within lines

```rust
use lipan_diff::{Granularity, inline, inline_tokens};

let a = "let π = 3.14;";
let b = "let π = 3.15;";
let scalar = inline(a, b, Granularity::Scalars);
assert_eq!(&b[scalar[0].new.clone()], "5");

// A syntax highlighter can supply ordered, non-overlapping token ranges.
// Passing the number as a single token highlights the entire literal.
let numbers = std::iter::once(9..13);
let spans = inline_tokens(a, b, numbers.clone(), numbers)?;
assert_eq!(&b[spans[0].new.clone()], "3.15");
# Ok::<(), lipan_diff::TokenError>(())
```

All intraline ranges are UTF-8 byte offsets. The code tokenizer groups
identifiers and separates punctuation. Choose `Words` to group by whitespace,
or enable the optional `graphemes` feature and select `Granularity::Graphemes`
to keep user-perceived characters such as emoji sequences together.

## Create unified patches

```rust
use lipan_diff::Unified;
let patch = Unified::new("a\nb\n", "a\nc\n")
    .labels("a/main.rs", "b/main.rs")?
    .context(1);
assert!(patch.to_string().contains("@@ -1,2 +1,2 @@"));
# Ok::<(), lipan_diff::InvalidLabel>(())
```

Format the patch with `write!` to stream it into a file. Unified patches split
on LF, keep CR bytes and mark missing final newlines. Header labels are
verbatim display names. Use trusted paths when applying generated patches.
For context-free patches Git needs `git apply --unidiff-zero`.

See [benchmark results](https://github.com/tui-lipan/lipan-diff/blob/main/BENCHMARKS.md)
for full comparisons, incremental updates and allocation measurements.

## License

Available under MIT or Apache-2.0 at your option.
