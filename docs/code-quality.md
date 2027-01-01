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

For newly created disposable test vaults, generate a fresh fictional credential for each test and retain it only for the lifetime of that test scenario, including its application restarts. Fixed public compatibility vectors may require deterministic known test inputs; document the fictional fixture origin and why the fixed input is required. Never use a real credential. Run the applicable secret and quality checks on the proposed changes before publishing; record any unavailable analysis explicitly. A scanner finding needs review or a genuine correction, not a renamed value, concealment, or a weakened gate.

The Apple application targets require complete Swift strict-concurrency checking and treat compiler warnings as errors. These flags apply to ordinary and experimental app builds; UI test targets require separate qualification. SwiftLint 0.61.0 is currently being hardened in stages. Run `./ci/check-swift-style.sh` to require the currently clean rules listed in the script, including exact notification observer detachment and the test file-length gate. Also run the complete unfiltered audit using `cd apple && swiftlint lint --strict App Tests`. The macOS Rust quality CI job also enforces this targeted gate using the official SwiftLint 0.61.0 portable archive verified against a pinned SHA-256 digest. The full audit is not yet clean, and the targeted gate is not a substitute for it. Keep remaining warnings visible and eliminate them through focused refactors; don't rebaseline or disable broad rules.

## Windows C++ static lint qualification

From the repository root in x64 Visual Studio Developer PowerShell, use
Ninja, CMake 3.25 or newer, rustup and clang-tidy 19.1.5. Use fresh build
directories so each compilation runs the checker. This local step builds
only the pure geometry target and runs exactly its registered CTest case.

```powershell
foreach ($config in 'Release', 'Debug') {
    $dir = "build/layout-lint-$config"
    cmake -S windows -B $dir -G Ninja "-DCMAKE_BUILD_TYPE=$config" -DCOMMONSAFE_STRICT_CPP_LINT=ON
    if ($LASTEXITCODE) { throw "Configure failed for $config" }
    cmake --build $dir --target check-desktop-layout
    if ($LASTEXITCODE) { throw "Strict layout build failed for $config" }
    ctest --test-dir $dir --no-tests=error -R '^desktop-layout$' --output-on-failure
    if ($LASTEXITCODE) { throw "Layout test failed for $config" }
}
```

For the full default Release build, keep Ninja running across independent
failures so the remaining diagnostics stay visible. This command currently
returns nonzero. It builds the default targets without running their tests.

    cmake --build build/layout-lint-Release -- -k 0

If clang-tidy is not on PATH, pass its full executable path as
COMMONSAFE_CLANG_TIDY at configure time. Strict mode requires CMake 3.25
or newer, rejects unsupported generators and tool versions, and uses
the actual CMake compilation database. The four initial rules in
windows/.clang-tidy treat every first-party finding as an error.
The ordinary MSVC warning-as-error configuration remains unchanged.

This opt-in mode is deliberately failing while the remaining native
lint debt is reviewed in #51. It is not a substitute for the existing
required checks or for security analysis, and must not be represented
as a clean full-language gate until the remaining configurations and
findings are qualified. Run the same mode for experimental Debug
configurations as relevant to the changed inputs.

## Linux fast feedback

The [Linux workflow](../.github/workflows/linux-fast-feedback.yml) provides
early pull request feedback. Quick checks cover formatting, contributor
links, reporting helpers, and lint inheritance. The portable step runs
both strict Rust lints and the full host-selected release suite with pinned
[Linux fixture readers](../ci/requirements-linux-fixtures.txt). The separate
PR suppression guard, macOS and Windows qualification, and security scans
remain in place. Linux exercises the portable tests available on that host.

To run the same stages locally from a clean checkout with Rust 1.100.0,
cached dependencies, and an existing pinned Python 3.13.9 fixture environment:

```sh
python3 -B ci/test-fast-feedback.py
sh ci/check-fast-feedback.sh quick
COMMONSAFE_FIXTURE_PYTHON=/path/to/venv/bin/python sh ci/check-fast-feedback.sh portable
```

## macOS release regression entry point

The `rust-macos` job provisions the pinned Python 3.13.9 fixture environment
from the same hash-locked requirements and runs `pip check` before calling
the [release regression script](../ci/check-apple-release-regressions.sh).
The script runs the same locked release suite with all Cargo targets and
features selected for the macOS host. It sets all six independent reader
variables and returns Cargo's exit status. Formatting, Clippy, SwiftLint,
and provisioning still run in their existing workflow steps.

To run that suite from the repository root with already cached Rust
dependencies and an existing pinned fixture environment, use
`CARGO_NET_OFFLINE=true sh ci/check-apple-release-regressions.sh /path/to/venv/bin/python`.

## Offline ordinary job diagnostics

From the repository root, pass one saved GitHub Actions job object from a
completed ordinary build or test attempt to the local reporter. Keep the
original job and step statuses, conclusions, step names and runner assignment
fields. No log text is needed.

```sh
python3 -B ci/ordinary-job-phase.py < job.json
python3 -B ci/test-ordinary-job-phase.py
```

