# Release build and test evidence

Use one matrix for each full Git revision and build configuration. Put public
metadata in a JSON file, then run the offline recorder from the repository root.

```sh
python3 ci/release-evidence-matrix.py < evidence.json
```

This fictional example records a Mac build while leaving its tests unverified.

```json
{
  "revision": "1234567890abcdef1234567890abcdef12345678",
  "configuration": "Release",
  "records": [
    {
      "revision": "1234567890abcdef1234567890abcdef12345678",
      "configuration": "Release",
      "platform": "macOS",
      "architecture": "arm64",
      "destination": "hosted",
      "build": "passed",
      "test": "unverified",
      "timestamp": "2026-01-02T03:04:05Z",
      "evidence": "fictional-build-run-1"
    }
  ]
}
```

Use `passed`, `failed`, or `unverified` for build and test separately. Give
each platform one record with a UTC timestamp and a public run ID or other
public evidence reference. Two optional fields describe the run.

- `architecture` names the target architecture, such as `arm64` or `x86_64`.
  Use 1–32 ASCII letters, digits, underscores or hyphens, starting with a
  letter or digit.
- `destination` describes a device target (`simulator` or `physical`) or a
  runner (`hosted` or `local`). For a simulator on a hosted runner, use
  `simulator` and keep the runner details with the linked evidence.

Omit either field when unknown. The recorder prints `unspecified` for each
omitted field on a supplied record. It never infers or verifies context,
opens references, or changes outcomes. A record describes only one context
for both build and test. Keep additional destinations and test limitations
with the linked evidence. Leave out raw logs and personal data.

The matrix lists macOS, iPhone, iPad, and Windows in that order. It marks absent
records `missing`. Identical repeated records count once. Different records
for the same platform, including different contexts or separate attempts,
require manual reconciliation before recording a result.
Mixed revisions or configurations are rejected.

A matrix records the claims supplied by its author. It does not verify the
referenced artifacts, signing, packaging, or distribution, and it grants no
release approval. Follow the existing [quality checks](code-quality.md) and
[release contribution requirements](../CONTRIBUTING.md).

Run the recorder, link-checker, and local Clippy report tests together with
`./ci/test-local-helpers.sh`. Each suite uses fictional inputs.
