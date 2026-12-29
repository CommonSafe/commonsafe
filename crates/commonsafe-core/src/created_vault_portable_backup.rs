#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::{with_session_state, Vault};
use std::sync::atomic::{AtomicU8, Ordering};

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Verified = 0,
    Refused = 1,
    Uncertain = 2,
}

struct Review {
    workspace: Uuid,
    session: u64,
    revision: u64,
    head: Committed,
    attempted: bool,
}

impl Review {
    fn begin(editor: &CreatedVault, session: u64) -> Option<Self> {
        if !editor.workspace.is_test_library()
            || !matches!(editor.access, Access::Editing(handle) if handle == session)
        {
            return None;
        }
        let head = editor.workspace.load().ok()?;
        if editor.latest.as_ref() != Some(&head) || !editor.workspace.backup_available(&head) {
            return None;
        }
        let revision = with_session_state(session, |live, closing| {
            let key = live.write_key()?;
            let stopped = || closing.load(Ordering::Acquire);
            let parsed =
                Vault::parse_bounded(&head.snapshot.bytes, key.clone(), stopped, true).ok()?;
            if parsed != live.db || stopped() {
                return None;
            }
            live.app_owned_revision
        })?;
        let review = Self {
            workspace: editor.workspace.id(),
            session,
            revision,
            head,
            attempted: false,
        };
        review.current(editor).then_some(review)
    }

    fn current(&self, editor: &CreatedVault) -> bool {
        !self.attempted
            && editor.workspace.is_test_library()
            && editor.workspace.id() == self.workspace
            && matches!(editor.access, Access::Editing(handle) if handle == self.session)
            && editor.latest.as_ref() == Some(&self.head)
            && with_session_result(self.session, |live| live.app_owned_revision)
                == Some(self.revision)
            && editor.workspace.backup_available(&self.head)
    }

    fn copy(
        &mut self,
        editor: &CreatedVault,
        confirmed: bool,
        cancelled: impl Fn() -> bool + std::panic::RefUnwindSafe,
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()> + std::panic::RefUnwindSafe,
    ) -> Outcome {
        if !confirmed || self.attempted || cancelled() || !self.current(editor) {
            return Outcome::Refused;
        }
        self.attempted = true;
        let outcome = AtomicU8::new(Outcome::Refused as u8);
        with_session_state(self.session, |live, closing| {
            let stopped = || closing.load(Ordering::Acquire) || cancelled();
            if live.app_owned_revision != Some(self.revision) || stopped() {
                return None;
            }
            let key = live.write_key()?;
            let authenticate = |staged: &[u8]| {
                Vault::parse_bounded(staged, key.clone(), stopped, true)
                    .is_ok_and(|parsed| parsed == live.db && !stopped())
            };
            editor
                .workspace
                .copy_portable_backup(&self.head, stopped, authenticate, |point| {
                    if point == CreatedCheckpoint::AfterPublish {
                        outcome.store(Outcome::Uncertain as u8, Ordering::Release);
                    }
                    checkpoint(point)
                })
                .ok()?;
            if !stopped() {
                outcome.store(Outcome::Verified as u8, Ordering::Release);
            }
            Some(())
        });
        match outcome.load(Ordering::Acquire) {
            0 => Outcome::Verified,
            2 => Outcome::Uncertain,
            _ => Outcome::Refused,
        }
    }
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_backup_begin(
    editor: &CreatedVault,
    session: u64,
) -> *mut c_void {
    Review::begin(editor, session).map_or(ptr::null_mut(), |review| {
        Box::into_raw(Box::new(review)).cast()
    })
}

#[no_mangle]
/// # Safety
/// Editor is live; non-null review points to an aligned initialized Review with exclusive
/// mutable access for the call, not concurrently closed or aliased.
pub unsafe extern "C" fn commonsafe_synthetic_backup_copy(
    editor: &CreatedVault,
    review: *mut c_void,
    confirmed: i32,
) -> i32 {
    // SAFETY: Caller guarantees a live aligned Review with exclusive access through copy; as_mut
    // rejects null.
    let Some(review) = (unsafe { review.cast::<Review>().as_mut() }) else {
        return Outcome::Refused as i32;
    };
    review.copy(editor, confirmed == 1, || false, |_| Ok(())) as i32
}

#[no_mangle]
/// # Safety
/// Non-null review is the sole owned result from backup_begin. No live borrows or concurrent
/// operations may remain, and the handle cannot be used or freed again.
pub unsafe extern "C" fn commonsafe_synthetic_backup_close(review: *mut c_void) {
    if !review.is_null() {
        // SAFETY: Caller transfers the sole non-null owned Review allocation returned by
        // backup_begin after all borrows ended.
        drop(unsafe { Box::from_raw(review.cast::<Review>()) });
    }
}

#[path = "created_vault_portable_restore.rs"]
mod restore;

#[cfg(test)]
#[path = "created_vault_portable_backup_tests.rs"]
mod tests;
