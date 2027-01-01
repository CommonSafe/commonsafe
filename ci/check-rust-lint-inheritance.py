#!/usr/bin/env python3
"""Reject first-party workspace crates that do not inherit the shared Rust lints."""

import json
import pathlib
import subprocess
import sys
import tomllib

root = pathlib.Path(__file__).resolve().parents[1]
metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=root,
        text=True,
    )
)
members = set(metadata["workspace_members"])
failures = []
for package in metadata["packages"]:
    if package["id"] not in members:
        continue
    manifest_path = pathlib.Path(package["manifest_path"])
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("lints", {}).get("workspace") is not True:
        failures.append(package["name"])
if failures:
    print(
        "Missing workspace lint inheritance: " + ", ".join(sorted(failures)),
        file=sys.stderr,
    )
    raise SystemExit(1)
print(f"Verified shared lint inheritance for {len(members)} workspace crate(s).")
