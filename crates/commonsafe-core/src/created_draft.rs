//! Experimental Windows authoring. The NTFS adapter may reopen an authenticated
//! snapshot after its native store has verified app origin and generation.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use crate::{
    commonsafe_lock,
    created_model::{add, create, delete, input, open_authored, seal},
    register_session, with_session_result, with_session_state, VisitScope, VISITING,
};
use keepass::db::EntryId;
use std::{ffi::c_void, panic::catch_unwind, ptr};

const MAX_SNAPSHOT_BYTES: usize = 1024 * 1024;
type Cancel = Option<extern "C" fn(*mut c_void) -> i32>;

pub struct DraftEditor(u64);

impl Drop for DraftEditor {
    fn drop(&mut self) {
        commonsafe_lock(self.0);
    }
}

pub struct DraftSnapshot(Vec<u8>);

fn owned<T>(operation: impl FnOnce() -> Option<T> + std::panic::UnwindSafe) -> *mut T {
    if VISITING.get() {
        return ptr::null_mut();
    }
    catch_unwind(operation)
        .ok()
        .flatten()
        .map_or(ptr::null_mut(), |value| Box::into_raw(Box::new(value)))
}

fn cancellation_requested(check: Cancel, context: *mut c_void) -> bool {
    let Some(check) = check else { return false };
    // Sealing may already run inside a live session visit. Preserve its guard.
    if VISITING.get() {
        return check(context) != 0;
    }
    VISITING.set(true);
    let _scope = VisitScope;
    check(context) != 0
}

/// # Safety
/// A non-null password points to length initialized immutable bytes for this call. The
/// returned non-null handle is owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_create(
    password: *const u8,
    length: usize,
) -> *mut DraftEditor {
    owned(|| {
        // SAFETY: The input helper checks null, UTF-8 and bounds; the caller guarantees the
        // readable span for this call.
        let password = unsafe { input(password, length) }?;
        register_session(create(password).ok()?).map(DraftEditor)
    })
}

/// # Safety
/// A live snapshot is immutably borrowed for the call. Non-null password bytes remain
/// initialized and readable for length. An optional cancel callback uses a live context,
/// returns normally, and cannot reenter the ABI or wait for this operation. The returned
/// handle is owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_open(
    snapshot: &DraftSnapshot,
    password: *const u8,
    length: usize,
    context: *mut c_void,
    cancel: Cancel,
) -> *mut DraftEditor {
    owned(|| {
        let cancelled = || cancellation_requested(cancel, context);
        if cancelled() {
            return None;
        }
        // SAFETY: The caller keeps the bounded password span readable until the synchronous open
        // finishes.
        let password = unsafe { input(password, length) }?;
        let vault = open_authored(&snapshot.0, password, cancelled)?;
        if cancelled() {
            return None;
        }
        register_session(vault).map(DraftEditor)
    })
}

// Trusted caller only: native storage must verify app ownership, record identity
// and the complete generation chain before passing the exact snapshot bytes.
#[cfg(feature = "windows-ntfs-fixture")]
/// # Safety
/// Non-null bytes and password refer to immutable initialized spans of size and length for the
/// full call. The cancel callback uses a live context, returns normally, and does not reenter
/// or wait on the operation. Native storage must separately authenticate origin and
/// generation.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_ntfs_fixture_open_authored(
    bytes: *const u8,
    size: usize,
    password: *const u8,
    length: usize,
    context: *mut c_void,
    cancel: Cancel,
) -> *mut DraftEditor {
    owned(|| {
        let cancelled = || cancellation_requested(cancel, context);
        if bytes.is_null() || !(1..=MAX_SNAPSHOT_BYTES).contains(&size) || cancelled() {
            return None;
        }
        // SAFETY: The preceding checks reject null and bound the size; the caller guarantees a
        // single readable allocation.
        let snapshot = unsafe { std::slice::from_raw_parts(bytes, size) };
        // SAFETY: The caller keeps the password span immutable through the synchronous open.
        let password = unsafe { input(password, length) }?;
        let vault = open_authored(snapshot, password, cancelled)?;
        if cancelled() {
            return None;
        }
        register_session(vault).map(DraftEditor)
    })
}

#[no_mangle]
pub extern "C" fn commonsafe_draft_save(
    editor: &DraftEditor,
    context: *mut c_void,
    cancel: Cancel,
) -> *mut DraftSnapshot {
    owned(|| {
        let cancelled = || cancellation_requested(cancel, context);
        if cancelled() {
            return None;
        }
        // The session helper releases the registry mutex before acquiring this
        // vault's guard. Keep that guard through sealing so locking waits for
        // all temporary plaintext and key material to be dropped.
        with_session_state(editor.0, |vault, closing| {
            let stopped = || {
                closing.load(std::sync::atomic::Ordering::Acquire)
                    || cancelled()
                    || closing.load(std::sync::atomic::Ordering::Acquire)
            };
            let ciphertext = seal(vault, stopped)?;
            (ciphertext.len() <= MAX_SNAPSHOT_BYTES && !stopped())
                .then_some(DraftSnapshot(ciphertext))
        })
    })
}

