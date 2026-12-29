//! App-owned attachment operations. Names are labels and never filesystem paths.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use crate::{valid_edit_value, with_session_result, BytesVisitor, EntryField, Vault};
use keepass::{
    db::{EntryId, EntryMut, Value},
    Database,
};
use std::{borrow::Cow, ffi::c_void};
use uuid::Uuid;

pub(super) const MAX_NAMES: usize = 16;
const MAX_NAME_BYTES: usize = 255;
const MAX_ITEMS: usize = 32;
pub(super) const MAX_ITEM_BYTES: usize = 128 * 1024;
const MAX_POOL_BYTES: usize = 512 * 1024;
const MAX_EDITS: usize = 16;

pub(crate) type MetadataVisitor = extern "C" fn(*mut c_void, *const u8, usize, usize, u32);

#[repr(C)]
pub struct AttachmentEdit {
    pub operation: u32,
    pub protected_value: u32,
    pub name: *const u8,
    pub name_len: usize,
    pub argument: *const u8,
    pub argument_len: usize,
}

#[derive(Clone, Copy)]
enum Edit<'a> {
    Add(&'a str, &'a [u8], bool),
    Replace(&'a str, &'a [u8], bool),
    Rename(&'a str, &'a str),
    Remove(&'a str),
}

pub(super) fn valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && !name.trim().is_empty()
        && !matches!(name.trim(), "." | "..")
        && !name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
        && valid_edit_value(EntryField::Notes, name)
}

/// # Safety
/// Non-null input must be initialized and readable for the stated byte length.
/// Its allocation must remain immutable for the returned string's lifetime.
unsafe fn parse_name<'a>(bytes: *const u8, len: usize) -> Option<&'a str> {
    if len > MAX_NAME_BYTES {
        return None;
    }
    // SAFETY: The caller supplies the bounded name span and its borrow lifetime.
    unsafe { super::input(bytes, len) }.filter(|name| valid_name(name))
}

/// # Safety
/// A non-null UUID pointer must address 16 initialized bytes for this call.
unsafe fn entry_id(uuid: *const u8) -> Option<EntryId> {
    if uuid.is_null() {
        return None;
    }
    // SAFETY: Null was rejected; the 16-byte copy has byte alignment and does not escape.
    Some(EntryId::from_uuid(Uuid::from_bytes(unsafe {
        uuid.cast::<[u8; 16]>().read()
    })))
}

impl AttachmentEdit {
    /// # Safety
    /// Each AttachmentEdit input span must be readable when used by its operation and immutable
    /// throughout the returned edit's borrow of this descriptor.
    unsafe fn parse(&self) -> Option<Edit<'_>> {
        // SAFETY: The descriptor caller supplies the name bytes for this edit borrow.
        let name = unsafe { parse_name(self.name, self.name_len) }?;
        match self.operation {
            1 | 2 if self.protected_value <= 1 && self.argument_len <= MAX_ITEM_BYTES => {
                let bytes = if self.argument_len == 0 {
                    &[]
                } else if self.argument.is_null() {
                    return None;
                } else {
                    // SAFETY: The non-null payload length is bounded and its caller retains the bytes.
                    unsafe { std::slice::from_raw_parts(self.argument, self.argument_len) }
                };
                let protected = self.protected_value == 1;
                Some(if self.operation == 1 {
                    Edit::Add(name, bytes, protected)
                } else {
                    Edit::Replace(name, bytes, protected)
                })
            }
            3 if self.protected_value == 0 => {
                // SAFETY: Rename borrows the argument as a validated name, not a payload.
                let destination = unsafe { parse_name(self.argument, self.argument_len) }?;
                Some(Edit::Rename(name, destination))
            }
            4 if self.protected_value == 0 && self.argument_len == 0 => Some(Edit::Remove(name)),
            _ => None,
        }
    }
}

