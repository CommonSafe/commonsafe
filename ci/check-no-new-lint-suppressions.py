"""Conservative review gate for newly introduced first-party source lint exceptions.

This guard complements, not replaces, complete lint and independent diff review.
It compares directive multiplicities within each path (not individual item scopes);
moves or changes within an existing attribute still need independent review.
"""
from collections import Counter
from pathlib import PurePosixPath
import argparse
import re
import subprocess
import sys

RUST_ATTRIBUTE = re.compile(
    r"#\s*!?\s*\[\s*(?:allow|expect|cfg_attr)\s*\(.*?\)\s*\]",
    re.DOTALL,
)
RUST_SUPPRESSION = re.compile(r"\b(?:allow|expect)\s*\(")
SWIFT_DISABLE = re.compile(
    r"//\s*swiftlint:disable(?::(?:next|previous|this))?\b[^\r\n]*"
)
COMMIT = re.compile(r"[0-9a-f]{40}")


def directives(path, source):
    if path.endswith(".rs"):
        matches = (
            m.group() for m in RUST_ATTRIBUTE.finditer(source)
            if RUST_SUPPRESSION.search(m.group())
        )
    elif path.endswith(".swift"):
        matches = (m.group() for m in SWIFT_DISABLE.finditer(source))
    else:
        return Counter()
    return Counter(re.sub(r"\s+", "", match) for match in matches)


def added_directives(path, before, after):
    return directives(path, after) - directives(path, before)


def git(*args):
    return subprocess.check_output(["git", *args])


def commit_exists(revision):
    if not COMMIT.fullmatch(revision):
        raise ValueError("Expected an exact commit SHA")
    git("rev-parse", "--verify", revision + "^{commit}")


def compare(base, head):
    commit_exists(base)
    commit_exists(head)
    entries = git(
        "diff", "--name-status", "-z", "--no-renames", "--diff-filter=AMDT",
        base, head, "--", "*.rs", "*.swift"
    ).decode("utf-8").split("\0")
    if entries[-1:] != [""] or len(entries[:-1]) % 2:
        raise ValueError("Unexpected changed-path record")
    failures = []
    for status, path in zip(entries[::2], entries[1::2]):
        # Vendor provenance and changes are handled in a separate review.
        if PurePosixPath(path).parts[0] == "vendor" or status == "D":
            continue
        if status not in ("A", "M"):
            raise ValueError("Source type changed; independent review required")
        before = "" if status == "A" else git("show", f"{base}:{path}").decode("utf-8")
        after = git("show", f"{head}:{path}").decode("utf-8")
        count = sum(added_directives(path, before, after).values())
        if count:
            failures.append((path, count))
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--head", required=True)
    args = parser.parse_args()
    try:
        failures = compare(args.base, args.head)
    except (ValueError, UnicodeError, subprocess.CalledProcessError):
        print("Lint suppression comparison could not be verified.", file=sys.stderr)
        return 2
    if failures:
        for path, count in failures:
            print(f"{path}: {count} new source lint exception(s)", file=sys.stderr)
        print("Independent review required; no new source lint suppressions accepted.", file=sys.stderr)
        return 1
    print("No new first-party Rust or Swift source lint suppressions found.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
