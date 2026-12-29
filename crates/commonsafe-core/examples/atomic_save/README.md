# Synthetic atomic vault save

On macOS, run these commands from the repository root:

```sh
cargo run --locked --features synthetic-editor --example atomic_save
cargo test --locked --all-targets --features synthetic-editor
python3 crates/commonsafe-core/tests/atomic_save_keepassxc.py
```

The example accepts zero arguments. It seeds the checked-in encrypted fixture in a new private directory under `/private/tmp`, changes its synthetic entry, and prints the workspace, vault and recovery paths. The demo leaves its workspace for inspection. The independent check cleans up the workspace it creates and uses `keepassxc-cli` on PATH or the executable at `KEEPASSXC_CLI`. The standalone example and the isolated Mac editor share the same adapter.

## Save and recovery

1. Capture a source snapshot when loading the edit. It includes exact ciphertext, device and inode identity, size, and modification and change times. Acquire an exclusive advisory lock on a stable file in the workspace. Each cooperating save opens the same lock separately, and the OS releases it when the process exits.
2. Create a unique pending file using exclusive creation and mode 0600. Write the candidate ciphertext, sync the file and request a device flush, then reopen the file by name. Require exact byte equality and successful KDBX parsing with the synthetic key. Sync the directory. The original name still refers to the original vault.
3. Create and verify a separate 0600 recovery copy of the source snapshot using the same checks and flushes. Sync the directory before proceeding. Every attempt uses new artifact names, so retries preserve earlier recoveries. The backup is the editor's encrypted base, which can differ from the live vault in a conflict.
4. Reread the live file under the lock immediately before same-directory `renameat`. A mismatch or an unreadable, missing or unsafe source ends the attempt with a conflict. The disk version stays at its existing path when present, and the verified candidate and base copy remain available for review.
5. Sync the directory after replacement. An error before replacement leaves the destination alone. An error on the final sync reports that the new name is visible and durability is uncertain. Inspect the vault and backup before retrying a save in that state.

Files are opened relative to a pinned private directory descriptor. Names must be single path components. Opens refuse symlinks and reads reject hard links and nonregular files. The workspace is mode 0700. The boundary assumes the local temporary directory is trusted and processes running as the same user respect the workspace. Mode checks and advisory locking provide no isolation from a process that can modify this private directory. An uncoordinated writer can also act between the final check and rename. The file check and rename are separate operations.

Open a recovery copy as a vault to recover the prior contents. To restore it in place, first verify the copy, snapshot the current destination, and use the same replacement flow with the recovery ciphertext as the candidate. That also preserves the version being replaced. After a crash, verify any pending or backup artifact before using it. An interruption during a write can leave an incomplete file. The test exercises an in-place restore and a killed process after both artifacts are checked and flushed, immediately before replacement.

## Platform boundaries

- **macOS local files.** The example uses a same-directory rename and directory syncs. It requests `F_FULLFSYNC` for each regular artifact. The tests exercise process interruption on the local filesystem. Device power loss, directory creation persistence after a system crash, metadata and ACL transfer, and network mounts are outside this prototype's validation. [Apple fsync reference](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/fsync.2.html)
- **macOS, iOS and iPadOS document providers.** A native integration must keep any required security scope active throughout the coordinated access. Use the coordinator-supplied URL and perform the source recheck and replacement inside a coordinated write for replacement, or within the corresponding document API. Handle moves, placeholders and provider conflicts. Access to a selected file may provide no authority to create sidecars in its parent. Keep recoverable copies in app-controlled storage where appropriate, and verify same-volume staging and behavior for each provider separately. [Apple file coordination](https://developer.apple.com/documentation/foundation/nsfilecoordinator) · [Apple replacement coordination](https://developer.apple.com/documentation/foundation/nsfilecoordinator/writingoptions/forreplacing) · [Apple document picker](https://developer.apple.com/documentation/uikit/uidocumentpickerviewcontroller)
- **Windows.** A native prototype must verify handle-based path and reparse-point checks, permissions, sharing and delete access, and same-volume replacement. `ReplaceFileW` has distinct partial-failure states and its write-through flag is unsupported. A Windows adapter must check the three names after an uncertain result and test file flush, namespace recovery and concurrent edits on the target filesystem. [Microsoft ReplaceFileW reference](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew)
