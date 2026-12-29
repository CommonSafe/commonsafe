# Release readiness checklist

CommonSafe is in [pre-release development](../README.md). Use fictional fixtures
for verification. The current development builds are unsuitable as a primary
vault or for storing real credentials. See the [security policy](../SECURITY.md)
and [implementation plan](../PLAN.md) for the remaining qualification work.

## Platform evidence

Record the exact revision, configuration, architecture, and device or runner
for each build and test. Record failures and unverified outcomes separately.
The checked-in guides establish the following development paths.

| Platform | Documented path | Distribution evidence still needed |
| --- | --- | --- |
| macOS | The [Apple guide](../apple/README.md) documents a local Release build and smoke tests. It lists the extra Rust target for a universal build. | Verify the final package, signing and notarization where applicable, and a fresh install. Test each architecture the package advertises. |
| iPhone and iPad | The [Apple guide](../apple/README.md) documents an unsigned device build and separate iPhone and iPad simulator tests. | Verify signing and distribution for the chosen channel. Record installation and runtime results on both physical device families. |
| Windows x64 | [Windows CI](../.github/workflows/windows.yml) builds Release, runs CTest and a launch smoke test, and archives the executable, DLL, and checksums. The [Windows guide](../windows/README.md) records earlier acceptance evidence. | Verify the chosen package, signing status, and installation on a clean Windows profile. |

The table describes build and test paths. Release signing, notarization,
packaging, store submission, and public distribution remain unverified here.
Keep the existing [quality checks](code-quality.md) alongside this evidence.

## Before distribution

- [ ] **Accessibility.** Record keyboard or touch navigation, focus order,
  accessible names, and screen-reader results for the packaged build. Include
  VoiceOver on Apple platforms and Narrator on Windows. Keep the results for
  each destination with the platform evidence.
- [ ] **Source and notices.** Match each artifact to its version, source tag,
  and checksum. Include the applicable [license](../LICENSE) and
  [third-party notices](../THIRD_PARTY_NOTICES.md). Follow the
  [contribution guide](../CONTRIBUTING.md) for source availability and
  dependency distribution review.
  Use the [declared Cargo license inventory](declared-license-inventory.md)
  as a starting point for reviewing the components in each shipped package.
- [ ] **Privacy disclosures.** Verify what the packaged app and bundled
  components collect, transmit, or retain. Review the public privacy notice
  and any store declarations against that evidence. Status pending.
- [ ] **Export classification.** Record the classification and any applicable
  distribution declarations after review. Status pending.
- [ ] **Release handoff.** Verify the listing or download page for the chosen
  channel. Check the version, supported platforms, installation instructions,
  and support links against the exact package. Keep pre-release limitations
  visible until qualification is complete.
