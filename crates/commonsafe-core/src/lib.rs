//! Password-only KDBX 4 sessions. Imported writes are limited to audited fixtures.
mod copy_edit;
mod creation;
pub use copy_edit::{
    commonsafe_add_entry_copy, commonsafe_edit_copy, CopyEditError, OrdinaryEntryDraft,
    OrdinaryEntryDraftInput, OrdinaryUtf8Input,
};
#[cfg(any(test, all(target_os = "macos", feature = "synthetic-editor")))]
mod sync;
mod totp;
pub use creation::{commonsafe_create_empty, CreationError};

use keepass::{
    config::DatabaseVersion,
    db::{fields, Entry, EntryId, EntryRef, GroupId, Value},
    Database, DatabaseKey,
};
use std::{
    cell::Cell,
    collections::HashMap,
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex, TryLockError,
    },
    thread,
    time::Duration,
};

#[cfg(any(
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault")
))]
#[doc(hidden)]
pub mod atomic_save;
#[cfg(any(
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault")
))]
mod created_vault;
#[cfg(any(
    test,
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault")
))]
mod redacted_io_error;
#[cfg(any(
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault")
))]
mod redacted_vault_error;
#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
mod synthetic_editor;

#[cfg(feature = "windows-created-draft")]
mod created_draft;
#[cfg(any(
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault"),
    feature = "windows-created-draft"
))]
mod created_model;

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const FIXTURE: &[u8] = include_bytes!("../../../fixtures/interop.kdbx");
pub const DUPLICATES_FIXTURE: &[u8] = include_bytes!("../../../fixtures/duplicates.kdbx");
const MAX_EDIT_BYTES: usize = 4096;
const MAX_QUERY_BYTES: usize = 256;
const MAX_SCANNED_GROUPS: usize = 8192;
const MAX_SCANNED_ENTRIES: usize = 16_384;
const MAX_SCANNED_TITLE_BYTES: usize = 8 * 1024 * 1024;
const MAX_MATCHES: usize = 2048;
const MAX_BROWSE_TEXT_BYTES: usize = 1024 * 1024;
const MAX_BROWSE_FIELD_BYTES: usize = 4096;
const MAX_DETAIL_FIELD_BYTES: usize = 8192;
const MAX_DETAIL_TEXT_BYTES: usize = 12 * 1024;
const MAX_REVEAL_TEXT_BYTES: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum EntryField {
    Title = 1,
    Username = 2,
    Url = 3,
    Password = 4,
    Notes = 5,
}

impl EntryField {
    fn key(self) -> &'static str {
        match self {
            Self::Title => fields::TITLE,
            Self::Username => fields::USERNAME,
            Self::Url => fields::URL,
            Self::Password => fields::PASSWORD,
            Self::Notes => fields::NOTES,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDatabase,
    ReadOnly,
    MissingEntry,
    InvalidEdit,
    Serialization,
}

/// Closed internal parse causes. Do not retain vendor payloads.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum VaultParseFailure {
    Admission,
    Cancelled,
    Input,
    Version,
    Protection,
    Format,
    Other,
}

impl From<keepass::db::DatabaseOpenError> for VaultParseFailure {
    fn from(error: keepass::db::DatabaseOpenError) -> Self {
        use keepass::db::DatabaseOpenError as Vendor;
        match error {
            Vendor::Io(_) | Vendor::UnexpectedEof => Self::Input,
            Vendor::VersionParse(_) | Vendor::UnsupportedVersion => Self::Version,
            Vendor::Key(_) | Vendor::Cryptography(_) => Self::Protection,
            Vendor::Format(_) => Self::Format,
            _ => Self::Other,
        }
    }
}

impl From<VaultParseFailure> for Error {
    fn from(_: VaultParseFailure) -> Self {
        Self::InvalidDatabase
    }
}

/// Closed internal save causes. Vendor errors and their payloads stop here.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum VaultSaveFailure {
    ReadOnly,
    Io,
    Encoding,
    Protection,
    Entropy,
    UnsupportedVersion,
    Other,
}

impl From<keepass::db::DatabaseSaveError> for VaultSaveFailure {
    fn from(error: keepass::db::DatabaseSaveError) -> Self {
        use keepass::db::DatabaseSaveError as Vendor;
        match error {
            Vendor::Io(_) => Self::Io,
            Vendor::Serialization(_) => Self::Encoding,
            Vendor::Key(_) | Vendor::Cryptography(_) => Self::Protection,
            Vendor::Random(_) => Self::Entropy,
            Vendor::UnsupportedVersion => Self::UnsupportedVersion,
            _ => Self::Other,
        }
    }
}

impl From<VaultSaveFailure> for Error {
    fn from(failure: VaultSaveFailure) -> Self {
        match failure {
            VaultSaveFailure::ReadOnly => Self::ReadOnly,
            _ => Self::Serialization,
        }
    }
}

pub struct Vault {
    db: Database,
    save_key: Option<DatabaseKey>,
    #[cfg(any(
        all(target_os = "macos", feature = "synthetic-editor"),
        all(target_os = "ios", feature = "mobile-created-vault"),
        feature = "windows-created-draft"
    ))]
    app_owned_revision: Option<u64>,
}

impl Vault {
    pub fn open(bytes: &[u8], password: &str) -> Result<Self, Error> {
        Self::open_cancellable(bytes, password, || false)
    }

