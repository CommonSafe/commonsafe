#ifndef COMMONSAFE_ATTACHMENTS_H
#define COMMONSAFE_ATTACHMENTS_H

#include <stddef.h>
#include <stdint.h>

enum commonsafe_attachment_operation {
    COMMONSAFE_ATTACHMENT_ADD = 1,
    COMMONSAFE_ATTACHMENT_REPLACE = 2,
    COMMONSAFE_ATTACHMENT_RENAME = 3,
    COMMONSAFE_ATTACHMENT_REMOVE = 4
};

typedef struct CommonsafeAttachmentEdit {
    uint32_t operation;
    /* Add/replace explicitly choose 0 or 1. Otherwise use 0. */
    uint32_t protected_value;
    const uint8_t *name;
    size_t name_len;
    /* Add/replace bytes, UTF-8 rename destination, or empty for remove. */
    const uint8_t *argument;
    size_t argument_len;
} CommonsafeAttachmentEdit;

/* Borrowed spans are valid only during a synchronous callback. No reentry.
   Discard the output if the call fails or the editor/selection changes. */
typedef void (*commonsafe_attachment_metadata_visitor)(void *, const uint8_t *, size_t, size_t, uint32_t);
typedef void (*commonsafe_attachment_bytes_visitor)(void *, const uint8_t *, size_t);

#endif
