//! Selected app-owned entry expiry and direct tags on live entries and groups.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]
use crate::{valid_edit_value, with_session_result, EntryField};
use keepass::db::{EntryId, GroupId, Times};
use std::{collections::HashSet, ffi::c_void};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

pub(super) const MAX_TAGS: usize = 32;
const MAX_TAG_BYTES: usize = 128;
const MAX_ANCESTOR_GROUPS: usize = super::groups::MAX_DEPTH + 1;

#[repr(C)]
pub struct TagText {
    pub bytes: *const u8,
    pub len: usize,
}

#[repr(C)]
pub struct ClassificationEdit {
    pub replace_tags: u32,
    pub expiry_operation: u32,
    pub expiry_seconds: i64,
    pub tags: *const TagText,
    pub tag_count: usize,
}

pub(crate) type TagVisitor = extern "C" fn(*mut c_void, *const u8, *const u8, usize);
pub(crate) type ExpiryVisitor = extern "C" fn(*mut c_void, u32, i64);

#[derive(Clone, Copy)]
enum Target {
    Group(GroupId),
    Entry(EntryId),
}

/// # Safety
/// A non-null ID points to 16 initialized readable bytes during this call.
unsafe fn target(kind: u32, id: *const u8) -> Option<Target> {
    if id.is_null() {
        return None;
    }
    // SAFETY: Null was rejected above and the caller supplies 16 initialized bytes; the array
    // requires alignment one.
    let id = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
    if id.is_nil() {
        return None;
    }
    match kind {
        1 => Some(Target::Group(GroupId::from_uuid(id))),
        2 => Some(Target::Entry(EntryId::from_uuid(id))),
        _ => None,
    }
}

fn checked_tags(tags: &[String]) -> Option<Zeroizing<Vec<String>>> {
    if tags.len() > MAX_TAGS || tags.iter().any(|tag| tag.len() > MAX_TAG_BYTES) {
        return None;
    }
    Some(Zeroizing::new(tags.to_vec()))
}

impl ClassificationEdit {
    /// # Safety
    /// For a nonzero tag_count, non-null tags points to an aligned initialized TagText array
    /// of tag_count records in one allocation. Every non-null item.bytes points to item.len
    /// immutable readable bytes during this call.
    unsafe fn read_tags(&self) -> Option<Zeroizing<Vec<String>>> {
        if self.tag_count > MAX_TAGS || (self.tag_count > 0 && self.tags.is_null()) {
            return None;
        }
        let items = if self.tag_count == 0 {
            &[]
        } else {
            // SAFETY: A nonempty array passed the null/count checks; the caller guarantees its
            // alignment, allocation and readable elements.
            unsafe { std::slice::from_raw_parts(self.tags, self.tag_count) }
        };
        let mut tags = Zeroizing::new(Vec::with_capacity(items.len()));
        let mut seen = HashSet::with_capacity(items.len());
        for item in items {
            if item.len > MAX_TAG_BYTES {
                return None;
            }
            // SAFETY: Caller retains each text span; input validates null, length and UTF-8
            // before returning a borrow.
            let tag = unsafe { super::input(item.bytes, item.len) }?;
            if tag.trim() != tag
                || tag
                    .chars()
                    .any(|ch| ch.is_control() || matches!(ch, ',' | ';'))
                || !valid_edit_value(EntryField::Notes, tag)
                || !seen.insert(tag)
            {
                return None;
            }
            tags.push(tag.to_owned());
        }
        Some(tags)
    }

    fn next_times(&self, times: &Times) -> Option<Times> {
        let mut next = times.clone();
        match self.expiry_operation {
            0 => {}
            1 => next.expires = Some(false),
            2 => {
                next.set_expiry_unix_seconds(times.expiry_unix_seconds())?;
                next.expires = Some(true);
            }
            3 | 4 => {
                next.set_expiry_unix_seconds(self.expiry_seconds)?;
                next.expires = Some(self.expiry_operation == 3);
            }
            _ => return None,
        }
        Some(next)
    }
}

