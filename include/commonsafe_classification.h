#ifndef COMMONSAFE_CLASSIFICATION_H
#define COMMONSAFE_CLASSIFICATION_H

#include <stddef.h>
#include <stdint.h>

enum commonsafe_tag_target {
    COMMONSAFE_TAG_GROUP = 1,
    COMMONSAFE_TAG_ENTRY = 2
};

enum commonsafe_expiry_operation {
    COMMONSAFE_EXPIRY_KEEP = 0,
    COMMONSAFE_EXPIRY_DISABLE = 1,
    COMMONSAFE_EXPIRY_ENABLE_RETAINED = 2,
    COMMONSAFE_EXPIRY_SET_ENABLED = 3,
    COMMONSAFE_EXPIRY_SET_DISABLED = 4
};

enum commonsafe_expiry_state {
    COMMONSAFE_EXPIRY_UNSPECIFIED = 0,
    COMMONSAFE_EXPIRY_DISABLED = 1,
    COMMONSAFE_EXPIRY_ENABLED = 2
};

typedef struct CommonsafeTagText {
    const uint8_t *bytes;
    size_t len;
} CommonsafeTagText;

/* Set replace_tags to 0 with an empty list to keep the direct tags, or 1
   to replace them. A replacement with no tags clears the direct list.
   expiry_seconds is UTC Unix seconds for SET operations, zero otherwise.
   Group targets require COMMONSAFE_EXPIRY_KEEP. */
typedef struct CommonsafeClassificationEdit {
    uint32_t replace_tags;
    uint32_t expiry_operation;
    int64_t expiry_seconds;
    const CommonsafeTagText *tags;
    size_t tag_count;
} CommonsafeClassificationEdit;

/* Callbacks are synchronous and must not reenter the ABI. UUIDs contain 16
   bytes. The source UUID identifies the selected node or an ancestor group.
   The optional expiry callback is entry-only and includes the retained date.
   Discard staged results on failure or editor/selection change. */
typedef void (*commonsafe_tag_visitor)(void *, const uint8_t *, const uint8_t *, size_t);
typedef void (*commonsafe_expiry_visitor)(void *, uint32_t, int64_t);

#endif
