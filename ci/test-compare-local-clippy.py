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
                {
                    "file_name": path,
                    "line_start": row,
                    "column_start": 3,
                    "is_primary": True,
                }
            ],
        },
    }


def comparison_output(args):
    output, errors = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
        status = HELPER["main"](args)
    return status, output.getvalue(), errors.getvalue()


class AuditTest(unittest.TestCase):
    def test_deduplicates_sites_and_normalizes_paths(self):
        sites = HELPER["warning_sites"](
            lines(warning(), warning("src/sibling/../fictional.rs"), COMPLETE)
        )
        self.assertEqual(sites, {("indexing_slicing", PATH, 10, 3)})

    def test_clean_audit_allows_cargo_build_metadata(self):
        records = lines(
            {"reason": "build-script-executed"},
            {"reason": "compiler-artifact"},
            COMPLETE,
        )
        self.assertEqual(HELPER["warning_sites"](records), set())

    def test_counts_all_primary_locations_and_ignores_secondary_locations(self):
        report = warning()
        report["message"]["spans"].extend(
            [
                {
                    "file_name": PATH,
                    "line_start": 10,
                    "column_start": 8,
                    "is_primary": True,
                },
                {
                    "file_name": "src/other.rs",
                    "line_start": 5,
                    "column_start": 1,
                    "is_primary": False,
                },
            ]
        )
        sites = HELPER["warning_sites"](lines(report, COMPLETE))
        self.assertEqual(
            sites,
            {("indexing_slicing", PATH, 10, 3), ("indexing_slicing", PATH, 10, 8)},
        )

    def test_category_increase_requires_review_even_when_total_decreases(self):
        before = HELPER["warning_sites"](lines(warning(), warning(row=11), COMPLETE))
        after = HELPER["warning_sites"](
            lines(warning("src/other.rs", rule="unwrap_used"), COMPLETE)
        )
        self.assertLess(len(after), len(before))
        self.assertEqual(
            HELPER["compare"](before, after, set()), ({"unwrap_used": (0, 1)}, [])
        )

    def test_reports_swapped_category_even_when_total_is_unchanged(self):
        before = HELPER["warning_sites"](lines(warning(), COMPLETE))
        after = HELPER["warning_sites"](
            lines(warning("src/other.rs", rule="unwrap_used"), COMPLETE)
        )
        self.assertEqual(
            HELPER["compare"](before, after, {PATH}), ({"unwrap_used": (0, 1)}, [])
        )

    def test_reports_touched_site_even_when_rule_count_is_unchanged(self):
        before = HELPER["warning_sites"](lines(warning(), COMPLETE))
        after = HELPER["warning_sites"](lines(warning(row=11), COMPLETE))
        self.assertEqual(
            HELPER["compare"](before, after, {PATH}),
            ({}, [("indexing_slicing", PATH, 11, 3)]),
        )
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

    def test_rejects_warning_without_primary_location(self):
        report = warning()
        report["message"]["spans"][0]["is_primary"] = False
        records = lines(report, COMPLETE)
        with self.assertRaises(ValueError):
            HELPER["warning_sites"](records)

    def test_rejects_invalid_primary_coordinates(self):
        for column in (0, -1, True, "3"):
            with self.subTest(column=column):
                report = warning()
                report["message"]["spans"][0]["column_start"] = column
                records = lines(report, COMPLETE)
                with self.assertRaises(ValueError):
                    HELPER["warning_sites"](records)

    def test_cli_reports_only_counts_and_review_status(self):
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "baseline.jsonl"
            candidate = Path(directory) / "candidate.jsonl"
            baseline.write_text("\n".join(lines(warning(), COMPLETE)), encoding="utf-8")
            candidate.write_text(
                "\n".join(lines(warning(row=13), COMPLETE)), encoding="utf-8"
            )
            output, errors = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
                args = [str(baseline), str(candidate), "--touched", PATH]
                self.assertEqual(HELPER["main"](args), 1)
                self.assertEqual(
                    HELPER["main"]([str(baseline)] * 2 + ["--touched", PATH]), 0
                )
                candidate.write_text("fictional diagnostic marker", encoding="utf-8")
                self.assertEqual(HELPER["main"](args), 2)
            self.assertIn(f"{PATH}:13:3", output.getvalue())
            self.assertIn("Independent review required.", output.getvalue())
            self.assertNotIn("fictional diagnostic marker", errors.getvalue())

    def test_cli_counts_distinct_sites_and_orders_reordered_diagnostics(self):
        existing = [
            warning("src/other.rs"),
            warning("src/zeta.rs", row=4, rule="unwrap_used"),
        ]
        updated = [
            *existing,
            warning(row=20),
            warning(row=3),
            warning("src/./fictional.rs", row=3),
            warning(row=3, rule="unwrap_used"),
            warning("src/untouched.rs", rule="unwrap_used"),
        ]
        expected = [
            "Audit sites: 2 -> 6",
            "Increased rule: indexing_slicing (1 -> 3)",
            "Increased rule: unwrap_used (1 -> 3)",
            f"Review touched-file site: {PATH}:3:3 (indexing_slicing)",
            f"Review touched-file site: {PATH}:20:3 (indexing_slicing)",
            f"Review touched-file site: {PATH}:3:3 (unwrap_used)",
            "Independent review required.",
        ]
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "baseline.jsonl"
            candidate = Path(directory) / "candidate.jsonl"
            args = [str(baseline), str(candidate), "--touched", f"./{PATH}"]
            for reverse in (False, True):
                with self.subTest(reverse=reverse):
                    old = reversed(existing) if reverse else existing
                    new = reversed(updated) if reverse else updated
                    baseline.write_text(
                        "\n".join(lines(*old, COMPLETE)), encoding="utf-8"
                    )
                    candidate.write_text(
                        "\n".join(lines(*new, COMPLETE)), encoding="utf-8"
                    )
                    status, output, errors = comparison_output(args)
                    self.assertEqual(status, 1)
                    self.assertEqual(output.splitlines(), expected)
                    self.assertEqual(errors, "")

    def test_cli_rejects_structurally_invalid_records_without_partial_report(self):
        missing_spans = warning()
        del missing_spans["message"]["spans"]
        malformed = {
            "non-object record": lines(warning(), ["fictional record"], COMPLETE),
            "incomplete compiler message": lines(warning(), missing_spans, COMPLETE),
            "non-boolean completion": lines(
                warning(), {"reason": "build-finished", "success": 1}
            ),
        }
        clean = "\n".join(lines(warning(), COMPLETE))
        with tempfile.TemporaryDirectory() as directory:
            baseline = Path(directory) / "baseline.jsonl"
            candidate = Path(directory) / "candidate.jsonl"
            args = [str(baseline), str(candidate), "--touched", PATH]
            for label, records in malformed.items():
                for invalid in (baseline, candidate):
                    with self.subTest(record=label, input=invalid.name):
                        baseline.write_text(clean, encoding="utf-8")
                        candidate.write_text(clean, encoding="utf-8")
                        invalid.write_text("\n".join(records), encoding="utf-8")
                        status, output, errors = comparison_output(args)
                        self.assertEqual(status, 2)
                        self.assertEqual(output, "")
                        self.assertEqual(
                            errors,
                            "Invalid or incomplete audit input. Stop for manual review.\n",
                        )


if __name__ == "__main__":
    unittest.main()
