#[path = "corpus/fixtures.rs"]
pub mod fixtures;

use commonsafe_core::{CopyEditError, Error, OrdinaryEntryDraft, Vault};
use keepass::{db::fields, Database, DatabaseKey};
use std::io;

fn test_password() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn draft(password: &str) -> OrdinaryEntryDraft<'_> {
    OrdinaryEntryDraft {
        title: "First ordinary fictional entry",
        username: "new-fictional-user",
        url: "https://example.invalid",
        password,
    }
}

fn key(master: &str) -> DatabaseKey {
    DatabaseKey::new().with_password(master)
}

fn parse(bytes: &[u8], master: &str) -> io::Result<Database> {
    Database::parse(bytes, key(master)).map_err(|_| io::Error::other("fixture parse"))
}

fn check_add(source: &[u8], master: &str) -> io::Result<()> {
    let entry_password = test_password();
    let proposed = draft(&entry_password);
    let original = source.to_vec();
    let reader =
        Vault::open(source, master).map_err(|_| io::Error::other("ordinary read-first open"))?;
    let expected = parse(source, master)?;
    let (id, copy) = reader
        .add_entry_copy(source, master, proposed, || false)
        .map_err(|cause| io::Error::other(format!("Add Entry: {cause:?}")))?;
    assert_ne!(copy, original);
    assert_eq!(source, original);
    assert!(reader.entries().all(|(entry_id, _)| entry_id != id));
    assert_eq!(reader.serialize(master), Err(Error::ReadOnly));
    let mut actual = parse(&copy, master)?;
    let entry = actual
        .entry(id)
        .ok_or_else(|| io::Error::other("new entry"))?;
    assert_eq!(entry.get_title(), Some(proposed.title));
    assert_eq!(entry.get_username(), Some(proposed.username));
    assert_eq!(entry.get_url(), Some(proposed.url));
    assert_eq!(entry.get_password(), Some(proposed.password));
    assert!(entry
        .fields
        .get(fields::PASSWORD)
        .is_some_and(|value| value.is_protected()));
    assert_eq!(entry.parent().id(), actual.root().id());
    // Removing only the freshly added entry must restore the entire original model.
    actual
        .entry_mut(id)
        .ok_or_else(|| io::Error::other("new entry"))?
        .remove();
    assert!(actual == expected, "pre-existing modeled data changed");
    let reopened =
        Vault::open(&copy, master).map_err(|_| io::Error::other("separate read-only reopen"))?;
    assert!(reopened
        .entries()
        .any(|(entry_id, title)| entry_id == id && title == proposed.title));
    assert_eq!(reopened.serialize(master), Err(Error::ReadOnly));
    Ok(())
}

#[test]
fn add_first_entry_to_new_empty_ordinary_vault() -> io::Result<()> {
    let master = test_password();
    let empty =
        Vault::create_empty(&master, || false).map_err(|_| io::Error::other("new empty vault"))?;
    check_add(&empty, &master)
}

#[test]
fn ordinary_add_preserves_existing_model_across_supported_profiles() -> io::Result<()> {
    for (_, source) in fixtures::MATRIX {
        check_add(source, fixtures::MASTER)?;
    }
    Ok(())
}

#[test]
fn ordinary_add_refuses_invalid_stale_wrong_key_or_cancelled_source() -> io::Result<()> {
    let entry_password = test_password();
    let proposed = draft(&entry_password);
    let (_, source) = fixtures::MATRIX
        .first()
        .ok_or_else(|| io::Error::other("matrix"))?;
    let (_, other) = fixtures::MATRIX
        .get(1)
        .ok_or_else(|| io::Error::other("matrix"))?;
    let reader = Vault::open(source, fixtures::MASTER).map_err(|_| io::Error::other("open"))?;
    assert_eq!(
        reader.add_entry_copy(source, fixtures::MASTER, proposed, || true),
        Err(CopyEditError::Cancelled)
    );
    assert!(reader
        .add_entry_copy(source, &test_password(), proposed, || false)
        .is_err());
    assert!(reader
        .add_entry_copy(other, fixtures::MASTER, proposed, || false)
        .is_err());
    let invalid = OrdinaryEntryDraft {
        title: "  ",
        ..proposed
    };
    assert_eq!(
        reader.add_entry_copy(source, fixtures::MASTER, invalid, || false),
        Err(CopyEditError::InvalidEdit)
    );
    let legacy =
        Vault::open(fixtures::V4_0, fixtures::MASTER).map_err(|_| io::Error::other("legacy"))?;
    assert!(legacy
        .add_entry_copy(fixtures::V4_0, fixtures::MASTER, proposed, || false)
        .is_err());
    assert_eq!(reader.serialize(fixtures::MASTER), Err(Error::ReadOnly));
    Ok(())
}

