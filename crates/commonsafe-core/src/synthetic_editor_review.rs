use super::{
    sync_adapter::{binding, observe, saved_bytes, stage},
    *,
};
use crate::{
    redacted_vault_error::{invalid_data as invalid_vault, invalid_parse, invalid_save},
    sync::{journal::Journal, State},
    with_session, EntryField, Vault,
};
use keepass::db::{EntryId, EntryRef};

type ReviewVisitor = extern "C" fn(*mut c_void, u32, *const u8, usize);

#[repr(u32)]
enum Change {
    CurrentOnly = 1,
    ComparisonOnly,
    Identical,
    DifferentEdits,
    DeletedInCurrent,
    DeletedInComparison,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn pair<'a>(
    current: &'a SyntheticEditor,
    comparison: &'a SyntheticEditor,
) -> io::Result<(&'a [u8], &'a [u8])> {
    if std::ptr::eq(current, comparison)
        || current.fixture != comparison.fixture
        || current.session != 0
        || comparison.session != 0
    {
        return Err(invalid("review requires two locked saved copies"));
    }
    Ok((saved_bytes(current)?, saved_bytes(comparison)?))
}

fn entry_changed(left: Option<&EntryRef<'_>>, right: Option<&EntryRef<'_>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => **left != **right || left.parent().id() != right.parent().id(),
        (None, None) => false,
        _ => true,
    }
}

fn open(bytes: &[u8]) -> io::Result<Vault> {
    Vault::open_cancellable_with_cause(bytes, MASTER, || false)
        .map_err(|error| invalid_parse("invalid saved copy", error))
}

fn replay_fields(target: &mut Vault, source: &EntryRef<'_>) -> io::Result<()> {
    for field in [
        EntryField::Title,
        EntryField::Username,
        EntryField::Url,
        EntryField::Password,
    ] {
        let key = field.key();
        let id = source.id();
        let old = target
            .db
            .entry(id)
            .ok_or_else(|| invalid("missing base entry"))?;
        if old.fields.get(key) == source.fields.get(key) {
            continue;
        }
        let value = source
            .get(key)
            .ok_or_else(|| invalid("field removal requires review"))?;
        target
            .edit_entry(id, field, value)
            .map_err(|error| invalid_vault("edit is outside the synthetic writer", error))?;
    }
    Ok(())
}

fn merge_disjoint(fixture: SyntheticFixture, here: &[u8], other: &[u8]) -> io::Result<Vec<u8>> {
    let base = open(fixture.bytes())?;
    let here = open(here)?;
    let other = open(other)?;
    let mut merged = open(fixture.bytes())?;
    let mut replayed_other = open(fixture.bytes())?;
    let mut other_changes = Vec::new();

    for entry in base.db.iter_all_entries() {
        let id = entry.id();
        let here = here
            .db
            .entry(id)
            .ok_or_else(|| invalid("deletion requires review"))?;
        let other = other
            .db
            .entry(id)
            .ok_or_else(|| invalid("deletion requires review"))?;
        match (
            entry_changed(Some(&entry), Some(&here)),
            entry_changed(Some(&entry), Some(&other)),
        ) {
            (true, true) => return Err(invalid("same-entry changes require review")),
            (true, false) => replay_fields(&mut merged, &here)?,
            (false, true) => {
                replay_fields(&mut replayed_other, &other)?;
                other_changes.push(other);
            }
            (false, false) => {}
        }
    }

    // A branch must be explainable entirely by replaying the existing editor.
    // The model comparison includes group layout, metadata, attachments, history
    // and tombstones. File provenance is separately checked by the caller.
    if merged.db != here.db || replayed_other.db != other.db {
        return Err(invalid(
            "changes outside supported entry fields require review",
        ));
    }
    for change in other_changes {
        replay_fields(&mut merged, &change)?;
    }
    let bytes = merged
        .save_snapshot_with_cause()
        .map_err(|error| invalid_save("could not serialize merged copy", error))?;
    let reopened = open(&bytes)?;
    if reopened.db != merged.db || reopened.write_key().is_some() {
        return Err(invalid(
            "merged candidate did not reopen with matching contents",
        ));
    }
    Ok(bytes)
}

