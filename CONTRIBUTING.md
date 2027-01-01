# Contributing to CommonSafe

This is a pre-release project. Contributions to CommonSafe's original source are offered under the same [Mozilla Public License 2.0](LICENSE). Submit only material that you have the right to contribute under that license; do not include employer-owned material, confidential information, actual vault data, credentials, or other people's private data. Existing third-party code retains its existing license and notices. Identify and document provenance and license terms for any proposed third-party addition.

Use synthetic fixtures, preserve applicable notices, and follow the repository's [code quality policy](docs/code-quality.md). Native interface changes must follow the [cross-platform native UI style guide](docs/native-ui-style-guide.md). Report suspected security issues privately as described in [SECURITY.md](SECURITY.md).

## Local lint quickstart

Run each command from the repository root after the linked setup steps.
These commands give local feedback. All required CI checks still apply.

| Changed files | Tool versions | Local check |
| --- | --- | --- |
| Rust | [Rust 1.100.0](docs/code-quality.md#code-quality-gates) | `cargo +1.100.0 fmt --all -- --check` and `cargo +1.100.0 clippy --locked --all-targets --all-features -- -D warnings` |
| Swift | SwiftLint 0.61.0 | `./ci/check-swift-style.sh` and `(cd apple && swiftlint lint --strict App Tests)` |
| Windows C++ | clang-tidy 19.1.5, CMake 3.25+ | [Configure and build with Ninja in Developer PowerShell](docs/code-quality.md#windows-c-static-lint-qualification) |
| Shell scripts and GitHub Actions | [ShellCheck 0.12.0 and actionlint 1.7.12](docs/code-quality.md#shell-and-github-actions-lint) | `sh ci/check-shell-workflows.sh` |
| Python CI helpers | [Ruff 0.17.8](docs/code-quality.md#python-ci-helper-lint) | `sh ci/check-python-style.sh` |
| PowerShell | [PSScriptAnalyzer 1.25.0](docs/code-quality.md#powershell-ci-helper-lint) | `pwsh -NoProfile -File ci/check-powershell.ps1` |
| YAML, TOML, JSON, XML and CMake | [CPython 3.13.9 and pinned packages](ci/config-lint.md) | `"$tools/env/bin/python" -I ci/check-config.py` |

## Record fictional fixture provenance

When adding or deliberately regenerating a fictional fixture, add a short
record to its fixture README. For an inline fixture, use a nearby test
comment or link to a record that identifies the fixture by test name.
See the [existing fixture inventory](docs/fixture-provenance.md) for recorded origins.

| Record | What to include |
| --- | --- |
| Origin and ownership | Identify the generator and version, the published test dataset and its terms, or the contributor who authored the input. Identify the team or contributor who maintains the fixture. |
| Creation or regeneration | Record the date and reference the commit or pull request that adds or regenerates the fixture. If the record ships in the same commit, that commit's history can supply the revision. |
| Intended test scope | Name the test target and what the fixture exercises. State whether the input is confined to test builds and note any feature or platform conditions. |
| Data handling | Confirm that the input was fabricated or came from an identified public test dataset and contains no actual credentials, user records, or vault data. Use fixture identifiers in records and logs. Leave credential-like values out. |
| Verification | Record the check, revision, target, features, platform, and result. When claiming test-only compilation, verify which inputs the corresponding non-test build actually includes. |

Before proposing a disposition for a scanner finding, tie the exact revision
and fixture identifier to the origin record and the applicable build
evidence. Resolve any gaps in the evidence first. Follow the existing
[quality policy](docs/code-quality.md) and keep sensitive details in the
[private reporting channel](SECURITY.md).

## Distribution

Before distributing compiled releases, associate each build with its corresponding tagged source, retain applicable license notices, and tell users how to obtain the covered source. The release process must also verify the distribution requirements for all included dependencies and platform components.
