#!/bin/bash
# Exercise the hosted Files restart without a simulator.
set -euo pipefail
cd "$(dirname "$0")/.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export PATH="$scratch:$PATH" TRACE="$scratch/trace"
cat > "$scratch/xcrun" <<'STUB'
#!/bin/bash
echo "$*" >> "$TRACE"
case "$2" in
    terminate) printf '%s\n' "$DIAGNOSTIC" >&2; exit "$STOP_STATUS" ;;
    launch) exit "$START_STATUS" ;;
    *) exit 99 ;;
esac
STUB
chmod +x "$scratch/xcrun"

absent=$(cat <<'LOG'
An error was encountered processing the command (domain=NSPOSIXErrorDomain, code=3):
Simulator device failed to terminate com.apple.DocumentsApp.
found nothing to terminate
Underlying error (domain=NSPOSIXErrorDomain, code=3):
	The request to terminate "com.apple.DocumentsApp" failed. found nothing to terminate
	found nothing to terminate
LOG
)
stop='simctl terminate dedicated com.apple.DocumentsApp'
start='simctl launch dedicated com.apple.DocumentsApp'

check_restart() {
    local actual=0 stop_status=$1 diagnostic=$2 start_status=$3
    local expected_status=$4 expected_trace=$5 case_name=$6
    : > "$TRACE"
    STOP_STATUS=$stop_status DIAGNOSTIC=$diagnostic START_STATUS=$start_status bash ci/restart-files.sh dedicated \
        > "$scratch/output" 2>&1 || actual=$?
    if [[ $actual != "$expected_status" || $(cat "$TRACE") != "$expected_trace" ]]; then
        echo "Unexpected restart result for case $case_name (exit $actual)" >&2
        exit 1
    fi
}

both="$stop"$'\n'"$start"
check_restart 0 '' 0 0 "$both" running
check_restart 3 "$absent" 0 0 "$both" stopped
grep -q 'already stopped' "$scratch/output"
check_restart 3 "$absent" 17 17 "$both" failed-relaunch
check_restart 0 '' 18 18 "$both" failed-launch
check_restart 4 "$absent" 0 4 "$stop" wrong-status
check_restart 3 'found nothing to terminate' 0 3 "$stop" incomplete
check_restart 3 "${absent//com.apple.DocumentsApp/other}" 0 3 "$stop" wrong-app
check_restart 3 "$absent"$'\nadditional failure' 0 3 "$stop" mixed-error
check_restart 3 'device unavailable' 0 3 "$stop" unavailable
grep -q 'device unavailable' "$scratch/output"
