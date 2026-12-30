use super::super::spreadsheet_import::tests::FixtureResult;
use super::*;
use std::{fs, path::PathBuf, sync::atomic::AtomicBool};

const PASSWORD: &str = "Fictional portable backup fixture only";
const BACKUP: &str = "portable-backup.kdbx";

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "Synthetic portable backup fixture cleanup failed: {:?}",
                    error.kind()
                );
            }
        }
    }
}

fn fixture() -> std::io::Result<(CreatedVault, Arc<CreatedLibrary>, Cleanup)> {
    let library =
        Arc::new(CreatedLibrary::new_test().fixture("Create portable backup fixture library")?);
    let cleanup = Cleanup(PathBuf::from(format!(
        "/private/tmp/commonsafe-library-test.{}",
        library
            .test_id()
            .fixture("Read backup fixture library ID")?
    )));
    let mut editor = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library.clone(), "Fictional portable backup"),
        PASSWORD,
    )
    .fixture("Create portable backup fixture vault")?;
    assert_eq!(editor.add("Fictional saved entry"), 0);
    editor.save().fixture("Save original backup fixture")?;
    Ok((editor, library, cleanup))
}

#[test]
fn portable_backup_exact_reopen_draft_untouched_and_no_overwrite() -> std::io::Result<()> {
    let (mut editor, _, _cleanup) = fixture()?;
    let head = editor.workspace.load().fixture("Read backup source head")?;
    assert_eq!(editor.add("Fictional unsaved entry"), 0);
    assert!(Review::begin(&editor, editor.session()).is_none());
    assert_eq!(
        super::super::recovery::commonsafe_created_vault_save_recovery(&editor),
        0
    );
    let draft = editor
        .workspace
        .read_current_recovery(&head)
        .fixture("Read retained recovery fixture")?;
    editor.lock();
    assert!(Review::begin(&editor, 0).is_none());
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    let mut review =
        Review::begin(&editor, editor.session()).fixture("Begin confirmed backup review")?;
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
    let backup =
        fs::read(editor.workspace.path().join(BACKUP)).fixture("Read portable backup output")?;
    assert_eq!(backup, head.snapshot.bytes);
    assert!(open_authored(&backup, PASSWORD, || false).is_some());
    assert!(open_authored(&backup, "wrong fictional fixture key", || false).is_none());
    assert_eq!(
        editor
            .workspace
            .load()
            .fixture("Verify source head after backup")?,
        head
    );
    assert_eq!(
        editor
            .workspace
            .read_current_recovery(&head)
            .fixture("Verify retained recovery fixture")?,
        draft
    );
    assert!(Review::begin(&editor, editor.session()).is_none());
    Ok(())
}

#[test]
fn portable_backup_refuses_stale_and_substituted_paths() -> std::io::Result<()> {
    let (editor, library, _cleanup) = fixture()?;
    let mut review =
        Review::begin(&editor, editor.session()).fixture("Begin stale-target backup review")?;
    let target = editor.workspace.path().join(BACKUP);
    let unrelated = editor.workspace.path().join("fixture-unrelated");
    fs::write(&unrelated, b"fictional").fixture("Create unrelated fictional marker")?;
    std::os::unix::fs::symlink(&unrelated, &target).fixture("Set up substituted fixture target")?;
    assert_eq!(
        review.copy(&editor, true, || false, |_| Ok(())),
        Outcome::Refused
    );
    assert_eq!(
        fs::read(&unrelated).fixture("Verify unrelated fictional marker")?,
        b"fictional"
    );
    fs::remove_file(&target).fixture("Remove substituted fixture target")?;
    let mut other = CreatedVault::open_store(
        CreatedStore::in_library(library, editor.workspace.id())
            .fixture("Find competing fixture store")?,
        PASSWORD,
    )
    .fixture("Open competing fixture editor")?;
    assert_eq!(other.add("Fictional next generation"), 0);
    other
        .save()
        .fixture("Save competing fictional generation")?;
    assert_eq!(
        review.copy(&editor, true, || false, |_| Ok(())),
        Outcome::Refused
    );
    assert!(!target.exists());
    let mut review = Review::begin(&other, other.session())
        .fixture("Begin competing-generation backup review")?;
    let directory = other.workspace.path();
    let moved = directory.with_extension("moved");
    let next = other
        .workspace
        .load()
        .fixture("Read competing fixture head")?;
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
    fs::remove_file(directory).fixture("Remove test directory link")?;
    fs::rename(moved, directory).fixture("Restore original test directory")?;
    assert_eq!(
        other
            .workspace
            .load()
            .fixture("Verify competing fixture head")?,
        next
    );
    assert!(!target.exists());
    Ok(())
}

#[test]
fn portable_backup_cancel_and_uncertain_are_distinct() -> std::io::Result<()> {
    let (editor, _, _cleanup) = fixture()?;
    let head = editor
        .workspace
        .load()
        .fixture("Read source before cancelled backup")?;
    let target = editor.workspace.path().join(BACKUP);
    let cancelled = AtomicBool::new(false);
    let mut review = Review::begin(&editor, editor.session())
        .fixture("Begin cancellable backup fixture review")?;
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
    let mut review = Review::begin(&editor, editor.session())
        .fixture("Begin uncertain backup fixture review")?;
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
    assert_eq!(
        fs::read(target).fixture("Read retained backup bytes")?,
        head.snapshot.bytes
    );
    assert_eq!(
        editor
            .workspace
            .load()
            .fixture("Verify source head after backup")?,
        head
    );
    Ok(())
}