#[no_mangle]
pub extern "C" fn commonsafe_draft_session(editor: &DraftEditor) -> u64 {
    editor.0
}

/// # Safety
/// The editor is live for this call. A non-null title points to length initialized immutable
/// bytes until return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_add(
    editor: &DraftEditor,
    title: *const u8,
    length: usize,
) -> i32 {
    // SAFETY: The caller guarantees the input span. The helper rejects null, excessive length and
    // invalid UTF-8.
    unsafe { input(title, length) }.map_or(1, |title| add(editor.0, title))
}

/// # Safety
/// The editor is live. The non-null ID addresses 16 initialized bytes. Each non-null field
/// pointer addresses its declared immutable byte length for the complete call, disjoint from
/// mutable vault storage. A null replacement with zero length means unchanged.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_edit_fields(
    editor: &DraftEditor,
    id: *const u8,
    username: *const u8,
    username_len: usize,
    url: *const u8,
    url_len: usize,
    notes: *const u8,
    notes_len: usize,
    replacement: *const u8,
    replacement_len: usize,
) -> i32 {
    use crate::EntryField;
    if id.is_null() || (replacement.is_null() && replacement_len != 0) {
        return 1;
    }
    let value = |bytes, len| {
        if len == 0 {
            Some("")
        } else {
            // SAFETY: Each non-empty field spans len readable bytes per caller contract; input
            // checks null, bounds and UTF-8.
            unsafe { input(bytes, len) }
        }
    };
    let (Some(username), Some(url), Some(notes), Some(password)) = (
        value(username, username_len),
        value(url, url_len),
        value(notes, notes_len),
        value(replacement, replacement_len),
    ) else {
        return 1;
    };
    let fields = [
        (EntryField::Username, username),
        (EntryField::Url, url),
        (EntryField::Notes, notes),
        (EntryField::Password, password),
    ];
    let count = if replacement.is_null() { 3 } else { 4 };
    // SAFETY: The ID was checked non-null; the caller supplies 16 initialized bytes (alignment
    // one).
    let id = EntryId::from_uuid(uuid::Uuid::from_bytes(unsafe {
        id.cast::<[u8; 16]>().read()
    }));
    with_session_result(editor.0, |vault| {
        vault.edit_fields(id, fields.get(..count)?).ok()
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// The editor is live. A non-null ID addresses 16 readable bytes. The callback context is
/// valid, borrowed notes bytes are provisional until success and valid only inside the
/// synchronous visitor, which must not reenter or wait on the ABI.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_notes(
    editor: &DraftEditor,
    id: *const u8,
    context: *mut c_void,
    visit: Option<crate::BytesVisitor>,
) -> i32 {
    // SAFETY: Forwards the UUID and callback under the documented live-borrow contract.
    unsafe { crate::created_model::visit_notes(editor.0, id, context, visit) }
}

/// # Safety
/// A live editor and non-null ID of 16 initialized bytes are required. Non-null URI spans
/// length immutable bytes until return. Null URI with length zero removes the TOTP setting.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_edit_totp(
    editor: &DraftEditor,
    id: *const u8,
    uri: *const u8,
    length: usize,
) -> i32 {
    // SAFETY: The lower-level helper validates scope and URI; all input spans follow the caller
    // contract.
    unsafe { crate::created_model::edit_totp(editor.0, id, uri, length) }
}

/// # Safety
/// A non-null ID addresses 16 initialized bytes. The editor and callback context remain live;
/// callback metadata is borrowed only during the call and provisional until success. The
/// callback returns normally without reentry or session-dependent waits.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_custom_visit(
    editor: &DraftEditor,
    id: *const u8,
    context: *mut c_void,
    receive: Option<crate::created_model::custom::NameVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The UUID span and synchronous callback borrow satisfy the custom-field visitor
    // contract.
    unsafe { crate::created_model::custom::visit(handle, id, context, receive) }
}

/// # Safety
/// A non-null ID addresses 16 initialized bytes; non-null name spans length immutable bytes.
/// The editor and callback context remain live. Protected output is provisional until success
/// and only borrowed during the synchronous callback, which must not reenter or wait on the
/// session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_custom_reveal(
    editor: &DraftEditor,
    id: *const u8,
    name: *const u8,
    length: usize,
    context: *mut c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: Forwards the caller-guaranteed UUID/name spans and nonreentrant callback.
    unsafe { crate::created_model::custom::reveal(handle, id, name, length, context, receive) }
}

/// # Safety
/// A non-null ID addresses 16 initialized bytes. Non-null changes is an aligned initialized
/// array of count CustomEdit records in one allocation, including operation-specific
/// name/value spans, readable and immutable for the full call and separate from mutable
/// session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_custom_apply(
    editor: &DraftEditor,
    id: *const u8,
    changes: *const crate::created_model::custom::CustomEdit,
    count: usize,
) -> i32 {
    let handle = editor.0;
    // SAFETY: Forwards the documented UUID and array/payload span contracts to the validating
    // helper.
    unsafe { crate::created_model::custom::apply(handle, id, changes, count) }
}

