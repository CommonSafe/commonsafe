//! Explicit snapshots and automatic credential history for app-owned editors.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::undocumented_unsafe_blocks,
    clippy::missing_safety_doc
)]

use crate::{with_session_result, EntryField, Error, Vault};
use keepass::db::{Entry, EntryId, EntryMut, Value};
use std::ffi::c_void;
use uuid::Uuid;
use zeroize::Zeroize;

const MAX_ENTRY_VERSIONS: usize = 8;
const MAX_VAULT_VERSIONS: usize = 64;
const MAX_VERSION_WEIGHT: usize = 128 * 1024;
const MAX_HISTORY_WEIGHT: usize = 512 * 1024;

pub(crate) type HistoryVisitor = extern "C" fn(*mut c_void, usize, u32, i64);
pub(crate) type UsageVisitor = extern "C" fn(*mut c_void, *const HistoryUsage);

#[repr(C)]
pub struct HistoryUsage {
    pub entry_id: [u8; 16],
    pub revision: u64,
    pub entry_versions: usize,
    pub entry_limit: usize,
    pub vault_versions: usize,
    pub vault_limit: usize,
    pub retained_weight: usize,
    pub weight_limit: usize,
    pub version_weight_limit: usize,
    pub next_version_weight: usize,
    pub policy_supported: u32,
    pub next_capture_fits: u32,
}

#[repr(C)]
pub struct HistorySelection {
    pub entry_id: [u8; 16],
    pub session: u64,
    pub revision: u64,
    pub position: usize,
    pub count: usize,
}

/// # Safety
/// A non-null ID points to 16 initialized readable bytes for this call.
unsafe fn entry_id(id: *const u8) -> Option<EntryId> {
    if id.is_null() {
        return None;
    }
    // SAFETY: The null check precedes the read and the caller provides 16 initialized bytes
    // (alignment one).
    let uuid = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
    (!uuid.is_nil()).then_some(EntryId::from_uuid(uuid))
}

fn versions(entry: &Entry) -> &[Entry] {
    entry
        .history
        .as_ref()
        .map_or(&[], |history| history.get_entries())
}

/// # Safety
/// A non-null ID spans 16 initialized bytes; callback context remains live for the synchronous
/// visitor, which returns normally without ABI reentry or waiting on this session. Output
/// remains provisional until success.
pub(crate) unsafe fn visit(
    handle: u64,
    id: *const u8,
    context: *mut c_void,
    receive: Option<HistoryVisitor>,
) -> i32 {
    // SAFETY: The UUID span and synchronous visitor satisfy the inventory callback contract.
    unsafe { inventory(handle, id, context, None, receive) }
}

/// # Safety
/// A non-null ID spans 16 initialized bytes; both callback contexts remain valid. The usage
/// record is borrowed only during its synchronous callback. Callbacks return normally without
/// reentry or waiting on this session and their output is provisional until success.
pub(crate) unsafe fn inventory(
    handle: u64,
    id: *const u8,
    context: *mut c_void,
    usage: Option<UsageVisitor>,
    receive: Option<HistoryVisitor>,
) -> i32 {
    // SAFETY: The caller guarantees the UUID span; entry_id rejects null and nil UUIDs.
    let Some(id) = (unsafe { entry_id(id) }) else {
        return 1;
    };
    if usage.is_none() && receive.is_none() {
        return 1;
    }
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        if versions(&entry).len() > MAX_ENTRY_VERSIONS {
            return None;
        }
        if let Some(usage) = usage {
            usage(context, &summarize(vault, id)?);
        }
        if let Some(receive) = receive {
            for (index, previous) in versions(&entry).iter().enumerate() {
                let timestamp = previous.times.last_modification;
                receive(
                    context,
                    index,
                    u32::from(timestamp.is_some()),
                    timestamp.map_or(0, |time| time.and_utc().timestamp()),
                );
            }
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// A non-null ID points to 16 initialized immutable bytes separate from mutable vault storage
/// until return.
pub(crate) unsafe fn snapshot(handle: u64, id: *const u8) -> i32 {
    // SAFETY: The caller guarantees the UUID span; entry_id rejects null and nil UUIDs.
    let Some(id) = (unsafe { entry_id(id) }) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        checkpoint_for_edit(vault, id)?;
        Some(())
    })
    .map_or(1, |()| 0)
}

fn selection_current(vault: &Vault, id: EntryId, selection: &HistorySelection) -> Option<()> {
    vault.write_key()?;
    let entry = vault.live_entry(id)?;
    (vault.app_owned_revision? == selection.revision
        && selection.count <= MAX_ENTRY_VERSIONS
        && versions(&entry).len() == selection.count
        && selection.position < selection.count)
        .then_some(())
}

/// # Safety
/// A non-null selection points to an aligned initialized HistorySelection with all fields
/// readable and immutable for the call; it must not alias mutable session state.
pub(crate) unsafe fn restore(handle: u64, selection: *const HistorySelection) -> i32 {
    // SAFETY: The caller supplies an aligned, initialized immutable selection record for the
    // complete call; as_ref rejects null.
    let Some(selection) = (unsafe { selection.as_ref() }) else {
        return 1;
    };
    if handle != selection.session {
        return 1;
    }
    let id = EntryId::from_uuid(Uuid::from_bytes(selection.entry_id));
    with_session_result(handle, |vault| {
        selection_current(vault, id, selection)?;
        let revision = if vault
            .live_entry(id)?
            .history_restore_needed(selection.position)?
        {
            check_budget(vault, id)?;
            Some(vault.app_owned_revision?.checked_add(1)?)
        } else {
            None
        };
        let changed = vault
            .db
            .entry_mut(id)?
            .restore_history(selection.position)?;
        if changed {
            vault.app_owned_revision = revision;
        }
        Some(changed)
    })
    .map_or(1, |changed| if changed { 0 } else { 2 })
}