    fn open_cancellable(
        bytes: &[u8],
        password: &str,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, Error> {
        Self::open_cancellable_with_cause(bytes, password, cancelled).map_err(Error::from)
    }

    fn open_cancellable_with_cause(
        bytes: &[u8],
        password: &str,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, VaultParseFailure> {
        if bytes.len() > commonsafe_max_database_bytes() || password.len() > 4096 {
            return Err(VaultParseFailure::Admission);
        }
        let key = DatabaseKey::new().with_password(password);
        let save_key = (bytes == FIXTURE || bytes == DUPLICATES_FIXTURE).then(|| key.clone());
        let db = Self::parse_bounded_with_cause(bytes, key, cancelled, false)?;
        Ok(Self {
            db,
            save_key,
            #[cfg(any(
                all(target_os = "macos", feature = "synthetic-editor"),
                all(target_os = "ios", feature = "mobile-created-vault"),
                feature = "windows-created-draft"
            ))]
            app_owned_revision: None,
        })
    }

    #[cfg(any(
        all(target_os = "macos", feature = "synthetic-editor"),
        all(target_os = "ios", feature = "mobile-created-vault"),
        feature = "windows-created-draft"
    ))]
    fn parse_bounded(
        bytes: &[u8],
        key: DatabaseKey,
        cancelled: impl FnMut() -> bool,
        write_xml: bool,
    ) -> Result<Database, Error> {
        Self::parse_bounded_with_cause(bytes, key, cancelled, write_xml).map_err(Error::from)
    }

    fn parse_bounded_with_cause(
        bytes: &[u8],
        key: DatabaseKey,
        mut cancelled: impl FnMut() -> bool,
        write_xml: bool,
    ) -> Result<Database, VaultParseFailure> {
        if bytes.len() > commonsafe_max_database_bytes() {
            return Err(VaultParseFailure::Admission);
        }
        // Two KeePass signatures followed by a supported little-endian KDBX version.
        if bytes.get(..8) != Some(&[3, 217, 162, 154, 103, 251, 75, 181])
            || !matches!(bytes.get(8..12), Some([0 | 1, 0, 4, 0]))
        {
            return Err(VaultParseFailure::Admission);
        }
        // This unit mutex limits concurrent parses, and holds no state to recover.
        let _open = loop {
            if cancelled() {
                return Err(VaultParseFailure::Cancelled);
            }
            match OPEN_BUDGET.try_lock() {
                Ok(permit) => break permit,
                Err(TryLockError::Poisoned(poison)) => break poison.into_inner(),
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(5)),
            }
        };
        let db = if write_xml {
            Database::parse_kdbx41_for_write(bytes, key, cancelled)
        } else {
            Database::parse_kdbx4_cancellable(bytes, key, cancelled)
        };
        db.map_err(VaultParseFailure::from)
    }

    fn live_entry(&self, id: EntryId) -> Option<EntryRef<'_>> {
        let entry = self.db.entry(id)?;
        group_is_live(&self.db, entry.parent_id()).then_some(entry)
    }

    pub fn entries(&self) -> impl Iterator<Item = (EntryId, String)> + '_ {
        self.db
            .iter_all_entries()
            .filter(|entry| group_is_live(&self.db, entry.parent_id()))
            .map(|entry| (entry.id(), entry.get_title().unwrap_or_default().to_owned()))
    }

    #[deny(clippy::arithmetic_side_effects)]
    fn visit_titles(
        &self,
        query: &str,
        mut cancelled: impl FnMut() -> bool,
        mut visit: impl FnMut(EntryId, &str, &str),
    ) -> Option<()> {
        let query = Zeroizing::new(query.to_lowercase());
        let mut remaining_entries = MAX_SCANNED_ENTRIES;
        let mut remaining_title_bytes = MAX_SCANNED_TITLE_BYTES;
        let mut remaining_matches = MAX_MATCHES;
        let mut remaining_output = MAX_BROWSE_TEXT_BYTES;
        for (index, group) in self.db.iter_all_groups().enumerate() {
            if index == MAX_SCANNED_GROUPS || cancelled() {
                return None;
            }
            if !group_is_live(&self.db, group.id()) {
                continue;
            }
            let mut path = None;
            for entry in group.entries() {
                if cancelled() {
                    return None;
                }
                remaining_entries = remaining_entries.checked_sub(1)?;
                let title = entry.get_title().unwrap_or_default();
                if title.len() > MAX_BROWSE_FIELD_BYTES {
                    return None;
                }
                remaining_title_bytes = remaining_title_bytes.checked_sub(title.len())?;
                if !query.is_empty()
                    && !Zeroizing::new(title.to_lowercase()).contains(query.as_str())
                {
                    continue;
                }
                remaining_matches = remaining_matches.checked_sub(1)?;
                if path.is_none() {
                    let mut names = Zeroizing::new(Vec::<String>::new());
                    let mut available = MAX_BROWSE_FIELD_BYTES.checked_sub(group.name.len())?;
                    names.push(group.name.clone());
                    let mut parent = group.parent().map(|group| group.id());
                    while let Some(ancestor) = parent.and_then(|id| self.db.group(id)) {
                        available = available.checked_sub(3)?.checked_sub(ancestor.name.len())?;
                        names.push(ancestor.name.clone());
                        parent = ancestor.parent().map(|group| group.id());
                    }
                    names.reverse();
                    path = Some(Zeroizing::new(names.join(" / ")));
                }
                let path = path.as_ref()?;
                remaining_output = remaining_output
                    .checked_sub(path.len())?
                    .checked_sub(title.len())?;
                visit(entry.id(), path, title);
            }
        }
        (!cancelled()).then_some(())
    }

    pub fn edit_entry(&mut self, id: EntryId, field: EntryField, value: &str) -> Result<(), Error> {
        self.edit_fields(id, &[(field, value)])
    }

    fn edit_fields(&mut self, id: EntryId, fields: &[(EntryField, &str)]) -> Result<(), Error> {
        self.write_key().ok_or(Error::ReadOnly)?;
        self.live_entry(id).ok_or(Error::MissingEntry)?;
        // CR can be normalized on XML import. Reject it alongside invalid XML characters.
        if fields
            .iter()
            .any(|&(field, value)| !valid_edit_value(field, value))
        {
            return Err(Error::InvalidEdit);
        }

        #[cfg(any(
            all(target_os = "macos", feature = "synthetic-editor"),
            all(target_os = "ios", feature = "mobile-created-vault"),
            feature = "windows-created-draft"
        ))]
        if self.app_owned_revision.is_some() {
            return created_model::history::edit_credentials(self, id, fields);
        }

        let mut entry = self.db.entry_mut(id).ok_or(Error::MissingEntry)?;
        for &(field, value) in fields {
            let key = field.key();
            let protected = matches!(field, EntryField::Password | EntryField::Notes)
                || entry.fields.get(key).is_some_and(Value::is_protected);
            if protected {
                entry.set_protected(key, value);
            } else {
                entry.set_unprotected(key, value);
            }
        }
        Ok(())
    }

    pub fn change_password(&mut self, id: EntryId, value: &str) -> Result<(), Error> {
        self.edit_entry(id, EntryField::Password, value)
    }

    // The existing Rust round-trip interface accepts an explicit output key.
    pub fn serialize(&self, master: &str) -> Result<Vec<u8>, Error> {
        self.write_key().ok_or(Error::ReadOnly)?;
        self.serialize_with_key(DatabaseKey::new().with_password(master))
            .map_err(Error::from)
    }

    fn save_snapshot(&self) -> Result<Vec<u8>, Error> {
        self.save_snapshot_with_cause().map_err(Error::from)
    }

    fn save_snapshot_with_cause(&self) -> Result<Vec<u8>, VaultSaveFailure> {
        self.serialize_with_key(self.write_key().ok_or(VaultSaveFailure::ReadOnly)?.clone())
    }

    fn write_key(&self) -> Option<&DatabaseKey> {
        // keepass 0.17 can read other KDBX 4 versions but only writes 4.1.
        // Imported sessions get a key only for the exact audited fixtures.
        match self.db.config.version {
            DatabaseVersion::KDB4(1) => self.save_key.as_ref(),
            _ => None,
        }
    }

    fn serialize_with_key(&self, key: DatabaseKey) -> Result<Vec<u8>, VaultSaveFailure> {
        let mut bytes = Vec::new();
        self.db.save(&mut bytes, key)?;
        Ok(bytes)
    }
}

