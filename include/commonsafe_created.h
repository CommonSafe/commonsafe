#ifndef COMMONSAFE_CREATED_H
#define COMMONSAFE_CREATED_H
#include "commonsafe.h"
#include "commonsafe_custom_fields.h"
#include "commonsafe_entry_fields.h"
#include "commonsafe_icons.h"
#include "commonsafe_attachments.h"
#include "commonsafe_groups.h"
#include "commonsafe_classification.h"
#include "commonsafe_history.h"
#include "commonsafe_recycle.h"
#include <TargetConditionals.h>

/* Isolated editor prototype. Editing after restart requires a private workspace
   code, its verified commit, and successful password authentication.
   Saves publish new encrypted copies in a private workspace.
   An ordinary reopen is read-only. Resume verifies the exact latest authored copy.
   Strings are UTF-8. All calls are serial on the UI thread. The editor owns its
   borrowed handles and closes them on lock, reopen, or close. */
typedef struct CommonsafeCreatedVault CommonsafeCreatedVault;
#if TARGET_OS_OSX
CommonsafeCreatedVault *commonsafe_created_vault_new(const uint8_t *password, size_t length);
/* Temporary fixture creation with the same handle/null result. Optional cleanup_status
   points to one initialized byte disjoint from password. Every return writes 1 if the
   secondary workspace cleanup failed, or 0 if no cleanup failure was reported. */
CommonsafeCreatedVault *commonsafe_created_vault_new_with_cleanup_status(
    const uint8_t *password, size_t length, uint8_t *cleanup_status
);
/* One separate encrypted draft for an existing committed workspace.
   Saving requires an editing session. Opening requires a locked editor and
   its password and returns a borrowed, read-only handle. */
int32_t commonsafe_created_vault_save_recovery(const CommonsafeCreatedVault *);
uint64_t commonsafe_created_vault_open_recovery(CommonsafeCreatedVault *, const uint8_t *, size_t);
/* Explicitly discard exactly the authenticated draft open in this session. */
int32_t commonsafe_created_vault_discard_recovery(CommonsafeCreatedVault *, uint64_t session);
#endif
void commonsafe_created_vault_close(CommonsafeCreatedVault *editor);
uint64_t commonsafe_created_vault_session(const CommonsafeCreatedVault *editor);
void commonsafe_created_vault_lock(CommonsafeCreatedVault *editor);
int32_t commonsafe_created_vault_add(const CommonsafeCreatedVault *editor, const uint8_t *title, size_t length);
/* Notes are available only through the app-created editor. The visitor borrows
   the notes for the call. Lock revokes access. An empty edit clears the notes. */
int32_t commonsafe_created_vault_edit_notes(const CommonsafeCreatedVault *editor,
                                           const uint8_t id[16], const uint8_t *value, size_t length);
int32_t commonsafe_created_vault_notes(const CommonsafeCreatedVault *editor, const uint8_t id[16],
                                      void *context, void (*receive)(void *, const uint8_t *, size_t));
/* Set a validated otpauth TOTP URI on an app-created entry.
   A null URI at zero length explicitly removes its current enrollment. */
int32_t commonsafe_created_vault_edit_totp(const CommonsafeCreatedVault *editor,
                                           const uint8_t id[16], const uint8_t *uri, size_t length);
/* Requires an active app-owned editor and an exact entry UUID.
   Visit supplies names and protection only. Reveal only in response to the
   user's selection of the exact field on the current selected entry, and clear
   its result on selection or lock. An empty value still invokes the callback.
   Apply accepts 1–32 operations on one entry and validates the full sequence
   first. Names and values are bounded UTF-8. Rename keeps value and protection. */
int32_t commonsafe_created_vault_custom_visit(const CommonsafeCreatedVault *, const uint8_t id[16],
    void *, commonsafe_custom_name_visitor);
int32_t commonsafe_created_vault_custom_reveal(const CommonsafeCreatedVault *, const uint8_t id[16],
    const uint8_t *name, size_t name_len, void *, commonsafe_custom_value_visitor);
int32_t commonsafe_created_vault_custom_apply(const CommonsafeCreatedVault *, const uint8_t id[16],
    const CommonsafeCustomEdit *changes, size_t count);
/* Metadata writes output only on success. Apply and reveal require the selected
   entry's current revision. Reveal supplies the exact Email value, including a saved empty
   value, for the callback only. Keep/remove require a null email and zero
   length. Set requires a nonempty value of at most 4096 UTF-8 bytes. */
int32_t commonsafe_created_vault_entry_fields(const CommonsafeCreatedVault *, const uint8_t id[16],
    CommonsafeEntryFieldState *);
int32_t commonsafe_created_vault_email_reveal(const CommonsafeCreatedVault *, const uint8_t id[16],
    uint64_t revision, void *, commonsafe_email_visitor);
int32_t commonsafe_created_vault_entry_fields_apply(const CommonsafeCreatedVault *, const uint8_t id[16],
    const CommonsafeEntryFieldEdit *);
/* Only the unlocked app-owned editor may access its selected live entry.
   Visit returns name, byte length and protection. Read one exact selected
   name with an explicit user action. Apply is atomic for up to 16 edits.
   Names are UTF-8 labels. The caller owns all input bytes for the call. */
int32_t commonsafe_created_vault_entry_icon(const CommonsafeCreatedVault *, const uint8_t id[16], CommonsafeIconState *);
int32_t commonsafe_created_vault_entry_icon_apply(const CommonsafeCreatedVault *, const uint8_t id[16], const CommonsafeIconState *);
int32_t commonsafe_created_vault_custom_icon_visit(const CommonsafeCreatedVault *, void *, commonsafe_icon_visitor);

