use commonsafe_core::{CreationError, Error, Vault};
use keepass::{
    config::{DatabaseVersion, KdfConfig},
    Database, DatabaseKey,
};

const CORPUS_KEY: &str = "commonsafe-corpus";

#[test]
fn new_snapshot_is_empty_encrypted_and_read_only_on_normal_reopen() -> std::io::Result<()> {
    let create = || {
        Vault::create_empty(CORPUS_KEY, || false)
            .map_err(|err| std::io::Error::other(format!("create fixture: {err:?}")))
    };
    let first = create()?;
    let second = create()?;
    assert_ne!(
        first, second,
        "independent creation must randomize ciphertext"
    );
    assert!(Vault::open(&first, "wrong").is_err());
    let db =
        Database::parse(&first, DatabaseKey::new().with_password(CORPUS_KEY)).map_err(|error| {
            std::io::Error::other(format!(
                "empty snapshot parse failed: {:?}",
                std::mem::discriminant(&error)
            ))
        })?;
    assert_eq!(db.config.version, DatabaseVersion::KDB4(1));
    assert!(matches!(
        db.config.kdf_config,
        KdfConfig::Argon2id {
            iterations: 3,
            memory: 67_108_864,
            parallelism: 2,
            ..
        }
    ));
    assert_eq!(db.iter_all_entries().count(), 0);
    let ordinary = Vault::open(&first, CORPUS_KEY)
        .map_err(|err| std::io::Error::other(format!("ordinary reopen failed: {err:?}")))?;
    assert_eq!(ordinary.entries().count(), 0);
    assert_eq!(ordinary.serialize(CORPUS_KEY), Err(Error::ReadOnly));
    Ok(())
}

#[test]
fn creation_refuses_invalid_password_or_cancellation() {
    assert_eq!(
        Vault::create_empty("", || false),
        Err(CreationError::InvalidPassword)
    );
    assert_eq!(
        Vault::create_empty(&"a".repeat(4097), || false),
        Err(CreationError::InvalidPassword)
    );
    assert_eq!(
        Vault::create_empty(CORPUS_KEY, || true),
        Err(CreationError::Cancelled)
    );
    let mut boundary = 0;
    assert_eq!(
        Vault::create_empty(CORPUS_KEY, || {
            boundary += 1;
            boundary > 1
        }),
        Err(CreationError::Cancelled)
    );
}

#[test]
fn creation_abi_returns_ciphertext_once_and_never_on_rejection() {
    use commonsafe_core::commonsafe_create_empty;
    use std::ffi::c_void;

    extern "C" fn collect(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: The test delivers a live exclusive Vec for the synchronous callback.
        let out = unsafe { &mut *context.cast::<Vec<Vec<u8>>>() };
        // SAFETY: The ABI supplies a readable borrowed span for the entire callback.
        let data = unsafe { std::slice::from_raw_parts(bytes, len) };
        out.push(data.to_vec());
    }
    extern "C" fn cancel(_: *mut c_void) -> i32 {
        1
    }

    let mut snapshots: Vec<Vec<u8>> = Vec::new();
    let mut create = |password: &[u8], check| {
        // SAFETY: The password and exclusive callback context remain live throughout the call.
        unsafe {
            commonsafe_create_empty(
                password.as_ptr(),
                password.len(),
                std::ptr::null_mut(),
                check,
                std::ptr::from_mut(&mut snapshots).cast(),
                Some(collect),
            )
        }
    };
    assert_ne!(create(b"", None), 0);
    assert_ne!(create(&[0xff], None), 0);
    assert_ne!(create(CORPUS_KEY.as_bytes(), Some(cancel)), 0);
    assert_eq!(create(CORPUS_KEY.as_bytes(), None), 0);
    assert_eq!(snapshots.len(), 1);
    assert!(snapshots
        .first()
        .is_some_and(|bytes| Vault::open(bytes, CORPUS_KEY).is_ok()));
}
