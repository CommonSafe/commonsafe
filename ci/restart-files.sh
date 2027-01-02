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
if diagnostic=$(xcrun simctl launch "$device" "$app" 2>&1); then
    [[ -z $diagnostic ]] || printf '%s\n' "$diagnostic"
else
    status=$?
    # A fresh, fully booted test simulator can briefly start and lose Files.
    # Retry only the complete observed OS launch failure; other errors remain fatal.
    expected=$(cat <<'LOG'
An error was encountered processing the command (domain=FBSOpenApplicationServiceErrorDomain, code=3):
Simulator device failed to launch com.apple.DocumentsApp.
The process did launch, but has since exited or crashed.
Underlying error (domain=FBSOpenApplicationServiceErrorDomain, code=3):
	The request to open "com.apple.DocumentsApp" failed. The process did launch, but has since exited or crashed.
	The process did launch, but has since exited or crashed.
LOG
)
    if [[ $status != 3 || $diagnostic != "$expected" ]]; then
        printf 'Files launch failed (exit %s)\n%s\n' "$status" "$diagnostic" >&2
        exit "$status"
    fi
    printf 'Files exited during initial launch; retrying once after simulator readiness.\n%s\n' "$diagnostic" >&2
    xcrun simctl bootstatus "$device" -b
    sleep 2
    xcrun simctl launch "$device" "$app"
fi