/// # Safety
/// A non-null editor points to a live aligned DraftEditor. A non-null ID spans 16 initialized
/// bytes; output is aligned exclusively writable FieldState storage separate from inputs and
/// session state. All spans remain valid until return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_entry_fields(
    editor: *const DraftEditor,
    id: *const u8,
    output: *mut crate::created_model::entry_fields::FieldState,
) -> i32 {
    // SAFETY: The caller retains the live editor and as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let handle = editor.0;
    // SAFETY: The UUID and exclusive, separate output storage follow the state ABI contract.
    unsafe { crate::created_model::entry_fields::state_abi(handle, id, output) }
}

/// # Safety
/// A non-null editor is a live aligned DraftEditor and non-null ID spans 16 initialized bytes.
/// Callback context is valid during the synchronous call; email bytes are borrowed only during
/// callback and provisional until success. No reentry or waiting on this session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_email_reveal(
    editor: *const DraftEditor,
    id: *const u8,
    revision: u64,
    context: *mut c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    // SAFETY: The caller retains the live editor; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let handle = editor.0;
    // SAFETY: The UUID and callback satisfy the synchronous reveal contract.
    unsafe {
        crate::created_model::entry_fields::reveal_abi(handle, id, revision, context, receive)
    }
}

/// # Safety
/// A non-null editor is a live aligned DraftEditor; non-null ID spans 16 readable bytes. A
/// non-null edit is an aligned initialized FieldEdit, including any email span, immutable and
/// readable through return; neither input aliases mutable session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_entry_fields_apply(
    editor: *const DraftEditor,
    id: *const u8,
    edit: *const crate::created_model::entry_fields::FieldEdit,
) -> i32 {
    // SAFETY: Caller guarantees editor lifetime and alignment; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let handle = editor.0;
    // SAFETY: UUID, edit record and nested email span satisfy the field-edit ABI contract.
    unsafe { crate::created_model::entry_fields::apply_abi(handle, id, edit) }
}

/// # Safety
/// A non-null editor is a live aligned DraftEditor. The ID spans 16 initialized bytes when
/// non-null; non-null output is exclusively writable aligned IconState storage separate from
/// inputs and session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_entry_icon(
    editor: *const DraftEditor,
    id: *const u8,
    output: *mut crate::created_model::icons::IconState,
) -> i32 {
    // SAFETY: The live shared editor is guaranteed by the caller; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let handle = editor.0;
    // SAFETY: The UUID span and exclusive, separate output satisfy the icon-state ABI.
    unsafe { crate::created_model::icons::state_abi(handle, id, output) }
}

/// # Safety
/// A non-null editor is a live aligned DraftEditor. Non-null ID spans 16 initialized bytes.
/// Non-null edit points to an aligned initialized IconState, immutable for the full call.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_entry_icon_apply(
    editor: *const DraftEditor,
    id: *const u8,
    edit: *const crate::created_model::icons::IconState,
) -> i32 {
    // SAFETY: The caller keeps the aligned editor valid for the complete call; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let handle = editor.0;
    // SAFETY: Forwards the UUID and initialized immutable icon-edit record.
    unsafe { crate::created_model::icons::apply_abi(handle, id, edit) }
}

/// Visits existing icon IDs under the editing session's callback guard.
///
/// # Safety
/// A non-null editor must be a live, aligned DraftEditor kept open throughout the call.
/// The visitor must use a live context, borrow the UUID only for the synchronous callback,
/// and return normally without reentering this ABI or waiting on work that needs the session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_custom_icon_visit(
    editor: *const DraftEditor,
    context: *mut std::ffi::c_void,
    receive: Option<crate::created_model::icons::IconVisitor>,
) -> i32 {
    // SAFETY: The caller keeps the initialized editor alive; as_ref rejects null.
    let Some(editor) = (unsafe { editor.as_ref() }) else {
        return 1;
    };
    let handle = editor.0;
    crate::created_model::icons::visit_abi(handle, context, receive)
}

/// # Safety
/// A non-null ID spans 16 initialized bytes; the editor and callback context are live.
/// Metadata spans are borrowed only during synchronous callback and provisional until success.
/// Callback must return normally without reentry or waiting on session-dependent work.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_attachment_visit(
    editor: &DraftEditor,
    id: *const u8,
    context: *mut c_void,
    receive: Option<crate::created_model::attachments::MetadataVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: Forwards the UUID and synchronous metadata callback under its borrow contract.
    unsafe { crate::created_model::attachments::visit(handle, id, context, receive) }
}

