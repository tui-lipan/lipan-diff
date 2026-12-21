"""Contract checks for the comparison and its CI summary."""

import contextlib
import csv
import io
from pathlib import Path
import tempfile
import unittest

import compare
import performance
import report


class PerformanceTests(unittest.TestCase):
    def test_distance_keeps_line_endings(self):
        self.assertEqual(compare.distance(b"a\r\nb", b"a\nb\n"), 4)
        self.assertEqual(compare.distance(b"a\nb\na\n", b"a\na\n"), 1)

    def test_reject_partial_or_invalid_samples(self):
        header = "case,round,position,engine,median_us,changed_lines\n"
        rows = [f"example,{i},{i},similar,3.5,2\n" for i in range(8)]
        valid = header + "".join(rows)
        self.assertEqual(compare.measurements(io.StringIO(valid))[("example", "similar")], (3.5, 2))
        for bad in (valid + rows[0], valid.replace(rows[0], ""),
                    valid.replace("3.5", "nan", 1), valid.replace("3.5,2", "3.5,4", 1)):
            with self.assertRaises(ValueError):
                compare.measurements(io.StringIO(bad))

    def test_shortest_and_peak_counts_are_required_even_when_slower(self):
        samples = {("example", e): (1.0, 4) for e in compare.ENGINES}
        samples["example", "lipan-diff"] = (2.0, 2)
        self.assertEqual(performance.validate("example", samples.copy(), 2, 2),
                         (2.0, "similar", 1.0))
        for minimum, heap_changes in ((0, 2), (2, 4)):
            with self.assertRaises(ValueError):
                performance.validate("example", samples.copy(), minimum, heap_changes)

    def test_summary_lists_ties_and_losses_and_detects_missing_reports(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for i in range(6):
                runner = root / f"performance-{i}"
                runner.mkdir()
                with (runner / "cases.csv").open("w", newline="") as stream:
                    writer = csv.writer(stream)
                    writer.writerow(["case", "lipan_us", "rival", "rival_us", "speedup", "peak_bytes"])
                    for j, ratio in enumerate([0.5, 1] + [2] * 98):
                        writer.writerow([j, 1, "similar", ratio, ratio, 1024])
            with contextlib.redirect_stdout(io.StringIO()) as summary:
                report.report(root)
                self.assertIn("| 98 | 1 | 1 | 2.00× | 1,024 |", summary.getvalue())
                self.assertEqual(summary.getvalue().count("| similar |"), 12)
                (runner / "cases.csv").unlink()
                with self.assertRaises(SystemExit):
                    report.report(root)
