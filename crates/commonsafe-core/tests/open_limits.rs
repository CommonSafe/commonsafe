use commonsafe_core::{commonsafe_max_database_bytes, Error, Vault};
use keepass::{config::KdfConfig, Database, DatabaseKey};

const MASTER: &str = "synthetic-resource-test";

fn with_nested_groups(group: &mut keepass::db::GroupMut<'_>, remaining: usize) {
    if let Some(next) = remaining.checked_sub(1) {
        with_nested_groups(&mut group.add_group(), next);
    }
}

#[test]
fn opens_ordinary_synthetic_xml_and_rejects_excessive_depth(
) -> Result<(), keepass::db::DatabaseSaveError> {
    let mut database = Database::new();
    database.config.kdf_config = KdfConfig::Aes { rounds: 1000 };
    let mut bytes = Vec::new();
    database.save(&mut bytes, DatabaseKey::new().with_password(MASTER))?;
    assert!(Vault::open(&bytes, MASTER).is_ok());

    with_nested_groups(&mut database.root_mut(), 50);
    bytes.clear();
    database.save(&mut bytes, DatabaseKey::new().with_password(MASTER))?;
    assert!(matches!(
        Vault::open(&bytes, MASTER),
        Err(Error::InvalidDatabase)
    ));
    Ok(())
}

#[test]
fn shares_ciphertext_limit_with_native_clients() {
    let bytes = vec![0; commonsafe_max_database_bytes() + 1];
    assert!(matches!(
        Vault::open(&bytes, MASTER),
        Err(Error::InvalidDatabase)
    ));
}

#[test]
fn rejects_same_thread_callback_reentry_and_keeps_the_original_session() {
    use commonsafe_core::{
        commonsafe_can_edit, commonsafe_lock, commonsafe_open, commonsafe_visit, FIXTURE,
    };
    use std::ffi::c_void;

    struct Check {
        handle: u64,
        nested: i32,
    }

    extern "C" fn visit(context: *mut c_void, _: *const u8, _: usize, _: *const u8, _: usize) {
        // SAFETY: The test passes its live exclusive Check stack context to the synchronous
        // callback; no pointer escapes.
        let check = unsafe { &mut *context.cast::<Check>() };
        check.nested = commonsafe_can_edit(check.handle);
        commonsafe_lock(check.handle);
    }

    let mut handle = 0;
    let master = b"commonsafe-test";
    assert_eq!(
        // SAFETY: The fixture and master literal are readable for their exact lengths, and handle
        // is separate exclusive aligned output.
        unsafe {
            commonsafe_open(
                FIXTURE.as_ptr(),
                FIXTURE.len(),
                master.as_ptr(),
                master.len(),
                &mut handle,
            )
        },
        0
    );
    let mut check = Check { handle, nested: -1 };
    // SAFETY: Null query has length zero and check remains a live exclusive stack context
    // throughout the synchronous visitor.
    let status = unsafe {
        commonsafe_visit(
            handle,
            std::ptr::null(),
            0,
            (&mut check as *mut Check).cast(),
            Some(visit),
        )
    };
    assert_eq!(status, 0);
    assert_eq!(check.nested, 0);
    assert_eq!(commonsafe_can_edit(handle), 1);
    commonsafe_lock(handle);
    assert_eq!(commonsafe_can_edit(handle), 0);
}

#[test]
fn rejects_a_valid_synthetic_vault_outside_the_supported_kdf_profile(
) -> Result<(), keepass::db::DatabaseSaveError> {
    let mut database = Database::new();
    let KdfConfig::Argon2 {
        ref mut iterations, ..
    } = database.config.kdf_config
    else {
        panic!("expected the fixture generator's Argon2 configuration");
    };
    *iterations = 65;
    let mut bytes = Vec::new();
    database.save(&mut bytes, DatabaseKey::new().with_password(MASTER))?;
    assert!(matches!(
        Vault::open(&bytes, MASTER),
        Err(Error::InvalidDatabase)
    ));
    Ok(())
}

#[test]
fn wipes_current_and_historical_values_and_metadata() -> std::io::Result<()> {
    use keepass::db::{fields, CustomDataItem, CustomDataValue};

    let mut database = Database::new();
    database.meta.default_username = Some("synthetic metadata".into());
    let entry_id = {
        let mut root = database.root_mut();
        let mut entry = root.add_entry();
        entry.set_unprotected(fields::PASSWORD, "synthetic history");
        let historical = (*entry).clone();
        entry
            .history
            .get_or_insert_with(Default::default)
            .add_entry(historical);
        entry.set_unprotected(fields::PASSWORD, "synthetic current");
        entry.custom_data.insert(
            "synthetic key".into(),
            CustomDataItem {
                value: Some(CustomDataValue::String("synthetic value".into())),
                last_modification_time: None,
            },
        );
        entry.id()
    };
    database.wipe_owned_plaintext();
    let entry = database
        .entry(entry_id)
        .ok_or_else(|| std::io::Error::other("Find fictional metadata fixture entry"))?;
    assert!(entry.fields.is_empty() && entry.custom_data.is_empty());
    let history = entry
        .history
        .as_ref()
        .ok_or_else(|| std::io::Error::other("Find fictional metadata fixture history"))?;
    assert!(history
        .get_entries()
        .first()
        .ok_or_else(|| std::io::Error::other("Read fictional metadata fixture history"))?
        .fields
        .is_empty());
    assert!(database.meta.default_username.is_none());
    Ok(())
}
