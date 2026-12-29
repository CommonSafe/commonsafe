//! Hierarchy operations for verified app-owned vaults.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::undocumented_unsafe_blocks,
    clippy::missing_safety_doc
)]

use crate::{group_is_live, valid_edit_value, with_session_result, EntryField, Vault};
use keepass::{
    db::{EntryId, GroupId, Times},
    Database,
};
use std::{collections::HashSet, ffi::c_void};
use uuid::Uuid;
use zeroize::Zeroizing;

const MAX_GROUPS: usize = 128;
pub(super) const MAX_DEPTH: usize = 16;
const MAX_NAME_BYTES: usize = 256;
const MAX_EDITS: usize = 16;
const MAX_LIST_BYTES: usize = 128 * 1024;

pub(crate) type NodeVisitor =
    extern "C" fn(*mut c_void, u32, *const u8, *const u8, *const u8, *const u8, usize);

#[repr(C)]
pub struct GroupEdit {
    pub operation: u32,
    pub id: [u8; 16],
    pub parent: [u8; 16],
    pub name: *const u8,
    pub name_len: usize,
}

enum Edit<'a> {
    Create(GroupId, GroupId, &'a str),
    Rename(GroupId, &'a str),
    MoveGroup(GroupId, GroupId),
    MoveEntry(EntryId, GroupId),
}

struct Node {
    kind: u32,
    id: Uuid,
    parent: Option<GroupId>,
    previous: Option<GroupId>,
    name: Zeroizing<String>,
}

impl GroupEdit {
    /// # Safety
    /// When a create or rename operation uses a non-null name, it points to name_len
    /// initialized immutable bytes that remain valid for the resulting Edit borrow.
    unsafe fn parse(&self) -> Option<Edit<'_>> {
        let id = Uuid::from_bytes(self.id);
        let parent = Uuid::from_bytes(self.parent);
        if id.is_nil() {
            return None;
        }
        let group = GroupId::from_uuid(id);
        let name = || {
            if self.name_len > MAX_NAME_BYTES {
                return None;
            }
            // SAFETY: The operation-specific caller guarantees the name span through the Edit
            // borrow; input checks null, length and UTF-8.
            unsafe { super::input(self.name, self.name_len) }.filter(|name| {
                !name.trim().is_empty()
                    && !name.chars().any(char::is_control)
                    && valid_edit_value(EntryField::Notes, name)
            })
        };
        match self.operation {
            1 if !parent.is_nil() => Some(Edit::Create(group, GroupId::from_uuid(parent), name()?)),
            2 if parent.is_nil() => Some(Edit::Rename(group, name()?)),
            3 | 4 if !parent.is_nil() && self.name_len == 0 => {
                let parent = GroupId::from_uuid(parent);
                Some(if self.operation == 3 {
                    Edit::MoveGroup(group, parent)
                } else {
                    Edit::MoveEntry(EntryId::from_uuid(id), parent)
                })
            }
            _ => None,
        }
    }
}

fn hierarchy(db: &Database) -> Option<Vec<Node>> {
    let groups = db.iter_all_groups().take(MAX_GROUPS + 1).count();
    let entries = db
        .iter_all_entries()
        .take(super::MAX_CREATED_ENTRIES + 1)
        .count();
    if groups > MAX_GROUPS || entries > super::MAX_CREATED_ENTRIES {
        return None;
    }

    let total = groups.checked_add(entries)?;
    let mut pending = vec![(db.root().id(), None, 0usize)];
    let mut visited = HashSet::with_capacity(total);
    let mut nodes = Vec::with_capacity(total);
    let mut bytes = MAX_LIST_BYTES;
    while let Some((id, parent, depth)) = pending.pop() {
        let group = db.group(id)?;
        if id.uuid().is_nil()
            || !visited.insert(id.uuid())
            || group.parent_id() != parent
            || depth > MAX_DEPTH
            || group.name.len() > MAX_NAME_BYTES
        {
            return None;
        }
        bytes = bytes.checked_sub(group.name.len())?;
        nodes.push(Node {
            kind: 1,
            id: id.uuid(),
            parent,
            previous: group.previous_parent_id(),
            name: Zeroizing::new(group.name.clone()),
        });
        for id_of_entry in group.entry_ids() {
            let entry = db.entry(id_of_entry)?;
            if id_of_entry.uuid().is_nil()
                || !visited.insert(id_of_entry.uuid())
                || entry.parent_id() != id
            {
                return None;
            }
            let title = entry.get_title().unwrap_or_default();
            bytes = bytes.checked_sub(title.len())?;
            nodes.push(Node {
                kind: 2,
                id: id_of_entry.uuid(),
                parent: Some(id),
                previous: entry.previous_parent_id(),
                name: Zeroizing::new(title.to_owned()),
            });
        }
        let children: Vec<_> = group.group_ids().take(MAX_GROUPS + 1).collect();
        if children.len() > MAX_GROUPS {
            return None;
        }
        let child_depth = depth.checked_add(1)?;
        pending.extend(
            children
                .into_iter()
                .rev()
                .map(|child| (child, Some(id), child_depth)),
        );
    }
    (nodes.len() == total).then_some(nodes)
}

