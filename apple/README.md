# Commonsafe for Apple platforms

Open `Commonsafe.xcodeproj` in Xcode. Choose `CommonsafeMac` for macOS or `CommonsafeMobile` for iPhone and iPad. The project compiles the repository’s Rust core into a static library for the selected architectures and embeds the shared synthetic fixture. XcodeGen is only needed when regenerating the project after editing `project.yml`.

Install Xcode, its iOS platform and a simulator runtime, and rustup. On Apple silicon, prepare the SDK targets and fetch locked dependencies from the repository root:

```sh
rustup target add --toolchain 1.100.0 aarch64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim
rustup run 1.100.0 cargo fetch --locked
```

For a universal Mac release, also install `x86_64-apple-darwin`. For an Intel simulator build, install `x86_64-apple-ios`. Xcode keeps the Cargo build products in DerivedData.

## Adaptive mobile workspace

The Groups drawer lists paths from the current title results. Clearing search restores all entries. In compact windows only the active pane is mounted. Back restores the list using the visible group or entry and marks the last read entry until the group or query changes. The active vault button shows the source name. **Lock and manage vaults** locks through the existing lock-all action before returning to the chooser. New entry and Edit a copy require the existing separate-copy capability. Saving always targets a new encrypted file.

A landscape workspace at least 800 points wide and 460 points tall shows the list beside the detail. The list takes 31% of available width, bounded to 305–405 points. Portrait and smaller windows return to single-pane navigation. The same detail view hosts the draft across size changes. During editing the list is disabled and navigation actions are unavailable. Lock remains available.

Batch selection and batch actions remain a separate requirement. The ordinary vault has no qualified batch operation.

## Standalone layout tests

From the repository root on macOS with Xcode selected, run `sh apple/scripts/check-layout.sh` to run nine local suites with fictional content. This check needs no Rust build, simulator or app launch.

The seventh suite measures the desktop list count and empty message against the list background at 240 and 432 points in light and dark appearances, with default and 20-point inherited text. It checks a minimum 4.5:1 ratio in offscreen renders. On the tested Mac, assigning high-contrast Aqua appearances to a detached hosting view still yielded standard SwiftUI contrast. The suite does not verify Increase Contrast or change system settings.

Run `python3 apple/scripts/layout-coverage.py` for local LLVM execution counts across its fixed set of six presentation files. It runs the original six suites only, excluding desktop contrast, source presentation and registration. The helper excludes test harnesses and removes temporary profiles on exit. These counts describe only the fictional layout runs and do not measure app or iOS coverage.

For iOS, choose an already-booted simulator from `xcrun simctl list devices available` and run `sh apple/scripts/check-ios-layout.sh "$IPHONE_SIMULATOR_ID"` with its UDID. The script uses Python 3 to check the destination and runs only the fictional empty-list, group-heading, increased-contrast and compact control layout checks. It leaves simulator power state unchanged. Neither local runner launches the app or changes required CI checks.

## Build and verify

Run the following from the repository root with a logged-in Mac desktop. Choose available simulator IDs from `xcrun simctl list devices available`.
After fetching the locked Rust dependencies, export `CARGO_NET_OFFLINE=true` to build and run these checks offline.

```sh
xcodebuild -project apple/Commonsafe.xcodeproj -scheme CommonsafeMac \
  -destination 'platform=macOS' -parallel-testing-enabled NO test

xcodebuild -project apple/Commonsafe.xcodeproj -scheme CommonsafeMac \
  -destination 'generic/platform=macOS' -configuration Release CODE_SIGN_IDENTITY=- build

xcodebuild -project apple/Commonsafe.xcodeproj -scheme CommonsafeMobile \
  -destination "id=$IPHONE_SIMULATOR_ID" -destination "id=$IPAD_SIMULATOR_ID" \
  -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1 test

xcodebuild -project apple/Commonsafe.xcodeproj -scheme CommonsafeMobile \
  -destination 'generic/platform=iOS' -configuration Release CODE_SIGNING_ALLOWED=NO build
```

To try the app, choose **Open sample vault** and enter `commonsafe-test`. Choose an entry to see its username and URL. On iOS and iPadOS, **Copy password** copies the selected entry’s password while leaving its visibility unchanged. On macOS, manual lock closes unlocked vault sessions across app windows. **Reveal password** and **Conceal password** control visibility. Returning to the list clears the revealed password. **Choose vault…** opens a local file read-only.

