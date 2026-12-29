#!/usr/bin/env bash
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
toolchain=1.100.0
llvm_bin="$(dirname "$(rustup run "$toolchain" rustc --print target-libdir)")/bin"
for tool in llvm-cov llvm-profdata; do
    if [[ ! -x "$llvm_bin/$tool" ]]; then
        echo "Missing $tool from Rust $toolchain llvm-tools." >&2
        exit 1
    fi
done

scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
mkdir "$scratch/build" "$scratch/run"
export CARGO_TARGET_DIR="$scratch/target"
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS='-C instrument-coverage'
cargo_test=(rustup run "$toolchain" cargo test --locked --release --all-features -p commonsafe-core --lib --message-format=json)

LLVM_PROFILE_FILE="$scratch/build/%m-%p.profraw" "${cargo_test[@]}" --no-run > "$scratch/build.jsonl"
artifact="$(python3 ci/rust-unit-coverage.py artifact "$scratch/build.jsonl" "$CARGO_TARGET_DIR")"
if ! LLVM_PROFILE_FILE="$scratch/run/%m-%p.profraw" "${cargo_test[@]}" > "$scratch/run.jsonl"; then
    cat "$scratch/run.jsonl" >&2
    exit 1
fi
run_artifact="$(python3 ci/rust-unit-coverage.py artifact "$scratch/run.jsonl" "$CARGO_TARGET_DIR")"
if [[ "$run_artifact" != "$artifact" ]]; then
    echo "Cargo reported a different unit test executable for the measured run." >&2
    exit 1
fi
if ! grep -E '^test result: ok\. [1-9][0-9]* passed;' "$scratch/run.jsonl"; then
    echo "Missing successful unit test result in Cargo output." >&2
    exit 1
fi

shopt -s nullglob
profiles=("$scratch/run/"*.profraw)
if (( ${#profiles[@]} == 0 )); then
    echo "The Cargo unit run produced no LLVM profiles." >&2
    exit 1
fi
git ls-files -z -- ':(glob)crates/commonsafe-core/src/**/*.rs' \
    ':(glob)crates/commonsafe-core/tests/corpus/**/*.rs' > "$scratch/scope"
sources=()
while IFS= read -r -d '' source; do
    sources+=("$PWD/$source")
done < "$scratch/scope"
if (( ${#sources[@]} == 0 )); then
    echo "The tracked Rust coverage scope is empty." >&2
    exit 1
fi

require_quiet_llvm() {
    if ! "$@" 2> "$scratch/llvm.stderr" || [[ -s "$scratch/llvm.stderr" ]]; then
        echo "LLVM coverage command failed or wrote diagnostics: ${1##*/}" >&2
        cat "$scratch/llvm.stderr" >&2
        return 1
    fi
}

require_quiet_llvm "$llvm_bin/llvm-profdata" merge -sparse \
    -o "$scratch/unit.profdata" "${profiles[@]}"
require_quiet_llvm "$llvm_bin/llvm-cov" export --summary-only \
    -instr-profile="$scratch/unit.profdata" "$artifact" --sources "${sources[@]}" > "$scratch/report.json"
summary="$(python3 ci/rust-unit-coverage.py summary "$scratch/report.json" "${sources[@]}")"
printf '%s\n' "$summary"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
    printf '%s\n' "$summary" >> "$GITHUB_STEP_SUMMARY"
fi
