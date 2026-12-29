//! Test-only binding from a reviewed merge to a separate encrypted recovery slot.
#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::{
    created_model::entry_merge::{Choices, Plan},
    with_session_state, Vault,
};
use std::sync::atomic::Ordering;

#[cfg(test)]
#[path = "created_vault_entry_merge_tests.rs"]
mod tests;

#[path = "created_vault_merge_compare.rs"]
mod compare;

struct MergeReview {
    workspace: Uuid,
    handle: u64,
    revision: u64,
    base: Committed,
    plan: Plan,
}

impl MergeReview {
    fn bind(editor: &CreatedVault, candidates: &[EntryId], survivor: EntryId) -> Option<Self> {
        let Access::Editing(handle) = editor.access else {
            return None;
        };
        let base = editor.workspace.load().ok()?;
        if editor.latest.as_ref() != Some(&base) {
            return None;
        }
        let (revision, plan) = with_session_result(handle, |vault| {
            vault.write_key()?;
            Some((
                vault.app_owned_revision?,
                Plan::inspect(vault, candidates, survivor).ok()?,
            ))
        })?;
        Some(Self {
            workspace: editor.workspace.id(),
            handle,
            revision,
            base,
            plan,
        })
    }

    fn stage(
        &self,
        editor: &CreatedVault,
        choices: Choices<'_>,
        cancel: impl Fn() -> bool + std::panic::RefUnwindSafe,
    ) -> Option<()> {
        if editor.workspace.id() != self.workspace
            || !matches!(editor.access, Access::Editing(handle) if handle == self.handle)
            || editor.latest.as_ref() != Some(&self.base)
            || cancel()
        {
            return None;
        }
        with_session_state(self.handle, |source, closing| {
            let cancelled = || closing.load(Ordering::Acquire) || cancel();
            if source.app_owned_revision? != self.revision {
                return None;
            }
            let key = source.write_key()?.clone();
            let mut candidate = Vault {
                db: Vault::parse_bounded(&self.base.snapshot.bytes, key.clone(), cancelled, true)
                    .ok()?,
                save_key: Some(key),
                app_owned_revision: Some(self.revision),
            };
            if source.db != candidate.db {
                return None;
            }
            self.plan.apply(source, &mut candidate, choices)?;
            let bytes = seal(&candidate, cancelled)?;
            editor
                .workspace
                .write_recovery(&self.base, &bytes, cancelled, || {})
                .ok()
        })
    }
}

type Visitor = extern "C" fn(*mut std::ffi::c_void, u32, u32, *const u8, usize, *const u8);

#[repr(C)]
pub struct MergeChoice {
    row: u32,
    id: [u8; 16],
}

impl MergeReview {
    fn current(&self, editor: &CreatedVault) -> bool {
        editor.workspace.is_test_library()
            && editor.workspace.id() == self.workspace
            && matches!(editor.access, Access::Editing(handle) if handle == self.handle)
            && editor.latest.as_ref() == Some(&self.base)
            && with_session_result(self.handle, |live| live.app_owned_revision)
                == Some(self.revision)
            && editor.workspace.load().ok().as_ref() == Some(&self.base)
    }
}

/// The caller supplies exactly count consecutive UUIDs and one survivor UUID.
/// # Safety
/// `editor` must be a valid live shared reference. Non-null input pointers
/// must supply count initialized readable UUID arrays and one survivor UUID,
/// respectively. A non-null result is owned by the caller and must be closed
/// exactly once with merge_close.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_merge_begin(
    editor: &CreatedVault,
    session: u64,
    ids: *const [u8; 16],
    count: usize,
    survivor: *const [u8; 16],
) -> *mut std::ffi::c_void {
    fn begin(
        editor: &CreatedVault,
        session: u64,
        ids: &[[u8; 16]],
        survivor: [u8; 16],
    ) -> Option<MergeReview> {
        if !editor.workspace.is_test_library() || editor.session() != session {
            return None;
        }
        let entries: Vec<_> = ids
            .iter()
            .map(|&id| EntryId::from_uuid(Uuid::from_bytes(id)))
            .collect();
        let review = MergeReview::bind(
            editor,
            &entries,
            EntryId::from_uuid(Uuid::from_bytes(survivor)),
        )?;
        with_session_state(session, |live, closing| {
            let cancelled = || closing.load(Ordering::Acquire);
            if live.app_owned_revision != Some(review.revision) {
                return None;
            }
            let saved = Vault {
                db: Vault::parse_bounded(
                    &review.base.snapshot.bytes,
                    live.write_key()?.clone(),
                    cancelled,
                    true,
                )
                .ok()?,
                save_key: None,
                app_owned_revision: None,
            };
            (!cancelled() && saved.db == live.db).then_some(())
        })?;
        review.current(editor).then_some(review)
    }

    if !(2..=8).contains(&count) || ids.is_null() || survivor.is_null() {
        return std::ptr::null_mut();
    }
    let Some(review) = begin(
        editor,
        session,
        // SAFETY: The caller supplies count initialized consecutive UUID arrays; count is 2 through
        // 8 and ids was checked non-null. The slice is shared and used only during begin.
        unsafe { std::slice::from_raw_parts(ids, count) },
        // SAFETY: The caller supplies a readable initialized survivor UUID; null was checked and
        // the array is copied, not retained.
        unsafe { *survivor },
    ) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(review)).cast()
}

