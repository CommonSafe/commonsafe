#!/usr/bin/env bash
# Cargo invokes this runner for each of its own test harnesses.
set -euo pipefail
: "${CARGO_TARGET_DIR:?A fresh Cargo target directory is required}"
: "${COMMONSAFE_COVERAGE_RUN_DIR:?A fresh coverage run directory is required}"
if [[ $# -lt 1 || "$1" != /* || ! -f "$1" || ! -x "$1" || -L "$1" ]]; then
  printf 'Expected a built Cargo test harness.\n' >&2
  exit 1
fi
target_dir="$(cd "$CARGO_TARGET_DIR" && pwd -P)"
harness_dir="$(cd "$(dirname "$1")" && pwd -P)"
harness_name="$(basename "$1")"
if [[ "$harness_dir" != "$target_dir/"* || ! "$harness_name" =~ ^[A-Za-z0-9._-]+$ ]]; then
  printf 'Harness is outside the selected Cargo target directory.\n' >&2
  exit 1
fi
shift
run_dir="$(mktemp -d "$COMMONSAFE_COVERAGE_RUN_DIR/harness.XXXXXX")"
printf '%s\n' "$harness_name" > "$run_dir/name"
printf '%s\n' "$$" > "$run_dir/pid"
export LLVM_PROFILE_FILE="$run_dir/%m-%p.profraw"
exec "$harness_dir/$harness_name" "$@"
