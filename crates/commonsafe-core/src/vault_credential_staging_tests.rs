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
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn workspace() -> (CreatedVault, Cleanup) {
    let editor = CreatedVault::new(ORIGINAL).unwrap();
    let cleanup = Cleanup(editor.workspace.path().to_owned());
    (editor, cleanup)
}

#[test]
fn credential_staging_reopens_rich_data_only_under_corresponding_passwords() {
    let (mut editor, _cleanup) = workspace();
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
    .unwrap();
    editor.save().unwrap();
    let source = editor.workspace.load().unwrap();
    let source_path = editor.workspace.path().join(source.name.to_str().unwrap());
    let binding = CredentialStage::bind(&editor).unwrap();
    let second = binding
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .unwrap();
    let first = &source.snapshot.bytes;
    assert!(first != &second);
    let original = Vault::open(first, ORIGINAL).unwrap();
    let replacement = Vault::open(&second, REPLACEMENT).unwrap();
    assert!(original.db == replacement.db && original.db.config == replacement.db.config);
    assert!(original.write_key().is_none() && replacement.write_key().is_none());
    assert!(Vault::open(first, REPLACEMENT).is_err() && Vault::open(&second, ORIGINAL).is_err());
    assert!(Vault::open(first, WRONG).is_err() && Vault::open(&second, WRONG).is_err());

    let entry = replacement.db.entry(id).unwrap();
    assert_eq!(entry.parent().name, "Synthetic nested group");
    let live_binary = entry.attachment_by_name("Current alias").unwrap();
    assert!(live_binary.data.is_protected() && live_binary.data.get().as_slice() == [0, 17, 255]);
    let prior = entry.historical(0).unwrap();
    assert_eq!(
        prior.attachment_by_name("Original alias").unwrap().id(),
        live_binary.id()
    );
    assert!(entry.fields["Synthetic protected field"].is_protected());
    assert!(editor.verified_latest().unwrap() == source.snapshot);
    assert!(fs::read(source_path).unwrap() == *first);
    if let Some(python) = std::env::var_os("COMMONSAFE_ROTATION_FIXTURE_PYTHON") {
        independent_check(python, first, &second);
    }
}

fn independent_check(python: std::ffi::OsString, first: &[u8], second: &[u8]) {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/compatibility-rich/check_credential_staging.py");
    let mut child = Command::new(python)
        .arg(script)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for bytes in [first, second] {
        input
            .write_all(&u32::try_from(bytes.len()).unwrap().to_le_bytes())
            .unwrap();
        input.write_all(bytes).unwrap();
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn credential_staging_refuses_stale_locked_read_only_or_cancelled_reviews() {
    let (mut editor, _cleanup) = workspace();
    assert!(CredentialStage::bind(&editor).is_none());
    editor.save().unwrap();
    let binding = CredentialStage::bind(&editor).unwrap();
    let first = editor.workspace.load().unwrap();
    let original_path = editor.workspace.path().join(first.name.to_str().unwrap());
    let (other, _other) = workspace();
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

    let bound_again = CredentialStage::bind(&editor).unwrap();
    assert_eq!(editor.add("Uncommitted synthetic edit"), 0);
    assert!(bound_again
        .seal_candidate(&editor, ORIGINAL, REPLACEMENT, |_| false)
        .is_none());
    editor.lock();
    assert_ne!(editor.resume_editing(ORIGINAL), 0);
    let bound_again = CredentialStage::bind(&editor).unwrap();
    let concurrent =
        std::sync::Mutex::new(CreatedVault::open_owned(editor.workspace.id(), ORIGINAL).unwrap());
    let output = bound_again.seal_candidate(&editor, ORIGINAL, REPLACEMENT, |phase| {
        if phase == Phase::Return {
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        let mut competing_editor = concurrent.lock().unwrap();
                        assert_eq!(competing_editor.add("Saved synthetic edit"), 0);
                        competing_editor.save().unwrap();
                    })
                    .join()
                    .unwrap()
            });
        }
        false
    });
    assert!(output.is_none());
    assert!(fs::read(original_path).unwrap() == first.snapshot.bytes);
    assert!(editor.workspace.load().unwrap().snapshot.bytes != first.snapshot.bytes);
}
