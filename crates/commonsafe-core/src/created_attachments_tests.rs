#![deny(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::created_model::{create, open_authored, seal};
use std::io;

fn required<T>(value: Option<T>, context: &'static str) -> io::Result<T> {
    value.ok_or_else(|| io::Error::other(context))
}

struct Session(u64);
impl Session {
    fn try_new(vault: Vault) -> io::Result<Self> {
        crate::register_session(vault)
            .map(Self)
            .ok_or_else(|| io::Error::other("Could not register synthetic attachment fixture"))
    }

    fn apply(&self, id: &[u8; 16], edits: &[AttachmentEdit]) -> i32 {
        // SAFETY: Each fixture keeps the backing names and payloads alive across the synchronous
        // apply. The UUID and aligned edit slice are initialized immutable borrows.
        unsafe { apply(self.0, id.as_ptr(), edits.as_ptr(), edits.len()) }
    }

    fn list(&self, id: &[u8; 16]) -> (i32, Vec<(String, usize, u32)>) {
        let mut results: Vec<(String, usize, u32)> = Vec::new();
        extern "C" fn callback(
            context: *mut c_void,
            key: *const u8,
            len: usize,
            size: usize,
            protection: u32,
        ) {
            // SAFETY: The test lends its only reference to the metadata results Vec.
            let out = unsafe { &mut *context.cast::<Vec<(String, usize, u32)>>() };
            // SAFETY: The synchronous visitor borrows an initialized name span.
            let key = unsafe { std::slice::from_raw_parts(key, len) };
            out.push((String::from_utf8_lossy(key).into_owned(), size, protection));
        }
        let context = (&mut results as *mut Vec<(String, usize, u32)>).cast();
        // SAFETY: The UUID array and exclusive typed results vector live through the call.
        let result = unsafe { visit(self.0, id.as_ptr(), context, Some(callback)) };
        (result, results)
    }

    fn read(&self, id: &[u8; 16], name: &str) -> (i32, Option<Vec<u8>>) {
        extern "C" fn callback(context: *mut c_void, bytes: *const u8, len: usize) {
            // SAFETY: Context is the exclusive borrow of the result Option from Session::read.
            let out = unsafe { &mut *context.cast::<Option<Vec<u8>>>() };
            // SAFETY: The initialized attachment byte span is valid even if empty and is copied here.
            *out = Some(unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec());
        }
        let mut bytes: Option<Vec<u8>> = None;
        let output = (&mut bytes as *mut Option<Vec<u8>>).cast();
        // SAFETY: The UUID and name spans are live and immutable, and the Option output is
        // separate exclusive callback storage.
        let result = unsafe {
            read(
                self.0,
                id.as_ptr(),
                name.as_ptr(),
                name.len(),
                output,
                Some(callback),
            )
        };
        (result, bytes)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        crate::commonsafe_lock(self.0);
    }
}

fn operation(kind: u32, protected: u32, name: &str, argument: &[u8]) -> AttachmentEdit {
    AttachmentEdit {
        operation: kind,
        protected_value: protected,
        name: name.as_ptr(),
        name_len: name.len(),
        argument: argument.as_ptr(),
        argument_len: argument.len(),
    }
}

