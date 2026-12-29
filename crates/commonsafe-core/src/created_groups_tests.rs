#![deny(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::created_model::{create, open_authored, seal};
use keepass::db::{fields, Value};
use std::io;

fn required<T>(value: Option<T>, context: &'static str) -> io::Result<T> {
    value.ok_or_else(|| io::Error::other(context))
}

fn uuid(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn change(operation: u32, id: Uuid, parent: Uuid, name: &'static str) -> GroupEdit {
    GroupEdit {
        operation,
        id: id.into_bytes(),
        parent: parent.into_bytes(),
        name: name.as_ptr(),
        name_len: name.len(),
    }
}

struct Session(u64);
impl Session {
    fn new(vault: Vault) -> io::Result<Self> {
        required(
            crate::register_session(vault),
            "Synthetic hierarchy session unavailable",
        )
        .map(Self)
    }

    fn apply(&self, edits: &[GroupEdit]) -> i32 {
        // SAFETY: The test supplies a live slice of initialized edits; change uses static names,
        // which outlive this synchronous call.
        unsafe { apply(self.0, edits.as_ptr(), edits.len()) }
    }

    fn root(&self) -> io::Result<Uuid> {
        with_session_result(self.0, |vault| Some(vault.db.root().id().uuid()))
            .ok_or_else(|| io::Error::other("Synthetic hierarchy has no active root"))
    }

    fn rows(&self) -> (i32, Vec<Row>) {
        extern "C" fn capture(
            context: *mut c_void,
            kind: u32,
            id: *const u8,
            parent: *const u8,
            previous: *const u8,
            name: *const u8,
            len: usize,
        ) {
            let uuid = |bytes: *const u8| {
                (!bytes.is_null())
                    // SAFETY: The visitor guarantees every non-null UUID has 16 initialized bytes
                    // during this callback; null was excluded.
                    .then(|| Uuid::from_bytes(unsafe { bytes.cast::<[u8; 16]>().read() }))
            };
            // SAFETY: rows passes its exclusive live Vec context and the visitor is synchronous
            // and nonreentrant.
            let output = unsafe { &mut *context.cast::<Vec<Row>>() };
            // SAFETY: The visitor provides a live name byte span of exactly len (including a
            // valid pointer for empty strings); only copied here.
            let name = unsafe { std::slice::from_raw_parts(name, len) };
            output.push(Row(
                kind,
                uuid(id),
                uuid(parent),
                uuid(previous),
                String::from_utf8_lossy(name).into_owned(),
            ));
        }
        let mut output: Vec<Row> = Vec::new();
        // SAFETY: output is a live exclusive stack Vec and capture only copies borrowed callback
        // data synchronously.
        let result = unsafe { visit(self.0, (&mut output as *mut Vec<Row>).cast(), Some(capture)) };
        (result, output)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        crate::commonsafe_lock(self.0);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Row(u32, Option<Uuid>, Option<Uuid>, Option<Uuid>, String);

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn hierarchy_batches_reject_root_cycles_missing_parents_and_depth_overflow_atomically(
) -> io::Result<()> {
    let session = Session::new(create(&Uuid::new_v4().to_string())?)?;
    let root = session.root()?;
    let nil = Uuid::nil();
    assert_eq!(
        session.apply(&[
            change(1, uuid(10), root, "Duplicate"),
            change(1, uuid(11), root, "Duplicate"),
            change(1, uuid(12), uuid(10), "Child"),
        ]),
        0
    );
    let original = session.rows();
    assert_eq!(original.0, 0);
    assert!(original.1.contains(&Row(
        1,
        Some(uuid(12)),
        Some(uuid(10)),
        None,
        "Child".into()
    )));

    for invalid in [
        change(2, root, nil, "Root cannot rename"),
        change(3, root, uuid(11), ""),
        change(3, uuid(10), uuid(10), ""),
        change(3, uuid(10), uuid(12), ""),
        change(3, uuid(10), uuid(500), ""),
        change(3, uuid(500), root, ""),
        change(4, uuid(10), root, ""),
        change(1, uuid(500), uuid(999), "No parent"),
        change(1, uuid(10), root, "UUID reused"),
        change(1, nil, root, "Nil UUID"),
        change(2, uuid(12), nil, "bad\nname"),
    ] {
        assert_eq!(
            session.apply(&[change(2, uuid(11), nil, "Must roll back"), invalid]),
            1
        );
        assert_eq!(session.rows(), original);
    }

    let mut parent = root;
    let chain = (100..100 + MAX_DEPTH as u128)
        .map(|number| {
            let id = uuid(number);
            let edit = change(1, id, parent, "Nested");
            parent = id;
            edit
        })
        .collect::<Vec<_>>();
    assert_eq!(session.apply(&chain), 0);
    let deepest = session.rows();
    assert_eq!(
        session.apply(&[change(1, uuid(200), parent, "Too deep")]),
        1
    );
    assert_eq!(session.apply(&[change(3, uuid(10), parent, "")]), 1);
    assert_eq!(session.rows(), deepest);
    crate::commonsafe_lock(session.0);
    assert_eq!(session.rows(), (1, vec![]));
    assert_eq!(session.apply(&[change(3, uuid(12), root, "")]), 1);
    Ok(())
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn hierarchy_enforces_the_group_inventory_and_reserves_tombstoned_ids() -> io::Result<()> {
    let mut vault = create(&Uuid::new_v4().to_string())?;
    let deleted = uuid(9999);
    let id_of_entry = vault.db.root_mut().add_entry().id().uuid();
    vault
        .db
        .deleted_objects
        .insert(deleted, Some(Times::epoch()));
    let session = Session::new(vault)?;
    let root = session.root()?;
    assert_eq!(
        session.apply(&[change(1, deleted, root, "Deleted identity")]),
        1
    );
    assert_eq!(
        session.apply(&[change(1, id_of_entry, root, "Entry identity")]),
        1
    );
    let children = (1..MAX_GROUPS)
        .map(|i| change(1, uuid(10_000 + i as u128), root, "Synthetic group"))
        .collect::<Vec<_>>();
    assert_eq!(session.apply(&children), 1);
    for chunk in children.chunks(MAX_EDITS) {
        assert_eq!(session.apply(chunk), 0);
    }
    assert_eq!(
        session.apply(&[change(1, uuid(20_000), root, "Too many groups")]),
        1
    );
    assert_eq!(session.rows().1.len(), MAX_GROUPS + 1);
    Ok(())
}

#[test]
fn group_and_entry_moves_reopen_with_history_and_protected_data_intact() -> io::Result<()> {
    let password = Uuid::new_v4().to_string();
    let mut vault = create(&password)?;
    let mut root = vault.db.root_mut();
    let mut left = root
        .add_group_with_id(GroupId::from_uuid(uuid(10)))
        .map_err(|error| io::Error::other(format!("Fixture left group: {error:?}")))?;
    left.name = "Left".into();
    let mut child = left
        .add_group_with_id(GroupId::from_uuid(uuid(12)))
        .map_err(|error| io::Error::other(format!("Fixture child group: {error:?}")))?;
    child.name = "Child".into();
    child.notes = Some("Retained group notes".into());
    child.tags.push("group-tag".into());
    let mut entry = child
        .add_entry_with_id(EntryId::from_uuid(uuid(30)))
        .map_err(|error| io::Error::other(format!("Fixture entry: {error:?}")))?;
    entry.set_unprotected(fields::TITLE, "Historical entry");
    entry.set_protected("Custom", "retained synthetic value");
    entry.tags.push("entry-tag".into());
    entry.add_attachment("fixture.bin", Value::protected(vec![0, 5, 255]));
    let original_history = (*entry).clone();
    entry
        .history
        .get_or_insert_with(Default::default)
        .add_entry(original_history);
    entry.set_unprotected(fields::TITLE, "Live entry");
    let mut right = root
        .add_group_with_id(GroupId::from_uuid(uuid(11)))
        .map_err(|error| io::Error::other(format!("Fixture right group: {error:?}")))?;
    right.name = "Right".into();
    let seed = vault
        .save_snapshot()
        .map_err(|error| io::Error::other(format!("Fixture snapshot: {error:?}")))?;
    let session = Session::new(required(
        open_authored(&seed, &password, || false),
        "Fixture seed could not reopen",
    )?)?;

    assert_eq!(
        session.apply(&[
            change(3, uuid(12), uuid(11), ""),
            change(4, uuid(30), uuid(10), ""),
            change(2, uuid(12), Uuid::nil(), "Renamed 東京"),
            change(3, uuid(12), uuid(11), ""),
            change(4, uuid(30), uuid(10), ""),
        ]),
        0
    );
    let saved = required(
        with_session_result(session.0, |vault| seal(vault, || false)),
        "Fixture hierarchy could not seal",
    )?;
    let reopened = required(
        open_authored(&saved, &password, || false),
        "Saved hierarchy could not reopen",
    )?;
    let group = required(
        reopened.db.group(GroupId::from_uuid(uuid(12))),
        "Saved child group missing",
    )?;
    assert_eq!(group.name, "Renamed 東京");
    assert_eq!(group.tags, ["group-tag"]);
    assert_eq!(group.notes.as_deref(), Some("Retained group notes"));
    assert_eq!(group.parent_id(), Some(GroupId::from_uuid(uuid(11))));
    assert_eq!(
        group.previous_parent_id(),
        Some(GroupId::from_uuid(uuid(10)))
    );
    let entry = required(
        reopened.db.entry(EntryId::from_uuid(uuid(30))),
        "Saved entry missing",
    )?;
    assert_eq!(entry.parent_id(), GroupId::from_uuid(uuid(10)));
    assert_eq!(
        entry.previous_parent_id(),
        Some(GroupId::from_uuid(uuid(12)))
    );
    assert_eq!(entry.tags, ["entry-tag"]);
    assert_eq!(entry.get("Custom"), Some("retained synthetic value"));
    assert!(entry
        .fields
        .get("Custom")
        .is_some_and(|field| field.is_protected()));
    let history = required(entry.historical(0), "Fixture history missing")?;
    assert_eq!(history.get_title(), Some("Historical entry"));
    assert_eq!(history.parent_id(), entry.parent_id());
    assert_eq!(history.previous_parent_id(), None);
    assert_eq!(history.get("Custom"), Some("retained synthetic value"));
    let attachment = required(
        entry.attachment_by_name("fixture.bin"),
        "Fixture attachment missing",
    )?;
    assert!(attachment.data.is_protected());
    assert_eq!(attachment.data.get().as_slice(), &[0, 5, 255]);
    assert_eq!(
        required(
            history.attachment_by_name("fixture.bin"),
            "Fixture historical attachment missing"
        )?
        .id(),
        attachment.id()
    );
    assert_eq!(attachment.entries(true).count(), 2);
    let reader = Session::new(
        Vault::open(&saved, &password)
            .map_err(|error| io::Error::other(format!("Fixture read-only open: {error:?}")))?,
    )?;
    assert_eq!(reader.rows(), (1, vec![]));
    assert_eq!(
        reader.apply(&[change(2, uuid(12), Uuid::nil(), "Read-only")]),
        1
    );
    Ok(())
}