/// # Safety
/// A non-null ID must address 16 readable bytes. The callback context must be valid for the
/// callback; metadata spans are borrowed during the synchronous call only. The callback must
/// return normally without reentering this ABI or waiting on this session.
pub(crate) unsafe fn visit(
    handle: u64,
    id: *const u8,
    context: *mut c_void,
    receive: Option<MetadataVisitor>,
) -> i32 {
    // SAFETY: The visit caller guarantees the UUID bytes; the helper rejects null.
    let (Some(id), Some(receive)) = (unsafe { entry_id(id) }, receive) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        let mut rows = Vec::new();
        for (name, attachment) in entry.attachments_named() {
            let size = attachment.data.get().len();
            if rows.len() == MAX_NAMES || !valid_name(name) || size > MAX_ITEM_BYTES {
                return None;
            }
            rows.push((name, size, attachment.data.is_protected()));
        }
        rows.sort_unstable_by_key(|&(name, _, _)| name);
        for (name, size, protected) in rows {
            receive(
                context,
                name.as_ptr(),
                name.len(),
                size,
                u32::from(protected),
            );
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// The UUID and callback follow [visit]'s contract. Non-null name input must
/// address an immutable, initialized byte span of the supplied length during the call.
/// Callback bytes are provisional until a successful return.
pub(crate) unsafe fn read(
    handle: u64,
    id: *const u8,
    name: *const u8,
    name_len: usize,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let (Some(id), Some(name), Some(receive)) = (
        // SAFETY: The caller supplies the readable UUID span.
        unsafe { entry_id(id) },
        // SAFETY: The caller retains the selector bytes for the entire lookup.
        unsafe { parse_name(name, name_len) },
        receive,
    ) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        let attachment = entry.attachment_by_name(name)?;
        let bytes = attachment.data.get();
        if bytes.len() > MAX_ITEM_BYTES {
            return None;
        }
        receive(context, bytes.as_ptr(), bytes.len());
        Some(())
    })
    .map_or(1, |()| 0)
}

pub(super) fn within_pool_budget(db: &Database) -> bool {
    db.num_attachments() <= MAX_ITEMS
        && db
            .iter_all_attachments()
            .try_fold(MAX_POOL_BYTES, |remaining, attachment| {
                let len = attachment.data.get().len();
                (len <= MAX_ITEM_BYTES)
                    .then(|| remaining.checked_sub(len))
                    .flatten()
            })
            .is_some()
}

fn name_available(entry: &EntryMut<'_>, destination: &str, except: Option<&str>) -> bool {
    let folded = destination.to_lowercase();
    !entry
        .as_ref()
        .attachments_named()
        .any(|(name, _)| Some(name) != except && name.to_lowercase() == folded)
}

fn apply_edit(entry: &mut EntryMut<'_>, edit: Edit<'_>) -> Option<()> {
    match edit {
        Edit::Add(name, bytes, protected) => {
            if entry.as_ref().attachments_named().count() >= MAX_NAMES
                || !name_available(entry, name, None)
            {
                return None;
            }
            add_payload(entry, name, bytes, protected);
        }
        Edit::Replace(name, bytes, protected) => {
            let view = entry.as_ref();
            let current = view.attachment_by_name(name)?;
            if !name_available(entry, name, Some(name)) {
                return None;
            }
            if current.data.get().as_slice() != bytes || current.data.is_protected() != protected {
                add_payload(entry, name, bytes, protected);
            }
        }
        Edit::Rename(name, destination) => {
            if !name_available(entry, destination, Some(name))
                || !entry.rename_attachment(name, destination)
            {
                return None;
            }
        }
        Edit::Remove(name) => {
            entry.as_ref().attachment_by_name(name)?;
            entry.remove_attachment_by_name(name);
        }
    }
    Some(())
}

fn add_payload(entry: &mut EntryMut<'_>, name: &str, bytes: &[u8], protected: bool) {
    let value = if protected {
        Value::protected(bytes.to_vec())
    } else {
        Value::unprotected(bytes.to_vec())
    };
    entry.add_attachment(name, value);
}

