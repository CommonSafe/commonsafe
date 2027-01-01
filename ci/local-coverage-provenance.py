"""Record local stock LLVM line coverage and declared scope from JSON on stdin."""

import argparse
import json
import re
import sys


def unique_object(pairs):
    fields = {}
    for name, value in pairs:
        if name in fields:
            raise ValueError("Duplicate JSON object field.")
        fields[name] = value
    return fields


def reject_nonstandard_number(_value):
    raise ValueError("Nonstandard JSON number.")


def required_text(value, field):
    if not isinstance(value, str) or not value.strip() or not value.isprintable():
        raise ValueError(f"{field} must be nonempty, single-line text.")
    return value


def declared_paths(scope):
    if not isinstance(scope, list) or not scope:
        raise ValueError("Supply a nonempty declared scope list.")
    paths = {required_text(path, "Declared path") for path in scope}
    if len(paths) != len(scope):
        raise ValueError("Declared scope contains duplicate paths.")
    return paths


def line_counts(summary):
    lines = summary.get("lines") if isinstance(summary, dict) else None
    if not isinstance(lines, dict):
        raise TypeError("Missing LLVM line counts.")
    covered, measured = lines.get("covered"), lines.get("count")
    if (
        type(covered) is not int
        or type(measured) is not int
        or not 0 <= covered <= measured
    ):
        raise ValueError("Invalid LLVM covered or measured line counts.")
    return covered, measured


def reported_files(report):
    if (
        not isinstance(report, dict)
        or report.get("type") != "llvm.coverage.json.export"
    ):
        raise ValueError("Expected an LLVM coverage export.")
    blocks = report.get("data")
    if (
        not isinstance(blocks, list)
        or len(blocks) != 1
        or not isinstance(blocks[0], dict)
    ):
        raise ValueError("Expected exactly one LLVM report block.")
    block = blocks[0]
    rows = block.get("files")
    if not isinstance(rows, list) or not rows:
        raise ValueError("LLVM report has no file rows.")
    files = {}
    for row in rows:
        if not isinstance(row, dict):
            raise TypeError("Invalid LLVM file row.")
        filename = required_text(row.get("filename"), "Reported path")
        if filename in files:
            raise ValueError("LLVM report contains duplicate file rows.")
        files[filename] = line_counts(row.get("summary"))
    covered, measured = line_counts(block.get("totals"))
    row_covered = sum(counts[0] for counts in files.values())
    row_measured = sum(counts[1] for counts in files.values())
    if (covered, measured) != (row_covered, row_measured):
        raise ValueError("LLVM line totals disagree with the file rows.")
    return files, covered, measured


def record_provenance(document):
    if not isinstance(document, dict):
        raise TypeError("Expected a provenance object.")
    commit = required_text(document.get("commit"), "Commit")
    if re.fullmatch(r"[0-9a-f]{40}", commit) is None:
        raise ValueError("Commit must be a full 40-character lowercase Git revision.")
    tool = required_text(document.get("tool"), "Tool")
    selection = required_text(document.get("test_selection"), "Test selection")
    scope = declared_paths(document.get("scope"))
    files, covered, measured = reported_files(document.get("report"))

    # Missing rows have unknown counts. A reported zero is a separate outcome.
    rows = []
    for path in sorted(scope | files.keys()):
        row_covered, row_measured = files.get(path, (None, None))
        rows.append(
            {
                "path": path,
                "declared": path in scope,
                "covered": row_covered,
                "measured": row_measured,
            }
        )

    return {
        "commit": commit,
        "tool": tool,
        "test_selection": selection,
        "reported_lines": {"covered": covered, "measured": measured},
        "reported_file_count": len(files),
        "declared_file_count": len(scope),
        "unreported_declared_count": len(scope - files.keys()),
        "files": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    try:
        document = json.load(
            sys.stdin,
            object_pairs_hook=unique_object,
            parse_constant=reject_nonstandard_number,
        )
        record = record_provenance(document)
    except (TypeError, ValueError) as error:
        parser.exit(1, f"Coverage provenance: {error}\n")
    print(json.dumps(record, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
