# Commonsafe vault core

The prototype pins MIT-licensed keepass 0.17.0 and commits Cargo.lock. The library accepts in-memory KDBX data and provides a KDBX 4 writer under an experimental feature. This keeps filesystem access in clients and avoids adding a separate native cryptography build to each Apple and Windows target. Upstream supplies a published release and a library test suite. Cross-target acceptance still requires the client builds. [keepass 0.17.0](https://docs.rs/keepass/0.17.0/keepass/)

OneKeePass Core 0.26.1 brings shipping desktop and mobile experience. The repository carries GPLv3 license text. Its manifest includes vendored Botan, zlib, SFTP and WebDAV in the default dependency graph. Selecting it would require evaluating distribution licensing and building that larger graph across targets. The project license decision remains open. [OneKeePass Core](https://github.com/OneKeePass/onekeepass-core)

The open/lock ABI matches the repository C header. A successful open transfers ownership of a session to the handle registry. Lock closes the handle to new operations, waits for the active operation and drops the database. Handles are process-local and never reused. The registry remains available while a callback is running. Only exact encrypted bytes of the checked-in Interop and duplicate-title fixtures qualify for editing and serialization. Filenames, embedded metadata, and caller claims cannot confer write access. All other successfully parsed KDBX 4 inputs, including the serialized results, open read-only.

## Synthetic edit and save

Open the fixture and query `commonsafe_can_edit`. Select an entry UUID through `commonsafe_visit_entries`, then use `commonsafe_edit_entry` to update its title, username, URL or password in memory. Validation runs before mutation. An empty username, URL or password is accepted. Passwords are stored as protected fields. Edits preserve existing history without adding a revision. Reopening the original input discards session edits.

Use `commonsafe_generate_password` to generate 16 to 128 uniformly chosen ASCII characters from letters, digits, hyphen and underscore. The generator reads the operating system RNG through the already-locked getrandom dependency. Copy the password only inside the callback and apply it through a separate edit if accepted.

Use `commonsafe_save` to copy an encrypted KDBX snapshot inside its callback. The synthetic session retains its original unlock key in the library's zeroizing key type until lock. The core handles no filesystem operations. The adapter must check the active session and serialize save requests and their commits so an older snapshot cannot replace a newer one. As with reveal, a callback can deliver provisional bytes while lock is pending. Use its output only after a successful return and a current-session check.

Run from the repository root:

```sh
cargo test --locked
cargo run --locked --bin roundtrip -- /tmp/commonsafe-new-output.kdbx
python3 crates/commonsafe-core/tests/keepassxc.py
```

The CLI requires a new output path. The round-trip CLI exercises the C ABI. The independent test uses keepassxc-cli on PATH or at KEEPASSXC_CLI. It compares both fixtures before and after editing, normalizing the selected fields and KeePassXC-generated import timestamps. It also reads the Interop attachment bytes separately and checks protected field flags and password history. The fixture generator in examples records how the data was made. Re-running it writes a fresh synthetic vault with new identifiers and encryption randomness. Only replace the checked-in fixture after repeating compatibility checks.


## Remaining release checks

- Lock wipes unprotected field values on current entries using `zeroize`. The pinned library wipes its `DatabaseKey` and protected-value buffers on drop. Protected values are readable in process memory while the vault is unlocked. Review upstream decrypted and decompressed scratch buffers, unprotected history, attachments and metadata for wipe coverage. In release builds, trace identifiable synthetic values across unlock and lock, then check logs, crash artifacts, and persistent UI storage on each platform.
- Review how to bound parsing, decompression, and file-selected KDF work without excluding supported vaults. Test file size and resource limits with synthetic files and confirm that a rejected or cancelled unlock creates no session. The ABI can reject nulls, invalid UTF-8 and out-of-range lengths. Native callers still supply readable buffers and valid callbacks.
- Run release-client lifecycle checks on macOS, iPhone, iPad and Windows. Pause a read, request lock while it is pending, unlock again, and check that old results cannot display, copy, or fill. Repeat across app deactivation and system lock. The core can wait for borrowed buffers to expire. The clients own any copies.
- Before enabling personal-vault writes, build a versioned synthetic corpus covering supported KDBX variants and entries with XML extensions outside the library model. Use an independent reader to compare semantics after edit and save. Require evidence that unsupported data is preserved or that its presence prevents editing. Separately test adapter-level atomic replacement, stale file detection, interrupted saves and encrypted backup restore on each platform.

## Compatibility corpus

The [version 1 corpus](../../fixtures/compatibility-v1/README.md) records the tested read-only combinations, loss cases, regeneration commands and entry criteria for general writes. The existing Cargo and KeePassXC commands run the expanded checks.

## Supported open profile

Commonsafe accepts password-only KDBX 4.0 and 4.1. An open is refused outside the resource profile. The encrypted file limit is 32 MiB, the outer header limit is 64 KiB, and the expanded payload limit is 64 MiB. The reader caps embedded XML at 16 MiB, 48 nested elements and 400,000 reader events. Inner-header attachments are limited to 128 entries and 16 MiB per attachment within the payload budget.

AES-KDF is capped at ten million rounds. Argon2 is capped at 128 MiB, 64 passes and eight lanes, with a combined memory-times-passes ceiling of 512 MiB·passes. These are application availability limits. They do not recommend a KDF configuration for new vaults. The core allows one parse at a time. Cancellable opens check while waiting for that slot, before and after key derivation, between major parser stages, and during expanded reads and XML scanning. Key derivation and individual library calls such as cipher processing or XML model conversion run to their next checkpoint. Native clients discard results whose initiating operation is no longer active.

Browse and search accept queries up to 256 UTF-8 bytes. Each operation scans at most 8,192 groups and 16,384 entries, with an 8 MiB total title scan budget. It returns at most 2,048 matches and 1 MiB of title and breadcrumb text, with each title and breadcrumb limited to 4 KiB. If a limit is hit, the ABI returns failure and clients discard partial callbacks. A client can try a narrower query when the result budget is the limiting factor.
