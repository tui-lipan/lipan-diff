"""Summarize validated runner artifacts in the GitHub Actions job summary."""

import csv
from pathlib import Path
from statistics import median
import sys


def report(directory):
    print("## Full-file comparisons\n")
    print("Speedup is the fastest alternative's time divided by lipan-diff's time on each pair.")
    print("Each completed runner verified all 100 shortest edit counts and replayed all eight engines.\n")
    print("| Runner | Wins | Ties | Losses | Median speedup | Largest peak heap (bytes) |")
    print("|---|---:|---:|---:|---:|---:|")
    slower = []
    reports = sorted(directory.glob("performance-*/cases.csv"))
    for path in reports:
        runner = path.parent.name.removeprefix("performance-")
        with path.open(newline="") as stream:
            rows = list(csv.DictReader(stream))
        if len(rows) != 100 or len({row["case"] for row in rows}) != 100:
            raise ValueError(f"{runner}: incomplete report")
        ratios = [float(row["speedup"]) for row in rows]
        peak = max(int(row["peak_bytes"]) for row in rows)
        wins = sum(r > 1 for r in ratios)
        ties = ratios.count(1)
        losses = len(rows) - wins - ties
        print(f"| {runner} | {wins} | {ties} | {losses} | {median(ratios):.2f}× | {peak:,} |")
        for row, ratio in zip(rows, ratios, strict=True):
            if ratio <= 1:
                slower.append((runner, row))

    if slower:
        print("\n### Ties and losses\n")
        print("| Runner | Case | lipan-diff (µs) | Fastest alternative | Time (µs) |")
        print("|---|---|---:|---|---:|")
        for runner, row in slower:
            print(f"| {runner} | {row['case']} | {row['lipan_us']} | {row['rival']} | {row['rival_us']} |")
    if len(reports) != 6:
        print(f"\nIncomplete run. Received {len(reports)} of 6 reports.")
        raise SystemExit(1)


if __name__ == "__main__":
    report(Path(sys.argv[1]))