/// # Safety
/// A non-null selection points to an aligned initialized HistorySelection with all fields
/// readable and immutable for the call; it must not alias mutable session state.
pub(crate) unsafe fn remove(handle: u64, selection: *const HistorySelection) -> i32 {
    // SAFETY: The caller supplies an aligned, initialized immutable selection record for the
    // complete call; as_ref rejects null.
    let Some(selection) = (unsafe { selection.as_ref() }) else {
        return 1;
    };
    if handle != selection.session {
        return 1;
    }
    let id = EntryId::from_uuid(Uuid::from_bytes(selection.entry_id));
    with_session_result(handle, |vault| {
        selection_current(vault, id, selection)?;
        let usage = summarize(vault, id)?;
        if usage.policy_supported == 0 {
            return None;
        }
        let revision = usage.revision.checked_add(1)?;
        vault
            .db
            .entry_mut(id)?
            .remove_history_version(selection.position)?;
        vault.app_owned_revision = Some(revision);
        Some(())
    })
    .map_or(1, |()| 0)
}

fn weight(entry: &Entry) -> Option<usize> {
    let mut budget = usize::MAX;
    entry.charge_history_budget(&mut budget)?;
    usize::MAX.checked_sub(budget)
}

fn summarize(vault: &Vault, id: EntryId) -> Option<HistoryUsage> {
    let entry = vault.live_entry(id)?;
    let entry_versions = versions(&entry).len();
    let entry_limit = vault
        .db
        .meta
        .history_max_items
        .and_then(|count| usize::try_from(count).ok())
        .unwrap_or(MAX_ENTRY_VERSIONS)
        .min(MAX_ENTRY_VERSIONS);
    let policy_supported = vault.db.meta.history_max_size.is_none_or(|size| size < 0);
    let next_version_weight = weight(&entry)?;
    let mut vault_versions = 0usize;
    let mut retained_weight = 0usize;
    let mut largest = next_version_weight;
    for current in vault.db.iter_all_entries() {
        for previous in versions(&current) {
            if vault_versions == MAX_VAULT_VERSIONS {
                return None;
            }
            vault_versions = vault_versions.checked_add(1)?;
            let bytes = weight(previous)?;
            largest = largest.max(bytes);
            retained_weight = retained_weight.checked_add(bytes)?;
        }
    }
    let next_capture_fits = policy_supported
        && entry_versions < entry_limit
        && vault_versions < MAX_VAULT_VERSIONS
        && largest <= MAX_VERSION_WEIGHT
        && retained_weight.checked_add(next_version_weight)? <= MAX_HISTORY_WEIGHT;
    Some(HistoryUsage {
        entry_id: id.uuid().into_bytes(),
        revision: vault.app_owned_revision?,
        entry_versions,
        entry_limit,
        vault_versions,
        vault_limit: MAX_VAULT_VERSIONS,
        retained_weight,
        weight_limit: MAX_HISTORY_WEIGHT,
        version_weight_limit: MAX_VERSION_WEIGHT,
        next_version_weight,
        policy_supported: u32::from(policy_supported),
        next_capture_fits: u32::from(next_capture_fits),
    })
}

fn check_budget(vault: &Vault, id: EntryId) -> Option<()> {
    (summarize(vault, id)?.next_capture_fits == 1).then_some(())
}

/// Capture the prior version under the caller's editing-session lock before
/// applying an already validated change. Refusal leaves the live entry intact.
pub(super) fn checkpoint_for_edit(vault: &mut Vault, id: EntryId) -> Option<EntryMut<'_>> {
    check_budget(vault, id)?;
    let revision = vault.app_owned_revision?.checked_add(1)?;
    let mut entry = vault.db.entry_mut(id)?;
    entry.snapshot_history()?;
    vault.app_owned_revision = Some(revision);
    Some(entry)
}

/// The caller has already verified write access and the complete field input.
pub(crate) fn edit_credentials(
    vault: &mut Vault,
    id: EntryId,
    fields: &[(EntryField, &str)],
) -> Result<(), Error> {
    let entry = vault.live_entry(id).ok_or(Error::MissingEntry)?;
    let changes: Vec<_> = fields
        .iter()
        .filter_map(|&(field, value)| {
            let key = field.key();
            let previous = entry.fields.get(key);
            let protected = matches!(field, EntryField::Password | EntryField::Notes)
                || previous.is_some_and(Value::is_protected);
            let same = previous
                .is_some_and(|old| old.as_str() == value && old.is_protected() == protected);
            (!same).then_some((key, value, protected))
        })
        .collect();
    if changes.is_empty() {
        return Ok(());
    }

    let mut entry = checkpoint_for_edit(vault, id).ok_or(Error::InvalidEdit)?;
    for (key, value, protected) in changes {
        let value = if protected {
            Value::protected(value.to_owned())
        } else {
            Value::unprotected(value.to_owned())
        };
        if let Some(Value::Unprotected(mut previous)) = entry.fields.insert(key.into(), value) {
            previous.zeroize();
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "created_history_tests.rs"]
mod tests;
