# Candidate qualification and measurement contract

## Evidence at this checkpoint

| Requirement | Candidate responsibility | Verified local evidence | Before live cutover |
|---|---|---|---|
| Contributor links, format, lint inheritance and suppression policy | Linux quick and full Apple host entrypoints | Linux quick 3.74s; 40 existing helper tests and 23 links, all pass | Exact approved merge base/head, same policy and existing negative tests |
| Portable full Rust suite, including pinned fictional readers | Linux portable lane | 89/89 pass; exact identity match with old Linux suite, 126.29s fresh build/warm dependencies | Prove on hosted Ubuntu runner; no substitute for Apple tests |
| Apple host Rust warning and regression policy | Apple entrypoint | 237 pass/7 ignored on Dec 30 main; exact identity/outcome match; all six reader hooks configured | Confirm same target/features and fixture-reader execution on hosted Apple Silicon |
| Both iOS Rust target lint checks, established Swift style | Apple entrypoint | Device and simulator strict lint, pinned SwiftLint 0.61.0 all passed; entire Apple entrypoint 85.11s fresh build/warm dependencies | Validate the exact hosted toolchain/image and preserve both targets |
| Windows Rust lint and native x64 Release build/tests/artifacts | Windows entrypoint | Both lint checks, three exact CTest identities, two real artifact SHA256 hashes; 51.47s fresh build/warm dependencies | Compare same Windows image and cache state; prove full existing ordinary behavior |
| Existing Windows dependency audit | Explicit step in Windows candidate draft | Not executed during Windows ordinary local prototype | Validate exact pinned audit, advisory/input coverage, vendored accounting and result; never mark an unexecuted audit passed |
| Existing Windows interactive launch | Explicit hosted-only step in draft | Not executed locally to avoid foreground interaction | Actual hosted launch/close and artifact upload evidence |
| CodeQL, all five languages and both Apple builds | Existing independent workflow unchanged | Existing exact workflow and build scripts retained; no live scan run during redesign | Verify same required configuration, extraction/file coverage, scanner results and secure permissions |
| Sonar quality gate | Existing hosted analysis unchanged | Architecture reviewed, no live setting or scan changed | Verify exact required external provider and quality-gate contract |

All three ordinary entrypoints have fictional orchestration tests (Linux 4,
Apple 3, Windows 2). The root independently compared candidate Apple test
identities and outcomes on current main 423a478: exactly 237 passed and 7 ignored
on both on Dec 30. The Dec 29 historical pilot had 219 Apple passes and 89
shared Linux cases; the refreshed Linux inventory still needs hosting evidence.
The exact current application/test sources,
fixture corpus, Cargo lock/settings, existing CI workflows, and scanner scripts
are byte-identical to baseline. Only added prototype/test/documentation files
are present in the isolated candidate. The inactive workflow passed actionlint
1.7.12 and YAML parsing, but this is static validation, not hosted execution.

## Pilot plan, not authorization to activate

1. Use one immutable candidate revision and explicit baseline. Preserve all
   existing required checks and security controls while qualifying the design.
   A manual candidate run does not establish merge readiness or replace an
   existing check, even when its ordinary stages pass.
2. Pair the existing and candidate validation on the same exact inputs and
   hosted runner label/image, with representative documentation, Rust/core,
   Apple, Windows, and workflow changes. Compare actual test inventories,
   targets/features, independent reader execution, diagnostics, artifacts, and
   security scanner analysis coverage. Keep both existing and candidate
   checks while making this comparison; absent/unavailable/incomplete results
   are not successes. The owner must approve any activation or change to the
   check contract, and a rollback plan is required before migration.
3. Record the following using GitHub's supported run/runner performance
   metrics and the benchmark logs, avoiding custom CI evidence infrastructure:
   first actionable feedback from a known checkout; time until all required
   evidence completes; per-lane acquisition/queue, setup, compile, tests, and
   analysis time; total runner-minutes; median/p95/max plus counts of capacity
   cancellations, infrastructure errors, and genuine test failures. Measure
   cold setup separately from warmed dependency archives. Use multiple paired
   trials before attributing a difference to design. Target first useful
   feedback under two minutes and portable validation under ten minutes, not a
   promise of end-to-end completion when hosted Apple runners are scarce.
4. An explicit final review must show equal actual applicable validation and
   independently successful required analysis, a measurable improvement in
   elapsed time or runner consumption, no material tail-latency regression,
   and no loss of security/quality coverage. Keep rollback and prior workflow
   definitions available. Do not adopt change-based omission or alter release
   prerequisites on an unproven equivalence claim. Release automation is not a
   pre-release priority.

The ordinary Windows local baseline summed to 59.41s with a cold dependency
cache, versus 51.47s candidate with warmed dependencies. Do not treat that
difference as a proved runner speedup. The locally verified Linux and Apple
measurements are also not hosted job durations. Existing GitHub Actions
metrics, rather than additional custom reports, should establish the actual
queue and allocation benefits once a controlled pilot is approved.

### Dec 30 refreshed qualification

The offline Apple entrypoint on current main completed in 66 seconds with all
244 case identities and outcomes matching the independent local baseline (237
passed, 7 existing ignored); it also passed host strict lint, both iOS target
checks and SwiftLint. All seven Python orchestration tests, Ruff, ShellCheck
and actionlint passed. The two PowerShell scripts parse; PSScriptAnalyzer
reports five informational positional-parameter warnings in the entrypoint
and eight global-scope warnings in the standalone fictional-command test. The
test must run in an isolated PowerShell process, not be dot-sourced. Address
any future test-harness scope changes independently rather than changing a
working prototype for an advisory run.

The independent review identified two design questions before cutover: Linux
executes its quick checks twice, and the consolidated Windows job currently
runs dependency audit before lint, which can obscure first feedback when the
audit is unavailable. Measure the candidate as-is and preserve independent
required evidence; no current workflow or required check is replaced.
