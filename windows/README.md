# Commonsafe for Windows

Build on x64 Windows with Visual Studio 2022 Desktop development with C++, a Windows SDK, CMake 3.20 or later, and rustup. The build uses Rust 1.100.0 from [the repository toolchain file](../rust-toolchain.toml) and the x86_64-pc-windows-msvc target. Run from the repository root in PowerShell.

```powershell
rustup toolchain install 1.100.0 --profile minimal --target x86_64-pc-windows-msvc
cmake -S windows -B build/windows -G "Visual Studio 17 2022" -A x64
cmake --build build/windows --config Release
ctest --test-dir build/windows -C Release --output-on-failure
./windows/check-launch.ps1 ./build/windows/Release/Commonsafe.exe
```

Keep Commonsafe.exe and commonsafe_core.dll together when extracting the Windows CI artifact. The client opens local files up to 512 MiB read-only. The native password dialog accepts up to 1024 UTF-16 code units. Lock vault or close the window to release the Rust session.

## Windows acceptance

Run both details checks with the same-group, same-title synthetic fixture:

```powershell
./windows/check-browse.ps1 -Executable ./build/windows/Release/Commonsafe.exe -Fixture ./fixtures/duplicates.kdbx -Duplicates
./windows/check-keyboard.ps1 -Executable ./build/windows/Release/Commonsafe.exe -Fixture ./fixtures/duplicates.kdbx -Duplicates
```

The browse check covers UUID-specific values, accessible field names and tab order, and clearing details on selection, filtering and lock. The keyboard check needs an interactive desktop to test selection, Alt+V to reveal and conceal, and Alt+L to lock. On that desktop, also verify that switching away or minimizing conceals a revealed password. Repeat with Narrator and verify that the concealed field is empty and skipped while tabbing. Native results for this details review are pending.

On a fresh offline Windows profile with the x64 Visual C++ runtime installed, launch the extracted executable. Using the keyboard, open `fixtures/interop.kdbx`, cancel the password prompt, then reopen and try a wrong password. Confirm the vault stays locked. Unlock with the synthetic password `commonsafe-test`, choose Lock vault, unlock again and close. Repeat with Narrator and check that the master password stays concealed. Confirm the fixture hash is unchanged. CI tests the file adapter against the Rust DLL and checks the main window opens and closes. The keyboard and Narrator checks require an interactive Windows desktop.

Commit `d3b8f09` passed the x64 Release build on Windows build 26300.9974 with Rust 1.100.0, MSVC 19.44 and Windows SDK 10.0.26100.0. CTest passed the synthetic fixture check (1/1), and the launch smoke test opened and closed the main window successfully. Interactive password-dialog and Narrator acceptance remain open.

The Windows client has been checked on an isolated development runner with synthetic fixtures. Hosted CI is an additional independent verification path; the remaining runtime and accessibility coverage is tracked separately.

Run `./windows/check-browse.ps1 -Executable ./build/windows/Release/Commonsafe.exe -Fixture ./fixtures/interop.kdbx` from the checkout to exercise the real dialogs and result tree. This passed against 9430f5f on the Windows runner, including search-to-tree tab order. The legacy managed UI Automation probe reported IsPassword=false. The native UI Automation regression check confirms the populated edit reports IsPassword=true and exposes no nonempty ValuePattern value. Live keyboard traversal and Narrator speech need separate verification.

The foreground keyboard walkthrough passed on the Windows console via a temporary interactive scheduled task. Run `windows/check-keyboard.ps1` with the same executable and fixture arguments as the browse test. The sequence opens the fixture, unlocks, searches, clears using Home then Shift+End and Backspace, traverses the results and locks. Ctrl+A did not clear the search in the initial run. Narrator audio remains unverified.

On 2026-11-23 the live console Narrator test passed for the synthetic unlock. Local playback transcription recognized the unlock dialog and master-password label, repeated “hidden” during typing, and recognized search and the synthetic group after unlock. Narrator was off initially and verified off afterward. This observation covers the tested Windows build and Narrator settings.

## Experimental test vaults

Enable the experiment in a separate Debug build using synthetic values. Create a test vault by name, add or rename an entry, and use **Save in memory**. Lock and reopen by selecting its name. The same editor can delete a selected entry after confirmation. Saved test vaults remain available until the process exits. The regular file chooser still opens arbitrary imports read-only.

