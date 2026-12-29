//! Shared authoring operations. Only the owning experimental adapters may call these.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use crate::{valid_edit_value, with_session, EntryField, Vault};
use keepass::{
    config::{DatabaseConfig, DatabaseVersion, KdfConfig},
    db::{fields, EntryId, Value},
    Database, DatabaseKey,
};
use std::io;
use zeroize::Zeroize;

#[path = "created_attachments.rs"]
pub(crate) mod attachments;

#[path = "created_groups.rs"]
pub(crate) mod groups;

#[path = "created_classification.rs"]
pub(crate) mod classification;

#[path = "created_history.rs"]
pub(crate) mod history;

#[path = "created_recycle.rs"]
pub(crate) mod recycle;

#[path = "created_custom.rs"]
pub(crate) mod custom;

#[path = "created_entry_fields.rs"]
pub(crate) mod entry_fields;

#[allow(dead_code, reason = "native icon picker controls are not yet wired")]
#[path = "created_icons.rs"]
pub(crate) mod icons;

#[allow(
    dead_code,
    reason = "native attachment pairing controls are not yet wired"
)]
#[path = "created_ssh_pairing.rs"]
pub(crate) mod ssh_pairing;

#[cfg(test)]
struct TestSession(u64);

#[cfg(test)]
impl TestSession {
    fn new(vault: Vault) -> io::Result<Self> {
        crate::register_session(vault)
            .map(Self)
            .ok_or_else(|| io::Error::other("Could not register synthetic model"))
    }
}

#[cfg(test)]
impl Drop for TestSession {
    fn drop(&mut self) {
        crate::commonsafe_lock(self.0);
    }
}

pub(crate) const MAX_CREATED_ENTRIES: usize = 256;

fn created_config() -> io::Result<DatabaseConfig> {
    let mut config = DatabaseConfig::default();
    let KdfConfig::Argon2 { version, .. } = config.kdf_config else {
        return Err(io::Error::other("unsupported default Argon2 version"));
    };
    config.version = DatabaseVersion::KDB4(1);
    config.kdf_config = KdfConfig::Argon2id {
        iterations: 3,
        memory: 64 * 1024 * 1024,
        parallelism: 2,
        version,
    };
    Ok(config)
}

pub(crate) fn create(password: &str) -> io::Result<Vault> {
    if !(1..=4096).contains(&password.len()) {
        return Err(io::Error::other(
            "password length is outside the creation range",
        ));
    }
    Ok(Vault {
        db: Database::with_config(created_config()?),
        save_key: Some(DatabaseKey::new().with_password(password)),
        app_owned_revision: Some(0),
    })
}

pub(crate) fn add(handle: u64, title: &str) -> i32 {
    if !valid_edit_value(EntryField::Title, title) {
        return 1;
    }
    with_session(handle, |vault| {
        vault.write_key()?;
        if vault.db.iter_all_entries().count() >= MAX_CREATED_ENTRIES {
            return None;
        }
        vault
            .db
            .root_mut()
            .add_entry()
            .set_unprotected(fields::TITLE, title);
        Some(())
    })
}

pub(crate) fn delete(handle: u64, id: EntryId) -> i32 {
    recycle::discard(handle, id)
}

pub(crate) fn seal(vault: &Vault, cancelled: impl Fn() -> bool) -> Option<Vec<u8>> {
    if cancelled() {
        return None;
    }
    let normalized = match vault.db.checked_kdbx4_attachment_layout()? {
        std::borrow::Cow::Borrowed(_) => None,
        std::borrow::Cow::Owned(db) => Some(Vault {
            db,
            save_key: None,
            app_owned_revision: None,
        }),
    };
    let model = normalized.as_ref().map_or(&vault.db, |vault| &vault.db);
    let key = vault.write_key()?;
    let mut ciphertext = Vec::new();
    model.save(&mut ciphertext, key.clone()).ok()?;
    if cancelled() {
        return None;
    }
    let parsed = Vault {
        db: Vault::parse_bounded(&ciphertext, key.clone(), &cancelled, true).ok()?,
        save_key: None,
        app_owned_revision: None,
    };
    (!cancelled() && parsed.db == *model).then_some(ciphertext)
}

pub(crate) fn open_authored(
    ciphertext: &[u8],
    password: &str,
    cancelled: impl Fn() -> bool,
) -> Option<Vault> {
    let key = DatabaseKey::new().with_password(password);
    let db = Vault::parse_bounded(ciphertext, key.clone(), &cancelled, true).ok()?;
    let vault = Vault {
        db,
        save_key: Some(key),
        app_owned_revision: Some(0),
    };
    if cancelled() || created_config().ok().as_ref() != Some(&vault.db.config) {
        return None;
    }
    vault.write_key()?;
    Some(vault)
}

/// # Safety
/// A non-null value with accepted size points to size initialized immutable bytes in a single
/// allocation readable for the entire returned lifetime. The caller must ensure that lifetime
/// does not outlive the backing storage.
pub(crate) unsafe fn input<'a>(value: *const u8, size: usize) -> Option<&'a str> {
    if value.is_null() || !(1..=4096).contains(&size) {
        return None;
    }
    // SAFETY: The helper rejects null and bounds size above; caller guarantees a valid immutable
    // byte allocation through the returned borrow.
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(value, size) }).ok()
}

/// # Safety
/// Non-null id points to 16 initialized bytes. Callback context is live for the synchronous
/// visitor; note bytes are borrowed only during callback and output is provisional until
/// success. Callback returns normally without ABI reentry or waiting on this session.
pub(crate) unsafe fn visit_notes(
    handle: u64,
    id: *const u8,
    context: *mut std::ffi::c_void,
    visit: Option<crate::BytesVisitor>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    // SAFETY: The caller provides the readable UUID and live context; with_entry holds the session
    // guard while notes are borrowed by the synchronous visitor.
    unsafe {
        crate::with_entry(handle, id, |entry| {
            let notes = entry.get(fields::NOTES).unwrap_or_default();
            visit(context, notes.as_ptr(), notes.len());
        })
    }
    .map_or(1, |()| 0)
}

/// # Safety
/// Non-null id points to 16 initialized bytes. A non-null URI spans length initialized
/// immutable bytes for the complete call; null with zero length means remove. Values are
/// separate from mutable vault storage.
pub(crate) unsafe fn edit_totp(handle: u64, id: *const u8, uri: *const u8, length: usize) -> i32 {
    if id.is_null() {
        return 1;
    }
    let uri = if uri.is_null() && length == 0 {
        None
    } else {
        // SAFETY: Caller retains the URI span until the synchronous edit returns; input refuses
        // invalid pointer/length combinations and UTF-8.
        let Some(uri) = (unsafe { input(uri, length) }) else {
            return 1;
        };
        Some(uri)
    };
    // SAFETY: NULL was rejected above and the caller provides 16 initialized readable bytes; array
    // alignment is one.
    let id = EntryId::from_uuid(uuid::Uuid::from_bytes(unsafe {
        id.cast::<[u8; 16]>().read()
    }));
    with_session(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        if !crate::totp::created_edit_needed(&entry, uri).ok()? {
            return Some(());
        }
        let mut entry = history::checkpoint_for_edit(vault, id)?;
        let old = match uri {
            Some(uri) => entry
                .fields
                .insert(fields::OTP.into(), Value::protected(uri.to_owned())),
            None => entry.fields.remove(fields::OTP),
        };
        if let Some(Value::Unprotected(mut value)) = old {
            value.zeroize();
        }
        Some(())
    })
}

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "created_entry_merge.rs"]
pub(crate) mod entry_merge;