fn compare(
    fixture: SyntheticFixture,
    current: &[u8],
    other: &[u8],
) -> io::Result<Vec<(Change, String)>> {
    let base = open(fixture.bytes())?;
    let current = open(current)?;
    let other = open(other)?;
    let mut entries = [&base, &current, &other]
        .into_iter()
        .flat_map(|vault| vault.db.iter_all_entries().map(|entry| entry.id()))
        .collect::<Vec<_>>();
    entries.sort_unstable_by_key(|id| id.uuid());
    entries.dedup();

    let mut changes = Vec::new();
    for id in entries {
        let ancestor = base.db.entry(id);
        let here = current.db.entry(id);
        let there = other.db.entry(id);
        let title = ancestor
            .as_ref()
            .or(here.as_ref())
            .or(there.as_ref())
            .and_then(|entry| entry.get_title())
            .unwrap_or("(Untitled)");
        let current_changed = entry_changed(ancestor.as_ref(), here.as_ref());
        let other_changed = entry_changed(ancestor.as_ref(), there.as_ref());
        let change = match (current_changed, other_changed) {
            (false, false) => continue,
            (true, false) => Change::CurrentOnly,
            (false, true) => Change::ComparisonOnly,
            (true, true) if !entry_changed(here.as_ref(), there.as_ref()) => Change::Identical,
            (true, true) if here.is_none() => Change::DeletedInCurrent,
            (true, true) if there.is_none() => Change::DeletedInComparison,
            (true, true) => Change::DifferentEdits,
        };
        changes.push((change, title.to_owned()));
    }
    Ok(changes)
}

