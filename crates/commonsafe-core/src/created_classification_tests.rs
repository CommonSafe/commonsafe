#![deny(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::{
    commonsafe_lock,
    created_model::{create, open_authored, seal},
    register_session, Vault,
};
use keepass::db::{fields, Value};
use std::{io, ptr};

fn required<T>(value: Option<T>, context: &'static str) -> io::Result<T> {
    value.ok_or_else(|| io::Error::other(context))
}

struct Session(u64);

impl Session {
    fn new(vault: Vault) -> io::Result<Self> {
        required(
            register_session(vault),
            "Synthetic metadata session unavailable",
        )
        .map(Self)
    }

    fn edit(&self, kind: u32, id: Uuid, tags: Option<&[&str]>, mode: u32, seconds: i64) -> i32 {
        let texts: Vec<_> = tags
            .into_iter()
            .flatten()
            .map(|text| TagText {
                bytes: text.as_ptr(),
                len: text.len(),
            })
            .collect();
        let edit = ClassificationEdit {
            replace_tags: u32::from(tags.is_some()),
            expiry_operation: mode,
            expiry_seconds: seconds,
            tags: texts.as_ptr(),
            tag_count: texts.len(),
        };
        // SAFETY: The live initialized stack edit borrows the texts Vec and source tag strings,
        // all valid until return; the UUID is 16 bytes.
        unsafe { apply(self.0, kind, id.as_bytes().as_ptr(), &edit) }
    }

