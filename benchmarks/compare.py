"""Rotate eight full-line comparisons across identical in-memory inputs."""

import argparse
import csv
from collections import defaultdict
import math
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile


ENGINES = (
    "lipan-diff", "similar", "imara-histogram", "imara-myers",
    "git-myers", "git-minimal", "git-histogram", "git-patience",
)


RENDERERS = ("472d73eb3b4e481f7d3748a81c035d51f1cf4ead",
             "ffeeea16512aa7f4b503cedd06879b6099cd7c3c")
WIDGETS = ("03420e7364d32fb5e1cc2bb0816181c69c8c3f40",
           "d31c0e871eda2c567fd640a6ff286bd92d89ad6d")
FRAMEWORK = ("9252b020ff89a2f32479a03f364a358e51abb9fd", WIDGETS[1])
GIT = ("e9019fcafe0040228b8631c30f97ae1adb61bcdc",
       "03b41523c576f26ad34085378717a0c1b287470f")


def inputs(directory, rust, framework, git_history=None, validation=False):
    subprocess.run([rust, "--export", directory], check=True)
    for name in ("image", "terminal"):
        revisions = [
            (RENDERERS[0], f"src/backend/ratatui_backend/renderers/{name}.rs"),
            (RENDERERS[1], f"src/render/renderers/{name}.rs"),
        ]
        extract(directory, framework, name, revisions)
    for path in ("dnd/base64", "widgets/file_tree/provided_path", "widgets/diff_view/render"):
        extract(directory, framework, Path(path).name,
                [(rev, f"src/{path}.rs") for rev in WIDGETS])
    if git_history:
        # Freeze the selection so Git configuration and future edits to
        # the fixtures cannot silently change the samples.
        for path in (
            "object-file.c",
            "packfile.c",
            "odb/source-files.c",
            "setup.c",
            "builtin/fast-import.c",
            "t/t7900-maintenance.sh",
            "t/t3200-branch.sh",
            "t/t4014-format-patch.sh",
            "t/t6600-test-reach.sh",
            "t/t6030-bisect-porcelain.sh",
            "Documentation/git-format-patch.adoc",
            "Documentation/git-send-email.adoc",
            "Documentation/config/promisor.adoc",
            "Documentation/MyFirstContribution.adoc",
            "Documentation/git-interpret-trailers.adoc",
            "src/app/runner/input_coordinator.rs",
            "src/widgets/terminal/screen.rs",
            "src/widgets/terminal/screen/replay.rs",
            "src/input/mod.rs",
            "src/app/runner/render_service/terminal_damage_tests.rs",
        ):
            repo, pair = (framework, FRAMEWORK) if path.endswith(".rs") else (git_history, GIT)
            extract(directory, repo, Path(path).name, [(rev, path) for rev in pair])
        if validation:
            # Next five files per language by churn. Prefix the filenames
            # because multiple subdirectories contain a mod.rs.
            for path in (
                "odb/source-loose.c",
                "builtin/gc.c",
                "promisor-remote.c",
                "builtin/branch.c",
                "odb.c",
                "t/t5702-protocol-v2.sh",
                "t/t5550-http-fetch-dumb.sh",
                "t/t9001-send-email.sh",
                "t/t5710-promisor-remote-capability.sh",
                "t/t9902-completion.sh",
                "Documentation/config/sendemail.adoc",
                "Documentation/git-refs.adoc",
                "Documentation/git-branch.adoc",
                "Documentation/gitprotocol-v2.adoc",
                "Documentation/git-history.adoc",
                "src/widgets/terminal/screen/engine/differential_tests.rs",
                "src/widgets/diff_view/render.rs",
                "src/app/runner/run_tests.rs",
                "src/widgets/search_palette/matching.rs",
                "src/app/runner/render_service/mod.rs",
            ):
                repo, pair = (framework, FRAMEWORK) if path.endswith(".rs") else (git_history, GIT)
                extract(directory, repo, "extra-" + Path(path).name, [(rev, path) for rev in pair])
    return sorted(directory.glob("*.old"))


def extract(directory, framework, name, revisions):
    for (rev, path), suffix in zip(revisions, ("old", "new"), strict=True):
        content = subprocess.check_output(["git", "-C", framework, "show", f"{rev}:{path}"])
        (directory / f"{name}.{suffix}").write_bytes(content)


