# Code quality gates

CommonSafe-owned Rust is checked with the pinned compiler (currently 1.100.0), including tests and examples on macOS:

```sh
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
cargo +1.100.0 fmt --all -- --check
cargo +1.100.0 clippy --locked --all-targets --all-features -- -D warnings
```

Use `--offline` for Clippy if locked dependencies have already been cached. These commands are required for changes to the Rust core. The quality and Windows client workflows run for pull requests, main-branch pushes, and manual dispatch; ordinary feature-branch pushes no longer duplicate the same pull-request jobs. The [Rust quality workflow](../.github/workflows/rust-quality.yml) runs Clippy on macOS and Windows. The macOS job also checks the Rust library for arm64 iOS devices and simulators. Native app builds and UI tests require separate verification. The macOS CI job also runs the full release-mode Rust regression suite and enables the six existing independent fictional-fixture reader checks in a disposable Python 3.13.9 environment, with all Python wheel dependencies pinned by version and SHA-256 in `ci/requirements-macos-fixtures.txt`. Existing intentionally ignored helper tests remain recorded separately.

The core denies implicit unsafe operations in unsafe functions (each operation must be within an explicit unsafe block) and missing safety documentation for public unsafe functions. Document the ownership, pointer validity, lengths, lifetimes and concurrency preconditions of unsafe boundary operations. The ordinary ABI's unsafe functions, their private pointer helpers and core unit tests also deny undocumented unsafe blocks. The audited custom-field, attachment, entry-field and icon modules enforce the same rule across their implementation and tests. Extend this gate as the experimental adapters and remaining tests are individually reviewed; do not silence findings with a broad allow or a fabricated generic safety justification.

The production library and binary targets also require one explicit unsafe operation per block in the macOS and Windows CI jobs. The separate all-target audit continues to count remaining test-only multi-operation blocks.

The pull-request CI job compares first-party Rust and Swift source lint directives and Cargo lint settings against the exact base commit. It rejects new allow/expect, ignored-test or SwiftLint-disable directives, additional duplicate directives, new manifest allowances, lowered or removed lint levels, changes to lint priority, and lost workspace inheritance. This conservative structural guard is not a substitute for reviewing moves, configuration changes, or existing exceptions.

Do not lower the warning threshold to land ordinary changes. Fix the source. Any genuinely necessary exception must be narrowly scoped, documented with its rationale and independently reviewed. Lint success is not a security certification: test cancellation, boundaries, lifecycle and error handling, and review new unsafe or secret-handling changes independently. The Windows CMake build enables MSVC `/W4 /WX` for all C++ targets without changing normal exception handling. Resource compiler and third-party Rust code are not subject to these C++ flags. Native Debug and Release tests and separate static analysis remain required.

The Apple application targets require complete Swift strict-concurrency checking and treat compiler warnings as errors. These flags apply to ordinary and experimental app builds; UI test targets require separate qualification. SwiftLint 0.61.0 is currently being hardened in stages. Run `./ci/check-swift-style.sh` to require the currently clean rules listed in the script, including exact notification observer detachment and the test file-length gate. Also run the complete unfiltered audit using `cd apple && swiftlint lint --strict App Tests`. The macOS Rust quality CI job also enforces this targeted gate using the official SwiftLint 0.61.0 portable archive verified against a pinned SHA-256 digest. The full audit is not yet clean, and the targeted gate is not a substitute for it. Keep remaining warnings visible and eliminate them through focused refactors; don't rebaseline or disable broad rules.

## Assisted development acceptance

Code from any worker, including an alternate coding model, is an untrusted proposal until an independent review and local gates pass. Use an isolated branch; do not give an experimental worker credentials, live data, publication or production access. For high-risk changes, require focused test-first negative cases, the full regression suite, an independent source review, and platform-specific checks. Apply the lint rules uniformly to all contributors. No worker may add unreviewed dependencies, broad suppressions, weakened tests or altered release gates to obtain a green result. The remaining safety-comment, SwiftLint, static analysis and fuzz/sanitizer work stays an explicit acceptance backlog.

Use the [local candidate review workflow](local-candidate-review.md) for third-party assistant proposals and exact optional-audit comparisons.

## Advisory unit line coverage

The [Rust unit coverage advisory](../.github/workflows/rust-unit-coverage.yml) runs on manual dispatch. It reports aggregate covered and total instrumented lines for the `commonsafe-core` library unit harness in release mode with all features. The scope is tracked Rust source under `crates/commonsafe-core/src/` and `crates/commonsafe-core/tests/corpus/`, which the unit harness includes. The total can include test code. The summary also reports how many selected source files have a row in the LLVM export. An unreported file has unknown coverage and adds no lines to the denominator. A file reported with zero instrumented lines remains in the reported file count. Integration test binaries, examples, doctests, native clients and the independent Python fixture-reader environment are outside this metric. The required Rust quality workflow still runs the full regression suite.

The script uses fresh build and run profile directories, selects the one library unit executable from Cargo metadata, and runs the tests through Cargo. The artifact must be a regular file inside the fresh native target's
`release` tree. Artifact verification matches local directory entries and does
not follow links within that tree. The summary compares LLVM filenames directly with
the selected Git source paths and does not resolve paths from the report.
An empty profile set, ambiguous artifact or LLVM diagnostic fails the advisory run. The job summary has no coverage threshold. Compare percentages only across like-for-like toolchains, scopes and test environments.

Run locally with the pinned Rust 1.100.0 `llvm-tools` component and Python 3.13.9 available:

```sh
python3 ci/test-rust-unit-coverage.py
bash ci/run-rust-unit-coverage.sh
```
