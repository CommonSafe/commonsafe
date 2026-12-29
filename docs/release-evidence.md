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
public evidence reference. Record architecture, simulator or physical-device
context, and any test limitations with the evidence. Leave out raw logs and
personal data. The recorder never opens evidence references.

The matrix lists macOS, iPhone, iPad, and Windows in that order. It marks absent
records `missing`. Identical repeated records count once. Different records
for the same platform, including separate attempts, require manual reconciliation
before recording a result. Mixed revisions or configurations are rejected.

A matrix records the claims supplied by its author. It does not verify the
referenced artifacts, signing, packaging, or distribution, and it grants no
release approval. Follow the existing [quality checks](code-quality.md) and
[release contribution requirements](../CONTRIBUTING.md).

Run the recorder, link-checker, and local Clippy report tests together with
`./ci/test-local-helpers.sh`. Each suite uses fictional inputs.
