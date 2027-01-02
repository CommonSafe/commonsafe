#ifndef COMMONSAFE_H
#define COMMONSAFE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Maximum supported ciphertext size in bytes. */
size_t commonsafe_max_database_bytes(void);
/* Returns zero on success. Input buffers are borrowed for the call only.
   The password is UTF-8 and limited to 4096 bytes. A NULL password is allowed with a zero length.
   The session output must be writable, aligned and separate from both inputs.
   A valid output is set to zero on failure. Lock each successful session. */
int32_t commonsafe_open(const uint8_t *database, size_t database_len,
                       const uint8_t *password, size_t password_len,
                       uint64_t *session);
/* A cancellation probe runs synchronously and returns nonzero to stop at
   the next boundary. It must return promptly and must not call the ABI.
   A running KDF or other library operation is not interrupted. */
typedef int32_t (*commonsafe_cancel_check)(void *context);
int32_t commonsafe_open_cancellable(const uint8_t *database, size_t database_len,
                                    const uint8_t *password, size_t password_len,
                                    void *cancel_context, commonsafe_cancel_check check,
                                    uint64_t *session);
/* Creates a fresh password-encrypted empty KDBX 4.1. A nonempty UTF-8 password
   is required (at most 4096 bytes). On success exactly one callback borrows
   verified ciphertext for that call only; failures/cancellation never call it.
   Both callbacks return normally and cannot reenter the ABI. No session or
   file access is granted. Publish only a new file without replacing any file. */
int32_t commonsafe_create_empty(const uint8_t *password, size_t password_len,
                               void *cancel_context, commonsafe_cancel_check check,
                               void *context,
                               void (*receive)(void *, const uint8_t *, size_t));
/* Returns zero on success, including no matches, and nonzero on error.
   A UTF-8 query matches a substring of the title case-insensitively.
   Queries are limited to 256 UTF-8 bytes. A zero-length query matches all
   entries and may have a NULL buffer. Exceeding scan or result budgets returns
   an error. No partial callback output may be displayed.
   The required callback runs synchronously, once per matching entry.
   Path is a root-to-group breadcrumb joined with " / ". Path and title
   are UTF-8 byte spans borrowed for that callback only. The callback must
   return normally and must not call back into the Commonsafe ABI. Nested
   same-thread session calls fail (lock is a no-op). The callback must also
   avoid waiting on work that requires this session from another thread. If the
   call returns nonzero, discard all values received by its callbacks. */
int32_t commonsafe_visit(uint64_t session, const uint8_t *query, size_t query_len,
                        void *context,
                        void (*visit)(void *context, const uint8_t *path, size_t path_len,
                                      const uint8_t *title, size_t title_len));
/* Same query, result and callback rules as commonsafe_visit. id16 points
   to 16 UUID bytes in canonical order, borrowed for this callback only.
   Copy the bytes to select that entry in a later details or reveal call. */
int32_t commonsafe_visit_entries(uint64_t session, const uint8_t *query, size_t query_len,
                                void *context,
                                void (*visit)(void *context, const uint8_t *id16,
                                              const uint8_t *path, size_t path_len,
                                              const uint8_t *title, size_t title_len));
/* Same bounded visit, with an optional synchronous cancellation probe. */
int32_t commonsafe_visit_entries_cancellable(
    uint64_t session, const uint8_t *query, size_t query_len, void *context,
    void (*visit)(void *context, const uint8_t *id16,
                  const uint8_t *path, size_t path_len,
                  const uint8_t *title, size_t title_len),
    void *cancel_context, commonsafe_cancel_check check);
/* Both lookups require a readable 16-byte UUID and a callback. On success
   they call back once synchronously and return zero. A missing entry,
   closed session or invalid argument returns nonzero without a callback.
   Text fields are borrowed UTF-8 spans valid only inside the callback.
   Details limits username and URL to 8192 bytes each, 12288 combined.
   Reveal limits the password to 8192 bytes. Over-budget data is refused
   before calling back. Missing fields have length zero on success. The normal-return, non-reentrancy and
   output-discard rules from commonsafe_visit apply here as well. */
int32_t commonsafe_details(uint64_t session, const uint8_t *id16, void *context,
                          void (*visit)(void *context, const uint8_t *username, size_t username_len,
                                        const uint8_t *url, size_t url_len));
int32_t commonsafe_reveal(uint64_t session, const uint8_t *id16, void *context,
                         void (*visit)(void *context, const uint8_t *password, size_t password_len));
enum commonsafe_totp_status {
    COMMONSAFE_TOTP_OK = 0,
    COMMONSAFE_TOTP_ERROR = 1,
    COMMONSAFE_TOTP_ABSENT = 2,
    COMMONSAFE_TOTP_INVALID = 3
};
/* Generates a 6-8 digit TOTP for the selected UUID at integer UTC Unix seconds.
   The callback borrows ASCII digits and receives their exclusive expiry as
   UTC Unix seconds. The code buffer is wiped on return. The session and
   callback rules from commonsafe_details apply. Discard callback output on
   nonzero return and before presenting it if the session or selection
   changed or its time window elapsed. The seed never crosses this API. */