def git_changes(engine, old, new):
    # Independently confirm the adapter's edit count outside the timer.
    algorithm = engine.removeprefix("git-")
    command = ["git", "diff", "--no-index", "--numstat", "--no-ext-diff",
               "--no-textconv", "--indent-heuristic", f"--diff-algorithm={algorithm}",
               "--", old, new]
    proc = subprocess.run(command, cwd=old.parent, text=True, stdout=subprocess.PIPE,
                          env=dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1"))
    if proc.returncode != 1:
        raise RuntimeError(f"Git expected distinct inputs for {old.name}")
    added, deleted, _ = proc.stdout.split("\t", 2)
    return int(added) + int(deleted)


def distance(old, new):
    # All selected blobs use LF or CRLF. Keep terminators in the line identity.
    a, b = old.splitlines(keepends=True), new.splitlines(keepends=True)
    masks = defaultdict(int)
    for i, line in enumerate(a):
        masks[line] |= 1 << i
    # Bit i marks an increase in LCS length at column i of this DP row.
    row = 0
    for line in b:
        matches = row | masks.get(line, 0)
        row = matches & ~(matches - ((row << 1) | 1))
    return len(a) + len(b) - 2 * row.bit_count()


def measurements(source):
    samples = defaultdict(list)
    for row in csv.DictReader(source):
        samples[row["case"], row["engine"]].append(row)

    results = {}
    indices = list(range(len(ENGINES)))
    for key, rows in samples.items():
        for field in ("round", "position"):
            if sorted(int(r[field]) for r in rows) != indices:
                raise ValueError(f"incomplete {field} rotation for {key}")
        counts = {int(r["changed_lines"]) for r in rows}
        if len(counts) != 1:
            raise ValueError(f"inconsistent edit count for {key}")
        timings = [float(r["median_us"]) for r in rows]
        if not all(math.isfinite(us) and us > 0 for us in timings):
            raise ValueError(f"invalid timing for {key}")
        results[key] = median(timings), counts.pop()
    return results


def run_comparisons(cases, rust, xdiff, stream, git_count=git_changes):
    writer = csv.writer(stream, lineterminator="\n")
    writer.writerow(["case", "round", "position", "engine", "median_us", "changed_lines"])
    for old in cases:
        new = old.with_suffix(".new")
        expected = {e: git_count(e, old, new) for e in ENGINES if e.startswith("git-")}
        # Every engine occupies every position once and follows every peer once.
        for block in range(len(ENGINES)):
            for slot, offset in enumerate((0, 1, -1, 2, -2, 3, -3, 4)):
                engine = ENGINES[(block + offset) % len(ENGINES)]
                cmd = [xdiff] if engine.startswith("git-") else [rust, "--engine"]
                output = subprocess.check_output([*cmd, engine, old, new], text=True)
                label, us, unit, metric, changes, what = output.splitlines()[-1].split()
                if (label, unit, metric, what) != (engine, "us", "median", "changes"):
                    raise ValueError(output)
                if expected.setdefault(engine, int(changes)) != int(changes):
                    raise ValueError(f"{engine} changed line count mismatch on {old.name}")
                writer.writerow([old.stem, block, slot, engine, us, changes])
        print(old.stem, file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("xdiff", type=Path)
    corpus = parser.add_mutually_exclusive_group(required=True)
    corpus.add_argument("framework", type=Path, nargs="?")
    corpus.add_argument("--unseen", type=Path, nargs=2, metavar=("CPYTHON", "CURL"),
                        help="run only the frozen CPython and curl pairs")
    parser.add_argument("--git-history", type=Path,
                        help="include 20 more revisions using a Git checkout with v2.55.0 and v2.56.1")
    parser.add_argument("--validation", action="store_true",
                        help="include 20 further file pairs alongside --git-history")
    args = parser.parse_args()
    if args.unseen and args.git_history:
        parser.error("--git-history requires the framework corpus")
    if args.validation and not args.git_history:
        parser.error("--validation requires --git-history")
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp).resolve() / "cases"
        if args.unseen:
            from unseen import pairs

            directory.mkdir()
            cases = []
            for name, repo, revisions in pairs(*args.unseen):
                extract(directory, repo, name, revisions)
                cases.append(directory / f"{name}.old")
        else:
            cases = inputs(directory, args.rust, args.framework, args.git_history, args.validation)
        run_comparisons(cases, args.rust, args.xdiff, sys.stdout)


if __name__ == "__main__":
    main()
