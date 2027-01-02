#[path = "corpus/fixtures.rs"]
pub mod fixtures;

use commonsafe_core::{CopyEditError, EntryField, Error, Vault};
use fixtures::{MASTER, MATRIX, TARGET, TITLE, V4_0};
use keepass::{
    db::{fields, EntryId},
    Database, DatabaseKey,
};
use uuid::Uuid;

const UPDATED: &str = "Garden & 雪";

#[test]
fn ordinary_copy_edit_preserves_all_other_supported_data() -> std::io::Result<()> {
    let id = EntryId::from_uuid(Uuid::from_u128(TARGET));
    for (name, bytes) in MATRIX {
        let reader = Vault::open(bytes, MASTER)
            .map_err(|cause| std::io::Error::other(format!("ordinary read {name}: {cause:?}")))?;
        assert!(reader
            .entries()
            .any(|(entry, title)| entry == id && title == TITLE));
        assert_eq!(reader.serialize(MASTER), Err(Error::ReadOnly));
        for (field, key_name, keep_protected) in [
            (EntryField::Title, fields::TITLE, false),
            (EntryField::Username, fields::USERNAME, false),
            (EntryField::Url, fields::URL, false),
            (EntryField::Password, fields::PASSWORD, true),
        ] {
            let copy = reader
                .edit_copy(bytes, MASTER, id, field, UPDATED, || false)
                .map_err(|cause| {
                    std::io::Error::other(format!("copy edit {name} {key_name}: {cause:?}"))
                })?;
            let key = || DatabaseKey::new().with_password(MASTER);
            let mut expected = Database::parse(bytes, key()).map_err(|error| {
                std::io::Error::other(format!(
                    "fixture parse: {:?}",
                    std::mem::discriminant(&error)
                ))
            })?;
            let mut entry = expected
                .entry_mut(id)
                .ok_or_else(|| std::io::Error::other("fixture entry"))?;
            if keep_protected {
                entry.set_protected(key_name, UPDATED);
            } else {
                entry.set_unprotected(key_name, UPDATED);
            }
            let result = Database::parse(&copy, key()).map_err(|error| {
                std::io::Error::other(format!("copy parse: {:?}", std::mem::discriminant(&error)))
            })?;
            assert!(result == expected, "{name}: nonselected content changed");
            assert_ne!(copy.as_slice(), *bytes);
        }
        assert!(reader
            .entries()
            .any(|(entry, title)| entry == id && title == TITLE));
        assert_eq!(reader.serialize(MASTER), Err(Error::ReadOnly));
    }
    Ok(())
}

#[test]
fn ordinary_copy_edit_refuses_stale_wrong_cancelled_or_unqualified_sources() -> std::io::Result<()>
{
    let (name, source) = MATRIX
        .first()
        .copied()
        .ok_or_else(|| std::io::Error::other("missing matrix"))?;
    let other = MATRIX
        .get(1)
        .ok_or_else(|| std::io::Error::other("missing other profile"))?
        .1;
    let id = EntryId::from_uuid(Uuid::from_u128(TARGET));
    let reader = Vault::open(source, MASTER)
        .map_err(|cause| std::io::Error::other(format!("{name}: {cause:?}")))?;
    assert_eq!(
        reader.edit_copy(source, MASTER, id, EntryField::Title, UPDATED, || true),
        Err(CopyEditError::Cancelled)
    );
    assert!(reader
        .edit_copy(
            source,
            &Uuid::new_v4().to_string(),
            id,
            EntryField::Title,
            UPDATED,
            || false
        )
        .is_err());
    assert!(reader
        .edit_copy(other, MASTER, id, EntryField::Title, UPDATED, || false)
        .is_err());
    assert!(reader
        .edit_copy(source, MASTER, id, EntryField::Title, "", || false)
        .is_err());
    let v40 = Vault::open(V4_0, MASTER)
        .map_err(|cause| std::io::Error::other(format!("legacy: {cause:?}")))?;
    assert!(v40
        .edit_copy(V4_0, MASTER, id, EntryField::Title, UPDATED, || false)
        .is_err());
    for candidate in [
        fixtures::UNKNOWN,
        fixtures::NAMESPACED,
        fixtures::UNKNOWN_GROUP_CHILD,
        fixtures::DUPLICATE_UUID,
    ] {
        if let Ok(reader) = Vault::open(candidate, MASTER) {
            assert!(reader
                .edit_copy(candidate, MASTER, id, EntryField::Title, UPDATED, || false)
                .is_err());
        }
    }
    Ok(())
}

#[test]
fn copy_edit_abi_binds_exact_ordinary_source_and_rejects_locked_session() -> std::io::Result<()> {
    use commonsafe_core::{
        commonsafe_can_edit, commonsafe_edit_copy, commonsafe_lock, commonsafe_open,
    };
    use std::ffi::c_void;

    extern "C" fn receive(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: The test owns an exclusive output Vec throughout the synchronous call.
        let out = unsafe { &mut *context.cast::<Vec<Vec<u8>>>() };
        // SAFETY: The ABI borrows exactly len initialized ciphertext bytes through this call.
        let data = unsafe { std::slice::from_raw_parts(bytes, len) };
        out.push(data.to_vec());
    }
    let source = MATRIX
        .first()
        .ok_or_else(|| std::io::Error::other("matrix"))?
        .1;
    let key = || DatabaseKey::new().with_password(MASTER);
    let database = Database::parse(source, key()).map_err(|error| {
        std::io::Error::other(format!(
            "fixture parse: {:?}",
            std::mem::discriminant(&error)
        ))
    })?;
    let mut equivalent = Vec::new();
    database.save(&mut equivalent, key()).map_err(|error| {
        std::io::Error::other(format!(
            "fixture save: {:?}",
            std::mem::discriminant(&error)
        ))
    })?;
    assert_ne!(source, equivalent.as_slice());
    let mut handle = 0;
    // SAFETY: Both immutable byte spans stay live for this call; handle is distinct writable storage.
    let status = unsafe {
        commonsafe_open(
            source.as_ptr(),
            source.len(),
            MASTER.as_ptr(),
            MASTER.len(),
            &mut handle,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(commonsafe_can_edit(handle), 0);
    let id = Uuid::from_u128(TARGET);
    let mut snapshots: Vec<Vec<u8>> = Vec::new();
    let mut copy = |source: &[u8], handle| {
        // SAFETY: All immutable fixture spans stay live; the output context is a distinct exclusive
        // vector borrowed only through the synchronous callback.
        unsafe {
            commonsafe_edit_copy(
                handle,
                source.as_ptr(),
                source.len(),
                MASTER.as_ptr(),
                MASTER.len(),
                id.as_bytes().as_ptr(),
                1,
                UPDATED.as_ptr(),
                UPDATED.len(),
                std::ptr::null_mut(),
                None,
                std::ptr::from_mut(&mut snapshots).cast(),
                Some(receive),
            )
        }
    };
    assert_ne!(copy(&equivalent, handle), 0);
    assert_eq!(copy(source, handle), 0);
    assert_eq!(commonsafe_can_edit(handle), 0);
    commonsafe_lock(handle);
    assert_ne!(copy(source, handle), 0);
    assert_eq!(snapshots.len(), 1);
    Ok(())
}
