"""Compare two reviewer-generated Mac Cargo JSONL audit logs without running tools."""

import argparse
from collections import Counter
import json
from pathlib import Path
import posixpath
import sys

RULES = frozenset(
    (
        "allow_attributes",
        "allow_attributes_without_reason",
        "arithmetic_side_effects",
        "cast_possible_truncation",
        "cast_possible_wrap",
        "cast_sign_loss",
        "expect_used",
        "indexing_slicing",
        "let_underscore_must_use",
        "map_err_ignore",
        "multiple_unsafe_ops_per_block",
        "string_slice",
        "unnecessary_safety_doc",
        "unwrap_in_result",
        "unwrap_used",
    )
)


def source_path(path):
    """Return the repo-relative path used to match the reviewer's changed files."""
    if not isinstance(path, str) or not path or "\\" in path or not path.isprintable():
        raise ValueError
    normalized = posixpath.normpath(path)
    if normalized in {".", ".."} or normalized.startswith(("/", "../")):
        raise ValueError
    return normalized


def warning_sites(lines):
    """Return unique (rule, path, line, column) tuples from a completed audit."""
    sites = set()
    finished = False
    for line in lines:
        record = json.loads(line)
        if finished or not isinstance(record, dict):
            raise ValueError
        reason = record.get("reason")
        if reason == "build-finished":
            if record.get("success") is not True:
                raise ValueError
            finished = True
        elif reason == "compiler-message":
            message = record["message"]
            code = message["code"]["code"]
            if message.get("level") != "warning" or not code.startswith("clippy::"):
                raise ValueError
            rule = code.removeprefix("clippy::")
            if rule not in RULES:
                raise ValueError
            primary = [span for span in message["spans"] if span["is_primary"] is True]
            if not primary:
                raise ValueError
            for span in primary:
                row, column = span["line_start"], span["column_start"]
                if type(row) is not int or type(column) is not int or min(row, column) < 1:
                    raise ValueError
                sites.add((rule, source_path(span["file_name"]), row, column))
        elif reason not in {"compiler-artifact", "build-script-executed"}:
            raise ValueError
    if not finished:
        raise ValueError
    return sites


def compare(before, after, touched):
    old_counts = Counter(rule for rule, *_ in before)
    new_counts = Counter(rule for rule, *_ in after)
    increases = {
        rule: (old_counts[rule], new_counts[rule])
        for rule in sorted(RULES)
        if new_counts[rule] > old_counts[rule]
    }
    new_touched = sorted(site for site in after - before if site[1] in touched)
    return increases, new_touched


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--touched", required=True, nargs="*", metavar="REPO_PATH")
    args = parser.parse_args(argv)
    try:
        logs = []
        for path in (args.baseline, args.candidate):
            if path.suffix != ".jsonl" or path.is_symlink() or not path.is_file():
                raise ValueError
            with path.open(encoding="utf-8") as log:
                logs.append(warning_sites(log))
        touched = {source_path(path) for path in args.touched}
        increases, new_touched = compare(*logs, touched)
    except (AttributeError, KeyError, OSError, TypeError, ValueError):
        print("Invalid or incomplete audit input. Stop for manual review.", file=sys.stderr)
        return 2

    print(f"Audit sites: {len(logs[0])} -> {len(logs[1])}")
    for rule, (old, new) in increases.items():
        print(f"Increased rule: {rule} ({old} -> {new})")
    for rule, path, row, column in new_touched:
        print(f"Review touched-file site: {path}:{row}:{column} ({rule})")
    print("Independent review required.")
    return int(bool(increases or new_touched))


if __name__ == "__main__":
    sys.exit(main())
