#!/usr/bin/env bash
# After the locked fetch in apple/README.md, run from the repository root.
# Each pair starts with fresh DerivedData. System caches may already be warm.
set -euo pipefail
export CARGO_NET_OFFLINE=true
root=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/commonsafe-timing.XXXXXX")
printf 'Build directory: %s\n' "$root"
git rev-parse HEAD
uname -m
sw_vers
rustup run 1.100.0 rustc --version

time_release() {
    local scheme=$1 platform=$2 signing=$3 product=$4 phase arch
    shift 4
    local derived="$root/$scheme"
    local binary="$derived/Build/Products/$product"
    for phase in fresh repeat; do
        printf '\n%s Release (%s DerivedData)\n' "$scheme" "$phase"
        # "real" measures elapsed time. Xcode task totals can overlap.
        /usr/bin/time -p xcodebuild -project apple/Commonsafe.xcodeproj \
            -scheme "$scheme" -destination "generic/platform=$platform" \
            -configuration Release -derivedDataPath "$derived" \
            -showBuildTimingSummary "$signing" build
        for arch in "$@"; do
            xcrun lipo "$binary" -verify_arch "$arch"
        done
        xcrun lipo -archs "$binary"
    done
}

time_release CommonsafeMac macOS CODE_SIGN_IDENTITY=- \
    Release/CommonsafeMac.app/Contents/MacOS/CommonsafeMac arm64 x86_64
time_release CommonsafeMobile iOS CODE_SIGNING_ALLOWED=NO \
    Release-iphoneos/CommonsafeMobile.app/CommonsafeMobile arm64

# Record tool versions after timing to avoid priming Xcode before the first build.
xcodebuild -version
xcrun swiftc --version
