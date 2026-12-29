#ifndef COMMONSAFE_SYNTHETIC_H
#define COMMONSAFE_SYNTHETIC_H
#include "commonsafe.h"

/* Only linked into experimental Mac builds. All calls and operations
   on an editor or its borrowed session must run serially on the UI thread.
   A live editor is required except for close, which also accepts NULL.
   Close locks the session and releases the editor. Encrypted files remain. */
typedef struct CommonsafeSyntheticEditor CommonsafeSyntheticEditor;
CommonsafeSyntheticEditor *commonsafe_synthetic_create(void);
CommonsafeSyntheticEditor *commonsafe_synthetic_create_duplicates(void);
void commonsafe_synthetic_close(CommonsafeSyntheticEditor *editor);
void commonsafe_synthetic_lock(CommonsafeSyntheticEditor *editor);
/* Borrowed handle until lock, save success/conflict/uncertain durability,
   another unlock, or close. Zero on failure. Only the editor owns the handle. */
uint64_t commonsafe_synthetic_unlock(CommonsafeSyntheticEditor *editor,
                                     const uint8_t *key, size_t length);
/* The source stays in place. Returns 0 for a separate verified saved copy,
   1 for a failed save, 2 if the source changed, or 3 for a separate copy with
   uncertain directory durability. Recorded artifact paths remain available. */
int32_t commonsafe_synthetic_save(CommonsafeSyntheticEditor *editor);
/* 0 active vault, 1 verified backup, 2 verified pending candidate.
   Calls receive once if the requested path exists in the editor's record.
   Follows the synchronous callback rules in commonsafe.h. */
void commonsafe_synthetic_path(const CommonsafeSyntheticEditor *editor, uint32_t artifact,
                               void *context,
                               void (*receive)(void *, const uint8_t *, size_t));
/* Provider-free sync checks on saved synthetic editor artifacts. Stage returns 1
   on durable success. State returns 1 for a local candidate or 2 for retained
   siblings. Observe takes another staged synthetic editor as a fake peer and
   returns 2 for conflict. Zero indicates that the requested check failed. */
int32_t commonsafe_synthetic_sync_stage(const CommonsafeSyntheticEditor *editor);
int32_t commonsafe_synthetic_sync_state(const CommonsafeSyntheticEditor *editor);
int32_t commonsafe_synthetic_sync_observe_peer(const CommonsafeSyntheticEditor *editor,
                                               const CommonsafeSyntheticEditor *peer);
#if defined(COMMONSAFE_SYNC_LIFECYCLE_FIXTURE)
/* Debug-only in-process fixture lifecycle. No caller supplies a path, server
   response, credential or remotely observed lineage. Counters count fake reads. */
typedef struct CommonsafeFixtureReadResult {
    int32_t state;
    uint32_t metadata_reads;
    uint32_t media_reads;
    uint32_t retained_peers;
} CommonsafeFixtureReadResult;
int32_t commonsafe_synthetic_read_fixture(CommonsafeSyntheticEditor *editor,
    const CommonsafeSyntheticEditor *peer, uint64_t session, uint32_t event,
    uint32_t mode, uint64_t now, uint64_t version, CommonsafeFixtureReadResult *result);
#endif
/* Removes an entry using the active, writable disposable fixture session. */
int32_t commonsafe_synthetic_delete_entry(CommonsafeSyntheticEditor *editor, const uint8_t *id16);
/* Compares two locked fixture-derived copies and retains the exact peer bytes.
   Visitor receives a borrowed UTF-8 title and a change kind from 1 to 6.
   Returns 0 on success. Uses the synchronous callback rules above. */
int32_t commonsafe_synthetic_sync_compare(const CommonsafeSyntheticEditor *current,
                                          const CommonsafeSyntheticEditor *comparison,
                                          void *context,
                                          void (*receive)(void *, uint32_t, const uint8_t *, size_t));
/* Creates an independent read-only KDBX copy from a retained review pair.
   Choice 1 selects the current copy. Choice 2 selects the comparison copy.
   Choice 3 combines only supported changes on different entries.
   Caller owns the returned editor. Returns NULL on failure. */
CommonsafeSyntheticEditor *commonsafe_synthetic_sync_recover(const CommonsafeSyntheticEditor *current,
                                                             const CommonsafeSyntheticEditor *comparison,
                                                             uint32_t choice);
#include "commonsafe_created.h"
#include "commonsafe_vault_checkup.h"
/* Private test library only. Run serially on the owner UI thread. The caller
   owns the review until merge_close, even after lock. Callbacks borrow metadata
   strings and, for rows permitting an entry choice, one exact UUID. Do not
   reenter the ABI from the callback. Discard output if visit returns failure.
   Values are never returned. Stage writes only the encrypted recovery slot. */
typedef struct CommonsafeMergeChoice {
    uint32_t row;
    uint8_t id[16];
} CommonsafeMergeChoice;
void *commonsafe_synthetic_merge_begin(const CommonsafeCreatedVault *, uint64_t session,
    const uint8_t *ids, size_t count, const uint8_t *survivor);