/// # Safety
/// A non-null ID spans 16 initialized bytes and non-null name spans name_len immutable bytes.
/// Editor and context remain live; attachment bytes are borrowed only during callback and
/// provisional until success. The callback cannot reenter or wait on the session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_attachment_read(
    editor: &DraftEditor,
    id: *const u8,
    name: *const u8,
    name_len: usize,
    context: *mut c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller guarantees the UUID/name spans and nonreentrant, synchronous visitor.
    unsafe { crate::created_model::attachments::read(handle, id, name, name_len, context, receive) }
}

/// # Safety
/// A non-null ID spans 16 initialized bytes. Non-null changes is an aligned array of count
/// initialized AttachmentEdit records in one allocation, with operation-specific name/data
/// spans immutable and readable through return, separate from mutable session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_attachment_apply(
    editor: &DraftEditor,
    id: *const u8,
    changes: *const crate::created_model::attachments::AttachmentEdit,
    count: usize,
) -> i32 {
    let handle = editor.0;
    // SAFETY: Forwards the caller-guaranteed UUID, edit array and nested payload spans.
    unsafe { crate::created_model::attachments::apply(handle, id, changes, count) }
}

/// # Safety
/// Editor and context remain live until return. Node identifiers and names are borrowed only
/// during the synchronous callback; output is provisional until success. The callback returns
/// normally, without reentry or waiting on this session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_hierarchy_visit(
    editor: &DraftEditor,
    context: *mut c_void,
    receive: Option<crate::created_model::groups::NodeVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller provides a live context and a visitor with synchronous, nonreentrant
    // semantics.
    unsafe { crate::created_model::groups::visit(handle, context, receive) }
}

/// # Safety
/// Non-null changes points to an aligned, initialized array of count GroupEdit records in one
/// allocation. Name spans for operations that use them stay immutable and readable for their
/// specified lengths until return. No input aliases mutable session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_hierarchy_apply(
    editor: &DraftEditor,
    changes: *const crate::created_model::groups::GroupEdit,
    count: usize,
) -> i32 {
    let handle = editor.0;
    // SAFETY: Forwards the caller-guaranteed edit array and its operation-specific name spans.
    unsafe { crate::created_model::groups::apply(handle, changes, count) }
}

/// # Safety
/// The non-null ID spans 16 initialized bytes. Context remains valid for the synchronous
/// visitors; tag and source UUID bytes are borrowed only inside the callback. Callbacks
/// return normally without reentry or waiting on the session; results are provisional until
/// success.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_classification_visit(
    editor: &DraftEditor,
    kind: u32,
    id: *const u8,
    context: *mut c_void,
    tag: Option<crate::created_model::classification::TagVisitor>,
    expiry: Option<crate::created_model::classification::ExpiryVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: Forwards the UUID and live callback context; tag/expiry visitors borrow no data
    // past return.
    unsafe { crate::created_model::classification::visit(handle, kind, id, context, tag, expiry) }
}

/// # Safety
/// The non-null ID spans 16 initialized bytes and a non-null edit is an aligned initialized
/// ClassificationEdit. When tag replacement is requested, its non-null tags points to an
/// aligned initialized tag_count array of TagText with valid immutable byte spans of each len
/// until return. All inputs are separate from mutable session state.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_classification_apply(
    editor: &DraftEditor,
    kind: u32,
    id: *const u8,
    edit: *const crate::created_model::classification::ClassificationEdit,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The UUID, classification record, optional tag array and each text span satisfy the
    // input contract.
    unsafe { crate::created_model::classification::apply(handle, kind, id, edit) }
}

/// # Safety
/// Non-null ID spans 16 initialized bytes. The callback context is valid until return and the
/// visitor returns normally without reentering or waiting on the session. Output is
/// provisional until success.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_history_visit(
    editor: &DraftEditor,
    id: *const u8,
    context: *mut c_void,
    visitor: Option<crate::created_model::history::HistoryVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller guarantees the UUID and synchronous callback context.
    unsafe { crate::created_model::history::visit(handle, id, context, visitor) }
}

/// # Safety
/// Non-null ID spans 16 initialized bytes for the complete call, separate from mutable
/// session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_history_snapshot(
    editor: &DraftEditor,
    id: *const u8,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller provides the readable UUID span; the history helper validates its
    // session and entry.
    unsafe { crate::created_model::history::snapshot(handle, id) }
}

/// # Safety
/// Non-null ID spans 16 initialized bytes. Context remains live for both callbacks;
/// HistoryUsage is borrowed only during the synchronous usage callback. Both callbacks return
/// normally without reentry or waiting on the session. Output is provisional until success.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_history_inventory(
    editor: &DraftEditor,
    id: *const u8,
    context: *mut c_void,
    usage: Option<crate::created_model::history::UsageVisitor>,
    visitor: Option<crate::created_model::history::HistoryVisitor>,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The UUID and callbacks meet the history inventory contract, including borrowed
    // usage lifetime.
    unsafe { crate::created_model::history::inventory(handle, id, context, usage, visitor) }
}

