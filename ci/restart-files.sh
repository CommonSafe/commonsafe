#!/bin/bash
# Refresh the Files index after provisioning the disposable hosted simulator.
set -euo pipefail
device=${1:?Expected a simulator UDID}
app=com.apple.DocumentsApp

if diagnostic=$(xcrun simctl terminate "$device" "$app" 2>&1); then
    [[ -z $diagnostic ]] || printf '%s\n' "$diagnostic"
else
    status=$?
    # Only accept the complete Xcode 26.2 response from job 164899136092.
    expected=$(cat <<'LOG'
An error was encountered processing the command (domain=NSPOSIXErrorDomain, code=3):
Simulator device failed to terminate com.apple.DocumentsApp.
found nothing to terminate
Underlying error (domain=NSPOSIXErrorDomain, code=3):
	The request to terminate "com.apple.DocumentsApp" failed. found nothing to terminate
	found nothing to terminate
LOG
)
    if [[ $status != 3 || $diagnostic != "$expected" ]]; then
        printf 'Files termination failed (exit %s)\n%s\n' "$status" "$diagnostic" >&2
        exit "$status"
    fi
    echo 'Files already stopped after fixture provisioning.'
fi
xcrun simctl launch "$device" "$app"
