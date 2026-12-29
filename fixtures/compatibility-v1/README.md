# Synthetic KDBX compatibility corpus, version 1

Every vault and credential here is synthetic. The corpus password is `commonsafe-corpus`. The nine KDBX 4.1 matrix fixtures contain the same nested groups, duplicate titles with distinct UUIDs, Unicode and whitespace, empty fields, a 6,144-byte UTF-8 password, a protected custom field, a history record and a binary attachment. A normal `CustomData` item has an application-defined key. The unknown-XML fixture additionally has unmodeled elements in the database metadata and a current entry.

| Input | Public Commonsafe ABI | Isolated writer and independent reader |
| --- | --- | --- |
| KDBX 4.1 with AES-256, ChaCha20 or Twofish, crossed with AES-KDF, Argon2d or Argon2id | Opens read-only. Browse and reveal resolve each duplicate title by its own UUID. | A single password edit preserved the full parsed model in all nine files. KeePassXC 2.7.12 verified the edit, protected flags, history, metadata, attachment bytes and remaining exported XML. |
| KDBX 4.0 with AES-256 and AES-KDF | Opens read-only. | KeePassXC opened it and verified the rich fixture data. The pinned Rust writer refused to serialize it. |
| KDBX 3.1 with AES-256 and AES-KDF | Unlock rejected with no session. | KeePassXC generated and reopened it. The pinned Rust reader also parsed it. |
| KDBX 4.1 with unknown XML elements | Opens read-only. | Both extension nodes disappeared in the isolated round-trip. The test compares the embedded XML using the known synthetic key. KeePassXC's XML export also skips those nodes, so matching exports cannot establish their preservation. |
| KDBX 4.1 with namespaced XML and `MasterKeyChangeForceOnce` | Opens read-only. Edit, snapshot and password generation are refused. | The embedded XML loses seven extension elements, two extension attributes and the forced master-key change setting even on an unedited save. Both parsed Rust models still compare equal. |
| KDBX 4.1 with a namespaced element directly under `Group` | Unlock rejected with no session. | The pinned Rust reader rejects the group child. KeePassXC opens it and its export omits the extension. |
| KDBX 4.1 with duplicate current-entry UUIDs | Unlock rejected with no session. | The pinned reader rejects the collision. A current entry and its history record can share a UUID. |
| Wrong password, truncated input, invalid signature or changed payload bytes | Unlock rejected with no session in the tested cases. | These cases are derived from the fixed matrix in memory. |

Eight matrix files use gzip. The Twofish/AES-KDF case tests uncompressed data. The matrix writer uses the same edit and snapshot methods as the core, with the key added only inside the unit-test executable. The normal ABI is tested separately for refusal of edits, encrypted snapshots and password generation on the readable corpus inputs.

## Where preservation fails

- `keepass` 0.17.0 reads embedded XML into typed structures with no storage for unrecognized XML. Its writer builds new XML from the Rust model. The namespaced fixture exercises the file, `Meta`, `Root`, group `Times`, a current `Entry`, a historical `Entry` and a `CustomData/Item`. The protected string `Value` and attachment-reference `Value` each carry an unknown attribute. The corresponding modeled fields, custom data, history and attachment survive. The discarded XML also includes the recognized KeePass setting `Meta/MasterKeyChangeForceOnce`, which the Rust `Meta` type omits. [KeePass XML draft](https://github.com/keepassxreboot/keepassxc-specs/blob/master/kdbx-xml/rfc.md)
- A direct child of `Group` is handled differently. The XML decoder expects a `Group` or `Entry` in its list of children, so the same extension name there prevents parsing. KeePassXC 2.7.12 opens all three extension fixtures and exports the same supported data as the plain seed, including the protected field and historical password. It also exports the same attachment bytes. Its export omits the extensions and the forced-change flag.
- The library's version check in `dump_kdbx4` rejects 4.0 before emitting bytes. Commonsafe's write eligibility now also requires an authenticated 4.1 model, so an unsupported-version session will refuse an edit before mutating any fields. The original byte-for-byte fixture allowlist remains the metadata preflight. A comparison of parsed models is insufficient for admitting files to that allowlist.

The format layer also has limits outside these fixtures. The pinned reader skips outer-header comments, rejects unknown outer and inner header IDs, and represents attachment flags using only the protection bit. It carries outer `PublicCustomData` through its configuration, but the new cases do not verify dictionary or header fidelity. The official format describes the header and the XML as separate parts of the file. [KDBX format specification](https://keepass.info/help/kb/kdbx.html)

`Database::get_xml` exposes the embedded XML for inspection. `Database::save` accepts only the modeled database, with no facility for passing raw XML or opaque header fields back to the writer. An XML tree writer can retain more information. The optional PyKeePass probe updates the existing password XML node in each of the two new fixtures and the 4.0 control, then compares the reopened version, canonical XML with only the edited text restored, and attachment bytes. The high-level password setter moved the field to the end of the entry in a separate probe, so the script uses the exposed XML tree. It verifies those cases in PyKeePass alone. It does not establish general fidelity for protected extensions, arbitrary headers, other configurations or native clients, so PyKeePass remains a test tool.

## Run the checks

From the repository root with locked Cargo dependencies available:

```sh
cargo test --locked --offline
KEEPASSXC_CLI=/path/to/keepassxc-cli python3 crates/commonsafe-core/tests/keepassxc.py
uv run --no-project --with pykeepass==4.1.1.post1 \
  python fixtures/compatibility-v1/verify_xml_writer.py
```

The second command can also find KeePassXC on PATH. It uses a temporary directory for outputs. The comparison normalizes the edited password and KeePassXC's import-generated metadata timestamps. Attachment export writes to a file to compare bytes directly. The bounded corpus tests use fixed fixtures and fixed malformed cases. They do not exercise general parser resource limits. The matrix uses 1,000 AES-KDF rounds or two Argon2 iterations with 1 MiB of memory and one lane for repeatable test runtimes.

To regenerate into a **new** directory, use KeePassXC CLI 2.7.12 and PyKeePass 4.1.1.post1:

```sh
uv run --no-project --with pykeepass==4.1.1.post1 \
  python fixtures/compatibility-v1/generate.py /tmp/commonsafe-corpus-v1-new
```

The Rust generator uses the locked keepass 0.17.0 library for the matrix. KeePassXC creates the 3.1 control. PyKeePass writes the 4.0, duplicate-UUID and extension cases from the synthetic AES/AES-KDF model. Generation reproduces the cases and their field values. Encrypted bytes and generated dates may vary. Review regenerated files and rerun the checks before updating checked-in fixtures.

## Criteria for enabling general writes

Only the two original, byte-for-byte `interop.kdbx` and `duplicates.kdbx` fixtures qualify for editing and snapshots. Every other readable combination remains read-only, including all corpus vaults and generated snapshots.

Before expanding write access, independently verify that the requested edit survives and that unedited data, including attachments, history, protection flags, identity, format settings and extensions, is preserved. If an extension or version cannot be preserved, the file must remain read-only. Establish limits and cancellation for parsing, decompression and file-selected KDF work. Verify atomic replacement, external edits, interrupted saves and encrypted backup restore through each native adapter, then complete the security review and release checks in the project plan. The corpus does not verify native app workflows, other providers' extensions, key files, hardware unlock or production-scale KDF settings.

On macOS arm64, a compiled C caller linked against the release static library also checked all 15 corpus files and the original Interop control through the public header. The corpus cases either rejected unlock or rejected save without a callback. The original Interop control emitted an encrypted snapshot. Native Apple and Windows UI, platform save and backup, and personal vaults were outside this verification.
