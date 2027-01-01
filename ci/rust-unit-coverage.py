#!/usr/bin/env python3
"""Select a Cargo unit test artifact or summarize a scoped LLVM export."""

import argparse
import json
import os
import sys
from pathlib import Path


def unit_artifact(messages, root, target_dir):
    crate = root / "crates/commonsafe-core"
    artifacts = []
    finished = []
    for line in messages:
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") == "build-finished":
            finished.append(message.get("success") is True)
        if message.get("reason") != "compiler-artifact":
            continue
        target = message["target"]
        if (
            message.get("manifest_path") == str(crate / "Cargo.toml")
            and target["name"] == "commonsafe_core"
            and target["src_path"] == str(crate / "src/lib.rs")
            and target["test"] is True
            and message["profile"]["test"] is True
            and message.get("executable")
        ):
            artifacts.append(Path(message["executable"]))
    if finished != [True]:
        raise ValueError("expected one successful Cargo build-finished message")
    if len(artifacts) != 1:
        raise ValueError(
            "expected exactly one commonsafe-core library unit test artifact"
        )
    return verified_build_artifact(artifacts[0], target_dir)


def verified_build_artifact(reported, target_dir):
    target_dir = target_dir.absolute()
    canonical_target = target_dir.resolve()
    error = "unit test executable is missing or outside the fresh target directory"
    for root in (target_dir, canonical_target):
        if reported.is_relative_to(root):
            relative = reported.relative_to(root)
            break
    else:
        raise ValueError(error)
    if (
        relative.parts[:1] != ("release",)
        or len(relative.parts) < 2
        or ".." in relative.parts
    ):
        raise ValueError(error)

    # Inspect the trusted build tree one directory at a time. The reported
    # components select matching entries; they are never opened as paths.
    directory = canonical_target
    for name in relative.parent.parts:
        with os.scandir(directory) as entries:
            match = next(
                (
                    entry
                    for entry in entries
                    if entry.name == name and entry.is_dir(follow_symlinks=False)
                ),
                None,
            )
        if match is None:
            raise ValueError(error)
        directory = Path(match.path)
    with os.scandir(directory) as entries:
        for entry in entries:
            if entry.name == relative.name and entry.is_file(follow_symlinks=False):
                return Path(entry.path)
    raise ValueError(error)


def line_counts(summary, label):
    lines = summary.get("lines") if isinstance(summary, dict) else None
    if not isinstance(lines, dict):
        raise ValueError(f"coverage export has invalid {label}")
    count, covered = lines.get("count"), lines.get("covered")
    if type(count) is not int or type(covered) is not int or not 0 <= covered <= count:
        raise ValueError(f"coverage export has invalid {label}")
    return count, covered


def line_summary(report, sources):
    if report["type"] != "llvm.coverage.json.export" or len(report["data"]) != 1:
        raise ValueError("expected one LLVM coverage export")
    data = report["data"][0]
    filenames = [record["filename"] for record in data["files"]]
    if any(not isinstance(filename, str) or not filename for filename in filenames):
        raise ValueError("coverage export has invalid source path names")
    if (
        not filenames
        or len(filenames) != len(set(filenames))
        or not set(filenames) <= sources
    ):
        raise ValueError(
            "coverage export has missing, duplicate or out-of-scope source paths"
        )
    count, covered = line_counts(data.get("totals"), "line totals")
    if count == 0:
        raise ValueError("coverage export has empty line totals")

    file_count = file_covered = 0
    for record in data["files"]:
        record_count, record_covered = line_counts(
            record.get("summary"), "per-file line counts"
        )
        file_count += record_count
        file_covered += record_covered
    if (count, covered) != (file_count, file_covered):
        raise ValueError("coverage export line totals do not match per-file summaries")
    reported = len(filenames)
    unreported = len(sources) - reported
    return (
        f"CommonSafe Rust unit line coverage: {covered:,}/{count:,} ({covered / count:.2%})\n"
        f"LLVM reported {reported:,} of {len(sources):,} selected source files "
        f"({unreported:,} unreported)."
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    artifact = commands.add_parser(
        "artifact", description="Read Cargo JSON lines from standard input."
    )
    artifact.add_argument("target", type=Path)
    summary = commands.add_parser(
        "summary", description="Read an LLVM coverage export from standard input."
    )
    summary.add_argument("sources", nargs="+")
    args = parser.parse_args()
    try:
        if args.command == "artifact":
            print(unit_artifact(sys.stdin, Path.cwd(), args.target))
        else:
            print(line_summary(json.load(sys.stdin), set(args.sources)))
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        parser.exit(1, f"Unit coverage: {error}\n")


if __name__ == "__main__":
    main()
