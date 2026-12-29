#ifndef COMMONSAFE_VAULT_CHECKUP_H
#define COMMONSAFE_VAULT_CHECKUP_H
#include "commonsafe_created.h"

/* Mac synthetic editor only, and only for the isolated test library.
   kind: 1 duplicate, 2 reuse, 3 missing/ambiguous, 4 expired, 5 HTTP,
   6 upcoming expiry, 7 limited password observations, 8 unavailable.
   Password flags are short (1), repeated character (2), repeated block (4).
   Unavailable flags are URL (1) and password pattern (2).
   The expiry window in seconds is 0 through 30 days; zero disables upcoming.
   group is meaningful only for kinds 1 and 2. Missing flags are
   username (1), password (2), URL (4), ambiguous identity (8).
   The visitor borrows one UUID per call. No strings are returned.
   Returns 0 on success. The caller must validate the snapshot before use,
   and drop it when the model is edited. */
typedef void (*commonsafe_checkup_visitor)(void *, uint32_t kind, uint32_t group,
                                           const uint8_t id[16], uint32_t flags);
int32_t commonsafe_synthetic_checkup_visit(const CommonsafeCreatedVault *, uint64_t session,
    int64_t now, int64_t expiry_window, uint64_t *revision, void *, commonsafe_checkup_visitor,
    int32_t (*cancel)(void *));
int32_t commonsafe_synthetic_checkup_is_current(const CommonsafeCreatedVault *,
    uint64_t session, uint64_t revision);
#endif