#[test]
fn selected_attachment_transactions_preserve_history_and_encrypted_generations() -> io::Result<()> {
    let password = "Synthetic attachment model";
    let mut vault = create(password)?;
    let mut root = vault.db.root_mut();
    let mut first = root.add_entry();
    let id = first.id().uuid().into_bytes();
    first.add_attachment("Shared.bin", Value::protected(vec![0, 7, 255]));
    let historical = (*first).clone();
    first
        .history
        .get_or_insert_with(Default::default)
        .add_entry(historical);
    let other = root.add_entry().id().uuid().into_bytes();
    // Model-only synthetic fixture construction. Open the authenticated seed to
    // build reverse history links before the real app-owned editing operations.
    let seed = vault
        .save_snapshot()
        .map_err(|error| io::Error::other(format!("Fixture seed snapshot: {error:?}")))?;
    let editor = Session::try_new(required(
        open_authored(&seed, password, || false),
        "Fixture seed could not reopen",
    )?)?;

    assert_eq!(editor.list(&id), (0, vec![("Shared.bin".into(), 3, 1)]));
    assert_eq!(editor.read(&other, "Shared.bin"), (1, None));
    assert_eq!(editor.read(&id, "shared.bin"), (1, None));
    assert_eq!(
        editor.apply(&id, &[operation(2, 1, "Shared.bin", &[0, 7, 255])]),
        0
    );
    assert_eq!(
        editor.apply(
            &id,
            &[
                operation(2, 0, "Shared.bin", b"new"),
                operation(1, 1, "Empty.bin", b""),
                operation(1, 0, "Référence 東京.bin", b"\x00\xFF"),
            ]
        ),
        0
    );
    assert_eq!(
        editor.apply(
            &id,
            &[
                operation(4, 0, "Shared.bin", b""),
                operation(3, 0, "Empty.bin", "RÉFÉRENCE 東京.BIN".as_bytes()),
            ]
        ),
        1
    );
    assert_eq!(editor.read(&id, "Shared.bin"), (0, Some(b"new".to_vec())));
    assert_eq!(editor.read(&id, "Empty.bin"), (0, Some(vec![])));
    assert_eq!(
        editor.apply(
            &id,
            &[
                operation(3, 0, "Shared.bin", b"shared.BIN"),
                operation(4, 0, "Empty.bin", b""),
            ]
        ),
        0
    );
    assert_eq!(editor.read(&id, "Empty.bin"), (1, None));

    let saved = required(
        with_session_result(editor.0, |vault| seal(vault, || false)),
        "Fixture attachment snapshot unavailable",
    )?;
    let old = Vault::open(&seed, password)
        .map_err(|error| io::Error::other(format!("Fixture original open: {error:?}")))?;
    let entry_id = EntryId::from_uuid(Uuid::from_bytes(id));
    let old_entry = required(old.db.entry(entry_id), "Fixture original entry missing")?;
    let old_attachment = required(
        old_entry.attachment_by_name("Shared.bin"),
        "Fixture original attachment missing",
    )?;
    assert!(old_attachment.data.is_protected());
    assert_eq!(old_attachment.data.get(), &[0, 7, 255]);
    let imported = Session::try_new(
        Vault::open(&saved, password)
            .map_err(|error| io::Error::other(format!("Fixture read-only open: {error:?}")))?,
    )?;
    assert_eq!(imported.list(&id), (1, vec![]));
    assert_eq!(imported.read(&id, "shared.BIN"), (1, None));
    assert_eq!(
        imported.apply(&id, &[operation(4, 0, "shared.BIN", b"")]),
        1
    );

    let new = required(
        open_authored(&saved, password, || false),
        "Fixture saved attachments could not reopen",
    )?;
    let live = required(new.db.entry(entry_id), "Fixture saved entry missing")?;
    let replacement = required(
        live.attachment_by_name("shared.BIN"),
        "Fixture renamed attachment missing",
    )?;
    let before_rename = required(live.historical(0), "Fixture rename history missing")?;
    assert!(required(
        before_rename.attachment_by_name("Empty.bin"),
        "Fixture empty historical attachment missing"
    )?
    .data
    .get()
    .is_empty());
    assert_eq!(
        required(
            before_rename.attachment_by_name("Shared.bin"),
            "Fixture prior name missing"
        )?
        .id(),
        replacement.id()
    );
    let historical = required(live.historical(1), "Fixture prior history missing")?;
    let shared = required(
        historical.attachment_by_name("Shared.bin"),
        "Fixture prior attachment missing",
    )?;
    assert_eq!(
        required(
            required(live.historical(2), "Fixture oldest history missing")?
                .attachment_by_name("Shared.bin"),
            "Fixture oldest attachment missing"
        )?
        .id(),
        shared.id()
    );
    assert!(live.historical(3).is_none());
    assert_ne!(replacement.id(), shared.id());
    assert!(!replacement.data.is_protected());
    assert!(shared.data.is_protected());
    assert_eq!(shared.data.get().as_slice(), &[0, 7, 255]);
    assert_eq!(shared.entries(false).count(), 0);
    assert_eq!(shared.entries(true).count(), 2);

    let new = Session::try_new(new)?;
    assert_eq!(new.read(&id, "Référence 東京.bin"), (0, Some(vec![0, 255])));
    crate::commonsafe_lock(editor.0);
    assert_eq!(editor.list(&id), (1, vec![]));
    assert_eq!(editor.read(&id, "shared.BIN"), (1, None));
    assert_eq!(editor.apply(&id, &[operation(4, 0, "shared.BIN", b"")]), 1);
    assert_eq!(new.read(&id, "shared.BIN"), (0, Some(b"new".to_vec())));
    Ok(())
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn attachment_edits_refuse_invalid_names_and_bound_requests_and_retained_bytes() -> io::Result<()> {
    let mut vault = create("Synthetic attachment limits")?;
    let mut root = vault.db.root_mut();
    let first = root.add_entry().id().uuid().into_bytes();
    let second = root.add_entry().id().uuid().into_bytes();
    let third = root.add_entry().id().uuid().into_bytes();
    let editor = Session::try_new(vault)?;

    for name in [
        "..",
        ".",
        "  ",
        "a/b",
        "a\\b",
        "C:note",
        "bad\0name",
        &"x".repeat(256),
    ] {
        assert_eq!(editor.apply(&first, &[operation(1, 1, name, b"")]), 1);
    }
    let invalid = AttachmentEdit {
        argument: std::ptr::null(),
        argument_len: 1,
        ..operation(1, 0, "Invalid.bin", b"")
    };
    assert_eq!(
        editor.apply(
            &first,
            &[operation(1, 1, "Will not be saved", b""), invalid]
        ),
        1
    );
    assert_eq!(editor.list(&first), (0, vec![]));

    let payload = vec![42; MAX_ITEM_BYTES];
    let start = (0..4)
        .map(|index| format!("Payload {index}.bin"))
        .collect::<Vec<_>>();
    let fill = start
        .iter()
        .map(|name| operation(1, 1, name, &payload))
        .collect::<Vec<_>>();
    assert_eq!(editor.apply(&first, &fill), 0);
    assert_eq!(
        editor.apply(&second, &[operation(1, 1, "Overflow.bin", &[1])]),
        1
    );
    assert_eq!(editor.list(&second), (0, vec![]));
    let first_name = start
        .first()
        .ok_or_else(|| io::Error::other("Missing first attachment fixture"))?;
    assert_eq!(
        editor.apply(
            &first,
            &[operation(2, 1, first_name, &vec![0; MAX_ITEM_BYTES + 1])]
        ),
        1
    );
    assert_eq!(editor.read(&first, first_name), (0, Some(payload)));

    let names = (0..MAX_NAMES)
        .map(|index| format!("Name {index}"))
        .collect::<Vec<_>>();
    let rows = names
        .iter()
        .map(|name| operation(1, 0, name, b""))
        .collect::<Vec<_>>();
    let mut too_many = names
        .iter()
        .map(|name| operation(1, 0, name, b""))
        .collect::<Vec<_>>();
    too_many.push(operation(1, 0, "extra", b""));
    assert_eq!(editor.apply(&second, &too_many), 1);
    assert_eq!(editor.apply(&second, &rows), 0);
    assert_eq!(
        editor.apply(&second, &[operation(1, 0, "One extra", b"")]),
        1
    );
    let (partial, _) = rows
        .split_first_chunk::<12>()
        .ok_or_else(|| io::Error::other("Missing attachment fixture rows"))?;
    assert_eq!(editor.apply(&third, partial), 0);
    assert_eq!(
        editor.apply(&third, &[operation(1, 0, "Pool overflow", b"")]),
        1
    );
    assert_eq!(editor.list(&third).1.len(), 12);
    Ok(())
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn net_attachment_noops_skip_history_and_retained_binaries_count_against_budget() -> io::Result<()>
{
    let mut vault = create("Synthetic attachment atomicity")?;
    let mut root = vault.db.root_mut();
    let mut target = root.add_entry();
    let id = target.id();
    let bytes = id.uuid().into_bytes();
    let filled = vec![42; MAX_ITEM_BYTES];
    target.add_attachment("Existing", Value::protected(filled.clone()));
    let mut other = root.add_entry();
    for name in ["One", "Two", "Three"] {
        other.add_attachment(name, Value::unprotected(filled.clone()));
    }
    vault.db.meta.history_max_items = Some(0);
    let original = vault.db.clone();
    let editor = Session::try_new(vault)?;
    let apply = |edits: &[AttachmentEdit]| editor.apply(&bytes, edits);
    assert_eq!(apply(&[operation(2, 1, "Existing", &filled)]), 0);
    assert_eq!(
        apply(&[
            operation(3, 0, "Existing", b"Renamed"),
            operation(1, 1, "Scratch", b""),
            operation(4, 0, "Scratch", b""),
            operation(3, 0, "Renamed", b"Existing"),
        ]),
        0,
    );
    assert_eq!(
        apply(&[
            operation(4, 0, "Existing", b""),
            operation(1, 1, "Existing", &filled),
        ]),
        0,
    );
    assert_eq!(apply(&[operation(3, 0, "Existing", b"Refused")]), 1);
    with_session_result(editor.0, |vault| {
        assert_eq!(vault.db, original);
        vault.db.meta.history_max_items = None;
        Some(())
    })
    .ok_or_else(|| {
        io::Error::other("Could not verify that attachment no-ops left the fixture unchanged")
    })?;

    // A replacement would fit in the live-only trial, but not when the
    // preceding binary must remain recoverable in the history pool.
    let replacement = vec![13; MAX_ITEM_BYTES];
    assert_eq!(apply(&[operation(2, 0, "Existing", &replacement)]), 1);
    with_session_result(editor.0, |vault| {
        let entry = vault.db.entry(id)?;
        assert!(entry.historical(0).is_none());
        let payload = entry.attachment_by_name("Existing")?;
        assert!(payload.data.is_protected());
        assert_eq!(payload.data.get(), &filled);
        assert_eq!(vault.db.num_attachments(), 4);
        vault.db.meta.history_max_size = Some(512);
        Some(())
    })
    .ok_or_else(|| io::Error::other("Could not inspect the retained attachment fixture"))?;
    assert_eq!(apply(&[operation(4, 0, "Existing", b"")]), 1);
    assert_eq!(
        editor.list(&bytes),
        (0, vec![("Existing".into(), MAX_ITEM_BYTES, 1)])
    );
    with_session_result(editor.0, |vault| {
        let mut entry = vault.db.entry_mut(id)?;
        // Build an inconsistent graph without calling the normal snapshot
        // API. Its extra history record has no attachment back-reference.
        let orphan = (*entry).clone();
        entry
            .history
            .get_or_insert_with(Default::default)
            .add_entry(orphan);
        Some(())
    })
    .ok_or_else(|| {
        io::Error::other("Could not prepare the existing inconsistent attachment fixture")
    })?;
    let broken = with_session_result(editor.0, |vault| Some(vault.db.clone()))
        .ok_or_else(|| io::Error::other("Could not capture the inconsistent attachment fixture"))?;
    assert_eq!(apply(&[operation(3, 0, "Existing", b"Refused")]), 1);
    with_session_result(editor.0, |vault| {
        assert_eq!(vault.db, broken);
        Some(())
    })
    .ok_or_else(|| {
        io::Error::other("Could not verify the original inconsistent attachment fixture")
    })?;
    Ok(())
}
