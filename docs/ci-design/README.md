# Offline CI candidate (pre-release)

`ordinary-workflow-proposal.yml` is an inert, manual qualification draft;
GitHub does not load workflows under this directory. It must not be moved or
activated without a separate reviewed migration plan. The intended ordinary
Linux, Apple Silicon, and Windows jobs are parallel and fail closed, on the
same checked-out revision. The manual pilot requires an exact ancestral base
SHA for the existing local lint policy comparison. It is not a proposed
change to required-check identities or production triggers yet.

**Independent security:** Do not replace or edit `.github/workflows/codeql.yml`
with this ordinary workflow. Its exact baseline blob is
`a2ff561bc996abe457b1113789d212e5f719a194`; all five language analyses remain
intact, including both Apple extraction builds. Retain the existing hosted
Sonar analysis and gate. The draft explicitly retains the existing dependency
audit and hosted Windows interactive launch check, neither of which was run
as part of the local ordinary Windows benchmark. No skip, suppression, fake
success, or branch-protection change is authorized. The future dependency audit
placement is a separate parity question, not a reason to remove the audit.

The draft deliberately runs the quick Linux checks before dependency setup and
again through the shared portable entrypoint. This makes the initial feedback
visible early while keeping one tested entrypoint; the repeated cheap checks
cost under four seconds locally. Hosted benchmark results, and existing
checks' exact activation/required identity contract, remain a future migration
review. No runtime tests, release packaging, or security scanner coverage have
been claimed from this static draft.

Official tag pins checked from upstream: checkout v7.0.1 and upload-artifact
v6.0.0 support Node 24. Existing setup-python and SwiftLint pins/checksum are
retained. The separate existing CodeQL workflow and security settings are
untouched. The draft was validated as an explicit file with actionlint 1.7.12;
Ruby YAML also parses it. No actual run was triggered.