fn group_is_live(db: &Database, mut id: GroupId) -> bool {
    let Some(bin) = db.meta.recyclebin_uuid else {
        return true;
    };
    // The KDBX XML depth budget is 48. Bound the walk defensively even if
    // an inconsistent in-memory group graph reaches a read.
    for _ in 0..64 {
        if id.uuid() == bin {
            return false;
        }
        let Some(group) = db.group(id) else {
            return false;
        };
        let Some(parent) = group.parent_id() else {
            return id == db.root().id();
        };
        id = parent;
    }
    false
}

fn valid_edit_value(field: EntryField, value: &str) -> bool {
    value.len() <= MAX_EDIT_BYTES
        && (field != EntryField::Title || !value.trim().is_empty())
        && value.chars().all(|c| {
            matches!(c, '\t' | '\n' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
        })
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.db.wipe_owned_plaintext();
    }
}

struct Session {
    source_digest: Option<[u8; 32]>,
    closing: AtomicBool,
    vault: Mutex<Option<Vault>>,
}

#[derive(Default)]
struct Sessions {
    last: u64,
    open: HashMap<u64, Arc<Session>>,
}
static OPEN_BUDGET: Mutex<()> = Mutex::new(());
static SESSIONS: LazyLock<Mutex<Sessions>> = LazyLock::new(Default::default);

thread_local! {
    static VISITING: Cell<bool> = const { Cell::new(false) };
}

struct VisitScope;

impl Drop for VisitScope {
    fn drop(&mut self) {
        VISITING.set(false);
    }
}

/// Maximum encrypted input size shared by native file readers and the core.
#[no_mangle]
pub extern "C" fn commonsafe_max_database_bytes() -> usize {
    keepass::MAX_KDBX4_FILE_BYTES
}

/// Opens a session. Returns zero on success; a valid output is cleared on failure.
/// # Safety
/// Null or misaligned output is rejected before any write. Otherwise output points
/// to a distinct aligned u64 exclusively writable throughout the call, including
/// synchronous callbacks. Null database, oversized database/password lengths,
/// and null nonempty password are rejected before reading those inputs. Every
/// input span that passes these checks must be initialized and immutable for its
/// stated length in one allocation through the complete call; a zero-length
/// database still requires a non-null valid pointer.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_open(
    database: *const u8,
    database_len: usize,
    password: *const u8,
    password_len: usize,
    session: *mut u64,
) -> i32 {
    // SAFETY: The caller supplies the same readable inputs and distinct writable output required by
    // the delegated ABI; no cancellation callback is installed.
    unsafe {
        commonsafe_open_cancellable(
            database,
            database_len,
            password,
            password_len,
            std::ptr::null_mut(),
            None,
            session,
        )
    }
}

type CancelCheck = extern "C" fn(*mut c_void) -> i32;

/// Opens a vault with a synchronous, optional cancellation probe.
/// # Safety
/// Buffers follow `commonsafe_open` and the probe must follow the callback contract.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_open_cancellable(
    database: *const u8,
    database_len: usize,
    password: *const u8,
    password_len: usize,
    cancel_context: *mut c_void,
    check: Option<CancelCheck>,
    session: *mut u64,
) -> i32 {
    if session.is_null() || !session.is_aligned() {
        return 1;
    }
    // SAFETY: The caller owns the distinct writable u64 for the entire call; the output was also
    // checked for null and alignment.
    unsafe {
        session.write(0);
    }
    if VISITING.get()
        || database.is_null()
        || database_len > commonsafe_max_database_bytes()
        || password_len > 4096
        || (password.is_null() && password_len != 0)
    {
        return 1;
    }
    let result = std::panic::catch_unwind(|| {
        // SAFETY: The caller guarantees a readable database buffer for the complete call; pointer
        // and maximum length were checked above.
        let bytes = unsafe { std::slice::from_raw_parts(database, database_len) };
        let secret = if password_len == 0 {
            &[]
        } else {
            // SAFETY: The caller guarantees the password buffer is readable for the call; this
            // branch is nonempty and null/length were checked.
            unsafe { std::slice::from_raw_parts(password, password_len) }
        };
        VISITING.set(true);
        let _scope = VisitScope;
        let cancelled = || check.is_some_and(|check| check(cancel_context) != 0);
        let vault =
            Vault::open_cancellable(bytes, std::str::from_utf8(secret).ok()?, cancelled).ok()?;
        if cancelled() {
            return None;
        }
        let digest = source_digest(bytes);
        if cancelled() {
            return None;
        }
        register_session_with_source(vault, Some(digest))
    });
    if let Ok(Some(handle)) = result {
        // SAFETY: The handle output remains exclusively writable under the caller's contract,
        // including after the synchronous cancellation probe returns.
        unsafe {
            session.write(handle);
        }
        0
    } else {
        1
    }
}

