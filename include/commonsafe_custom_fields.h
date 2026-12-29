#ifndef COMMONSAFE_CUSTOM_FIELDS_H
#define COMMONSAFE_CUSTOM_FIELDS_H

#include <stddef.h>
#include <stdint.h>

enum commonsafe_custom_operation {
    COMMONSAFE_CUSTOM_INSERT = 1,
    COMMONSAFE_CUSTOM_REPLACE = 2,
    COMMONSAFE_CUSTOM_RENAME = 3,
    COMMONSAFE_CUSTOM_DELETE = 4
};

typedef struct CommonsafeCustomEdit {
    uint32_t operation;
    /* Insert/replace explicitly sets protection to 0 or 1. Otherwise use 0. */
    uint32_t protected_value;
    const uint8_t *name;
    size_t name_len;
    /* Insert/replace value, rename destination, or NULL at length zero for delete. */
    const uint8_t *argument;
    size_t argument_len;
} CommonsafeCustomEdit;

/* UTF-8 spans are borrowed only during the callback. Returns are provisional
   until the enclosing call succeeds. No reentry. List metadata has no values. */
typedef void (*commonsafe_custom_name_visitor)(void *, const uint8_t *, size_t, uint32_t);
typedef void (*commonsafe_custom_value_visitor)(void *, const uint8_t *, size_t);

#endif
