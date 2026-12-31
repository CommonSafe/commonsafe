//! Opt-in app-owned vault recovery. Opening a draft grants read-only access.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::with_session_state;
use std::sync::atomic::Ordering;

#[cfg(test)]
#[path = "created_vault_recovery_tests.rs"]
mod tests;

impl CreatedVault {
    fn save_recovery(&self, after_flush: impl Fn() + std::panic::RefUnwindSafe) -> Option<()> {
        let Access::Editing(handle) = self.access else {
            return None;
        };
        let base = self.latest.as_ref()?;
        with_session_state(handle, |vault, closing| {
            let cancelled = || closing.load(Ordering::Acquire);
            let bytes = seal(vault, cancelled)?;
            self.workspace
                .write_recovery(base, &bytes, cancelled, &after_flush)
                .ok()
        })
    }

    fn open_recovery(&mut self, password: &str) -> Option<u64> {
        if !matches!(self.access, Access::Locked) {
            return None;
        }
        let latest = self.latest.as_ref()?;
        let (record, offset) = self.workspace.read_recovery(latest).ok()?;
        let mut draft = open_authored(record.bytes.get(offset..)?, password, || false)?;
        draft.save_key = None;
        draft.app_owned_revision = None;
        // Authenticate first, then recheck the selected workspace and head.
        if self.workspace.load().ok()?.ne(latest) {
            return None;
        }
        let handle = register_session(draft)?;
        self.access = Access::Viewing(handle);
        self.recovery_view = Some(record);
        Some(handle)
    }
    fn discard_recovery(&mut self, expected_handle: u64) -> Option<()> {
        let Access::Viewing(handle) = self.access else {
            return None;
        };
        if handle != expected_handle {
            return None;
        }
        let expected = self.recovery_view.as_ref()?;
        let head = self.latest.as_ref()?;
        with_session_state(handle, |_, closing| {
            if closing.load(Ordering::Acquire) {
                return None;
            }
            self.workspace.discard_recovery(head, expected).ok()
        })?;
        self.lock();
        Some(())
    }
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_save_recovery(editor: &CreatedVault) -> i32 {
    i32::from(editor.save_recovery(|| {}).is_none())
}

/// # Safety
/// The password must address `size` readable bytes for this call.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_open_recovery(
    editor: &mut CreatedVault,
    password: *const u8,
    size: usize,
) -> u64 {
    if VISITING.get() {
        return 0;
    }
    // SAFETY: Caller retains the initialized immutable password span through this synchronous
    // recovery open; input rejects null, bounds, and invalid UTF-8.
    let Some(password) = (unsafe { input(password, size) }) else {
        return 0;
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        editor.open_recovery(password)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_discard_recovery(
    editor: &mut CreatedVault,
    session: u64,
) -> i32 {
    if VISITING.get() {
        return 1;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        i32::from(editor.discard_recovery(session).is_none())
    }))
    .unwrap_or(1)
}
