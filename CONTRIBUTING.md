# Contributing to lipan-diff

Install Rust 1.96 or later, rustfmt, Clippy and Git. From your checkout run

```sh
git config core.hooksPath .githooks
scripts/check
```

The check verifies formatting, Clippy, debug and release tests, rustdoc,
the dependency boundary and the independent comparison package. CI also
checks WebAssembly and runs native tests on Linux, Windows and macOS.
Stable runners exercise retained memory under repeated edits.

## Fuzz editing sessions

The regular tests include a deterministic mixed-session smoke test.
For the coverage-guided targets, use Linux with Rust and a C++ compiler.
The separate `fuzz` package keeps libFuzzer out of the library.

```bash
scripts/fuzz-editing -runs=1000000
FUZZ_TARGET=indexed scripts/fuzz-editing -runs=100000 -max_len=128
```

The first target compares single and batched UTF-8 edits, invalid ranges, snapshot
updates, clones, rebuilds and visible rows with a string and an independent
line splitter. The second compares an indexed history against an eager
slice reader with 384 initial edits. Both run with assertions and overflow
checks enabled. The script uses LLVM coverage on stable Rust. It does
not enable AddressSanitizer. Inputs grow in `fuzz/corpus/<target>` and
failures go to `fuzz/artifacts`. Pass a failing input path to the same
command to replay it. Turn a minimized failure into a regression test.

## Measurements

Use [the benchmark guide](BENCHMARKS.md) for performance changes.
The [native comparison workflow](BENCHMARKS.md#native-comparison-workflow)
checks all 100 file pairs on six hosted runners.
Check the [experiment index](docs/performance/README.md) before tuning and
follow its recording guide for new evidence.

Contributions use MIT OR Apache-2.0. Use a conventional commit subject and
`git commit -s` to certify the [Developer Certificate of Origin](https://developercertificate.org/).
The local hooks sign off with the configured project identity, check for
accidental path overrides in the library lockfile and remind authors to
document user-facing changes.