    fn read(&self, kind: u32, id: Uuid) -> (i32, Metadata) {
        let mut output = Metadata::default();
        // SAFETY: The UUID and exclusive output context are live stack values; the callbacks copy
        // any borrowed data synchronously.
        let status = unsafe {
            visit(
                self.0,
                kind,
                id.as_bytes().as_ptr(),
                (&mut output as *mut Metadata).cast(),
                Some(capture_tag),
                Some(capture_expiry),
            )
        };
        (status, output)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        commonsafe_lock(self.0);
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Metadata {
    tags: Vec<(Uuid, String)>,
    expiry: Option<(u32, i64)>,
}

extern "C" fn capture_tag(context: *mut c_void, id: *const u8, value: *const u8, len: usize) {
    // SAFETY: Session::read supplies a live exclusive Metadata context for both synchronous
    // callbacks; neither retains it.
    let output = unsafe { &mut *context.cast::<Metadata>() };
    // SAFETY: The tag visitor supplies the source UUID as 16 initialized bytes through this
    // callback.
    let id = Uuid::from_bytes(unsafe { id.cast::<[u8; 16]>().read() });
    // SAFETY: The tag visitor supplies exactly len live bytes, including a non-null pointer for
    // zero length; the test copies them.
    let value = unsafe { std::slice::from_raw_parts(value, len) };
    output
        .tags
        .push((id, String::from_utf8_lossy(value).into_owned()));
}

extern "C" fn capture_expiry(context: *mut c_void, state: u32, seconds: i64) {
    // SAFETY: Session::read supplies a live exclusive Metadata context for both synchronous
    // callbacks; neither retains it.
    let output = unsafe { &mut *context.cast::<Metadata>() };
    output.expiry = Some((state, seconds));
}

#[test]
fn validated_tags_and_expiry_preserve_history_and_ancestor_provenance() -> io::Result<()> {
    let password = Uuid::new_v4().to_string();
    let mut vault = create(&password)?;
    let root_id = vault.db.root().id().uuid();
    let group_id = GroupId::from_uuid(Uuid::from_u128(11));
    let entry_id = EntryId::from_uuid(Uuid::from_u128(12));
    let mut root = vault.db.root_mut();
    let mut group = root
        .add_group_with_id(group_id)
        .map_err(|error| io::Error::other(format!("Fixture group: {error:?}")))?;
    group.name = "Synthetic group".into();
    let mut entry = group
        .add_entry_with_id(entry_id)
        .map_err(|error| io::Error::other(format!("Fixture entry: {error:?}")))?;
    entry.set_unprotected(fields::TITLE, "Synthetic historical entry");
    entry.set_protected("Custom", "synthetic retained");
    entry.add_attachment("fixture.bin", Value::protected(vec![7, 0, 255]));
    entry.tags.push("historical".into());
    entry.times.expires = None;
    let historical = (*entry).clone();
    entry
        .history
        .get_or_insert_with(Default::default)
        .add_entry(historical);
    entry.tags.clear();
    let seed = vault
        .save_snapshot()
        .map_err(|error| io::Error::other(format!("Fixture snapshot: {error:?}")))?;
    let original = required(
        open_authored(&seed, &password, || false),
        "Original fixture metadata could not reopen",
    )?;
    let session = Session::new(required(
        open_authored(&seed, &password, || false),
        "Fixture metadata seed could not reopen",
    )?)?;

    assert_eq!(session.edit(1, root_id, Some(&["root"]), 0, 0), 0);
    assert_eq!(
        session.edit(1, group_id.uuid(), Some(&["Shared", "Ελληνικά"]), 0, 0),
        0
    );
    let date = 1_709_251_199; // Near the end of February 2024, in UTC.
    assert_eq!(
        session.edit(2, entry_id.uuid(), Some(&["Shared", "R&D 東京"]), 3, date),
        0
    );
    assert_eq!(session.read(2, entry_id.uuid()).1.expiry, Some((2, date)));
    assert_eq!(session.edit(2, entry_id.uuid(), None, 1, 0), 0);
    let (status, actual) = session.read(2, entry_id.uuid());
    assert_eq!(status, 0);
    assert_eq!(actual.expiry, Some((1, date)));
    assert_eq!(
        actual.tags,
        [
            (entry_id.uuid(), "Shared".into()),
            (entry_id.uuid(), "R&D 東京".into()),
            (group_id.uuid(), "Shared".into()),
            (group_id.uuid(), "Ελληνικά".into()),
            (root_id, "root".into()),
        ]
    );
    assert_eq!(session.read(1, group_id.uuid()).1.tags.len(), 2);

    let snapshot = required(
        with_session_result(session.0, |vault| seal(vault, || false)),
        "Fixture metadata could not seal",
    )?;
    let reopened = required(
        open_authored(&snapshot, &password, || false),
        "Saved metadata could not reopen",
    )?;
    let old = required(original.db.entry(entry_id), "Original entry missing")?;
    let entry = required(reopened.db.entry(entry_id), "Saved entry missing")?;
    assert_eq!(entry.tags, ["Shared", "R&D 東京"]);
    assert_eq!(entry.times.expires, Some(false));
    assert_eq!(entry.times.expiry_unix_seconds(), date);
    let mut times = old.times.clone();
    required(
        times.set_expiry_unix_seconds(date),
        "Fixture expiry rejected",
    )?;
    times.expires = Some(false);
    assert_eq!(entry.times, times);
    let before_disable = required(entry.historical(0), "Fixture disable history missing")?;
    assert_eq!(before_disable.tags, ["Shared", "R&D 東京"]);
    assert_eq!(before_disable.times.expires, Some(true));
    assert_eq!(before_disable.times.expiry_unix_seconds(), date);
    let mut before_tags = (*old).clone();
    before_tags.history = None;
    assert_eq!(
        &*required(entry.historical(1), "Fixture tags history missing")?,
        &before_tags
    );
    assert_eq!(
        &*required(entry.historical(2), "Fixture prior history missing")?,
        &*required(old.historical(0), "Original history missing")?
    );
    assert!(entry.historical(3).is_none());
    assert_eq!(entry.fields, old.fields);
    let binary = required(
        entry.attachment_by_name("fixture.bin"),
        "Fixture attachment missing",
    )?;
    assert!(binary.data.is_protected());
    assert_eq!(binary.data.get().as_slice(), &[7, 0, 255]);
    assert_eq!(binary.entries(true).count(), 4);

    let visitor = Session::new(
        Vault::open(&snapshot, &password)
            .map_err(|error| io::Error::other(format!("Fixture read-only open: {error:?}")))?,
    )?;
    assert_eq!(visitor.read(2, entry_id.uuid()), (1, Metadata::default()));
    assert_eq!(visitor.edit(2, entry_id.uuid(), None, 2, 0), 1);

    let reopened = Session::new(reopened)?;
    assert_eq!(reopened.edit(2, entry_id.uuid(), Some(&[]), 2, 0), 0);
    let (_, actual) = reopened.read(2, entry_id.uuid());
    assert_eq!(actual.expiry, Some((2, date)));
    assert!(!actual
        .tags
        .iter()
        .any(|(source, _)| *source == entry_id.uuid()));
    Ok(())
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn invalid_edits_leave_both_properties_intact() -> io::Result<()> {
    let mut vault = create(&Uuid::new_v4().to_string())?;
    let mut root = vault.db.root_mut();
    let group = root.id().uuid();
    let entry = root.add_entry().id().uuid();
    let session = Session::new(vault)?;
    assert_eq!(
        session.edit(2, entry, Some(&["existing"]), 4, -62_135_596_800),
        0
    );
    let saved = session.read(2, entry);
    let too_long = "x".repeat(MAX_TAG_BYTES + 1);
    for invalid in [
        "", " bad", "bad\n", "a,b", "a;b", "a\tb", "\u{ffff}", &too_long,
    ] {
        assert_eq!(session.edit(2, entry, Some(&[invalid]), 3, 0), 1);
    }
    assert_eq!(session.edit(2, entry, Some(&["same", "same"]), 3, 0), 1);
    assert_eq!(
        session.edit(2, entry, Some(&["same"; MAX_TAGS + 1]), 3, 0),
        1
    );
    for invalid in [i64::MIN, -62_135_596_801, 253_402_300_800, i64::MAX] {
        assert_eq!(session.edit(2, entry, Some(&["new"]), 3, invalid), 1);
    }
    assert_eq!(session.edit(2, entry, Some(&["new"]), 5, 0), 1);
    assert_eq!(session.edit(1, group, Some(&["new"]), 1, 0), 1);
    assert_eq!(session.edit(2, group, Some(&["new"]), 0, 0), 1);
    assert_eq!(
        // SAFETY: The UUID is live; the deliberately null edit is a supported refusal input.
        unsafe { apply(session.0, 2, entry.as_bytes().as_ptr(), ptr::null()) },
        1
    );
    assert_eq!(session.read(2, entry), saved);
    assert_eq!(session.edit(2, entry, None, 3, 253_402_300_799), 0);
    assert_eq!(session.read(2, entry).1.expiry, Some((2, 253_402_300_799)));
    commonsafe_lock(session.0);
    assert_eq!(session.edit(2, entry, None, 1, 0), 1);
    assert_eq!(session.read(2, entry), (1, Metadata::default()));
    Ok(())
}