/// # Safety
/// A supplied callback context remains valid for each synchronous node visitor. IDs, optional
/// parent/previous IDs and name text are borrowed only during the callback; outputs are
/// provisional until success. Return normally, without ABI reentry or waiting for this
/// session.
pub(crate) unsafe fn visit(handle: u64, context: *mut c_void, receive: Option<NodeVisitor>) -> i32 {
    let Some(receive) = receive else { return 1 };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        for node in hierarchy(&vault.db)? {
            if !group_is_live(
                &vault.db,
                if node.kind == 1 {
                    GroupId::from_uuid(node.id)
                } else {
                    node.parent?
                },
            ) {
                continue;
            }
            let parent = node.parent.map(|id| id.uuid().into_bytes());
            let previous = node.previous.map(|id| id.uuid().into_bytes());
            receive(
                context,
                node.kind,
                node.id.as_bytes().as_ptr(),
                parent.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()),
                previous.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()),
                node.name.as_ptr(),
                node.name.len(),
            );
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

pub(crate) fn validate_hierarchy(db: &Database) -> Option<()> {
    hierarchy(db).map(|_| ())
}

pub(super) fn move_entry(db: &mut Database, id: EntryId, parent: GroupId) -> Option<()> {
    let mut entry = db.entry_mut(id)?;
    if entry.parent_id() != parent {
        entry.move_to(parent).ok()?;
        entry.times.location_changed = Some(Times::now());
    }
    Some(())
}

fn apply_edit(db: &mut Database, edit: Edit<'_>) -> Option<()> {
    let root = db.root().id();
    match edit {
        Edit::Create(id, parent, name) => {
            if !group_is_live(db, parent)
                || db.meta.recyclebin_uuid == Some(id.uuid())
                || db.entry(EntryId::from_uuid(id.uuid())).is_some()
                || db.deleted_objects.contains_key(&id.uuid())
            {
                return None;
            }
            db.group_mut(parent)?.add_group_with_id(id).ok()?.name = name.into();
        }
        Edit::Rename(id, name) => {
            if id == root || !group_is_live(db, id) {
                return None;
            }
            db.group_mut(id)?.name = name.into();
        }
        Edit::MoveGroup(id, parent) => {
            if id == root || id == parent || !group_is_live(db, id) || !group_is_live(db, parent) {
                return None;
            }
            let mut group = db.group_mut(id)?;
            if group.parent_id() != Some(parent) {
                group.move_to(parent).ok()?;
                group.times.location_changed = Some(Times::now());
            }
        }
        Edit::MoveEntry(id, parent) => {
            if !group_is_live(db, db.entry(id)?.parent_id()) || !group_is_live(db, parent) {
                return None;
            }
            move_entry(db, id, parent)?;
        }
    }
    Some(())
}

/// # Safety
/// Non-null changes points to an aligned initialized array of count GroupEdit records in one
/// allocation. Each operation-specific non-null name span remains immutable and readable until
/// return, including while waiting for the session mutex; inputs do not alias mutable session
/// storage.
pub(crate) unsafe fn apply(handle: u64, changes: *const GroupEdit, count: usize) -> i32 {
    if changes.is_null() || !(1..=MAX_EDITS).contains(&count) {
        return 1;
    }
    // SAFETY: Null and count are rejected above; the caller guarantees a single aligned
    // initialized array of count records.
    let changes = unsafe { std::slice::from_raw_parts(changes, count) };
    let Some(edits) = changes
        .iter()
        // SAFETY: The caller keeps every referenced name span immutable and readable for the
        // complete call.
        .map(|edit| unsafe { edit.parse() })
        .collect::<Option<Vec<_>>>()
    else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        hierarchy(&vault.db)?;
        let mut staged = Vault {
            db: vault.db.clone(),
            save_key: None,
            app_owned_revision: None,
        };
        for edit in edits {
            apply_edit(&mut staged.db, edit)?;
            hierarchy(&staged.db)?;
        }
        std::mem::swap(&mut vault.db, &mut staged.db);
        Some(())
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
#[path = "created_groups_tests.rs"]
mod tests;
