//! Masked, scoped comparison of the entries already admitted to a fixture merge.

use super::*;
use keepass::db::{fields, EntryRef};
use std::{collections::BTreeSet, ffi::c_void, sync::atomic::AtomicBool};

const FIELD: u32 = 0;
const ATTACHMENT: u32 = 1;
const METADATA: u32 = 2;
const PRESENT: u32 = 1;
const PROTECTED: u32 = 2;
const REVEALABLE: u32 = 4;
const MAX_PREVIEW: usize = 4096;

type CellVisitor =
    extern "C" fn(*mut c_void, u32, *const u8, usize, *const u8, u32, u32, usize, *const u8, usize);

impl MergeReview {
    fn compare<T>(
        &self,
        editor: &CreatedVault,
        action: impl FnOnce(&Vault, &AtomicBool) -> Option<T> + std::panic::UnwindSafe,
    ) -> Option<T> {
        if !self.current(editor) {
            return None;
        }
        with_session_state(self.handle, |live, closing| {
            let stopped = || closing.load(Ordering::Acquire);
            let saved = Vault {
                db: Vault::parse_bounded(
                    &self.base.snapshot.bytes,
                    live.write_key()?.clone(),
                    stopped,
                    true,
                )
                .ok()?,
                save_key: None,
                app_owned_revision: None,
            };
            if live.app_owned_revision != Some(self.revision) || saved.db != live.db || stopped() {
                return None;
            }
            let result = action(&saved, closing)?;
            // Callers discard any captured output on failure. A different
            // committed head invalidates the view even when UUIDs persist.
            (!stopped() && editor.workspace.load().ok().as_ref() == Some(&self.base))
                .then_some(result)
        })
    }
}

fn location(vault: &Vault, entry: &EntryRef<'_>) -> Option<String> {
    let mut path = Vec::new();
    let mut current = entry.parent_id();
    for _ in 0..64 {
        let group = vault.db.group(current)?;
        path.push(if group.name.is_empty() {
            "Root".into()
        } else {
            group.name.clone()
        });
        let Some(parent) = group.parent_id() else {
            path.reverse();
            return Some(path.join(" / "));
        };
        current = parent;
    }
    None
}

fn attachment_preview<'a>(name: &str, bytes: &'a [u8]) -> Option<&'a str> {
    if !name.to_ascii_lowercase().ends_with(".txt") || bytes.len() > MAX_PREVIEW {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    text.chars()
        .all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
        .then_some(text)
}

