"""Render an offline, advisory build and test evidence matrix from JSON on stdin."""

import argparse
import json
import re
import sys
from datetime import datetime

PLATFORMS = ("macOS", "iPhone", "iPad", "Windows")
OUTCOMES = ("passed", "failed", "unverified")
DESTINATIONS = ("simulator", "physical", "hosted", "local")
CONTEXT_FIELDS = {"architecture", "destination"}
MATRIX_FIELDS = {"revision", "configuration", "records"}
RECORD_FIELDS = {
    "revision",
    "configuration",
    "platform",
    "build",
    "test",
    "timestamp",
    "evidence",
}


def validate_context(record):
    if "architecture" in record:
        architecture = record["architecture"]
        if not isinstance(architecture, str) or not re.fullmatch(
            r"[A-Za-z0-9][A-Za-z0-9_-]{0,31}", architecture
        ):
            raise ValueError("Use a short public architecture identifier.")
    if "destination" in record and record["destination"] not in DESTINATIONS:
        raise ValueError(
            "Use simulator, physical, hosted, or local as the destination."
        )


def checked_record(record, revision, configuration):
    if not isinstance(record, dict) or record.keys() - CONTEXT_FIELDS != RECORD_FIELDS:
        raise ValueError("Each record must have exactly the documented fields.")
    if record["revision"] != revision or record["configuration"] != configuration:
        raise ValueError(
            "Every record must match the matrix revision and configuration."
        )
    platform = record["platform"]
    if platform not in PLATFORMS:
        raise ValueError("Use macOS, iPhone, iPad, or Windows as the platform.")
    if any(record[field] not in OUTCOMES for field in ("build", "test")):
        raise ValueError(
            "Build and test outcomes must be passed, failed, or unverified."
        )

    validate_context(record)
    timestamp = record["timestamp"]
    try:
        parsed = datetime.strptime(timestamp, "%Y-%m-%dT%H:%M:%SZ")
    except (TypeError, ValueError):
        raise ValueError(
            "Use a UTC timestamp in YYYY-MM-DDTHH:MM:SSZ format."
        ) from None
    if timestamp != f"{parsed.isoformat(timespec='seconds')}Z":
        raise ValueError("Use a UTC timestamp in YYYY-MM-DDTHH:MM:SSZ format.")

    evidence = record["evidence"]
    if (
        not isinstance(evidence, str)
        or not evidence.strip()
        or not evidence.isprintable()
    ):
        raise ValueError("Supply a nonempty, single-line public evidence reference.")
    return platform


def render_matrix(document):
    if not isinstance(document, dict) or document.keys() != MATRIX_FIELDS:
        raise ValueError(
            "The matrix must contain revision, configuration, and records."
        )
    revision, configuration, records = (
        document[field] for field in ("revision", "configuration", "records")
    )
    if not isinstance(revision, str) or re.fullmatch(r"[0-9a-f]{40}", revision) is None:
        raise ValueError("Supply a full 40-character lowercase Git revision.")
    if configuration not in ("Debug", "Release"):
        raise ValueError("Use Debug or Release as the configuration.")
    if not isinstance(records, list):
        raise ValueError("Records must be a list.")

    by_platform = {}
    for record in records:
        platform = checked_record(record, revision, configuration)
        if by_platform.setdefault(platform, record) != record:
            raise ValueError(f"Conflicting records for {platform}.")

    lines = [f"Revision: {revision}", f"Configuration: {configuration}", ""]
    for platform in PLATFORMS:
        record = by_platform.get(platform)
        if record is None:
            lines.append(f"{platform}: build missing, test missing")
        else:
            lines.append(
                f"{platform}: build {record['build']}, test {record['test']} | "
                f"{record['timestamp']} | {record['evidence']} | "
                f"architecture {record.get('architecture', 'unspecified')}, "
                f"destination {record.get('destination', 'unspecified')}"
            )
    return "\n".join(lines)


def unique_fields(pairs):
    fields = {}
    for key, value in pairs:
        if key in fields:
            raise ValueError("An evidence object contains duplicate field names.")
        fields[key] = value
    return fields


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    try:
        print(render_matrix(json.load(sys.stdin, object_pairs_hook=unique_fields)))
    except ValueError as error:
        parser.exit(1, f"Invalid evidence matrix: {error}\n")


if __name__ == "__main__":
    main()
