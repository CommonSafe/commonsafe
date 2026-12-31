"""Exercise the offline diagnostic with fictional Actions metadata."""

import json
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("ordinary-job-phase.py")


def run_cli(payload):
    return subprocess.run(
        [sys.executable, "-B", str(SCRIPT)],
        input=payload,
        text=True,
        capture_output=True,
        timeout=10,
        check=False,
    )


def failed(name):
    return {"name": name, "status": "completed", "conclusion": "failure"}


class OrdinaryJobPhaseTest(unittest.TestCase):
    def report(self, steps, conclusion="failure", **extra):
        job = dict(status="completed", conclusion=conclusion, steps=steps, **extra)
        result = run_cli(json.dumps(job))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        return result.stdout

    def test_interrupted_before_assignment(self):
        for outcome in ("cancelled", "timed_out"):
            self.assertEqual(
                self.report([], outcome, runner_id=0),
                f"{outcome}: runner acquisition interrupted (no assignment recorded)\n",
            )
            self.assertIn("unknown", self.report([], outcome))
            self.assertIn("unknown", self.report([], outcome, runner_id=42))
            self.assertIn("unknown", self.report([], outcome, runner_id=False))
            self.assertIn(
                "unknown", self.report([], outcome, runner_id=0, runner_name="assigned")
            )
            self.assertIn(
                "unknown", self.report([failed("Build")], outcome, runner_id=0)
            )

    def test_distinct_preparation_and_test_steps(self):
        prepare = failed("Prepare locked dependencies and synthetic readers")
        self.assertEqual(self.report([prepare]), "failure: dependency preparation\n")
        steps = [
            prepare | {"conclusion": "success"},
            failed("Test the fast-feedback entry point"),
        ]
        first = self.report(steps)
        self.assertEqual(first, "failure: test execution\n")
        self.assertEqual(first, self.report(steps))

    def test_combined_steps_are_ambiguous(self):
        for name in (
            "Run release Rust regressions with independent fixture readers",
            "Run strict Linux lint and release regressions",
        ):
            self.assertIn("unknown (combined step)", self.report([failed(name)]))

    def test_no_guessing_from_partial_or_conflicting_evidence(self):
        step = failed("Prepare pinned Rust")
        for steps in (
            [],
            [step, step],
            [step | {"conclusion": "skipped"}],
            [failed("other")],
        ):
            self.assertEqual(self.report(steps), "failure: unknown\n")
        self.assertEqual(self.report([], "success"), "success: no failure reported\n")
        self.assertEqual(self.report([step], "success"), "success: unknown\n")
        interrupted = step | {"conclusion": "cancelled"}
        self.assertEqual(self.report([step, interrupted]), "failure: unknown\n")

    def test_invalid_records_fail_without_echoing_input(self):
        for raw in (
            '{"status":"completed","conclusion":"success","steps":[],"steps":[]}',
            '["unrelated"]',
            '{"status":"in_progress","conclusion":"failure","steps":[]}',
            '{"status":"completed","conclusion":"failure","steps":[null]}',
        ):
            result = run_cli(raw)
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, "")
            self.assertEqual(result.stderr, "Expected one completed Actions job.\n")


if __name__ == "__main__":
    unittest.main()