fn source_digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[cfg(any(
    test,
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault"),
    feature = "windows-created-draft"
))]
fn register_session(vault: Vault) -> Option<u64> {
    register_session_with_source(vault, None)
}

fn register_session_with_source(vault: Vault, source_digest: Option<[u8; 32]>) -> Option<u64> {
    let mut sessions = SESSIONS.lock().ok()?;
    let handle = sessions.last.checked_add(1)?;
    sessions.last = handle;
    sessions.open.insert(
        handle,
        Arc::new(Session {
            source_digest,
            closing: AtomicBool::new(false),
            vault: Mutex::new(Some(vault)),
        }),
    );
    Some(handle)
}

type Visitor = extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize);
type EntryVisitor = extern "C" fn(*mut c_void, *const u8, *const u8, usize, *const u8, usize);
type BytesVisitor = extern "C" fn(*mut c_void, *const u8, usize);

fn with_session(
    session: u64,
    action: impl FnOnce(&mut Vault) -> Option<()> + std::panic::UnwindSafe,
) -> i32 {
    i32::from(with_session_result(session, action).is_none())
}

fn with_session_result<T>(
    session: u64,
    action: impl FnOnce(&mut Vault) -> Option<T> + std::panic::UnwindSafe,
) -> Option<T> {
    with_session_state(session, |vault, _| action(vault))
}

fn with_session_state<T>(
    session: u64,
    action: impl FnOnce(&mut Vault, &AtomicBool) -> Option<T> + std::panic::UnwindSafe,
) -> Option<T> {
    with_session_source_state(session, |vault, closing, _| action(vault, closing))
}

fn with_session_source_state<T>(
    session: u64,
    action: impl FnOnce(&mut Vault, &AtomicBool, Option<[u8; 32]>) -> Option<T> + std::panic::UnwindSafe,
) -> Option<T> {
    if VISITING.get() {
        return None;
    }
    std::panic::catch_unwind(|| {
        let session = Arc::clone(SESSIONS.lock().ok()?.open.get(&session)?);
        if session.closing.load(Ordering::Acquire) {
            return None;
        }
        let mut vault = session.vault.lock().ok()?;
        if session.closing.load(Ordering::Acquire) {
            return None;
        }
        let vault = vault.as_mut()?;
        VISITING.set(true);
        let _scope = VisitScope;
        let result = action(vault, &session.closing, session.source_digest)?;
        // The caller must discard callback output if lock started during the operation.
        (!session.closing.load(Ordering::Acquire)).then_some(result)
    })
    .ok()
    .flatten()
}

/// # Safety
/// A nonzero query length requires a readable buffer for the entire synchronous call.
#[deny(clippy::undocumented_unsafe_blocks)]
unsafe fn visit_matches(
    session: u64,
    query: *const u8,
    query_len: usize,
    cancelled: impl Fn() -> bool + std::panic::UnwindSafe,
    visit: impl FnMut(EntryId, &str, &str) + std::panic::UnwindSafe,
) -> i32 {
    if query_len > MAX_QUERY_BYTES || (query.is_null() && query_len != 0) {
        return 1;
    }
    let result = with_session_state(session, move |vault, closing| {
        let query = if query_len == 0 {
            ""
        } else {
            // SAFETY: This nonempty query is bounded and non-null; the caller of visit_matches
            // guarantees readability until this synchronous call returns.
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(query, query_len) }).ok()?
        };
        vault.visit_titles(
            query,
            || closing.load(Ordering::Acquire) || cancelled(),
            visit,
        )
    });
    i32::from(result.is_none())
}

/// Visits current entry titles and their group breadcrumbs synchronously.
/// Returns zero on success, including when no titles match.
///
/// # Safety
/// A nonempty query must point to a readable buffer for the duration of the
/// call. The callback may use the context and read the path and title only
/// during each invocation. It must return normally without reentering this ABI.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_visit(
    session: u64,
    query: *const u8,
    query_len: usize,
    context: *mut c_void,
    visit: Option<Visitor>,
) -> i32 {
    let Some(visit) = visit else {
        return 1;
    };
    // SAFETY: The caller guarantees query readability and the visitor contract; only borrowed spans
    // valid for this callback invocation are passed.
    unsafe {
        visit_matches(
            session,
            query,
            query_len,
            || false,
            |_, path, title| {
                visit(
                    context,
                    path.as_ptr(),
                    path.len(),
                    title.as_ptr(),
                    title.len(),
                );
            },
        )
    }
}

/// Visits matching current titles with their entry UUID and group breadcrumb.
/// # Safety
/// The query and callback follow the contract of `commonsafe_visit`. The UUID
/// points to 16 readable bytes for the duration of the callback.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_visit_entries(
    session: u64,
    query: *const u8,
    query_len: usize,
    context: *mut c_void,
    visit: Option<EntryVisitor>,
) -> i32 {
    // SAFETY: The caller meets the delegated ABI's query and callback lifetime contracts;
    // cancellation is disabled.
    unsafe {
        commonsafe_visit_entries_cancellable(
            session,
            query,
            query_len,
            context,
            visit,
            std::ptr::null_mut(),
            None,
        )
    }
}

/// Visits matching entries with an optional cancellation probe.
/// # Safety
/// The lookup and both synchronous callbacks follow the documented C ABI contract.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_visit_entries_cancellable(
    session: u64,
    query: *const u8,
    query_len: usize,
    context: *mut c_void,
    visit: Option<EntryVisitor>,
    cancel_context: *mut c_void,
    check: Option<CancelCheck>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    let cancelled = || check.is_some_and(|check| check(cancel_context) != 0);
    // SAFETY: Both callbacks and the query follow the caller contract. IDs, paths and titles are
    // borrowed only while the synchronous visitor runs.
    unsafe {
        visit_matches(session, query, query_len, cancelled, |id, path, title| {
            visit(
                context,
                id.uuid().as_bytes().as_ptr(),
                path.as_ptr(),
                path.len(),
                title.as_ptr(),
                title.len(),
            );
        })
    }
}

