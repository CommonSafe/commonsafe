"""Synthetic tests for the local audit comparison helper."""

import contextlib
import io
import json
import runpy
import tempfile
import unittest
from pathlib import Path

HELPER = runpy.run_path(str(Path(__file__).with_name("compare-local-clippy.py")))
PATH = "src/fictional.rs"
COMPLETE = {"reason": "build-finished", "success": True}


def lines(*items):
    return [json.dumps(item) for item in items]


def warning(path=PATH, row=10, rule="indexing_slicing"):
    return {
        "reason": "compiler-message",
        "message": {
            "level": "warning",
            "code": {"code": f"clippy::{rule}"},
            "spans": [
                {"file_name": path, "line_start": row, "column_start": 3, "is_primary": True}
            ],
        },
    }


class AuditTest(unittest.TestCase):
    def test_deduplicates_sites_and_normalizes_paths(self):
        sites = HELPER["warning_sites"](lines(warning(), warning("src/sibling/../fictional.rs"), COMPLETE))
        self.assertEqual(sites, {("indexing_slicing", PATH, 10, 3)})

    def test_reports_swapped_category_even_when_total_is_unchanged(self):
        before = HELPER["warning_sites"](lines(warning(), COMPLETE))
        after = HELPER["warning_sites"](lines(warning("src/other.rs", rule="unwrap_used"), COMPLETE))
        self.assertEqual(HELPER["compare"](before, after, {PATH}), ({"unwrap_used": (0, 1)}, []))

    def test_reports_touched_site_even_when_rule_count_is_unchanged(self):
        before = HELPER["warning_sites"](lines(warning(), COMPLETE))
        after = HELPER["warning_sites"](lines(warning(row=11), COMPLETE))
        self.assertEqual(HELPER["compare"](before, after, {PATH}), ({}, [("indexing_slicing", PATH, 11, 3)]))
        self.assertEqual(HELPER["compare"](before, after, {"src/other.rs"}), ({}, []))

    def test_rejects_incomplete_failed_and_unexpected_input(self):
        for records in [
            lines(warning()),
            lines({"reason": "build-finished", "success": False}),
            lines(COMPLETE, warning()),
            lines(warning("../elsewhere.rs"), COMPLETE),
            lines(warning(rule="unrecognized"), COMPLETE),
            ["{not json"],
        ]:
            with self.subTest(records=records), self.assertRaises(ValueError):
                HELPER["warning_sites"](records)

    def test_cli_reports_only_counts_and_review_status(self):
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "baseline.jsonl"
            candidate = Path(directory) / "candidate.jsonl"
            baseline.write_text("\n".join(lines(warning(), COMPLETE)), encoding="utf-8")
            candidate.write_text("\n".join(lines(warning(row=13), COMPLETE)), encoding="utf-8")
            output, errors = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
                args = [str(baseline), str(candidate), "--touched", PATH]
                self.assertEqual(HELPER["main"](args), 1)
                self.assertEqual(HELPER["main"]([str(baseline)] * 2 + ["--touched", PATH]), 0)
                candidate.write_text("fictional diagnostic marker", encoding="utf-8")
                self.assertEqual(HELPER["main"](args), 2)
            self.assertIn(f"{PATH}:13:3", output.getvalue())
            self.assertIn("Independent review required.", output.getvalue())
            self.assertNotIn("fictional diagnostic marker", errors.getvalue())


if __name__ == "__main__":
    unittest.main()
