#!/bin/bash
set -euo pipefail
[[ "${CI_XCODE_CLOUD:-}" == TRUE ]] || { echo 'Xcode Cloud worker required' >&2; exit 1; }
[[ "${CI_XCODEBUILD_ACTION:-}" == test-without-building ]] || exit 0
case "${CI_XCODE_SCHEME:-}" in
    CommonsafeMacCloudPilot) exit 0 ;;
    CommonsafeMobileCloudPilot) ;;
    *) echo 'Unexpected test scheme' >&2; exit 1 ;;
esac
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
fixture_dir="$script_dir/ordinary-fixture"
device=${CI_TEST_DESTINATION_UDID:?Missing Xcode Cloud test simulator UDID}
python3 "$fixture_dir/apple/scripts/prepare-ordinary-registration-fixture.py" "$device" --check-only
# The selected visual test performs no write. Confirm its actual screenshots
# exist in the Xcode Cloud result bundle. Don't upload or print any image bytes.
result=${CI_RESULT_BUNDLE_PATH:?Missing Xcode Cloud result bundle path}
attachments=$(mktemp -d)
trap 'rm -rf -- "$attachments"' EXIT
xcrun xcresulttool export attachments --path "$result" --output-path "$attachments" \
    --test-id 'OrdinaryVisualReviewMobileSmoke/testVisualReviewOrdinaryEntries()'
python3 - "$attachments/manifest.json" <<'PY'
import json, sys
from pathlib import Path
expected = {"ordinary-entries", "groups-drawer", "ordinary-read-detail", "ordinary-entries-return"}
manifest = Path(sys.argv[1])
rows = json.loads(manifest.read_text())
if len(rows) != 1:
    sys.exit("Expected one actual visual review test result")
for row in rows[0]["attachments"]:
    name = row["suggestedHumanReadableName"].split("_0_", 1)[0]
    if name in expected and row["exportedFileName"].endswith(".png"):
        expected.remove(name)
if expected:
    sys.exit("Required fictional visual screenshots unavailable")
print("PASS: four named actual fictional-vault screenshots retained in result bundle")
PY
