"""Fictional input tests for the standalone coverage provenance recorder."""

import json
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("local-coverage-provenance.py")
REVISION = "abcdef0123456789abcdef0123456789abcdef01"


def line_summary(covered, measured):
    return {"lines": {"covered": covered, "count": measured}}


def file_row(path, covered, measured):
    return {"filename": path, "summary": line_summary(covered, measured)}


def document():
    files = [
        file_row("src/unmapped.rs", 0, 0),
        file_row("src/example.rs", 1, 2),
        file_row("outside/fixture.rs", 3, 4),
    ]
    return {
        "commit": REVISION,
        "tool": "fictional coverage tool 1.0",
        "test_selection": "library unit tests only",
        "scope": ["src/unmapped.rs", "src/unreported.rs", "src/example.rs"],
        "report": {
            "type": "llvm.coverage.json.export",
            "data": [{"files": files, "totals": line_summary(4, 6)}],
        },
    }


def run_cli(payload):
    return subprocess.run(
        [sys.executable, "-B", str(SCRIPT)],
        input=payload,
        text=True,
        capture_output=True,
        check=False,
        timeout=10,
    )


class CoverageProvenanceTest(unittest.TestCase):
    def assert_refused(self, payload, message):
        result = run_cli(payload)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, "")
        self.assertTrue(result.stderr.startswith("Coverage provenance: "))
        self.assertIn(message, result.stderr)

    def test_retains_totals_and_distinguishes_unmapped_unreported_and_outside_rows(
        self,
    ):
        result = run_cli(json.dumps(document()))
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stderr, "")
        recorded = json.loads(result.stdout)
        self.assertEqual(recorded["commit"], REVISION)
        self.assertEqual(recorded["tool"], "fictional coverage tool 1.0")
        self.assertEqual(recorded["test_selection"], "library unit tests only")
        self.assertEqual(recorded["reported_lines"], {"covered": 4, "measured": 6})
        self.assertEqual(recorded["declared_file_count"], 3)
        self.assertEqual(recorded["reported_file_count"], 3)
        self.assertEqual(recorded["unreported_declared_count"], 1)
        self.assertEqual(
            recorded["files"],
            [
                {
                    "path": "outside/fixture.rs",
                    "declared": False,
                    "covered": 3,
                    "measured": 4,
                },
                {
                    "path": "src/example.rs",
                    "declared": True,
                    "covered": 1,
                    "measured": 2,
                },
                {
                    "path": "src/unmapped.rs",
                    "declared": True,
                    "covered": 0,
                    "measured": 0,
                },
                {
                    "path": "src/unreported.rs",
                    "declared": True,
                    "covered": None,
                    "measured": None,
                },
            ],
        )

    def test_output_is_independent_of_input_order(self):
        data = document()
        first = run_cli(json.dumps(data))
        data["scope"].reverse()
        data["report"]["data"][0]["files"].reverse()
        second = run_cli(json.dumps(data))
        self.assertEqual((first.returncode, second.returncode), (0, 0))
        self.assertEqual(second.stdout, first.stdout)

    def test_rejects_missing_and_malformed_input(self):
        for payload in ("", '{"scope": [}'):
            with self.subTest(payload=payload):
                self.assert_refused(payload, "Expecting value")
        data = document()
        del data["test_selection"]
        self.assert_refused(json.dumps(data), "Test selection must be")

    def test_rejects_duplicate_json_fields_in_metadata_and_report(self):
        payload = json.dumps(document())
        duplicate_commit = payload.replace(
            '"commit":', '"commit": "earlier revision", "commit":', 1
        )
        duplicate_count = payload.replace('"count": 6', '"count": 7, "count": 6', 1)
        for ambiguous in (duplicate_commit, duplicate_count):
            with self.subTest(payload=ambiguous):
                self.assert_refused(ambiguous, "Duplicate JSON object field")

    def test_rejects_nonstandard_json_numbers_even_outside_line_totals(self):
        data = document()
        data["report"]["data"][0]["totals"]["lines"]["percent"] = float("nan")
        self.assert_refused(json.dumps(data), "Nonstandard JSON number")

    def test_keeps_different_path_spellings_separate(self):
        data = document()
        data["scope"] = ["./src/example.rs"]
        result = run_cli(json.dumps(data))
        self.assertEqual(result.returncode, 0)
        recorded = json.loads(result.stdout)
        self.assertEqual(recorded["unreported_declared_count"], 1)
        rows = {row["path"]: row for row in recorded["files"]}
        self.assertEqual(
            rows["./src/example.rs"],
            {
                "path": "./src/example.rs",
                "declared": True,
                "covered": None,
                "measured": None,
            },
        )
        self.assertEqual(
            rows["src/example.rs"],
            {
                "path": "src/example.rs",
                "declared": False,
                "covered": 1,
                "measured": 2,
            },
        )
        self.assertEqual(recorded["reported_lines"], {"covered": 4, "measured": 6})

    def test_rejects_duplicate_declared_or_reported_paths(self):
        data = document()
        data["scope"].append(data["scope"][0])
        self.assert_refused(json.dumps(data), "duplicate paths")

        data = document()
        files = data["report"]["data"][0]["files"]
        files.append(dict(files[0]))
        self.assert_refused(json.dumps(data), "duplicate file rows")

    def test_rejects_missing_report_rows_and_summaries(self):
        data = document()
        block = data["report"]["data"][0]
        block["files"] = []
        self.assert_refused(json.dumps(data), "no file rows")

        data = document()
        del data["report"]["data"][0]["files"][0]["summary"]
        self.assert_refused(json.dumps(data), "Missing LLVM line counts")

    def test_rejects_inconsistent_totals_and_invalid_integer_counts(self):
        for covered, measured, error in (
            (5, 6, "disagree"),
            (4, 7, "disagree"),
            (True, 6, "Invalid LLVM"),
        ):
            with self.subTest(covered=covered, measured=measured):
                data = document()
                data["report"]["data"][0]["totals"] = line_summary(covered, measured)
                self.assert_refused(json.dumps(data), error)


if __name__ == "__main__":
    unittest.main()
