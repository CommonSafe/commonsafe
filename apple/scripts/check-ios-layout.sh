#!/bin/sh
# Run only the standalone fictional iOS layout measurements.
set -eu
umask 077
if [ "$#" -ne 1 ] || [ -z "$1" ]; then
    printf 'Usage: sh %s <booted-iOS-simulator-UDID>\n' "$0" >&2
    exit 2
fi

devices=$(xcrun simctl list devices available --json)
udid=$(printf '%s\n' "$devices" | python3 -I -c '
import json, sys
for runtime, devices in json.load(sys.stdin)["devices"].items():
    if runtime.startswith("com.apple.CoreSimulator.SimRuntime.iOS-"):
        for device in devices:
            if device["udid"] == sys.argv[1].upper() and device["state"] == "Booted":
                print(device["udid"])
                sys.exit(0)
sys.exit("Specify the UDID of an available, already-booted iOS simulator.")
' "$1")

apple=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
target="$(uname -m)-apple-ios17.0-simulator"
build=$(mktemp -d "${TMPDIR:-/tmp}/commonsafe-ios-layout.XXXXXXXX")
trap 'rm -rf -- "$build"' EXIT
trap 'exit 1' HUP INT TERM
export TMPDIR="$build"

run_layout() {
    test_name=$1
    shift
    printf 'Running %s\n' "$test_name"
    xcrun --sdk iphonesimulator swiftc -sdk "$sdk" -target "$target" \
        -swift-version 6 -strict-concurrency=complete -warnings-as-errors \
        -module-cache-path "$build/modules" "$@" \
        "$apple/Tests/$test_name.swift" -o "$build/$test_name"
    xcrun simctl spawn "$udid" "$build/$test_name"
}

run_layout EmptyEntryListHeadless "$apple/App/MobileEntryRow.swift"
run_layout MobileGroupHeadingHeadless "$apple/App/MobileEntryRow.swift"
run_layout MobileContrastHeadless "$apple/App/MobileEntryRow.swift" "$apple/App/MobileSearchFieldChrome.swift"
