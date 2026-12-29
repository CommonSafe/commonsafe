#ifndef COMMONSAFE_DRAFT_H
#define COMMONSAFE_DRAFT_H
#include "commonsafe.h"
#include "commonsafe_custom_fields.h"
#include "commonsafe_entry_fields.h"
#include "commonsafe_icons.h"
#include "commonsafe_attachments.h"
#include "commonsafe_groups.h"
#include "commonsafe_classification.h"
#include "commonsafe_history.h"
#include "commonsafe_recycle.h"

/* Experimental, process-local authoring. Only snapshots returned by draft_save
   can reopen for writing. No paths, bytes import or persistence are provided.
   The caller must retain input handles across worker calls, cancel outstanding
   work on lock, and discard results from the old session before publication.
   Cancellation callbacks only return status and must not call the ABI. */
#ifdef __cplusplus
extern "C" {
#endif
typedef struct CommonsafeDraftEditor CommonsafeDraftEditor;
typedef struct CommonsafeDraftSnapshot CommonsafeDraftSnapshot;
CommonsafeDraftEditor *commonsafe_draft_create(const uint8_t *, size_t);
CommonsafeDraftEditor *commonsafe_draft_open(const CommonsafeDraftSnapshot *, const uint8_t *,
                                           size_t, void *, int32_t (*)(void *));
CommonsafeDraftSnapshot *commonsafe_draft_save(const CommonsafeDraftEditor *, void *,
                                             int32_t (*)(void *));
uint64_t commonsafe_draft_session(const CommonsafeDraftEditor *);
int32_t commonsafe_draft_add(const CommonsafeDraftEditor *, const uint8_t *, size_t);
/* Updates the selected entry atomically. A null replacement keeps its password.
   A non-null replacement with zero length clears it. Notes use LF line endings. */
int32_t commonsafe_draft_edit_fields(const CommonsafeDraftEditor *, const uint8_t id[16],
    const uint8_t *username, size_t username_len, const uint8_t *url, size_t url_len,
    const uint8_t *notes, size_t notes_len, const uint8_t *replacement, size_t replacement_len);
int32_t commonsafe_draft_notes(const CommonsafeDraftEditor *, const uint8_t id[16], void *,
    void (*)(void *, const uint8_t *, size_t));
/* Sets a validated protected otpauth TOTP URI. Null at zero length removes it. */
int32_t commonsafe_draft_edit_totp(const CommonsafeDraftEditor *, const uint8_t id[16],
                                  const uint8_t *uri, size_t length);
/* Requires an active app-owned editor and an exact entry UUID.
   Visit supplies names and protection only. Reveal only in response to the
   user's selection of the exact field on the current selected entry, and clear
   its result on selection or lock. An empty value still invokes the callback.
   Apply accepts 1–32 operations on one entry and validates the full sequence
   first. Names and values are bounded UTF-8. Rename keeps value and protection. */
int32_t commonsafe_draft_custom_visit(const CommonsafeDraftEditor *, const uint8_t id[16],
    void *, commonsafe_custom_name_visitor);
int32_t commonsafe_draft_custom_reveal(const CommonsafeDraftEditor *, const uint8_t id[16],
    const uint8_t *name, size_t name_len, void *, commonsafe_custom_value_visitor);
int32_t commonsafe_draft_custom_apply(const CommonsafeDraftEditor *, const uint8_t id[16],
    const CommonsafeCustomEdit *changes, size_t count);
/* Metadata writes output only on success. Apply and reveal require the selected
   entry's current revision. Reveal supplies the exact Email value, including a saved empty
   value, for the callback only. Keep/remove require a null email and zero
   length. Set requires a nonempty value of at most 4096 UTF-8 bytes. */
int32_t commonsafe_draft_entry_fields(const CommonsafeDraftEditor *, const uint8_t id[16],
    CommonsafeEntryFieldState *);
int32_t commonsafe_draft_email_reveal(const CommonsafeDraftEditor *, const uint8_t id[16],
    uint64_t revision, void *, commonsafe_email_visitor);
int32_t commonsafe_draft_entry_fields_apply(const CommonsafeDraftEditor *, const uint8_t id[16],
    const CommonsafeEntryFieldEdit *);
/* Only the unlocked app-owned editor may access its selected live entry.
   Visit returns name, byte length and protection. Read one exact selected
   name with an explicit user action. Apply is atomic for up to 16 edits.
   Names are UTF-8 labels. The caller owns all input bytes for the call. */
int32_t commonsafe_draft_entry_icon(const CommonsafeDraftEditor *, const uint8_t id[16], CommonsafeIconState *);
int32_t commonsafe_draft_entry_icon_apply(const CommonsafeDraftEditor *, const uint8_t id[16], const CommonsafeIconState *);
int32_t commonsafe_draft_custom_icon_visit(const CommonsafeDraftEditor *, void *, commonsafe_icon_visitor);

int32_t commonsafe_draft_attachment_visit(const CommonsafeDraftEditor *, const uint8_t id[16],
    void *, commonsafe_attachment_metadata_visitor);
int32_t commonsafe_draft_attachment_read(const CommonsafeDraftEditor *, const uint8_t id[16],
    const uint8_t *name, size_t name_len, void *, commonsafe_attachment_bytes_visitor);
int32_t commonsafe_draft_attachment_apply(const CommonsafeDraftEditor *, const uint8_t id[16],
    const CommonsafeAttachmentEdit *changes, size_t count);
/* Available only on a verified, unlocked app-owned editor. Apply changes
   the session atomically for a batch of up to 16, without deleting groups.
   The root cannot be renamed or moved. Moves retain the exact UUID. */
int32_t commonsafe_draft_hierarchy_visit(const CommonsafeDraftEditor *, void *,
    commonsafe_hierarchy_visitor);
int32_t commonsafe_draft_hierarchy_apply(const CommonsafeDraftEditor *,
    const CommonsafeGroupEdit *, size_t count);
int32_t commonsafe_draft_classification_visit(const CommonsafeDraftEditor *,
    uint32_t kind, const uint8_t id[16], void *, commonsafe_tag_visitor, commonsafe_expiry_visitor);
int32_t commonsafe_draft_classification_apply(const CommonsafeDraftEditor *,
    uint32_t kind, const uint8_t id[16], const CommonsafeClassificationEdit *);
int32_t commonsafe_draft_history_visit(const CommonsafeDraftEditor *,
    const uint8_t id[16], void *, commonsafe_history_visitor);
int32_t commonsafe_draft_history_snapshot(const CommonsafeDraftEditor *, const uint8_t id[16]);
int32_t commonsafe_draft_history_inventory(const CommonsafeDraftEditor *,
    const uint8_t id[16], void *, commonsafe_history_usage_visitor, commonsafe_history_visitor);
int32_t commonsafe_draft_history_restore_selected(const CommonsafeDraftEditor *,
    const CommonsafeHistorySelection *);
int32_t commonsafe_draft_history_remove_selected(const CommonsafeDraftEditor *,
    const CommonsafeHistorySelection *);
int32_t commonsafe_draft_recycle_visit(const CommonsafeDraftEditor *,
    void *, commonsafe_recycle_visitor);
int32_t commonsafe_draft_recycle_restore(const CommonsafeDraftEditor *,
    uint64_t expected_session, uint64_t expected_revision, const uint8_t id[16]);
/* Moves the entry to the configured recycle bin. */
int32_t commonsafe_draft_delete(const CommonsafeDraftEditor *, const uint8_t id[16]);
void commonsafe_draft_close(CommonsafeDraftEditor *);
void commonsafe_draft_snapshot_close(CommonsafeDraftSnapshot *);
#ifdef __cplusplus
}
#endif
#endif
