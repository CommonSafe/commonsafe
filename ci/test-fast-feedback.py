"""Exercise the local fast-feedback entrypoint with fictional commands."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("check-fast-feedback.sh")


class FastFeedbackTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.calls = self.root / "invocations"
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.env = os.environ | {
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "CALLS": str(self.calls),
            "COMMONSAFE_FIXTURE_PYTHON": str(self.bin / "fixture-python"),
            "PYTHONPATH": "fictional-import-path",
        }
        self.stub(
            "git",
            """case "$1" in
  status) printf '%s' "${FICTIONAL_STATUS:-}" ;;
  rev-parse)
    if [ "$2" = HEAD ]; then printf '%040d\n' 1; else exit 99; fi ;;
  *) exit 99 ;;
esac
""",
        )
        log = """printf '%s %s\n' "${0##*/}" "$*" >> "$CALLS"
case "$*" in "${FAIL_CALL:-never}") exit 19 ;; esac
"""
        self.stub(
            "cargo",
            log
            + """if [ "$1" = test ]; then
  for reader in "$COMMONSAFE_AUTH_MIGRATION_FIXTURE_PYTHON" "$COMMONSAFE_BROWSER_FIXTURE_PYTHON" \
    "$COMMONSAFE_MERGE_FIXTURE_PYTHON" "$COMMONSAFE_IMPORT_FIXTURE_PYTHON" \
    "$COMMONSAFE_XLSX_FIXTURE_PYTHON" "$COMMONSAFE_ROTATION_FIXTURE_PYTHON"; do
    [ "$reader" = "$COMMONSAFE_FIXTURE_PYTHON" ] || exit 98
  done
  [ "$CARGO_NET_OFFLINE" = true ] && [ "$PYTHONDONTWRITEBYTECODE" = 1 ] || exit 98
  [ -z "${PYTHONPATH+x}" ] || exit 98
fi
""",
        )
        self.stub(
            "rustup",
            """[ "$1" = run ] && [ "$2" = 1.100.0 ] || exit 97
shift 2
exec "$@"
""",
        )
        self.stub("python3", log)
        self.stub(
            "fixture-python",
            log + 'if [ "$1" = --version ]; then echo "Python 3.13.9"; fi\n',
        )
        project = self.root / "project"
        (project / "ci").mkdir(parents=True)
        self.script = project / "ci" / SCRIPT.name
        self.script.write_bytes(SCRIPT.read_bytes())

    def stub(self, name, script):
        path = self.bin / name
        path.write_text("#!/bin/sh\nset -eu\n" + script, encoding="utf-8")
        path.chmod(0o755)

    def invoke(self, stage, **extra):
        return subprocess.run(
            ["sh", str(self.script), stage],
            cwd=self.root,
            env=self.env | extra,
            capture_output=True,
            text=True,
            check=False,
            timeout=8,
        )

    def commands(self):
        return self.calls.read_text(encoding="utf-8").splitlines()

    def test_quick_runs_existing_checks_without_lint_build_or_test(self):
        result = self.invoke("quick")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Quick checks passed", result.stdout)
        self.assertEqual(
            self.commands(),
            [
                "cargo fmt --all -- --check",
                "python3 -B ci/test-contributor-doc-links.py",
                "python3 -B ci/test-release-evidence-matrix.py",
                "python3 -B ci/test-layout-coverage.py",
                "python3 -B ci/check-contributor-doc-links.py",
                "python3 -B ci/check-rust-lint-inheritance.py",
            ],
        )

    def test_portable_runs_both_strict_lints_and_unfiltered_fixture_suite(self):
        result = self.invoke("portable")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Portable checks passed", result.stdout)
        self.assertEqual(
            self.commands(),
            [
                "fixture-python --version",
                "fixture-python -m pip check",
                "cargo clippy --offline --locked --all-targets --all-features -- -D warnings",
                "cargo clippy --offline --locked --all-features --lib --bins -- -D clippy::multiple_unsafe_ops_per_block -D warnings",
                "cargo test --offline --release --locked --all-targets --all-features",
            ],
        )

    def test_exact_failed_check_status_stops_before_expensive_commands(self):
        result = self.invoke("quick", FAIL_CALL="-B ci/check-contributor-doc-links.py")
        self.assertEqual(result.returncode, 19)
        self.assertIn("Failed: Contributor links (exit 19)", result.stderr)
        self.assertTrue(self.commands()[-1].endswith("check-contributor-doc-links.py"))

    def test_failed_layout_coverage_tests_stop_quick_checks(self):
        result = self.invoke("quick", FAIL_CALL="-B ci/test-layout-coverage.py")
        self.assertEqual(result.returncode, 19)
        self.assertIn("Failed: Layout coverage helper tests (exit 19)", result.stderr)
        self.assertEqual(self.commands()[-1], "python3 -B ci/test-layout-coverage.py")

    def test_failed_portable_lint_does_not_run_regressions(self):
        lint = "clippy --offline --locked --all-targets --all-features -- -D warnings"
        result = self.invoke("portable", FAIL_CALL=lint)
        self.assertEqual(result.returncode, 19)
        self.assertIn("Failed: Strict Rust lint (exit 19)", result.stderr)
        self.assertEqual(self.commands()[-1], "cargo " + lint)

    def test_missing_reader_environment_is_not_a_pass(self):
        result = self.invoke("portable", COMMONSAFE_FIXTURE_PYTHON="")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("fixture environment", result.stderr)
        self.assertNotIn("Portable checks passed", result.stdout)
        self.assertFalse(self.calls.exists())

    def test_dirty_checkout_stops_before_validation(self):
        result = self.invoke("portable", FICTIONAL_STATUS=" M fictional.txt")
        self.assertEqual(result.returncode, 2)
        self.assertIn("Use a clean checkout", result.stderr)
        self.assertFalse(self.calls.exists())


if __name__ == "__main__":
    unittest.main()
