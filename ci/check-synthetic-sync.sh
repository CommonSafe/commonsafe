#!/bin/sh
# Exercise the native synthetic model and its real C ABI without starting the app.
set -eu
cd "$(dirname "$0")/.."
run_dir=$(mktemp -d "${TMPDIR:-/tmp}/commonsafe-sync.XXXXXXXX")
trap 'rm -rf "$run_dir"' EXIT HUP INT TERM

rustup run 1.100.0 cargo build --locked --offline --lib --features synthetic-editor     --target-dir "$run_dir/cargo"
{
    cat apple/App/VaultSession.swift
    cat apple/App/VaultWindowProtection.swift \
        apple/App/SyntheticFixtureModel.swift \
        apple/App/SyntheticEditorView.swift \
        apple/App/CreatedVaultFields.swift \
        apple/App/CreatedVaultReviewValues.swift \
        apple/App/CreatedAttachmentImports.swift \
        apple/App/CreatedVaultModel.swift \
        apple/App/CreatedVaultView.swift \
        apple/App/CreatedVaultEntryFields.swift \
        apple/App/CreatedVaultLocalReviews.swift \
        apple/App/CreatedVaultImportPanel.swift \
        apple/App/CreatedVaultMergePanel.swift
    cat apple/Tests/SyntheticSyncHeadless.swift \
        apple/Tests/SyntheticSyncLifecycleHeadless.swift \
        apple/Tests/CreatedVaultHeadless.swift \
        apple/Tests/CreatedEmailHeadless.swift \
        apple/Tests/CreatedOrganizationHeadless.swift \
        apple/Tests/CreatedFieldsHeadless.swift \
        apple/Tests/AttachmentIntakeHeadless.swift \
        apple/Tests/CreatedHistoryHeadless.swift \
        apple/Tests/CreatedLibraryHeadless.swift \
        apple/Tests/CreatedCheckupHeadless.swift \
        apple/Tests/CreatedMergeHeadless.swift \
        apple/Tests/CreatedImportHeadless.swift \
        apple/Tests/ImportDecisionsHeadless.swift \
        apple/Tests/CreatedRecoveryHeadless.swift \
        apple/Tests/CreatedBatchImportHeadless.swift \
        apple/Tests/NativeResourceHeadless.swift
} > "$run_dir/SyntheticSyncHeadless.swift"

compile_headless() {
    swiftc -D COMMONSAFE_SYNTHETIC_EDITOR -parse-as-library \
        -strict-concurrency=complete -warnings-as-errors \
        -module-cache-path "$run_dir/swift-cache" -import-objc-header include/commonsafe_synthetic.h \
        "$run_dir/SyntheticSyncHeadless.swift" "$run_dir/cargo/debug/libcommonsafe_core.a" \
        -framework Security -o "$run_dir/headless" "$@"
}
if [ "${COMMONSAFE_TEST_READ_LIFECYCLE:-0}" = 1 ]; then
    compile_headless -D COMMONSAFE_SYNC_LIFECYCLE_FIXTURE -Xcc -DCOMMONSAFE_SYNC_LIFECYCLE_FIXTURE
else
    compile_headless
fi
TMPDIR="$run_dir" "$run_dir/headless" "$@"