```powershell
$env:CARGO_NET_OFFLINE = 'true'
cmake -S windows -B build/windows-draft -G "Visual Studio 17 2022" -A x64 -DCOMMONSAFE_EXPERIMENTAL_DRAFT=ON
cmake --build build/windows-draft --config Debug --target runtime check-draft
ctest --test-dir build/windows-draft -C Debug --timeout 60 --output-on-failure -R '^(fixture|duplicate-fixture|temporary-draft)$'
```

Native Windows execution is pending. The headless `temporary-draft` test is the first native gate. The ordinary Debug and Release builds omit the experimental controls and ABI. Keep persistent Windows vault creation gated until the private NTFS storage and recovery tests pass.

## Separate NTFS persistence fixture

With the Windows PC available for headless testing, build the fixture in a fresh build tree. The ordinary app, including its in-memory Debug experiment, does not use this backend.

```powershell
$env:CARGO_NET_OFFLINE = 'true'
cmake -S windows -B build/windows-ntfs-fixture -G "Visual Studio 17 2022" -A x64 -DCOMMONSAFE_TEST_NTFS=ON
if ($LASTEXITCODE -ne 0) { throw 'NTFS fixture configure failed' }
cmake --build build/windows-ntfs-fixture --config Debug --target check-ntfs-fixture
if ($LASTEXITCODE -ne 0) { throw 'NTFS fixture build failed' }
./windows/check-ntfs-fixture.ps1 -Executable ./build/windows-ntfs-fixture/ntfs-fixture/Debug/check-ntfs-fixture.exe
```

The suite creates uniquely named synthetic fixture directories directly under LocalAppData. Keep these directories and the logs until the run is reviewed. The fixture exercises independent-process recovery and opens recovered snapshots read-only. It only accepts a synthetic test workspace token. Native results are pending, and installed app persistence remains unavailable.

## App-owned synthetic test saves

To test persistence through the actual chooser, use a separate build with both Debug options explicitly enabled. The persistent build uses a name-selected, app-owned synthetic LocalAppData directory. It keeps earlier encrypted snapshots. A vault can be edited during its original creation session. Once locked or restarted, enter the same name to reopen the acknowledged app-owned synthetic snapshot for editing when eligible. Reopen by name refuses snapshots that fail its eligibility checks. Ordinary imports use the separate read-only path. Earlier snapshots are retained. Deliberate close prompts for an explicit choice if applied edits are unsaved; see the [close design and acceptance scope](../docs/windows-draft-close.md).

```powershell
$env:CARGO_NET_OFFLINE = 'true'
cmake -S windows -B build/windows-app-persistence -G "Visual Studio 17 2022" -A x64 -DCOMMONSAFE_EXPERIMENTAL_DRAFT=ON -DCOMMONSAFE_EXPERIMENTAL_PERSISTENCE=ON
if ($LASTEXITCODE -ne 0) { throw 'Persistent test app configure failed' }
cmake --build build/windows-app-persistence --config Debug --target runtime check-draft check-details
if ($LASTEXITCODE -ne 0) { throw 'Persistent test app build failed' }
ctest --test-dir build/windows-app-persistence -C Debug --timeout 60 --output-on-failure -R '^(fixture|duplicate-fixture|provisional-details|temporary-draft|persistent-draft-close)$'
```

Use a fresh synthetic name made of letters, digits, spaces or hyphens. Create it, add a fictional entry, and explicitly save. Quit and relaunch, type the same name, and reopen the saved vault. Add another fictional entry and save again. Quit and relaunch once more; verify both entries are present. On a dirty close, Keep open should preserve the applied changes; after a successful save, clean Close should exit. Separately verify the wrong password leaves the test vault locked, creating another vault with the same saved name is refused, and an ordinary imported snapshot remains read-only. The ordinary Debug and Release apps and the separate in-memory experiment keep their existing behavior.

**Local acceptance, 2026-12-30:** revision `630624163b47393c60d21bb7091937d214435e4c`, Windows x64, Rust 1.100.0, and MSVC 19.44 passed all five persistent Debug checks and all three ordinary Release checks. A human-operated native walkthrough confirmed Keep open, acknowledged save, clean Close, reopening and editing in a second process, and both saved fictional entries in a third process. This is pre-release local evidence; the independent security review, actual recovery and distribution qualification remain separate.
