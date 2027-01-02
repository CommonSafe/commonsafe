//! One-shot separate-copy edit. The ordinary reader never becomes editable.
use crate::{
    source_digest, valid_edit_value, with_session_source_state, BytesVisitor, CancelCheck,
    EntryField, Vault, VaultParseFailure, MAX_EDIT_BYTES, OPEN_BUDGET,
};
use keepass::{
    db::{fields, EntryId},
    Database, DatabaseKey,
};
use std::{
    ffi::c_void,
    sync::{atomic::Ordering, TryLockError},
    thread,
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
pub enum CopyEditError {
    Cancelled,
    InvalidSource,
    SourceMismatch,
    InvalidEdit,
    Serialization,
    VerificationDecode,
    VerificationMismatch,
}

impl From<VaultParseFailure> for CopyEditError {
    fn from(cause: VaultParseFailure) -> Self {
        match cause {
            VaultParseFailure::Cancelled => Self::Cancelled,
            _ => Self::InvalidSource,
        }
    }
}

/// Explicit initial fields for a single new root-group entry in a separate encrypted copy.
/// Borrowed values are not logged or included in a debug representation.
#[derive(Clone, Copy)]
pub struct OrdinaryEntryDraft<'a> {
    pub title: &'a str,
    pub username: &'a str,
    pub url: &'a str,
    pub password: &'a str,
}

impl OrdinaryEntryDraft<'_> {
    fn valid(self) -> bool {
        [
            (EntryField::Title, self.title),
            (EntryField::Username, self.username),
            (EntryField::Url, self.url),
            (EntryField::Password, self.password),
        ]
        .into_iter()
        .all(|(field, value)| valid_edit_value(field, value))
    }
}

impl Vault {
    /// Authenticates the selected supported 4.1 source, applies one explicit field edit,
    /// and returns only verified encrypted bytes for publication as a NEW file.
    /// The caller must bind the source bytes to the ordinary selected session and must not
    /// replace the source or any existing destination. This operation never grants a writer.
    pub fn edit_copy(
        &self,
        source: &[u8],
        password: &str,
        id: EntryId,
        field: EntryField,
        value: &str,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, CopyEditError> {
        if cancelled() {
            return Err(CopyEditError::Cancelled);
        }
        if self.write_key().is_some() || !(1..=4096).contains(&password.len()) {
            return Err(CopyEditError::InvalidSource);
        }
        if self.live_entry(id).is_none()
            || field == EntryField::Notes
            || !valid_edit_value(field, value)
        {
            return Err(CopyEditError::InvalidEdit);
        }
        let (_, copy) = self.mutate_copy(source, password, &mut cancelled, |draft| {
            draft
                .edit_entry(id, field, value)
                .map_err(|cause| match cause {
                    crate::Error::MissingEntry | crate::Error::InvalidEdit => {
                        CopyEditError::InvalidEdit
                    }
                    _ => CopyEditError::InvalidSource,
                })
        })?;
        Ok(copy)
    }

    /// Adds one explicit ordinary entry to a verified separate encrypted copy.
    /// The selected reader stays read-only, and no existing source or destination is replaced.
    pub fn add_entry_copy(
        &self,
        source: &[u8],
        password: &str,
        entry: OrdinaryEntryDraft<'_>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<(EntryId, Vec<u8>), CopyEditError> {
        if cancelled() {
            return Err(CopyEditError::Cancelled);
        }
        if !entry.valid() {
            return Err(CopyEditError::InvalidEdit);
        }
        self.mutate_copy(source, password, &mut cancelled, |draft| {
            let id = EntryId::from_uuid(uuid::Uuid::new_v4());
            let mut root = draft.db.root_mut();
            let mut added = root
                .add_entry_with_id(id)
                .map_err(|_| CopyEditError::InvalidEdit)?;
            added.set_unprotected(fields::TITLE, entry.title);
            added.set_unprotected(fields::USERNAME, entry.username);
            added.set_unprotected(fields::URL, entry.url);
            added.set_protected(fields::PASSWORD, entry.password);
            Ok(id)
        })
    }

    fn mutate_copy<T>(
        &self,
        source: &[u8],
        password: &str,
        mut cancelled: impl FnMut() -> bool,
        mutate: impl FnOnce(&mut Self) -> Result<T, CopyEditError>,
    ) -> Result<(T, Vec<u8>), CopyEditError> {
        if cancelled() {
            return Err(CopyEditError::Cancelled);
        }
        if self.write_key().is_some() || !(1..=4096).contains(&password.len()) {
            return Err(CopyEditError::InvalidSource);
        }
        let key = DatabaseKey::new().with_password(password);
        let db = Self::parse_bounded_with_cause(source, key.clone(), &mut cancelled, true)?;
        // Immediately put every decrypted model under Vault's wiping Drop, including mismatch paths.
        let mut draft = Self::copy_model(db, Some(key.clone()));
        if self.db != draft.db {
            return Err(CopyEditError::SourceMismatch);
        }
        // Only this stack-owned model receives a write key; never register it as a session.
        let result = mutate(&mut draft)?;
        let output = {
            let _permit = loop {
                if cancelled() {
                    return Err(CopyEditError::Cancelled);
                }
                match OPEN_BUDGET.try_lock() {
                    Ok(permit) => break permit,
                    Err(TryLockError::Poisoned(poison)) => break poison.into_inner(),
                    Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(5)),
                }
            };
            draft
                .save_snapshot_with_cause()
                .map_err(|cause| match cause {
                    crate::VaultSaveFailure::ReadOnly
                    | crate::VaultSaveFailure::UnsupportedVersion => CopyEditError::InvalidSource,
                    _ => CopyEditError::Serialization,
                })?
        };
        let reopened = Self::parse_bounded_with_cause(&output, key, &mut cancelled, true).map_err(
            |cause| match cause {
                VaultParseFailure::Cancelled => CopyEditError::Cancelled,
                _ => CopyEditError::VerificationDecode,
            },
        )?;
        let reopened = Self::copy_model(reopened, None);
        if cancelled() {
            return Err(CopyEditError::Cancelled);
        }
        if reopened.db != draft.db {
            return Err(CopyEditError::VerificationMismatch);
        }
        Ok((result, output))
    }

