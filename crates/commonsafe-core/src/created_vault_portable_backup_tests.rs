use super::*;
use std::{fs, path::PathBuf, sync::atomic::AtomicBool};

const PASSWORD: &str = "Fictional portable backup fixture only";
const BACKUP: &str = "portable-backup.kdbx";

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (CreatedVault, Arc<CreatedLibrary>, Cleanup) {
    let library = Arc::new(CreatedLibrary::new_test().unwrap());
    let cleanup = Cleanup(PathBuf::from(format!(
        "/private/tmp/commonsafe-library-test.{}",
        library.test_id().unwrap()
    )));
    let mut editor = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library.clone(), "Fictional portable backup"),
        PASSWORD,
    )
    .unwrap();
    assert_eq!(editor.add("Fictional saved entry"), 0);
    editor.save().unwrap();
    (editor, library, cleanup)
}

#[test]
fn portable_backup_exact_reopen_draft_untouched_and_no_overwrite() {
    let (mut editor, _, _cleanup) = fixture();
    let head = editor.workspace.load().unwrap();
    assert_eq!(editor.add("Fictional unsaved entry"), 0);
    assert!(Review::begin(&editor, editor.session()).is_none());
    assert_eq!(
        super::super::recovery::commonsafe_created_vault_save_recovery(&editor),
        0
    );
    let draft = editor.workspace.read_current_recovery(&head).unwrap();
    editor.lock();
    assert!(Review::begin(&editor, 0).is_none());
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    let mut review = Review::begin(&editor, editor.session()).unwrap();
    assert_eq!(
        review.copy(&editor, false, || false, |_| Ok(())),
        Outcome::Refused
    );
    assert_eq!(
        review.copy(&editor, true, || false, |_| Ok(())),
        Outcome::Verified
    );
    assert_eq!(
        review.copy(&editor, true, || false, |_| Ok(())),
        Outcome::Refused
    );
    let backup = fs::read(editor.workspace.path().join(BACKUP)).unwrap();
    assert_eq!(backup, head.snapshot.bytes);
    assert!(open_authored(&backup, PASSWORD, || false).is_some());
    assert!(open_authored(&backup, "wrong fictional fixture key", || false).is_none());
    assert_eq!(editor.workspace.load().unwrap(), head);
    assert_eq!(
        editor.workspace.read_current_recovery(&head).unwrap(),
        draft
    );
    assert!(Review::begin(&editor, editor.session()).is_none());
}

#[test]
fn portable_backup_refuses_stale_and_substituted_paths() {
    let (editor, library, _cleanup) = fixture();
    let mut review = Review::begin(&editor, editor.session()).unwrap();
    let target = editor.workspace.path().join(BACKUP);
    let unrelated = editor.workspace.path().join("fixture-unrelated");
    fs::write(&unrelated, b"fictional").unwrap();
    std::os::unix::fs::symlink(&unrelated, &target).unwrap();
    assert_eq!(
        review.copy(&editor, true, || false, |_| Ok(())),
        Outcome::Refused
    );
    assert_eq!(fs::read(&unrelated).unwrap(), b"fictional");
    fs::remove_file(&target).unwrap();
    let mut other = CreatedVault::open_store(
        CreatedStore::in_library(library, editor.workspace.id()).unwrap(),
        PASSWORD,
    )
    .unwrap();
    assert_eq!(other.add("Fictional next generation"), 0);
    other.save().unwrap();
    assert_eq!(
        review.copy(&editor, true, || false, |_| Ok(())),
        Outcome::Refused
    );
    assert!(!target.exists());
    let mut review = Review::begin(&other, other.session()).unwrap();
    let directory = other.workspace.path();
    let moved = directory.with_extension("moved");
    let next = other.workspace.load().unwrap();
    assert_eq!(
        review.copy(
            &other,
            true,
            || false,
            |point| {
                if point == CreatedCheckpoint::BeforePublish {
                    fs::rename(directory, &moved)?;
                    std::os::unix::fs::symlink(&moved, directory)?;
                }
                Ok(())
            }
        ),
        Outcome::Refused
    );
    fs::remove_file(directory).unwrap();
    fs::rename(moved, directory).unwrap();
    assert_eq!(other.workspace.load().unwrap(), next);
    assert!(!target.exists());
}

#[test]
fn portable_backup_cancel_and_uncertain_are_distinct() {
    let (editor, _, _cleanup) = fixture();
    let head = editor.workspace.load().unwrap();
    let target = editor.workspace.path().join(BACKUP);
    let cancelled = AtomicBool::new(false);
    let mut review = Review::begin(&editor, editor.session()).unwrap();
    assert_eq!(
        review.copy(
            &editor,
            true,
            || cancelled.load(Ordering::Acquire),
            |point| {
                if point == CreatedCheckpoint::StagedAndFlushed {
                    cancelled.store(true, Ordering::Release);
                }
                Ok(())
            }
        ),
        Outcome::Refused
    );
    assert!(!target.exists());
    let mut review = Review::begin(&editor, editor.session()).unwrap();
    let inject = |point| {
        if point == CreatedCheckpoint::AfterPublish {
            Err(io::Error::other("synthetic failure before directory sync"))
        } else {
            Ok(())
        }
    };
    assert_eq!(
        review.copy(&editor, true, || false, inject),
        Outcome::Uncertain
    );
    assert_eq!(
        review.copy(&editor, true, || false, inject),
        Outcome::Refused
    );
    assert_eq!(fs::read(target).unwrap(), head.snapshot.bytes);
    assert_eq!(editor.workspace.load().unwrap(), head);
}
