#!/bin/sh
# Exercise ordinary Swift session adapters and a unique private Mac pasteboard without launching a GUI.
set -eu
cd "$(dirname "$0")/.."
run_dir=$(mktemp -d "${TMPDIR:-/tmp}/commonsafe-session.XXXXXXXX")
trap 'rm -rf "$run_dir"' EXIT HUP INT TERM
target_dir=${CARGO_TARGET_DIR:-"$run_dir/cargo"}
rustup run 1.100.0 cargo build --locked --offline --lib --no-default-features --target-dir "$target_dir"
{
    cat apple/App/VaultSession.swift
    cat apple/App/CredentialClipboard.swift apple/Tests/SessionClipboardHeadless.swift
} > "$run_dir/SessionClipboardHeadless.swift"
swiftc -D DEBUG -parse-as-library -strict-concurrency=complete -warnings-as-errors \
    -module-cache-path "$run_dir/swift-cache" \
    -import-objc-header include/commonsafe.h "$run_dir/SessionClipboardHeadless.swift" \
    "$target_dir/debug/libcommonsafe_core.a" -framework Security -o "$run_dir/headless"
COMMONSAFE_TEST_PASTEBOARD="org.commonsafe.headless.$(uuidgen)" "$run_dir/headless"
