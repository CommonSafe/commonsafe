use super::super::spreadsheet_import::tests::FixtureResult;
use super::*;
use crate::{with_session_result, Vault};
use keepass::db::{fields, Times, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

const ORIGINAL: &str = "CommonSafe rotation fixture old only";
const REPLACEMENT: &str = "CommonSafe rotation fixture new only";
const WRONG: &str = "CommonSafe rotation fixture unrecognized only";

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn workspace() -> std::io::Result<(CreatedVault, Cleanup)> {
    let editor = CreatedVault::new(ORIGINAL)?;
    let cleanup = Cleanup(editor.workspace.path().to_owned());
    Ok((editor, cleanup))
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn credential_staging_reopens_rich_data_only_under_corresponding_passwords() -> std::io::Result<()>
{
    let (mut editor, _cleanup) = workspace()?;
    let id = with_session_result(editor.session(), |vault| {
        vault.db.meta.database_name = Some("Fictional rotation database".into());
        vault.db.meta.database_description = Some("Preserve noncredential settings".into());
        vault.db.meta.history_max_items = Some(7);
        vault.db.meta.master_key_change_rec = Some(60);
        vault.db.meta.master_key_changed = Some(Times::epoch());
        let mut root = vault.db.root_mut();
        let mut group = root.add_group();
        group.name = "Synthetic parent group".into();
        let mut nested = group.add_group();
        nested.name = "Synthetic nested group".into();
        let mut entry = nested.add_entry();
        entry.set_unprotected(fields::TITLE, "Synthetic historic title");
        entry.set_protected(fields::PASSWORD, "Synthetic history value");
        entry.set_protected("Synthetic protected field", "Fictional protected text");
        entry.set_icon_custom_new(vec![1, 17, 42]);
        entry.add_attachment("Original alias", Value::protected(vec![0, 17, 255]));
        entry.snapshot_history()?;
        entry
            .rename_attachment("Original alias", "Current alias")
            .then_some(())?;
        entry.add_attachment("Independent file", Value::unprotected(vec![3, 7, 12]));
        entry.set_unprotected(fields::TITLE, "Synthetic current title");
        entry.set_protected(fields::PASSWORD, "Synthetic current value");
        Some(entry.id())
    })
    .fixture("Seed synthetic rotation fixture")?;
    editor.save()?;
    let source = editor
        .workspace
        .load()
        .fixture("Read synthetic fixture generation")?;
    let source_path = editor.workspace.path().join(
        source
            .name
            .to_str()
            .fixture("Decode fixture generation name")?,
    );
    let binding = CredentialStage::bind(&editor).fixture("Bind synthetic fixture")?;
    let second = binding
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .fixture("Seal synthetic fixture candidate")?;
    let first = &source.snapshot.bytes;
    assert!(first != &second);
    let original = Vault::open(first, ORIGINAL).fixture("Reopen original synthetic fixture")?;
    let replacement = Vault::open(&second, REPLACEMENT).fixture("Reopen synthetic candidate")?;
    assert!(original.db == replacement.db && original.db.config == replacement.db.config);
    assert!(original.write_key().is_none() && replacement.write_key().is_none());
    assert!(Vault::open(first, REPLACEMENT).is_err() && Vault::open(&second, ORIGINAL).is_err());
    assert!(Vault::open(first, WRONG).is_err() && Vault::open(&second, WRONG).is_err());

    let entry = replacement.db.entry(id).fixture("Find synthetic entry")?;
    assert_eq!(entry.parent().name, "Synthetic nested group");
    let live_binary = entry
        .attachment_by_name("Current alias")
        .fixture("Find synthetic current attachment")?;
    assert!(live_binary.data.is_protected() && live_binary.data.get().as_slice() == [0, 17, 255]);
    let prior = entry
        .historical(0)
        .fixture("Find synthetic history record")?;
    assert_eq!(
        prior
            .attachment_by_name("Original alias")
            .fixture("Find synthetic historical attachment")?
            .id(),
        live_binary.id()
    );
    assert!(entry
        .fields
        .get("Synthetic protected field")
        .fixture("Find synthetic field")?
        .is_protected());
    assert!(
        editor
            .verified_latest()
            .fixture("Read verified fixture head")?
            == source.snapshot
    );
    assert!(fs::read(source_path)? == *first);
    if let Some(python) = std::env::var_os("COMMONSAFE_ROTATION_FIXTURE_PYTHON") {
        independent_check(python, first, &second)?;
    }
    Ok(())
}

#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn independent_check(
    python: std::ffi::OsString,
    first: &[u8],
    second: &[u8],
) -> std::io::Result<()> {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/compatibility-rich/check_credential_staging.py");
    let mut child = Command::new(python)
        .arg(script)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .fixture("Open independent fixture reader input")?;
    for bytes in [first, second] {
        input.write_all(
            &u32::try_from(bytes.len())
                .fixture("Measure synthetic fixture frame")?
                .to_le_bytes(),
        )?;
        input.write_all(bytes)?;
    }
    drop(input);
    assert!(child.wait()?.success());
    Ok(())
}

#[test]
fn credential_staging_refuses_stale_locked_read_only_or_cancelled_reviews() -> std::io::Result<()> {
    let (mut editor, _cleanup) = workspace()?;
    assert!(CredentialStage::bind(&editor).is_none());
    editor.save()?;
    let binding = CredentialStage::bind(&editor).fixture("Bind saved synthetic fixture")?;
    let first = editor
        .workspace
        .load()
        .fixture("Read synthetic fixture generation")?;
    let original_path = editor.workspace.path().join(
        first
            .name
            .to_str()
            .fixture("Decode fixture generation name")?,
    );
    let (other, _other) = workspace()?;
    for (owner, old, new) in [
        (&other, ORIGINAL, REPLACEMENT),
        (&editor, WRONG, REPLACEMENT),
        (&editor, ORIGINAL, ORIGINAL),
        (&editor, ORIGINAL, ""),
    ] {
        assert!(binding.seal_candidate(owner, old, new, |_| false).is_none());
    }
    for phase in [Phase::Prepare, Phase::Seal, Phase::Return] {
        assert!(binding
            .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |at| at == phase)
            .is_none());
    }

    editor.lock();
    assert!(binding
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .is_none());
    assert_ne!(editor.reopen_read_only(ORIGINAL), 0);
    assert!(CredentialStage::bind(&editor).is_none());
    assert!(binding
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .is_none());
    editor.lock();
    assert_ne!(editor.resume_editing(ORIGINAL), 0);
    assert!(binding
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .is_none());

    let bound_again =
        CredentialStage::bind(&editor).fixture("Bind synthetic fixture after read-only reopen")?;
    assert_eq!(editor.add("Uncommitted synthetic edit"), 0);
    assert!(bound_again
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .is_none());
    editor.lock();
    assert_ne!(editor.resume_editing(ORIGINAL), 0);
    let bound_again = CredentialStage::bind(&editor)
        .fixture("Bind synthetic fixture after discarding unsaved edit")?;
    let concurrent =
        std::sync::Mutex::new(CreatedVault::open_owned(editor.workspace.id(), ORIGINAL)?);
    let competing_result = std::sync::Mutex::new(None);
    let output = bound_again.seal_candidate(&editor, ORIGINAL, REPLACEMENT, |phase| {
        if phase == Phase::Return {
            let outcome = std::thread::scope(|scope| {
                match scope
                    .spawn(|| -> std::io::Result<()> {
                        let mut competing_editor = concurrent
                            .lock()
                            .fixture("Access synthetic competing editor")?;
                        assert_eq!(competing_editor.add("Saved synthetic edit"), 0);
                        competing_editor.save()
                    })
                    .join()
                {
                    Ok(result) => result,
                    Err(_) => Err(std::io::Error::other("Synthetic competing editor panicked")),
                }
            });
            if let Ok(mut stored) = competing_result.lock() {
                if stored.as_ref().is_none_or(Result::is_ok) {
                    *stored = Some(outcome);
                }
            }
        }
        false
    });
    competing_result
        .into_inner()
        .fixture("Access synthetic competing edit outcome")?
        .fixture("Complete synthetic competing edit")??;
    assert!(output.is_none());
    assert!(fs::read(original_path)? == first.snapshot.bytes);
    assert!(
        editor
            .workspace
            .load()
            .fixture("Read synthetic fixture generation")?
            .snapshot
            .bytes
            != first.snapshot.bytes
    );
    Ok(())
}
