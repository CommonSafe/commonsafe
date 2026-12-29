#ifndef COMMONSAFE_ENTRY_FIELDS_H
#define COMMONSAFE_ENTRY_FIELDS_H
#include "commonsafe.h"

typedef struct CommonsafeEntryFieldState {
    uint64_t revision;
    uint32_t favorite;
    uint32_t email_state; /* 0 absent, 1 unprotected, 2 protected */
} CommonsafeEntryFieldState;

typedef struct CommonsafeEntryFieldEdit {
    uint64_t revision;
    uint32_t favorite; /* 0 keep, 1 clear, 2 set */
    uint32_t email_operation; /* 0 keep, 1 set, 2 remove */
    const uint8_t *email;
    size_t email_len;
} CommonsafeEntryFieldEdit;

typedef void (*commonsafe_email_visitor)(void *, const uint8_t *, size_t);

#endif