    fn copy_model(db: Database, save_key: Option<DatabaseKey>) -> Self {
        Self {
            db,
            save_key,
            #[cfg(any(
                all(target_os = "macos", feature = "synthetic-editor"),
                all(target_os = "ios", feature = "mobile-created-vault"),
                feature = "windows-created-draft"
            ))]
            app_owned_revision: None,
        }
    }
}

/// Authenticated, exact-source-bound one-shot separate-copy edit.
///
/// # Safety
/// For accepted lengths, all nonempty inputs point to complete immutable initialized spans
/// in one allocation through the synchronous call. id16 points to exactly 16 readable bytes.
/// A zero-length value may be null. Both callbacks follow the ordinary visit contract, return
/// normally and must not re-enter the ABI. The caller discards any callback data on nonzero
/// return or when the native selection/session changed before publishing a new file.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_edit_copy(
    session: u64,
    source: *const u8,
    source_len: usize,
    password: *const u8,
    password_len: usize,
    id16: *const u8,
    field: u32,
    value: *const u8,
    value_len: usize,
    cancel_context: *mut c_void,
    check: Option<CancelCheck>,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let Some(receive) = receive else { return 1 };
    let field = match field {
        1 => EntryField::Title,
        2 => EntryField::Username,
        3 => EntryField::Url,
        4 => EntryField::Password,
        _ => return 1,
    };
    if source.is_null()
        || source_len == 0
        || source_len > crate::commonsafe_max_database_bytes()
        || password.is_null()
        || !(1..=4096).contains(&password_len)
        || id16.is_null()
        || value_len > MAX_EDIT_BYTES
        || (value.is_null() && value_len != 0)
    {
        return 1;
    }
    let result = with_session_source_state(session, |vault, closing, digest| {
        let cancelled = || {
            closing.load(Ordering::Acquire) || check.is_some_and(|probe| probe(cancel_context) != 0)
        };
        if cancelled() {
            return None;
        }
        // SAFETY: The nonempty source is bounded, non-null and immutable under the caller contract.
        let source = unsafe { std::slice::from_raw_parts(source, source_len) };
        if digest != Some(source_digest(source)) || cancelled() {
            return None;
        }
        // SAFETY: The nonempty password is bounded, non-null and immutable for this call.
        let secret = unsafe { std::slice::from_raw_parts(password, password_len) };
        let password = std::str::from_utf8(secret).ok()?;
        // SAFETY: The caller guarantees a readable 16-byte UUID; the byte array is alignment one.
        let id = unsafe { id16.cast::<[u8; 16]>().read() };
        let id = EntryId::from_uuid(uuid::Uuid::from_bytes(id));
        let value = if value_len == 0 {
            ""
        } else {
            // SAFETY: Nonempty value length and null have been checked; the caller owns the span.
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(value, value_len) }).ok()?
        };
        let copy = vault
            .edit_copy(source, password, id, field, value, cancelled)
            .ok()?;
        if cancelled() {
            return None;
        }
        receive(context, copy.as_ptr(), copy.len());
        (!cancelled()).then_some(())
    });
    i32::from(result.is_none())
}

