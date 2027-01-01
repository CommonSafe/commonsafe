#!/usr/bin/env python3
"""Fictional Cargo and LLVM metadata checks."""

import importlib.util
import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "coverage_helper", Path(__file__).with_name("rust-unit-coverage.py")
)
coverage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(coverage)


def run_cli(args, stream):
    output, errors = io.StringIO(), io.StringIO()
    with (
        patch.object(sys, "argv", ["rust-unit-coverage.py", *args]),
        patch.object(sys, "stdin", io.StringIO(stream)),
        redirect_stdout(output),
        redirect_stderr(errors),
    ):
        try:
            coverage.main()
        except SystemExit as error:
            return error.code, output.getvalue(), errors.getvalue()
    return 0, output.getvalue(), errors.getvalue()


class UnitArtifactTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.target_dir = self.root / "target"
        self.build_dir = self.target_dir / "release" / "deps"
        self.build_dir.mkdir(parents=True)
        self.executable = self.build_dir / "example-unit"
        self.executable.touch()
        crate = self.root / "crates/commonsafe-core"
        self.artifact = {
            "reason": "compiler-artifact",
            "manifest_path": str(crate / "Cargo.toml"),
            "target": {
                "name": "commonsafe_core",
                "src_path": str(crate / "src/lib.rs"),
                "test": True,
            },
            "profile": {"test": True},
            "executable": str(self.executable),
        }
        self.finished = {"reason": "build-finished", "success": True}

    def select(self, *messages):
        stream = [json.dumps(message) for message in messages] + [
            "test result: ok. 1 passed"
        ]
        return coverage.unit_artifact(stream, self.root, self.target_dir)

    def test_selects_library_unit_harness_only(self):
        integration = self.artifact | {
            "target": self.artifact["target"] | {"name": "integration"}
        }
        normal_library = self.artifact | {
            "profile": {"test": False},
            "executable": None,
        }
        self.assertEqual(
            self.select(normal_library, integration, self.artifact, self.finished),
            self.executable,
        )

    def test_cli_reads_cargo_result_stream_from_stdin(self):
        records = "\n".join(
            [
                json.dumps(self.artifact),
                json.dumps(self.finished),
                "test result: ok. 1 passed",
            ]
        )
        with patch.object(Path, "cwd", return_value=self.root):
            result = run_cli(["artifact", str(self.target_dir)], records)
        self.assertEqual(result, (0, f"{self.executable}\n", ""))

    def test_refuses_missing_or_ambiguous_unit_artifact(self):
        for messages in [(), (self.artifact, self.artifact)]:
            with (
                self.subTest(messages=messages),
                self.assertRaisesRegex(ValueError, "exactly one"),
            ):
                self.select(*messages, self.finished)

    def test_refuses_incomplete_or_failed_build(self):
        for messages in [
            (),
            (self.finished | {"success": False},),
            (self.finished, self.finished),
        ]:
            with (
                self.subTest(messages=messages),
                self.assertRaisesRegex(ValueError, "build-finished"),
            ):
                self.select(self.artifact, *messages)

    def test_accepts_cargos_nested_release_build_output(self):
        directory = (
            self.target_dir
            / "release"
            / "build"
            / "commonsafe-core"
            / "example-build"
            / "out"
        )
        directory.mkdir(parents=True)
        executable = directory / "example-unit"
        executable.touch()
        artifact = self.artifact | {"executable": str(executable)}
        self.assertEqual(self.select(artifact, self.finished), executable)

    def test_artifact_outside_native_release_directory_does_not_enumerate_files(self):
        other_artifact = self.target_dir / "example-unit"
        with patch.object(coverage.os, "scandir") as entries:
            with self.assertRaisesRegex(ValueError, "outside"):
                self.select(
                    self.artifact | {"executable": str(other_artifact)}, self.finished
                )
        entries.assert_not_called()

    def test_refuses_a_relative_artifact_path(self):
        relative = self.executable.relative_to(self.target_dir)
        artifact = self.artifact | {"executable": str(relative)}
        with self.assertRaisesRegex(ValueError, "outside"):
            self.select(artifact, self.finished)

    def test_refuses_directory_where_artifact_should_be(self):
        directory = self.build_dir / "different-unit"
        directory.mkdir()
        artifact = self.artifact | {"executable": str(directory)}
        with self.assertRaisesRegex(ValueError, "missing"):
            self.select(artifact, self.finished)

    def test_refuses_missing_or_outside_executable(self):
        outside = self.root / "unrelated"
        outside.touch()
        link = self.build_dir / "link"
        link.symlink_to(outside)
        for executable in [outside, link, self.build_dir / "missing"]:
            with (
                self.subTest(executable=executable),
                self.assertRaisesRegex(ValueError, "outside"),
            ):
                self.select(
                    self.artifact | {"executable": str(executable)}, self.finished
                )