/// # Safety
/// `review` must be null or a still-owned token returned by merge_begin. It
/// must not be used concurrently or after being closed.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_merge_close(review: *mut std::ffi::c_void) {
    if !review.is_null() {
        // SAFETY: The caller transfers sole ownership of the live Box<MergeReview> token allocated
        // by merge_begin; the token is freed exactly once.
        drop(unsafe { Box::from_raw(review.cast::<MergeReview>()) });
    }
}

/// # Safety
/// `editor` must remain a live shared reference. A non-null review pointer
/// must refer to a still-live merge_begin token, without mutation or close
/// during this call.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_merge_current(
    editor: &CreatedVault,
    review: *const std::ffi::c_void,
) -> i32 {
    i32::from(
        // SAFETY: The caller keeps the live MergeReview allocation valid, shared and unmodified
        // throughout current(), or supplies null which as_ref rejects.
        unsafe { review.cast::<MergeReview>().as_ref() }
            .is_some_and(|review| review.current(editor)),
    )
}

/// # Safety
/// `editor` and a non-null review token must remain live and shared throughout
/// the call. The visitor must use its valid caller context and borrowed spans
/// (name and an optional 16-byte UUID) only during each synchronous invocation,
/// return normally and not reenter, close or mutate the editor or review.
/// Discard provisional visitor output if the function reports failure.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_merge_visit(
    editor: &CreatedVault,
    review: *const std::ffi::c_void,
    ctx: *mut std::ffi::c_void,
    visit: Option<Visitor>,
) -> i32 {
    // SAFETY: The caller keeps the live MergeReview allocation valid for the entire synchronous
    // visit including callbacks; null is rejected.
    let (Some(review), Some(visit)) = (unsafe { review.cast::<MergeReview>().as_ref() }, visit)
    else {
        return 1;
    };
    if !review.current(editor) {
        return 1;
    }
    with_session_state(review.handle, |live, closing| {
        if live.app_owned_revision != Some(review.revision) {
            return None;
        }
        review.plan.conflicts(|row, kind, name, id| {
            if !closing.load(Ordering::Acquire) {
                let uuid = id.map(|entry| entry.uuid());
                visit(
                    ctx,
                    row,
                    kind,
                    name.as_ptr(),
                    name.len(),
                    uuid.as_ref()
                        .map_or(std::ptr::null(), |id| id.as_bytes().as_ptr()),
                );
            }
        })
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// `editor` and the live review token must remain valid shared references during
/// this call. Non-null picks must point to count initialized aligned readable
/// MergeChoice values; non-null notes must point to notes_len readable bytes.
/// Inputs must not be mutated during this synchronous call. Null pointers
/// are allowed for zero-length inputs as specified by each field.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_merge_stage(
    editor: &CreatedVault,
    review: *const std::ffi::c_void,
    picks: *const MergeChoice,
    count: usize,
    notes: *const u8,
    notes_len: usize,
    confirmed: i32,
) -> i32 {
    fn stage(
        editor: &CreatedVault,
        review: &MergeReview,
        picks: &[MergeChoice],
        notes: Option<&[u8]>,
    ) -> Option<()> {
        if review.plan.needs_notes() != notes.is_some() {
            return None;
        }
        let mut choices = Choices {
            notes: notes.map(std::str::from_utf8).transpose().ok()?,
            ..Choices::default()
        };
        for pick in picks {
            review.plan.choose(
                &mut choices,
                pick.row,
                EntryId::from_uuid(Uuid::from_bytes(pick.id)),
            )?;
        }
        review.stage(editor, choices, || false)
    }
    // SAFETY: The caller supplies a live, unmodified MergeReview token and excludes close for the
    // duration of this stage; null is rejected.
    let Some(review) = (unsafe { review.cast::<MergeReview>().as_ref() }) else {
        return 1;
    };
    if confirmed != 1
        || count > 128
        || (count != 0 && picks.is_null())
        || notes_len > crate::MAX_EDIT_BYTES
        || (notes_len != 0 && notes.is_null())
        || !review.current(editor)
    {
        return 1;
    }
    let picks = if count == 0 {
        &[]
    } else {
        // SAFETY: The caller guarantees count readable initialized MergeChoice values at
        // appropriate alignment; this branch excludes zero length, count is bounded and null was
        // rejected.
        unsafe { std::slice::from_raw_parts(picks, count) }
    };
    // SAFETY: For non-null notes the caller guarantees notes_len readable bytes; the bounded shared
    // slice is consumed synchronously by stage, including when length is zero.
    let notes = (!notes.is_null()).then(|| unsafe { std::slice::from_raw_parts(notes, notes_len) });
    stage(editor, review, picks, notes).map_or(1, |()| 0)
}
