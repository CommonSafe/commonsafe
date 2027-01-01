"""Test the Apple build wrapper with fictional tools, without Xcode or Rust."""

import os
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("build-codeql-swift.sh")
BUILD = r"""
case "$*" in
  *CommonsafeMac*) side=mac; status=$MAC ;;
  *CommonsafeMobile*) side=ios; status=$IOS ;;
  *) exit 100 ;;
esac
printf '%s\n' "$@" >> "$OUT/$side.args"
if [ "$BLOCK" = yes ]; then
    echo "$$" > "$OUT/$side.pid"
    exec sleep 10
fi
: > "$OUT/$side.done"
exit "$status"
"""


class AppleBuildTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.stub("uname", 'echo "$HOST_ARCH"')
        self.stub(
            "rustup",
            "echo aarch64-apple-darwin; echo x86_64-apple-darwin; echo aarch64-apple-ios",
        )
        self.stub("xcodebuild", BUILD)

    def stub(self, name, body):
        path = self.root / name
        path.write_text("#!/bin/sh\nset -eu\n" + body + "\n")
        path.chmod(0o700)

    def launch(self, out, host="arm64", mac=0, ios=0, block="no"):
        env = {
            "PATH": f"{self.root}:/usr/bin:/bin",
            "HOST_ARCH": host,
            "OUT": str(out),
            "MAC": str(mac),
            "IOS": str(ios),
            "BLOCK": block,
        }
        return subprocess.Popen(["/bin/bash", SCRIPT, out], env=env)

    def check_build(self, out, side, scheme, platform, arch):
        self.assertTrue((out / f"{side}.done").is_file(), f"{scheme} did not finish")
        self.assertEqual(
            (out / f"{side}.args").read_text().splitlines(),
            [
                "-project",
                str(SCRIPT.parents[1] / "apple/Commonsafe.xcodeproj"),
                "-configuration",
                "Release",
                "CODE_SIGNING_ALLOWED=NO",
                "CODE_SIGNING_REQUIRED=NO",
                "COMPILATION_CACHE_ENABLE_CACHING=NO",
                "SWIFT_ENABLE_COMPILE_CACHE=NO",
                "SWIFT_USE_INTEGRATED_DRIVER=NO",
                "-scheme",
                scheme,
                "-destination",
                f"generic/platform={platform}",
                "-derivedDataPath",
                str(out / side),
                f"ARCHS={arch}",
                "ONLY_ACTIVE_ARCH=YES",
                "build",
            ],
        )

    def test_both_builds_finish_and_failures_propagate(self):
        for host in ("arm64", "x86_64"):
            for mac, ios, expected in ((0, 0, 0), (1, 0, 1), (0, 2, 2), (3, 4, 4)):
                with self.subTest(host=host, mac=mac, ios=ios):
                    out = self.root / f"build {host}-{mac}-{ios}"
                    with self.launch(out, host, mac, ios) as wrapper:
                        self.assertEqual(wrapper.wait(timeout=5), expected)
                    self.check_build(out, "mac", "CommonsafeMac", "macOS", host)
                    self.check_build(out, "ios", "CommonsafeMobile", "iOS", "arm64")

    def test_term_reaps_both_concurrent_direct_children(self):
        out = self.root / "cancel"
        paths = [out / "mac.pid", out / "ios.pid"]
        with self.launch(out, block="yes") as wrapper:
            try:
                deadline = time.monotonic() + 5
                while not all(p.exists() and p.stat().st_size for p in paths):
                    self.assertIsNone(
                        wrapper.poll(), "wrapper exited before both builds started"
                    )
                    self.assertLess(
                        time.monotonic(), deadline, "builds did not overlap"
                    )
                    time.sleep(0.02)
                pids = [int(p.read_text()) for p in paths]
            finally:
                wrapper.terminate()
                status = wrapper.wait(timeout=3)
        self.assertEqual(status, 143)
        self.assertNotEqual(pids[0], pids[1])
        for pid in pids:
            with self.assertRaises(ProcessLookupError, msg=f"child {pid} survived"):
                os.kill(pid, 0)


if __name__ == "__main__":
    unittest.main()
