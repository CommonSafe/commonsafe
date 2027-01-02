#!/bin/sh
# Standalone SwiftUI measurements on macOS. Each test has its own @main.
set -eu
umask 077
apple=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
build=$(mktemp -d "${TMPDIR:-/tmp}/commonsafe-layout.XXXXXXXX")
trap 'rm -rf -- "$build"' EXIT
trap 'exit 1' HUP INT TERM
export TMPDIR="$build"

run_layout() {
    test_name=$1
    component=$2
    shift 2
    printf 'Running %s\n' "$test_name"
    xcrun --sdk macosx swiftc -swift-version 6 -strict-concurrency=complete -warnings-as-errors \
        -module-cache-path "$build/modules" "$@" \
        "$apple/App/$component.swift" "$apple/Tests/$test_name.swift" -o "$build/$test_name"
    "$build/$test_name"
    printf 'PASS %s\n' "$test_name"
}

run_layout MobileEntryRowHeadless MobileEntryRow
run_layout MobileSearchFieldChromeHeadless MobileSearchFieldChrome
run_layout MobileWorkspaceWidthHeadless MobileWorkspaceWidth
run_layout DesktopWorkspaceLayoutHeadless DesktopWorkspaceLayout "$apple/App/DesktopPalette.swift"
run_layout ImportLayoutHeadless ImportPresentation -D COMMONSAFE_SYNTHETIC_EDITOR
run_layout CheckupPresentationHeadless CheckupPresentation -D COMMONSAFE_SYNTHETIC_EDITOR
run_layout DesktopListContrastHeadless DesktopWorkspaceLayout \
    "$apple/App/DesktopPalette.swift" "$apple/App/MobileEntryRow.swift"

run_layout VaultSourcePresentationHeadless VaultSourcePresentation
run_layout VaultRegistrationCatalogHeadless VaultRegistrationCatalog "$apple/App/VaultSourcePresentation.swift"
