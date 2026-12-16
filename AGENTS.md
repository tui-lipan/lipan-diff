# lipan-diff

Standalone safe Rust diffs for content and token sequences. Keep the default
library dependency-free. Put comparative dependencies in the benchmark package.

## Working preferences

- Build the finished solution. Scope follows the contract, even for large changes.
- Breaking changes are welcome unless a compatibility promise applies. Remove obsolete paths and include migration steps.
- Improve related code you touch in a separate checkpoint.
- Fix shared defects upstream. Keep rendering and editor policy in consuming applications.
- Commit each coherent, verified checkpoint with a conventional subject and DCO sign-off.
- Document user-facing changes briefly in the same commit.

These are defaults. If one conflicts with the task, flag it and ask before departing from it.

## Protect the contracts

- Preserve both inputs exactly, including CRLF and missing final newlines. Replay every edit stream and check that all untouched ranges match.
- Keep byte, line and token units explicit. Highlight ranges must be safe UTF-8 boundaries.
- Bound work on repetitive and unrelated inputs. Compare exact edit lengths on short sequences with an independent oracle. Alternative alignments can be equally short.
- Run patch application tests only in disposable directories. Never apply fixtures to the working tree.
- Preserve unrelated edits and stage explicit paths. Verify releases with `cargo package --locked`. Publishing requires explicit authorization.

## Verification

- Check [Contributing](CONTRIBUTING.md) for setup and [measurements](BENCHMARKS.md) for performance changes.
- Review [earlier experiments](docs/performance/README.md) before tuning. Record findings and rejected alternatives there.
- Run `cargo test --locked --test sequences` for alignment changes and `scripts/check` before committing.
- Before editing a file, read every `AGENTS.md` between the repository root and that file.
- Update affected instructions, skills and references in the same commit as the change.
- Report which checks ran, what they demonstrated and what remains unverified.
