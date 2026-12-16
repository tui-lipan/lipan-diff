"""Rotate eight full-line comparisons across identical in-memory inputs."""

import argparse
import csv
import os
from pathlib import Path
import subprocess
import sys
import tempfile


ENGINES = (
    "lipan-diff", "similar", "imara-histogram", "imara-myers",
    "git-myers", "git-minimal", "git-histogram", "git-patience",
)


def inputs(directory, rust, framework):
    subprocess.run([rust, "--export", directory], check=True)
    for name in ("image", "terminal"):
        revisions = [
            ("472d73eb", f"src/backend/ratatui_backend/renderers/{name}.rs"),
            ("ffeeea16", f"src/render/renderers/{name}.rs"),
        ]
        extract(directory, framework, name, revisions)
    for path in ("dnd/base64", "widgets/file_tree/provided_path", "widgets/diff_view/render"):
        extract(directory, framework, Path(path).name,
                [(rev, f"src/{path}.rs") for rev in ("03420e73", "d31c0e87")])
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("xdiff", type=Path)
    parser.add_argument("framework", type=Path)
    args = parser.parse_args()
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["case", "round", "position", "engine", "median_us", "changed_lines"])
    with tempfile.TemporaryDirectory() as tmp:
        cases = inputs(Path(tmp).resolve() / "cases", args.rust, args.framework)
        for old in cases:
            new = old.with_suffix(".new")
            expected = {e: git_changes(e, old, new) for e in ENGINES if e.startswith("git-")}
            # Every engine occupies every position once and follows every peer once.
            for block in range(len(ENGINES)):
                for slot, offset in enumerate((0, 1, -1, 2, -2, 3, -3, 4)):
                    engine = ENGINES[(block + offset) % len(ENGINES)]
                    cmd = [args.xdiff] if engine.startswith("git-") else [args.rust, "--engine"]
                    output = subprocess.check_output([*cmd, engine, old, new], text=True)
                    label, us, unit, metric, changes, what = output.splitlines()[-1].split()
                    if (label, unit, metric, what) != (engine, "us", "median", "changes"):
                        raise ValueError(output)
                    if expected.setdefault(engine, int(changes)) != int(changes):
                        raise ValueError(f"{engine} changed line count mismatch on {old.name}")
                    writer.writerow([old.stem, block, slot, engine, us, changes])
            print(old.stem, file=sys.stderr)


if __name__ == "__main__":
    main()
