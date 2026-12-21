# Editing and alignment

[Working copy examples](../README.md#maintain-a-working-copy) · [Benchmark guide](../BENCHMARKS.md)

## What to read on each frame

When the editor already knows the changed bytes, pass the range directly.
Use the returned line interval to invalidate the row cache. With multiple
cursors the interval can span untouched lines between distant changes.
A batch may place hunks differently from sequential calls. Apply one edit
at a time if the user needs to see every intermediate state.

Read `new_line` and `edits_in` for the visible rows. Reserve `current()` for
a consumer that needs one contiguous string, such as a save operation.
The [recorded sessions](performance/2026-12-16-hardening.md#recorded-sessions)
measure the difference between viewport reads and full reads.

## What the document retains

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

## How complete comparisons work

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
the solver can align gaps of up to 2,048 tokens per side exactly.
The largest trace uses 512 KiB for rows and up to 512 KiB plus 256 bytes
for masks. Smaller gaps use fewer words per row and repeated tokens
share masks. For sparse gaps, the solver can keep up to 32 edit directions
on the stack before falling back to recursive splitting. It can also choose
unique anchors supported by surrounding matches. Hunk placement can change,
and the complete comparison can still be nonminimal. Use `minimal_edits` when a shortest script is required.

## Patch boundaries

`Unified` splits patch records at LF and keeps CR as payload. A bare CR
therefore behaves differently in a patch than in `compare_lines`. Use
`.context(0)` for a patch without surrounding lines. Applying such a
patch with Git requires `git apply --unidiff-zero`. Only apply patches
with trusted paths and content in the intended checkout.