void commonsafe_synthetic_merge_close(void *review);
int32_t commonsafe_synthetic_merge_current(const CommonsafeCreatedVault *, const void *review);
int32_t commonsafe_synthetic_merge_visit(const CommonsafeCreatedVault *, const void *review,
    void *context, void (*visit)(void *, uint32_t, uint32_t, const uint8_t *, size_t, const uint8_t *));
int32_t commonsafe_synthetic_merge_stage(const CommonsafeCreatedVault *, const void *review,
    const CommonsafeMergeChoice *, size_t count, const uint8_t *notes, size_t notes_len, int32_t confirmed);
/* Private Mac test library only. Inputs select a compiled-in fictional source
   (1 CSV, 2 TSV, 3 Chrome, 4 Firefox, 5 Apple Passwords, 6 malformed test).
   Browser preset 0 detects an exact header, or use 1 Chrome, 2 Firefox, 3 Apple.
   For generic fixtures, pass five column codes in source order: 0 ignore,
   1 title, 2 URL, 3 username, 4 password, 5 notes.
   The owner closes the review. Calls are serialized on the owner UI thread.
   The visitor receives only row indexes and flags (blocked, literal review,
   separate account, inactive address, unknown source times, protected values).
   Do not reenter the ABI in the callback. Discard callbacks on failure.
   Stage choices use bits 1 add, 2 literal confirmed, 4 separate add confirmed.
   A successful stage writes only the separate recovery slot. */
typedef struct CommonsafeImportResult {
    uint32_t added;
    uint32_t skipped;
} CommonsafeImportResult;
void *commonsafe_synthetic_import_begin(const CommonsafeCreatedVault *, uint64_t session,
    const uint8_t *group16, uint32_t fixture, uint32_t preset, const uint8_t *mapping, size_t count);
void commonsafe_synthetic_import_close(void *review);
int32_t commonsafe_synthetic_import_current(const CommonsafeCreatedVault *, const void *review);
int32_t commonsafe_synthetic_import_visit(const CommonsafeCreatedVault *, const void *review,
    void *context, void (*visit)(void *, uint32_t, uint32_t));
int32_t commonsafe_synthetic_import_stage(const CommonsafeCreatedVault *, const void *review,
    const uint8_t *choices, size_t count, int32_t confirmed, CommonsafeImportResult *);
/* Private Mac test-library recovery review. Begin returns redacted counts and an owned review.
   Keep calls on the serialized owner thread; close even after lock. Confirm
   requires the exact live editing session, original commit and draft file. */
typedef struct CommonsafeRecoveryReviewSummary {
    uint32_t current_count;
    uint32_t draft_count;
} CommonsafeRecoveryReviewSummary;
void *commonsafe_synthetic_recovery_review_begin(const CommonsafeCreatedVault *, uint64_t session,
    CommonsafeRecoveryReviewSummary *);
int32_t commonsafe_synthetic_recovery_review_current(const CommonsafeCreatedVault *, const void *review);
int32_t commonsafe_synthetic_recovery_review_confirm(const CommonsafeCreatedVault *, void *review, int32_t confirmed);
void commonsafe_synthetic_recovery_review_close(void *review);
/* Adoption is a separate explicit confirmation on the checked one-time
   review. 0 committed, 1 refused, 2 manifest replaced but final durability
   uncertain. On 0 or 2 the editing session is revoked. Original ciphertext
   and the recovery record are retained. Reopen the workspace before use.
   matches_saved reports exact current ciphertext equality to a retained
   draft from an earlier head, after authenticated reopening. */
int32_t commonsafe_synthetic_recovery_review_adopt(CommonsafeCreatedVault *, void *review, int32_t confirmed);
int32_t commonsafe_synthetic_recovery_matches_saved(const CommonsafeCreatedVault *);
/* Masked comparison under the same review. Kind: 0 field, 1 attachment,
   2 metadata. Flags: 1 present, 2 protected, 4 individually revealable.
   Group numbers compare exact content only within a row. Size is reported
   only for attachments. Callback text is limited to allowed metadata.
   Reveal requires an exact source/row; OTP setup material is excluded.
   Discard callback results if the call fails. Do not reenter the ABI. */
int32_t commonsafe_synthetic_merge_compare_visit(const CommonsafeCreatedVault *, const void *review, void *,
    void (*visit)(void *, uint32_t, const uint8_t *, size_t, const uint8_t *, uint32_t, uint32_t,
                  size_t, const uint8_t *, size_t));
int32_t commonsafe_synthetic_merge_compare_reveal(const CommonsafeCreatedVault *, const void *review,
    const uint8_t *entry16, uint32_t kind, const uint8_t *key, size_t key_len, void *,
    void (*receive)(void *, const uint8_t *, size_t));
/* Private workbook fixtures 7 (Stored), 8 (Deflate), 9 (refused external
   link fixture). The catalog owns the exact source file and verified session.
   Close the catalog after using it. Close also revokes reviews it created.
   visit index zero lists worksheets. A nonzero index and exact UTF-8 name
   enumerate that worksheet's safe fixture headers. All indices are one-based.
   Workbook mappings add 6 (protected recovery code) and 7 (other information).
   Workbook row flags add 64 formula, 128 numeric, 256 missing mapped cell,
   512 explicit empty text. Review rows return zero-based worksheet positions.
   Use the existing import current/visit/stage/close on a workbook review.
   Review requires writable status storage: 0 success, 1 refusal, 2 preview limit. */
