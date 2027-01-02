# Windows audit-tool distribution renewal

The manual [provenance workflow](../.github/workflows/cargo-audit-provenance.yml) builds the pinned Windows `cargo-audit` executable on protected main, signs its digest and independently verifies the result. The producer requests 30-day GitHub Actions retention for that single executable. Use the server's actual expiry, which may be shorter under repository policy. This retention change alone does not switch the required Windows dependency audit away from its pinned source installation.

## Reviewed rotation

- Start renewal by day 21 or at least nine days before the actual expiry, whichever is earlier. Run the reviewed producer manually on protected main. Do not select the latest artifact by name, extend the expiry of a previously qualified artifact, or trust an unsigned download.
- Record the exact successful hosted run and attempt, source and signer revision, reviewed producer workflow, artifact identity, server timestamps, ZIP and executable SHA-256 digests, signed subject and invocation, tool version, architecture, and pinned published crate and lockfile input checks. Verify the artifact and the pinned verifier independently before executing it.
- When binary bytes or inputs change, independently build the original pinned source tool and compare the full audit and ordinary setup failures with fresh advisory data on the same application revision. Keep the complete application lockfile mapping and audit invocation unchanged. Review any changes to upstream build dependencies separately.
- Before adopting or updating the consumer, review all pin and cutoff changes together, exercise valid and unavailable or rejected artifact paths, verify fresh advisory evaluation, and measure both source and artifact provisioning in representative hosted Windows jobs. Audit or installation failure must still fail the required job. Never fall back because the audit itself fails.
- If an artifact is unavailable, expired, unverifiable or incompatible, the required audit must run from the original pinned source installation. A missed renewal may cost time, not security coverage. Revert adoption through normal review to restore the original source-only provisioning if necessary.

The consumer remains source-only until the integrated implementation and its acceptance evidence are reviewed and merged through the existing required checks. See [issue #43](https://github.com/CommonSafe/commonsafe/issues/43) for the proof and adoption criteria.
