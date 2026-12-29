#!/usr/bin/env python3
"""Select a Cargo unit test artifact or summarize a scoped LLVM export."""

import argparse
import json
from pathlib import Path
import sys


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
        raise ValueError("expected exactly one commonsafe-core library unit test artifact")
    executable = artifacts[0]
    if (
        not executable.is_absolute()
        or not executable.resolve().is_relative_to(target_dir)
        or not executable.is_file()
    ):
        raise ValueError("unit test executable is missing or outside the fresh target directory")
    return executable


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
    filenames = [Path(record["filename"]).resolve() for record in data["files"]]
    if not filenames or len(filenames) != len(set(filenames)) or not set(filenames) <= sources:
        raise ValueError("coverage export has missing, duplicate or out-of-scope source paths")
    count, covered = line_counts(data.get("totals"), "line totals")
    if count == 0:
        raise ValueError("coverage export has empty line totals")

    file_count = file_covered = 0
    for record in data["files"]:
        record_count, record_covered = line_counts(record.get("summary"), "per-file line counts")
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
    artifact = commands.add_parser("artifact", description="Read Cargo JSON lines from standard input.")
    artifact.add_argument("target", type=Path)
    summary = commands.add_parser("summary", description="Read an LLVM coverage export from standard input.")
    summary.add_argument("sources", nargs="+", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "artifact":
            print(unit_artifact(sys.stdin, Path.cwd(), args.target.resolve()))
        else:
            print(line_summary(json.load(sys.stdin), {source.resolve() for source in args.sources}))
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        parser.exit(1, f"Unit coverage: {error}\n")


if __name__ == "__main__":
    main()
