//! Private test-vault review and explicit adoption. The recovery slot and
//! previous immutable KDBX remain available after the manifest changes.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::{with_session_state, Vault};
use std::sync::atomic::{AtomicU8, Ordering};

#[cfg(test)]
#[path = "recovery_candidate_review_tests.rs"]
mod tests;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RecoveryReviewSummary {
    current_count: u32,
    draft_count: u32,
}

struct Review {
    workspace: Uuid,
    session: u64,
    revision: u64,
    head: Committed,
    draft: Snapshot,
    offset: usize,
    summary: RecoveryReviewSummary,
    checked: bool,
    attempted: bool,
}

impl Review {
    fn open(editor: &CreatedVault, expected: u64) -> Option<Self> {
        if !editor.workspace.is_test_library()
            || !matches!(editor.access, Access::Editing(handle) if handle == expected)
        {
            return None;
        }
        let head = editor.workspace.load().ok()?;
        if editor.latest.as_ref() != Some(&head) {
            return None;
        }
        let (draft, offset) = editor.workspace.read_current_recovery(&head).ok()?;
        let (revision, summary) = with_session_state(expected, |live, closing| {
            let cancelled = || closing.load(Ordering::Acquire);
            let revision = live.app_owned_revision?;
            let key = live.write_key()?;
            let original = Vault {
                db: Vault::parse_bounded(&head.snapshot.bytes, key.clone(), cancelled, true)
                    .ok()?,
                save_key: None,
                app_owned_revision: None,
            };
            if original.db != live.db {
                return None;
            }
            let candidate = Vault {
                db: Vault::parse_bounded(draft.bytes.get(offset..)?, key.clone(), cancelled, true)
                    .ok()?,
                save_key: None,
                app_owned_revision: None,
            };
            let summary = RecoveryReviewSummary {
                current_count: live_count(live)?,
                draft_count: live_count(&candidate)?,
            };
            Some((revision, summary))
        })?;
        let review = Self {
            workspace: editor.workspace.id(),
            session: expected,
            revision,
            head,
            draft,
            offset,
            summary,
            checked: false,
            attempted: false,
        };
        review.current(editor).then_some(review)
    }

    fn same_record(&self, editor: &CreatedVault) -> bool {
        editor.latest.as_ref() == Some(&self.head)
            && editor
                .workspace
                .read_current_recovery(&self.head)
                .ok()
                .is_some_and(|(draft, offset)| draft == self.draft && offset == self.offset)
    }

    fn current(&self, editor: &CreatedVault) -> bool {
        editor.workspace.is_test_library()
            && editor.workspace.id() == self.workspace
            && matches!(editor.access, Access::Editing(handle) if handle == self.session)
            && with_session_result(self.session, |live| live.app_owned_revision)
                == Some(self.revision)
            && self.same_record(editor)
    }

