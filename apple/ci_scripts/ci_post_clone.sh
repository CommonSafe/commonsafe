#!/bin/bash
set -euo pipefail

# Only run on an ephemeral Xcode Cloud worker, never a developer checkout.
if [[ "${CI_XCODE_CLOUD:-}" != TRUE || -z "${CI_PRIMARY_REPOSITORY_PATH:-}" ]]; then
    printf 'Xcode Cloud worker required.\n' >&2
    exit 1
fi
cd "$CI_PRIMARY_REPOSITORY_PATH"
export PATH="$HOME/.cargo/bin:$PATH"

# Test workers receive only ci_scripts, not the repository source. Require the
# transported fixture and the scripts to be byte-identical to reviewed inputs.
cmp apple/scripts/prepare-ordinary-registration-fixture.py \
    apple/ci_scripts/ordinary-fixture/apple/scripts/prepare-ordinary-registration-fixture.py
cmp ci/restart-files.sh apple/ci_scripts/ordinary-fixture/restart-files.sh
cmp fixtures/compatibility-v1/4.1-aes-argon2id.kdbx \
    apple/ci_scripts/ordinary-fixture/fixtures/compatibility-v1/4.1-aes-argon2id.kdbx


case "$(uname -m)" in
    arm64) host=aarch64-apple-darwin; checksum=20ef5516c31b1ac2290084199ba77dbbcaa1406c45c1d978ca68558ef5964ef5 ;;
    x86_64) host=x86_64-apple-darwin; checksum=9c331076f62b4d0edeae63d9d1c9442d5fe39b37b05025ec8d41c5ed35486496 ;;
    *) printf 'Unsupported Xcode Cloud host architecture.\n' >&2; exit 1 ;;
esac

if ! command -v rustup >/dev/null 2>&1; then
    installer_dir=$(mktemp -d)
    trap 'rm -rf "$installer_dir"' EXIT
    curl --proto '=https' --proto-redir '=https' --tlsv1.2 \
        --fail --silent --show-error --location --retry 2 \
        -o "$installer_dir/rustup-init" \
        "https://static.rust-lang.org/rustup/archive/1.28.2/$host/rustup-init"
    printf '%s  %s\n' "$checksum" "$installer_dir/rustup-init" | shasum -a 256 -c -
    chmod 700 "$installer_dir/rustup-init"
    "$installer_dir/rustup-init" -y --no-modify-path --default-toolchain none
fi
# Choose the exact pilot targets; do not provision other products implicitly.
case "${CI_XCODE_SCHEME:-}" in
    CommonsafeMobileCloudPilot)
        targets=(--target aarch64-apple-ios --target aarch64-apple-ios-sim --target x86_64-apple-ios) ;;
    CommonsafeMacCloudPilot)
        targets=(--target aarch64-apple-darwin --target x86_64-apple-darwin) ;;
    *) printf 'Unrecognized pilot scheme.\n' >&2; exit 1 ;;
esac
# The host LLVM tools library is required by rust-objcopy during release stripping.
rustup toolchain install 1.100.0 --profile minimal --component llvm-tools "${targets[@]}"
rustup run 1.100.0 cargo fetch --locked
rustup run 1.100.0 rustc --version
