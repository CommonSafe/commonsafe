#!/bin/sh
# Emit one complete, comparable optional Rust lint audit as Cargo JSONL.
# This is not an exemption from the separate strict build gate.
set -eu
if [ "$#" -ne 1 ]; then
    echo "Usage: $0 lib|all" >&2
    exit 2
fi
case "$1" in
    lib) set -- --lib --bins ;;
    all) set -- --all-targets ;;
    *) echo "Usage: $0 lib|all" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.."
# Select the complete toolchain, not a same-named cargo-clippy or rustc on PATH.
toolchain_cargo="$(rustup which --toolchain 1.100.0 cargo)"
toolchain_bin="$(dirname "$toolchain_cargo")"
export PATH="$toolchain_bin:$PATH" RUSTC="$toolchain_bin/rustc" RUSTDOC="$toolchain_bin/rustdoc"
exec "$toolchain_cargo" clippy --locked --offline --all-features "$@" --message-format=json -- \
    -W clippy::allow_attributes -W clippy::allow_attributes_without_reason \
    -W clippy::arithmetic_side_effects -W clippy::cast_possible_truncation \
    -W clippy::cast_possible_wrap -W clippy::cast_sign_loss -W clippy::expect_used \
    -W clippy::indexing_slicing -W clippy::let_underscore_must_use -W clippy::map_err_ignore \
    -W clippy::multiple_unsafe_ops_per_block -W clippy::string_slice \
    -W clippy::unnecessary_safety_doc -W clippy::unwrap_in_result -W clippy::unwrap_used