/// # Safety
/// A non-null ID points to 16 readable initialized bytes; non-null edit points to an aligned
/// initialized ClassificationEdit. When replacing tags, its array and nested item byte spans
/// follow read_tags and stay immutable through return. None of the inputs aliases mutable
/// session state.
pub(crate) unsafe fn apply(
    handle: u64,
    kind: u32,
    id: *const u8,
    edit: *const ClassificationEdit,
) -> i32 {
    // SAFETY: The caller supplies the readable UUID and the optional aligned initialized edit
    // record; both helpers reject null.
    let (Some(target), Some(edit)) = (unsafe { target(kind, id) }, unsafe { edit.as_ref() }) else {
        return 1;
    };
    if edit.replace_tags > 1
        || (edit.replace_tags == 0 && edit.tag_count != 0)
        || (edit.expiry_operation < 3 && edit.expiry_seconds != 0)
    {
        return 1;
    }
    let mut tags = if edit.replace_tags == 1 {
        // SAFETY: Only the tag replacement branch dereferences tags; the caller guarantees the
        // optional array and all nested byte spans.
        let Some(tags) = (unsafe { edit.read_tags() }) else {
            return 1;
        };
        Some(tags)
    } else {
        None
    };

    // Each branch validates before taking ownership of the replacement values.
    with_session_result(handle, move |vault| {
        vault.write_key()?;
        match target {
            Target::Group(id)
                if edit.expiry_operation == 0 && crate::group_is_live(&vault.db, id) =>
            {
                let mut group = vault.db.group_mut(id)?;
                if let Some(tags) = &mut tags {
                    group.tags.zeroize();
                    group.tags = std::mem::take(&mut **tags);
                }
            }
            Target::Entry(id) => {
                let entry = vault.live_entry(id)?;
                let next = edit.next_times(&entry.times)?;
                let tags_changed = tags
                    .as_ref()
                    .is_some_and(|tags| tags.as_slice() != entry.tags);
                if !tags_changed && entry.times == next {
                    return Some(());
                }
                let mut entry = super::history::checkpoint_for_edit(vault, id)?;
                if let Some(tags) = &mut tags {
                    entry.tags.zeroize();
                    entry.tags = std::mem::take(&mut **tags);
                }
                entry.times = next;
            }
            Target::Group(_) => return None,
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// Non-null ID spans 16 initialized bytes and contexts stay live during synchronous callbacks.
/// Source UUID and tag bytes are borrowed only for the callback, and all output is provisional
/// until success. Callbacks return normally without reentering or waiting on this session.
pub(crate) unsafe fn visit(
    handle: u64,
    kind: u32,
    id: *const u8,
    context: *mut c_void,
    tag: Option<TagVisitor>,
    expiry: Option<ExpiryVisitor>,
) -> i32 {
    // SAFETY: The caller provides the readable UUID; target rejects null and invalid kind.
    let (Some(target), Some(tag)) = (unsafe { target(kind, id) }, tag) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let mut sources = Vec::new();
        let times = match target {
            Target::Group(id) => {
                if !crate::group_is_live(&vault.db, id) {
                    return None;
                }
                sources.push((id.uuid(), checked_tags(&vault.db.group(id)?.tags)?));
                None
            }
            Target::Entry(id) => {
                let entry = vault.live_entry(id)?;
                sources.push((id.uuid(), checked_tags(&entry.tags)?));
                let mut parent = Some(entry.parent_id());
                // Follow current containment only. Stop on cycles, broken ancestry
                // or any chain outside the editor's hierarchy depth budget.
                for _ in 0..MAX_ANCESTOR_GROUPS {
                    let id = parent?;
                    let group = vault.db.group(id)?;
                    sources.push((id.uuid(), checked_tags(&group.tags)?));
                    parent = group.parent_id();
                    if parent.is_none() {
                        if id != vault.db.root().id() {
                            return None;
                        }
                        break;
                    }
                }
                if parent.is_some() {
                    return None;
                }
                let state = match entry.times.expires {
                    None => 0,
                    Some(false) => 1,
                    Some(true) => 2,
                };
                Some((state, entry.times.expiry_unix_seconds()))
            }
        };
        if let (Some(expiry), Some((state, seconds))) = (expiry, times) {
            expiry(context, state, seconds);
        }
        for (id, tags) in sources {
            for value in tags.iter() {
                tag(context, id.as_bytes().as_ptr(), value.as_ptr(), value.len());
            }
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
#[path = "created_classification_tests.rs"]
mod tests;
