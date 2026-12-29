#ifndef COMMONSAFE_GROUPS_H
#define COMMONSAFE_GROUPS_H

#include <stddef.h>
#include <stdint.h>

enum commonsafe_group_operation {
    COMMONSAFE_GROUP_CREATE = 1,
    COMMONSAFE_GROUP_RENAME = 2,
    COMMONSAFE_GROUP_MOVE = 3,
    COMMONSAFE_GROUP_MOVE_ENTRY = 4
};

enum commonsafe_hierarchy_node_kind {
    COMMONSAFE_HIERARCHY_GROUP = 1,
    COMMONSAFE_HIERARCHY_ENTRY = 2
};

typedef struct CommonsafeGroupEdit {
    uint32_t operation;
    uint8_t id[16];
    /* Destination parent UUID for create/moves. All zero for rename. */
    uint8_t parent[16];
    /* UTF-8 group name for create/rename. Zero length for moves. */
    const uint8_t *name;
    size_t name_len;
} CommonsafeGroupEdit;

/* Borrows node UUID, nullable current/previous parent UUIDs, and UTF-8 name
   or title. All non-NULL UUID spans contain 16 bytes. Callback is synchronous
   and must not reenter the ABI. Discard output on error or editor change. */
typedef void (*commonsafe_hierarchy_visitor)(void *, uint32_t, const uint8_t *,
    const uint8_t *, const uint8_t *, const uint8_t *, size_t);

#endif