/// # Safety
/// Non-null selection points to an aligned initialized HistorySelection with all embedded
/// fields readable and immutable throughout the full call, separate from mutable vault
/// storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_history_restore_selected(
    editor: &DraftEditor,
    selection: *const crate::created_model::history::HistorySelection,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller retains the complete selection record; the helper checks session,
    // revision and position.
    unsafe { crate::created_model::history::restore(handle, selection) }
}

/// # Safety
/// Non-null selection points to an aligned initialized HistorySelection with all embedded
/// fields readable and immutable throughout the full call, separate from mutable vault
/// storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_history_remove_selected(
    editor: &DraftEditor,
    selection: *const crate::created_model::history::HistorySelection,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller retains the selection record; the helper validates identity and revision
    // before removal.
    unsafe { crate::created_model::history::remove(handle, selection) }
}

#[no_mangle]
pub extern "C" fn commonsafe_draft_recycle_visit(
    editor: &DraftEditor,
    context: *mut c_void,
    visitor: Option<crate::created_model::recycle::RecycleVisitor>,
) -> i32 {
    let handle = editor.0;
    crate::created_model::recycle::visit(handle, context, visitor)
}

/// # Safety
/// The editor is valid throughout the call and non-null ID points to 16 initialized immutable
/// bytes, disjoint from session storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_recycle_restore(
    editor: &DraftEditor,
    expected_session: u64,
    expected_revision: u64,
    id: *const u8,
) -> i32 {
    let handle = editor.0;
    // SAFETY: The caller supplies the UUID; the helper checks the expected session and revision
    // before relocation.
    unsafe {
        crate::created_model::recycle::restore(handle, expected_session, expected_revision, id)
    }
}

/// # Safety
/// The editor is valid throughout the call; non-null ID points to 16 initialized immutable
/// bytes, separate from mutable vault storage.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_delete(editor: &DraftEditor, id: *const u8) -> i32 {
    if id.is_null() {
        return 1;
    }
    // SAFETY: The caller provides 16 initialized UUID bytes (alignment one); null was rejected.
    let id = EntryId::from_uuid(uuid::Uuid::from_bytes(unsafe {
        id.cast::<[u8; 16]>().read()
    }));
    delete(editor.0, id)
}

/// # Safety
/// A non-null editor is the sole owned pointer returned by a draft create/open function. No
/// live references or calls may remain. The caller must not reuse or free it again after
/// close.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_close(editor: *mut DraftEditor) {
    if !editor.is_null() && !VISITING.get() {
        // SAFETY: The caller transfers sole ownership of a live Rust Box; null and callback reentry
        // were refused.
        drop(unsafe { Box::from_raw(editor) });
    }
}

/// # Safety
/// A non-null snapshot is the sole owned pointer returned by draft save. No live borrows or
/// concurrent calls may remain; do not reuse or free the pointer again.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_draft_snapshot_close(snapshot: *mut DraftSnapshot) {
    if !snapshot.is_null() && !VISITING.get() {
        // SAFETY: The caller transfers sole ownership of the Rust Box; null and callback reentry
        // were refused.
        drop(unsafe { Box::from_raw(snapshot) });
    }
}

// Only the separate headless storage fixture links these two functions.
#[cfg(feature = "windows-ntfs-fixture")]
#[no_mangle]
pub extern "C" fn commonsafe_ntfs_fixture_snapshot(
    snapshot: &DraftSnapshot,
    context: *mut c_void,
    visitor: Option<crate::BytesVisitor>,
) -> i32 {
    if VISITING.get() {
        return 1;
    }
    let Some(visitor) = visitor else { return 1 };
    VISITING.set(true);
    let _scope = VisitScope;
    visitor(context, snapshot.0.as_ptr(), snapshot.0.len());
    0
}

#[cfg(feature = "windows-ntfs-fixture")]
/// # Safety
/// A non-null data pointer covers size initialized immutable bytes in one allocation. Non-null
/// output covers 32 exclusively writable bytes (alignment one), disjoint from data. Both
/// remain valid through return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_ntfs_fixture_digest(
    data: *const u8,
    size: usize,
    output: *mut [u8; 32],
) -> i32 {
    use sha2::{Digest, Sha256};
    if VISITING.get()
        || data.is_null()
        || output.is_null()
        || !(1..=MAX_SNAPSHOT_BYTES + 128).contains(&size)
    {
        return 1;
    }
    // SAFETY: Null and size are checked above; the caller guarantees a single readable allocation.
    let bytes = unsafe { std::slice::from_raw_parts(data, size) };
    let hash: [u8; 32] = Sha256::digest(bytes).into();
    // SAFETY: The caller provides 32 exclusive writable bytes separate from the input; the array
    // has alignment one.
    unsafe { output.write(hash) };
    0
}