The report identifies a single recognized failed step or an interruption
before recorded runner assignment (cancelled or timed out, zero runner ID,
no runner name and no steps). A combined preparation and regression step
remains unknown. A test execution failure alone cannot establish a regression.
Exit 0 means a report was produced, even for a failed job. Invalid or
incomplete job records exit 2. The original CI result remains authoritative.

## Windows Release qualification entry point

The [Windows client workflow](../.github/workflows/windows.yml) calls
the [qualification script](../ci/check-windows-qualification.ps1) in four
existing steps. Each stage can also run on its own with PowerShell 7.

| Existing workflow step | Script stage | Work preserved |
| --- | --- | --- |
| Configure x64 release | `-Stage Configure` | Visual Studio 2022 x64 generation in `build/windows` |
| Build native executable | `-Stage Build` | Release build |
| Verify fixture unlock and relock | `-Stage Test` | Release CTest with failure output |
| Hash Windows CI artifacts | `-Stage Hash` | SHA-256 of the EXE and DLL, in that order, in the existing ASCII manifest |

The locked dependency audit runs before configuration. The native launch
and close smoke test runs after CTest and before hashing. The separate
Windows Rust lint job retains its own result. To test orchestration without
building or launching CommonSafe, run
`pwsh -NoProfile -File ci/test-windows-qualification.ps1`.

## Source timestamp diagnostics

Browser import review keeps source timestamp errors private. For Firefox timestamp
metadata, the parser distinguishes non-decimal input from integer conversion
failure using an error type that carries no source text. The row review presents
both as the existing source-time issue. Empty and zero values still count as
unknown. The accepted values and imported metadata stay the same.

Preserve useful typed causes internally when the cause cannot contain input data.
Normalize at the caller-facing boundary where the existing contract calls for a
stable category. Review deliberate error normalization against that contract
before treating a lint finding as a defect.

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

## Shell and GitHub Actions lint

Put [ShellCheck 0.12.0](https://github.com/koalaman/shellcheck/releases/tag/v0.12.0)
and [actionlint 1.7.12](https://github.com/rhysd/actionlint/releases/tag/v1.7.12)
on PATH, then run:

```sh
sh ci/check-shell-workflows.sh
```

The command rejects version mismatches, checks all tracked shell scripts
at style severity, and checks GitHub Actions workflows including their
inline shell commands. Neither command executes the scripts or workflows.
The Linux fast-feedback workflow provisions these pinned tools from verified
release SHA-256 digests and runs the same command before existing quick
checks. No existing verification is removed.

## Python CI helper lint

The Linux fast-feedback job checks Python CI helpers and the Apple layout
coverage helper using Ruff 0.17.8
from the version- and hash-pinned Linux wheel in
`ci/requirements-linux-lint.txt`. From the repository root, with the same
Ruff version installed, run:

```sh
sh ci/check-python-style.sh
```

This entry point requires lint and formatting to pass for the complete
`ci/` Python helper scope and `apple/scripts/layout-coverage.py`. Its McCabe
complexity limit is 10; cognitive
complexity remains separately checked by Sonar. Python fixture and crate
test scripts are not covered by this initial helper gate; their qualification
remains outstanding. Existing tests and required workflows are unchanged.

## PowerShell CI helper lint

From the repository root on Windows in PowerShell 7 with Git and PSResourceGet, save
Microsoft's PSScriptAnalyzer once to a private directory outside the checkout.

```powershell
$modules = (New-Item -ItemType Directory -Force -Path ../modules).FullName
Save-PSResource -Name PSScriptAnalyzer -Version '[1.25.0]' -Repository PSGallery -TrustRepository -Path $modules -ErrorAction Stop
$manifest = Join-Path $modules 'PSScriptAnalyzer/1.25.0/PSScriptAnalyzer.psd1'
if ((Get-AuthenticodeSignature -LiteralPath $manifest).Status -ne 'Valid') {
    throw 'PSScriptAnalyzer manifest signature is not valid.'
}
```

For the initial local gate, prepend that directory in the current session
and run the CI helper check. Run the checker tests separately.

```powershell
$env:PSModulePath = (Resolve-Path ../modules).Path + [IO.Path]::PathSeparator + $env:PSModulePath
pwsh -NoProfile -File ci/check-powershell.ps1 -CiOnly
pwsh -NoProfile -File ci/test-powershell.ps1
```

The gate covers all PowerShell files under `ci/`, including the checker and
its tests. The separate full audit includes the Windows scripts and still
fails on outstanding findings. Run it without the scope switch.

```powershell
pwsh -NoProfile -File ci/check-powershell.ps1
```

Both commands statically analyze working copies of tracked and nonignored
new `.ps1`, `.psm1` and `.psd1` files recursively. Stage deletions first.
Neither checks inline workflow commands. Both require version 1.25.0 and
use the same built-in rules with default settings. All diagnostics count,
including information and suppressed results. Exit 0 indicates clean input,
1 indicates findings and 2 indicates a setup or inventory failure.
