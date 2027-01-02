"""Local macOS summary for the six fictional check-layout.sh suites only."""

import json
import os
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

APPLE = Path(__file__).resolve().parents[1]
SYNTHETIC = ("-D", "COMMONSAFE_SYNTHETIC_EDITOR")
# Keep the inputs explicit even if check-layout.sh grows more suites.
SUITES = (
    (("MobileEntryRow",), "MobileEntryRowHeadless", ()),
    (("MobileSearchFieldChrome",), "MobileSearchFieldChromeHeadless", ()),
    (("MobileWorkspaceWidth",), "MobileWorkspaceWidthHeadless", ()),
    (
        ("DesktopWorkspaceLayout", "DesktopPalette"),
        "DesktopWorkspaceLayoutHeadless",
        (),
    ),
    (("ImportPresentation",), "ImportLayoutHeadless", SYNTHETIC),
    (("CheckupPresentation",), "CheckupPresentationHeadless", SYNTHETIC),
)


def measure(build):
    objects, profiles, components, harnesses = [], [], set(), set()
    for views, test, flags in SUITES:
        sources = tuple(APPLE / "App" / f"{view}.swift" for view in views)
        harness = APPLE / "Tests" / f"{test}.swift"
        for source in (*sources, harness):
            if source.resolve(strict=True) != source:
                raise SystemExit(f"Unexpected layout source link: {source}")
        components.update(sources)
        harnesses.add(harness)
        binary = build / test
        profile = build / f"{test}.profraw"
        subprocess.run(
            [
                "xcrun",
                "--sdk",
                "macosx",
                "swiftc",
                "-swift-version",
                "6",
                "-strict-concurrency=complete",
                "-warnings-as-errors",
                "-module-cache-path",
                build / "modules",
                "-Onone",
                "-profile-generate",
                "-profile-coverage-mapping",
                *flags,
                *sources,
                harness,
                "-o",
                binary,
            ],
            check=True,
        )
        subprocess.run(
            [binary],
            check=True,
            stdout=subprocess.DEVNULL,
            env=dict(os.environ, LLVM_PROFILE_FILE=str(profile)),
        )
        profiles.append(profile)
        if objects:
            objects.append("-object")
        objects.append(binary)

    merged = build / "layout.profdata"
    subprocess.run(
        ["xcrun", "llvm-profdata", "merge", "-sparse", *profiles, "-o", merged],
        check=True,
    )
    result = subprocess.check_output(
        [
            "xcrun",
            "llvm-cov",
            "export",
            "-summary-only",
            *objects,
            f"-instr-profile={merged}",
        ]
    )
    (data,) = json.loads(result)["data"]
    return summarize(data["files"], components, harnesses)


def valid_counts(row):
    if not isinstance(row, dict):
        return False
    total, hit = row.get("count"), row.get("covered")
    return type(total) is int and type(hit) is int and total > 0 and 0 <= hit <= total


def summarize(files, components, harnesses):
    summaries = {Path(row["filename"]): row["summary"] for row in files}
    if (
        len(components) != 7
        or len(harnesses) != 6
        or len(files) != 13
        or len(summaries) != 13
        or summaries.keys() != components | harnesses
    ):
        raise SystemExit(
            "Expected exactly seven distinct layout source files and six harnesses"
        )
    counts = []
    for metric in ("regions", "functions", "lines"):
        rows = [summaries[source].get(metric) for source in components]
        if not all(valid_counts(row) for row in rows):
            raise SystemExit(f"Invalid layout {metric} summary")
        hit = sum(row["covered"] for row in rows)
        total = sum(row["count"] for row in rows)
        counts.append(f"{metric} {hit}/{total}")
    return ", ".join(counts)


def stop(signum, _frame):
    raise SystemExit(128 + signum)


if __name__ == "__main__":
    if len(sys.argv) != 1:
        raise SystemExit("Usage: python3 apple/scripts/layout-coverage.py")
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, stop)
    with tempfile.TemporaryDirectory(prefix="commonsafe-layout-") as directory:
        build_dir = Path(directory).resolve()
        try:
            summary = measure(build_dir)
        except subprocess.CalledProcessError as error:
            print(error, file=sys.stderr)
            raise SystemExit(error.returncode if error.returncode > 0 else 1) from None
    print("macOS SwiftUI · six fictional layout suites only · LLVM mapped", summary)
