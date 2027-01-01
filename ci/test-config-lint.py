"""Exercise the config checker in a disposable repository of ordinary inputs."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from shutil import copyfile

CI = Path(__file__).resolve().parent
BUILD_INPUTS = {
    "settings.yml": "name: example\nactive: true\n",
    "settings.toml": 'name = "example"\n',
    "settings.json": '{"name": "example"}\n',
    "settings.xml": "<settings/>\n",
    "CMakeLists.txt": "cmake_minimum_required(VERSION 3.25)\nproject(example NONE)\n",
}


class ConfigurationLintTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.git("init", "-q")
        (self.root / "ci").mkdir()
        for name in (
            "check-config.py",
            "config-lint.json",
            "config-lint.yml",
            "requirements-config-lint.txt",
        ):
            copyfile(CI / name, self.root / "ci" / name)
        for name, value in BUILD_INPUTS.items():
            (self.root / name).write_text(value, encoding="utf-8")
        self.git("add", ".")

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True)

    def run_checker(self):
        return subprocess.run(
            [sys.executable, "-I", "ci/check-config.py"],
            cwd=self.root,
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )

    def assert_rejected(self, filename, value, expected):
        (self.root / filename).write_text(value, encoding="utf-8")
        result = self.run_checker()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(expected, result.stdout)

    def test_clean_configuration(self):
        result = self.run_checker()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        for name in ("YAML", "TOML", "JSON", "XML", "CMake"):
            self.assertIn(f"{name}:", result.stdout)

    def test_duplicate_yaml_key(self):
        self.assert_rejected(
            "settings.yml", "name: first\nname: second\n", "YAML: 1 passed, 1 failed"
        )

    def test_invalid_toml(self):
        self.assert_rejected("settings.toml", "name =\n", "TOML: 0 passed, 1 failed")

    def test_duplicate_json_key(self):
        self.assert_rejected(
            "settings.json", '{"name":"one","name":"two"}\n', "JSON: 1 passed, 1 failed"
        )

    def test_unclosed_xml(self):
        self.assert_rejected("settings.xml", "<settings>\n", "XML: 0 passed, 1 failed")

    def test_cmake_indentation(self):
        self.assert_rejected(
            "CMakeLists.txt",
            "cmake_minimum_required(VERSION 3.25)\nproject(example NONE)\nif(TRUE)\n  message(STATUS example)\nendif()\n",
            "CMake: 0 passed, 1 failed",
        )

    def test_missing_tracked_input(self):
        (self.root / "settings.toml").unlink()
        result = self.run_checker()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("TOML: 0 passed, 1 failed", result.stdout)


if __name__ == "__main__":
    unittest.main()
