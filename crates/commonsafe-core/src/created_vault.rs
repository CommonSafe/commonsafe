//! Test-only native editor. Only a verified private workspace commit can be resumed.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use crate::{
    atomic_save::{
        created_store::{
            library::{valid_label, CreatedLibrary},
            Committed, CreatedStore,
        },
        CreatedCheckpoint, Snapshot,
    },
    commonsafe_can_edit, commonsafe_lock, commonsafe_open,
    created_model::{add, create, delete, input, open_authored, seal},
    register_session, with_session_result, BytesVisitor, VISITING,
};
use keepass::db::EntryId;
use std::sync::Arc;
use std::{ffi::c_void, io, ptr};
#[cfg(target_os = "macos")]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
use uuid::Uuid;

#[cfg(any(target_os = "macos", test))]
use crate::atomic_save::created_store::WorkspaceCleanup;

#[cfg(test)]
#[path = "created_vault_crash_tests.rs"]
mod crash_tests;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "spreadsheet_import.rs"]
mod spreadsheet_import;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "authenticator_migration.rs"]
mod authenticator_migration;

#[cfg(all(test, target_os = "macos"))]
#[path = "vault_credential_staging.rs"]
mod credential_staging;

#[cfg(target_os = "macos")]
#[path = "created_vault_recovery.rs"]
mod recovery;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "created_vault_password_policy.rs"]
mod password_policy;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "created_vault_portable_backup.rs"]
mod portable_backup;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "recovery_candidate_review.rs"]
mod recovery_candidate_review;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "created_vault_entry_merge.rs"]
mod entry_merge;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "vault_checkup.rs"]
mod vault_checkup;

enum Access {
    Locked,
    Editing(u64),
    Viewing(u64),
}

pub struct CreatedVault {
    workspace: CreatedStore,
    access: Access,
    latest: Option<Committed>,
    #[cfg(target_os = "macos")]
    recovery_view: Option<Snapshot>,
}

impl CreatedVault {
    #[cfg(test)]
    fn new(password: &str) -> io::Result<Self> {
        Self::new_with_cleanup(password).0
    }

    #[cfg(any(target_os = "macos", test))]
    fn new_with_cleanup(password: &str) -> (io::Result<Self>, WorkspaceCleanup) {
        let mut cleanup = WorkspaceCleanup::NoFailureReported;
        let result = Self::new_with(
            || {
                let (result, outcome) = CreatedStore::new_with_cleanup();
                cleanup = outcome;
                result
            },
            password,
        );
        (result, cleanup)
    }

    fn new_with(
        workspace: impl FnOnce() -> io::Result<CreatedStore>,
        password: &str,
    ) -> io::Result<Self> {
        let vault = create(password)?;
        let workspace = workspace()?;
        let handle =
            register_session(vault).ok_or_else(|| io::Error::other("session unavailable"))?;
        Ok(Self {
            workspace,
            access: Access::Editing(handle),
            latest: None,
            #[cfg(target_os = "macos")]
            recovery_view: None,
        })
    }

    fn session(&self) -> u64 {
        match self.access {
            Access::Editing(handle) | Access::Viewing(handle) => handle,
            Access::Locked => 0,
        }
    }

    fn lock(&mut self) {
        commonsafe_lock(self.session());
        self.access = Access::Locked;
        #[cfg(target_os = "macos")]
        {
            self.recovery_view = None;
        }
    }

    fn add(&self, title: &str) -> i32 {
        let Access::Editing(handle) = self.access else {
            return 1;
        };
        add(handle, title)
    }

    fn delete(&self, id: EntryId) -> i32 {
        let Access::Editing(handle) = self.access else {
            return 1;
        };
        delete(handle, id)
    }

    fn save(&mut self) -> io::Result<()> {
        self.save_checked(|_| {})
    }

    fn save_checked(&mut self, checkpoint: impl Fn(CreatedCheckpoint)) -> io::Result<()> {
        let Access::Editing(handle) = self.access else {
            return Err(io::Error::other("editing session required"));
        };
        let ciphertext = with_session_result(handle, |vault| seal(vault, || false))
            .ok_or_else(|| io::Error::other("encrypted snapshot did not verify"))?;
        self.latest = Some(self.workspace.publish(
            self.latest.as_ref(),
            &ciphertext,
            checkpoint,
        )?);
        Ok(())
    }

    fn verified_latest(&self) -> Option<Snapshot> {
        let saved = self.latest.as_ref()?;
        let actual = self.workspace.load().ok()?;
        (actual == *saved).then_some(actual.snapshot)
    }

    #[cfg(any(target_os = "macos", test))]
    fn open_owned(id: Uuid, password: &str) -> io::Result<Self> {
        Self::open_store(CreatedStore::open(id)?, password)
    }

    fn open_store(workspace: CreatedStore, password: &str) -> io::Result<Self> {
        let latest = workspace.load()?;
        let mut editor = Self {
            workspace,
            access: Access::Locked,
            latest: Some(latest),
            #[cfg(target_os = "macos")]
            recovery_view: None,
        };
        if editor.resume_editing(password) == 0 {
            return Err(io::Error::other("could not unlock the committed workspace"));
        }
        Ok(editor)
    }

    fn resume_editing(&mut self, password: &str) -> u64 {
        let Some(snapshot) = self.verified_latest() else {
            return 0;
        };
        let Some(vault) = open_authored(&snapshot.bytes, password, || false) else {
            return 0;
        };
        let Some(handle) = register_session(vault) else {
            return 0;
        };
        self.access = Access::Editing(handle);
        handle
    }

    fn reopen_read_only(&mut self, password: &str) -> u64 {
        let Some(snapshot) = self.verified_latest() else {
            return 0;
        };
        let mut handle = 0;
        // SAFETY: Snapshot bytes and password are live immutable slices with exact lengths;
        // local handle is separate aligned exclusive output for this synchronous open.
        let status = unsafe {
            commonsafe_open(
                snapshot.bytes.as_ptr(),
                snapshot.bytes.len(),
                password.as_ptr(),
                password.len(),
                &mut handle,
            )
        };
        if status != 0 || commonsafe_can_edit(handle) != 0 {
            commonsafe_lock(handle);
            return 0;
        }
        self.access = Access::Viewing(handle);
        handle
    }
}

impl Drop for CreatedVault {
    fn drop(&mut self) {
        self.lock();
    }
}

#[cfg(target_os = "macos")]
/// # Safety
/// A non-null password points to size initialized immutable bytes for this call. A returned
/// non-null editor is the caller-owned handle, released once by close.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_new(
    password: *const u8,
    size: usize,
) -> *mut CreatedVault {
    // SAFETY: The caller supplies the password span under the same contract.
    // The legacy entry point has no diagnostic output.
    unsafe { commonsafe_created_vault_new_with_cleanup_status(password, size, None) }
}

/// Create a temporary fixture workspace and optionally return its cleanup status.
///
/// # Safety
/// Password and returned-editor ownership follow [commonsafe_created_vault_new].
/// A non-null output points to one initialized byte exclusively writable for
/// this call, disjoint from the password span. It is overwritten on every return.
#[cfg(target_os = "macos")]
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_new_with_cleanup_status(
    password: *const u8,
    size: usize,
    cleanup_status: Option<&mut u8>,
) -> *mut CreatedVault {
    let outcome = if VISITING.get() {
        None
    } else {
        std::panic::catch_unwind(|| {
            // SAFETY: The caller supplies the immutable password span; input
            // rejects null, size out of bounds and invalid UTF-8.
            let password = unsafe { input(password, size) }?;
            let (result, cleanup) = CreatedVault::new_with_cleanup(password);
            let editor = result
                .ok()
                .map_or(ptr::null_mut(), |editor| Box::into_raw(Box::new(editor)));
            Some((editor, cleanup))
        })
        .ok()
        .flatten()
    };
    let (editor, cleanup) =
        outcome.unwrap_or((ptr::null_mut(), WorkspaceCleanup::NoFailureReported));
    if let Some(output) = cleanup_status {
        *output = u8::from(cleanup == WorkspaceCleanup::Failed);
    }
    editor
}

/// # Safety
/// Non-null editor is the sole owned live CreatedVault handle returned by a creation/open
/// function, with all borrows and active operations ended. Never reuse or free it again after
/// close.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_close(editor: *mut CreatedVault) {
    if !editor.is_null() && !VISITING.get() {
        // SAFETY: Caller transfers sole ownership of the Rust Box from new/open; null and reentry
        // were rejected.
        drop(unsafe { Box::from_raw(editor) });
    }
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_session(editor: &CreatedVault) -> u64 {
    editor.session()
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_lock(editor: &mut CreatedVault) {
    if !VISITING.get() {
        editor.lock();
    }
}

/// # Safety
/// The editor is live for this call. A non-null title points to size initialized immutable
/// bytes until return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_add(
    editor: &CreatedVault,
    title: *const u8,
    size: usize,
) -> i32 {
    // SAFETY: The caller retains the initialized immutable title span through this call; input
    // validates null, size and UTF-8.
    unsafe { input(title, size) }.map_or(1, |title| editor.add(title))
}

/// # Safety
/// The editor is a live shared borrow. Non-null id spans 16 initialized bytes; a non-null
/// value spans length immutable bytes through the complete call, separate from mutable session
/// state. Zero length represents empty notes.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_edit_notes(
    editor: &CreatedVault,
    id: *const u8,
    value: *const u8,
    length: usize,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    if id.is_null() {
        return 1;
    }
    let notes = if length == 0 {
        ""
    } else {
        // SAFETY: The caller retains the nonempty note span; input checks null, length bounds and
        // UTF-8.
        let Some(notes) = (unsafe { input(value, length) }) else {
            return 1;
        };
        notes
    };
    // SAFETY: Null ID was rejected and caller supplies 16 initialized bytes; alignment one.
    let id = EntryId::from_uuid(Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() }));
    crate::with_session(handle, |vault| {
        vault.edit_entry(id, crate::EntryField::Notes, notes).ok()
    })
}

/// # Safety
/// The editor is live. A non-null ID addresses 16 readable bytes. The callback context is
/// valid, borrowed notes bytes are provisional until success and valid only inside the
/// synchronous visitor, which must not reenter or wait on the ABI.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_notes(
    editor: &CreatedVault,
    id: *const u8,
    context: *mut c_void,
    visit: Option<BytesVisitor>,
) -> i32 {
    // SAFETY: The caller guarantees the UUID span and live nonreentrant visitor; notes are
    // borrowed only synchronously.
    unsafe { crate::created_model::visit_notes(editor.session(), id, context, visit) }
}

/// # Safety
/// A live editor and non-null ID of 16 initialized bytes are required. Non-null URI spans
/// length immutable bytes until return. Null URI with length zero removes the TOTP setting.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_edit_totp(
    editor: &CreatedVault,
    id: *const u8,
    uri: *const u8,
    length: usize,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: Editing access was required above; the caller supplies the UUID and URI spans for
    // the validating helper.
    unsafe { crate::created_model::edit_totp(handle, id, uri, length) }
}

/// # Safety
/// A non-null ID addresses 16 initialized bytes. The editor and callback context remain live;
/// callback metadata is borrowed only during the call and provisional until success. The
/// callback returns normally without reentry or session-dependent waits.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_custom_visit(
    editor: &CreatedVault,
    id: *const u8,
    context: *mut c_void,
    receive: Option<crate::created_model::custom::NameVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The UUID and synchronous visitor context meet the custom metadata borrow contract.
    unsafe { crate::created_model::custom::visit(handle, id, context, receive) }
}

/// # Safety
/// A non-null ID addresses 16 initialized bytes; non-null name spans length immutable bytes.
/// The editor and callback context remain live. Protected output is provisional until success
/// and only borrowed during the synchronous callback, which must not reenter or wait on the
/// session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_custom_reveal(
    editor: &CreatedVault,
    id: *const u8,
    name: *const u8,
    length: usize,
    context: *mut c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller supplies readable UUID/name spans and a live nonreentrant visitor
    // context.
    unsafe { crate::created_model::custom::reveal(handle, id, name, length, context, receive) }
}

/// # Safety
/// A non-null ID addresses 16 initialized bytes. Non-null changes is an aligned initialized
/// array of count CustomEdit records in one allocation, including operation-specific
/// name/value spans, readable and immutable for the full call and separate from mutable
/// session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_custom_apply(
    editor: &CreatedVault,
    id: *const u8,
    changes: *const crate::created_model::custom::CustomEdit,
    count: usize,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller supplies the UUID and aligned edit array including all nested name/value
    // spans; all remain immutable through the call.
    unsafe { crate::created_model::custom::apply(handle, id, changes, count) }
}

/// # Safety
/// A non-null editor points to a live aligned CreatedVault. A non-null ID spans 16 initialized
/// bytes; output is aligned exclusively writable FieldState storage separate from inputs and
/// session state. All spans remain valid until return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_entry_fields(
    editor: *const CreatedVault,
    id: *const u8,
    output: *mut crate::created_model::entry_fields::FieldState,
) -> i32 {
    // SAFETY: Caller guarantees a live aligned shared editor throughout; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The UUID and separate exclusive FieldState output meet the state ABI contract.
    unsafe { crate::created_model::entry_fields::state_abi(handle, id, output) }
}

/// # Safety
/// A non-null editor is a live aligned CreatedVault and non-null ID spans 16 initialized bytes.
/// Callback context is valid during the synchronous call; email bytes are borrowed only during
/// callback and provisional until success. No reentry or waiting on this session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_email_reveal(
    editor: *const CreatedVault,
    id: *const u8,
    revision: u64,
    context: *mut c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    // SAFETY: Caller guarantees a live aligned shared editor; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller supplies the UUID and live nonreentrant callback; the selected revision
    // is checked by reveal_abi.
    unsafe {
        crate::created_model::entry_fields::reveal_abi(handle, id, revision, context, receive)
    }
}

/// # Safety
/// A non-null editor is a live aligned CreatedVault; non-null ID spans 16 readable bytes. A
/// non-null edit is an aligned initialized FieldEdit, including any email span, immutable and
/// readable through return; neither input aliases mutable session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_entry_fields_apply(
    editor: *const CreatedVault,
    id: *const u8,
    edit: *const crate::created_model::entry_fields::FieldEdit,
) -> i32 {
    // SAFETY: Caller guarantees a live aligned shared editor; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The UUID and initialized aligned FieldEdit with its email span remain readable and
    // immutable until return.
    unsafe { crate::created_model::entry_fields::apply_abi(handle, id, edit) }
}

/// # Safety
/// A non-null editor is a live aligned CreatedVault. The ID spans 16 initialized bytes when
/// non-null; non-null output is exclusively writable aligned IconState storage separate from
/// inputs and session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_entry_icon(
    editor: *const CreatedVault,
    id: *const u8,
    output: *mut crate::created_model::icons::IconState,
) -> i32 {
    // SAFETY: The caller retains the aligned live shared editor; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The UUID and separate aligned exclusive IconState output meet state_abi
    // requirements.
    unsafe { crate::created_model::icons::state_abi(handle, id, output) }
}

/// # Safety
/// A non-null editor is a live aligned CreatedVault. Non-null ID spans 16 initialized bytes.
/// Non-null edit points to an aligned initialized IconState, immutable for the full call.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_entry_icon_apply(
    editor: *const CreatedVault,
    id: *const u8,
    edit: *const crate::created_model::icons::IconState,
) -> i32 {
    // SAFETY: The caller keeps the aligned editor live; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller provides the readable UUID and initialized immutable icon-edit record.
    unsafe { crate::created_model::icons::apply_abi(handle, id, edit) }
}

/// Visits existing icon IDs under the editing session's callback guard.
///
/// # Safety
/// A non-null editor must be a live, aligned CreatedVault kept open throughout the call.
/// The visitor must use a live context, borrow the UUID only for the synchronous callback,
/// and return normally without reentering this ABI or waiting on work that needs the session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_custom_icon_visit(
    editor: *const CreatedVault,
    context: *mut std::ffi::c_void,
    receive: Option<crate::created_model::icons::IconVisitor>,
) -> i32 {
    // SAFETY: The caller keeps the initialized editor alive; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    crate::created_model::icons::visit_abi(handle, context, receive)
}

/// # Safety
/// A non-null ID spans 16 initialized bytes; the editor and callback context are live.
/// Metadata spans are borrowed only during synchronous callback and provisional until success.
/// Callback must return normally without reentry or waiting on session-dependent work.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_attachment_visit(
    editor: &CreatedVault,
    id: *const u8,
    context: *mut c_void,
    receive: Option<crate::created_model::attachments::MetadataVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: Caller supplies the UUID and synchronous metadata visitor/context; bytes are
    // borrowed only inside each callback.
    unsafe { crate::created_model::attachments::visit(handle, id, context, receive) }
}