fn same_attachments(before: &Database, after: &Database, id: EntryId) -> Option<bool> {
    let before = before.entry(id)?;
    let after = after.entry(id)?;
    if before.attachments_named().count() != after.attachments_named().count() {
        return Some(false);
    }
    let mut pairs = Vec::new();
    for (name, original) in before.attachments_named() {
        let Some(candidate) = after.attachment_by_name(name) else {
            return Some(false);
        };
        let pair = (original.id(), candidate.id());
        // The draft keeps pool IDs until after comparison. A binary shared
        // with history or another entry must keep its ID. For private
        // binaries, preserve the alias pattern without requiring the same ID.
        if original.data != candidate.data
            || (pair.0 != pair.1
                && (original.entries(true).nth(1).is_some()
                    || candidate.entries(true).nth(1).is_some()))
            || pairs
                .iter()
                .any(|&(left, right)| (left == pair.0) != (right == pair.1))
        {
            return Some(false);
        }
        pairs.push(pair);
    }
    Some(true)
}

fn stage(vault: &Vault, id: EntryId, edits: &[Edit<'_>], capture: bool) -> Option<Vault> {
    // Both trials own their plaintext. Drop wipes it after refusal, no-op, or
    // successful replacement. No trial is published until both graphs pass.
    let mut staged = Vault {
        db: vault.db.clone(),
        save_key: None,
        app_owned_revision: vault.app_owned_revision,
    };
    if capture {
        super::history::checkpoint_for_edit(&mut staged, id)?;
    }
    for &edit in edits {
        apply_edit(&mut staged.db.entry_mut(id)?, edit)?;
        if !within_pool_budget(&staged.db) {
            return None;
        }
    }
    staged.db.validate_kdbx4_attachment_graph()?;
    Some(staged)
}

/// # Safety
/// The non-null ID spans 16 initialized bytes. Non-null changes must be a properly
/// aligned array of initialized AttachmentEdit records in one allocation. Those
/// records and their operation-specific payload spans remain readable and immutable
/// throughout the call, including while waiting for the session mutex.
pub(crate) unsafe fn apply(
    handle: u64,
    id: *const u8,
    changes: *const AttachmentEdit,
    count: usize,
) -> i32 {
    // SAFETY: Apply requires a readable UUID; the helper rejects null.
    let Some(id) = (unsafe { entry_id(id) }) else {
        return 1;
    };
    if changes.is_null() || !(1..=MAX_EDITS).contains(&count) {
        return 1;
    }
    // SAFETY: Alignment and the single initialized allocation are caller obligations; count is bounded.
    let edits = unsafe { std::slice::from_raw_parts(changes, count) };
    let Some(edits) = edits
        .iter()
        .map(|edit| {
            // SAFETY: The caller retains each operation-specific span along with its descriptor.
            unsafe { edit.parse() }
        })
        .collect::<Option<Vec<_>>>()
    else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        if !within_pool_budget(&vault.db) {
            return None;
        }
        vault.db.validate_kdbx4_attachment_graph()?;
        let entry = vault.live_entry(id)?;
        if entry.attachments_named().count() > MAX_NAMES
            || entry.attachments_named().any(|(name, _)| !valid_name(name))
        {
            return None;
        }
        // Validate the logical result before taking history, so a net no-op
        // works at the history cap. Replay real edits with the old binaries
        // retained by the recovery version and enforce the combined budget.
        let trial = stage(vault, id, &edits, false)?;
        if same_attachments(&vault.db, &trial.db, id)? {
            return Some(());
        }
        drop(trial);
        let mut staged = stage(vault, id, &edits, true)?;
        if let Cow::Owned(dense) = staged.db.checked_kdbx4_attachment_layout()? {
            staged.db.wipe_owned_plaintext();
            staged.db = dense;
        }
        std::mem::swap(&mut vault.db, &mut staged.db);
        vault.app_owned_revision = staged.app_owned_revision;
        Some(())
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
#[path = "created_attachments_tests.rs"]
mod tests;