#[cfg(test)]
mod tests {
    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn draft_native_entry_icons() -> std::io::Result<()> {
        use crate::created_model::icons::{exercise_native_icons, IconState};
        let key = b"Synthetic draft icons password";
        let title = b"Synthetic icon entry";
        // SAFETY: The byte literal is initialized and readable for exactly key.len() throughout
        // the call.
        let editor = unsafe { commonsafe_draft_create(key.as_ptr(), key.len()) };
        assert!(!editor.is_null());
        // SAFETY: The just-returned non-null editor is exclusively owned and has not been freed
        // or shared.
        let editor = unsafe { Box::from_raw(editor) };
        assert_eq!(
            // SAFETY: The editor is live and the literal title is readable for its exact length
            // until return.
            unsafe { commonsafe_draft_add(&editor, title.as_ptr(), title.len()) },
            0
        );
        let id = with_session_result(editor.0, |vault| Some(vault.entries().next()?.0.uuid()))
            .ok_or_else(|| std::io::Error::other("Find selected draft fixture entry"))?;
        exercise_native_icons(
            &*editor,
            editor.0,
            id,
            commonsafe_draft_entry_icon,
            commonsafe_draft_entry_icon_apply,
            commonsafe_draft_custom_icon_visit,
        )?;
        let ordinary = Vault::open(
            include_bytes!("../../../fixtures/compatibility-rich/pykeepass-rich.kdbx"),
            "commonsafe-corpus",
        )
        .map_err(|error| std::io::Error::other(format!("Open icon fixture: {error:?}")))?;
        let id = ordinary
            .entries()
            .next()
            .ok_or_else(|| std::io::Error::other("Find icon fixture entry"))?
            .0
            .uuid();
        let viewer = DraftEditor(
            register_session(ordinary)
                .ok_or_else(|| std::io::Error::other("Register icon fixture viewer"))?,
        );
        let state = IconState {
            session: viewer.0,
            ..IconState::default()
        };
        assert_eq!(
            // SAFETY: The viewer remains live; the UUID is 16 initialized bytes and state is a
            // live aligned immutable record.
            unsafe { commonsafe_draft_entry_icon_apply(&viewer, id.as_bytes().as_ptr(), &state) },
            1
        );
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn draft_native_entry_fields() -> std::io::Result<()> {
        use crate::created_model::entry_fields::{exercise_native_fields, FieldEdit, FieldState};
        let title = b"Synthetic selected draft";
        let key = b"Synthetic draft fields password";
        // SAFETY: The byte literal is initialized and readable for exactly key.len() throughout
        // the call.
        let editor = unsafe { commonsafe_draft_create(key.as_ptr(), key.len()) };
        assert!(!editor.is_null());
        // SAFETY: The just-returned non-null editor is exclusively owned and has not been freed
        // or shared.
        let editor = unsafe { Box::from_raw(editor) };
        assert_eq!(
            // SAFETY: The editor is live and the literal title is readable for its exact length
            // until return.
            unsafe { commonsafe_draft_add(&editor, title.as_ptr(), title.len()) },
            0
        );
        let id = with_session_result(editor.0, |vault| Some(vault.entries().next()?.0.uuid()))
            .ok_or_else(|| std::io::Error::other("Find selected draft fixture entry"))?;
        exercise_native_fields(
            &*editor,
            &id,
            commonsafe_draft_entry_fields,
            commonsafe_draft_email_reveal,
            commonsafe_draft_entry_fields_apply,
        )?;

        let imported = Vault::open(
            include_bytes!("../../../fixtures/compatibility-rich/pykeepass-rich.kdbx"),
            "commonsafe-corpus",
        )
        .map_err(|error| std::io::Error::other(format!("Open field fixture: {error:?}")))?;
        let id = imported
            .entries()
            .next()
            .ok_or_else(|| std::io::Error::other("Find field fixture entry"))?
            .0
            .uuid();
        let viewer = DraftEditor(
            register_session(imported)
                .ok_or_else(|| std::io::Error::other("Register field fixture viewer"))?,
        );
        let mut data = FieldState {
            revision: 99,
            favorite: 99,
            email_state: 99,
        };
        let edit = FieldEdit {
            revision: 0,
            favorite: 2,
            email_operation: 0,
            email: ptr::null(),
            email_len: 0,
        };
        assert_eq!(
            // SAFETY: The viewer is live, UUID initialized, and data is separate aligned
            // exclusively writable stack storage.
            unsafe { commonsafe_draft_entry_fields(&viewer, id.as_bytes().as_ptr(), &mut data) },
            1
        );
        assert_eq!(
            // SAFETY: The ID and edit are initialized live stack values; the edit has no email
            // payload.
            unsafe { commonsafe_draft_entry_fields_apply(&viewer, id.as_bytes().as_ptr(), &edit) },
            1
        );
        assert_eq!(
            (data.revision, data.favorite, data.email_state),
            (99, 99, 99)
        );
        Ok(())
    }

    use super::*;
    use crate::{commonsafe_can_edit, Vault};

    #[test]
    fn draft_field_edits_validate_as_a_batch_and_keep_protected_values_on_reopen(
    ) -> std::io::Result<()> {
        use keepass::db::fields;
        let key = b"Disposable credential-edit test";
        // SAFETY: The byte literal is initialized and readable for exactly key.len() throughout
        // the call.
        let editor = unsafe { commonsafe_draft_create(key.as_ptr(), key.len()) };
        assert!(!editor.is_null());
        // SAFETY: The just-returned non-null editor is exclusively owned and has not been freed
        // or shared.
        let editor = unsafe { Box::from_raw(editor) };
        let handle = commonsafe_draft_session(&editor);
        assert_eq!(add(handle, "Synthetic fields"), 0);
        let id = with_session_result(handle, |vault| {
            vault.db.iter_all_entries().next().map(|entry| entry.id())
        })
        .ok_or_else(|| std::io::Error::other("Read synthetic draft fixture entry"))?;
        let id_bytes = id.uuid().into_bytes();
        let apply = |editor: &DraftEditor,
                     username: &str,
                     url: &str,
                     notes: &str,
                     password: Option<&str>| {
            let (replacement, size) =
                password.map_or((ptr::null(), 0), |value| (value.as_ptr(), value.len()));
            // SAFETY: All input string slices and the 16-byte ID are live immutable borrows; the
            // optional replacement is null only when its length is zero.
            unsafe {
                commonsafe_draft_edit_fields(
                    editor,
                    id_bytes.as_ptr(),
                    username.as_ptr(),
                    username.len(),
                    url.as_ptr(),
                    url.len(),
                    notes.as_ptr(),
                    notes.len(),
                    replacement,
                    size,
                )
            }
        };
        let notes = "First line\nSecond line ñ";
        let secret = "Synthetic field œ";
        assert_eq!(
            apply(
                &editor,
                "José",
                "https://example.invalid/a",
                notes,
                Some(secret)
            ),
            0
        );
        assert_eq!(
            apply(
                &editor,
                "Never applied",
                "https://example.invalid/b",
                "bad\rline",
                None
            ),
            1
        );
        with_session_result(handle, |vault| {
            let entry = vault.db.entry(id)?;
            let version = entry.historical(0)?;
            assert_eq!(version.get(fields::TITLE), Some("Synthetic fields"));
            assert_eq!(version.get(fields::USERNAME), None);
            assert!(entry.historical(1).is_none());
            Some(())
        })
        .ok_or_else(|| std::io::Error::other("Read expected synthetic draft batch history"))?;
        let snapshot = commonsafe_draft_save(&editor, ptr::null_mut(), None);
        assert!(!snapshot.is_null());
        // SAFETY: The asserted non-null snapshot is the caller-owned Rust allocation from
        // draft_save.
        let snapshot = unsafe { Box::from_raw(snapshot) };
        drop(editor);
        assert_eq!(commonsafe_can_edit(handle), 0);
        // SAFETY: The snapshot is live, key literal is readable, and no callback/context is used.
        let reopened = unsafe {
            commonsafe_draft_open(&snapshot, key.as_ptr(), key.len(), ptr::null_mut(), None)
        };
        assert!(!reopened.is_null());
        // SAFETY: The asserted non-null newly returned draft is exclusively owned.
        let reopened = unsafe { Box::from_raw(reopened) };
        let assert_fields = |password| {
            assert!(with_session_result(reopened.0, |vault| {
                let entry = vault.db.entry(id)?;
                assert_eq!(entry.get(fields::USERNAME), Some("José"));
                assert_eq!(entry.get(fields::URL), Some("https://example.invalid/a"));
                assert_eq!(entry.get(fields::NOTES), Some(notes));
                assert_eq!(entry.get(fields::PASSWORD), Some(password));
                assert!(entry.fields.get(fields::NOTES)?.is_protected());
                assert!(entry.fields.get(fields::PASSWORD)?.is_protected());
                Some(())
            })
            .is_some());
        };
        assert_fields(secret);
        assert_eq!(
            apply(&reopened, "José", "https://example.invalid/a", notes, None),
            0
        );
        assert_fields(secret);
        assert_eq!(
            apply(
                &reopened,
                "José",
                "https://example.invalid/a",
                notes,
                Some("")
            ),
            0
        );
        assert_fields("");
        with_session_result(reopened.0, |vault| {
            let entry = vault.db.entry(id)?;
            assert_eq!(entry.historical(0)?.get_password(), Some(secret));
            assert_eq!(entry.historical(1)?.get_password(), None);
            assert!(entry.historical(2).is_none());
            Some(())
        })
        .ok_or_else(|| std::io::Error::other("Read reopened synthetic draft fixture history"))?;
        Ok(())
    }

    #[test]
    fn lock_waits_for_active_sealing_and_refuses_snapshot() -> std::io::Result<()> {
        use std::{
            sync::mpsc,
            thread,
            time::{Duration, Instant},
        };

        struct Work {
            checks: usize,
            entered: mpsc::Sender<()>,
            resume: mpsc::Receiver<()>,
        }

        extern "C" fn pause(context: *mut c_void) -> i32 {
            // SAFETY: The caller retains this exclusive stack context until the
            // synchronous draft-save call returns; only this worker visits it.
            let work = unsafe { &mut *context.cast::<Work>() };
            work.checks += 1;
            if work.checks == 2
                && (work.entered.send(()).is_err()
                    || work.resume.recv_timeout(Duration::from_secs(10)).is_err())
            {
                return 1;
            }
            0 // No caller cancellation: Rust session revocation must suffice.
        }

        let editor = DraftEditor(
            register_session(create("Synthetic locking draft")?)
                .ok_or_else(|| std::io::Error::other("Register synthetic locking draft"))?,
        );
        let handle = editor.0;
        let session = {
            let sessions = match crate::SESSIONS.lock() {
                Ok(sessions) => sessions,
                Err(_) => {
                    return Err(std::io::Error::other(
                        "Synthetic session registry lock poisoned",
                    ))
                }
            };
            sessions
                .open
                .get(&handle)
                .cloned()
                .ok_or_else(|| std::io::Error::other("Find synthetic draft session"))?
        };
        let (entered_tx, entered_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();
        let (locked_tx, locked_rx) = mpsc::channel();
        thread::scope(|scope| -> std::io::Result<()> {
            let resume_tx = resume_tx;
            let editor_ref = &editor;
            let worker = scope.spawn(move || {
                let mut work = Work {
                    checks: 0,
                    entered: entered_tx,
                    resume: resume_rx,
                };
                let snapshot =
                    commonsafe_draft_save(editor_ref, (&mut work as *mut Work).cast(), Some(pause));
                let returned = !snapshot.is_null();
                // SAFETY: The returned pointer, if non-null, is the sole owned
                // snapshot handle and has not been freed or shared.
                unsafe { commonsafe_draft_snapshot_close(snapshot) };
                returned
            });
            entered_rx
                .recv_timeout(Duration::from_secs(10))
                .map_err(std::io::Error::other)?;
            let locker = scope.spawn(move || {
                commonsafe_lock(handle);
                locked_tx.send(())
            });
            let deadline = Instant::now() + Duration::from_secs(5);
            while !session.closing.load(std::sync::atomic::Ordering::Acquire)
                && Instant::now() < deadline
            {
                thread::yield_now();
            }
            let closing = session.closing.load(std::sync::atomic::Ordering::Acquire);
            let locked_before_resume = locked_rx.recv_timeout(Duration::from_millis(500)).is_ok();
            resume_tx.send(()).map_err(std::io::Error::other)?;
            let returned_snapshot = match worker.join() {
                Ok(snapshot) => snapshot,
                Err(_) => {
                    return Err(std::io::Error::other(
                        "Synthetic draft reader worker panicked",
                    ))
                }
            };
            if !locked_before_resume {
                locked_rx
                    .recv_timeout(Duration::from_secs(10))
                    .map_err(std::io::Error::other)?;
            }
            assert!(closing, "locking worker must reach Rust revocation");
            assert!(
                !locked_before_resume && !returned_snapshot,
                "lock returned before seal ended: {locked_before_resume}; returned snapshot: {returned_snapshot}"
            );
            match locker.join() {
                Ok(result) => result.map_err(std::io::Error::other),
                Err(_) => Err(std::io::Error::other(
                    "Synthetic draft lock worker panicked",
                )),
            }
        })
    }

    #[test]
    fn cancelled_encryption_and_locked_editor_cannot_publish_snapshots() {
        struct Work {
            handle: u64,
            checks: usize,
            callback_reentry_rejected: bool,
        }

        extern "C" fn poll(context: *mut c_void) -> i32 {
            // SAFETY: The enclosing synchronous test call passes a live exclusive Work stack
            // pointer; only this callback accesses it.
            let work = unsafe { &mut *context.cast::<Work>() };
            work.checks += 1;
            work.callback_reentry_rejected = commonsafe_can_edit(work.handle) == 0;
            i32::from(work.checks >= 3)
        }

        let password = b"Disposable draft test";
        // SAFETY: The synthetic password literal remains readable for exactly its byte length.
        let editor = unsafe { commonsafe_draft_create(password.as_ptr(), password.len()) };
        assert!(!editor.is_null());
        // SAFETY: The just-returned non-null editor is exclusively owned and has not been freed
        // or shared.
        let editor = unsafe { Box::from_raw(editor) };
        let handle = commonsafe_draft_session(&editor);
        let mut work = Work {
            handle,
            checks: 0,
            callback_reentry_rejected: false,
        };
        let result = commonsafe_draft_save(&editor, (&mut work as *mut Work).cast(), Some(poll));
        assert!(result.is_null());
        assert_eq!(work.checks, 3);
        assert!(work.callback_reentry_rejected);
        commonsafe_lock(handle);
        assert!(commonsafe_draft_save(&editor, ptr::null_mut(), None).is_null());
    }
}
