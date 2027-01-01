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

### Local fictional-vault lifecycle checkpoint (2026-12-30)

The base application revision `630624163b47393c60d21bb7091937d214435e4c`
and the two test-only mobile button-label corrections recorded with this
checkpoint were exercised locally. No ordinary distribution configuration
enabled the experimental editor.

| Destination | Verified local scope |
| --- | --- |
| Windows x64 | Persistent Debug build and five CTest checks; ordinary Release build and three CTest checks. Human-operated native close confirmation and two process restarts confirmed two fictional entries persisted and reopening allowed another edit and save. |
| macOS | Two focused headless dirty-close checks passed, including preservation of pending input after an unacknowledged save and clean close after an acknowledged save. |
| iPhone 17 Pro simulator, iOS 26.5 | Existing private-library lifecycle XCTest passed on a fresh disposable simulator after updating the obsolete Recycle Bin control labels. |
| iPad Pro 11-inch (M5) simulator, iOS 26.5 | The same existing lifecycle XCTest independently passed on a fresh disposable simulator. |

The mobile test verifies creation, saved entry readback, process restart,
reopening, moving one fictional entry to the Recycle Bin, saving, background
lock, and another restart. Both temporary simulators were removed afterward.
The initial simulator runs stopped at the obsolete button label; no product
code changed for the successful retry. The focused Mac headless check does
not establish native mobile notes editing or interrupted-save recovery.
Physical-device testing, other mobile smoke tests, independent security review,
and distribution qualification remain separate.

### Local fictional recovery and portable backup checkpoint (2026-12-30)

On revision `7aa6c7844c1b8591c0d939221b20610e9694a49b`, the existing
macOS native-model headless checks `--check-portable-restore` and
`--check-recovery-adoption` each completed successfully using the pinned
Rust 1.100.0 and Swift strict build and independent PyKeePass 4.1.1.post1
reader. The portable restore reported five passing checks; the recovery
adoption reported four. The committed snapshot, backup and restored copy
were verified byte-identical where expected; the retained draft and earlier
committed ciphertext were preserved. The independent reader reopened the
backup, restored copy, earlier and adopted commits, and retained fictional
draft. These are synthetic local model and file interoperability checks,
not a full KeePassXC GUI walkthrough or interrupted-save qualification on
every device.

The Windows experimental client retains earlier saved snapshots, but its
native interface does not yet provide the Apple editor's explicit portable
backup and recovery-review workflow. Physical iPhone/iPad recovery
acceptance and independent KeePassXC client testing remain unverified.

### Ordinary mobile notes persistence (2026-12-30)

The new focused `testOrdinaryNotesSurviveTwoRestarts` XCTest ran on
fresh iPhone 17 Pro and iPad Pro 11-inch (M5) simulators with iOS 26.5.
Both passed. The fictional multiline note survived a save and process
restart, a second edit survived another save and restart, and the other
entry displayed no note. No production application code or protection
changed. This closes the previously noted native simulator notes coverage
gap, not physical-device or interrupted-save recovery qualification.
The test and documentation change is based on application revision
`85fdcef9cb21e1ac657b6934035d6e375b3433c9`.

The subsequent `testDirtyBackPreservesOrdinaryPendingAndAppliedNotes`
XCTest also passed independently on both disposable iOS 26.5 simulators,
based on application revision
`0c57c631e399924dbaea7e2abfbd1bb2a2b514fb`. It verifies that Back refuses
to leave while input is pending or applied edits are unsaved, preserves
both kinds of fictional edits, and allows return to the chooser after an
acknowledged save. Reopening verified the saved note. All app protections
and production code were unchanged.

### Ordinary mobile client regression (2026-12-30)

Revision `c33213635adb310624fb656db689fa2251ebc082` was also built and
tested with the experimental library disabled. The existing
`testSampleBrowseSearchAndLock` and `testBackgroundLocksAndConceals`
XCTests passed independently on both iPhone 17 Pro and iPad Pro
11-inch (M5) iOS 26.5 simulators: four passing executions. This
qualifies the selected ordinary browse, search, and background lifecycle
regressions; it does not claim all smoke tests, physical-device or release
distribution acceptance.

## Distribution decisions still open

For each platform, name a packaging owner and an independent reviewer.
Record the chosen channel, package format and signing responsibilities
alongside the [build and test matrix](release-evidence.md). Keep decisions
separate from verified results. The options below are examples only.

- [ ] **macOS.** Choose the Mac App Store or direct distribution. For the
  store, identify who handles distribution signing and App Review. For
  direct downloads, specify the installer or disk image and who handles
  [Developer ID signing and notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
- [ ] **iPhone and iPad.** Define the audience for
  [TestFlight or App Store distribution](https://developer.apple.com/documentation/xcode/distributing-your-app-for-beta-testing-and-releases).
  Identify who will confirm program enrollment, bundle ID, signing and
  provisioning requirements. Plan separate physical installation checks
  for iPhone and iPad.
- [ ] **Windows x64.** Choose a [package format](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/packaging/)
  and a Store or direct download channel. For MSIX, document whether the
  [Store or publisher signs the package](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview).
  For a standalone installer, assign responsibility for publisher signing
  and updates.

## Before distribution

- [ ] **Independent review.** Have the reviewer compare the exact package
  and its contents with the recorded decisions, license inventory and
  installation evidence. Record unresolved findings. Independent security
  review remains pending and is required before primary-vault use.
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
  Check that users can find and follow the installation and update
  instructions with a screen reader and keyboard or touch navigation.