    fn confirm(
        &mut self,
        editor: &CreatedVault,
        confirmed: bool,
        cancelled: impl Fn() -> bool + std::panic::RefUnwindSafe,
    ) -> Option<()> {
        if self.checked || !confirmed || cancelled() || !self.current(editor) {
            return None;
        }
        with_session_state(self.session, |live, closing| {
            let stopped = || closing.load(Ordering::Acquire) || cancelled();
            if live.app_owned_revision != Some(self.revision) || stopped() {
                return None;
            }
            let key = live.write_key()?;
            let head = Vault {
                db: Vault::parse_bounded(&self.head.snapshot.bytes, key.clone(), stopped, true)
                    .ok()?,
                save_key: None,
                app_owned_revision: None,
            };
            // Some draft edits do not increment the revision. Check the model
            // against the authenticated committed snapshot before accepting.
            if live.db != head.db {
                return None;
            }
            (!stopped() && self.same_record(editor)).then_some(())
        })?;
        self.checked = true;
        Some(())
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adoption {
    Refused = 1,
    Uncertain = 2,
    Committed = 0,
}

impl Review {
    fn adopt(
        &mut self,
        editor: &mut CreatedVault,
        confirmed: bool,
        cancelled: impl Fn() -> bool + std::panic::RefUnwindSafe,
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()> + std::panic::RefUnwindSafe,
    ) -> Adoption {
        if !self.checked || self.attempted || !confirmed || cancelled() || !self.current(editor) {
            return Adoption::Refused;
        }
        self.attempted = true;
        // with_session_state intentionally suppresses its return on a
        // concurrent lock. Record the manifest transition before its result
        // can be suppressed so the caller never reports a false refusal.
        let outcome = AtomicU8::new(Adoption::Refused as u8);
        let saved = with_session_state(self.session, |live, closing| {
            let stopped = || closing.load(Ordering::Acquire) || cancelled();
            if live.app_owned_revision != Some(self.revision) || stopped() {
                return None;
            }
            let key = live.write_key()?;
            let valid = |original: &[u8], candidate: &[u8]| {
                let parse = |bytes| {
                    Some(Vault {
                        db: Vault::parse_bounded(bytes, key.clone(), stopped, true).ok()?,
                        save_key: None,
                        app_owned_revision: None,
                    })
                };
                let Some(base) = parse(original) else {
                    return false;
                };
                if base.db != live.db {
                    return false;
                }
                parse(candidate).is_some_and(|draft| {
                    crate::created_model::groups::validate_hierarchy(&draft.db).is_some()
                })
            };
            let result = editor
                .workspace
                .publish_recovery(
                    &self.head,
                    &self.draft,
                    self.offset,
                    stopped,
                    valid,
                    |point| {
                        if point == CreatedCheckpoint::AfterManifestCommit {
                            outcome.store(Adoption::Uncertain as u8, Ordering::Release);
                        }
                        checkpoint(point)
                    },
                )
                .ok()?;
            outcome.store(Adoption::Committed as u8, Ordering::Release);
            Some(result)
        });
        let status = match outcome.load(Ordering::Acquire) {
            0 => Adoption::Committed,
            2 => Adoption::Uncertain,
            _ => Adoption::Refused,
        };
        if status != Adoption::Refused {
            editor.lock();
            // A lock racing the return or an uncertain sync requires reload
            // via a fresh authenticated workspace open.
            editor.latest = saved;
        }
        status
    }
}

fn retained_draft_matches_head(editor: &CreatedVault) -> bool {
    if !editor.workspace.is_test_library() {
        return false;
    }
    let Access::Editing(handle) = editor.access else {
        return false;
    };
    let Some(head) = &editor.latest else {
        return false;
    };
    with_session_result(handle, |live| {
        live.write_key()?;
        // Exact ciphertext equality with the authenticated current commit.
        // The check does not establish the acknowledgement of a past action.
        editor.workspace.recovery_matches_saved(head).ok()
    }) == Some(true)
}

fn live_count(vault: &Vault) -> Option<u32> {
    u32::try_from(
        vault
            .db
            .iter_all_entries()
            .filter(|entry| crate::group_is_live(&vault.db, entry.parent_id()))
            .count(),
    )
    .ok()
}

#[no_mangle]
/// # Safety
/// The editor is live and non-null summary is aligned exclusively writable
/// RecoveryReviewSummary storage disjoint from editor/session data. A returned non-null review
/// is an owned handle; close it once after all uses.
pub unsafe extern "C" fn commonsafe_synthetic_recovery_review_begin(
    editor: &CreatedVault,
    expected: u64,
    summary: *mut RecoveryReviewSummary,
) -> *mut c_void {
    if summary.is_null() {
        return ptr::null_mut();
    }
    let Some(review) = Review::open(editor, expected) else {
        return ptr::null_mut();
    };
    // SAFETY: Summary was checked non-null; caller guarantees exclusive aligned output storage
    // separate from editor/session state.
    unsafe { summary.write(review.summary) };
    Box::into_raw(Box::new(review)).cast()
}

#[no_mangle]
/// # Safety
/// Editor is live; non-null review is a live aligned Review handle immutably borrowed for the
/// full call, with no concurrent mutation or close.
pub unsafe extern "C" fn commonsafe_synthetic_recovery_review_current(
    editor: &CreatedVault,
    review: *const c_void,
) -> i32 {
    i32::from(
        // SAFETY: Caller guarantees an immutable live aligned Review handle throughout; as_ref
        // rejects null.
        unsafe { review.cast::<Review>().as_ref() }.is_some_and(|review| review.current(editor)),
    )
}

#[no_mangle]
/// # Safety
/// Editor is live; non-null review is an aligned live Review with exclusive mutable access for
/// this call and cannot be concurrently closed.
pub unsafe extern "C" fn commonsafe_synthetic_recovery_review_confirm(
    editor: &CreatedVault,
    review: *mut c_void,
    confirmed: i32,
) -> i32 {
    // SAFETY: Caller guarantees an exclusive valid initialized Review handle during confirmation;
    // as_mut rejects null.
    let Some(review) = (unsafe { review.cast::<Review>().as_mut() }) else {
        return 1;
    };
    i32::from(review.confirm(editor, confirmed == 1, || false).is_none())
}

#[no_mangle]
/// # Safety
/// Non-null review is the sole owned handle returned by review_begin. No borrowed references
/// or concurrent calls may remain and it must not be reused or released again.
pub unsafe extern "C" fn commonsafe_synthetic_recovery_review_close(review: *mut c_void) {
    if !review.is_null() {
        // SAFETY: Caller transfers the sole owned allocation from review_begin after all borrows
        // ended; null was excluded.
        drop(unsafe { Box::from_raw(review.cast::<Review>()) });
    }
}

#[no_mangle]
/// # Safety
/// Editor is exclusively borrowed for the call. Non-null review is an aligned live Review with
/// exclusive mutable access, disjoint from editor and not concurrently accessed or closed.
pub unsafe extern "C" fn commonsafe_synthetic_recovery_review_adopt(
    editor: &mut CreatedVault,
    review: *mut c_void,
    confirmed: i32,
) -> i32 {
    // SAFETY: Caller guarantees exclusive disjoint Review access during adoption; as_mut rejects
    // null.
    let Some(review) = (unsafe { review.cast::<Review>().as_mut() }) else {
        return 1;
    };
    review.adopt(editor, confirmed == 1, || false, |_| Ok(())) as i32
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_recovery_matches_saved(editor: &CreatedVault) -> i32 {
    i32::from(retained_draft_matches_head(editor))
}
