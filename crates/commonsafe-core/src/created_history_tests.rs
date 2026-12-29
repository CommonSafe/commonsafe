#![deny(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::{commonsafe_lock, register_session, Vault};
use keepass::db::{fields, Times, Value};

type Row = (usize, u32, i64);

struct FixtureSession(u64);
impl Drop for FixtureSession {
    fn drop(&mut self) {
        commonsafe_lock(self.0);
    }
}
fn required<T>(value: Option<T>, context: &'static str) -> std::io::Result<T> {
    value.ok_or_else(|| std::io::Error::other(context))
}

extern "C" fn collect(context: *mut c_void, index: usize, has_date: u32, date: i64) {
    // SAFETY: The inventory helper passes its exclusive stack Vec to the synchronous visitor and
    // no pointer escapes.
    unsafe { &mut *context.cast::<Vec<Row>>() }.push((index, has_date, date));
}

fn inventory(handle: u64, id: &[u8; 16]) -> (i32, Vec<Row>) {
    let mut rows = Vec::new();
    // SAFETY: The initialized UUID and exclusive rows Vec remain live throughout the synchronous
    // visitor.
    let status = unsafe {
        visit(
            handle,
            id.as_ptr(),
            (&mut rows as *mut Vec<Row>).cast(),
            Some(collect),
        )
    };
    (status, rows)
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn history_snapshot_preserves_fields_payloads_and_version_order_on_reopen() -> std::io::Result<()> {
    let key = Uuid::new_v4().to_string();
    let mut vault = super::super::create(&key)?;
    let mut root = vault.db.root_mut();
    let mut folder = root.add_group();
    let parent = folder.id();
    let mut entry = folder.add_entry();
    let id = entry.id().uuid().into_bytes();
    entry.set_unprotected(fields::TITLE, "Synthetic earlier version");
    entry.set_protected(fields::PASSWORD, "synthetic earlier password");
    entry.set_protected("otp", "otpauth://totp/Example?secret=JBSWY3DPEHPK3PXP");
    entry.set_protected("Custom", "synthetic protected text");
    entry.times.last_modification = None;
    entry.add_attachment("protected fixture", Value::protected(vec![0, 7, 255]));
    entry.add_attachment("historical only", Value::unprotected(vec![17, 42]));
    entry.set_icon_custom_new(vec![1, 2, 3]);

    let session = FixtureSession(required(
        register_session(vault),
        "History fixture session unavailable",
    )?);
    let handle = session.0;
    // SAFETY: The fixture UUID is a live initialized 16-byte array for this synchronous call.
    assert_eq!(unsafe { snapshot(handle, id.as_ptr()) }, 0);
    required(
        with_session_result(handle, |vault| {
            let mut entry = vault
                .db
                .entry_mut(EntryId::from_uuid(Uuid::from_bytes(id)))?;
            entry.set_unprotected(fields::TITLE, "Synthetic newer version");
            entry.set_protected(fields::PASSWORD, "synthetic newer password");
            entry.times.last_modification = Some(Times::epoch());
            entry.remove_attachment_by_name("historical only");
            Some(())
        }),
        "History fixture edit unavailable",
    )?;
    // SAFETY: The fixture UUID is a live initialized 16-byte array for this synchronous call.
    assert_eq!(unsafe { snapshot(handle, id.as_ptr()) }, 0);
    assert_eq!(inventory(handle, &id), (0, vec![(0, 1, 0), (1, 0, 0)]));
    let ciphertext = required(
        with_session_result(handle, |vault| super::super::seal(vault, || false)),
        "History fixture snapshot unavailable",
    )?;
    drop(session);
    // SAFETY: The fixture UUID remains a valid initialized 16-byte array; refusal is about
    // history/session state, not pointer validity.
    assert_eq!(unsafe { snapshot(handle, id.as_ptr()) }, 1);
    assert_eq!(inventory(handle, &id), (1, vec![]));

    let reopened = required(
        super::super::open_authored(&ciphertext, &key, || false),
        "History fixture could not reopen",
    )?;
    let current = required(
        reopened.db.entry(EntryId::from_uuid(Uuid::from_bytes(id))),
        "Current fixture entry missing",
    )?;
    let newer = required(current.historical(0), "Newer history missing")?;
    let earlier = required(current.historical(1), "Earlier history missing")?;
    assert_eq!(newer.get_title(), Some("Synthetic newer version"));
    assert_eq!(earlier.get_title(), Some("Synthetic earlier version"));
    assert_eq!(newer.get_password(), Some("synthetic newer password"));
    assert_eq!(earlier.get_password(), Some("synthetic earlier password"));
    for version in [newer, earlier] {
        assert_eq!(version.parent_id(), parent);
        assert!(version
            .fields
            .get(fields::PASSWORD)
            .is_some_and(|field| field.is_protected()));
        assert!(version
            .fields
            .get("otp")
            .is_some_and(|field| field.is_protected()));
        assert_eq!(version.get("otp"), current.get("otp"));
        assert!(version
            .fields
            .get("Custom")
            .is_some_and(|field| field.is_protected()));
        assert_eq!(version.get("Custom"), Some("synthetic protected text"));
        let payload = required(
            version.attachment_by_name("protected fixture"),
            "History fixture attachment missing",
        )?;
        assert!(payload.data.is_protected());
        assert_eq!(payload.data.get().as_slice(), &[0, 7, 255]);
        assert_eq!(payload.entries(true).count(), 3);
        assert_eq!(
            required(version.custom_icon(), "History fixture icon missing")?
                .entries(true)
                .count(),
            3
        );
    }
    assert!(required(current.historical(0), "Newer history missing")?
        .attachment_by_name("historical only")
        .is_none());
    let old_version = required(current.historical(1), "Earlier history missing")?;
    let old_payload = required(
        old_version.attachment_by_name("historical only"),
        "Historical-only attachment missing",
    )?;
    assert!(!old_payload.data.is_protected());
    assert_eq!(old_payload.data.get().as_slice(), &[17, 42]);
    assert_eq!(old_payload.entries(true).count(), 1);

    let reader_vault = Vault::open(&ciphertext, &key).map_err(|error| {
        std::io::Error::other(format!("History fixture read-only open: {error:?}"))
    })?;
    let reader_session = FixtureSession(required(
        register_session(reader_vault),
        "History fixture reader unavailable",
    )?);
    let reader = reader_session.0;
    // SAFETY: The initialized UUID still lives in the fixture; read-only session refusal is
    // separate from pointer validity.
    assert_eq!(unsafe { snapshot(reader, id.as_ptr()) }, 1);
    assert_eq!(inventory(reader, &id), (1, vec![]));
    drop(reader_session);
    Ok(())
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn history_snapshot_refuses_count_and_weight_limits_without_pruning() -> std::io::Result<()> {
    use super::super::TestSession;
    use std::io;

    let mut vault = super::super::create("Synthetic bounded history")?;
    let mut root = vault.db.root_mut();
    let id = root.add_entry().id().uuid().into_bytes();
    let large = root.add_entry().id();
    let session = TestSession::new(vault)?;
    let handle = session.0;
    for _ in 0..MAX_ENTRY_VERSIONS {
        // SAFETY: The fixture UUID is a live initialized 16-byte array for this synchronous call.
        assert_eq!(unsafe { snapshot(handle, id.as_ptr()) }, 0);
    }
    // SAFETY: The fixture UUID remains a valid initialized 16-byte array; refusal is about
    // history/session state, not pointer validity.
    assert_eq!(unsafe { snapshot(handle, id.as_ptr()) }, 1);
    assert_eq!(inventory(handle, &id).1.len(), MAX_ENTRY_VERSIONS);
    with_session_result(handle, |vault| {
        vault
            .db
            .entry_mut(large)?
            .set_protected("Custom", "x".repeat(MAX_VERSION_WEIGHT));
        Some(())
    })
    .ok_or_else(|| io::Error::other("Could not prepare the history weight fixture"))?;
    assert_eq!(
        // SAFETY: The temporary UUID remains alive for the full synchronous call and supplies all
        // 16 initialized bytes.
        unsafe { snapshot(handle, large.uuid().as_bytes().as_ptr()) },
        1
    );
    assert_eq!(inventory(handle, large.uuid().as_bytes()), (0, vec![]));
    with_session_result(handle, |vault| {
        vault.db.meta.history_max_items = Some(0);
        Some(())
    })
    .ok_or_else(|| io::Error::other("Could not set the history count fixture"))?;
    assert_eq!(
        // SAFETY: The temporary UUID remains alive for the full synchronous call and supplies all
        // 16 initialized bytes.
        unsafe { snapshot(handle, large.uuid().as_bytes().as_ptr()) },
        1
    );
    assert_eq!(inventory(handle, &id).1.len(), MAX_ENTRY_VERSIONS);
    Ok(())
}

#[test]
fn credential_edits_at_history_limit_are_atomic_and_noops_still_succeed() -> std::io::Result<()> {
    use crate::{EntryField, Error};

    let key = Uuid::new_v4().to_string();
    let mut vault = super::super::create(&key)?;
    let mut root = vault.db.root_mut();
    let mut entry = root.add_entry();
    let id = entry.id();
    entry.set_unprotected(fields::USERNAME, "Synthetic username");
    entry.set_protected(fields::PASSWORD, "Synthetic unchanged password");
    entry.set_protected(fields::NOTES, "Synthetic old notes");
    entry.add_attachment("proof.bin", Value::protected(vec![0, 17, 255]));
    entry.set_icon_custom_new(vec![1, 17, 42]);

    for _ in 0..MAX_ENTRY_VERSIONS {
        required(
            entry.snapshot_history(),
            "Fixture history snapshot unavailable",
        )?;
    }
    let session = FixtureSession(required(
        register_session(vault),
        "History-limit fixture session unavailable",
    )?);
    let handle = session.0;
    let no_op = [
        (EntryField::Username, "Synthetic username"),
        (EntryField::Password, "Synthetic unchanged password"),
    ];
    let actual = [
        (EntryField::Username, "New username"),
        (EntryField::Notes, "New notes"),
    ];
    required(
        with_session_result(handle, |vault| {
            let original = vault.db.clone();
            assert_eq!(vault.edit_fields(id, &no_op), Ok(()));
            assert_eq!(vault.edit_fields(id, &actual), Err(Error::InvalidEdit));
            assert_eq!(vault.db, original);

            let empty = vault.db.root_mut().add_entry().id();
            vault.db.meta.history_max_size = Some(1024);
            let before = vault.db.clone();
            assert_eq!(vault.edit_fields(empty, &actual), Err(Error::InvalidEdit));
            assert_eq!(vault.db, before);
            Some(())
        }),
        "History-limit fixture results unavailable",
    )?;
    drop(session);
    Ok(())
}

#[test]
fn restore_refuses_stale_inventory_invalid_positions_and_caps_without_mutation(
) -> std::io::Result<()> {
    let mut vault = super::super::create(&Uuid::new_v4().to_string())?;
    let mut root = vault.db.root_mut();
    let mut entry = root.add_entry();
    let id = entry.id();
    let bytes = id.uuid().into_bytes();
    entry.set_unprotected(fields::TITLE, "Synthetic unchanged");
    required(
        entry.snapshot_history(),
        "Fixture history snapshot unavailable",
    )?;
    let session = FixtureSession(required(
        register_session(vault),
        "Restore fixture session unavailable",
    )?);
    let handle = session.0;
    // SAFETY: The inline HistorySelection is initialized, aligned, immutable, and lives through
    // the synchronous call.
    let restore = |session, revision, position, count| unsafe {
        super::restore(
            handle,
            &HistorySelection {
                entry_id: bytes,
                session,
                revision,
                position,
                count,
            },
        )
    };
    assert_eq!(restore(handle, 0, 0, 1), 2);
    assert_eq!(inventory(handle, &bytes).1.len(), 1);
    assert_eq!(restore(0, 0, 0, 1), 1);
    assert_eq!(restore(handle, 0, 1, 1), 1);
    assert_eq!(restore(handle, 0, usize::MAX, 1), 1);
    assert_eq!(restore(handle, 0, 0, 0), 1);
    assert_eq!(restore(handle, 0, 0, MAX_ENTRY_VERSIONS + 1), 1);

    // SAFETY: The local initialized UUID array is readable for all 16 bytes during the call.
    assert_eq!(unsafe { snapshot(handle, bytes.as_ptr()) }, 0);
    assert_eq!(restore(handle, 0, 0, 1), 1);
    assert_eq!(inventory(handle, &bytes).1.len(), 2);
    required(
        with_session_result(handle, |vault| {
            vault
                .db
                .entry_mut(id)?
                .set_unprotected(fields::TITLE, "Synthetic replacement");
            vault.db.meta.history_max_items = Some(2);
            Some(())
        }),
        "Restore fixture edit unavailable",
    )?;
    assert_eq!(restore(handle, 1, 0, 2), 1);
    required(
        with_session_result(handle, |vault| {
            let entry = vault.db.entry(id)?;
            assert_eq!(entry.get_title(), Some("Synthetic replacement"));
            assert_eq!(versions(&entry).len(), 2);
            vault.db.meta.history_max_items = None;
            vault.db.meta.history_max_size = Some(1024);
            Some(())
        }),
        "Restore fixture inventory unavailable",
    )?;
    assert_eq!(restore(handle, 1, 0, 2), 1);
    required(
        with_session_result(handle, |vault| {
            let entry = vault.db.entry(id)?;
            assert_eq!(entry.get_title(), Some("Synthetic replacement"));
            assert_eq!(versions(&entry).len(), 2);
            Some(())
        }),
        "Restore fixture final inventory unavailable",
    )?;
    drop(session);
    assert_eq!(restore(handle, 1, 0, 2), 1);
    Ok(())
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn removing_one_version_also_frees_a_full_vault_budget() -> std::io::Result<()> {
    use super::super::TestSession;
    use std::io;

    let mut vault = super::super::create("Synthetic vault-wide history budget")?;
    let mut root = vault.db.root_mut();
    let pending = root.add_entry().id();
    let mut full = Vec::new();
    for _ in 0..MAX_VAULT_VERSIONS / MAX_ENTRY_VERSIONS {
        let mut entry = root.add_entry();
        full.push(entry.id());
        for _ in 0..MAX_ENTRY_VERSIONS {
            entry
                .snapshot_history()
                .ok_or_else(|| io::Error::other("Could not seed history budget"))?;
        }
    }
    let session = TestSession::new(vault)?;
    let handle = session.0;
    with_session_result(handle, |vault| {
        let info = summarize(vault, pending)?;
        assert_eq!(info.vault_versions, MAX_VAULT_VERSIONS);
        assert_eq!(info.entry_versions, 0);
        assert_eq!(info.next_capture_fits, 0);
        assert_eq!(
            vault.edit_entry(pending, crate::EntryField::Title, "Synthetic new"),
            Err(crate::Error::InvalidEdit)
        );
        Some(())
    })
    .ok_or_else(|| io::Error::other("Could not inspect initial history budget"))?;
    let entry = full
        .first()
        .ok_or_else(|| io::Error::other("No entry at history capacity"))?;
    let selection = HistorySelection {
        entry_id: entry.uuid().into_bytes(),
        session: handle,
        revision: 0,
        count: MAX_ENTRY_VERSIONS,
        position: MAX_ENTRY_VERSIONS,
    };
    // SAFETY: The initialized aligned selection is separate from the vault and remains immutably
    // borrowed during refusal.
    assert_eq!(unsafe { remove(handle, &selection) }, 1);
    let selection = HistorySelection {
        position: 0,
        ..selection
    };
    // SAFETY: The updated initialized selection remains live and immutable through the
    // synchronous removal.
    assert_eq!(unsafe { remove(handle, &selection) }, 0);
    with_session_result(handle, |vault| {
        let info = summarize(vault, pending)?;
        assert_eq!(info.vault_versions, MAX_VAULT_VERSIONS - 1);
        assert_eq!(info.next_capture_fits, 1);
        assert!(vault
            .edit_entry(pending, crate::EntryField::Title, "Synthetic new")
            .is_ok());
        assert_eq!(
            summarize(vault, pending)?.vault_versions,
            MAX_VAULT_VERSIONS
        );
        Some(())
    })
    .ok_or_else(|| io::Error::other("Could not inspect freed history budget"))?;
    Ok(())
}
