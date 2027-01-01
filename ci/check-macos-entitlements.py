#!/usr/bin/env python3
"""Check an exported CommonSafe macOS bundle without launching it."""

import argparse
import plistlib
import re
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("bundle", type=Path)
parser.add_argument(
    "--team", help="Expected Apple TeamIdentifier for a distribution build"
)
args = parser.parse_args()

try:
    bundle = args.bundle.resolve(strict=True)
except OSError as error:
    parser.error(str(error))
if not bundle.is_dir():
    parser.error("Bundle must be an existing directory")

# Use an absolute path and terminate options before the bundle operand.
subprocess.run(
    ["/usr/bin/codesign", "--verify", "--strict", "--", str(bundle)], check=True
)
info = subprocess.run(
    ["/usr/bin/codesign", "-dv", "--verbose=4", "--", str(bundle)],
    check=True,
    capture_output=True,
    text=True,
).stderr
raw = subprocess.check_output(
    ["/usr/bin/codesign", "-d", "--entitlements", "-", "--", str(bundle)],
    stderr=subprocess.DEVNULL,
)
entitlements = plistlib.loads(raw) if raw.strip() else {}
for entitlement in (
    "com.apple.security.get-task-allow",
    "com.apple.security.cs.disable-library-validation",
    "com.apple.security.cs.allow-dyld-environment-variables",
    "com.apple.security.cs.disable-executable-page-protection",
    "com.apple.security.cs.allow-unsigned-executable-memory",
    "com.apple.security.cs.debugger",
):
    if entitlements.get(entitlement):
        raise SystemExit(f"Unexpected entitlement: {entitlement}")
if not re.search(r"flags=0x[0-9a-fA-F]+\([^)]*\bruntime\b", info):
    raise SystemExit("Hardened runtime flag is missing")
if args.team and f"TeamIdentifier={args.team}" not in info.splitlines():
    raise SystemExit("The signature TeamIdentifier does not match")
print("Signature flags and checked entitlements passed.")
