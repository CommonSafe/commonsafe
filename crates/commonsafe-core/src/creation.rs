//! Ordinary initial snapshot creation; publication and editing are separate operations.
use crate::{
    BytesVisitor, CancelCheck, Vault, VaultParseFailure, VaultSaveFailure, VisitScope, OPEN_BUDGET,
    VISITING,
};
use keepass::{
    config::{DatabaseConfig, DatabaseVersion, KdfConfig},
    Database, DatabaseKey,
};
use std::{ffi::c_void, sync::TryLockError, thread, time::Duration};

#[derive(Debug, PartialEq, Eq)]
pub enum CreationError {
    InvalidPassword,
    Cancelled,
    Configuration,
    Entropy,
    Encryption,
    Verification,
}

impl From<VaultSaveFailure> for CreationError {
    fn from(failure: VaultSaveFailure) -> Self {
        match failure {
            VaultSaveFailure::Entropy => Self::Entropy,
            VaultSaveFailure::UnsupportedVersion => Self::Configuration,
            _ => Self::Encryption,
        }
    }
}

pub(crate) fn creation_config() -> Result<DatabaseConfig, CreationError> {
    let mut config = DatabaseConfig::default();
    let KdfConfig::Argon2 { version, .. } = config.kdf_config else {
        return Err(CreationError::Configuration);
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

impl Vault {
    /// Creates a fresh password-encrypted empty KDBX 4.1 snapshot.
    /// The caller owns only ciphertext: no editable session or file access is granted.
    /// Cancellation is checked at boundaries, not during the cryptographic operation.
    /// The caller must publish a new file without replacing any existing file.
    pub fn create_empty(
        password: &str,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, CreationError> {
        if !(1..=4096).contains(&password.len()) {
            return Err(CreationError::InvalidPassword);
        }
        let mut bytes = Vec::new();
        {
            // Share the ordinary parser's memory admission limit. Release it before verification.
            let _permit = loop {
                if cancelled() {
                    return Err(CreationError::Cancelled);
                }
                match OPEN_BUDGET.try_lock() {
                    Ok(permit) => break permit,
                    Err(TryLockError::Poisoned(poison)) => break poison.into_inner(),
                    Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(5)),
                }
            };
            let db = Database::with_config(creation_config()?);
            db.save(&mut bytes, DatabaseKey::new().with_password(password))
                .map_err(VaultSaveFailure::from)?;
        }
        if cancelled() {
            return Err(CreationError::Cancelled);
        }
        let verified = Self::open_cancellable_with_cause(&bytes, password, &mut cancelled)
            .map_err(|cause| match cause {
                VaultParseFailure::Cancelled => CreationError::Cancelled,
                _ => CreationError::Verification,
            })?;
        if cancelled() {
            return Err(CreationError::Cancelled);
        }
        if verified.entries().next().is_some() || verified.write_key().is_some() {
            return Err(CreationError::Verification);
        }
        Ok(bytes)
    }
}

/// Supplies initial verified ciphertext, once, without storing a file or granting a session.
/// # Safety
/// A non-null password with an accepted length is an initialized immutable byte span in one
/// allocation for the entire call. Both callbacks follow the ordinary visit rules, return
/// normally, never re-enter the ABI, and use live caller-owned context. The receive buffer
/// is borrowed only until the callback returns.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_create_empty(
    password: *const u8,
    length: usize,
    cancel_context: *mut c_void,
    check: Option<CancelCheck>,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let Some(receive) = receive else { return 1 };
    if VISITING.get() || password.is_null() || !(1..=4096).contains(&length) {
        return 1;
    }
    let result = std::panic::catch_unwind(|| {
        // SAFETY: Admission checked the null and length conditions; the caller owns the
        // immutable password span through the full synchronous call.
        let secret = unsafe { std::slice::from_raw_parts(password, length) };
        let password = std::str::from_utf8(secret).ok()?;
        VISITING.set(true);
        let _scope = VisitScope;
        let cancelled = || check.is_some_and(|probe| probe(cancel_context) != 0);
        let bytes = Vault::create_empty(password, cancelled).ok()?;
        if cancelled() {
            return None;
        }
        receive(context, bytes.as_ptr(), bytes.len());
        Some(())
    });
    i32::from(!matches!(result, Ok(Some(()))))
}
