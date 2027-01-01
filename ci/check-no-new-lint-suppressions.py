"""Conservative review gate for newly introduced first-party source lint exceptions.

This guard complements, not replaces, complete lint and independent diff review.
It compares directive multiplicities within each path (not individual item scopes);
moves or changes within an existing attribute still need independent review.
"""

import argparse
import re
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import PurePosixPath

RUST_ATTRIBUTE = re.compile(
    r"#\s*!?\s*\[\s*(?:allow|expect|cfg_attr)\s*\(.*?\)\s*\]",
    re.DOTALL,
)
RUST_SUPPRESSION = re.compile(r"\b(?:allow|expect)\s*\(|\bignore\b")
RUST_IGNORE = re.compile(r'#\s*\[\s*ignore(?:\s*=\s*"(?:\\.|[^"\\])*")?\s*\]')
SWIFT_DISABLE = re.compile(
    r"//\s*swiftlint:disable(?::(?:next|previous|this))?\b[^\r\n]*"
)
COMMIT = re.compile(r"[0-9a-f]{40}")


def directives(path, source):
    if path.endswith(".rs"):
        matches = [
            m.group()
            for m in RUST_ATTRIBUTE.finditer(source)
            if RUST_SUPPRESSION.search(m.group())
        ] + [m.group() for m in RUST_IGNORE.finditer(source)]
    elif path.endswith(".swift"):
        matches = (m.group() for m in SWIFT_DISABLE.finditer(source))
    else:
        return Counter()
    return Counter(re.sub(r"\s+", "", match) for match in matches)


LEVELS = {"allow": 0, "warn": 1, "deny": 2, "forbid": 3}


def manifest_lints(source):
    document = tomllib.loads(source)
    entries = {}
    local = document.get("lints", {})
    for scope, table in (
        ("workspace", document.get("workspace", {}).get("lints", {})),
        ("local", local),
    ):
        for namespace, rules in table.items():
            if namespace == "workspace" and scope == "local":
                continue
            if not isinstance(rules, dict):
                raise ValueError("Invalid lint rule table")
            for name, value in rules.items():
                if isinstance(value, str):
                    level, priority = value, 0
                elif isinstance(value, dict):
                    level, priority = value.get("level"), value.get("priority", 0)
                else:
                    raise ValueError("Invalid lint configuration")
                if (
                    not isinstance(level, str)
                    or level not in LEVELS
                    or type(priority) is not int
                ):
                    raise ValueError("Invalid lint level or priority")
                entries[(scope, namespace, name)] = (LEVELS[level], priority)
    return entries, local.get("workspace") is True


def manifest_regressions(before, after):
    previous, inherited_before = manifest_lints(before)
    current, inherited_after = manifest_lints(after)
    failures = Counter()
    if inherited_before and not inherited_after:
        failures[("workspace inheritance", "removed")] += 1
    for key, (old_level, old_priority) in previous.items():
        if key not in current:
            if old_level > LEVELS["allow"]:
                failures[(key, "removed")] += 1
            continue
        level, priority = current[key]
        if level < old_level:
            failures[(key, "lowered")] += 1
        if priority != old_priority:
            failures[(key, "priority changed")] += 1
    for key, (level, _priority) in current.items():
        if key not in previous and level == LEVELS["allow"]:
            failures[(key, "new allow")] += 1
    return failures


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
    entries = (
        git(
            "diff",
            "--name-status",
            "-z",
            "--no-renames",
            "--diff-filter=AMDT",
            base,
            head,
            "--",
            "*.rs",
            "*.swift",
            "*Cargo.toml",
        )
        .decode("utf-8")
        .split("\0")
    )
    if entries[-1:] != [""] or len(entries[:-1]) % 2:
        raise ValueError("Unexpected changed-path record")
    failures = []
    records = entries[:-1]
    for status, path in zip(records[::2], records[1::2], strict=True):
        # Vendor provenance and changes are handled in a separate review.
        if PurePosixPath(path).parts[0] == "vendor":
            continue
        manifest = PurePosixPath(path).name == "Cargo.toml"
        if status == "D" and not manifest:
            continue
        if status not in ("A", "M", "D"):
            raise ValueError("Source type changed; independent review required")
        before = "" if status == "A" else git("show", f"{base}:{path}").decode("utf-8")
        after = "" if status == "D" else git("show", f"{head}:{path}").decode("utf-8")
        changes = (
            manifest_regressions(before, after)
            if manifest
            else added_directives(path, before, after)
        )
        count = sum(changes.values())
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
            print(
                f"{path}: {count} new lint/skip exception(s) or weakened manifest rule(s)",
                file=sys.stderr,
            )
        print(
            "Independent review required; no new lint/skip exceptions or weakened Cargo lint rules accepted.",
            file=sys.stderr,
        )
        return 1
    print(
        "No new first-party source lint/skip exceptions or weakened Cargo lint rules found."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
