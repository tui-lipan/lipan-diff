"""Check the frozen comparison CSV and report per-file and group medians."""

import argparse
import csv
from collections import defaultdict
from statistics import median, quantiles
import subprocess

from compare import ENGINES, distance, measurements
from unseen import pairs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv")
    parser.add_argument("cpython")
    parser.add_argument("curl")
    args = parser.parse_args()
    with open(args.csv, newline="") as source:
        results = measurements(source)

    groups = defaultdict(list)
    totals = defaultdict(float)
    print("case  lipan_us  rival_us  rival  ratio  lipan_changes  minimum")
    for case, repo, revisions in pairs(args.cpython, args.curl):
        blobs = [subprocess.check_output(["git", "-C", repo, "show", f"{rev}:{path}"])
                 for rev, path in revisions]
        minimum = distance(*blobs)
        times = {}
        counts = {}
        for engine in ENGINES:
            times[engine], counts[engine] = results.pop((case, engine))
            totals[engine] += times[engine]
            extra = counts[engine] - minimum
            if extra < 0 or extra % 2:
                raise ValueError(f"impossible edit count for {case} {engine}")
        lipan = times.pop("lipan-diff")
        rival = min(times, key=times.get)
        totals["best-alternative-per-file"] += times[rival]
        ratio = times[rival] / lipan
        count = counts["lipan-diff"]
        print(case, f"{lipan:.3f} {times[rival]:.3f}", rival, f"{ratio:.3f}", count, minimum)
        for group in (case.split("-", 1)[0], "all"):
            groups[group].append((ratio, count == minimum))
    if results:
        raise ValueError(f"unexpected cases or engines: {list(results)}")

    print("\ngroup  wins  ties  losses  median_ratio  shortest")
    for group, rows in groups.items():
        ratios, shortest = zip(*rows)
        print(group, sum(r > 1 for r in ratios), ratios.count(1), sum(r < 1 for r in ratios),
              f"{median(ratios):.2f}", sum(shortest))
    ratios = [r for r, _ in groups["all"]]
    print("Ratio quartiles:", quantiles(ratios, method="inclusive"))
    print("\nengine  sum_us")
    for engine, total in totals.items():
        print(engine, f"{total:.3f}")


if __name__ == "__main__":
    main()
