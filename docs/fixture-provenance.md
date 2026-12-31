# Existing fictional fixture provenance

This inventory covers the 85 tracked files under `fixtures/` and the three
Rust harness files under `crates/commonsafe-core/tests/corpus/` on protected
main at `fa49888f1d926533ad54b5daa1a06508e1c0c9d9`. It includes tracked data,
expected results, documentation, Git attributes, generators, and checkers.
The 13 rows below account for 61 data or expected-result files and 27
support files. A wildcard covers the indicated directory only unless it
ends in `/**`. The XLSX subdirectories have separate rows.

The first public commit containing these paths was
`29175a3ba88db46c6e10374af383c5ce2a67d2a8` on 2026-12-28. That date
records the public import. The dates below are from earlier local development
history where available. The project's existing [fixture policy](../CONTRIBUTING.md#record-fictional-fixture-provenance)
applies when maintaining this inventory.

| Tracked paths | Data | Support | Documented origin and test use |
| --- | ---: | ---: | --- |
| `fixtures/*.kdbx` | 3 | 0 | Three CommonSafe-generated synthetic KDBX inputs for format round trip, duplicate identities, and TOTP. Each artifact and its corresponding generator first appeared together in local commits: `aeb31d6` (2026-11-22), `7f2470a` (2026-11-23), and `2581a9b` (2026-12-24). See [interop generator](../crates/commonsafe-core/examples/generate_fixture.rs), [duplicates generator](../crates/commonsafe-core/examples/generate_duplicates.rs), and [TOTP generator](../crates/commonsafe-core/examples/generate_totp.rs). |
| `fixtures/compatibility-v1/**` | 15 | 3 | The [corpus README](../fixtures/compatibility-v1/README.md) documents the nine Rust-generated matrix inputs, a KeePassXC 3.1 control, and the PyKeePass-authored version, duplicate-ID, and XML cases. Used by compatibility and preservation checks. |
| `fixtures/compatibility-rich/**` | 4 | 4 | The [rich corpus README](../fixtures/compatibility-rich/README.md) documents two lxml/PyKeePass files from a blank template, a fictional passkey variant derived from the rich fixture, and a pinned CommonSafe-generated icon control. Used by independent interoperability, metadata-preservation, and native icon checks. |
| `fixtures/authenticator-migration/**` | 4 | 2 | The [fixture README](../fixtures/authenticator-migration/README.md) identifies the two documented migration parts as authored from public RFC 6238 test vectors. Local checkpoint `7055f09b` (2026-12-28) and its design record identify the added foreign and conflicting parts as fictional native review inputs. Exact construction of those two refusal inputs is unrecorded. |
| `fixtures/browser-csv-import/**` | 3 | 2 | The development record for `e50f1012` (2026-12-27) identifies fictional Chrome, Firefox, and Apple-format inputs for preset parsing and separate encrypted staging. Exact authoring recipe is unrecorded. |
| `fixtures/compare-review/**` | 4 | 1 | The development record for `e92dbf45` (2026-12-28) identifies the checked-in attachments as fictional inputs for comparing and staging entries in the private Mac test editor. Exact authoring recipe is unrecorded. |
| `fixtures/native-import-review/**` | 3 | 1 | The development record for `7050250f` (2026-12-27) identifies project-authored fictional inputs for CSV/TSV mapping, malformed input refusal, and separate encrypted staging through the Mac test editor. Exact authoring recipe is unrecorded. |
| `fixtures/native-multi-import/**` | 2 | 1 | The development record for `5f1d287c` (2026-12-28) identifies the embedded fictional CSV and TSV as two forms of the same invented rows for multi-destination routing and separate staging. Exact authoring recipe is unrecorded. |
| `fixtures/recovery-review/**` | 0 | 2 | Checkers introduced in local commits `11f8c36` (2026-12-27) and `867d52e` (2026-12-28) for recovery review and portable backup acceptance. This directory contains no fixture payload. |
| `fixtures/spreadsheet-import/*` | 6 | 3 | The [migration corpus README](../fixtures/spreadsheet-import/README.md) traces the delimited fixtures to the independently authored Python CSV planning corpus. It documents the TSV derivative and malformed controls for mapping and refusal. The count includes the expected-result JSON. |
| `fixtures/spreadsheet-import/xlsx-parts/**` | 4 | 2 | The [workbook parts README](../fixtures/spreadsheet-import/xlsx-parts/README.md) records the source workbook, its digest, and how the four XML parts were selected and copied for typed worksheet tests. |
| `fixtures/spreadsheet-import/xlsx-packages/**` | 13 | 3 | The development record for `048bac62` (2026-12-28) documents [Python standard-library generation](../fixtures/spreadsheet-import/xlsx-packages/generate.py) from the fictional worksheet parts. The packages exercise supported workbook intake and refusal cases. Local checkpoint `baeabafc` added native staging verification. |
| `crates/commonsafe-core/tests/corpus/**` | 0 | 3 | Harness files introduced with the synthetic compatibility corpus in local commit `44e8b4b` (2026-12-24). They support format, ABI, and round-trip regression checks. This row inventories the three source files without making claims about the origin of individual inline values. |
| **Total** | **61** | **27** | **88 tracked files** |

The local development records establish intended fixture families and test
use. For browser, compare, native CSV/TSV, multipart Authenticator, and XLSX
packages, the tracked filename and blob lists also match the cited local
checkpoints that contain the complete families. Fourteen payloads across
five families have a documented fictional test purpose with no recorded
exact authoring recipe. Individual inline input provenance, individual
maintainers where unnamed, and exclusion from all non-test build
configurations were outside this inventory. Test use alone does not
establish build exclusion. No generation or payload inspection was needed
for this inventory.

Membership was rechecked on protected main at
`0957bb87a35f43f99ef75cbfea589eaf561a9c8a` on 2026-12-31. The same 88
tracked paths remain in scope. Seven support-file blobs changed (three Rust
harness files and four Python checkers); the other 81 blobs are unchanged.
This is a filename and Git-object metadata comparison, not new payload
inspection or fresh attestation of exact authoring recipes.

To compare membership against the recorded revision, use Git's filename
manifest. The result should have 88 distinct paths. Count only direct
children for the two rows with a single asterisk.

```sh
git ls-tree -r --name-only fa49888f1d926533ad54b5daa1a06508e1c0c9d9 -- \
  fixtures crates/commonsafe-core/tests/corpus
```