/// # Safety
/// `editor` and the non-null review token must remain live and shared. The
/// synchronous visitor uses a valid caller context and may read key, entry UUID
/// (16 bytes) and metadata spans only within the invocation. It must return
/// normally without reentry or mutation or close of editor/review. Discard
/// all provisional callback results on a nonzero return.
#[no_mangle]
#[deny(clippy::arithmetic_side_effects, clippy::cast_possible_truncation)]
pub unsafe extern "C" fn commonsafe_synthetic_merge_compare_visit(
    editor: &CreatedVault,
    review: *const c_void,
    context: *mut c_void,
    visitor: Option<CellVisitor>,
) -> i32 {
    // SAFETY: The caller holds a valid live MergeReview shared token for the entire call and
    // synchronous callbacks, so as_ref can borrow it; null is handled.
    let (Some(review), Some(visit)) = (unsafe { review.cast::<MergeReview>().as_ref() }, visitor)
    else {
        return 1;
    };
    review
        .compare(editor, |vault, closing| {
            let peers = review
                .plan
                .entries
                .iter()
                .map(|&id| vault.live_entry(id))
                .collect::<Option<Vec<_>>>()?;
            let emit = |kind, key: &str, peer: &EntryRef<'_>, flags, group, length, text: &str| {
                if !closing.load(Ordering::Acquire) {
                    visit(
                        context,
                        kind,
                        key.as_ptr(),
                        key.len(),
                        peer.id().uuid().as_bytes().as_ptr(),
                        flags,
                        group,
                        length,
                        text.as_ptr(),
                        text.len(),
                    );
                }
            };
            for peer in &peers {
                emit(
                    METADATA,
                    "Location",
                    peer,
                    PRESENT,
                    0,
                    0,
                    &location(vault, peer)?,
                );
                let modified = peer
                    .times
                    .last_modification
                    .map(|date| format!("{date} UTC"));
                if let Some(modified) = modified {
                    emit(METADATA, "Modified", peer, PRESENT, 0, 0, &modified);
                }
            }
            for key in review.plan.comparison_fields() {
                for peer in &peers {
                    let Some(value) = peer.fields.get(key) else {
                        emit(FIELD, key, peer, 0, 0, 0, "");
                        continue;
                    };
                    let representative = peers
                        .iter()
                        .position(|other| other.fields.get(key) == Some(value))?;
                    let group = u32::try_from(representative).ok()?.checked_add(1)?;
                    let protected = if value.is_protected() { PROTECTED } else { 0 };
                    let visible = key == fields::TITLE && protected == 0;
                    let can_reveal = !visible && key != fields::OTP;
                    emit(
                        FIELD,
                        key,
                        peer,
                        PRESENT | protected | if can_reveal { REVEALABLE } else { 0 },
                        group,
                        0,
                        if visible { value.as_str() } else { "" },
                    );
                }
            }
            let names: BTreeSet<_> = peers
                .iter()
                .flat_map(|peer| peer.attachments_named().map(|(name, _)| name))
                .collect();
            for name in names {
                for peer in &peers {
                    let Some(attachment) = peer.attachment_by_name(name) else {
                        continue;
                    };
                    let bytes = attachment.data.get();
                    let representative = peers.iter().position(|other| {
                        other
                            .attachment_by_name(name)
                            .is_some_and(|original| original.data == attachment.data)
                    })?;
                    let group = u32::try_from(representative).ok()?.checked_add(1)?;
                    let protected = if attachment.data.is_protected() {
                        PROTECTED
                    } else {
                        0
                    };
                    let preview = if attachment_preview(name, bytes).is_some() {
                        REVEALABLE
                    } else {
                        0
                    };
                    emit(
                        ATTACHMENT,
                        name,
                        peer,
                        PRESENT | protected | preview,
                        group,
                        bytes.len(),
                        "",
                    );
                }
            }
            Some(())
        })
        .map_or(1, |()| 0)
}

/// # Safety
/// `editor` and the non-null review token must remain live and shared for the
/// call. Non-null id must refer to an initialized readable UUID, and non-null key
/// to key_len initialized readable bytes; none may be mutated during the call.
/// The callback must have valid context and borrow the result only for the
/// synchronous invocation; no reentry, mutation or close, and discard results
/// on failure.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_merge_compare_reveal(
    editor: &CreatedVault,
    review: *const c_void,
    id: *const [u8; 16],
    kind: u32,
    key: *const u8,
    key_len: usize,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    // SAFETY: The caller keeps a live unmodified MergeReview token until the synchronous reveal
    // returns, including its callback; null is handled.
    let (Some(review), Some(receive)) = (unsafe { review.cast::<MergeReview>().as_ref() }, receive)
    else {
        return 1;
    };
    if id.is_null() || key.is_null() || !(1..=256).contains(&key_len) {
        return 1;
    }
    // SAFETY: The caller guarantees the non-null id points to one initialized, readable UUID array.
    // Copying the value does not retain the pointer.
    let id = EntryId::from_uuid(Uuid::from_bytes(unsafe { *id }));
    // SAFETY: The non-null key points to a readable initialized buffer under the caller contract.
    // Its length is bounded to 1..=256 and the borrow is valid throughout compare.
    let Ok(key) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return 1;
    };
    if !review.plan.entries.contains(&id) {
        return 1;
    }
    review
        .compare(editor, |vault, closing| {
            let entry = vault.live_entry(id)?;
            let attachment;
            let text = match kind {
                FIELD
                    if key != fields::OTP
                        && review.plan.comparison_fields().any(|name| name == key) =>
                {
                    entry.fields.get(key)?.as_str()
                }
                ATTACHMENT => {
                    attachment = entry.attachment_by_name(key)?;
                    attachment_preview(key, attachment.data.get())?
                }
                _ => return None,
            };
            if closing.load(Ordering::Acquire) || text.len() > MAX_PREVIEW {
                return None;
            }
            receive(context, text.as_ptr(), text.len());
            Some(())
        })
        .map_or(1, |()| 0)
}
