#ifndef COMMONSAFE_HISTORY_H
#define COMMONSAFE_HISTORY_H

#include <stddef.h>
#include <stdint.h>

/* index is the version's current position, not a persistent identity.
   last_modified is UTC Unix seconds, zero when has_last_modified is zero.
   This callback is synchronous and must not reenter the ABI. */
typedef void (*commonsafe_history_visitor)(void *, size_t index,
    uint32_t has_last_modified, int64_t last_modified);

typedef struct CommonsafeHistoryUsage {
    uint8_t entry_id[16];
    uint64_t revision;
    size_t entry_versions;
    size_t entry_limit;
    size_t vault_versions;
    size_t vault_limit;
    size_t retained_weight;
    size_t weight_limit;
    size_t version_weight_limit;
    size_t next_version_weight;
    uint32_t policy_supported;
    uint32_t next_capture_fits;
} CommonsafeHistoryUsage;

/* All weight values estimate owned content bytes. They exclude shared
   attachment/icon payloads and are independent of the encrypted file size.
   Borrowed usage and rows come from one session-locked inventory. */
typedef void (*commonsafe_history_usage_visitor)(void *, const CommonsafeHistoryUsage *);

/* Build from one successful inventory of the selected UUID. Removal affects
   that one version only. Save is separate. Discard the selection after any
   revision or session change. */
typedef struct CommonsafeHistorySelection {
    uint8_t entry_id[16];
    uint64_t session;
    uint64_t revision;
    size_t position;
    size_t count;
} CommonsafeHistorySelection;

enum commonsafe_history_restore_result {
    COMMONSAFE_HISTORY_RESTORED = 0,
    COMMONSAFE_HISTORY_REFUSED = 1,
    COMMONSAFE_HISTORY_UNCHANGED = 2
};

#endif