/// # Safety
/// A non-null ID spans 16 initialized bytes and non-null name spans name_len immutable bytes.
/// Editor and context remain live; attachment bytes are borrowed only during callback and
/// provisional until success. The callback cannot reenter or wait on the session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_attachment_read(
    editor: &CreatedVault,
    id: *const u8,
    name: *const u8,
    name_len: usize,
    context: *mut c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller supplies the UUID/name spans and synchronous nonreentrant visitor; bytes
    // are provisional until success.
    unsafe { crate::created_model::attachments::read(handle, id, name, name_len, context, receive) }
}

/// # Safety
/// A non-null ID spans 16 initialized bytes. Non-null changes is an aligned array of count
/// initialized AttachmentEdit records in one allocation, with operation-specific name/data
/// spans immutable and readable through return, separate from mutable session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_attachment_apply(
    editor: &CreatedVault,
    id: *const u8,
    changes: *const crate::created_model::attachments::AttachmentEdit,
    count: usize,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: Caller provides the UUID, initialized aligned edit array and nested name/data spans
    // through the complete call.
    unsafe { crate::created_model::attachments::apply(handle, id, changes, count) }
}

/// # Safety
/// Editor and context remain live until return. Node identifiers and names are borrowed only
/// during the synchronous callback; output is provisional until success. The callback returns
/// normally, without reentry or waiting on this session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_hierarchy_visit(
    editor: &CreatedVault,
    context: *mut c_void,
    receive: Option<crate::created_model::groups::NodeVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller keeps the synchronous callback context live; node metadata borrows
    // cannot escape.
    unsafe { crate::created_model::groups::visit(handle, context, receive) }
}

/// # Safety
/// Non-null changes points to an aligned, initialized array of count GroupEdit records in one
/// allocation. Name spans for operations that use them stay immutable and readable for their
/// specified lengths until return. No input aliases mutable session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_hierarchy_apply(
    editor: &CreatedVault,
    changes: *const crate::created_model::groups::GroupEdit,
    count: usize,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller provides the aligned edit array, including all used name spans that stay
    // readable through return.
    unsafe { crate::created_model::groups::apply(handle, changes, count) }
}

/// # Safety
/// The non-null ID spans 16 initialized bytes. Context remains valid for the synchronous
/// visitors; tag and source UUID bytes are borrowed only inside the callback. Callbacks
/// return normally without reentry or waiting on the session; results are provisional until
/// success.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_classification_visit(
    editor: &CreatedVault,
    kind: u32,
    id: *const u8,
    context: *mut c_void,
    tag: Option<crate::created_model::classification::TagVisitor>,
    expiry: Option<crate::created_model::classification::ExpiryVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller provides the UUID and live serial tag/expiry callback contexts; borrowed
    // data stays inside callbacks.
    unsafe { crate::created_model::classification::visit(handle, kind, id, context, tag, expiry) }
}

/// # Safety
/// The non-null ID spans 16 initialized bytes and a non-null edit is an aligned initialized
/// ClassificationEdit. When tag replacement is requested, its non-null tags points to an
/// aligned initialized tag_count array of TagText with valid immutable byte spans of each len
/// until return. All inputs are separate from mutable session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_classification_apply(
    editor: &CreatedVault,
    kind: u32,
    id: *const u8,
    edit: *const crate::created_model::classification::ClassificationEdit,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller provides the UUID and initialized classification edit with any nested
    // tag array and text spans.
    unsafe { crate::created_model::classification::apply(handle, kind, id, edit) }
}

/// # Safety
/// Non-null ID spans 16 initialized bytes. The callback context is valid until return and the
/// visitor returns normally without reentering or waiting on the session. Output is
/// provisional until success.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_history_visit(
    editor: &CreatedVault,
    id: *const u8,
    context: *mut c_void,
    visitor: Option<crate::created_model::history::HistoryVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller retains the UUID and live synchronous visitor context throughout the
    // operation.
    unsafe { crate::created_model::history::visit(handle, id, context, visitor) }
}

/// # Safety
/// Non-null ID spans 16 initialized bytes for the complete call, separate from mutable
/// session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_history_snapshot(
    editor: &CreatedVault,
    id: *const u8,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller supplies the readable 16-byte UUID; the helper checks the editing
    // session and history limits.
    unsafe { crate::created_model::history::snapshot(handle, id) }
}

/// # Safety
/// Non-null ID spans 16 initialized bytes. Context remains live for both callbacks;
/// HistoryUsage is borrowed only during the synchronous usage callback. Both callbacks return
/// normally without reentry or waiting on the session. Output is provisional until success.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_history_inventory(
    editor: &CreatedVault,
    id: *const u8,
    context: *mut c_void,
    usage: Option<crate::created_model::history::UsageVisitor>,
    visitor: Option<crate::created_model::history::HistoryVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller retains the UUID and live contexts; usage records are borrowed only
    // during callbacks.
    unsafe { crate::created_model::history::inventory(handle, id, context, usage, visitor) }
}

/// # Safety
/// Non-null selection points to an aligned initialized HistorySelection with all embedded
/// fields readable and immutable throughout the full call, separate from mutable vault
/// storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_history_restore_selected(
    editor: &CreatedVault,
    selection: *const crate::created_model::history::HistorySelection,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller retains an aligned initialized immutable selection record; helper
    // revalidates exact session/revision.
    unsafe { crate::created_model::history::restore(handle, selection) }
}

/// # Safety
/// Non-null selection points to an aligned initialized HistorySelection with all embedded
/// fields readable and immutable throughout the full call, separate from mutable vault
/// storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_history_remove_selected(
    editor: &CreatedVault,
    selection: *const crate::created_model::history::HistorySelection,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller retains the initialized immutable selection; helper checks scope and
    // revision before removal.
    unsafe { crate::created_model::history::remove(handle, selection) }
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_recycle_visit(
    editor: &CreatedVault,
    context: *mut c_void,
    visitor: Option<crate::created_model::recycle::RecycleVisitor>,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    crate::created_model::recycle::visit(handle, context, visitor)
}

/// # Safety
/// The editor is valid throughout the call and non-null ID points to 16 initialized immutable
/// bytes, disjoint from session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_recycle_restore(
    editor: &CreatedVault,
    expected_session: u64,
    expected_revision: u64,
    id: *const u8,
) -> i32 {
    let Access::Editing(handle) = editor.access else {
        return 1;
    };
    // SAFETY: The caller supplies the UUID span; helper validates expected session and revision
    // before relocation.
    unsafe {
        crate::created_model::recycle::restore(handle, expected_session, expected_revision, id)
    }
}

/// # Safety
/// The editor is live. Non-null id points to 16 initialized immutable UUID bytes until return,
/// distinct from mutable session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_delete(
    editor: &CreatedVault,
    id: *const u8,
) -> i32 {
    if id.is_null() {
        return 1;
    }
    // SAFETY: Null was rejected above; the caller supplies 16 initialized bytes (alignment one).
    let uuid = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
    editor.delete(EntryId::from_uuid(uuid))
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_save(editor: &mut CreatedVault) -> i32 {
    if VISITING.get() {
        return 1;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        i32::from(editor.save().is_err())
    }))
    .unwrap_or(1)
}

/// # Safety
/// The editor is live and exclusively borrowed throughout. Non-null password points to size
/// initialized immutable bytes through the call, disjoint from mutable editor/session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_reopen_read_only(
    editor: &mut CreatedVault,
    password: *const u8,
    size: usize,
) -> u64 {
    if VISITING.get() {
        return 0;
    }
    editor.lock();
    // SAFETY: Caller keeps the immutable password span readable through the synchronous reopen;
    // input validates null, bounds and UTF-8.
    let Some(password) = (unsafe { input(password, size) }) else {
        return 0;
    };
    editor.reopen_read_only(password)
}

/// # Safety
/// The editor is live and exclusively borrowed throughout. Non-null password spans size
/// initialized immutable bytes for the synchronous call, disjoint from mutable editor/session
/// storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_resume_editing(
    editor: &mut CreatedVault,
    password: *const u8,
    size: usize,
) -> u64 {
    if VISITING.get() {
        return 0;
    }
    editor.lock();
    // SAFETY: Caller retains the immutable password span through resume; input refuses invalid
    // length, null and invalid UTF-8.
    let Some(password) = (unsafe { input(password, size) }) else {
        return 0;
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        editor.resume_editing(password)
    }))
    .unwrap_or(0)
}

