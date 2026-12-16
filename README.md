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

For local changes the solver follows edit frontiers from both ends.
Distant changes can use sparse matching on low-frequency tokens. On dense
repeated input it may choose a longer alignment to limit work. Use
`minimal_edits` for a shortest insertion and deletion script when quadratic
time is acceptable. Both modes use linear auxiliary space.

## License

Available under MIT or Apache-2.0 at your option.
