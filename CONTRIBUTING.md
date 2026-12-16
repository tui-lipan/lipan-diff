# Contributing to lipan-diff

Install Rust 1.96 or later, rustfmt, Clippy and Git. From your checkout run

```sh
git config core.hooksPath .githooks
scripts/check
```

The check verifies formatting, Clippy, debug and release tests, rustdoc,
the dependency boundary and the independent comparison package. CI also
checks WebAssembly and runs the tests on both Linux and Windows.
Use [the benchmark guide](BENCHMARKS.md) for performance changes.
Check the [experiment index](docs/performance/README.md) before tuning and
follow its recording guide for new evidence.

Contributions use MIT OR Apache-2.0. Use a conventional commit subject and
`git commit -s` to certify the [Developer Certificate of Origin](https://developercertificate.org/).
The local hooks sign off with the configured project identity, check for
accidental path overrides in the library lockfile and remind authors to
document user-facing changes.