#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
/// # Safety
/// Editor is exclusively borrowed for the full call. The non-null id points to 16 initialized
/// immutable bytes separate from mutable editor/session state.
pub unsafe extern "C" fn commonsafe_synthetic_delete_entry(
    editor: &mut SyntheticEditor,
    id: *const u8,
) -> i32 {
    if id.is_null() || !matches!(editor.contents, Contents::Fixture(_)) {
        return 1;
    }
    // SAFETY: The null check precedes the read; caller supplies 16 initialized UUID bytes
    // (alignment one).
    let id = EntryId::from_uuid(uuid::Uuid::from_bytes(unsafe {
        id.cast::<[u8; 16]>().read()
    }));
    with_session(editor.session, |vault| {
        vault.write_key()?;
        vault.db.entry_mut(id)?.track_changes().remove();
        Some(())
    })
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_sync_compare(
    current: &SyntheticEditor,
    comparison: &SyntheticEditor,
    context: *mut c_void,
    visit: Option<ReviewVisitor>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    let Ok((here, other)) = pair(current, comparison) else {
        return 1;
    };
    let result = (|| {
        let changes = compare(current.fixture, here, other)?;
        stage(current)?;
        stage(comparison)?;
        if observe(current, comparison)? != State::Conflict {
            return Err(invalid("comparison candidate was not retained"));
        }
        Ok(changes)
    })();
    let Ok(changes) = result else { return 1 };
    for (change, title) in changes {
        visit(context, change as u32, title.as_ptr(), title.len());
    }
    0
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_sync_recover(
    current: &SyntheticEditor,
    comparison: &SyntheticEditor,
    choice: u32,
) -> *mut SyntheticEditor {
    let result = (|| {
        let (here, other) = pair(current, comparison)?;
        let record = Journal::new(&current.workspace).load(binding(current.fixture))?;
        if record.pending.candidate.bytes != here
            || !record.peers.iter().any(|peer| peer.bytes == other)
        {
            return Err(invalid("reviewed pair is not retained"));
        }
        let bytes = match choice {
            1 => here.to_vec(),
            2 => other.to_vec(),
            3 => merge_disjoint(current.fixture, here, other)?,
            _ => return Err(invalid("a saved copy must be selected")),
        };
        let mut recovered = SyntheticEditor::from_fixture(current.fixture)?;
        let Contents::Fixture(base) = &recovered.contents else {
            return Err(invalid("recovery fixture unavailable"));
        };
        let (backup, name) = recovered
            .workspace
            .save_independent(base, &bytes, |_| Ok(()))
            .map_err(|failure| failure.cause)?;
        recovered.backup = backup.into_string().ok();
        recovered.contents = Contents::Saved { bytes, name };
        Ok(recovered)
    })();
    result.map_or(std::ptr::null_mut(), |editor| {
        Box::into_raw(Box::new(editor))
    })
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    use crate::redacted_vault_error::{VaultFailure, VaultFailureCategory};

    #[test]
    fn redacted_review_failure_preserves_only_safe_cause_and_description() -> io::Result<()> {
        for (error, expected) in [
            (
                crate::Error::InvalidDatabase,
                VaultFailureCategory::InvalidDatabase,
            ),
            (crate::Error::ReadOnly, VaultFailureCategory::ReadOnly),
            (
                crate::Error::MissingEntry,
                VaultFailureCategory::MissingEntry,
            ),
            (crate::Error::InvalidEdit, VaultFailureCategory::InvalidEdit),
            (
                crate::Error::Serialization,
                VaultFailureCategory::Serialization,
            ),
        ] {
            let failure = invalid_vault("synthetic review refused", error);
            assert_eq!(failure.kind(), io::ErrorKind::InvalidData);
            assert_eq!(failure.to_string(), "synthetic review refused");
            let detail = failure
                .get_ref()
                .and_then(|source| source.downcast_ref::<VaultFailure>())
                .ok_or_else(|| io::Error::other("Synthetic review category unavailable"))?;
            let cause = std::error::Error::source(detail)
                .and_then(|source| source.downcast_ref::<VaultFailureCategory>())
                .ok_or_else(|| io::Error::other("Synthetic review cause unavailable"))?;
            assert_eq!(*cause, expected);
        }
        Ok(())
    }

    #[test]
    fn merge_save_diagnostic_retains_only_a_closed_vendor_category() -> io::Result<()> {
        use crate::{Error, VaultSaveFailure};
        use keepass::db::DatabaseSaveError;

        let io_cause = VaultSaveFailure::from(DatabaseSaveError::Io(io::Error::other(
            "fictional vendor detail",
        )));
        assert_eq!(io_cause, VaultSaveFailure::Io);
        assert_eq!(Error::from(VaultSaveFailure::Io), Error::Serialization);
        assert_eq!(Error::from(VaultSaveFailure::ReadOnly), Error::ReadOnly);
        let detail = invalid_save("could not serialize merged copy", io_cause);
        assert_eq!(detail.kind(), io::ErrorKind::InvalidData);
        assert_eq!(detail.to_string(), "could not serialize merged copy");
        assert!(!format!("{detail:?}").contains("fictional vendor detail"));
        let cause = detail
            .get_ref()
            .and_then(|source| source.downcast_ref::<VaultFailure>())
            .and_then(|source| std::error::Error::source(source))
            .and_then(|source| source.downcast_ref::<VaultFailureCategory>())
            .ok_or_else(|| io::Error::other("Missing closed save cause"))?;
        assert_eq!(*cause, VaultFailureCategory::Save(VaultSaveFailure::Io));
        Ok(())
    }

    #[test]
    fn merge_parse_diagnostic_preserves_public_refusal_and_discards_vendor_detail() -> io::Result<()>
    {
        use crate::{Error, VaultParseFailure};
        use keepass::db::DatabaseOpenError;

        let input = VaultParseFailure::from(DatabaseOpenError::Io(io::Error::other(
            "fictional vendor detail",
        )));
        assert_eq!(input, VaultParseFailure::Input);
        assert_eq!(
            VaultParseFailure::from(DatabaseOpenError::UnsupportedVersion),
            VaultParseFailure::Version
        );
        assert_eq!(
            Error::from(VaultParseFailure::Input),
            Error::InvalidDatabase
        );
        assert_eq!(
            Error::from(VaultParseFailure::Protection),
            Error::InvalidDatabase
        );
        let detail = invalid_parse("invalid saved copy", input);
        assert_eq!(detail.kind(), io::ErrorKind::InvalidData);
        assert_eq!(detail.to_string(), "invalid saved copy");
        assert!(!format!("{detail:?}").contains("fictional vendor detail"));
        let cause = detail
            .get_ref()
            .and_then(|source| source.downcast_ref::<VaultFailure>())
            .and_then(|source| std::error::Error::source(source))
            .and_then(|source| source.downcast_ref::<VaultFailureCategory>())
            .ok_or_else(|| io::Error::other("Missing closed parse cause"))?;
        assert_eq!(
            *cause,
            VaultFailureCategory::Parse(VaultParseFailure::Input)
        );
        Ok(())
    }

    fn entries(fixture: SyntheticFixture) -> io::Result<Vec<EntryId>> {
        let vault = open(fixture.bytes())?;
        let mut entries: Vec<_> = vault
            .db
            .iter_all_entries()
            .map(|entry| entry.id())
            .collect();
        entries.sort_unstable_by_key(|id| id.uuid());
        Ok(entries)
    }

    fn saved(
        fixture: SyntheticFixture,
        update: impl FnOnce(&mut Vault) -> io::Result<()>,
    ) -> io::Result<Vec<u8>> {
        let mut source = open(fixture.bytes())?;
        update(&mut source)?;
        source
            .save_snapshot()
            .map_err(|error| io::Error::other(format!("Save edited fixture: {error:?}")))
    }

    #[test]
    fn merge_refuses_non_editor_changes_even_on_the_other_entry() -> io::Result<()> {
        let fixture = SyntheticFixture::Duplicates;
        let [first, second] = *entries(fixture)?
            .first_chunk::<2>()
            .ok_or_else(|| invalid("Missing duplicate fixture entries"))?;
        let here = saved(fixture, |vault| {
            vault
                .change_password(first, "changed-first")
                .map_err(|error| io::Error::other(format!("Edit fixture: {error:?}")))
        })?;

        let metadata = saved(fixture, |vault| {
            vault.db.meta.database_name = Some("unexpected change".to_owned());
            vault
                .change_password(second, "changed-second")
                .map_err(|error| io::Error::other(format!("Edit fixture: {error:?}")))
        })?;
        let group = saved(fixture, |vault| {
            vault.db.root_mut().name = "unexpected group change".to_owned();
            vault
                .change_password(second, "changed-second")
                .map_err(|error| io::Error::other(format!("Edit fixture: {error:?}")))
        })?;
        let history = saved(fixture, |vault| {
            vault
                .db
                .entry_mut(second)
                .ok_or_else(|| invalid("Missing second fixture entry"))?
                .edit_tracking(|entry| {
                    entry.set_protected(keepass::db::fields::PASSWORD, "changed-with-history");
                });
            Ok(())
        })?;
        let attachment = saved(fixture, |vault| {
            vault
                .db
                .entry_mut(second)
                .ok_or_else(|| invalid("Missing second fixture entry"))?
                .add_attachment(
                    "extra.txt",
                    keepass::db::Value::unprotected(b"synthetic bytes".to_vec()),
                );
            Ok(())
        })?;
        let addition = saved(fixture, |vault| {
            vault
                .db
                .root_mut()
                .add_entry()
                .set_unprotected(keepass::db::fields::TITLE, "new entry");
            Ok(())
        })?;
        for other in [metadata, group, history, attachment, addition] {
            assert!(merge_disjoint(fixture, &here, &other).is_err());
        }
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn merge_reopen_preserves_fixture_history_and_attachment() -> io::Result<()> {
        let fixture = SyntheticFixture::Interop;
        let id = *entries(fixture)?
            .first()
            .ok_or_else(|| invalid("Missing merge fixture entry"))?;
        let mut source = open(fixture.bytes())?;
        source
            .change_password(id, "combined")
            .map_err(|error| io::Error::other(format!("Edit fixture: {error:?}")))?;
        let edited = source
            .save_snapshot()
            .map_err(|error| io::Error::other(format!("Save edited fixture: {error:?}")))?;
        let bytes = merge_disjoint(fixture, &edited, fixture.bytes())?;
        let merged = open(&bytes)?;
        assert!(merged.db == open(&edited)?.db);
        let entry = merged
            .db
            .entry(id)
            .ok_or_else(|| invalid("Missing merged fixture entry"))?;
        assert_eq!(entry.get_password(), Some("combined"));
        let history = entry
            .history
            .as_ref()
            .ok_or_else(|| invalid("Missing fixture history"))?
            .get_entries();
        assert_eq!(
            history
                .first()
                .ok_or_else(|| invalid("Missing historical fixture entry"))?
                .get_password(),
            Some("synthetic-history")
        );
        let (name, attachment) = entry
            .attachments_named()
            .next()
            .ok_or_else(|| invalid("Missing fixture attachment"))?;
        assert_eq!(name, "sample.txt");
        assert_eq!(attachment.data.get().as_slice(), b"Synthetic attachment");
        assert!(merged.write_key().is_none());
        Ok(())
    }

    #[test]
    fn causal_opaque_same_entry_changes_require_explicit_copy_selection() -> io::Result<()> {
        let fixture = SyntheticFixture::Interop;
        let id = *entries(fixture)?
            .first()
            .ok_or_else(|| invalid("Missing merge fixture entry"))?;
        let key = "KPEX_PASSKEY_FICTIONAL_MARKER";
        let here = saved(fixture, |vault| {
            let mut entry = vault
                .db
                .entry_mut(id)
                .ok_or_else(|| invalid("Missing fixture entry"))?;
            entry.set_protected(key, "fictional opaque marker A");
            Ok(())
        })?;
        let other = saved(fixture, |vault| {
            let mut entry = vault
                .db
                .entry_mut(id)
                .ok_or_else(|| invalid("Missing fixture entry"))?;
            entry.set_protected(key, "fictional opaque marker B");
            Ok(())
        })?;
        for (left, right, marker) in [
            (&here, &other, "fictional opaque marker A"),
            (&other, &here, "fictional opaque marker B"),
        ] {
            let rows = compare(fixture, left, right)?;
            assert_eq!(rows.len(), 1);
            let row = rows
                .first()
                .ok_or_else(|| invalid("Missing fixture comparison row"))?;
            assert!(matches!(row.0, Change::DifferentEdits));
            assert_eq!(row.1, "Interop");
            assert!(merge_disjoint(fixture, left, right).is_err());
            let reopened = open(left)?;
            let entry = reopened
                .db
                .entry(id)
                .ok_or_else(|| invalid("Missing reopened fixture entry"))?;
            assert_eq!(entry.get(key), Some(marker));
            assert!(matches!(
                entry.fields.get(key),
                Some(keepass::db::Value::Protected(_))
            ));
            assert!(reopened.write_key().is_none());
        }
        Ok(())
    }

    #[test]
    fn merge_refuses_same_entry_changes_and_deletion_without_timestamps() -> io::Result<()> {
        let fixture = SyntheticFixture::Duplicates;
        let id = *entries(fixture)?
            .first()
            .ok_or_else(|| invalid("Missing merge fixture entry"))?;
        let here = saved(fixture, |vault| {
            vault
                .change_password(id, "changed-here")
                .map_err(|error| io::Error::other(format!("Edit fixture: {error:?}")))
        })?;
        let other = saved(fixture, |vault| {
            vault
                .edit_entry(id, EntryField::Username, "changed-other-field")
                .map_err(|error| io::Error::other(format!("Edit fixture: {error:?}")))
        })?;
        let deleted = saved(fixture, |vault| {
            vault
                .db
                .entry_mut(id)
                .ok_or_else(|| invalid("Missing fixture entry"))?
                .track_changes()
                .remove();
            Ok(())
        })?;
        assert!(merge_disjoint(fixture, &here, &other).is_err());
        assert!(merge_disjoint(fixture, &here, &deleted).is_err());
        Ok(())
    }
}