class LineSummaryTests(unittest.TestCase):
    def setUp(self):
        self.source = Path("fictional.rs").resolve()
        self.other_source = Path("another-fictional.rs").resolve()
        self.data = {
            "files": [
                {
                    "filename": str(self.source),
                    "summary": {"lines": {"count": 150, "covered": 149}},
                },
                {
                    "filename": str(self.other_source),
                    "summary": {"lines": {"count": 50, "covered": 0}},
                },
            ],
            "totals": {"lines": {"count": 200, "covered": 149}},
        }
        self.sources = {str(self.source), str(self.other_source)}
        self.report = {"type": "llvm.coverage.json.export", "data": [self.data]}

    def test_uses_aggregate_line_totals(self):
        self.assertEqual(
            coverage.line_summary(self.report, self.sources),
            "CommonSafe Rust unit line coverage: 149/200 (74.50%)\n"
            "LLVM reported 2 of 2 selected source files (0 unreported).",
        )

    def test_cli_reads_llvm_export_from_stdin(self):
        result = run_cli(
            ["summary", *sorted(map(str, self.sources))],
            json.dumps(self.report, indent=2),
        )
        self.assertEqual(
            result,
            (
                0,
                "CommonSafe Rust unit line coverage: 149/200 (74.50%)\n"
                "LLVM reported 2 of 2 selected source files (0 unreported).\n",
                "",
            ),
        )

    def test_cli_compares_report_paths_without_filesystem_lookups(self):
        args = ["summary", *sorted(self.sources)]
        with (
            patch.object(Path, "resolve") as resolve,
            patch.object(coverage.os, "scandir") as entries,
        ):
            result = run_cli(args, json.dumps(self.report))
        self.assertEqual(result[0], 0)
        self.assertIn("LLVM reported 2 of 2 selected source files", result[1])
        resolve.assert_not_called()
        entries.assert_not_called()

    def test_cli_refuses_malformed_stdin_without_output(self):
        args = ["summary", *sorted(map(str, self.sources))]
        status, output, errors = run_cli(args, "{")
        self.assertEqual(status, 1)
        self.assertEqual(output, "")
        self.assertIn("Unit coverage:", errors)

    def test_refuses_empty_duplicate_or_out_of_scope_records(self):
        for files in [[], self.data["files"] * 2, [{"filename": "unrelated.rs"}]]:
            with (
                self.subTest(files=files),
                self.assertRaisesRegex(ValueError, "source paths"),
            ):
                self.data["files"] = files
                coverage.line_summary(self.report, self.sources)

    def test_refuses_totals_inconsistent_with_file_summaries(self):
        for count, covered in [(200, 200), (201, 149)]:
            with self.subTest(count=count, covered=covered):
                self.data["totals"]["lines"] = {"count": count, "covered": covered}
                with self.assertRaisesRegex(ValueError, "do not match"):
                    coverage.line_summary(self.report, self.sources)

    def test_refuses_missing_or_invalid_file_line_summary(self):
        for summary in (
            None,
            {},
            {"lines": {"count": 50, "covered": 51}},
            {"lines": {"count": 50, "covered": False}},
        ):
            with self.subTest(summary=summary):
                self.data["files"][1]["summary"] = summary
                with self.assertRaisesRegex(ValueError, "per-file line counts"):
                    coverage.line_summary(self.report, self.sources)

    def test_accepts_a_file_with_no_mapped_lines(self):
        self.data["files"][1]["summary"]["lines"] = {"count": 0, "covered": 0}
        self.data["totals"]["lines"]["count"] = 150
        self.assertEqual(
            coverage.line_summary(self.report, self.sources),
            "CommonSafe Rust unit line coverage: 149/150 (99.33%)\n"
            "LLVM reported 2 of 2 selected source files (0 unreported).",
        )

    def test_cli_labels_a_selected_file_with_no_report_row(self):
        self.data["files"].pop()
        self.data["totals"]["lines"]["count"] = 150
        result = run_cli(
            ["summary", *sorted(map(str, self.sources))], json.dumps(self.report)
        )
        self.assertEqual(
            result,
            (
                0,
                "CommonSafe Rust unit line coverage: 149/150 (99.33%)\n"
                "LLVM reported 1 of 2 selected source files (1 unreported).\n",
                "",
            ),
        )

    def test_refuses_invalid_or_empty_totals(self):
        for count, covered in [(0, 0), (10, 11), (10, -1), (10, True), ("10", 2)]:
            with (
                self.subTest(count=count, covered=covered),
                self.assertRaisesRegex(ValueError, "line totals"),
            ):
                self.data["totals"]["lines"] = {"count": count, "covered": covered}
                coverage.line_summary(self.report, self.sources)


if __name__ == "__main__":
    unittest.main()