/// # Safety
/// A non-null id16 must address 16 initialized readable UUID bytes.
#[deny(clippy::undocumented_unsafe_blocks)]
unsafe fn with_entry<T>(
    session: u64,
    id16: *const u8,
    read: impl FnOnce(&Entry) -> T + std::panic::UnwindSafe,
) -> Option<T> {
    if id16.is_null() {
        return None;
    }
    // SAFETY: The caller guarantees 16 initialized readable bytes; the byte-array alignment is one
    // and null was rejected.
    let bytes = unsafe { id16.cast::<[u8; 16]>().read() };
    let id = EntryId::from_uuid(uuid::Uuid::from_bytes(bytes));
    with_session_result(session, |vault| {
        let entry = vault.live_entry(id)?;
        Some(read(&entry))
    })
}

/// Reads the current username and URL for one entry.
/// # Safety
/// A non-null id16 must address 16 readable UUID bytes. The callback may read
/// its UTF-8 spans only during the invocation and must return normally without
/// reentering this ABI.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_details(
    session: u64,
    id16: *const u8,
    context: *mut c_void,
    visit: Option<Visitor>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    // SAFETY: The caller guarantees the UUID pointer and visitor contract. Username and URL are
    // borrowed only during this callback.
    unsafe {
        with_entry(session, id16, |entry| {
            let username = entry.get_username().unwrap_or_default();
            let url = entry.get_url().unwrap_or_default();
            if username.len() > MAX_DETAIL_FIELD_BYTES
                || url.len() > MAX_DETAIL_FIELD_BYTES
                || username
                    .len()
                    .checked_add(url.len())
                    .is_none_or(|total| total > MAX_DETAIL_TEXT_BYTES)
            {
                return None;
            }
            visit(
                context,
                username.as_ptr(),
                username.len(),
                url.as_ptr(),
                url.len(),
            );
            Some(())
        })
        .flatten()
        .map_or(1, |()| 0)
    }
}

/// Reads the current password for one entry.
/// # Safety
/// The UUID, callback lifetime and reentrancy rules are as for `commonsafe_details`.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_reveal(
    session: u64,
    id16: *const u8,
    context: *mut c_void,
    visit: Option<BytesVisitor>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    // SAFETY: The caller guarantees the UUID pointer and visitor contract. Password bytes are
    // borrowed only during this callback.
    unsafe {
        with_entry(session, id16, |entry| {
            let password = entry.get_password().unwrap_or_default();
            if password.len() > MAX_REVEAL_TEXT_BYTES {
                return None;
            }
            visit(context, password.as_ptr(), password.len());
            Some(())
        })
        .flatten()
        .map_or(1, |()| 0)
    }
}

type TotpVisitor = extern "C" fn(*mut c_void, *const u8, usize, u64);

/// Generates the selected entry's current TOTP at the supplied Unix time.
/// # Safety
/// The UUID, callback lifetime and reentrancy rules are as for `commonsafe_details`.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_totp(
    session: u64,
    id16: *const u8,
    unix_seconds: u64,
    context: *mut c_void,
    visit: Option<TotpVisitor>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    // SAFETY: The caller guarantees the UUID and visitor contract; the generated code lives through
    // the synchronous callback.
    unsafe {
        with_entry(session, id16, |entry| {
            match totp::generate(entry, unix_seconds) {
                Ok((code, expires)) => {
                    visit(context, code.as_ptr(), code.len(), expires);
                    0
                }
                Err(totp::OtpError::Absent) => 2,
                Err(totp::OtpError::Invalid(_)) => 3,
            }
        })
        .unwrap_or(1)
    }
}

/// Returns 1 only when the active session has a write key.
#[no_mangle]
pub extern "C" fn commonsafe_can_edit(session: u64) -> i32 {
    i32::from(with_session(session, |vault| vault.write_key().map(|_| ())) == 0)
}

/// Applies one validated field edit to the unlocked session.
/// # Safety
/// Invalid field, null ID, excessive value length, or null nonempty value are
/// rejected before dereferencing. Otherwise ID addresses 16 initialized bytes
/// and any nonempty value addresses its declared immutable readable span through
/// return. Inputs are disjoint from mutable vault state; zero length has no
/// value-buffer dereference.
#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
pub unsafe extern "C" fn commonsafe_edit_entry(
    session: u64,
    id16: *const u8,
    field: u32,
    value: *const u8,
    value_len: usize,
) -> i32 {
    let field = match field {
        1 => EntryField::Title,
        2 => EntryField::Username,
        3 => EntryField::Url,
        4 => EntryField::Password,
        _ => return 1,
    };
    if id16.is_null() || value_len > MAX_EDIT_BYTES || (value.is_null() && value_len != 0) {
        return 1;
    }
    with_session(session, |vault| {
        // SAFETY: The UUID pointer is non-null and the caller guarantees 16 initialized readable
        // bytes; the byte-array alignment is one.
        let bytes = unsafe { id16.cast::<[u8; 16]>().read() };
        let id = EntryId::from_uuid(uuid::Uuid::from_bytes(bytes));
        let value = if value_len == 0 {
            ""
        } else {
            // SAFETY: The nonempty value is bounded and non-null; the caller guarantees it remains
            // readable for the duration of the call.
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(value, value_len) }).ok()?
        };
        vault.edit_entry(id, field, value).ok()
    })
}

/// Provides a complete encrypted snapshot through a synchronous callback.
/// # Callback contract
/// The callback must obey the lifetime and reentrancy rules of commonsafe_visit.
#[no_mangle]
pub extern "C" fn commonsafe_save(
    session: u64,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let Some(receive) = receive else { return 1 };
    with_session(session, |vault| {
        let bytes = vault.save_snapshot().ok()?;
        receive(context, bytes.as_ptr(), bytes.len());
        Some(())
    })
}

const PASSWORD_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Generates a password of 16 to 128 ASCII characters using the operating system.
/// # Callback contract
/// The callback must obey the lifetime and reentrancy rules of commonsafe_visit.
#[no_mangle]
pub extern "C" fn commonsafe_generate_password(
    session: u64,
    length: usize,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let Some(receive) = receive else { return 1 };
    if !(16..=128).contains(&length) {
        return 1;
    }
    with_session(session, |vault| {
        vault.write_key()?;
        let mut buffer = Zeroizing::new([0_u8; 128]);
        let output = buffer.get_mut(..length)?;
        getrandom::fill(output).ok()?;
        // 256 is divisible by 64, so each alphabet index has four preimages.
        for byte in output.iter_mut() {
            *byte = *PASSWORD_ALPHABET.get(usize::from(*byte & 63))?;
        }
        receive(context, output.as_ptr(), output.len());
        Some(())
    })
}

