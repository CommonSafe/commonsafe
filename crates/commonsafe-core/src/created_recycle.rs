//! Bounded, reversible entry recycling through the standard KDBX group.

use crate::{group_is_live, with_session_result, Vault, MAX_BROWSE_FIELD_BYTES};
use keepass::{
    db::{EntryId, GroupId},
    Database,
};
use std::{ffi::c_void, ptr};
use uuid::Uuid;

pub(crate) type RecycleVisitor =
    extern "C" fn(*mut c_void, u64, *const u8, *const u8, *const u8, usize);

fn configured_bin(db: &Database) -> Option<Option<GroupId>> {
    match (db.meta.recyclebin_enabled, db.meta.recyclebin_uuid) {
        (Some(false), _) | (None, Some(_)) => None,
        (_, None) => Some(None),
        (Some(true), Some(uuid)) => {
            let id = GroupId::from_uuid(uuid);
            let group = db.group(id)?;
            if group.parent_id() != Some(db.root().id()) || group.group_ids().next().is_some() {
                return None;
            }
            Some(Some(id))
        }
    }
}

fn create_bin(db: &mut Database) -> Option<GroupId> {
    let id = GroupId::new();
    if db.entry(EntryId::from_uuid(id.uuid())).is_some()
        || db.deleted_objects.contains_key(&id.uuid())
    {
        return None;
    }
    let mut root = db.root_mut();
    let mut group = root.add_group_with_id(id).ok()?;
    group.name = "Recycle Bin".into();
    group.enable_searching = Some(false);
    group.enable_autotype = Some(false);
    db.meta.recyclebin_enabled = Some(true);
    db.meta.recyclebin_uuid = Some(id.uuid());
    Some(id)
}

fn check_path(db: &Database, mut id: GroupId) -> Option<()> {
    let mut remaining = MAX_BROWSE_FIELD_BYTES;
    loop {
        let group = db.group(id)?;
        remaining = remaining.checked_sub(group.name.len())?;
        match group.parent_id() {
            Some(parent) => {
                remaining = remaining.checked_sub(3)?;
                id = parent;
            }
            None => return Some(()),
        }
    }
}

pub(crate) fn relocate(vault: &mut Vault, entry: EntryId, restore: bool) -> Option<()> {
    vault.write_key()?;
    let revision = vault.app_owned_revision?.checked_add(1)?;
    super::groups::validate_hierarchy(&vault.db)?;
    vault.db.validate_kdbx4_attachment_graph()?;
    let bin = configured_bin(&vault.db)?;
    let selected = vault.db.entry(entry)?;
    check_path(&vault.db, selected.parent_id())?;
    if selected.get_title().unwrap_or_default().len() > MAX_BROWSE_FIELD_BYTES {
        return None;
    }
    let mut stage = Vault {
        db: vault.db.clone(),
        save_key: None,
        app_owned_revision: None,
    };
    let destination = if restore {
        if selected.parent_id() != bin? {
            return None;
        }
        let previous = selected.previous_parent_id()?;
        if !group_is_live(&vault.db, previous) {
            return None;
        }
        previous
    } else {
        if !group_is_live(&vault.db, selected.parent_id()) {
            return None;
        }
        match bin {
            Some(id) => id,
            None => create_bin(&mut stage.db)?,
        }
    };
    check_path(&stage.db, destination)?;
    super::groups::move_entry(&mut stage.db, entry, destination)?;
    super::groups::validate_hierarchy(&stage.db)?;
    stage.db.validate_kdbx4_attachment_graph()?;
    std::mem::swap(&mut vault.db, &mut stage.db);
    vault.app_owned_revision = Some(revision);
    Some(())
}

pub(super) fn discard(handle: u64, id: EntryId) -> i32 {
    with_session_result(handle, |vault| relocate(vault, id, false)).map_or(1, |()| 0)
}

