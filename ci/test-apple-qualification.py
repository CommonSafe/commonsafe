"""Check the offline Apple entrypoint with isolated fictional commands."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check-apple-qualification.sh")


class AppleQualificationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.ci = self.root / "project" / "ci"
        self.ci.mkdir(parents=True)
        self.script = self.ci / SCRIPT.name
        if SCRIPT.exists():
            shutil.copyfile(SCRIPT, self.script)
        self.calls = self.root / "calls"
        self.toolchain_bin = self.root / "pinned toolchain" / "bin"
        self.toolchain_bin.mkdir(parents=True)
        self.stub(self.toolchain_bin / "cargo-clippy", "exit 0\n")
        self.stub(self.bin / "uname", "case \"$1\" in -s) echo Darwin ;; -m) echo \"${ARCH:-arm64}\" ;; *) exit 2 ;; esac\n")
        self.stub(self.bin / "swiftlint", 'echo "${STYLE_VERSION:-0.61.0}"\n')
        self.stub(self.bin / "rustup", 'if [ "$1" = which ]; then printf "%s\\n" "$TOOLCHAIN_BIN/cargo-clippy"; exit 0; fi\ncase "$PATH" in "$TOOLCHAIN_BIN":*) ;; *) exit 97 ;; esac\nprintf "%s\\n" "$*" >> "$CALLS"\ncase "$*" in *"${FAIL_TARGET:-never}"*) exit 19 ;; esac\n')
        self.stub(self.ci / "check-fast-feedback.sh", 'echo "portable $*" >> "$CALLS"\n')
        self.stub(self.ci / "check-swift-style.sh", 'echo "Swift style" >> "$CALLS"\n')

    @staticmethod
    def stub(path, body):
        path.write_text("#!/bin/sh\nset -eu\n" + body, encoding="utf-8")
        path.chmod(0o755)

    def run_candidate(self, **kwargs):
        env = dict(os.environ, PATH=f"{self.bin}:{os.environ['PATH']}", CALLS=str(self.calls), TOOLCHAIN_BIN=str(self.toolchain_bin), **kwargs)
        result = subprocess.run(["sh", str(self.script), "base"], check=False, env=env, capture_output=True, text=True)
        calls = self.calls.read_text().splitlines() if self.calls.exists() else []
        return result, calls

    def test_preserves_full_apple_checks(self):
        result, calls = self.run_candidate()
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual("portable portable base", calls[0])
        self.assertEqual(4, len(calls))
        self.assertIn("--target aarch64-apple-ios --lib --no-default-features --features mobile-created-vault -- -D warnings", calls[1])
        self.assertIn("--target aarch64-apple-ios-sim --lib --no-default-features --features mobile-created-vault -- -D warnings", calls[2])
        self.assertEqual("Swift style", calls[3])

    def test_failed_device_check_stops(self):
        result, calls = self.run_candidate(FAIL_TARGET="aarch64-apple-ios ")
        self.assertEqual(19, result.returncode)
        self.assertEqual(2, len(calls))

    def test_rejects_wrong_host_and_swiftlint(self):
        for options in ({"ARCH": "x86_64"}, {"STYLE_VERSION": "0.60.0"}):
            result, calls = self.run_candidate(**options)
            self.assertNotEqual(0, result.returncode)
            self.assertEqual([], calls)


if __name__ == "__main__":
    unittest.main()