/// Rejects further operations and waits for any active callback and vault drop.
#[no_mangle]
pub extern "C" fn commonsafe_lock(handle: u64) {
    if VISITING.get() {
        return;
    }
    let session = {
        let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(session) = sessions.open.get(&handle) else {
            return;
        };
        session.closing.store(true, Ordering::Release);
        Arc::clone(session)
    };
    {
        let mut vault = session.vault.lock().unwrap_or_else(|e| e.into_inner());
        drop(vault.take());
    }
    // Keep the closing session discoverable until every callback has returned and
    // its vault has been dropped, so concurrent lock calls also wait for that.
    SESSIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .open
        .remove(&handle);
}

// Test-only cleanup: a missing fixture is already removed; report other failures
// without disclosing temporary paths or fixture contents and without panicking in Drop.
#[cfg(all(
    test,
    any(
        all(target_os = "macos", feature = "synthetic-editor"),
        all(target_os = "ios", feature = "mobile-created-vault")
    )
))]
pub(crate) fn report_fixture_cleanup(result: std::io::Result<()>, fixture: &str) {
    if let Err(error) = result {
        if error.kind() != std::io::ErrorKind::NotFound {
            eprintln!(
                "Synthetic fixture cleanup failed in {fixture}: {:?}",
                error.kind()
            );
        }
    }
}