pub(crate) fn visit(handle: u64, context: *mut c_void, receive: Option<RecycleVisitor>) -> i32 {
    let Some(receive) = receive else { return 1 };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let revision = vault.app_owned_revision?;
        super::groups::validate_hierarchy(&vault.db)?;
        let Some(id) = configured_bin(&vault.db)? else {
            return Some(());
        };
        let bin = vault.db.group(id)?;
        if bin
            .entries()
            .any(|entry| entry.get_title().unwrap_or_default().len() > MAX_BROWSE_FIELD_BYTES)
        {
            return None;
        }
        for entry in bin.entries() {
            let previous = entry.previous_parent_id().map(|id| id.uuid().into_bytes());
            let title = entry.get_title().unwrap_or_default();
            receive(
                context,
                revision,
                entry.id().uuid().as_bytes().as_ptr(),
                previous.as_ref().map_or(ptr::null(), |id| id.as_ptr()),
                title.as_ptr(),
                title.len(),
            );
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// Non-null id points to 16 initialized readable bytes through the synchronous call, separate
/// from mutable session storage.
pub(crate) unsafe fn restore(
    handle: u64,
    expected_session: u64,
    expected_revision: u64,
    id: *const u8,
) -> i32 {
    if handle != expected_session || id.is_null() {
        return 1;
    }
    // SAFETY: Non-null was checked and the caller supplies a readable 16-byte UUID; the array has
    // alignment one.
    let uuid = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
    with_session_result(handle, |vault| {
        if vault.app_owned_revision? != expected_revision {
            return None;
        }
        relocate(vault, EntryId::from_uuid(uuid), true)
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
mod tests {
    #![deny(clippy::indexing_slicing, clippy::unwrap_used)]

    use super::super::TestSession;
    use super::*;
    use crate::created_model::groups;
    use std::io;

    fn assert_discard_refused(vault: Vault, id: EntryId) -> io::Result<()> {
        let before = vault.db.clone();
        let session = TestSession::new(vault)?;
        assert_eq!(discard(session.0, id), 1);
        with_session_result(session.0, |vault| {
            assert_eq!(vault.db, before);
            assert_eq!(vault.app_owned_revision, Some(0));
            Some(())
        })
        .ok_or_else(|| io::Error::other("Could not verify unchanged recycle metadata"))
    }

    #[test]
    fn recycle_refuses_disabled_missing_nested_duplicate_and_full_hierarchies() -> io::Result<()> {
        for problem in 0..6 {
            let mut vault = super::super::create("Synthetic recycle invalid model")?;
            let mut root = vault.db.root_mut();
            let root_id = root.id();
            let id = root.add_entry().id();
            match problem {
                0 => vault.db.meta.recyclebin_enabled = Some(false),
                1 => {
                    vault.db.meta.recyclebin_enabled = Some(true);
                    vault.db.meta.recyclebin_uuid = Some(GroupId::new().uuid());
                }
                2 => {
                    vault.db.meta.recyclebin_enabled = Some(true);
                    vault.db.meta.recyclebin_uuid = Some(root_id.uuid());
                }
                3 => {
                    let child = root.add_group().add_group().id();
                    vault.db.meta.recyclebin_enabled = Some(true);
                    vault.db.meta.recyclebin_uuid = Some(child.uuid());
                }
                4 => {
                    root.add_group_with_id(GroupId::from_uuid(id.uuid()))
                        .map_err(io::Error::other)?;
                }
                5 => {
                    for _ in 1..128 {
                        root.add_group();
                    }
                    groups::validate_hierarchy(&vault.db).ok_or_else(|| {
                        io::Error::other("Synthetic recycle hierarchy is invalid")
                    })?;
                }
                _ => unreachable!(),
            }
            assert_discard_refused(vault, id)?;
        }
        Ok(())
    }

    #[test]
    fn recycle_restore_refuses_missing_parent_and_paths_over_browse_budget() -> io::Result<()> {
        for missing in [false, true] {
            let mut vault = super::super::create("Synthetic recycle invalid destination")?;
            let bin = create_bin(&mut vault.db)
                .ok_or_else(|| io::Error::other("Missing synthetic recycle bin"))?;
            let mut group = vault.db.root_mut();
            for _ in 0..groups::MAX_DEPTH {
                let id = group.add_group().id();
                group = vault
                    .db
                    .group_mut(id)
                    .ok_or_else(|| io::Error::other("Missing nested fixture group"))?;
                group.name = "X".repeat(256);
            }
            let id = group.add_entry().id();
            let previous = group.id();
            groups::move_entry(&mut vault.db, id, bin)
                .ok_or_else(|| io::Error::other("Could not place fixture in recycle bin"))?;
            if missing {
                vault
                    .db
                    .group_mut(previous)
                    .ok_or_else(|| io::Error::other("Missing original fixture group"))?
                    .remove();
            }
            groups::validate_hierarchy(&vault.db)
                .ok_or_else(|| io::Error::other("Synthetic restore hierarchy is invalid"))?;
            let before = vault.db.clone();
            let session = TestSession::new(vault)?;
            let handle = session.0;
            assert_eq!(
                // SAFETY: The fixture temporary UUID is initialized and lives through the
                // synchronous call; refusal concerns destination, not the pointer.
                unsafe { restore(handle, handle, 0, id.uuid().as_bytes().as_ptr()) },
                1
            );
            with_session_result(handle, |vault| {
                assert_eq!(vault.db, before);
                assert_eq!(vault.app_owned_revision, Some(0));
                Some(())
            })
            .ok_or_else(|| io::Error::other("Could not verify unchanged restore metadata"))?;
        }
        Ok(())
    }
}