void *commonsafe_synthetic_workbook_open(const CommonsafeCreatedVault *, uint64_t session, uint32_t fixture);
void commonsafe_synthetic_workbook_close(void *catalog);
int32_t commonsafe_synthetic_workbook_visit(const CommonsafeCreatedVault *, const void *catalog,
    uint32_t index, const uint8_t *name, size_t len, void *, void (*visit)(void *, uint32_t, const uint8_t *, size_t));
void *commonsafe_synthetic_workbook_review(const CommonsafeCreatedVault *, const void *catalog,
    uint32_t index, const uint8_t *name, size_t len, const uint8_t *group16, const uint8_t *mapping, size_t count, int32_t *status);
/* Fixture-only copy to the fixed, empty portable-backup.kdbx leaf in
   the authenticated workspace. Review handles are caller-owned and serial.
   copy returns 0 for verified, 1 for refused, or 2 after an uncertain
   publication. A confirmed publication attempt is single-use. */
void *commonsafe_synthetic_backup_begin(const CommonsafeCreatedVault *, uint64_t session);
int32_t commonsafe_synthetic_backup_copy(const CommonsafeCreatedVault *, void *review, int32_t confirmed);
void commonsafe_synthetic_backup_close(void *review);
/* Private named test vault only. Length 16–128. Flags 1/2/4/8 require
   uppercase/lowercase/digit/symbol, respectively. Flag 16 omits 0 O 1 l I.
   At least one class is required. NULL/0 selects default symbols. Otherwise
   symbols points to a nonempty, unique subset of the default punctuation,
   with the symbol class enabled. The combined alphabet must contain at least
   two characters. The generated plaintext remains in Rust.
   Applies only to the selected unsaved draft. Cancel follows commonsafe_visit. */
int32_t commonsafe_synthetic_password_policy_apply(const CommonsafeCreatedVault *,
    uint64_t session, const uint8_t *entry16, uint64_t revision, size_t length, uint32_t flags,
    const uint8_t *symbols, size_t symbols_len, void *cancel_context, int32_t (*cancel)(void *));
/* Private Authenticator fixture; selectors 1/2 are the valid parts,
   3/4 exercise conflicting identity/content and 5 is malformed. */
typedef struct { uint32_t count, received, duplicate; } CommonsafeAuthProgress;
void *commonsafe_synthetic_auth_open(const CommonsafeCreatedVault *, uint64_t, const uint8_t *group16);
void commonsafe_synthetic_auth_close(void *);
int32_t commonsafe_synthetic_auth_current(const CommonsafeCreatedVault *, const void *);
int32_t commonsafe_synthetic_auth_part(const CommonsafeCreatedVault *, void *, uint32_t, CommonsafeAuthProgress *);
int32_t commonsafe_synthetic_auth_visit(const CommonsafeCreatedVault *, void *, void *, void (*)(void *, uint32_t, uint32_t));
int32_t commonsafe_synthetic_auth_stage(const CommonsafeCreatedVault *, void *, const uint8_t *, size_t,
    int32_t confirmed, void *cancel_context, int32_t (*cancel)(void *));
/* Private restore into a fresh noncatalog workspace. Status matches backup.
   Only a verified restore returns its borrowed local path to the visitor. */
void *commonsafe_synthetic_restore_begin(const CommonsafeCreatedVault *, uint64_t);
void commonsafe_synthetic_restore_close(void *);
int32_t commonsafe_synthetic_restore_copy(const CommonsafeCreatedVault *, void *, int32_t confirmed,
    void *context, int32_t (*cancel)(void *), void (*receive)(void *, const uint8_t *, size_t));
/* Private fixed-route rehearsal. Exactly three live binding records are
   required in Family, Ryland, Homelab order; all pointers are borrowed
   for the call. Row reports carry index/route/flags. Stage reports carry
   route/outcome/zero. Outcomes: 1 staged, 2 refused, 3 uncertain.
   An absent outcome is not attempted. Confirmation is one-shot. */
typedef struct { const CommonsafeCreatedVault *editor; uint64_t session; uint8_t group[16]; } CommonsafeBatchBinding;
typedef void (*CommonsafeBatchReport)(void *, uint32_t, uint32_t, uint32_t);
void *commonsafe_synthetic_batch_open(const CommonsafeBatchBinding *, uint32_t fixture);
void commonsafe_synthetic_batch_close(void *);
int32_t commonsafe_synthetic_batch_rows(const void *, const CommonsafeBatchBinding *, void *, CommonsafeBatchReport);
int32_t commonsafe_synthetic_batch_stage(void *, const CommonsafeBatchBinding *, const uint8_t *, size_t,
    int32_t confirmed, void *, int32_t (*cancel)(void *), CommonsafeBatchReport);
#endif
