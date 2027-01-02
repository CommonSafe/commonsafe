"""Reject zero-test or incomplete hosted XCTest success reports."""

import json
import sys


def verify(summary: dict, expected: int) -> None:
    if (
        expected <= 0
        or summary.get("passedTests") != expected
        or any(
            summary.get(key) != 0
            for key in ("failedTests", "skippedTests", "expectedFailures")
        )
    ):
        raise ValueError(
            f"Expected {expected} actual passing tests with no failures or skips"
        )
    print(f"PASS {expected} actual native tests, no failures or skips")


if __name__ == "__main__":
    verify(json.load(sys.stdin), int(sys.argv[1]))
