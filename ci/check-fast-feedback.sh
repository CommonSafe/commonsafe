#!/bin/sh
# Local clean-sheet validation candidate. Existing CI does not call this.
set -eu

if [ "$#" -ne 2 ] || { [ "$1" != quick ] && [ "$1" != portable ]; }; then
    printf 'Usage: %s {quick|portable} BASE_SHA\n' "$0" >&2
    exit 2
fi

stage=$1
base=$2
cd "$(dirname "$0")/.."
status=$(git status --porcelain)
if [ -n "$status" ]; then
    printf 'Use a clean checkout so the checks and lint comparison cover the same commit.\n' >&2
    exit 2
fi
head=$(git rev-parse HEAD)
export CARGO_NET_OFFLINE=true PYTHONDONTWRITEBYTECODE=1
unset PYTHONPATH

run_check() {
    label=$1
    shift
    printf 'Running: %s\n' "$label"
    if "$@"; then
        printf 'Passed: %s\n' "$label"
    else
        result=$?
        printf 'Failed: %s (exit %s)\n' "$label" "$result" >&2
        exit "$result"
    fi
}

printf 'Local %s checks on %s at %s\n' "$stage" "$(uname -sm)" "$head"
run_check 'Rust formatting' rustup run 1.100.0 cargo fmt --all -- --check
run_check 'Local helper tests' sh ci/test-local-helpers.sh
run_check 'Contributor links' python3 -B ci/check-contributor-doc-links.py
run_check 'Lint guard tests' python3 -B ci/test-no-new-lint-suppressions.py
run_check 'No new lint suppressions' python3 -B ci/check-no-new-lint-suppressions.py --base "$base" --head "$head"
run_check 'Rust lint inheritance' rustup run 1.100.0 python3 -B ci/check-rust-lint-inheritance.py
printf 'Quick checks passed.\n'

if [ "$stage" = quick ]; then
    exit 0
fi

fixture_python=${COMMONSAFE_FIXTURE_PYTHON:-}
if [ ! -x "$fixture_python" ] || [ "$("$fixture_python" --version)" != 'Python 3.13.9' ]; then
    printf 'Set COMMONSAFE_FIXTURE_PYTHON to the existing pinned Python 3.13.9 fixture environment.\n' >&2
    exit 2
fi
run_check 'Fixture dependencies' "$fixture_python" -m pip check
for reader in AUTH_MIGRATION BROWSER MERGE IMPORT XLSX ROTATION; do
    export "COMMONSAFE_${reader}_FIXTURE_PYTHON=$fixture_python"
done

run_check 'Strict Rust lint' rustup run 1.100.0 cargo clippy --offline --locked --all-targets --all-features -- -D warnings
run_check 'Production unsafe lint' rustup run 1.100.0 cargo clippy --offline --locked --all-features --lib --bins -- -D clippy::multiple_unsafe_ops_per_block -D warnings
run_check 'Release Rust regressions' rustup run 1.100.0 cargo test --offline --release --locked --all-targets --all-features
printf 'Portable candidate checks passed on this host.\n'