/// Caller-owned UTF-8 span, borrowed for the ordinary Add Entry ABI call only.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OrdinaryUtf8Input {
    pub data: *const u8,
    pub length: usize,
}

impl OrdinaryUtf8Input {
    // SAFETY: Caller keeps the accepted nonempty immutable initialized span live.
    unsafe fn text(&self) -> Option<&str> {
        if self.length > MAX_EDIT_BYTES || (self.data.is_null() && self.length != 0) {
            return None;
        }
        if self.length == 0 {
            return Some("");
        }
        // SAFETY: The C caller guarantees the verified bounded length and immutable lifetime.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, self.length) }).ok()
    }
}

/// Four explicit entry fields; no existing entry can be overwritten by this operation.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OrdinaryEntryDraftInput {
    pub title: OrdinaryUtf8Input,
    pub username: OrdinaryUtf8Input,
    pub url: OrdinaryUtf8Input,
    pub password: OrdinaryUtf8Input,
}

/// Authenticated exact-source ordinary Add Entry, returning only verified separate-copy ciphertext.
///
/// # Safety
/// The source and master-password spans are initialized and immutable for the whole call.
/// `draft` points to one initialized properly aligned input structure; its accepted nonempty UTF-8
/// spans are initialized and immutable in distinct or read-only shared storage for this call.
/// Empty fields may have null spans. Callbacks follow the normal non-reentrant visit contract;
/// discard received ciphertext on nonzero status or changed native session before publication.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_add_entry_copy(
    session: u64,
    source: *const u8,
    source_len: usize,
    password: *const u8,
    password_len: usize,
    draft: *const OrdinaryEntryDraftInput,
    cancel_context: *mut c_void,
    check: Option<CancelCheck>,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let Some(receive) = receive else { return 1 };
    if source.is_null()
        || source_len == 0
        || source_len > crate::commonsafe_max_database_bytes()
        || password.is_null()
        || !(1..=4096).contains(&password_len)
        || draft.is_null()
    {
        return 1;
    }
    let result = with_session_source_state(session, |vault, closing, digest| {
        let cancelled = || {
            closing.load(Ordering::Acquire) || check.is_some_and(|probe| probe(cancel_context) != 0)
        };
        if cancelled() {
            return None;
        }
        // SAFETY: Accepted nonempty source span is immutable under the caller contract.
        let source = unsafe { std::slice::from_raw_parts(source, source_len) };
        if digest != Some(source_digest(source)) || cancelled() {
            return None;
        }
        // SAFETY: Accepted master password span and input struct are live under the caller contract.
        let password =
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(password, password_len) })
                .ok()?;
        // SAFETY: The caller supplies a readable, properly aligned initialized draft for this call.
        let input = unsafe { draft.read() };
        // SAFETY: The helper bounds the title span; caller guarantees immutable storage.
        let title = unsafe { input.title.text() }?;
        // SAFETY: The helper bounds the username span; caller guarantees immutable storage.
        let username = unsafe { input.username.text() }?;
        // SAFETY: The helper bounds the URL span; caller guarantees immutable storage.
        let url = unsafe { input.url.text() }?;
        // SAFETY: The helper bounds the entry password span; caller guarantees immutable storage.
        let entry_password = unsafe { input.password.text() }?;
        let entry = OrdinaryEntryDraft {
            title,
            username,
            url,
            password: entry_password,
        };
        let (_, bytes) = vault
            .add_entry_copy(source, password, entry, cancelled)
            .ok()?;
        if cancelled() {
            return None;
        }
        receive(context, bytes.as_ptr(), bytes.len());
        (!cancelled()).then_some(())
    });
    i32::from(result.is_none())
}
