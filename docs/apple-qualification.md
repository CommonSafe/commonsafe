# Local Apple qualification prototype

The Apple Silicon entrypoint is `./ci/check-apple-qualification.sh BASE_SHA`.
It requires the pinned Rust 1.100.0 toolchain, both arm64 iOS targets, pinned
SwiftLint 0.61.0, pre-provisioned locked Cargo dependencies, and the existing
pinned Python 3.13.9 fictional fixture environment (`COMMONSAFE_FIXTURE_PYTHON`).
The current live CI workflow is not changed.

The script runs the complete host-selected portable entrypoint on macOS,
including the 219 passing Rust tests observed on the current baseline, with
all six independent reader hooks. Then it checks strict Rust linting for the
device and simulator targets separately, and the existing Swift style script.
The baseline Linux suite is a distinct 89-test suite, not a replacement.

This is ordinary platform qualification, not full device runtime, release
qualification or a CodeQL extraction result. Security scans remain independent.
`python3 -B ci/test-apple-qualification.py` tests the orchestration using
fictional stubs, including rejection of a mismatched host or SwiftLint release
and stopping on a failed device check.
