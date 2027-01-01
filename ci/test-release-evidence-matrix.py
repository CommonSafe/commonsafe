"""Fictional release-evidence records."""

import json
import runpy
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("release-evidence-matrix.py")
RENDER = runpy.run_path(str(SCRIPT))["render_matrix"]
REVISION = "1234567890abcdef1234567890abcdef12345678"


def matrix(*records):
    return {"revision": REVISION, "configuration": "Release", "records": list(records)}


def record(platform="macOS", **changes):
    return {
        "revision": REVISION,
        "configuration": "Release",
        "platform": platform,
        "build": "passed",
        "test": "unverified",
        "timestamp": "2026-01-02T03:04:05Z",
        "evidence": "fictional-run",
    } | changes


def run_cli(payload):
    return subprocess.run(
        [sys.executable, "-B", str(SCRIPT)],
        input=payload,
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )


class ReleaseEvidenceMatrixTest(unittest.TestCase):
    def assert_refused(self, payload, diagnostic):
        result = run_cli(payload)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, "")
        self.assertTrue(result.stderr.startswith("Invalid evidence matrix: "))
        self.assertIn(diagnostic, result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_documented_example_works_over_stdin(self):
        docs = SCRIPT.parent.parent / "docs" / "release-evidence.md"
        example = (
            docs.read_text(encoding="utf-8").split("```json\n", 1)[1].split("```", 1)[0]
        )
        result = run_cli(example)
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stderr, "")
        self.assertEqual(
            result.stdout.splitlines()[3:],
            [
                "macOS: build passed, test unverified | "
                "2026-01-02T03:04:05Z | fictional-build-run-1 | "
                "architecture arm64, destination hosted",
                "iPhone: build missing, test missing",
                "iPad: build missing, test missing",
                "Windows: build missing, test missing",
            ],
        )

    def test_orders_platforms_and_distinguishes_missing_unverified_failed_and_passed(
        self,
    ):
        payload = matrix(
            record("Windows", test="failed"),
            record("iPhone", build="unverified", test="unverified"),
            record(test="passed"),
        )
        result = run_cli(json.dumps(payload))
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stderr, "")
        self.assertEqual(
            result.stdout.splitlines(),
            [
                f"Revision: {REVISION}",
                "Configuration: Release",
                "",
                "macOS: build passed, test passed | "
                "2026-01-02T03:04:05Z | fictional-run | "
                "architecture unspecified, destination unspecified",
                "iPhone: build unverified, test unverified | "
                "2026-01-02T03:04:05Z | fictional-run | "
                "architecture unspecified, destination unspecified",
                "iPad: build missing, test missing",
                "Windows: build passed, test failed | "
                "2026-01-02T03:04:05Z | fictional-run | "
                "architecture unspecified, destination unspecified",
            ],
        )

    def test_partial_context_is_never_inferred(self):
        report = RENDER(
            matrix(
                record("iPhone", destination="simulator", evidence="fictional-arm64"),
                record("iPad", architecture="arm64", evidence="fictional-physical"),
            )
        )
        self.assertIn(
            "fictional-arm64 | architecture unspecified, destination simulator", report
        )
        self.assertIn(
            "fictional-physical | architecture arm64, destination unspecified", report
        )

    def test_context_keeps_all_passed_report_advisory(self):
        records = [
            record(platform, test="passed", architecture=arch, destination=destination)
            for platform, arch, destination in (
                ("macOS", "arm64", "local"),
                ("iPhone", "arm64", "physical"),
                ("iPad", "arm64", "simulator"),
                ("Windows", "x86_64", "hosted"),
            )
        ]
        result = run_cli(json.dumps(matrix(*records)))
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stderr, "")
        self.assertEqual(
            result.stdout.splitlines(),
            [f"Revision: {REVISION}", "Configuration: Release", ""]
            + [
                f"{item['platform']}: build passed, test passed | "
                "2026-01-02T03:04:05Z | fictional-run | "
                f"architecture {item['architecture']}, "
                f"destination {item['destination']}"
                for item in records
            ],
        )

    def test_refuses_malformed_context(self):
        for field, values in (
            ("architecture", (None, 64, "", " ", "arm64\n", "a|b", "a" * 33)),
            ("destination", (None, [], "", "remote", "local\n")),
        ):
            for value in values:
                with self.subTest(field=field, value=value):
                    invalid = record(**{field: value})
                    self.assert_refused(json.dumps(matrix(invalid)), field)
        self.assert_refused(
            json.dumps(matrix(record(approved=True))), "documented fields"
        )

    def test_context_does_not_create_another_platform_slot(self):
        first = record("iPhone", architecture="arm64", destination="simulator")
        self.assertEqual(RENDER(matrix(first, dict(first))), RENDER(matrix(first)))
        for second in (
            first | {"architecture": "x86_64"},
            first | {"destination": "physical"},
            record("iPhone"),
        ):
            conflicting = matrix(first, second)
            with (
                self.subTest(record=second),
                self.assertRaisesRegex(ValueError, "Conflicting records for iPhone"),
            ):
                RENDER(conflicting)

    def test_rejects_member_revision_or_configuration_mismatch(self):
        for changed in (record(revision="f" * 40), record(configuration="Debug")):
            with self.subTest(record=changed):
                payload = json.dumps(matrix(record(), changed))
                self.assert_refused(payload, "must match")

    def test_collapses_identical_records_and_rejects_conflicts(self):
        first = record()
        self.assertEqual(RENDER(matrix(first, dict(first))), RENDER(matrix(first)))
        for second in (record(build="failed"), record(evidence="fictional-rerun")):
            with self.subTest(record=second):
                payload = matrix(first, second)
                with self.assertRaisesRegex(
                    ValueError, "Conflicting records for macOS"
                ):
                    RENDER(payload)

    def test_refuses_malformed_outcome_timestamp_and_reference(self):
        for invalid, expected in (
            (record(test="missing"), "outcomes"),
            (record(timestamp="2026-02-30T03:04:05Z"), "UTC timestamp"),
            (record(timestamp="2026-1-2T3:4:5Z"), "UTC timestamp"),
            (record(evidence="first line\nsecond line"), "single-line"),
        ):
            with self.subTest(record=invalid):
                payload = json.dumps(matrix(invalid))
                self.assert_refused(payload, expected)

    def test_rejects_duplicate_json_fields(self):
        raw = '{"revision":"first","revision":"second"}'
        self.assert_refused(raw, "duplicate field names")

    def test_rejects_empty_and_malformed_json(self):
        for raw in ("", '{"records": [}'):
            with self.subTest(raw=raw):
                self.assert_refused(raw, "Expecting value")

    def test_rejects_invalid_matrix_schema(self):
        missing_records = matrix()
        del missing_records["records"]
        for payload, diagnostic in (
            (missing_records, "must contain revision, configuration, and records"),
            (matrix() | {"records": {}}, "Records must be a list"),
            (
                matrix() | {"revision": REVISION[:7]},
                "full 40-character lowercase Git revision",
            ),
        ):
            with self.subTest(payload=payload):
                self.assert_refused(json.dumps(payload), diagnostic)

    def test_rejects_missing_record_fields_and_unknown_platform(self):
        missing_evidence = record("Windows")
        del missing_evidence["evidence"]
        for invalid, diagnostic in (
            (missing_evidence, "exactly the documented fields"),
            (record("FictionalOS"), "Use macOS, iPhone, iPad, or Windows"),
        ):
            with self.subTest(record=invalid):
                payload = matrix(record(), invalid)
                self.assert_refused(json.dumps(payload), diagnostic)

    def test_all_missing_is_an_advisory_report(self):
        report = RENDER(matrix())
        self.assertIn("macOS: build missing, test missing", report)
        self.assertEqual(report.count("build missing, test missing"), 4)


if __name__ == "__main__":
    unittest.main()
