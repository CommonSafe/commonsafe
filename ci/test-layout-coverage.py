"""Fictional aggregate summaries only. No Swift build or profile collection."""

import runpy
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "apple/scripts/layout-coverage.py"
summarize = runpy.run_path(str(SCRIPT))["summarize"]


def file_row(path, n):
    return {
        "filename": str(path),
        "summary": {
            "regions": {"covered": n, "count": n + 2},
            "functions": {"covered": 1, "count": 1},
            "lines": {"covered": n - 1, "count": 2 * n},
        },
    }


class LayoutCoverageTest(unittest.TestCase):
    def setUp(self):
        self.components = set()
        self.harnesses = set()
        self.files = []
        for n in range(1, 8):
            component = Path(f"Views/Example{n}.swift")
            harness = Path(f"Tests/Example{n}.swift")
            self.components.add(component)
            if n <= 6:
                self.harnesses.add(harness)
                self.files.append(file_row(harness, 100))
            self.files.append(file_row(component, n))

    def test_sums_only_components_by_path(self):
        self.assertEqual(
            summarize(self.files, self.components, self.harnesses),
            "regions 28/42, functions 7/7, lines 21/56",
        )

    def test_requires_seven_component_paths_and_six_harnesses(self):
        component = Path(self.files[1]["filename"])
        harness = Path(self.files[0]["filename"])
        for components, harnesses in (
            (self.components - {component}, self.harnesses | {component}),
            (self.components | {harness}, self.harnesses - {harness}),
            (self.components, (self.harnesses - {harness}) | {component}),
        ):
            with self.subTest(components=components, harnesses=harnesses):
                with self.assertRaises(SystemExit):
                    summarize(self.files, components, harnesses)

    def test_rejects_missing_duplicate_and_unexpected_files(self):
        for files in (
            self.files[:-1],
            [*self.files, self.files[0]],
            [*self.files[:-1], self.files[0]],
            [*self.files[:-1], file_row("Other.swift", 1)],
        ):
            with self.subTest(size=len(files)), self.assertRaises(SystemExit):
                summarize(files, self.components, self.harnesses)

    def test_rejects_malformed_component_metrics(self):
        summary = self.files[1]["summary"]
        del summary["lines"]
        with self.assertRaisesRegex(SystemExit, "Invalid layout lines"):
            summarize(self.files, self.components, self.harnesses)
        for malformed in ([], {"count": 1}, {"covered": 0}):
            with self.subTest(malformed=malformed):
                summary["lines"] = malformed
                with self.assertRaisesRegex(SystemExit, "Invalid layout lines"):
                    summarize(self.files, self.components, self.harnesses)

    def test_rejects_invalid_component_counts(self):
        for metric in ("regions", "functions", "lines"):
            for count, covered in (
                (0, 0),
                (-1, 0),
                (2, -1),
                (2, 3),
                (True, 1),
                (2, False),
                (2.5, 1),
                (2, 0.5),
                (2, None),
            ):
                with self.subTest(metric=metric, count=count, covered=covered):
                    row = file_row(self.files[1]["filename"], 1)
                    row["summary"][metric] = {"count": count, "covered": covered}
                    self.files[1] = row
                    with self.assertRaisesRegex(SystemExit, f"Invalid layout {metric}"):
                        summarize(self.files, self.components, self.harnesses)


if __name__ == "__main__":
    unittest.main()
