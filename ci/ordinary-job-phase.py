"""Report the observed phase of one completed ordinary Actions job from stdin."""

import json
import sys

PHASES = {
    "Prepare pinned Rust": "dependency preparation",
    "Prepare pinned Rust toolchain": "dependency preparation",
    "Prepare pinned Rust lint tools": "dependency preparation",
    "Prepare pinned Rust formatting and lint tools": "dependency preparation",
    "Prepare pinned iOS device and simulator targets": "dependency preparation",
    "Prepare locked dependencies and synthetic readers": "dependency preparation",
    "Test the fast-feedback entry point": "test execution",
    "Test lint suppression guard": "test execution",
    "Test local Clippy audit comparison helper": "test execution",
    "Verify fixture unlock and relock": "test execution",
    "Run release Rust regressions with independent fixture readers": "unknown (combined step)",
    "Run strict Linux lint and release regressions": "unknown (combined step)",
}


def unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError
    return fields


def completed(record):
    return (
        isinstance(record, dict)
        and record.get("status") == "completed"
        and isinstance(record.get("conclusion"), str)
    )


def phase(job):
    steps = job["steps"]
    outcome = job["conclusion"]
    if outcome == "success" and all(
        step["conclusion"] in ("success", "skipped") for step in steps
    ):
        return "no failure reported"
    runner = job.get("runner_id")
    if (
        outcome in ("cancelled", "timed_out")
        and not steps
        and isinstance(runner, int)
        and not isinstance(runner, bool)
        and runner == 0
        and job.get("runner_name") in ("", None)
    ):
        return "runner acquisition interrupted (no assignment recorded)"
    failures = [step for step in steps if step["conclusion"] == "failure"]
    if (
        outcome == "failure"
        and len(failures) == 1
        and all(
            step["conclusion"] in ("success", "skipped", "failure") for step in steps
        )
    ):
        return PHASES.get(failures[0]["name"], "unknown")
    return "unknown"


def main():
    try:
        job = json.load(sys.stdin, object_pairs_hook=unique_fields)
        if not completed(job) or not isinstance(job.get("steps"), list):
            raise ValueError
        for step in job["steps"]:
            if not completed(step) or not isinstance(step.get("name"), str):
                raise ValueError
    except ValueError:
        print("Expected one completed Actions job.", file=sys.stderr)
        return 2
    outcome = job["conclusion"]
    if outcome not in ("success", "failure", "cancelled", "timed_out"):
        outcome = "other"
    print(f"{outcome}: {phase(job)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
