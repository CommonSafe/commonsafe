# Local review of coding-assistant proposals

A proposal starts as untrusted text. A green check makes it eligible for independent review. Acceptance and any later use of a model remain separate human decisions.

## Before any validation

1. Record the exact baseline commit, clean status, target, requested behavior, and files eligible to change. Keep the review in a disposable local clone with no publication remote or personal data. Save the proposal separately as inert text. A reviewer compares it to the authorized scope before manually placing any part into the clone.
2. Review the entire diff before building. Include ignored or untracked additions, symlinks, executable bits, generated sources, dependency changes, build scripts, configuration, CI and test registration. Check ordinary product and experimental feature boundaries. Build and test can execute code. Use only reviewed locally installed tools and known commands, in an environment without credentials, signing material, real vaults, network access or production privileges. Reject unexpected files or instructions to run commands. Stop if the change cannot be reviewed safely before execution.
3. Keep the reviewer separate from the proposal author. An independent human or Dot review checks the exact diff, scope and evidence, then records findings and disposition. Any unresolved finding, missing gate or mismatched baseline holds the change. No helper in this workflow applies a patch or grants approval.

## Verification gates

Use [the existing code-quality policy](code-quality.md) and the checked-in [Rust workflow](../.github/workflows/rust-quality.yml) and [Windows workflow](../.github/workflows/windows.yml) as the authoritative gate definitions. For a local Rust candidate, the current pinned toolchain is 1.100.0. Use an existing cache, separate build directories and an offline environment.

```sh
# Set baseline to the independently verified parent commit.
git diff --check "$baseline"
cargo +1.100.0 fmt --all -- --check
python3 ci/check-rust-lint-inheritance.py
cargo +1.100.0 clippy --locked --offline --all-targets --no-default-features -- -D warnings
cargo +1.100.0 clippy --locked --offline --all-targets --all-features -- -D warnings
cargo +1.100.0 test --release --locked --offline --all-targets --all-features
```

Require the relevant platform gates as well.

- Shared Rust or mobile code uses the pinned iOS device and simulator Clippy jobs in the Rust workflow. Check Windows Rust for target-dependent changes.
- Apple changes use complete strict concurrency, warnings as errors, `ci/check-swift-style.sh`, the full unfiltered SwiftLint audit, and the configured app targets. Exercise applicable named local fixture checks. Running the synthetic runner without a named check enters the aggregate, which is outside this review workflow.
- Windows native changes use `/W4 /WX`, existing Debug and Release CTest, and the applicable dependency and native verification in the Windows workflow. Treat CI, signing, UI launch, foreground automation, and physical-device checks as separate from this local review. A missing platform result remains unqualified.
- Where affected, compare the exact ordinary ABI inventory, fixture ciphertext preservation, scope and cancellation, and relevant platform acceptance. Record the commands, exits, test counts, ignored helpers and results for the exact candidate. Confirm no existing test, assertion, ignore status, matrix entry, selected fixture or invocation disappeared. Review assertion meaning, expected values and failure paths even when counts match. Reject new lint allows or suppressions, higher thresholds, less strict flags, narrowed coverage, or changed gates meant to hide findings.

## Compare optional Rust audits separately

The recorded Mac baseline at `410c543d9e7999d4fb0ac917e59666da1bcf99f0` has 136 sites in library and binary targets and 1,887 sites across all targets for the 15 rules below. These are measured debt counts, and neither is a strict-gate exemption. Refresh both when the exact parent, compiler or scope changes. Compare library/binary to library/binary and all targets to all targets. Keep the compiler, platform, features, flags and scope identical. Reviewers generate their own complete, successful logs on both trees. Candidate-supplied evidence does not satisfy this check.

Use these exact audit commands from each respective tree. Keep stderr, exit status, compiler version, tree identity and command alongside the JSONL. The full optional reports and strict build checks are separate.

```sh
audit_clippy() {
    cargo +1.100.0 clippy --locked --offline --all-features "$@" --message-format=json -- \
        -W clippy::allow_attributes -W clippy::allow_attributes_without_reason \
        -W clippy::arithmetic_side_effects -W clippy::cast_possible_truncation \
        -W clippy::cast_possible_wrap -W clippy::cast_sign_loss -W clippy::expect_used \
        -W clippy::indexing_slicing -W clippy::let_underscore_must_use -W clippy::map_err_ignore \
        -W clippy::multiple_unsafe_ops_per_block -W clippy::string_slice \
        -W clippy::unnecessary_safety_doc -W clippy::unwrap_in_result -W clippy::unwrap_used
}

audit_clippy --lib --bins
audit_clippy --all-targets
```

Require each category to hold or improve. A reduction in one rule cannot offset an increase in another. Require zero new diagnostic sites in touched files, including new files and both paths of a rename. The local helper counts distinct primary rule, relative file, line and column from existing Mac Cargo JSONL. Run the trusted baseline copy of the helper twice with the full changed-file list from independent diff review.

```sh
python3 ci/compare-local-clippy.py baseline-lib.jsonl candidate-lib.jsonl --touched src/fictional.rs
python3 ci/compare-local-clippy.py baseline-all.jsonl candidate-all.jsonl --touched src/fictional.rs
```

Exit 1 means an increased category or a touched coordinate needs review. Exit 2 means invalid or incomplete evidence. Exit 0 means the helper found neither issue in the supplied logs and path list. A line shift can move an existing diagnostic. Use the actual diff to prove it is the same pre-existing site, record the mapping and keep the original logs. A replacement at the same coordinate can fool a coordinate match, so review matched sites on edited lines too. Hold the candidate if any site remains ambiguous or if the path list, scope, log origin or successful exit cannot be verified. The helper cannot verify those properties, evaluate assertions, execute commands or accept a change.

## First pilot and stop criteria

A first GLM pilot, if separately approved, would use an independently authored, disposable fictional Rust module outside CommonSafe. Give it a tiny fixed-width inventory row task with a few invented labels and numbers and an expected-output test. Limit the output to a proposed diff on that one module and a short explanation. Keep the initial CommonSafe source, history, configuration and audit logs local. Review the exact allowed payload and provider handling before any submission. Treat the returned diff as inert until the checks above are complete.

Stop on any unexpected access or disclosure request, extra dependency, scope change, unsafe code, changed tests or lint rules, inconsistent result, missing evidence, or finding without independent resolution. A successful pilot qualifies only that narrow task type for another reviewed proposal. It gives no authority for credentials, publication, wider code access or production work. The stopped Drive and optional offline lifecycle remain outside the pilot. Existing gaps in physical-platform acceptance, safety-documentation debt, static analysis, fuzzing and sanitizer coverage remain tracked.
