#!/bin/sh
# Offline Apple candidate; no live CI configuration uses this yet.
set -eu

if [ "$#" -ne 1 ]; then
    printf 'Usage: %s BASE_SHA\n' "$0" >&2
    exit 2
fi
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    printf 'Apple Silicon macOS is required for this qualification.\n' >&2
    exit 2
fi
if [ "$(swiftlint version)" != '0.61.0' ]; then
    printf 'The pinned SwiftLint 0.61.0 is required.\n' >&2
    exit 2
fi
cd "$(dirname "$0")/.."
export CARGO_NET_OFFLINE=true
# Prefer the explicitly selected toolchain's Clippy and rustc over any
# unrelated system installation. This keeps cross-target sysroots aligned.
pinned_clippy=$(rustup which --toolchain 1.100.0 cargo-clippy)
test -x "$pinned_clippy"
PATH="$(dirname "$pinned_clippy"):$PATH"
export PATH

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

# The portable entrypoint runs the complete host-selected release suite,
# not the Linux subset, including both strict host lint invocations.
run_check 'Full Apple host regression' sh ci/check-fast-feedback.sh portable "$1"
run_check 'Strict iOS device Rust lint' rustup run 1.100.0 cargo clippy --offline --locked --target aarch64-apple-ios --lib --no-default-features --features mobile-created-vault -- -D warnings
run_check 'Strict iOS simulator Rust lint' rustup run 1.100.0 cargo clippy --offline --locked --target aarch64-apple-ios-sim --lib --no-default-features --features mobile-created-vault -- -D warnings
run_check 'Established Swift style gates' sh ci/check-swift-style.sh
printf 'Ordinary Apple qualification checks passed on this host.\n'
