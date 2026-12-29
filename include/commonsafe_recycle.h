#ifndef COMMONSAFE_RECYCLE_H
#define COMMONSAFE_RECYCLE_H

#include <stddef.h>
#include <stdint.h>

/* Each row borrows the entry UUID, optional previous parent UUID, and UTF-8
   title. Each UUID span is 16 bytes. Keep the session and revision from the
   successful inventory for restoring that row. Discard output on failure or
   selection change. The callback is synchronous and must not reenter the ABI. */
typedef void (*commonsafe_recycle_visitor)(void *, uint64_t revision,
    const uint8_t *id, const uint8_t *previous_parent, const uint8_t *title, size_t title_len);

#endif
