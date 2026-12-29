# Independent synthetic KDBX 4.1 corpus

Both fixtures are synthetic and use the public test password `commonsafe-corpus`. Their XML was authored with lxml and written by PyKeePass 4.1.1.post1 from its own blank database template. The fixtures use AES-256 and Argon2d with two iterations, 1 MiB and one lane for test speed.

- `pykeepass-rich-standard-key.kdbx` keeps the template's 64-byte ChaCha20 inner key. The isolated strict-profile test can verify and change one title.
- `pykeepass-rich.kdbx` was separately authored with the same content and the 32-byte ChaCha20 inner seed used by older CommonSafe builds. The same test verifies compatibility. The writer generates a fresh 64-byte seed for both candidates. Ordinary imports remain read-only for the fixtures and their candidates.

The test verifies protected custom strings, an unprotected `Email` custom string, nested groups, group and entry tags, expiry, protected history, custom icon bytes and name, opaque custom metadata, a tombstone, and shared live/history references to protected bytes. A second attachment has unprotected bytes. PyKeePass reads both title-only candidates and compares each one's complete decoded XML with its source after restoring the title in memory and ordering only the modeled string and binary field maps. It checks both attachment data and raw protection flags separately. It also reopens the separate rich CommonSafe-generated vault.

## Reproduce offline

Use an existing Python interpreter with PyKeePass 4.1.1.post1 and a locked local Cargo cache. From the repository root on macOS or another supported POSIX shell:

```sh
out=$(mktemp -d)
cp fixtures/compatibility-rich/*.kdbx "$out/"
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --lib independent_
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --lib rich_created_vault_reopens_without_dropping_untouched_fields
/path/to/existing/python3 -IB fixtures/compatibility-rich/check.py verify "$out"
cmp fixtures/compatibility-rich/pykeepass-rich.kdbx "$out/pykeepass-rich.kdbx"
cmp fixtures/compatibility-rich/pykeepass-rich-standard-key.kdbx "$out/pykeepass-rich-standard-key.kdbx"
```

To generate equivalent inputs, use `check.py generate` with a fresh existing directory. The script reopens each generated file with PyKeePass before publishing it exclusively. Fixture ciphertext can vary. Only encrypted specimens are saved. Keep the tracked inputs and the separately produced candidates distinct.

This fixture-specific comparison covers legacy and standard source seed lengths and verifies that new output uses the documented 64-byte seed. Strongbox-specific mappings for email, favorites or SSH and general write eligibility remain unverified. [KeePass inner encryption specification](https://keepass.info/help/kb/kdbx.html#innerenc)

## Verify the Strongbox-compatible field edit

The disposable macOS app-owned workspace test prepares the baseline and edited files. Use the existing offline interpreter described above:

```sh
out=$(mktemp -d)
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --lib --features synthetic-editor app_owned_strongbox_fields
/path/to/existing/python3 -IB fixtures/compatibility-rich/check.py verify-entry-fields "$out"
```

The verifier checks the exact `Favorite` tag, protected `Email` value, unchanged case variant, original entry version, protected attachment pool and the rest of the database. It uses conventions confirmed from pinned Strongbox source and PyKeePass as an independent KDBX reader.

## Verify app-owned icon assignment

The disposable macOS workspace test produces three encrypted specimens. It uses two distinct tiny synthetic PNG icons and exercises the clear state in retained history.

```sh
out=$(mktemp -d)
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --lib --features synthetic-editor app_owned_icons
/path/to/existing/python3 -IB fixtures/compatibility-rich/check.py verify-icons "$out"
```

The independent comparison checks built-in ID 68, both custom UUID links, the clear state, the complete custom icon pool and three new historical versions. It compares untouched XML and the protected attachment bytes after accounting for the intended edits.

## Verify KeeAgent linkage preservation

Use the macOS app-owned workspace test and the same local PyKeePass environment:

```sh
out=$(mktemp -d)
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --lib --features synthetic-editor app_owned_keeagent
/path/to/existing/python3 -IB fixtures/compatibility-rich/check.py verify-keeagent "$out"
```

The test uses a UTF-16 settings document following the pinned Strongbox writer, an inert payload, an unrelated attachment and an unsupported settings control. The verifier compares attachment bytes and flags, historical references and untargeted XML between separate encrypted snapshots after a normal title edit.

## Verify opaque passkey-field preservation

`pykeepass-passkey.kdbx` is an independently authored synthetic control based on the standard-key rich fixture. Every value is a fictional marker or metadata. The fixture contains no valid private key or credential. It covers passkey namespace case variations, a future field, backup flags, optional entry metadata, and historical data. Ordinary import remains read-only.

Run both the app-owned save test and the isolated independent-fixture comparison. Use a new private output directory and the existing PyKeePass environment.

```sh
out=$(mktemp -d)
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --all-features --lib app_owned_passkeys_stay_opaque
COMMONSAFE_RICH_TEST_OUTPUT="$out" cargo test --locked --offline --all-features --lib independent_passkey_fields
/path/to/existing/python3 -IB fixtures/compatibility-rich/check.py verify-passkeys "$out"
```

To generate an equivalent independent specimen use `check.py generate-passkeys` with a fresh directory. The generator loads only the tracked synthetic rich fixture. The verifier checks exact keys, values, protection and metadata in both encrypted generations, accounting only for the intended title edit and its pre-edit history version.

## Pinned app-authored Windows icon control

`commonsafe-authored-icons.kdbx` is the exact synthetic original from the app-owned icon workflow above. Its SHA-256 is `05514427ab4f91bdab50110674078945428aff19c34d4a`. It contains two tiny synthetic icons, two separate entry icon references, and one prior version. CTest passes the fixture to `check-draft`. The portable check verifies its identity and read-only reopening. The native persistent check publishes only those pinned bytes in a fresh test-owned NTFS store and exercises custom selection and recovery through the normal verified store path.