#[cfg(target_os = "macos")]
/// # Safety
/// Non-null code and password address code_size and password_size initialized immutable bytes
/// for the full synchronous call. A returned non-null editor is owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_vault_open_owned(
    code: *const u8,
    code_size: usize,
    password: *const u8,
    password_size: usize,
) -> *mut CreatedVault {
    if VISITING.get() || code_size != 36 {
        return ptr::null_mut();
    }
    std::panic::catch_unwind(|| {
        // SAFETY: The code length is checked above; caller guarantees the immutable span and
        // input checks null/UTF-8.
        let code = unsafe { input(code, code_size) }?;
        // SAFETY: Caller retains the password span; input checks null, size and UTF-8.
        let password = unsafe { input(password, password_size) }?;
        let id = Uuid::parse_str(code).ok()?;
        if id.to_string() != code {
            return None;
        }
        CreatedVault::open_owned(id, password)
            .ok()
            .map(|editor| Box::into_raw(Box::new(editor)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn commonsafe_created_vault_code(
    editor: &CreatedVault,
    context: *mut c_void,
    visit: Option<BytesVisitor>,
) {
    if VISITING.get() || editor.latest.is_none() {
        return;
    }
    if let Some(visit) = visit {
        let code = editor.workspace.id().to_string();
        VISITING.set(true);
        let _scope = crate::VisitScope;
        visit(context, code.as_ptr(), code.len());
    }
}

#[cfg(target_os = "macos")]
#[no_mangle]
pub extern "C" fn commonsafe_created_vault_path(
    editor: &CreatedVault,
    context: *mut c_void,
    visit: Option<BytesVisitor>,
) {
    if VISITING.get() {
        return;
    }
    if let (Some(saved), Some(visit)) = (&editor.latest, visit) {
        let path = editor
            .workspace
            .path()
            .join(OsStr::from_bytes(saved.name.to_bytes()));
        let bytes = path.as_os_str().as_encoded_bytes();
        VISITING.set(true);
        let _scope = crate::VisitScope;
        visit(context, bytes.as_ptr(), bytes.len());
    }
}

// Only the synthetic editor links these library entry points.
pub struct LibraryHandle(Arc<CreatedLibrary>);
type LibraryVisitor = extern "C" fn(*mut c_void, *const u8, *const u8, usize);

fn new_library(
    library: impl FnOnce() -> io::Result<CreatedLibrary> + std::panic::UnwindSafe,
) -> *mut LibraryHandle {
    if VISITING.get() {
        return ptr::null_mut();
    }
    std::panic::catch_unwind(|| {
        library()
            .ok()
            .map(|library| Box::into_raw(Box::new(LibraryHandle(Arc::new(library)))))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

#[cfg(target_os = "macos")]
#[no_mangle]
pub extern "C" fn commonsafe_created_library_open() -> *mut LibraryHandle {
    new_library(CreatedLibrary::application_support)
}

/// The app passes the system-resolved sandbox Application Support path.
#[cfg(target_os = "ios")]
/// # Safety
/// Non-null path spans length initialized immutable UTF-8 bytes for the synchronous call. The
/// caller supplies the app sandbox Application Support path. Returned non-null library is
/// owned by caller.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_library_open_mobile(
    path: *const u8,
    length: usize,
) -> *mut LibraryHandle {
    // SAFETY: Caller supplies the readable immutable path span through synchronous open; input
    // checks null, bounds and UTF-8.
    let Some(path) = (unsafe { input(path, length) }) else {
        return ptr::null_mut();
    };
    new_library(|| CreatedLibrary::mobile_application_support(std::path::Path::new(path)))
}

#[cfg(target_os = "macos")]
#[no_mangle]
pub extern "C" fn commonsafe_created_library_new_test() -> *mut LibraryHandle {
    new_library(CreatedLibrary::new_test)
}

#[cfg(target_os = "macos")]
/// # Safety
/// A non-null id points to 16 initialized readable UUID bytes through the call. Returned non-
/// null library is owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_library_open_test(id: *const u8) -> *mut LibraryHandle {
    if id.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Null was checked; caller supplies 16 initialized readable bytes with alignment one.
    let id = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
    new_library(|| CreatedLibrary::open_test(id))
}

/// # Safety
/// A non-null library is the sole owned LibraryHandle from a library open/new function. All
/// borrows and operations must have ended. Never reuse or free its pointer again after close.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_library_close(library: *mut LibraryHandle) {
    if !library.is_null() && !VISITING.get() {
        // SAFETY: Caller transfers sole ownership of the live Rust allocation; null and reentry
        // were rejected.
        drop(unsafe { Box::from_raw(library) });
    }
}

#[cfg(target_os = "macos")]
#[no_mangle]
pub extern "C" fn commonsafe_created_library_test_id(
    library: &LibraryHandle,
    context: *mut c_void,
    visit: Option<BytesVisitor>,
) {
    if VISITING.get() {
        return;
    }
    if let (Some(id), Some(visit)) = (library.0.test_id(), visit) {
        let text = id.to_string();
        VISITING.set(true);
        let _scope = crate::VisitScope;
        visit(context, text.as_ptr(), text.len());
    }
}

#[no_mangle]
pub extern "C" fn commonsafe_created_library_list(
    library: &LibraryHandle,
    context: *mut c_void,
    visit: Option<LibraryVisitor>,
) -> i32 {
    if VISITING.get() {
        return 1;
    }
    let Some(visit) = visit else { return 1 };
    let Ok(rows) = library.0.rows() else { return 1 };
    VISITING.set(true);
    let _scope = crate::VisitScope;
    for (id, label) in rows {
        visit(context, id.as_bytes().as_ptr(), label.as_ptr(), label.len());
    }
    0
}

/// # Safety
/// The library is live and immutably borrowed. Non-null label and password span label_size and
/// size initialized immutable bytes through the full synchronous call. Returned non-null
/// editor is owned by caller.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_library_new_vault(
    library: &LibraryHandle,
    label: *const u8,
    label_size: usize,
    password: *const u8,
    size: usize,
) -> *mut CreatedVault {
    if VISITING.get() || label_size > 64 {
        return ptr::null_mut();
    }
    std::panic::catch_unwind(|| {
        // SAFETY: The label limit was checked above; caller retains the readable label span
        // through initialization.
        let label = unsafe { input(label, label_size) }?;
        // SAFETY: Caller retains the password span until vault creation returns; input checks
        // null, size and UTF-8.
        let password = unsafe { input(password, size) }?;
        if !valid_label(label) {
            return None;
        }
        CreatedVault::new_with(
            || CreatedStore::initialize_in_library(library.0.clone(), label),
            password,
        )
        .ok()
        .map(|editor| Box::into_raw(Box::new(editor)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// The library is live through the call. Non-null ID points to 16 initialized UUID bytes; non-
/// null password spans size initialized immutable bytes until return. Returned non-null editor
/// is caller owned.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_created_library_open_vault(
    library: &LibraryHandle,
    id: *const u8,
    password: *const u8,
    size: usize,
) -> *mut CreatedVault {
    if VISITING.get() || id.is_null() {
        return ptr::null_mut();
    }
    std::panic::catch_unwind(|| {
        // SAFETY: Null ID was rejected and caller supplies 16 initialized bytes (alignment one).
        let id = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
        // SAFETY: The caller supplies the live password span through open_store; input validates
        // null, length and UTF-8.
        let password = unsafe { input(password, size) }?;
        let store = CreatedStore::in_library(library.0.clone(), id).ok()?;
        store.label().ok()?;
        CreatedVault::open_store(store, password)
            .ok()
            .map(|editor| Box::into_raw(Box::new(editor)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::{with_session, Vault};
    use keepass::{config::KdfConfig, db::fields};
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

    struct PrivateTestVault {
        editor: CreatedVault,
        path: PathBuf,
    }

    impl PrivateTestVault {
        fn new(password: &str) -> io::Result<Self> {
            let editor = CreatedVault::new(password)?;
            let path = editor.workspace.path().to_owned();
            Ok(Self { editor, path })
        }
    }

    impl Drop for PrivateTestVault {
        fn drop(&mut self) {
            crate::report_fixture_cleanup(fs::remove_dir_all(&self.path), module_path!());
        }
    }

    #[test]
    fn new_kdbx_uses_caller_password_and_preserves_saves_across_edits() -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        let password = format!("synthetic-{}", uuid::Uuid::new_v4());
        let mut test = PrivateTestVault::new(&password)?;
        let editor = &mut test.editor;
        assert!(!test.path.join("vault.kdbx").exists());
        assert_eq!(editor.add(" "), 1);
        editor.save()?;
        let blank = editor
            .latest
            .as_ref()
            .fixture("Read fixture save generation")?;
        assert!(Vault::open(&blank.snapshot.bytes, &password)
            .fixture("Reopen blank fixture")?
            .entries()
            .next()
            .is_none());
        assert!(Vault::open(&blank.snapshot.bytes, "incorrect").is_err());
        let previous = test
            .path
            .join(blank.name.to_str().fixture("Decode blank fixture name")?);
        let blank_bytes = blank.snapshot.bytes.clone();

        assert_eq!(editor.add("Synthetic entry"), 0);
        assert_eq!(
            with_session(editor.session(), |vault| {
                let id = vault.entries().next()?.0;
                vault.change_password(id, "synthetic-protected-value").ok()
            }),
            0
        );
        editor.save()?;
        let saved = editor
            .latest
            .as_ref()
            .fixture("Read fixture save generation")?;
        let latest = test
            .path
            .join(saved.name.to_str().fixture("Decode saved fixture name")?);
        assert_ne!(previous, latest);
        assert_eq!(fs::read(previous)?, blank_bytes);
        assert_eq!(fs::metadata(latest)?.permissions().mode() & 0o777, 0o600);

        let mut reopened =
            Vault::open(&saved.snapshot.bytes, &password).fixture("Reopen saved fixture")?;
        let (entry, title) = reopened
            .entries()
            .next()
            .fixture("Find saved fixture entry")?;
        assert_eq!(title, "Synthetic entry");
        assert!(matches!(
            reopened.db.config.kdf_config,
            KdfConfig::Argon2id {
                iterations: 3,
                memory: 67_108_864,
                parallelism: 2,
                ..
            }
        ));
        let reopened_entry = reopened
            .db
            .entry(entry)
            .fixture("Read saved fixture entry")?;
        assert_eq!(
            reopened_entry.get_password(),
            Some("synthetic-protected-value")
        );
        assert!(reopened_entry
            .fields
            .get(fields::PASSWORD)
            .fixture("Read fixture field")?
            .is_protected());
        assert_eq!(
            reopened.change_password(entry, "denied"),
            Err(Error::ReadOnly)
        );
        assert!(matches!(
            reopened.serialize(&password),
            Err(Error::ReadOnly)
        ));
        Ok(())
    }

    #[test]
    fn deleting_an_app_owned_entry_preserves_it_in_the_recycle_bin() -> io::Result<()> {
        let test = PrivateTestVault::new("Synthetic recycle baseline")?;
        let editor = &test.editor;
        assert_eq!(editor.add("Synthetic selected"), 0);
        let id = with_session_result(editor.session(), |vault| Some(vault.entries().next()?.0))
            .ok_or_else(|| io::Error::other("Find entry selected for recycling"))?;
        assert_eq!(editor.delete(id), 0);
        with_session_result(editor.session(), |vault| {
            assert!(vault.entries().next().is_none());
            let entry = vault.db.entry(id)?;
            assert_eq!(entry.parent_id(), vault.db.recycle_bin()?.id());
            assert_eq!(entry.previous_parent_id(), Some(vault.db.root().id()));
            assert!(!vault.db.deleted_objects.contains_key(&id.uuid()));
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify recycled entry metadata"))?;
        Ok(())
    }

    #[test]
    fn app_owned_recycling_and_restore_reopen_with_rich_data_and_old_ciphertext() -> io::Result<()>
    {
        use keepass::db::Value;

        type RecycleRow = (u64, [u8; 16], Option<[u8; 16]>, String);
        extern "C" fn collect(
            context: *mut c_void,
            revision: u64,
            id: *const u8,
            previous: *const u8,
            title: *const u8,
            len: usize,
        ) {
            // SAFETY: The test inventory passes a live exclusive Vec<RecycleRow> context;
            // synchronous callback never retains it.
            let rows = unsafe { &mut *context.cast::<Vec<RecycleRow>>() };
            // SAFETY: The recycle visitor supplies one initialized 16-byte entry UUID during the
            // callback.
            let id = unsafe { id.cast::<[u8; 16]>().read() };
            // SAFETY: The optional previous-group UUID is either null or a live 16-byte span;
            // as_ref rejects null and copied prevents an escaping borrow.
            let previous = unsafe { previous.cast::<[u8; 16]>().as_ref().copied() };
            // SAFETY: The live title span is readable for exactly len during this callback,
            // including a valid pointer for empty titles.
            let title = unsafe { std::slice::from_raw_parts(title, len) };
            rows.push((
                revision,
                id,
                previous,
                String::from_utf8_lossy(title).into_owned(),
            ));
        }
        extern "C" fn ignore_bytes(_: *mut c_void, _: *const u8, _: usize) {}

        let key = "Synthetic recycle disk workflow";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        let (id, parent) = with_session_result(editor.session(), |vault| {
            let mut root = vault.db.root_mut();
            root.add_entry()
                .set_unprotected(fields::TITLE, "Unrelated synthetic entry");
            let mut folder = root.add_group();
            folder.name = "Original synthetic group".into();
            let parent = folder.id();
            let mut entry = folder.add_entry();
            entry.set_unprotected(fields::TITLE, "Fixture to recycle");
            entry.set_protected(fields::PASSWORD, "Synthetic password");
            entry.set_protected("Custom", "Synthetic protected field");
            entry.tags.push("synthetic-tag".into());
            entry.add_attachment("Before version name", Value::protected(vec![0, 17, 255]));
            entry.set_icon_custom_new(vec![1, 7, 19]);
            entry.snapshot_history()?;
            entry
                .rename_attachment("Before version name", "Live name")
                .then_some(())?;
            Some((entry.id(), parent))
        })
        .ok_or_else(|| io::Error::other("Build recycle history fixture"))?;
        let bytes = id.uuid().into_bytes();
        // SAFETY: The fixture editor is live and bytes is an initialized 16-byte UUID array
        // throughout the call.
        let apply = |editor: &CreatedVault| unsafe {
            commonsafe_created_vault_delete(editor, bytes.as_ptr())
        };
        let inventory = |editor: &CreatedVault| {
            let mut rows = Vec::<RecycleRow>::new();
            let result = commonsafe_created_vault_recycle_visit(
                editor,
                (&mut rows as *mut Vec<RecycleRow>).cast(),
                Some(collect),
            );
            (result, rows)
        };
        // SAFETY: The editor and initialized UUID array remain live; only session and revision
        // values vary to test refusal.
        let restore = |editor: &CreatedVault, session, revision| unsafe {
            commonsafe_created_vault_recycle_restore(editor, session, revision, bytes.as_ptr())
        };

        editor.save()?;
        let original = editor.workspace.load()?;
        let original_path = test.path.join(original.name.to_str().map_err(|error| {
            io::Error::other(format!("Decode original generation name: {error:?}"))
        })?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;
        assert_eq!(inventory(editor), (0, vec![]));
        assert_eq!(apply(editor), 0);
        assert_eq!(apply(editor), 1);
        let session = editor.session();
        assert_eq!(
            inventory(editor),
            (
                0,
                vec![(
                    1,
                    bytes,
                    Some(parent.uuid().into_bytes()),
                    "Fixture to recycle".into()
                )]
            )
        );
        assert_eq!(
            // SAFETY: The ID array is initialized; the callback ignores its null context and no
            // borrowed output escapes.
            unsafe {
                crate::commonsafe_reveal(
                    session,
                    bytes.as_ptr(),
                    ptr::null_mut(),
                    Some(ignore_bytes),
                )
            },
            1
        );
        with_session_result(session, |vault| {
            let mut seen = Vec::new();
            vault.visit_titles("", || false, |id, _, _| seen.push(id))?;
            assert_eq!(seen.len(), 1);
            vault.visit_titles("Fixture to recycle", || false, |id, _, _| seen.push(id))?;
            assert_eq!(seen.len(), 1);
            assert!(vault.live_entry(id).is_none());
            let bin = vault.db.recycle_bin()?;
            assert_eq!(bin.parent_id(), Some(vault.db.root().id()));
            assert_eq!(bin.enable_searching, Some(false));
            assert_eq!(bin.enable_autotype, Some(false));
            assert!(!vault.db.deleted_objects.contains_key(&id.uuid()));
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify recycled fixture metadata before save"))?;
        assert_eq!(apply(&stale), 0);
        editor.save()?;
        let recycled = editor.workspace.load()?;
        let recycled_path = test.path.join(recycled.name.to_str().map_err(|error| {
            io::Error::other(format!("Decode recycled generation name: {error:?}"))
        })?);
        assert!(stale.save().is_err());
        assert_eq!(fs::read(&original_path)?, original.snapshot.bytes);

        editor.lock();
        assert_eq!(restore(editor, session, 1), 1);
        assert_eq!(inventory(editor), (1, vec![]));
        let viewer = editor.reopen_read_only(key);
        assert_ne!(viewer, 0);
        assert_eq!(restore(editor, viewer, 0), 1);
        assert_eq!(inventory(editor), (1, vec![]));
        with_session_result(viewer, |vault| {
            assert!(vault.live_entry(id).is_none());
            assert_eq!(vault.entries().count(), 1);
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify recycled fixture metadata after save"))?;

        let mut reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        let active = reopened.session();
        let rows = inventory(&reopened).1;
        assert_eq!(rows.len(), 1);
        let revision = rows
            .first()
            .ok_or_else(|| io::Error::other("Missing recycle inventory row"))?
            .0;
        assert_eq!(restore(&reopened, session, revision), 1);
        assert_eq!(restore(&reopened, active, revision), 0);
        assert_eq!(apply(&reopened), 0);
        assert_eq!(restore(&reopened, active, revision), 1);
        let current_inventory = inventory(&reopened).1;
        let current_revision = current_inventory
            .first()
            .ok_or_else(|| io::Error::other("Missing refreshed recycle inventory row"))?
            .0;
        assert_eq!(restore(&reopened, active, current_revision), 0);
        assert_eq!(inventory(&reopened), (0, vec![]));
        reopened.save()?;
        assert_eq!(fs::read(original_path)?, original.snapshot.bytes);
        assert_eq!(fs::read(recycled_path)?, recycled.snapshot.bytes);

        let after = CreatedVault::open_owned(editor.workspace.id(), key)?;
        let prior = Vault::open(&original.snapshot.bytes, key).map_err(|error| {
            io::Error::other(format!("Open original recycle fixture: {error:?}"))
        })?;
        let prior_bin = Vault::open(&recycled.snapshot.bytes, key).map_err(|error| {
            io::Error::other(format!("Open recycled fixture generation: {error:?}"))
        })?;
        with_session_result(after.session(), |vault| {
            let live = vault.live_entry(id)?;
            let before = prior.db.entry(id)?;
            assert_eq!(live.parent_id(), parent);
            let bin_id = prior_bin.db.recycle_bin()?.id();
            assert_eq!(vault.db.recycle_bin()?.id(), bin_id);
            assert_eq!(live.previous_parent_id(), Some(bin_id));
            assert_eq!(&*live.historical(0)?, &*before.historical(0)?);
            assert_eq!(live.fields, before.fields);
            assert_eq!(live.tags, before.tags);
            assert_eq!(live.times.last_modification, before.times.last_modification);
            let binary = live.attachment_by_name("Live name")?;
            assert_eq!(binary.data.get().as_slice(), &[0, 17, 255]);
            assert!(binary.data.is_protected());
            assert_eq!(
                live.historical(0)?
                    .attachment_by_name("Before version name")?
                    .id(),
                binary.id()
            );
            assert_eq!(binary.entries(true).count(), 2);
            assert_eq!(live.custom_icon()?.entries(true).count(), 2);
            assert!(!vault.db.deleted_objects.contains_key(&id.uuid()));
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify restored fixture contents"))?;
        Ok(())
    }

    #[test]
    fn app_owned_attachment_abi_saves_reopens_and_refuses_stale_publication() -> io::Result<()> {
        use crate::created_model::attachments::AttachmentEdit;
        let key = "Synthetic application attachment";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic entry"), 0);
        let id = with_session_result(editor.session(), |vault| {
            let id = vault.db.iter_all_entries().next()?.id();
            let mut entry = vault.db.entry_mut(id)?;
            entry.set_protected("Private", "Synthetic attachment metadata");
            entry.add_attachment(
                "Temporary binary",
                keepass::db::Value::unprotected(vec![11]),
            );
            entry.add_attachment(
                "Original alias",
                keepass::db::Value::protected(vec![0, 3, 255]),
            );
            entry.remove_attachment_by_name("Temporary binary");
            entry.snapshot_history()?;
            entry
                .rename_attachment("Original alias", "Current alias")
                .then_some(())?;
            Some(id.uuid().into_bytes())
        })
        .ok_or_else(|| io::Error::other("Seed attachment generations"))?;
        editor.save()?;
        let prior = editor.workspace.load()?;
        let prior_path = test.path.join(prior.name.to_str().map_err(|error| {
            io::Error::other(format!(
                "Decode attachment fixture generation name: {error:?}"
            ))
        })?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;

        let name = "Synthetic 東京.bin";
        let data = [0u8, 127, 255, 9];
        let edit = AttachmentEdit {
            operation: 1,
            protected_value: 1,
            name: name.as_ptr(),
            name_len: name.len(),
            argument: data.as_ptr(),
            argument_len: data.len(),
        };
        let alias = AttachmentEdit {
            operation: 4,
            protected_value: 0,
            name: b"Current alias".as_ptr(),
            name_len: b"Current alias".len(),
            argument: ptr::null(),
            argument_len: 0,
        };
        let edits = [alias, edit];
        // SAFETY: The editor, UUID, initialized edit array and local/literal name and data spans
        // remain live and immutable through each synchronous call.
        let apply = |editor: &CreatedVault| unsafe {
            commonsafe_created_vault_attachment_apply(
                editor,
                id.as_ptr(),
                edits.as_ptr(),
                edits.len(),
            )
        };
        assert_eq!(apply(editor), 0);
        let other_bytes = [11u8, 7];
        let stale_edit = AttachmentEdit {
            argument: other_bytes.as_ptr(),
            argument_len: other_bytes.len(),
            ..edits[1]
        };
        assert_eq!(
            // SAFETY: stale and the initialized UUID/edit record are live, with the operation-
            // specific name/data spans retained through return.
            unsafe {
                commonsafe_created_vault_attachment_apply(&stale, id.as_ptr(), &stale_edit, 1)
            },
            0
        );
        editor.save()?;
        let saved = editor.workspace.load()?;
        assert!(stale.save().is_err());
        assert_eq!(editor.workspace.load()?, saved);
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);

        extern "C" fn collect(context: *mut c_void, bytes: *const u8, len: usize) {
            // SAFETY: The read helper passes its live exclusive Option<Vec<u8>> as context;
            // synchronous collect does not retain it.
            let result = unsafe { &mut *context.cast::<Option<Vec<u8>>>() };
            // SAFETY: The visitor supplies a live initialized attachment span of len bytes,
            // copied before callback returns.
            *result = Some(unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec());
        }
        // SAFETY: The editor, UUID and name are live immutable borrows and output is an exclusive
        // live Option context for the synchronous visitor.
        let read = |editor: &CreatedVault, output: &mut Option<Vec<u8>>| unsafe {
            commonsafe_created_vault_attachment_read(
                editor,
                id.as_ptr(),
                name.as_ptr(),
                name.len(),
                (output as *mut Option<Vec<u8>>).cast(),
                Some(collect),
            )
        };
        let mut received = None;
        editor.lock();
        assert_eq!(read(editor, &mut received), 1);
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(read(editor, &mut received), 1);
        assert_eq!(apply(editor), 1);
        assert!(received.is_none());

        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        assert_eq!(read(&reopened, &mut received), 0);
        assert_eq!(received, Some(data.to_vec()));
        let prior_vault = Vault::open(&prior.snapshot.bytes, key).map_err(|error| {
            io::Error::other(format!("Open prior attachment fixture: {error:?}"))
        })?;
        let entry_id = EntryId::from_uuid(uuid::Uuid::from_bytes(id));
        with_session_result(reopened.session(), |vault| {
            let original = prior_vault.db.entry(entry_id)?;
            let live = vault.db.entry(entry_id)?;
            let recovery = live.historical(0)?;
            let old = live.historical(1)?;
            let original_history = original.historical(0)?;
            assert_eq!(recovery.fields, original.fields);
            assert_eq!(recovery.times, original.times);
            assert_eq!(recovery.parent_id(), original.parent_id());
            assert_eq!(old.fields, original_history.fields);
            assert_eq!(old.times, original_history.times);
            assert!(live.historical(2).is_none());
            assert!(live.attachment_by_name("Current alias").is_none());
            assert!(live.fields.get("Private")?.is_protected());
            let shared = recovery.attachment_by_name("Current alias")?;
            let prior_binary = original.attachment_by_name("Current alias")?;
            assert_ne!(shared.id(), prior_binary.id());
            assert_eq!(shared.data, prior_binary.data);
            assert_eq!(shared.data.get().as_slice(), &[0, 3, 255]);
            assert!(shared.data.is_protected());
            assert_eq!(shared.entries(true).count(), 2);
            assert_eq!(
                live.historical(1)?
                    .attachment_by_name("Original alias")?
                    .id(),
                shared.id()
            );
            Some(())
        })
        .ok_or_else(|| io::Error::other("Check persisted attachment fixture"))?;
        assert_eq!(fs::read(prior_path)?, prior.snapshot.bytes);
        Ok(())
    }

    #[test]
    fn app_owned_credential_edit_captures_rich_history_and_preserves_acknowledged_ciphertext(
    ) -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        use crate::commonsafe_edit_entry;
        use keepass::db::{Times, Value};

        let key = "Synthetic auto history workspace";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        let id = with_session_result(editor.session(), |vault| {
            let mut root = vault.db.root_mut();
            let mut group = root.add_group();
            group.name = "Synthetic hierarchy".into();
            let mut entry = group.add_entry();
            entry.set_unprotected(fields::TITLE, "Synthetic old title");
            entry.set_protected(fields::PASSWORD, "Synthetic old password");
            entry.set_protected(fields::NOTES, "Line one\nLine two");
            entry.set_protected("Private field", "synthetic private value");
            entry.set_protected(
                fields::OTP,
                "otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP",
            );
            entry.times.last_modification = Some(Times::epoch());
            entry.times.expiry = Times::epoch();
            entry.times.expires = Some(false);
            entry.tags.push("synthetic-tag".into());
            entry.add_attachment("older name", Value::protected(vec![0, 17, 255]));
            entry.set_icon_custom_new(vec![1, 17, 42]);
            entry.snapshot_history()?;
            entry
                .rename_attachment("older name", "newer name")
                .then_some(())?;
            Some(entry.id())
        })
        .fixture("Complete synthetic fixture operation")?;
        editor.save()?;
        let prior = editor
            .workspace
            .load()
            .fixture("Read saved fixture generation")?;
        let prior_path = test.path.join(
            prior
                .name
                .to_str()
                .fixture("Decode prior fixture generation name")?,
        );
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;

        // SAFETY: The temporary entry UUID has 16 initialized bytes through the call and the
        // value string is a live immutable slice.
        let edit = |handle, field, value: &str| unsafe {
            commonsafe_edit_entry(
                handle,
                id.uuid().as_bytes().as_ptr(),
                field,
                value.as_ptr(),
                value.len(),
            )
        };
        assert_eq!(edit(editor.session(), 4, "Synthetic old password"), 0);
        assert_eq!(edit(editor.session(), 4, "bad\rline"), 1);
        assert_eq!(edit(editor.session(), 4, "Synthetic new password"), 0);
        assert_eq!(edit(stale.session(), 4, "Synthetic stale password"), 0);
        editor.save()?;
        let saved = editor
            .workspace
            .load()
            .fixture("Read saved fixture generation")?;
        assert!(stale.save().is_err());
        assert_eq!(
            editor
                .workspace
                .load()
                .fixture("Read saved fixture generation")?,
            saved
        );
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        let previous =
            Vault::open(&prior.snapshot.bytes, key).fixture("Open original history fixture")?;

        let handle = editor.session();
        editor.lock();
        assert_eq!(edit(handle, 4, "Synthetic locked password"), 1);
        let viewer = editor.reopen_read_only(key);
        assert_ne!(viewer, 0);
        assert_eq!(edit(viewer, 4, "Synthetic read-only password"), 1);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        with_session_result(reopened.session(), |vault| {
            let before = previous.db.entry(id)?;
            let after = vault.db.entry(id)?;
            let recent = after.historical(0)?;
            let earlier = after.historical(1)?;
            let previous_history = before.historical(0)?;
            let mut expected_snapshot = (*before).clone();
            expected_snapshot.history = None;
            assert_eq!(&*recent, &expected_snapshot);
            assert_eq!(&*earlier, &*previous_history);
            assert!(after.historical(2).is_none());

            let mut expected_live = expected_snapshot;
            expected_live.set_protected(fields::PASSWORD, "Synthetic new password");
            let mut actual_live = (*after).clone();
            actual_live.history = None;
            assert_eq!(actual_live, expected_live);
            let binary = recent.attachment_by_name("newer name")?;
            assert!(binary.data.is_protected());
            assert_eq!(binary.data.get().as_slice(), &[0, 17, 255]);
            assert_eq!(earlier.attachment_by_name("older name")?.id(), binary.id());
            assert_eq!(binary.entries(true).count(), 3);
            assert_eq!(recent.custom_icon()?.entries(true).count(), 3);
            Some(())
        })
        .fixture("Complete synthetic fixture operation")?;
        Ok(())
    }

    #[test]
    fn app_owned_history_restore_keeps_live_location_and_retains_recovery_on_disk() -> io::Result<()>
    {
        use keepass::db::{Times, Value};

        let key = "Synthetic history restore workspace";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        let (id, original_parent, live_parent) = with_session_result(editor.session(), |vault| {
            let mut root = vault.db.root_mut();
            let live_parent = root.id();
            let mut group = root.add_group();
            let original_parent = group.id();
            let mut entry = group.add_entry();
            entry.set_unprotected(fields::TITLE, "Synthetic oldest");
            entry.set_protected(fields::PASSWORD, "Synthetic old password");
            entry.set_protected(fields::NOTES, "Synthetic older notes");
            entry.set_protected("Private", "Synthetic custom value");
            entry.set_protected(
                fields::OTP,
                "otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP",
            );
            entry.tags = vec!["synthetic older".into()];
            entry.times.expiry = Times::epoch();
            entry.times.expires = Some(true);
            entry.times.last_modification = None;
            entry.add_attachment("original name", Value::protected(vec![0, 7, 255]));
            entry.set_icon_custom_new(vec![1, 7, 11]);
            entry.snapshot_history()?;

            entry
                .rename_attachment("original name", "middle name")
                .then_some(())?;
            entry.set_unprotected(fields::TITLE, "Synthetic middle");
            entry.snapshot_history()?;

            entry.set_unprotected(fields::TITLE, "Synthetic current");
            entry.set_protected(fields::PASSWORD, "Synthetic latest password");
            entry.set_protected(fields::NOTES, "Synthetic later notes");
            entry.tags = vec!["synthetic current".into()];
            entry.times.set_expiry_unix_seconds(-1)?;
            entry.times.expires = Some(false);
            entry.times.last_modification = Some(Times::epoch());
            entry.times.usage_count = Some(7);
            entry.remove_attachment_by_name("middle name");
            entry.add_attachment("latest name", Value::unprotected(vec![3, 13, 21]));
            entry.set_icon_custom_new(vec![2, 7, 19]);
            entry.move_to(live_parent).ok()?;
            Some((entry.id(), original_parent, live_parent))
        })
        .ok_or_else(|| io::Error::other("Build history restore fixture"))?;
        editor.save()?;
        let prior = editor.workspace.load()?;
        let prior_path = test
            .path
            .join(prior.name.to_str().map_err(io::Error::other)?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;
        use crate::created_model::history::HistorySelection;
        // SAFETY: The inline HistorySelection is aligned initialized immutable storage through
        // this synchronous restore; the editor is live.
        let restore = |editor: &CreatedVault, session, revision, position, count| unsafe {
            commonsafe_created_vault_history_restore_selected(
                editor,
                &HistorySelection {
                    entry_id: id.uuid().into_bytes(),
                    session,
                    revision,
                    position,
                    count,
                },
            )
        };
        let session = editor.session();
        assert_eq!(restore(editor, session, 0, 1, 2), 0);
        assert_eq!(restore(editor, session, 0, 1, 2), 1);
        assert_eq!(restore(editor, session, 1, 2, 3), 2);
        assert_eq!(restore(&stale, stale.session(), 0, 0, 2), 0);
        editor.save()?;
        let saved = editor.workspace.load()?;
        assert!(stale.save().is_err());
        assert_eq!(editor.workspace.load()?, saved);
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        let previous = Vault::open(&prior.snapshot.bytes, key)
            .map_err(|error| io::Error::other(format!("Open prior history fixture: {error:?}")))?;

        editor.lock();
        assert_eq!(restore(editor, session, 1, 0, 3), 1);
        let viewer = editor.reopen_read_only(key);
        assert_ne!(viewer, 0);
        assert_eq!(restore(editor, viewer, 0, 0, 3), 1);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        assert_eq!(restore(&reopened, session, 0, 0, 3), 1);
        with_session_result(reopened.session(), |vault| {
            let old_live = previous.db.entry(id)?;
            let selected = old_live.historical(1)?;
            let live = vault.db.entry(id)?;
            assert_eq!(live.id(), id);
            assert_eq!(live.parent_id(), live_parent);
            assert_eq!(live.previous_parent_id(), Some(original_parent));
            assert_eq!(selected.previous_parent_id(), None);
            assert_eq!(live.get_title(), Some("Synthetic oldest"));
            assert_eq!(live.fields, selected.fields);
            assert_eq!(live.tags, selected.tags);
            assert!(live.fields.get(fields::PASSWORD)?.is_protected());
            assert!(live.fields.get(fields::NOTES)?.is_protected());
            assert!(live.fields.get(fields::OTP)?.is_protected());
            assert!(live.fields.get("Private")?.is_protected());
            let mut expected_times = old_live.times.clone();
            expected_times.expiry = selected.times.expiry;
            expected_times.expires = selected.times.expires;
            assert_eq!(live.times, expected_times);

            let mut expected_recovery = (*old_live).clone();
            expected_recovery.history = None;
            let recovery = live.historical(0)?;
            assert_eq!(&*recovery, &expected_recovery);
            assert_eq!(&*live.historical(1)?, &*old_live.historical(0)?);
            assert_eq!(&*live.historical(2)?, &*selected);
            assert!(live.historical(3).is_none());

            let binary = live.attachment_by_name("original name")?;
            assert!(binary.data.is_protected());
            assert_eq!(binary.data.get().as_slice(), &[0, 7, 255]);
            assert_eq!(
                live.historical(1)?.attachment_by_name("middle name")?.id(),
                binary.id()
            );
            assert_eq!(binary.entries(true).count(), 3);
            assert_eq!(live.custom_icon()?.id(), selected.custom_icon()?.id());
            assert_eq!(live.custom_icon()?.entries(true).count(), 3);
            assert_eq!(
                recovery
                    .attachment_by_name("latest name")?
                    .entries(true)
                    .count(),
                1
            );
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify restored history and parent metadata"))?;
        Ok(())
    }

    #[test]
    fn app_owned_metadata_history_is_atomic_and_preserves_versions_on_disk() -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        use crate::created_model::{
            classification::{ClassificationEdit, TagText},
            custom::CustomEdit,
        };
        use keepass::db::{Times, Value};

        const OLD_OTP: &str = "otpauth://totp/Synthetic?secret=MY";
        const NEW_OTP: &str = "otpauth://totp/Synthetic?secret=MY&period=45";
        let key = "Synthetic metadata history";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        let id = with_session_result(editor.session(), |vault| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "Synthetic entry");
            entry.set_protected(fields::OTP, OLD_OTP);
            entry.set_protected("Private", "synthetic value");
            entry.tags = vec!["previous".into(), "東京".into()];
            entry.times.expiry = Times::epoch();
            entry.times.expires = Some(true);
            entry.add_attachment("original name", Value::protected(vec![0, 17, 255]));
            entry.snapshot_history()?;
            entry
                .rename_attachment("original name", "current name")
                .then_some(())?;
            Some(entry.id())
        })
        .fixture("Complete synthetic metadata fixture operation")?;
        editor.save()?;
        let prior = editor
            .workspace
            .load()
            .fixture("Read metadata fixture generation")?;
        let prior_path = test.path.join(
            prior
                .name
                .to_str()
                .fixture("Decode prior metadata fixture generation name")?,
        );
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;
        let id_bytes = id.uuid().into_bytes();
        let totp = |editor: &CreatedVault, uri: Option<&str>| {
            let (uri, size) = uri.map_or((ptr::null(), 0), |s| (s.as_ptr(), s.len()));
            // SAFETY: The UUID array remains initialized and optional URI slice stays readable
            // through the edit; None supplies null and zero length.
            unsafe { commonsafe_created_vault_edit_totp(editor, id_bytes.as_ptr(), uri, size) }
        };
        fn change(
            op: u32,
            protected: u32,
            name: &'static str,
            argument: &'static str,
        ) -> CustomEdit {
            CustomEdit {
                operation: op,
                protected_value: protected,
                name: name.as_ptr(),
                name_len: name.len(),
                argument: argument.as_ptr(),
                argument_len: argument.len(),
            }
        }
        // SAFETY: The editor, UUID and edit records remain live and the test helper supplies
        // static name and argument spans.
        let custom = |editor: &CreatedVault, edits: &[CustomEdit]| unsafe {
            commonsafe_created_vault_custom_apply(
                editor,
                id_bytes.as_ptr(),
                edits.as_ptr(),
                edits.len(),
            )
        };
        let classify = |editor: &CreatedVault, tags: &[&str], mode, seconds| {
            let tags: Vec<_> = tags
                .iter()
                .map(|s| TagText {
                    bytes: s.as_ptr(),
                    len: s.len(),
                })
                .collect();
            let edit = ClassificationEdit {
                replace_tags: 1,
                expiry_operation: mode,
                expiry_seconds: seconds,
                tags: tags.as_ptr(),
                tag_count: tags.len(),
            };
            // SAFETY: The initialized edit borrows the tag vector and its source strings, which
            // all remain live with the UUID through return.
            unsafe {
                commonsafe_created_vault_classification_apply(editor, 2, id_bytes.as_ptr(), &edit)
            }
        };

        assert_eq!(totp(editor, Some(OLD_OTP)), 0);
        assert_eq!(totp(editor, Some("otpauth://totp/Synthetic?secret=MZ")), 1);
        assert_eq!(totp(editor, Some(NEW_OTP)), 0);
        assert_eq!(
            custom(
                editor,
                &[
                    change(3, 0, "Private", "Temporary"),
                    change(3, 0, "Temporary", "Private"),
                    change(1, 1, "Transient", ""),
                    change(4, 0, "Transient", "")
                ]
            ),
            0
        );
        assert_eq!(
            custom(
                editor,
                &[change(4, 0, "Private", ""), change(4, 0, "Missing", "")]
            ),
            1
        );
        let actual = [
            change(2, 0, "Private", "synthetic value"),
            change(1, 1, "Empty", ""),
        ];
        assert_eq!(custom(editor, &actual), 0);
        assert_eq!(classify(editor, &["previous", "東京"], 3, 0), 0);
        assert_eq!(classify(editor, &["not applied"], 3, i64::MAX), 1);
        assert_eq!(classify(editor, &["new", "東京"], 1, 0), 0);
        assert_eq!(totp(editor, None), 0);
        assert_eq!(totp(editor, None), 0);
        assert_eq!(totp(&stale, Some(NEW_OTP)), 0);
        with_session_result(editor.session(), |vault| {
            let count = vault.db.entry(id)?.history.as_ref()?.get_entries().len();
            assert_eq!(count, 5);
            vault.db.meta.history_max_items = Some(isize::try_from(count).ok()?);
            Some(())
        })
        .fixture("Complete synthetic metadata fixture operation")?;
        assert_eq!(totp(editor, Some(OLD_OTP)), 1);
        assert_eq!(custom(editor, &[change(4, 0, "Private", "")]), 1);
        assert_eq!(classify(editor, &["not applied"], 0, 0), 1);
        assert_eq!(custom(editor, &[change(2, 1, "Empty", "")]), 0);
        assert_eq!(classify(editor, &["new", "東京"], 1, 0), 0);
        assert_eq!(totp(editor, None), 0);
        with_session_result(editor.session(), |vault| {
            vault.db.meta.history_max_items = None;
            vault.db.meta.history_max_size = Some(100);
            Some(())
        })
        .fixture("Complete synthetic metadata fixture operation")?;
        assert_eq!(totp(editor, Some(OLD_OTP)), 1);
        with_session_result(editor.session(), |vault| {
            vault.db.meta.history_max_size = None;
            Some(())
        })
        .fixture("Complete synthetic metadata fixture operation")?;
        editor.save()?;
        let saved = editor
            .workspace
            .load()
            .fixture("Read metadata fixture generation")?;
        assert!(stale.save().is_err());
        assert_eq!(
            editor
                .workspace
                .load()
                .fixture("Read metadata fixture generation")?,
            saved
        );
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        editor.lock();
        assert_eq!(totp(editor, Some(OLD_OTP)), 1);
        assert_eq!(custom(editor, &actual), 1);
        assert_eq!(classify(editor, &["locked"], 0, 0), 1);
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(totp(editor, Some(OLD_OTP)), 1);
        assert_eq!(custom(editor, &actual), 1);
        assert_eq!(classify(editor, &["read-only"], 0, 0), 1);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        let original =
            Vault::open(&prior.snapshot.bytes, key).fixture("Open prior metadata fixture")?;
        with_session_result(reopened.session(), |vault| {
            let old_live = original.db.entry(id)?;
            let live = vault.db.entry(id)?;
            let version = live.historical(0)?;
            assert_eq!(version.get_raw_otp_value(), Some(NEW_OTP));
            assert!(version.fields.get(fields::OTP)?.is_protected());
            assert_eq!(version.tags, ["new", "東京"]);
            let version = live.historical(1)?;
            assert_eq!(version.tags, ["previous", "東京"]);
            assert_eq!(version.times.expires, Some(true));
            assert_eq!(version.get("Empty"), Some(""));
            assert!(version.fields.get("Empty")?.is_protected());
            assert!(!version.fields.get("Private")?.is_protected());
            let version = live.historical(2)?;
            assert_eq!(version.get_raw_otp_value(), Some(NEW_OTP));
            assert_eq!(version.get("Empty"), None);
            assert!(version.fields.get("Private")?.is_protected());
            let mut expected = (*old_live).clone();
            expected.history = None;
            assert_eq!(&*live.historical(3)?, &expected);
            assert_eq!(&*live.historical(4)?, &*old_live.historical(0)?);
            assert!(live.historical(5).is_none());
            assert_eq!(live.get_raw_otp_value(), None);
            assert_eq!(live.get("Private"), Some("synthetic value"));
            assert!(!live.fields.get("Private")?.is_protected());
            assert!(live.fields.get("Empty")?.is_protected());
            assert_eq!(live.tags, ["new", "東京"]);
            assert_eq!(live.times.expires, Some(false));
            assert_eq!(live.times.expiry, Times::epoch());
            let binary = live.attachment_by_name("current name")?;
            assert!(binary.data.is_protected());
            assert_eq!(binary.data.get().as_slice(), &[0, 17, 255]);
            assert_eq!(binary.entries(true).count(), 6);
            assert_eq!(
                live.historical(4)?
                    .attachment_by_name("original name")?
                    .id(),
                binary.id()
            );
            Some(())
        })
        .fixture("Complete synthetic metadata fixture operation")?;
        Ok(())
    }

    #[test]
    fn app_owned_history_removal_frees_one_slot_and_invalidates_equal_count_selection(
    ) -> io::Result<()> {
        use crate::created_model::history::{HistorySelection, HistoryUsage};
        use keepass::db::Value;

        extern "C" fn read_usage(context: *mut c_void, usage: *const HistoryUsage) {
            // SAFETY: The history usage visitor receives one initialized aligned HistoryUsage
            // borrow valid for this synchronous callback.
            let usage = unsafe { &*usage };
            // SAFETY: summarize passes the exclusive live Option<selection, counts> stack
            // context; the callback copies fields and retains no pointer.
            let output = unsafe {
                &mut *context.cast::<Option<(HistorySelection, u32, u32, usize, usize)>>()
            };
            *output = Some((
                HistorySelection {
                    entry_id: usage.entry_id,
                    session: 0,
                    revision: usage.revision,
                    position: 3,
                    count: usage.entry_versions,
                },
                usage.next_capture_fits,
                usage.policy_supported,
                usage.vault_versions,
                usage.retained_weight,
            ));
        }

        let key = "Synthetic history retention workspace";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        let id = with_session_result(editor.session(), |vault| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "Synthetic retained entry");
            entry.add_attachment("Shared original", Value::protected(vec![0, 7, 255]));
            entry.set_icon_custom_new(vec![1, 3, 7]);
            for version in 0..8 {
                entry.set_protected(fields::PASSWORD, format!("Synthetic version {version}"));
                if version == 4 {
                    entry.add_attachment("Historical only", Value::protected(vec![1, 2, 3]));
                }
                entry.snapshot_history()?;
                if version == 0 {
                    entry.rename_attachment("Shared original", "Shared current");
                }
                if version == 4 {
                    entry.remove_attachment_by_name("Historical only");
                }
            }
            entry.set_protected(fields::PASSWORD, "Synthetic current");
            Some(entry.id())
        })
        .ok_or_else(|| io::Error::other("Build history capacity fixture"))?;
        let id_bytes = id.uuid().into_bytes();
        let summarize = |editor: &CreatedVault| {
            let mut output: Option<(HistorySelection, u32, u32, usize, usize)> = None;
            // SAFETY: The UUID and separate exclusive stack Option context remain live throughout
            // this synchronous inventory and usage callback.
            let status = unsafe {
                commonsafe_created_vault_history_inventory(
                    editor,
                    id_bytes.as_ptr(),
                    (&mut output as *mut Option<(HistorySelection, u32, u32, usize, usize)>).cast(),
                    Some(read_usage),
                    None,
                )
            };
            (status, output)
        };
        // SAFETY: The UUID array and value string spans remain readable and immutable throughout
        // the synchronous edit.
        let edit = |editor: &CreatedVault, value: &str| unsafe {
            crate::commonsafe_edit_entry(
                editor.session(),
                id_bytes.as_ptr(),
                4,
                value.as_ptr(),
                value.len(),
            )
        };
        // SAFETY: The editor and borrowed initialized aligned selection remain live through the
        // synchronous remove call.
        let remove = |editor: &CreatedVault, selection: &HistorySelection| unsafe {
            commonsafe_created_vault_history_remove_selected(editor, selection)
        };
        editor.save()?;
        let prior = editor.workspace.load()?;
        let path = test
            .path
            .join(prior.name.to_str().map_err(io::Error::other)?);

        let (status, output) = summarize(editor);
        assert_eq!(status, 0);
        let (mut selection, fits, supported, total, full_weight) =
            output.ok_or_else(|| io::Error::other("Read initial history inventory"))?;
        selection.session = editor.session();
        assert_eq!(
            (selection.entry_id, selection.count, fits, supported, total),
            (id_bytes, 8, 0, 1, 8)
        );
        assert!(full_weight > 0);
        assert_eq!(edit(editor, "Synthetic refused change"), 1);
        assert_eq!(edit(editor, "Synthetic current"), 0);
        assert_eq!(
            summarize(editor)
                .1
                .ok_or_else(|| io::Error::other("Read unchanged revision"))?
                .0
                .revision,
            selection.revision
        );
        with_session_result(editor.session(), |vault| {
            vault.db.meta.history_max_size = Some(1024);
            Some(())
        })
        .ok_or_else(|| io::Error::other("Set restrictive history policy fixture"))?;
        assert_eq!(
            summarize(editor)
                .1
                .ok_or_else(|| io::Error::other("Read unsupported history inventory"))?
                .2,
            0
        );
        assert_eq!(remove(editor, &selection), 1);
        with_session_result(editor.session(), |vault| {
            vault.db.meta.history_max_size = None;
            Some(())
        })
        .ok_or_else(|| io::Error::other("Restore history policy fixture"))?;
        assert_eq!(remove(editor, &selection), 0);
        let (new_selection, fits, _, total, reduced_weight) = summarize(editor)
            .1
            .ok_or_else(|| io::Error::other("Read reduced history inventory"))?;
        assert_eq!((new_selection.count, fits, total), (7, 1, 7));
        assert!(reduced_weight < full_weight);
        assert_eq!(edit(editor, "Synthetic resumed editing"), 0);
        let refreshed = summarize(editor)
            .1
            .ok_or_else(|| io::Error::other("Read renewed history selection"))?
            .0;
        assert_eq!(refreshed.count, selection.count);
        assert_ne!(refreshed.revision, selection.revision);
        assert_eq!(remove(editor, &selection), 1);
        assert_eq!(
            // SAFETY: The editor and initialized selection are live separate immutable borrows;
            // refusal concerns stale history, not pointer validity.
            unsafe { commonsafe_created_vault_history_restore_selected(editor, &selection) },
            1
        );

        editor.save()?;
        assert_eq!(fs::read(&path)?, prior.snapshot.bytes);
        editor.lock();
        assert_eq!(remove(editor, &selection), 1);
        assert_eq!(summarize(editor).0, 1);
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(remove(editor, &selection), 1);
        assert_eq!(summarize(editor).0, 1);
        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        assert_eq!(remove(&reopened, &selection), 1);
        let previous = Vault::open(&prior.snapshot.bytes, key).map_err(|error| {
            io::Error::other(format!("Open prior history capacity fixture: {error:?}"))
        })?;
        with_session_result(reopened.session(), |vault| {
            let original = previous.db.entry(id)?;
            let live = vault.db.entry(id)?;
            assert_eq!(
                original.historical(3)?.get_password(),
                Some("Synthetic version 4")
            );
            assert_eq!(
                original
                    .historical(3)?
                    .attachment_by_name("Historical only")?
                    .data
                    .get()
                    .as_slice(),
                &[1, 2, 3]
            );
            assert_eq!(live.get_password(), Some("Synthetic resumed editing"));
            assert_eq!(
                live.historical(0)?.get_password(),
                Some("Synthetic current")
            );
            for (index, previous) in [0, 1, 2, 4, 5, 6, 7].into_iter().enumerate() {
                let history = live.historical(index + 1)?;
                let original = original.historical(previous)?;
                assert_eq!(&*history, &*original);
                assert!(history.fields.get(fields::PASSWORD)?.is_protected());
            }
            assert!(live.historical(8).is_none());
            let payload = live.attachment_by_name("Shared current")?;
            assert_eq!(payload.entries(true).count(), 9);
            assert_eq!(payload.data.get().as_slice(), &[0, 7, 255]);
            assert_eq!(vault.db.num_attachments(), 1);
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify persisted history inventory"))?;
        Ok(())
    }

    #[test]
    fn app_owned_history_snapshot_publishes_only_from_the_current_generation() -> io::Result<()> {
        let key = "Synthetic history workspace";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic entry"), 0);
        let id = with_session_result(editor.session(), |vault| Some(vault.entries().next()?.0))
            .ok_or_else(|| io::Error::other("Find history snapshot fixture entry"))?
            .uuid()
            .into_bytes();
        editor.save()?;
        let prior = editor.workspace.load()?;
        let path = test
            .path
            .join(prior.name.to_str().map_err(io::Error::other)?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;
        // SAFETY: The editor is live and the initialized UUID array remains readable for all 16
        // bytes during snapshot.
        let snapshot = |editor: &CreatedVault| unsafe {
            commonsafe_created_vault_history_snapshot(editor, id.as_ptr())
        };
        assert_eq!(snapshot(editor), 0);
        assert_eq!(snapshot(&stale), 0);
        editor.save()?;
        let saved = editor.workspace.load()?;
        assert!(stale.save().is_err());
        assert_eq!(editor.workspace.load()?, saved);
        assert_eq!(fs::read(&path)?, prior.snapshot.bytes);
        editor.lock();
        assert_eq!(snapshot(editor), 1);
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(snapshot(editor), 1);

        extern "C" fn count(context: *mut c_void, _index: usize, _has_time: u32, _time: i64) {
            // SAFETY: The fixture supplies an exclusive live usize counter to this synchronous
            // callback; no borrow escapes.
            *unsafe { &mut *context.cast::<usize>() } += 1;
        }
        let mut rows = 0usize;
        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        assert_eq!(
            // SAFETY: The UUID and stack row counter are live, and the history visitor updates
            // only that exclusive context synchronously.
            unsafe {
                commonsafe_created_vault_history_visit(
                    &reopened,
                    id.as_ptr(),
                    (&mut rows as *mut usize).cast(),
                    Some(count),
                )
            },
            0
        );
        assert_eq!(rows, 1);
        let original = Vault::open(&fs::read(path)?, key).map_err(|error| {
            io::Error::other(format!("Open original history snapshot fixture: {error:?}"))
        })?;
        assert!(original
            .db
            .entry(keepass::db::EntryId::from_uuid(uuid::Uuid::from_bytes(id)))
            .ok_or_else(|| io::Error::other("Find entry in prior snapshot"))?
            .historical(0)
            .is_none());
        Ok(())
    }

    #[test]
    fn app_owned_strongbox_fields_preserve_history_and_prior_ciphertext() -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        use crate::created_model::entry_fields::{apply, inspect, EmailEdit, EntryFields};
        use keepass::db::Value;
        use std::io::Write;

        let password = "commonsafe-corpus";
        let mut test = PrivateTestVault::new(password)?;
        let editor = &mut test.editor;
        let session = editor.session();
        let (selected, other) = with_session_result(session, |vault| {
            let mut root = vault.db.root_mut();
            root.tags.push("Favorite".into());
            let mut entry = root.add_entry();
            entry.set_unprotected("Title", "Synthetic selected");
            entry.set_protected("Email", "old@example.invalid");
            entry.set_unprotected("email", "literal-other@example.invalid");
            entry.set_protected("Unrelated", "synthetic protected marker");
            entry.tags = vec!["favorite".into(), "Household".into()];
            entry.add_attachment("sample.bin", Value::protected(vec![7, 0, 255]));
            entry.snapshot_history()?;
            entry.set_unprotected("Notes", "live synthetic notes");
            let selected = entry.id();
            let mut other = root.add_entry();
            other.set_unprotected("Title", "Synthetic other");
            other.set_unprotected("Email", "other@example.invalid");
            other.tags.push("Favorite".into());
            Some((selected, other.id()))
        })
        .fixture("Complete synthetic fixture operation")?;

        editor.save()?;
        let prior = editor
            .workspace
            .load()
            .fixture("Read saved fixture generation")?;
        let prior_path = test.path.join(
            prior
                .name
                .to_str()
                .fixture("Decode prior fixture generation name")?,
        );
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), password)?;
        let state = inspect(session, selected).fixture("Read synthetic field metadata")?;
        assert_eq!(
            state,
            EntryFields {
                revision: 0,
                favorite: false,
                icon: crate::created_model::icons::IconChoice::Clear,
                email_protected: Some(true),
            },
        );
        assert!(
            inspect(session, other)
                .fixture("Read synthetic field metadata")?
                .favorite
        );
        assert_eq!(
            apply(
                session,
                selected,
                0,
                Some(true),
                EmailEdit::Set("bad\nvalue"),
                None
            ),
            None
        );
        assert_eq!(inspect(session, selected), Some(state));
        assert_eq!(
            apply(
                session,
                selected,
                0,
                Some(true),
                EmailEdit::Set("mail+test@example.invalid"),
                None
            ),
            Some(())
        );
        assert_eq!(
            apply(session, selected, 0, Some(false), EmailEdit::Remove, None),
            None
        );
        assert_eq!(
            apply(
                session,
                selected,
                1,
                Some(true),
                EmailEdit::Set("mail+test@example.invalid"),
                None
            ),
            Some(())
        );
        assert_eq!(
            inspect(session, selected)
                .fixture("Read synthetic field metadata")?
                .revision,
            1
        );
        editor.save()?;
        let candidate = editor
            .workspace
            .load()
            .fixture("Read saved fixture generation")?;
        assert_eq!(
            apply(stale.session(), selected, 0, None, EmailEdit::Remove, None),
            Some(())
        );
        assert!(stale.save().is_err());
        assert_eq!(
            editor
                .workspace
                .load()
                .fixture("Read saved fixture generation")?,
            candidate
        );
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        editor.lock();
        assert!(inspect(session, selected).is_none());
        assert_eq!(
            apply(session, selected, 1, Some(false), EmailEdit::Remove, None),
            None
        );

        let reopened = CreatedVault::open_owned(editor.workspace.id(), password)?;
        assert!(
            inspect(reopened.session(), selected)
                .fixture("Read synthetic field metadata")?
                .favorite
        );
        with_session_result(reopened.session(), |vault| {
            let entry = vault.db.entry(selected)?;
            assert_eq!(entry.tags, ["favorite", "Household", "Favorite"]);
            assert_eq!(entry.get("Email"), Some("mail+test@example.invalid"));
            assert!(entry.fields.get("Email")?.is_protected());
            assert_eq!(entry.get("email"), Some("literal-other@example.invalid"));
            assert_eq!(entry.get("Unrelated"), Some("synthetic protected marker"));
            let current_binary = entry.attachment_by_name("sample.bin")?;
            let previous = entry.historical(0)?;
            assert_eq!(previous.get("Email"), Some("old@example.invalid"));
            assert!(previous.fields.get("Email")?.is_protected());
            assert_eq!(previous.get("Notes"), Some("live synthetic notes"));
            assert_eq!(previous.tags, ["favorite", "Household"]);
            assert_eq!(
                previous.attachment_by_name("sample.bin")?.id(),
                current_binary.id()
            );
            assert!(current_binary.is_protected());
            assert_eq!(current_binary.get(), &[7, 0, 255]);
            assert_eq!(entry.historical(1)?.get("Notes"), None);
            assert!(entry.historical(2).is_none());
            assert_eq!(
                vault.db.entry(other)?.get("Email"),
                Some("other@example.invalid")
            );
            Some(())
        })
        .fixture("Complete synthetic fixture operation")?;
        let ordinary =
            Vault::open(&candidate.snapshot.bytes, password).fixture("Reopen field fixture")?;
        let viewer = register_session(ordinary).fixture("Register field fixture session")?;
        assert!(inspect(viewer, selected).is_none());
        assert_eq!(
            apply(viewer, selected, 0, Some(false), EmailEdit::Remove, None),
            None
        );
        commonsafe_lock(viewer);
        if let Some(output) = std::env::var_os("COMMONSAFE_RICH_TEST_OUTPUT") {
            for (name, snapshot) in [
                ("strongbox-fields-original.kdbx", prior.snapshot),
                ("strongbox-fields-candidate.kdbx", candidate.snapshot),
            ] {
                fs::File::create_new(std::path::Path::new(&output).join(name))?
                    .write_all(&snapshot.bytes)?;
            }
        }
        Ok(())
    }

    #[test]
    fn app_owned_icons_preserve_pool_history_and_prior_ciphertext() -> io::Result<()> {
        use crate::created_model::{
            entry_fields::{apply, inspect, EmailEdit},
            icons::{list, read, IconChoice},
        };
        use keepass::db::Value;
        use std::io::Write;

        let password = "commonsafe-corpus";
        let mut test = PrivateTestVault::new(password)?;
        let editor = &mut test.editor;
        let session = editor.session();
        let old_image = data_encoding::BASE64
            .decode(b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC")
            .map_err(|error| io::Error::other(format!("Decode original fictional icon: {error:?}")))?;
        let new_image = data_encoding::BASE64
            .decode(b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYPgPAAEDAQAIicLsAAAAAElFTkSuQmCC")
            .map_err(|error| io::Error::other(format!("Decode replacement fictional icon: {error:?}")))?;
        let (selected, other, old_icon, new_icon) = with_session_result(session, |vault| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected("Title", "Synthetic icon entry");
            entry.set_protected("Email", "preserved@example.invalid");
            entry.add_attachment("sample.bin", Value::protected(vec![7, 0, 255]));
            let mut icon = entry.set_icon_custom_new(old_image.to_vec());
            icon.name = Some("Synthetic original icon".into());
            let old_icon = icon.id();
            entry.snapshot_history()?;
            entry.set_unprotected("Notes", "current synthetic notes");
            let selected = entry.id();
            root.set_icon_custom(old_icon).ok()?;
            let mut entry = root.add_entry();
            entry.set_unprotected("Title", "Synthetic sibling");
            let mut icon = entry.set_icon_custom_new(new_image.to_vec());
            icon.name = Some("Synthetic chosen icon".into());
            let new_icon = icon.id();
            Some((selected, entry.id(), old_icon.uuid(), new_icon.uuid()))
        })
        .ok_or_else(|| io::Error::other("Build icon and history fixture"))?;
        let choices = list(session).ok_or_else(|| io::Error::other("List initial icon choices"))?;
        assert_eq!(choices.len(), 2);
        assert!(choices.contains(&old_icon) && choices.contains(&new_icon));
        assert_eq!(
            read(session, old_icon, |bytes| bytes == old_image),
            Some(true)
        );
        assert_eq!(
            inspect(session, selected)
                .ok_or_else(|| io::Error::other("Read original icon selection"))?
                .icon,
            IconChoice::Custom(old_icon)
        );

        editor.save()?;
        let before = editor.workspace.load()?;
        let before_path = test
            .path
            .join(before.name.to_str().map_err(io::Error::other)?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), password)?;
        let edit = |handle, revision, icon, favorite| {
            apply(
                handle,
                selected,
                revision,
                favorite,
                EmailEdit::Keep,
                Some(icon),
            )
        };
        assert_eq!(edit(session, 0, IconChoice::BuiltIn(69), Some(true)), None);
        assert_eq!(
            edit(session, 0, IconChoice::Custom(Uuid::nil()), Some(true)),
            None
        );
        let unknown = Uuid::new_v4();
        assert_eq!(
            read(session, unknown, |_| panic!(
                "missing icon must not be read"
            )),
            None::<()>
        );
        assert_eq!(
            edit(session, 0, IconChoice::Custom(unknown), Some(true)),
            None
        );
        assert!(
            !inspect(session, selected)
                .ok_or_else(|| io::Error::other("Read favorite after refused icon edit"))?
                .favorite
        );
        assert_eq!(
            edit(session, 0, IconChoice::Custom(old_icon), None),
            Some(())
        );
        assert_eq!(
            inspect(session, selected)
                .ok_or_else(|| io::Error::other("Read revision after unchanged icon selection"))?
                .revision,
            0
        );

        assert_eq!(edit(session, 0, IconChoice::BuiltIn(68), None), Some(()));
        assert_eq!(edit(session, 0, IconChoice::Clear, Some(true)), None);
        editor.save()?;
        let built_in = editor.workspace.load()?.snapshot;
        assert_eq!(edit(session, 1, IconChoice::Clear, None), Some(()));
        assert_eq!(
            inspect(session, selected)
                .ok_or_else(|| io::Error::other("Read cleared icon selection"))?
                .icon,
            IconChoice::Clear
        );
        assert_eq!(edit(session, 2, IconChoice::Clear, None), Some(()));
        assert_eq!(
            inspect(session, selected)
                .ok_or_else(|| io::Error::other("Read revision after unchanged clear"))?
                .revision,
            2
        );

        assert_eq!(
            edit(session, 2, IconChoice::Custom(new_icon), Some(true)),
            Some(())
        );
        assert_eq!(
            edit(stale.session(), 0, IconChoice::BuiltIn(0), None),
            Some(())
        );
        editor.save()?;
        let candidate = editor.workspace.load()?;
        assert!(stale.save().is_err());
        assert_eq!(editor.workspace.load()?, candidate);
        assert_eq!(fs::read(&before_path)?, before.snapshot.bytes);

        editor.lock();
        assert!(list(session).is_none());
        assert!(read(session, old_icon, |_| true).is_none());
        assert!(edit(session, 3, IconChoice::Clear, None).is_none());
        let viewer = register_session(Vault::open(&candidate.snapshot.bytes, password).map_err(
            |error| io::Error::other(format!("Open icon snapshot as a viewer: {error:?}")),
        )?)
        .ok_or_else(|| io::Error::other("Register fictional icon viewer"))?;
        assert!(inspect(viewer, selected).is_none());
        assert!(edit(viewer, 0, IconChoice::Clear, None).is_none());
        commonsafe_lock(viewer);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), password)?;
        let state = inspect(reopened.session(), selected)
            .ok_or_else(|| io::Error::other("Inspect persisted icon selection"))?;
        assert!(state.favorite);
        assert_eq!(state.icon, IconChoice::Custom(new_icon));
        with_session_result(reopened.session(), |vault| {
            let entry = vault.db.entry(selected)?;
            let previous = entry.historical(2)?;
            assert!(entry.historical(0)?.icon().is_none());
            assert_eq!(
                entry.historical(1)?.icon(),
                Some(&keepass::db::Icon::BuiltIn(68))
            );
            let historical_icon = previous.custom_icon()?;
            assert_eq!(historical_icon.id().uuid(), old_icon);
            assert_eq!(historical_icon.data.as_slice(), old_image);
            assert_eq!(historical_icon.entries(false).count(), 0);
            assert_eq!(historical_icon.entries(true).count(), 2);
            assert_eq!(historical_icon.groups().count(), 1);
            let current_icon = entry.custom_icon()?;
            assert_eq!(current_icon.id().uuid(), new_icon);
            assert_eq!(current_icon.data.as_slice(), new_image);
            assert_eq!(current_icon.entries(false).count(), 2);
            assert_eq!(
                vault.db.entry(other)?.custom_icon()?.id(),
                current_icon.id()
            );
            assert_eq!(entry.get("Email"), Some("preserved@example.invalid"));
            assert!(entry.fields.get("Email")?.is_protected());
            assert_eq!(
                entry.attachment_by_name("sample.bin")?.id(),
                previous.attachment_by_name("sample.bin")?.id()
            );
            assert!(entry.historical(3).is_some());
            assert!(entry.historical(4).is_none());
            Some(())
        })
        .ok_or_else(|| io::Error::other("Verify persisted icon pool and entry history"))?;

        if let Some(output) = std::env::var_os("COMMONSAFE_RICH_TEST_OUTPUT") {
            for (name, snapshot) in [
                ("icons-original.kdbx", before.snapshot),
                ("icons-built-in.kdbx", built_in),
                ("icons-edited.kdbx", candidate.snapshot),
            ] {
                fs::File::create_new(std::path::Path::new(&output).join(name))?
                    .write_all(&snapshot.bytes)?;
            }
        }
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn app_owned_passkeys_stay_opaque_and_survive_unrelated_edit() -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        use crate::created_model::custom::CustomEdit;
        use keepass::db::{CustomDataItem, CustomDataValue};
        use std::io::Write;

        const MASTER: &str = "commonsafe-corpus";
        const PRIVATE: &str = "KPEX_PASSKEY_PRIVATE_KEY";
        const LIVE: &str = "fictional opaque live marker";
        const PAST: &str = "fictional opaque history marker";
        const FIELDS: [(&str, &str, bool); 6] = [
            (PRIVATE, LIVE, true),
            ("KPEX_PASSKEY_RP_ID", "synthetic.example.invalid", false),
            ("KPEX_PASSKEY_FLAG_BE", "1", false),
            ("KPEX_PASSKEY_FLAG_BS", "0", false),
            (
                "kPeX_pAsSkEy_FUTURE",
                "fictional unknown protected marker",
                true,
            ),
            (" KPEX_PASSKEY_VENDOR_FLAG", "opaque vendor marker", false),
        ];
        let mut test = PrivateTestVault::new(MASTER)?;
        let editor = &mut test.editor;
        let handle = editor.session();
        let id = with_session_result(handle, |vault| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "Synthetic passkey entry");
            entry.set_unprotected("Ordinary note", "visible synthetic custom value");
            for (name, value, protected) in FIELDS {
                if protected {
                    entry.set_protected(name, value);
                } else {
                    entry.set_unprotected(name, value);
                }
            }
            entry.custom_data.insert(
                "KPEX_PASSKEY_VENDOR_METADATA".into(),
                CustomDataItem {
                    value: Some(CustomDataValue::String(
                        "fictional optional metadata".into(),
                    )),
                    last_modification_time: None,
                },
            );
            entry.set_protected(PRIVATE, PAST);
            entry.snapshot_history()?;
            entry.set_protected(PRIVATE, LIVE);
            Some(entry.id())
        })
        .fixture("Seed opaque metadata fixture")?;
        let id_bytes = id.uuid().into_bytes();
        let uuid = id_bytes.as_ptr();
        extern "C" fn on_name(context: *mut c_void, name: *const u8, len: usize, _: u32) {
            // SAFETY: The inventory caller supplies a live exclusive Vec context.
            let names = unsafe { &mut *context.cast::<Vec<Vec<u8>>>() };
            // SAFETY: The callback gets len initialized borrowed name bytes and copies them
            // before returning.
            let name = unsafe { std::slice::from_raw_parts(name, len) };
            names.push(name.to_vec());
        }
        extern "C" fn count_value(context: *mut c_void, _: *const u8, _: usize) {
            // SAFETY: The synchronous reveal test passes a live exclusive usize counter as
            // context.
            unsafe { *context.cast::<usize>() += 1 };
        }
        extern "C" fn count_entry(
            context: *mut c_void,
            _: *const u8,
            _: *const u8,
            _: usize,
            _: *const u8,
            _: usize,
        ) {
            // SAFETY: The synchronous entry visitor receives the same live exclusive counter in
            // sequential calls, and only updates it.
            unsafe { *context.cast::<usize>() += 1 };
        }

        let mut listed: Vec<Vec<u8>> = Vec::new();
        assert_eq!(
            // SAFETY: The editor and UUID remain live; the fixture takes a fresh exclusive output
            // context for this synchronous name visitor.
            unsafe {
                commonsafe_created_vault_custom_visit(
                    editor,
                    uuid,
                    std::ptr::from_mut(&mut listed).cast(),
                    Some(on_name),
                )
            },
            0
        );
        assert!(
            listed == [b"Ordinary note".to_vec()],
            "generic inventory disclosed reserved metadata"
        );
        let mut hits = 0usize;
        for (name, value, _) in FIELDS {
            assert_eq!(
                // SAFETY: The synthetic name spans and UUID are live; a fresh exclusive count
                // context is passed for the synchronous callback.
                unsafe {
                    commonsafe_created_vault_custom_reveal(
                        editor,
                        uuid,
                        name.as_ptr(),
                        name.len(),
                        std::ptr::from_mut(&mut hits).cast(),
                        Some(count_value),
                    )
                },
                1
            );
            for query in [name, value] {
                assert_eq!(
                    // SAFETY: The fictional query string is live and immutable, and the fresh
                    // counter context is exclusive to the synchronous visitor.
                    unsafe {
                        crate::commonsafe_visit_entries(
                            handle,
                            query.as_ptr(),
                            query.len(),
                            std::ptr::from_mut(&mut hits).cast(),
                            Some(count_entry),
                        )
                    },
                    0
                );
            }
        }
        assert_eq!(hits, 0);

        let edit = |operation, protection, key: &'static str, content: &'static str| CustomEdit {
            operation,
            protected_value: protection,
            name: key.as_ptr(),
            name_len: key.len(),
            argument: content.as_ptr(),
            argument_len: content.len(),
        };
        for denied in [
            edit(1, 1, "KPEX_PASSKEY_PRF_FUTURE", "new fictional marker"),
            edit(2, 0, PRIVATE, "replace fictional marker"),
            edit(3, 0, "Ordinary note", "kpex_passkey_new"),
            edit(3, 0, PRIVATE, "Ordinary replacement"),
            edit(4, 0, PRIVATE, ""),
        ] {
            let batch = [edit(2, 0, "Ordinary note", "must stay unchanged"), denied];
            assert_eq!(
                // SAFETY: The aligned initialized edit array and static synthetic name/argument
                // spans are live through the call, with the initialized UUID.
                unsafe {
                    commonsafe_created_vault_custom_apply(editor, uuid, batch.as_ptr(), batch.len())
                },
                1
            );
        }
        assert_eq!(
            // SAFETY: The UUID and literal name spans are initialized and readable; a fresh
            // exclusive counter context is retained for the synchronous reveal.
            unsafe {
                commonsafe_created_vault_custom_reveal(
                    editor,
                    uuid,
                    b"Ordinary note".as_ptr(),
                    13,
                    std::ptr::from_mut(&mut hits).cast(),
                    Some(count_value),
                )
            },
            0
        );
        assert_eq!(hits, 1);

        editor.save()?;
        let prior = editor.workspace.load()?;
        let prior_path = test.path.join(
            prior
                .name
                .to_str()
                .fixture("Read prior metadata fixture filename")?,
        );
        let name = "Synthetic entry renamed";
        assert_eq!(
            // SAFETY: The UUID array is live and the name string remains readable for its exact
            // length through the edit.
            unsafe { crate::commonsafe_edit_entry(handle, uuid, 1, name.as_ptr(), name.len()) },
            0
        );
        editor.save()?;
        let candidate = editor.workspace.load()?;
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        editor.lock();
        assert_eq!(
            // SAFETY: The editor is live even though locked; the UUID and fresh exclusive output
            // context satisfy the visitor contract.
            unsafe {
                commonsafe_created_vault_custom_visit(
                    editor,
                    uuid,
                    std::ptr::from_mut(&mut listed).cast(),
                    Some(on_name),
                )
            },
            1
        );
        assert_ne!(editor.reopen_read_only(MASTER), 0);
        assert_eq!(
            // SAFETY: The editor is live in read-only state; the UUID and fresh output context
            // satisfy the visitor contract.
            unsafe {
                commonsafe_created_vault_custom_visit(
                    editor,
                    uuid,
                    std::ptr::from_mut(&mut listed).cast(),
                    Some(on_name),
                )
            },
            1
        );
        assert_eq!(
            // SAFETY: The UUID, static synthetic field name, and fresh counter context remain
            // valid for this synchronous refusal call.
            unsafe {
                commonsafe_created_vault_custom_reveal(
                    editor,
                    uuid,
                    PRIVATE.as_ptr(),
                    PRIVATE.len(),
                    std::ptr::from_mut(&mut hits).cast(),
                    Some(count_value),
                )
            },
            1
        );
        assert_eq!(hits, 1);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), MASTER)?;
        with_session_result(reopened.session(), |vault| {
            let entry = vault.db.entry(id)?;
            let old = entry.historical(0)?;
            let older = entry.historical(1)?;
            assert_eq!(entry.get_title(), Some(name));
            assert_eq!(old.get_title(), Some("Synthetic passkey entry"));
            assert_eq!(
                entry.get("Ordinary note"),
                Some("visible synthetic custom value")
            );
            for (key, value, protected) in FIELDS {
                for (version, expected) in [
                    (entry.clone(), value),
                    (old.clone(), value),
                    (older.clone(), if key == PRIVATE { PAST } else { value }),
                ] {
                    assert_eq!(version.get(key), Some(expected));
                    assert_eq!(version.fields.get(key)?.is_protected(), protected);
                }
            }
            assert_eq!(entry.custom_data, old.custom_data);
            assert_eq!(entry.custom_data, older.custom_data);
            Some(())
        })
        .fixture("Verify reopened opaque metadata fixture")?;
        let mut imported = Vault::open(&candidate.snapshot.bytes, MASTER)
            .fixture("Open ordinary metadata fixture")?;
        assert_eq!(
            imported.edit_entry(id, crate::EntryField::Title, "Refused"),
            Err(Error::ReadOnly)
        );
        assert_eq!(imported.serialize(MASTER), Err(Error::ReadOnly));
        if let Some(output) = std::env::var_os("COMMONSAFE_RICH_TEST_OUTPUT") {
            for (name, bytes) in [
                ("passkey-original.kdbx", prior.snapshot.bytes),
                ("passkey-edited.kdbx", candidate.snapshot.bytes),
            ] {
                fs::File::create_new(PathBuf::from(&output).join(name))?.write_all(&bytes)?;
            }
        }
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn app_owned_keeagent_link_preserves_opaque_ciphertext_and_history() -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        use crate::created_model::ssh_pairing::{inspect, read, Pairing, SETTINGS_NAME};
        use keepass::db::Value;
        use std::io::Write;

        let password = "commonsafe-corpus";
        let mut test = PrivateTestVault::new(password)?;
        let editor = &mut test.editor;
        let handle = editor.session();
        let key_name = "synthetic & opaque.bin";
        let dummy = b"\x00synthetic inert payload\xff";
        let settings =
            crate::created_model::ssh_pairing::tests::fixture("synthetic &amp; opaque.bin");
        let (selected, malformed) = with_session_result(handle, |vault| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected("Title", "Synthetic paired entry");
            entry.add_attachment(SETTINGS_NAME, Value::protected(settings.clone()));
            entry.add_attachment(key_name, Value::protected(dummy.to_vec()));
            entry.add_attachment("unrelated.bin", Value::unprotected(vec![17, 0, 255]));
            entry.snapshot_history()?;
            let selected = entry.id();
            let mut entry = root.add_entry();
            entry.set_unprotected("Title", "Synthetic unsupported entry");
            entry.add_attachment(
                SETTINGS_NAME,
                Value::protected(b"<EntrySettings/>".to_vec()),
            );
            Some((selected, entry.id()))
        })
        .fixture("Seed opaque attachment fixture")?;
        let state = inspect(handle, selected).fixture("Inspect paired fixture metadata")?;
        assert_eq!(
            state,
            Pairing::Linked {
                revision: 0,
                name: key_name.into(),
                enabled: true,
                protected: true,
            }
        );
        assert_eq!(inspect(handle, malformed), Some(Pairing::Unsupported));
        assert_eq!(read(handle, malformed, 0, |_| true), None);
        assert_eq!(read(handle, selected, 0, |data| data == dummy), Some(true));

        editor.save()?;
        let prior = editor.workspace.load()?;
        let prior_path = test.path.join(
            prior
                .name
                .to_str()
                .fixture("Read fixture snapshot filename")?,
        );
        with_session_result(handle, |vault| {
            vault
                .edit_entry(
                    selected,
                    crate::EntryField::Title,
                    "Edited synthetic paired entry",
                )
                .ok()
        })
        .fixture("Rename synthetic fixture title")?;
        assert_eq!(read(handle, selected, 0, |_| true), None);
        assert_eq!(read(handle, selected, 1, |data| data == dummy), Some(true));
        editor.save()?;
        let candidate = editor.workspace.load()?;
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        editor.lock();
        assert!(inspect(handle, selected).is_none());
        assert_eq!(read(handle, selected, 1, |_| true), None);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), password)?;
        assert_eq!(inspect(reopened.session(), selected), Some(state));
        assert_eq!(
            inspect(reopened.session(), malformed),
            Some(Pairing::Unsupported)
        );
        assert_eq!(
            read(reopened.session(), selected, 0, |data| data == dummy),
            Some(true)
        );
        let ordinary = Vault::open(&candidate.snapshot.bytes, password)
            .fixture("Open ordinary attachment fixture")?;
        let target = ordinary
            .db
            .entry(selected)
            .fixture("Find ordinary fixture entry")?;
        for version in [
            target
                .historical(0)
                .fixture("Find first historic fixture entry")?,
            target
                .historical(1)
                .fixture("Find second historic fixture entry")?,
        ] {
            assert_eq!(
                version
                    .attachment_by_name(SETTINGS_NAME)
                    .fixture("Find historic fixture settings attachment")?
                    .get(),
                &settings
            );
            assert_eq!(
                version
                    .attachment_by_name(key_name)
                    .fixture("Find historic opaque fixture attachment")?
                    .id(),
                target
                    .attachment_by_name(key_name)
                    .fixture("Find live opaque fixture attachment")?
                    .id(),
            );
            assert_eq!(
                version
                    .attachment_by_name("unrelated.bin")
                    .fixture("Find unrelated historic fixture attachment")?
                    .get(),
                &[17, 0, 255]
            );
        }
        let viewer = register_session(ordinary).fixture("Register read-only fixture viewer")?;
        assert!(inspect(viewer, selected).is_none());
        assert_eq!(read(viewer, selected, 0, |_| true), None);
        commonsafe_lock(viewer);
        if let Some(output) = std::env::var_os("COMMONSAFE_RICH_TEST_OUTPUT") {
            for (name, data) in [
                ("keeagent-original.kdbx", prior.snapshot.bytes),
                ("keeagent-edited.kdbx", candidate.snapshot.bytes),
            ] {
                fs::File::create_new(std::path::Path::new(&output).join(name))?.write_all(&data)?;
            }
        }
        Ok(())
    }

    #[test]
    fn created_vault_native_entry_icons() -> io::Result<()> {
        use crate::created_model::icons::{exercise_native_icons, IconState};
        let key = "Synthetic native icons password";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic icon entry"), 0);
        let handle = editor.session();
        let id = with_session_result(handle, |vault| Some(vault.entries().next()?.0.uuid()))
            .ok_or_else(|| io::Error::other("Find native icon fixture entry"))?;
        exercise_native_icons(
            editor,
            handle,
            id,
            commonsafe_created_vault_entry_icon,
            commonsafe_created_vault_entry_icon_apply,
            commonsafe_created_vault_custom_icon_visit,
        )?;
        editor.save()?;
        editor.lock();
        let mut state = IconState::default();
        assert_eq!(
            // SAFETY: The editor and temporary UUID are live; state is a separate aligned
            // exclusive output record, even for refusal.
            unsafe {
                commonsafe_created_vault_entry_icon(editor, id.as_bytes().as_ptr(), &mut state)
            },
            1
        );
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(
            // SAFETY: The reader is live, UUID is readable, and state is separate aligned
            // exclusive output; readonly refusal does not invalidate pointers.
            unsafe {
                commonsafe_created_vault_entry_icon(editor, id.as_bytes().as_ptr(), &mut state)
            },
            1
        );
        assert_eq!(
            // SAFETY: The editor, temporary UUID and initialized immutable IconState remain live
            // through the synchronous apply call.
            unsafe {
                commonsafe_created_vault_entry_icon_apply(editor, id.as_bytes().as_ptr(), &state)
            },
            1
        );
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn created_vault_native_entry_fields() -> io::Result<()> {
        use crate::created_model::entry_fields::{exercise_native_fields, FieldState};
        let key = "Synthetic native entry fields";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Selected synthetic entry"), 0);
        let id = with_session_result(editor.session(), |vault| {
            Some(vault.entries().next()?.0.uuid())
        })
        .ok_or_else(|| io::Error::other("Find native field fixture entry"))?;
        exercise_native_fields(
            editor,
            &id,
            commonsafe_created_vault_entry_fields,
            commonsafe_created_vault_email_reveal,
            commonsafe_created_vault_entry_fields_apply,
        )?;
        editor.save()?;
        editor.lock();
        let mut data = FieldState {
            revision: 99,
            favorite: 99,
            email_state: 99,
        };
        assert_eq!(
            // SAFETY: The editor and temporary UUID remain live; data is separate aligned
            // exclusive output storage.
            unsafe {
                commonsafe_created_vault_entry_fields(editor, id.as_bytes().as_ptr(), &mut data)
            },
            1
        );
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(
            // SAFETY: The editor is a live read-only borrow and UUID readable; data is separate
            // aligned exclusive output storage.
            unsafe {
                commonsafe_created_vault_entry_fields(editor, id.as_bytes().as_ptr(), &mut data)
            },
            1
        );
        assert_eq!(
            (data.revision, data.favorite, data.email_state),
            (99, 99, 99)
        );
        Ok(())
    }

    #[test]
    fn app_owned_classification_saves_without_replacing_prior_ciphertext() -> std::io::Result<()> {
        use crate::created_model::classification::{ClassificationEdit, TagText};

        let key = "Synthetic tag workspace";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic entry"), 0);
        let id = with_session_result(editor.session(), |vault| Some(vault.entries().next()?.0))
            .ok_or_else(|| std::io::Error::other("Find classification fixture entry"))?;
        editor.save()?;
        let prior = editor.workspace.load()?;
        let prior_path = test
            .path
            .join(prior.name.to_str().map_err(std::io::Error::other)?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;

        let text = "proof 東京";
        let tag = TagText {
            bytes: text.as_ptr(),
            len: text.len(),
        };
        let edit = ClassificationEdit {
            replace_tags: 1,
            expiry_operation: 4,
            expiry_seconds: -1,
            tags: &tag,
            tag_count: 1,
        };
        // SAFETY: The target editor and temporary UUID are live. The initialized classification
        // edit borrows the live aligned tag record and literal text through return.
        let apply = |target: &CreatedVault| unsafe {
            commonsafe_created_vault_classification_apply(
                target,
                2,
                id.uuid().as_bytes().as_ptr(),
                &edit,
            )
        };
        assert_eq!(apply(editor), 0);
        assert_eq!(apply(&stale), 0);
        editor.save()?;
        let saved = editor.workspace.load()?;
        assert!(stale.save().is_err());
        assert_eq!(editor.workspace.load()?, saved);
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);
        editor.lock();
        assert_eq!(apply(editor), 1);
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(apply(editor), 1);

        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        let persisted = with_session_result(reopened.session(), |vault| {
            let entry = vault.db.entry(id)?;
            Some((
                entry.tags.clone(),
                entry.times.expires,
                entry.times.expiry_unix_seconds(),
            ))
        });
        assert_eq!(persisted, Some((vec![text.to_owned()], Some(false), -1)));
        let old = Vault::open(&fs::read(prior_path)?, key).map_err(|error| {
            std::io::Error::other(format!("Open prior classification fixture: {error:?}"))
        })?;
        assert!(old
            .db
            .entry(id)
            .ok_or_else(|| std::io::Error::other("Locate entry in prior classification fixture"))?
            .tags
            .is_empty());
        Ok(())
    }

    #[test]
    fn app_owned_group_hierarchy_persists_and_rejects_stale_publication() -> std::io::Result<()> {
        use crate::created_model::groups::GroupEdit;

        let key = "Synthetic application hierarchy";
        let mut test = PrivateTestVault::new(key)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic entry"), 0);
        let (root, entry) = with_session_result(editor.session(), |vault| {
            Some((
                vault.db.root().id().uuid().into_bytes(),
                vault.db.iter_all_entries().next()?.id().uuid().into_bytes(),
            ))
        })
        .ok_or_else(|| std::io::Error::other("Find fixture root and entry"))?;
        editor.save()?;
        let prior = editor.workspace.load()?;
        let prior_path = test
            .path
            .join(prior.name.to_str().map_err(std::io::Error::other)?);
        let mut stale = CreatedVault::open_owned(editor.workspace.id(), key)?;

        let group = uuid::Uuid::new_v4().into_bytes();
        let name = "Synthetic group";
        let create = GroupEdit {
            operation: 1,
            id: group,
            parent: root,
            name: name.as_ptr(),
            name_len: name.len(),
        };
        let move_entry = GroupEdit {
            operation: 4,
            id: entry,
            parent: group,
            name: ptr::null(),
            name_len: 0,
        };
        let changes = [create, move_entry];
        // SAFETY: The editor and initialized GroupEdit slice stay live; operation-specific names
        // refer to live static strings or null for moves.
        let apply = |editor: &CreatedVault, edits: &[GroupEdit]| unsafe {
            commonsafe_created_vault_hierarchy_apply(editor, edits.as_ptr(), edits.len())
        };
        assert_eq!(apply(editor, &changes), 0);
        assert_eq!(apply(&stale, &changes[..1]), 0);
        editor.save()?;
        let saved = editor.workspace.load()?;
        assert!(stale.save().is_err());
        assert_eq!(editor.workspace.load()?, saved);
        assert_eq!(fs::read(&prior_path)?, prior.snapshot.bytes);

        type Node = (u32, [u8; 16], Option<[u8; 16]>, Option<[u8; 16]>);
        extern "C" fn collect(
            context: *mut c_void,
            kind: u32,
            id: *const u8,
            parent: *const u8,
            previous: *const u8,
            _name: *const u8,
            _len: usize,
        ) {
            // SAFETY: The synchronous hierarchy visitor receives the exclusive live Vec<Node>
            // context from the test helper.
            let nodes = unsafe { &mut *context.cast::<Vec<Node>>() };
            // SAFETY: Hierarchy callback IDs are null or initialized 16-byte spans for the call;
            // as_ref rejects null and copied ends the borrow.
            let uuid = |pointer: *const u8| unsafe { pointer.cast::<[u8; 16]>().as_ref().copied() };
            if let Some(id) = uuid(id) {
                nodes.push((kind, id, uuid(parent), uuid(previous)));
            }
        }
        // SAFETY: The editor and exclusive live Vec<Node> context are valid through the
        // synchronous visitor, which copies its UUIDs.
        let visit = |editor: &CreatedVault, nodes: &mut Vec<Node>| unsafe {
            commonsafe_created_vault_hierarchy_visit(
                editor,
                (nodes as *mut Vec<Node>).cast(),
                Some(collect),
            )
        };
        let mut nodes = Vec::new();
        editor.lock();
        assert_eq!(visit(editor, &mut nodes), 1);
        assert_ne!(editor.reopen_read_only(key), 0);
        assert_eq!(visit(editor, &mut nodes), 1);
        assert_eq!(apply(editor, &changes), 1);
        assert!(nodes.is_empty());

        let reopened = CreatedVault::open_owned(editor.workspace.id(), key)?;
        assert_eq!(visit(&reopened, &mut nodes), 0);
        assert_eq!(
            nodes,
            vec![
                (1, root, None, None),
                (1, group, Some(root), None),
                (2, entry, Some(group), Some(root)),
            ]
        );
        assert_eq!(fs::read(prior_path)?, prior.snapshot.bytes);
        Ok(())
    }

    #[test]
    fn authored_attachment_saves_and_reopens_without_replacing_prior_copy() -> io::Result<()> {
        use keepass::db::Value;

        let password = "Synthetic attachment workspace";
        let mut test = PrivateTestVault::new(password)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic attachment entry"), 0);
        editor.save()?;
        let previous = editor
            .latest
            .as_ref()
            .ok_or_else(|| io::Error::other("Read original attachment generation"))?;
        let old_path = test
            .path
            .join(previous.name.to_str().map_err(io::Error::other)?);
        let old_bytes = previous.snapshot.bytes.clone();

        let id = with_session_result(editor.session(), |vault| {
            let id = vault.entries().next()?.0;
            let mut entry = vault.db.entry_mut(id)?;
            entry.add_attachment("fixture.bin", Value::protected(vec![0, 7, 255]));
            Some(id)
        })
        .ok_or_else(|| io::Error::other("Add fictional attachment to selected entry"))?;
        editor.save()?;
        let latest = editor
            .latest
            .as_ref()
            .ok_or_else(|| io::Error::other("Read saved attachment generation"))?;
        assert_ne!(
            test.path
                .join(latest.name.to_str().map_err(io::Error::other)?),
            old_path
        );
        assert_eq!(fs::read(&old_path)?, old_bytes);
        assert!(Vault::open(&old_bytes, password)
            .map_err(|error| io::Error::other(format!(
                "Open original attachment snapshot: {error:?}"
            )))?
            .db
            .entry(id)
            .ok_or_else(|| io::Error::other("Find original attachment entry"))?
            .attachments()
            .next()
            .is_none());

        editor.lock();
        let reopened = CreatedVault::open_owned(editor.workspace.id(), password)?;
        assert!(with_session_result(reopened.session(), |vault| {
            let entry = vault.db.entry(id)?;
            let attachment = entry.attachment_by_name("fixture.bin")?;
            assert!(attachment.data.is_protected());
            assert_eq!(attachment.data.get().as_slice(), &[0, 7, 255]);
            assert_eq!(
                attachment
                    .entries(false)
                    .map(|entry| entry.id())
                    .collect::<Vec<_>>(),
                [id]
            );
            Some(())
        })
        .is_some());
        assert_eq!(fs::read(old_path)?, old_bytes);
        Ok(())
    }

    #[test]
    fn authored_attachment_removal_saves_a_sparse_pool_without_changing_the_previous_copy(
    ) -> io::Result<()> {
        use keepass::db::Value;

        let password = "Synthetic sparse attachment pool";
        let mut test = PrivateTestVault::new(password)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic entry"), 0);
        let id = with_session_result(editor.session(), |vault| {
            let id = vault.entries().next()?.0;
            let mut entry = vault.db.entry_mut(id)?;
            assert_eq!(
                entry
                    .add_attachment("removed.bin", Value::unprotected(vec![1]))
                    .id()
                    .id(),
                0
            );
            assert_eq!(
                entry
                    .add_attachment("keep.bin", Value::protected(vec![0, 7, 255]))
                    .id()
                    .id(),
                1
            );
            Some(id)
        })
        .ok_or_else(|| io::Error::other("Seed sparse attachment fixture"))?;
        editor.save()?;
        let previous = editor
            .latest
            .as_ref()
            .ok_or_else(|| io::Error::other("Read prior attachment generation"))?;
        let prior_path = test
            .path
            .join(previous.name.to_str().map_err(io::Error::other)?);
        let prior_bytes = previous.snapshot.bytes.clone();

        assert_eq!(
            with_session(editor.session(), |vault| {
                vault
                    .db
                    .entry_mut(id)?
                    .remove_attachment_by_name("removed.bin");
                Some(())
            }),
            0
        );
        editor.save()?;
        assert_eq!(fs::read(&prior_path)?, prior_bytes);
        editor.lock();
        let mut reopened = CreatedVault::open_owned(editor.workspace.id(), password)?;
        assert!(with_session_result(reopened.session(), |vault| {
            let entry = vault.db.entry(id)?;
            let kept = entry.attachment_by_name("keep.bin")?;
            assert_eq!(kept.id().id(), 0);
            assert!(kept.data.is_protected());
            assert_eq!(kept.data.get().as_slice(), &[0, 7, 255]);
            assert_eq!(kept.entries(true).count(), 1);
            assert!(entry.attachment_by_name("removed.bin").is_none());
            Some(())
        })
        .is_some());
        let acknowledged = reopened.workspace.load()?;
        assert_eq!(
            with_session(reopened.session(), |vault| {
                let mut entry = vault.db.entry_mut(id)?;
                let invalid_history = (*entry).clone();
                // Raw history insertion bypasses attachment bookkeeping.
                entry
                    .history
                    .get_or_insert_with(Default::default)
                    .add_entry(invalid_history);
                Some(())
            }),
            0
        );
        assert!(reopened.save().is_err());
        assert_eq!(reopened.workspace.load()?, acknowledged);
        assert_eq!(fs::read(prior_path)?, prior_bytes);
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn custom_metadata_is_available_only_to_an_unlocked_authored_editor() -> io::Result<()> {
        use crate::created_model::custom::CustomEdit;
        let password = "Synthetic Apple custom string";
        let mut test = PrivateTestVault::new(password)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Synthetic selected entry"), 0);
        let id = with_session_result(editor.session(), |vault| {
            Some(vault.db.iter_all_entries().next()?.id().uuid().into_bytes())
        })
        .ok_or_else(|| io::Error::other("Find custom metadata fixture entry"))?;
        let edit = CustomEdit {
            operation: 1,
            protected_value: 1,
            name: b"Email".as_ptr(),
            name_len: 5,
            argument: b"synthetic@example.invalid".as_ptr(),
            argument_len: b"synthetic@example.invalid".len(),
        };
        assert_eq!(
            // SAFETY: The editor, UUID and initialized custom edit with literal name/argument
            // remain live and immutable for the call.
            unsafe { commonsafe_created_vault_custom_apply(editor, id.as_ptr(), &edit, 1) },
            0
        );
        editor.save()?;
        let mut captured = None;
        extern "C" fn metadata(context: *mut c_void, name: *const u8, len: usize, protect: u32) {
            // SAFETY: The synchronous metadata read passes its exclusive live Option output; the
            // callback does not retain the pointer.
            let output = unsafe { &mut *context.cast::<Option<(Vec<u8>, u32)>>() };
            *output = Some((
                // SAFETY: The metadata callback receives len initialized readable name bytes,
                // copied before the callback returns.
                unsafe { std::slice::from_raw_parts(name, len) }.to_vec(),
                protect,
            ));
        }
        // SAFETY: The editor and UUID remain live; captured is a separate exclusive live stack
        // context for synchronous metadata.
        let read = |editor: &CreatedVault, captured: &mut Option<(Vec<u8>, u32)>| unsafe {
            commonsafe_created_vault_custom_visit(
                editor,
                id.as_ptr(),
                (captured as *mut Option<(Vec<u8>, u32)>).cast(),
                Some(metadata),
            )
        };
        editor.lock();
        assert_eq!(read(editor, &mut captured), 1);
        assert_ne!(
            // SAFETY: The editor is an exclusive live borrow; the password string supplies
            // exactly password.len() readable bytes through reopen.
            unsafe {
                commonsafe_created_vault_reopen_read_only(editor, password.as_ptr(), password.len())
            },
            0
        );
        assert_eq!(read(editor, &mut captured), 1);
        assert_eq!(
            // SAFETY: The editor and ID remain live and the initialized edit contains static
            // name/argument spans even though the session refuses writes.
            unsafe { commonsafe_created_vault_custom_apply(editor, id.as_ptr(), &edit, 1) },
            1
        );
        assert!(captured.is_none());
        assert_ne!(
            // SAFETY: The editor is a live exclusive mutable borrow; the password string is
            // readable for its exact length through resume.
            unsafe {
                commonsafe_created_vault_resume_editing(editor, password.as_ptr(), password.len())
            },
            0
        );
        assert_eq!(read(editor, &mut captured), 0);
        assert_eq!(captured, Some((b"Email".to_vec(), 1)));
        Ok(())
    }

    #[test]
    fn lock_and_wrong_password_end_creation_and_reopen_cannot_save() -> io::Result<()> {
        let password = format!("synthetic-{}", uuid::Uuid::new_v4());
        let mut test = PrivateTestVault::new(&password)?;
        let editor = &mut test.editor;
        let working = editor.session();
        editor.save()?;

        let incorrect = b"incorrect-synthetic";
        assert_eq!(
            // SAFETY: The editor is a live exclusive borrow and incorrect is a valid initialized
            // byte literal through this deliberate refusal call.
            unsafe {
                commonsafe_created_vault_reopen_read_only(
                    editor,
                    incorrect.as_ptr(),
                    incorrect.len(),
                )
            },
            0
        );
        assert_eq!(commonsafe_can_edit(working), 0);
        assert_eq!(editor.add("denied"), 1);
        assert!(editor.save().is_err());

        // SAFETY: The editor is exclusively borrowed and the synthetic password remains readable
        // for its exact byte length.
        let viewer = unsafe {
            commonsafe_created_vault_reopen_read_only(editor, password.as_ptr(), password.len())
        };
        assert_ne!(viewer, 0);
        assert_eq!(commonsafe_can_edit(viewer), 0);
        assert_eq!(editor.add("still denied"), 1);
        assert!(editor.save().is_err());
        editor.lock();
        assert_eq!(editor.session(), 0);
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn live_object_resumes_only_its_latest_unreplaced_snapshot() -> io::Result<()> {
        use super::spreadsheet_import::tests::FixtureResult;
        let password = format!("synthetic-{}", uuid::Uuid::new_v4());
        let mut test = PrivateTestVault::new(&password)?;
        let editor = &mut test.editor;
        assert_eq!(editor.add("Original entry"), 0);
        editor.save()?;
        let original = editor
            .latest
            .as_ref()
            .fixture("Read original resume fixture snapshot")?;
        let original_path = test.path.join(
            original
                .name
                .to_str()
                .fixture("Read original fixture filename")?,
        );
        let original_bytes = original.snapshot.bytes.clone();

        let wrong = b"wrong-synthetic-password";
        assert_eq!(
            // SAFETY: The exclusive editor borrow and fictional wrong-password literal remain
            // valid during the attempted resume.
            unsafe { commonsafe_created_vault_resume_editing(editor, wrong.as_ptr(), wrong.len()) },
            0
        );
        assert_eq!(editor.session(), 0);

        // SAFETY: The live exclusive editor borrow and password slice remain valid through the
        // synchronous resume operation.
        let resume = |editor: &mut CreatedVault| unsafe {
            commonsafe_created_vault_resume_editing(editor, password.as_ptr(), password.len())
        };
        let handle = resume(editor);
        assert_ne!(handle, 0);
        assert_eq!(commonsafe_can_edit(handle), 1);
        assert_eq!(editor.add("Second entry"), 0);
        editor.save()?;
        let newest = editor
            .latest
            .as_ref()
            .fixture("Read latest resume fixture snapshot")?;
        let newest_path = test.path.join(
            newest
                .name
                .to_str()
                .fixture("Read latest fixture filename")?,
        );
        assert_eq!(fs::read(original_path)?, original_bytes);
        let latest_bytes = newest.snapshot.bytes.clone();
        assert!(Vault::open(&latest_bytes, &password)
            .fixture("Read reopened resume fixture")?
            .write_key()
            .is_none());

        // Even byte-identical contents are insufficient when the inode changes.
        let replacement = test.path.join("replacement.kdbx");
        fs::write(&replacement, &latest_bytes)?;
        fs::rename(replacement, &newest_path)?;
        assert_eq!(resume(editor), 0);
        assert_eq!(editor.session(), 0);
        assert!(editor.save().is_err());
        Ok(())
    }

    #[test]
    fn empty_and_non_utf8_passwords_do_not_create_sessions() {
        // SAFETY: Null with zero length is the explicitly supported refusal input; the caller
        // does not expect a handle.
        assert!(unsafe { commonsafe_created_vault_new(ptr::null(), 0) }.is_null());
        // SAFETY: The one-byte temporary array is initialized and readable through the call,
        // deliberately invalid UTF-8.
        assert!(unsafe { commonsafe_created_vault_new([0xff_u8].as_ptr(), 1) }.is_null());
        // SAFETY: The 4097-byte temporary array is initialized and readable through the call,
        // deliberately beyond the size limit.
        assert!(unsafe { commonsafe_created_vault_new([b'a'; 4097].as_ptr(), 4097) }.is_null());
    }

    #[test]
    fn refused_fixture_creation_clears_previous_cleanup_status() {
        let mut cleanup_status = 1;
        // SAFETY: A null password is a supported refusal input. The output is an
        // exclusive byte valid for the whole synchronous call.
        let editor = unsafe {
            commonsafe_created_vault_new_with_cleanup_status(
                ptr::null(),
                0,
                Some(&mut cleanup_status),
            )
        };
        assert!(editor.is_null());
        assert_eq!(cleanup_status, 0);
    }
}

#[cfg(test)]
mod library_tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink, path::PathBuf};

    struct TestLibrary {
        library: Arc<CreatedLibrary>,
        path: PathBuf,
    }

    impl TestLibrary {
        fn new() -> io::Result<Self> {
            let library = Arc::new(CreatedLibrary::new_test()?);
            let id = library
                .test_id()
                .ok_or_else(|| io::Error::other("Missing synthetic library ID"))?;
            let path = PathBuf::from(format!("/private/tmp/commonsafe-library-test.{id}"));
            Ok(Self { library, path })
        }

        fn new_vault(&self, label: &str) -> io::Result<CreatedVault> {
            CreatedVault::new_with(
                || CreatedStore::initialize_in_library(self.library.clone(), label),
                "Synthetic-only test password",
            )
        }
    }

    impl Drop for TestLibrary {
        fn drop(&mut self) {
            crate::report_fixture_cleanup(fs::remove_dir_all(&self.path), module_path!());
        }
    }

    #[test]
    fn application_support_refuses_symlinked_ancestors() -> io::Result<()> {
        let test = TestLibrary::new()?;
        let id = test
            .library
            .test_id()
            .ok_or_else(|| io::Error::other("Missing synthetic library ID"))?;
        let support = test.path.join("Library/Application Support");
        let renamed = test.path.join("actual-support");
        fs::rename(&support, &renamed)?;
        symlink(&renamed, &support)?;
        assert!(CreatedLibrary::open_test(id).is_err());
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn library_only_lists_valid_committed_vaults_by_display_name() -> io::Result<()> {
        let test = TestLibrary::new()?;
        let mut vault = test.new_vault("Shared test")?;
        assert!(test.library.rows()?.is_empty());
        assert_eq!(vault.add("Entry title never listed"), 0);
        vault.save()?;
        let id = vault.workspace.id();
        assert_eq!(test.library.rows()?, vec![(id, "Shared test".to_owned())]);

        let label = vault.workspace.path().join("display-name");
        fs::write(&label, b"private\ninvalid")?;
        assert!(test.library.rows()?.is_empty());
        fs::write(&label, b"Shared test")?;
        let manifest = vault.workspace.path().join("committed-vault");
        fs::write(manifest, b"incomplete")?;
        assert!(test.library.rows()?.is_empty());
        let candidate = CreatedStore::in_library(test.library.clone(), id)?;
        assert!(CreatedVault::open_store(candidate, "Synthetic-only test password").is_err());
        Ok(())
    }

    #[test]
    fn a_foreign_workspace_cannot_be_listed_or_opened_by_link_or_move() -> io::Result<()> {
        let source = TestLibrary::new()?;
        let target = TestLibrary::new()?;
        let mut vault = source.new_vault("Isolated source")?;
        vault.save()?;
        let id = vault.workspace.id();
        let original = vault.workspace.path().to_owned();
        let other = target
            .path
            .join("Library/Application Support/CommonSafe Synthetic Vault Library")
            .join(id.to_string());

        assert!(CreatedStore::in_library(target.library.clone(), id).is_err());
        symlink(&original, &other)?;
        assert!(target.library.rows()?.is_empty());
        assert!(CreatedStore::in_library(target.library.clone(), id).is_err());
        fs::remove_file(&other)?;

        fs::rename(&original, &other)?;
        assert!(target.library.rows()?.is_empty());
        let moved = CreatedStore::in_library(target.library.clone(), id)?;
        assert!(CreatedVault::open_store(moved, "Synthetic-only test password").is_err());
        Ok(())
    }
}
