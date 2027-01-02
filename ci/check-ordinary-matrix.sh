#!/bin/sh
# Ordinary native read-only compatibility: fixed benign synthetic inputs only.
set -eu
umask 077
cd "$(dirname "$0")/.."
run_dir=$(mktemp -d "${TMPDIR:-/tmp}/commonsafe-ordinary-matrix.XXXXXXXX")
trap 'rm -rf "$run_dir"' EXIT HUP INT TERM
rustup run 1.100.0 cargo build --locked --offline -p commonsafe-core --lib --release \
    --target-dir "$run_dir/cargo"
xcrun --sdk macosx swiftc -swift-version 6 -strict-concurrency=complete -warnings-as-errors \
    -module-cache-path "$run_dir/swift-cache" -import-objc-header include/commonsafe.h \
    apple/App/VaultRegistrationCatalog.swift apple/App/VaultSourcePresentation.swift \
    apple/App/VaultSession.swift apple/App/VaultFileCreation.swift \
    apple/Tests/OrdinaryVaultMatrixHeadless.swift \
    "$run_dir/cargo/release/libcommonsafe_core.a" -framework Security -o "$run_dir/check"
"$run_dir/check"
