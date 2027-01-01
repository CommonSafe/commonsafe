#!/usr/bin/env bash
# Build both production Apple clients for CodeQL extraction, without signing or launching apps.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
build_root="${1:?Provide a fresh build output directory}"
mkdir -p "$build_root"
case "$(uname -m)" in
  arm64) mac_arch=arm64; mac_target=aarch64-apple-darwin ;;
  x86_64) mac_arch=x86_64; mac_target=x86_64-apple-darwin ;;
  *) echo 'Unsupported host architecture' >&2; exit 1 ;;
esac
installed_targets="$(rustup target list --toolchain 1.100.0 --installed)"
grep -Fxq "$mac_target" <<< "$installed_targets"
grep -Fxq aarch64-apple-ios <<< "$installed_targets"
common=( -project "$repo/apple/Commonsafe.xcodeproj" -configuration Release
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO
  COMPILATION_CACHE_ENABLE_CACHING=NO SWIFT_ENABLE_COMPILE_CACHE=NO
  SWIFT_USE_INTEGRATED_DRIVER=NO )

# Each build has its own DerivedData and Cargo outputs. Reap both before analysis.
mac_pid=
ios_pid=
trap '
  if [[ -n "$mac_pid" ]]; then kill "$mac_pid" 2>/dev/null || true; fi
  if [[ -n "$ios_pid" ]]; then kill "$ios_pid" 2>/dev/null || true; fi
  wait
' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
xcodebuild "${common[@]}" -scheme CommonsafeMac -destination 'generic/platform=macOS' \
  -derivedDataPath "$build_root/mac" ARCHS="$mac_arch" ONLY_ACTIVE_ARCH=YES build &
mac_pid=$!
xcodebuild "${common[@]}" -scheme CommonsafeMobile -destination 'generic/platform=iOS' \
  -derivedDataPath "$build_root/ios" ARCHS=arm64 ONLY_ACTIVE_ARCH=YES build &
ios_pid=$!

status=0
wait "$mac_pid" || status=$?
mac_pid=
wait "$ios_pid" || status=$?
ios_pid=
exit "$status"
