#!/bin/bash
set -euo pipefail

# This pilot provisions only the ephemeral test destination, not the build
# worker, and never a developer's simulator or a physical device.
[[ "${CI_XCODE_CLOUD:-}" == TRUE ]] || { echo 'Xcode Cloud worker required' >&2; exit 1; }
[[ "${CI_XCODEBUILD_ACTION:-}" == test-without-building ]] || exit 0
case "${CI_XCODE_SCHEME:-}" in
    CommonsafeMacCloudPilot) exit 0 ;;
    CommonsafeMobileCloudPilot) ;;
    *) echo 'Unexpected test scheme' >&2; exit 1 ;;
esac
case "${CI_TEST_DESTINATION_RUNTIME:-}" in
    iOS\ *) ;;
    *) echo 'Expected an iOS simulator destination' >&2; exit 1 ;;
esac
case "${CI_TEST_DESTINATION_DEVICE_TYPE:-}" in
    iPhone\ *|iPad\ *) ;;
    *) echo 'Expected an iPhone or iPad destination' >&2; exit 1 ;;
esac
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
fixture_dir="$script_dir/ordinary-fixture"
device=${CI_TEST_DESTINATION_UDID:?Missing Xcode Cloud test simulator UDID}
# Require the service-supplied UDID to identify exactly one available iOS simulator.
xcrun simctl list devices available -j | python3 -c '
import json, sys, uuid
udid = str(uuid.UUID(sys.argv[1])).upper()
rows = [device for runtime, devices in json.load(sys.stdin)["devices"].items()
        if ".iOS-" in runtime for device in devices if device["udid"].upper() == udid]
if len(rows) != 1:
    sys.exit("Expected one available iOS simulator matching the Cloud destination")
' "$device"
xcrun simctl rename "$device" 'CommonSafe Test Xcode Cloud Visual'
xcrun simctl bootstatus "$device" -b
xcrun simctl ui "$device" appearance dark
xcrun simctl launch "$device" com.apple.DocumentsApp
python3 "$fixture_dir/apple/scripts/prepare-ordinary-registration-fixture.py" "$device" \
    --prepare-creation-folder --prepare-edit-folder
bash "$fixture_dir/restart-files.sh" "$device"
echo 'Fictional visual-review fixture staged on the exact Xcode Cloud test destination.'