The vault locks on leaving the active scene or after two minutes without input in its window. Locking clears the entry details, revealed password, master-password field, search query, and results. macOS also locks on workspace session resignation and system or display sleep. On iOS and iPadOS, a UIKit cover obscures the window for the app-switcher snapshot, and the protected-data notification also triggers a lock.

On iOS and iPadOS the system schedules copied passwords for expiration after 30 seconds and keeps the copy local to the device. macOS production builds disable password copy because the general pasteboard cannot provide those guarantees. A Debug test can use an explicitly named private pasteboard. The test adapter checks the ownership marker and change count before clearing on lock or expiry.

Each destination should report five smoke tests. The sample and duplicate-fixture tests cover password rejection, browsing, search, entry identity, concealment, and manual lock. A shared test checks inactivity lock. macOS additionally checks the copied value and expiry on a private pasteboard, including preservation of a newer copy with identical text. iOS and iPadOS additionally check the copy control and lock on backgrounding. The duplicate fixture button is available in Debug builds launched with `--duplicates-fixture`. A two-factor test uses `--totp-fixture` to check that codes display on request and clear when leaving the entry or locking the vault.

For a platform acceptance check with synthetic data, reveal a password, lock the screen, then confirm the vault requires the master password on return. On iOS and iPadOS, inspect the app-switcher preview and check clipboard expiry after backgrounding, both for an untouched copy and for a newer replacement.

If the Mac run reports zero tests, check the build results first. Add `-resultBundlePath /tmp/commonsafe-mac.xcresult` to the test command to capture a bundle at a new path, then inspect it with:

```sh
xcrun xcresulttool get build-results --path /tmp/commonsafe-mac.xcresult
xcrun xcresulttool get test-results summary --path /tmp/commonsafe-mac.xcresult
```

If Cargo reports `E0463` for a proc-macro dependency during **Build Rust vault core**, rerun with a fresh `-derivedDataPath`. The build script isolates Cargo from Xcode’s linker and strip settings, and a fresh path rebuilds the Rust artifacts with the pinned toolchain.

The generic iOS build produces an unsigned device bundle. To install on a personal device, select a development team in Xcode and build for the connected device.

## Synthetic vault editor on macOS

Run the **CommonsafeSyntheticEditor** scheme in Xcode. It has its own bundle identifier and builds a separate Mac app. For isolated validation alongside another build, use a fresh DerivedData directory and override `PRODUCT_BUNDLE_IDENTIFIER` with a unique value.

1. Choose **Create disposable copy** and unlock it with `commonsafe-test`. The app seeds a private temporary directory with the exact checked-in Interop fixture.
2. Choose an entry, select a field, and enter a replacement. **Generate password** fills a concealed 24-character draft. Choose **Apply edit** to stage the change for the selected entry UUID. **Discard draft** clears the current field before it is applied. **Discard changes and lock** drops every unsaved edit.
3. Choose **Save and lock** to write a separate encrypted file and preserve the source. On success, **Reopen saved copy read-only** opens the new ciphertext using the sample master password. To edit again, create another disposable copy.
4. Use **Show working copy** and **Show recovery copy** to find the files in Finder. Open both in KeePassXC with the sample master password. The working copy should contain the applied edits. The recovery copy contains the original fixture and can be opened independently.

If the working file changes after unlock, a detected conflict locks the editor and exposes the verified pending candidate and original recovery copy. A failure before the candidate is ready keeps the editor open for retry or discard. If the separate file is ready but the final directory sync fails, the app reports uncertain durability and locks the editor. The app discards unsaved edits when it loses focus. Closing the window releases the session. Encrypted files remain in the temporary directory for inspection and can be removed after verification.

The editor reads the exact Interop fixture and the separate ciphertext it produced in the current workspace. It generates its own artifact paths. The [atomic replacement experiment](../crates/commonsafe-core/examples/atomic_save/README.md) is separate from the editor and documents the limits of replacing a file when writers do not coordinate.

Run the automated core and adapter checks from the repository root:

```sh
cargo test --locked --all-targets --features synthetic-editor
python3 crates/commonsafe-core/tests/atomic_save_keepassxc.py
```