#[test]
fn add_entry_abi_binds_exact_source_and_rejects_locked_or_cancelled_session() -> io::Result<()> {
    use commonsafe_core::{
        commonsafe_add_entry_copy, commonsafe_can_edit, commonsafe_lock, commonsafe_open,
        OrdinaryEntryDraftInput, OrdinaryUtf8Input,
    };
    use std::{ffi::c_void, ptr};

    extern "C" fn receive(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: The test owns the exclusive output vector and callback borrows initialized ciphertext.
        let snapshots = unsafe { &mut *context.cast::<Vec<Vec<u8>>>() };
        // SAFETY: The callback's bounded immutable span lives throughout this invocation.
        snapshots.push(unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec());
    }
    extern "C" fn cancelled(_: *mut c_void) -> i32 {
        1
    }
    fn span(value: &str) -> OrdinaryUtf8Input {
        OrdinaryUtf8Input {
            data: value.as_ptr(),
            length: value.len(),
        }
    }
    let entry_password = test_password();
    let proposed = draft(&entry_password);
    let input = OrdinaryEntryDraftInput {
        title: span(proposed.title),
        username: span(proposed.username),
        url: span(proposed.url),
        password: span(proposed.password),
    };
    let (_, source) = fixtures::MATRIX
        .first()
        .ok_or_else(|| io::Error::other("matrix"))?;
    let mut equivalent = Vec::new();
    parse(source, fixtures::MASTER)?
        .save(&mut equivalent, key(fixtures::MASTER))
        .map_err(|_| io::Error::other("fixture save"))?;
    assert_ne!(source, &equivalent.as_slice());
    let mut handle = 0;
    // SAFETY: Immutable public fixture spans and distinct writable handle live for the call.
    let status = unsafe {
        commonsafe_open(
            source.as_ptr(),
            source.len(),
            fixtures::MASTER.as_ptr(),
            fixtures::MASTER.len(),
            &mut handle,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(commonsafe_can_edit(handle), 0);
    let mut snapshots: Vec<Vec<u8>> = Vec::new();
    let mut add = |data: &[u8],
                   input: *const OrdinaryEntryDraftInput,
                   check: Option<extern "C" fn(*mut c_void) -> i32>| {
        // SAFETY: All accepted immutable spans, draft and distinct output context live throughout the call.
        unsafe {
            commonsafe_add_entry_copy(
                handle,
                data.as_ptr(),
                data.len(),
                fixtures::MASTER.as_ptr(),
                fixtures::MASTER.len(),
                input,
                ptr::null_mut(),
                check,
                ptr::from_mut(&mut snapshots).cast(),
                Some(receive),
            )
        }
    };
    assert_ne!(add(&equivalent, &input, None), 0);
    assert_ne!(add(source, ptr::null(), None), 0);
    assert_ne!(add(source, &input, Some(cancelled)), 0);
    assert_eq!(add(source, &input, None), 0);
    assert_eq!(commonsafe_can_edit(handle), 0);
    commonsafe_lock(handle);
    assert_ne!(add(source, &input, None), 0);
    assert_eq!(snapshots.len(), 1);
    let copy = snapshots
        .first()
        .ok_or_else(|| io::Error::other("new ciphertext"))?;
    let reopened = Vault::open(copy, fixtures::MASTER).map_err(|_| io::Error::other("reopen"))?;
    assert!(reopened.entries().any(|(_, title)| title == proposed.title));
    Ok(())
}
