#!/bin/bash
set -eo pipefail
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
pinned_rustc=$(rustup which rustc)
pinned_toolchain_dir=$(dirname "$pinned_rustc")
export PATH="$pinned_toolchain_dir:$PATH"
export CARGO_TARGET_DIR="$BUILD_DIR/commonsafe-cargo"
archives=()
cargo_features=()
if [[ "${COMMONSAFE_SYNTHETIC_EDITOR:-NO}" == YES ]] ||
    [[ "$TARGET_NAME/$CONFIGURATION/$PLATFORM_NAME/${COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY:-NO}" == CommonsafeMac/Debug/macosx/YES ]]; then
    cargo_features+=(--features synthetic-editor)
elif [[ "$TARGET_NAME/$CONFIGURATION/${COMMONSAFE_EXPERIMENTAL_VAULT_LIBRARY:-NO}" == CommonsafeMobile/Debug/YES ]] &&
    [[ "$PLATFORM_NAME" == iphoneos || "$PLATFORM_NAME" == iphonesimulator ]]; then
    cargo_features+=(--features mobile-created-vault)
fi
for arch in $ARCHS; do
    case "$PLATFORM_NAME/$arch" in
        macosx/arm64) target=aarch64-apple-darwin ;;
        macosx/x86_64) target=x86_64-apple-darwin ;;
        iphoneos/arm64) target=aarch64-apple-ios ;;
        iphonesimulator/arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator/x86_64) target=x86_64-apple-ios ;;
        *) echo "Unsupported platform or architecture: $PLATFORM_NAME/$arch" >&2; exit 1 ;;
    esac
    # Keep Xcode's linker and strip settings out of Cargo's host-side proc macros.
    env -i HOME="$HOME" PATH="$PATH" TMPDIR="${TMPDIR:-/tmp}" \
        CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" \
        DEVELOPER_DIR="$DEVELOPER_DIR" CARGO_TARGET_DIR="$CARGO_TARGET_DIR" \
        CARGO_NET_OFFLINE="${CARGO_NET_OFFLINE:-false}" \
        MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}" \
        IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}" \
        cargo build --locked --release --manifest-path "$SRCROOT/../Cargo.toml" \
        -p commonsafe-core --lib --target "$target" "${cargo_features[@]}"
    archives+=("$CARGO_TARGET_DIR/$target/release/libcommonsafe_core.a")
done
mkdir -p "$DERIVED_FILE_DIR"
xcrun lipo -create "${archives[@]}" -output "$DERIVED_FILE_DIR/libcommonsafe_core.a"