#[cfg(test)]
#[deny(clippy::undocumented_unsafe_blocks)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    struct PendingCode {
        entered: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
        channel_failed: std::cell::Cell<bool>,
    }

    impl PendingCode {
        fn check_channel(&self) -> std::io::Result<()> {
            if self.channel_failed.get() {
                return Err(std::io::Error::other("Synthetic callback channel failed"));
            }
            Ok(())
        }
    }

    extern "C" fn pause_code(context: *mut c_void, _: *const u8, _: usize, _: u64) {
        // SAFETY: Every test caller supplies a live, properly aligned PendingCode on its worker
        // stack, and the callback does not outlive that synchronous call.
        let pending = unsafe { &*context.cast::<PendingCode>() };
        if pending.entered.send(()).is_err()
            || pending.resume.recv_timeout(Duration::from_secs(3)).is_err()
        {
            pending.channel_failed.set(true);
        }
    }

    #[test]
    fn cancelled_open_leaves_the_serial_parse_queue() -> std::io::Result<()> {
        let permit = match OPEN_BUDGET.lock() {
            Ok(permit) => permit,
            Err(_) => return Err(std::io::Error::other("Synthetic open budget lock poisoned")),
        };
        let (send, result) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut probes = 0;
            let open = Vault::open_cancellable(FIXTURE, "commonsafe-test", || {
                probes += 1;
                probes == 3
            });
            send.send(matches!(open, Err(Error::InvalidDatabase)))
        });
        let finished_while_waiting = result.recv_timeout(Duration::from_secs(3));
        drop(permit);
        match worker.join() {
            Ok(result) => result.map_err(std::io::Error::other)?,
            Err(_) => return Err(std::io::Error::other("Synthetic open worker panicked")),
        }
        assert_eq!(finished_while_waiting, Ok(true));
        Ok(())
    }

    struct PendingBrowse {
        entered: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
        visits: usize,
        callback_failed: bool,
    }

    extern "C" fn pause_browse(
        context: *mut c_void,
        _: *const u8,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
    ) {
        // SAFETY: The only caller passes a unique live PendingBrowse on its worker stack; the ABI
        // invokes this visitor synchronously and sequentially.
        let pending = unsafe { &mut *context.cast::<PendingBrowse>() };
        let Some(visits) = pending.visits.checked_add(1) else {
            pending.callback_failed = true;
            return;
        };
        pending.visits = visits;
        if visits == 1
            && (pending.entered.send(()).is_err()
                || pending.resume.recv_timeout(Duration::from_secs(3)).is_err())
        {
            pending.callback_failed = true;
        }
    }

    fn synthetic_test_session(handle: u64) -> std::io::Result<Arc<Session>> {
        let sessions = match SESSIONS.lock() {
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
            .ok_or_else(|| std::io::Error::other("Find synthetic test session"))
    }

    #[test]
    fn lock_stops_a_browse_after_its_in_flight_callback() -> std::io::Result<()> {
        let mut handle = 0;
        let key = b"commonsafe-test";
        assert_eq!(
            // SAFETY: The fixture and key are static byte slices; handle is a distinct writable u64
            // on this stack.
            unsafe {
                commonsafe_open(
                    DUPLICATES_FIXTURE.as_ptr(),
                    DUPLICATES_FIXTURE.len(),
                    key.as_ptr(),
                    key.len(),
                    &mut handle,
                )
            },
            0
        );
        let outcome = (|| -> std::io::Result<()> {
            let session = synthetic_test_session(handle)?;
            let (entered, ready) = mpsc::channel();
            let (resume, paused) = mpsc::channel();
            let timeout = Duration::from_secs(3);
            thread::scope(|scope| -> std::io::Result<()> {
                let resume = resume;
                let read = scope.spawn(move || {
                    let mut pending = PendingBrowse {
                        entered,
                        resume: paused,
                        visits: 0,
                        callback_failed: false,
                    };
                    // SAFETY: A null zero-length query is allowed; pending is a unique live PendingBrowse
                    // and the callback is synchronous.
                    let status = unsafe {
                        commonsafe_visit_entries(
                            handle,
                            std::ptr::null(),
                            0,
                            std::ptr::from_mut(&mut pending).cast(),
                            Some(pause_browse),
                        )
                    };
                    if pending.callback_failed {
                        return Err(std::io::Error::other("Synthetic browse callback failed"));
                    }
                    Ok((status, pending.visits))
                });
                ready.recv_timeout(timeout).map_err(std::io::Error::other)?;
                let close = scope.spawn(move || commonsafe_lock(handle));
                let deadline = Instant::now() + timeout;
                while !session.closing.load(Ordering::Acquire) {
                    assert!(Instant::now() < deadline, "lock never began");
                    thread::yield_now();
                }
                resume.send(()).map_err(std::io::Error::other)?;
                let read_result = match read.join() {
                    Ok(result) => result?,
                    Err(_) => {
                        return Err(std::io::Error::other("Synthetic browse reader panicked"))
                    }
                };
                assert_eq!(read_result, (1, 1));
                if close.join().is_err() {
                    return Err(std::io::Error::other(
                        "Synthetic browse lock worker panicked",
                    ));
                }
                let sessions = match SESSIONS.lock() {
                    Ok(sessions) => sessions,
                    Err(_) => {
                        return Err(std::io::Error::other(
                            "Synthetic session registry lock poisoned",
                        ))
                    }
                };
                assert!(!sessions.open.contains_key(&handle));
                Ok(())
            })
        })();
        if outcome.is_err() {
            commonsafe_lock(handle);
        }
        outcome
    }

    #[test]
    fn ordinary_selected_fields_enforce_whole_callback_budgets() -> std::io::Result<()> {
        extern "C" fn collect_details(
            context: *mut c_void,
            _: *const u8,
            username_len: usize,
            _: *const u8,
            url_len: usize,
        ) {
            // SAFETY: Test calls supply a unique live vector of length pairs for this callback.
            unsafe { &mut *context.cast::<Vec<(usize, usize)>>() }.push((username_len, url_len));
        }
        extern "C" fn collect_reveal(context: *mut c_void, _: *const u8, length: usize) {
            // SAFETY: This test's synchronous caller supplies a live, uniquely borrowed length vector.
            unsafe { &mut *context.cast::<Vec<usize>>() }.push(length);
        }

        // Explicit wire limits make this regression independent of the implementation constants.
        for (username_len, url_len, password_len, details_ok, reveal_ok) in [
            (0, 0, 0, true, true),
            (8192, 4096, 8192, true, true),
            (4096, 8192, 8193, true, false),
            (8193, 0, 0, false, true),
            (0, 8193, 0, false, true),
            (8192, 4097, 6144, false, true),
        ] {
            let mut vault =
                Vault::open(DUPLICATES_FIXTURE, "commonsafe-test").map_err(|error| {
                    std::io::Error::other(format!(
                        "Open synthetic selected-fields fixture: {error:?}"
                    ))
                })?;
            vault.save_key = None;
            let id = vault
                .entries()
                .next()
                .ok_or_else(|| std::io::Error::other("Read synthetic fixture entry"))?
                .0;
            let mut entry = vault
                .db
                .entry_mut(id)
                .ok_or_else(|| std::io::Error::other("Find synthetic fixture entry"))?;
            entry.set_unprotected(fields::USERNAME, "u".repeat(username_len));
            entry.set_unprotected(fields::URL, "v".repeat(url_len));
            entry.set_protected(fields::PASSWORD, "p".repeat(password_len));
            let expected = vault.db.clone();
            let handle = register_session(vault)
                .ok_or_else(|| std::io::Error::other("Register synthetic fixture session"))?;
            let mut details = Vec::<(usize, usize)>::new();
            let mut revealed = Vec::<usize>::new();
            // SAFETY: The live UUID and unique correctly typed details vector remain valid
            // throughout the synchronous length-recording callback.
            let detail_status = unsafe {
                commonsafe_details(
                    handle,
                    id.uuid().as_bytes().as_ptr(),
                    std::ptr::from_mut(&mut details).cast(),
                    Some(collect_details),
                )
            };
            // SAFETY: The live UUID and distinct correctly typed reveal vector remain valid
            // throughout the synchronous length-recording callback.
            let reveal_status = unsafe {
                commonsafe_reveal(
                    handle,
                    id.uuid().as_bytes().as_ptr(),
                    std::ptr::from_mut(&mut revealed).cast(),
                    Some(collect_reveal),
                )
            };
            assert_eq!(detail_status, i32::from(!details_ok));
            assert_eq!(reveal_status, i32::from(!reveal_ok));
            assert_eq!(
                details,
                details_ok
                    .then_some((username_len, url_len))
                    .into_iter()
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                revealed,
                reveal_ok
                    .then_some(password_len)
                    .into_iter()
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                with_session_result(handle, |live| Some(live.db == expected)),
                Some(true)
            );
            commonsafe_lock(handle);
            assert!(with_session_result(handle, |_| Some(())).is_none());
        }
        Ok(())
    }

    #[test]
    fn lock_discards_in_flight_details_and_reveal_results() -> std::io::Result<()> {
        extern "C" fn pause_reveal(context: *mut c_void, _: *const u8, _: usize) {
            pause_code(context, std::ptr::null(), 0, 0);
        }
        extern "C" fn pause_details(
            context: *mut c_void,
            _: *const u8,
            _: usize,
            _: *const u8,
            _: usize,
        ) {
            pause_code(context, std::ptr::null(), 0, 0);
        }

        for reveal in [false, true] {
            let vault = Vault::open(DUPLICATES_FIXTURE, "commonsafe-test").map_err(|error| {
                std::io::Error::other(format!("Open synthetic fixture: {error:?}"))
            })?;
            let id = *vault
                .entries()
                .next()
                .ok_or_else(|| std::io::Error::other("Find synthetic entry"))?
                .0
                .uuid()
                .as_bytes();
            let handle = register_session(vault)
                .ok_or_else(|| std::io::Error::other("Register synthetic test session"))?;
            let outcome = (|| -> std::io::Result<()> {
                let session = synthetic_test_session(handle)?;
                let (entered, ready) = mpsc::channel();
                let (resume, paused) = mpsc::channel();
                thread::scope(|scope| -> std::io::Result<()> {
                    let resume = resume;
                    let worker = scope.spawn(move || -> std::io::Result<i32> {
                        let mut pending = PendingCode {
                            entered,
                            resume: paused,
                            channel_failed: std::cell::Cell::new(false),
                        };
                        let context = (&mut pending as *mut PendingCode).cast();
                        let status = if reveal {
                            // SAFETY: The UUID is a copied 16-byte array and the context points
                            // to the worker's live PendingCode for this synchronous callback.
                            unsafe {
                                commonsafe_reveal(handle, id.as_ptr(), context, Some(pause_reveal))
                            }
                        } else {
                            // SAFETY: The UUID is a copied 16-byte array and the context points
                            // to the worker's live PendingCode for this synchronous callback.
                            unsafe {
                                commonsafe_details(
                                    handle,
                                    id.as_ptr(),
                                    context,
                                    Some(pause_details),
                                )
                            }
                        };
                        pending.check_channel()?;
                        Ok(status)
                    });
                    let timeout = Duration::from_secs(3);
                    ready.recv_timeout(timeout).map_err(std::io::Error::other)?;
                    let close = scope.spawn(move || commonsafe_lock(handle));
                    let deadline = Instant::now() + timeout;
                    while !session.closing.load(Ordering::Acquire) {
                        assert!(Instant::now() < deadline, "lock never began");
                        thread::yield_now();
                    }
                    assert!(!close.is_finished());
                    resume.send(()).map_err(std::io::Error::other)?;
                    let worker_status = match worker.join() {
                        Ok(status) => status?,
                        Err(_) => {
                            return Err(std::io::Error::other("Synthetic details worker panicked"))
                        }
                    };
                    assert_eq!(worker_status, 1);
                    if close.join().is_err() {
                        return Err(std::io::Error::other(
                            "Synthetic details lock worker panicked",
                        ));
                    }
                    let state = match session.vault.lock() {
                        Ok(state) => state,
                        Err(_) => {
                            return Err(std::io::Error::other(
                                "Synthetic session state lock poisoned",
                            ))
                        }
                    };
                    assert!(state.is_none());
                    Ok(())
                })
            })();
            if outcome.is_err() {
                commonsafe_lock(handle);
            }
            outcome?;
        }
        Ok(())
    }

    #[test]
    fn lock_drains_an_active_totp_and_rejects_new_reads() -> std::io::Result<()> {
        let mut handle = 0;
        let fixture = include_bytes!("../../../fixtures/totp.kdbx");
        let key = b"commonsafe-test";
        assert_eq!(
            // SAFETY: The fixture and key are static byte slices; handle is a distinct writable u64
            // on this stack.
            unsafe {
                commonsafe_open(
                    fixture.as_ptr(),
                    fixture.len(),
                    key.as_ptr(),
                    key.len(),
                    &mut handle,
                )
            },
            0
        );
        let outcome = (|| -> std::io::Result<()> {
            let session = synthetic_test_session(handle)?;
            let mut id = None;
            {
                let state = match session.vault.lock() {
                    Ok(state) => state,
                    Err(_) => {
                        return Err(std::io::Error::other(
                            "Synthetic session state lock poisoned",
                        ))
                    }
                };
                state
                    .as_ref()
                    .ok_or_else(|| std::io::Error::other("Missing synthetic OTP fixture vault"))?
                    .visit_titles(
                        "Authenticator",
                        || false,
                        |entry_id, _, title| {
                            if title == "Authenticator" {
                                id = Some(*entry_id.uuid().as_bytes());
                            }
                        },
                    )
                    .ok_or_else(|| std::io::Error::other("Read synthetic OTP fixture titles"))?;
            }
            let id = id.ok_or_else(|| std::io::Error::other("Find synthetic OTP fixture entry"))?;
            let (entered, ready) = mpsc::channel();
            let (resume, paused) = mpsc::channel();
            let timeout = Duration::from_secs(3);
            thread::scope(|scope| -> std::io::Result<()> {
                let resume = resume;
                let read = scope.spawn(move || -> std::io::Result<i32> {
                    let mut pending = PendingCode {
                        entered,
                        resume: paused,
                        channel_failed: std::cell::Cell::new(false),
                    };
                    // SAFETY: The UUID is a copied 16-byte array; pending is a live PendingCode on this
                    // worker stack until the callback returns.
                    let status = unsafe {
                        commonsafe_totp(
                            handle,
                            id.as_ptr(),
                            59,
                            std::ptr::from_mut(&mut pending).cast(),
                            Some(pause_code),
                        )
                    };
                    pending.check_channel()?;
                    Ok(status)
                });
                ready.recv_timeout(timeout).map_err(std::io::Error::other)?;
                let close = scope.spawn(move || commonsafe_lock(handle));
                let deadline = Instant::now() + timeout;
                while !session.closing.load(Ordering::Acquire) {
                    assert!(Instant::now() < deadline, "lock never began");
                    thread::yield_now();
                }

                assert!(!close.is_finished());
                let called = AtomicBool::new(false);
                let rejected = with_session(handle, |_| {
                    called.store(true, Ordering::Relaxed);
                    Some(())
                });
                assert_eq!(rejected, 1);
                assert!(!called.load(Ordering::Relaxed));
                resume.send(()).map_err(std::io::Error::other)?;
                let status = match read.join() {
                    Ok(status) => status?,
                    Err(_) => {
                        return Err(std::io::Error::other(
                            "Synthetic OTP reader worker panicked",
                        ))
                    }
                };
                assert_eq!(status, 1);
                if close.join().is_err() {
                    return Err(std::io::Error::other("Synthetic OTP lock worker panicked"));
                }
                {
                    let state = match session.vault.lock() {
                        Ok(state) => state,
                        Err(_) => {
                            return Err(std::io::Error::other(
                                "Synthetic session state lock poisoned",
                            ))
                        }
                    };
                    assert!(state.is_none());
                }
                {
                    let sessions = match SESSIONS.lock() {
                        Ok(sessions) => sessions,
                        Err(_) => {
                            return Err(std::io::Error::other(
                                "Synthetic session registry lock poisoned",
                            ))
                        }
                    };
                    assert!(!sessions.open.contains_key(&handle));
                }
                commonsafe_lock(handle);
                Ok(())
            })
        })();
        if outcome.is_err() {
            commonsafe_lock(handle);
        }
        outcome
    }
}

#[cfg(test)]
#[path = "../tests/corpus/roundtrip.rs"]
mod corpus;
