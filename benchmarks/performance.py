"""Build and validate the 100-pair comparison on one native host."""

import argparse
import csv
import os
from pathlib import Path
import platform
import subprocess
import tempfile

import compare
import unseen

HERE = Path(__file__).resolve().parent
REFERENCE = HERE.parent / "docs/performance/data/2026-12-21-alignment-engines.csv"
EXE = ".exe" if os.name == "nt" else ""


def fetch(root, project, commits):
    path = root / project.split("/")[1]
    subprocess.run(["git", "init", "--quiet", path], check=True)
    subprocess.run(["git", "-C", path, "fetch", "--quiet", "--depth=1", "--no-tags",
                    f"https://github.com/{project}.git", *commits], check=True)
    return path


def sources(root):
    git = fetch(root, "git/git", compare.GIT)
    framework = fetch(root, "tui-lipan/tui-lipan",
                      (*compare.RENDERERS, *compare.WIDGETS, compare.FRAMEWORK[0]))
    cpython = fetch(root, "python/cpython", unseen.CPYTHON)
    curl = fetch(root, "curl/curl", unseen.CURL)
    subprocess.run(["git", "-C", git, "-c", "core.autocrlf=false", "checkout",
                    compare.GIT[1], "--", "xdiff"], check=True)
    return git, framework, cpython, curl


def build(git, root):
    target = root / "target"
    cargo = ["cargo", "build", "--release", "--locked", "--manifest-path", HERE / "Cargo.toml",
             "--target-dir", target]
    subprocess.run(cargo + ["--bin", "diff-comparison"], check=True)
    subprocess.run(cargo + ["--example", "peak", "--features", "peak_alloc"], check=True)
    release = target / "release"
    adapter = root / ("xdiff" + EXE)
    units = ["xdiffi", "xemit", "xhistogram", "xpatience", "xprepare", "xutils"]
    files = [HERE / "xdiff.c", *(git / "xdiff" / (unit + ".c") for unit in units)]
    compat = HERE / "compat"
    if os.name == "nt":
        command = ["cl", "/std:c11", "/O2", "/MD", f"/I{compat}", f"/I{git}",
                   *files, f"/Fe:{adapter}", "/link", "/STACK:8388608"]
    else:
        command = ["cc", "-O3", "-I", compat, "-I", git, *files, "-o", adapter]
    subprocess.run(command, cwd=root, check=True)
    return release / ("diff-comparison" + EXE), release / "examples" / ("peak" + EXE), adapter


def validate(case, results, minimum, heap_changes):
    times = {}
    for engine in compare.ENGINES:
        times[engine], changes = results.pop((case, engine))
        if changes < minimum or (changes - minimum) % 2:
            raise ValueError(f"{case}: impossible edit count for {engine}")
        if engine == "lipan-diff" and (changes != minimum or changes != heap_changes):
            raise ValueError(f"{case}: got {changes} edits, heap run {heap_changes}, minimum {minimum}")
    lipan = times.pop("lipan-diff")
    rival = min(times, key=times.get)
    return lipan, rival, times[rival]


def measure(root, output, repos):
    git, framework, cpython, curl = repos
    rust, peak, adapter = build(git, root)
    directory = root / "cases"
    cases = compare.inputs(directory, rust, framework, git, validation=True)
    for name, repo, revisions in unseen.pairs(cpython, curl):
        compare.extract(directory, repo, name, revisions)
        cases.append(directory / (name + ".old"))

    # Hosted Git versions vary. Use the edit counts verified with Git 2.56.1,
    # never the timings, as the independent check of the standalone adapter.
    with REFERENCE.open(newline="") as source:
        counts = {(r["case"], r["engine"]): int(r["changed_lines"])
                  for r in csv.DictReader(source) if r["engine"].startswith("git-")}
    if len(cases) != 100 or {old.stem for old in cases} != {name for name, _ in counts}:
        raise ValueError("unexpected corpus")

    raw = output / "timings.csv"
    with raw.open("w", newline="") as stream:
        compare.run_comparisons(cases, rust, adapter, stream,
                                lambda engine, old, new: counts[old.stem, engine])
    with raw.open(newline="") as source:
        results = compare.measurements(source)

    with (output / "cases.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "lipan_us", "rival", "rival_us", "speedup", "minimum",
                         "lipan_changes", "peak_bytes"])
        for old in cases:
            new = old.with_suffix(".new")
            minimum = compare.distance(old.read_bytes(), new.read_bytes())
            stats = subprocess.check_output([peak, old, new], text=True)
            heap, changes = map(int, stats.split())
            lipan, rival, other = validate(old.stem, results, minimum, changes)
            writer.writerow([old.stem, lipan, rival, other, other / lipan, minimum, changes, heap])
    if results:
        raise ValueError(f"unexpected results: {list(results)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for CSVs and host metadata")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    rust = subprocess.check_output(["rustc", "-vV"], text=True)
    arch = {"X64": "x86_64", "ARM64": "aarch64"}.get(os.getenv("RUNNER_ARCH"))
    if arch and f"host: {arch}-" not in rust:
        raise RuntimeError(f"expected a native {arch} toolchain, got {rust}")
    host = [platform.platform(), platform.processor(), os.getenv("ImageVersion", ""),
            subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=HERE, text=True), rust]
    print("\n".join(host))
    (args.output / "host.txt").write_text("\n".join(host), encoding="utf-8")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        measure(root, args.output, sources(root))


if __name__ == "__main__":
    main()
