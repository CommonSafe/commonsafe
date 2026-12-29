#ifndef COMMONSAFE_ICONS_H
#define COMMONSAFE_ICONS_H

#include <stdint.h>

enum commonsafe_icon_kind {
    COMMONSAFE_ICON_CLEAR = 0,
    COMMONSAFE_ICON_BUILT_IN = 1,
    COMMONSAFE_ICON_CUSTOM = 2
};

/* The selected entry is supplied separately. Use the inspected session and
   revision when applying an edit. Unused value fields must be zero. */
typedef struct CommonsafeIconState {
    uint64_t session;
    uint64_t revision;
    uint32_t kind;
    uint32_t built_in;
    uint8_t custom[16];
} CommonsafeIconState;

/* The callback receives a borrowed UUID valid only during the call. The
   visitor must return normally and must not reenter the ABI or wait on work
   that requires the session. Discard all callback output on nonzero return. */
typedef void (*commonsafe_icon_visitor)(void *, const uint8_t id[16]);

#endif