int32_t commonsafe_created_vault_attachment_visit(const CommonsafeCreatedVault *, const uint8_t id[16],
    void *, commonsafe_attachment_metadata_visitor);
int32_t commonsafe_created_vault_attachment_read(const CommonsafeCreatedVault *, const uint8_t id[16],
    const uint8_t *name, size_t name_len, void *, commonsafe_attachment_bytes_visitor);
int32_t commonsafe_created_vault_attachment_apply(const CommonsafeCreatedVault *, const uint8_t id[16],
    const CommonsafeAttachmentEdit *changes, size_t count);
/* Available only on a verified, unlocked app-owned editor. Apply changes
   the session atomically for a batch of up to 16, without deleting groups.
   The root cannot be renamed or moved. Moves retain the exact UUID. */
int32_t commonsafe_created_vault_hierarchy_visit(const CommonsafeCreatedVault *, void *,
    commonsafe_hierarchy_visitor);
int32_t commonsafe_created_vault_hierarchy_apply(const CommonsafeCreatedVault *,
    const CommonsafeGroupEdit *, size_t count);
int32_t commonsafe_created_vault_classification_visit(const CommonsafeCreatedVault *,
    uint32_t kind, const uint8_t id[16], void *, commonsafe_tag_visitor, commonsafe_expiry_visitor);
int32_t commonsafe_created_vault_classification_apply(const CommonsafeCreatedVault *,
    uint32_t kind, const uint8_t id[16], const CommonsafeClassificationEdit *);
int32_t commonsafe_created_vault_history_visit(const CommonsafeCreatedVault *,
    const uint8_t id[16], void *, commonsafe_history_visitor);
int32_t commonsafe_created_vault_history_snapshot(const CommonsafeCreatedVault *, const uint8_t id[16]);
int32_t commonsafe_created_vault_history_inventory(const CommonsafeCreatedVault *,
    const uint8_t id[16], void *, commonsafe_history_usage_visitor, commonsafe_history_visitor);
int32_t commonsafe_created_vault_history_restore_selected(const CommonsafeCreatedVault *,
    const CommonsafeHistorySelection *);
int32_t commonsafe_created_vault_history_remove_selected(const CommonsafeCreatedVault *,
    const CommonsafeHistorySelection *);
int32_t commonsafe_created_vault_recycle_visit(const CommonsafeCreatedVault *,
    void *, commonsafe_recycle_visitor);
int32_t commonsafe_created_vault_recycle_restore(const CommonsafeCreatedVault *,
    uint64_t expected_session, uint64_t expected_revision, const uint8_t id[16]);
/* Moves the entry to the configured recycle bin. */
int32_t commonsafe_created_vault_delete(const CommonsafeCreatedVault *editor, const uint8_t entry_id[16]);
int32_t commonsafe_created_vault_save(CommonsafeCreatedVault *editor);
uint64_t commonsafe_created_vault_reopen_read_only(CommonsafeCreatedVault *editor, const uint8_t *password,
                                                  size_t length);
uint64_t commonsafe_created_vault_resume_editing(CommonsafeCreatedVault *editor, const uint8_t *password,
                                                size_t length);
#if TARGET_OS_OSX
CommonsafeCreatedVault *commonsafe_created_vault_open_owned(const uint8_t *code, size_t code_length,
                                                            const uint8_t *password, size_t length);
#endif
void commonsafe_created_vault_code(const CommonsafeCreatedVault *editor, void *context,
                                   void (*receive)(void *, const uint8_t *, size_t));
#if TARGET_OS_OSX
void commonsafe_created_vault_path(const CommonsafeCreatedVault *editor, void *context,
                                   void (*receive)(void *, const uint8_t *, size_t));
#endif
/* Prototype library handles own a private application-support root or a
   separately injected test root. Vault IDs are exactly 16 bytes. Callbacks
   synchronously borrow their buffers. Only library-owned vaults may reopen. */
typedef struct CommonsafeCreatedLibrary CommonsafeCreatedLibrary;
#if TARGET_OS_OSX
CommonsafeCreatedLibrary *commonsafe_created_library_open(void);
#elif TARGET_OS_IOS
CommonsafeCreatedLibrary *commonsafe_created_library_open_mobile(const uint8_t *path, size_t length);
#endif
#if TARGET_OS_OSX
CommonsafeCreatedLibrary *commonsafe_created_library_new_test(void);
#endif
#if TARGET_OS_OSX
CommonsafeCreatedLibrary *commonsafe_created_library_open_test(const uint8_t *id16);
#endif
void commonsafe_created_library_close(CommonsafeCreatedLibrary *library);
#if TARGET_OS_OSX
void commonsafe_created_library_test_id(const CommonsafeCreatedLibrary *library, void *context,
                                         void (*receive)(void *, const uint8_t *, size_t));
#endif
int32_t commonsafe_created_library_list(const CommonsafeCreatedLibrary *library, void *context,
                                        void (*receive)(void *, const uint8_t *, const uint8_t *, size_t));
CommonsafeCreatedVault *commonsafe_created_library_new_vault(const CommonsafeCreatedLibrary *library,
                                                             const uint8_t *label, size_t label_length,
                                                             const uint8_t *password, size_t password_length);
CommonsafeCreatedVault *commonsafe_created_library_open_vault(const CommonsafeCreatedLibrary *library,
                                                              const uint8_t *id16,
                                                              const uint8_t *password, size_t password_length);
#endif