int32_t commonsafe_totp(uint64_t session, const uint8_t *id16, uint64_t unix_seconds,
                       void *context, void (*visit)(void *context, const uint8_t *code,
                                                    size_t code_len, uint64_t expires));
/* Returns 1 if the active session came from an exact audited synthetic fixture.
   Returns 0 for any other input or a closing or unknown session. */
int32_t commonsafe_can_edit(uint64_t session);

enum commonsafe_entry_field {
    COMMONSAFE_FIELD_TITLE = 1,
    COMMONSAFE_FIELD_USERNAME = 2,
    COMMONSAFE_FIELD_URL = 3,
    COMMONSAFE_FIELD_PASSWORD = 4
};
/* Edits one field on the current entry selected by its 16-byte UUID. The edit
   is in memory. Existing history is preserved without adding a snapshot.
   The UTF-8 value is borrowed for the call and limited to 4096 bytes.
   Invalid UTF-8, XML-incompatible characters, carriage returns, and blank
   titles are rejected. A zero-length value may have a NULL buffer.
   Returns zero on success. Lock discards the session and any unsaved edits. */
int32_t commonsafe_edit_entry(uint64_t session, const uint8_t *id16, uint32_t field,
                             const uint8_t *value, size_t value_len);
/* One explicit separate-copy edit, only against an active ordinary read-only session
   and its exact originally authenticated ciphertext. Requires the password again.
   Unsupported writer profiles are refused. Fields are the four ordinary ABI fields.
   The original remains read-only. On success the callback borrows verified encrypted
   bytes; never replace any file. Discard callback data on a nonzero return or if
   the currently selected source/session changed. Cancellation/reentry and buffer
   rules follow commonsafe_open_cancellable and commonsafe_visit. */
int32_t commonsafe_edit_copy(uint64_t session, const uint8_t *source, size_t source_len,
                             const uint8_t *password, size_t password_len,
                             const uint8_t *id16, uint32_t field, const uint8_t *value, size_t value_len,
                             void *cancel_context, commonsafe_cancel_check check,
                             void *context, void (*receive)(void *, const uint8_t *, size_t));
/* Explicit fields for a new ordinary root-group entry. Values are bounded UTF-8
   spans borrowed for the call only; blank title is refused. A zero length may
   have a NULL pointer. The exact authenticated source and active read-only session
   are required. The receiver gets verified ciphertext for a NEW file only, not
   a writable handle. The same cancellation and callback rules as edit_copy apply. */
typedef struct commonsafe_utf8_input {
    const uint8_t *data;
    size_t length;
} commonsafe_utf8_input;
typedef struct commonsafe_ordinary_entry_draft {
    commonsafe_utf8_input title;
    commonsafe_utf8_input username;
    commonsafe_utf8_input url;
    commonsafe_utf8_input password;
} commonsafe_ordinary_entry_draft;
int32_t commonsafe_add_entry_copy(uint64_t session, const uint8_t *source, size_t source_len,
                                  const uint8_t *password, size_t password_len,
                                  const commonsafe_ordinary_entry_draft *draft,
                                  void *cancel_context, commonsafe_cancel_check check,
                                  void *context, void (*receive)(void *, const uint8_t *, size_t));
/* Uses the session's original key to serialize a complete encrypted snapshot.
   The core performs no file I/O. The callback borrows bytes only until it
   returns. Copy them to staging memory, then use them only after a zero
   return and a client-side check of the active session and save ordering.
   Read-only sessions and serialization failures never invoke the callback. */
int32_t commonsafe_save(uint64_t session, void *context,
                        void (*receive)(void *context, const uint8_t *bytes, size_t len));
/* For an editable session, generates length ASCII characters (16 to 128)
   uniformly from A-Z, a-z, 0-9, hyphen and underscore using the OS RNG.
   Generation does not edit an entry. The borrowed password is wiped on
   return. Discard output on error or if the client session became inactive.
   Both callbacks follow commonsafe_visit's normal-return and non-reentrancy rules. */
int32_t commonsafe_generate_password(uint64_t session, size_t length, void *context,
                                     void (*receive)(void *context, const uint8_t *bytes, size_t len));
/* Rejects new operations and waits for the active operation, including callbacks,
   before dropping the vault. Other sessions remain usable. An operation already
   in progress can invoke its callback and then report failure if lock began.
   Repeated lock calls are safe. Clear client-owned copies on lock and check
   the active session before using a result on another thread or later task. */
void commonsafe_lock(uint64_t session);
#ifdef __cplusplus
}
#endif
#endif
